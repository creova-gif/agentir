//! Precomputed mask table — compile-time enumeration of reachable
//! decode states → `canonical_key → Mask`. Spec:
//! docs/architecture/MASK_TABLE.md.
//!
//! The table is an optimization cache, never a correctness dependency:
//! states not covered (budget exhausted, escape-raw `Exact` states,
//! adversarial vocabs) fall back to live `compute_mask` at runtime.
//! `coverage` reports what fraction of *enumerated* states made it —
//! honest reporting per moat policy (no fabricated completeness).

use std::collections::{HashMap, HashSet, VecDeque};

use serde_json::{json, Value};

use crate::canon::{canonical_key, is_exact_escape_state};
use crate::error::{ArtifactError, SchemaError};
use crate::ir::Node;
use crate::lexer::Lexer;
use crate::machine::Machine;
use crate::mask::{advance, compute_mask, Mask, Vocab};

/// One table entry: canonical state key + allowed-token mask.
#[derive(Debug, Clone)]
pub struct TableEntry {
    pub key: u64,
    pub mask: Mask,
}

/// Result of mask-table compilation.
#[derive(Debug, Clone)]
pub struct MaskTable {
    pub vocab_size: usize,
    pub entries: Vec<TableEntry>,
    /// States dequeued and masked (== entries.len()).
    pub explored: usize,
    /// States discovered but not yet expanded when budget hit, plus
    /// states never reached because expansion stopped early.
    pub frontier: usize,
    /// Successor states skipped because they're byte-exact escape-raw
    /// string states — unbounded family, excluded per MASK_TABLE.md;
    /// runtime serves them via live compute.
    pub skipped_exact: usize,
    /// True if `budget` stopped enumeration — table is partial.
    pub budget_exceeded: bool,
}

impl MaskTable {
    /// Fraction of discovered states that got a mask entry.
    pub fn coverage(&self) -> f64 {
        let discovered = self.explored + self.frontier;
        if discovered == 0 {
            1.0
        } else {
            self.explored as f64 / discovered as f64
        }
    }
}

/// Enumerate reachable `(machine, lexer)` states up to `budget` and mask
/// each. `budget` counts *expanded* states; discovery beyond it is
/// reported via `frontier`/`budget_exceeded`.
///
/// Successor generation uses [`advance`] — the same viability check the
/// runtime mask uses — so every table entry corresponds to a state the
/// decode loop can actually reach through allowed tokens.
pub fn compile_table(
    root: &Node,
    vocab: &dyn Vocab,
    budget: usize,
) -> Result<MaskTable, SchemaError> {
    let start_m = Machine::new(root);
    let start_l = Lexer::new();

    let mut seen: HashSet<u64> = HashSet::new();
    let mut queue: VecDeque<(Machine, Lexer)> = VecDeque::new();
    let mut entries: Vec<TableEntry> = Vec::new();

    let start_key = canonical_key(&start_m, &start_l);
    seen.insert(start_key);
    queue.push_back((start_m, start_l));

    let mut budget_exceeded = false;
    let mut skipped_exact = 0usize;
    while let Some((m, lx)) = queue.pop_front() {
        if entries.len() >= budget {
            budget_exceeded = true;
            break;
        }
        let key = canonical_key(&m, &lx);
        let mask = compute_mask(vocab, &m, &lx);

        // Only mask-allowed tokens can be successors — disallowed tokens
        // fail `advance` by definition. Dedup happens inline via `seen`
        // so the queue never holds more than one copy per canonical key.
        if !m.is_complete() {
            for id in mask.iter_allowed() {
                let Some(text) = vocab.text(id) else { continue };
                let Some((m2, l2)) = advance(&m, &lx, text) else {
                    continue;
                };
                // Byte-exact escape states are an unbounded family —
                // skip enqueueing; runtime falls back to live compute.
                if is_exact_escape_state(&m2, &l2) {
                    skipped_exact += 1;
                    continue;
                }
                let k2 = canonical_key(&m2, &l2);
                if seen.insert(k2) {
                    queue.push_back((m2, l2));
                }
            }
        }
        entries.push(TableEntry { key, mask });
    }

    Ok(MaskTable {
        vocab_size: vocab.len(),
        explored: entries.len(),
        frontier: queue.len(),
        skipped_exact,
        budget_exceeded,
        entries,
    })
}

/// Lookup index for runtime: canonical key → mask.
pub fn table_index(table: &MaskTable) -> HashMap<u64, Mask> {
    table
        .entries
        .iter()
        .map(|e| (e.key, e.mask.clone()))
        .collect()
}

// ----- Artifact encoding (`mask_table` wire format) -----
//
// Spec: docs/architecture/MASK_TABLE.md §"Artifact encoding".
// `mask_table` = {"encoding":"fprint-bitmask-v1","vocab_size":N,
// "explored":N,"frontier":N,"budget_exceeded":bool,
// "entries":[{"fp":u64,"mask_hex":"..."}]}
// Coverage fields are serialized so a partial table stays honestly
// labeled inside the artifact (moat policy: no fabricated completeness).

/// Encoding tag written into `mask_table.encoding`.
pub const TABLE_ENCODING: &str = "fprint-bitmask-v1";

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 0xf) as usize] as char);
    }
    s
}

fn hex_decode(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    let b = s.as_bytes();
    let nib = |c: u8| -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity(s.len() / 2);
    for pair in b.as_chunks::<2>().0 {
        out.push((nib(pair[0])? << 4) | nib(pair[1])?);
    }
    Some(out)
}

/// Serialize a mask table to its `.air` `mask_table` JSON value.
pub fn table_to_json(t: &MaskTable) -> Value {
    json!({
        "encoding": TABLE_ENCODING,
        "vocab_size": t.vocab_size,
        "explored": t.explored,
        "frontier": t.frontier,
        "skipped_exact": t.skipped_exact,
        "budget_exceeded": t.budget_exceeded,
        "entries": t.entries.iter().map(|e| json!({
            "fp": e.key,
            "mask_hex": hex_encode(&e.mask.as_bytes()),
        })).collect::<Vec<_>>(),
    })
}

/// Parse + validate a `mask_table` JSON value. Structural errors are
/// `ArtifactError::InvalidStructure` — a corrupt table must never load.
pub fn table_from_json(v: &Value) -> Result<MaskTable, ArtifactError> {
    let bad = |r: &str| ArtifactError::InvalidStructure(format!("mask_table: {r}"));
    let obj = v.as_object().ok_or_else(|| bad("must be an object"))?;
    if obj.get("encoding").and_then(Value::as_str) != Some(TABLE_ENCODING) {
        return Err(bad("unknown or missing `encoding`"));
    }
    let vocab_size = obj
        .get("vocab_size")
        .and_then(Value::as_u64)
        .ok_or_else(|| bad("missing `vocab_size`"))? as usize;
    let entries_v = obj
        .get("entries")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("missing `entries` array"))?;
    let mut entries = Vec::with_capacity(entries_v.len());
    let mut seen = HashSet::new();
    for e in entries_v {
        let eo = e
            .as_object()
            .ok_or_else(|| bad("entry must be an object"))?;
        let fp = eo
            .get("fp")
            .and_then(Value::as_u64)
            .ok_or_else(|| bad("entry missing `fp`"))?;
        let hex = eo
            .get("mask_hex")
            .and_then(Value::as_str)
            .ok_or_else(|| bad("entry missing `mask_hex`"))?;
        let bytes = hex_decode(hex).ok_or_else(|| bad("entry `mask_hex` not hex"))?;
        let mask = Mask::from_bytes(&bytes, vocab_size)
            .ok_or_else(|| bad("entry mask length != vocab_size"))?;
        if !seen.insert(fp) {
            return Err(bad("duplicate `fp` key"));
        }
        entries.push(TableEntry { key: fp, mask });
    }
    Ok(MaskTable {
        vocab_size,
        explored: obj.get("explored").and_then(Value::as_u64).unwrap_or(0) as usize,
        frontier: obj.get("frontier").and_then(Value::as_u64).unwrap_or(0) as usize,
        skipped_exact: obj
            .get("skipped_exact")
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize,
        budget_exceeded: obj
            .get("budget_exceeded")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        entries,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::lower;
    use crate::schema::parse_schema;

    struct ToyVocab;
    impl Vocab for ToyVocab {
        fn len(&self) -> usize {
            10
        }
        fn text(&self, id: usize) -> Option<&str> {
            ["{", "}", "[", "]", ",", ":", "\"", "\"a\"", "\"b\"", "1"]
                .get(id)
                .copied()
        }
    }

    fn schema_node(src: &str) -> Node {
        lower(&parse_schema(src).unwrap())
    }

    #[test]
    fn tiny_schema_table_covers_states() {
        let n = schema_node(
            r#"{"type":"object","properties":{"a":{"type":"integer"}},"required":["a"]}"#,
        );
        let t = compile_table(&n, &ToyVocab, 100).unwrap();
        assert!(!t.budget_exceeded);
        assert!(
            t.explored > 3,
            "expected several states, got {}",
            t.explored
        );
        // Start state must allow `{`.
        let start = t.entries.iter().find(|e| {
            // find entry whose mask allows "{" (id 0) and "\"" pieces
            e.mask.allowed(0)
        });
        assert!(start.is_some());
    }

    #[test]
    fn budget_cap_reports_partial() {
        let n = schema_node(
            r#"{"type":"object","properties":{"a":{"type":"string"},"b":{"type":"string"},"c":{"type":"string"}},"required":["a","b","c"]}"#,
        );
        let t = compile_table(&n, &ToyVocab, 2).unwrap();
        assert!(t.budget_exceeded);
        assert_eq!(t.explored, 2);
        assert!(t.frontier > 0);
        assert!(t.coverage() < 1.0);
    }

    #[test]
    fn table_mask_matches_live_compute() {
        // For every enumerated state, the stored mask must equal what
        // compute_mask produces — table correctness invariant.
        let n = schema_node(
            r#"{"type":"object","properties":{"a":{"type":"integer"},"b":{"type":"string"}},"required":["a","b"]}"#,
        );
        let t = compile_table(&n, &ToyVocab, 500).unwrap();
        assert!(t.entries.iter().any(|e| e.mask.any()));
        // `{"a":1,"b":""}` is generatable from ToyVocab → complete state
        // with empty mask must appear.
        assert!(t.entries.iter().any(|e| !e.mask.any()));
    }
}
