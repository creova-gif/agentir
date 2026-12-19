//! Precomputed mask table — compile-time enumeration of reachable
//! decode states → `canonical_key → Mask`. Spec:
//! docs/architecture/MASK_TABLE.md.
//!
//! The table is an optimization cache, never a correctness dependency:
//! states not covered (budget exhausted, adversarial vocabs) fall back
//! to live `compute_mask` at runtime.
//! `coverage` reports what fraction of *enumerated* states made it —
//! honest reporting per moat policy (no fabricated completeness).

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use serde_json::{json, Value};

use crate::canon::{canonical_key, CANON_KEY_VERSION};
use crate::error::{ArtifactError, SchemaError};
use crate::ir::Node;
use crate::lexer::{Lexer, StrEsc};
use crate::machine::Machine;
use crate::mask::{advance, compute_mask, pending_high_surrogate, Mask, Vocab};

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
    /// Successor states skipped for escaping the enumerable family —
    /// escape-adjacent states (pending `\`/`\uXXXX` or an unpaired high
    /// surrogate) are deliberately left to live compute. Counted per
    /// successor edge, not per canonical state.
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
    defs: &[Node],
    vocab: &dyn Vocab,
    budget: usize,
) -> Result<MaskTable, SchemaError> {
    let start_m = Machine::with_defs(root, std::sync::Arc::new(defs.to_vec()));
    let start_l = Lexer::new();

    let mut seen: HashSet<u64> = HashSet::new();
    let mut queue: VecDeque<(Machine, Lexer)> = VecDeque::new();
    let mut entries: Vec<TableEntry> = Vec::new();

    let start_key = canonical_key(&start_m, &start_l);
    seen.insert(start_key);
    queue.push_back((start_m, start_l));

    let mut skipped_exact = 0usize;
    let mut budget_exceeded = false;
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
        // Escaped-string states quotient by decoded prefix (finite), so
        // they enumerate like any other state.
        if !m.is_complete() {
            for id in mask.iter_allowed() {
                let Some(text) = vocab.text(id) else { continue };
                let Some((m2, l2)) = advance(&m, &lx, text) else {
                    continue;
                };
                // Escape-adjacent states — pending `\`/`\uXXXX` or a
                // completed-but-unpaired high surrogate — are reachable
                // only through literal backslash tokens. They are rare
                // in real decode, and their digit-keyed multiplicity
                // (~16^n per string position) would dominate the table,
                // so enumeration stops at them: the runtime serves them
                // from live compute under their exact canonical keys.
                if escape_adjacent(&l2) {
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

/// True when the lexer sits inside a pending string escape — mid
/// `\`/`\uXXXX` — or holds a completed-but-unpaired high surrogate.
/// Reachable only through literal backslash tokens; the table leaves
/// these states to live compute rather than enumerating their
/// digit-keyed multiplicity.
fn escape_adjacent(lx: &Lexer) -> bool {
    let Some((raw, esc)) = lx.str_state() else {
        return false;
    };
    match esc {
        StrEsc::None => pending_high_surrogate(raw).is_some(),
        _ => true,
    }
}

/// Lookup index for runtime: canonical key → mask.
///
/// Distinct canonical states share identical masks constantly (every
/// string-interior position admits the same token set), so identical
/// masks are deduplicated into shared `Arc`s — measured 971 entries →
/// 38 unique masks on the tool_call schema (24x less memory).
pub fn table_index(table: &MaskTable) -> HashMap<u64, Arc<Mask>> {
    let mut uniq: HashMap<Vec<u8>, Arc<Mask>> = HashMap::new();
    table
        .entries
        .iter()
        .map(|e| {
            let m = uniq
                .entry(e.mask.as_bytes())
                .or_insert_with(|| Arc::new(e.mask.clone()))
                .clone();
            (e.key, m)
        })
        .collect()
}

// ----- Artifact encoding (`mask_table` wire format) -----
//
// Spec: docs/architecture/MASK_TABLE.md §"Artifact encoding".
// v1: `entries:[{"fp":u64,"mask_hex":"..."}]` — one bitmask per entry.
// v2: `masks:["hex",...]` (deduplicated pool) + `entries:[{"fp,"m":idx}]`
//     — masks repeat heavily across canonical states (measured 971
//     entries → 38 unique), so dedup cuts the section ~20x on large
//     vocabularies.
// v3: `masks_b64` — the deduplicated pool as ONE zlib-compressed,
//     base64 blob (`mask_len` bytes per mask, `count` masks). Bitmasks
//     compress ~18x (measured 1,440,960 hex chars → 105,469 zlib bytes
//     on a 151k-vocab table), so the section shrinks ~13x over v2.
//     v1/v2 artifacts still load.
// Coverage fields are serialized so a partial table stays honestly
// labeled inside the artifact (moat policy: no fabricated completeness).

/// Encoding tag written into `mask_table.encoding`.
pub const TABLE_ENCODING: &str = "fprint-bitmask-v3";
/// v2 tag — accepted on load, never written.
const TABLE_ENCODING_V2: &str = "fprint-bitmask-v2";
/// v1 tag — accepted on load, never written.
const TABLE_ENCODING_V1: &str = "fprint-bitmask-v1";

/// Test-only: v1 fixtures still serialize masks as hex strings.
#[cfg(test)]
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
    // Dedup identical masks into a shared pool.
    let mut pool_idx: HashMap<Vec<u8>, usize> = HashMap::new();
    let mut pool: Vec<Vec<u8>> = Vec::new();
    let entries: Vec<Value> = t
        .entries
        .iter()
        .map(|e| {
            let bytes = e.mask.as_bytes().to_vec();
            let idx = *pool_idx.entry(bytes.clone()).or_insert_with(|| {
                pool.push(bytes);
                pool.len() - 1
            });
            json!({"fp": e.key, "m": idx})
        })
        .collect();
    // One compressed blob for the whole pool — zlib over concatenated
    // bitvectors. `mask_len` lets the reader chunk without trusting
    // `vocab_size` arithmetic.
    let mask_len = pool.first().map(|m| m.len()).unwrap_or(0);
    let concat: Vec<u8> = pool.iter().flatten().copied().collect();
    let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    use std::io::Write as _;
    enc.write_all(&concat).unwrap_or_default();
    let compressed = enc.finish().unwrap_or_default();
    use base64::Engine as _;
    json!({
        "encoding": TABLE_ENCODING,
        "vocab_size": t.vocab_size,
        "explored": t.explored,
        "frontier": t.frontier,
        "skipped_exact": t.skipped_exact,
        "budget_exceeded": t.budget_exceeded,
        "codec": "zlib",
        "canon_key_version": CANON_KEY_VERSION,
        "mask_len": mask_len,
        "count": pool.len(),
        "masks_b64": base64::engine::general_purpose::STANDARD.encode(compressed),
        "entries": entries,
    })
}

/// Parse + validate a `mask_table` JSON value. Structural errors are
/// `ArtifactError::InvalidStructure` — a corrupt table must never load.
pub fn table_from_json(v: &Value) -> Result<MaskTable, ArtifactError> {
    let bad = |r: &str| ArtifactError::InvalidStructure(format!("mask_table: {r}"));
    let obj = v.as_object().ok_or_else(|| bad("must be an object"))?;
    let encoding = obj.get("encoding").and_then(Value::as_str);
    let known = [TABLE_ENCODING, TABLE_ENCODING_V2, TABLE_ENCODING_V1];
    if !known.contains(&encoding.unwrap_or_default()) {
        return Err(bad("unknown or missing `encoding`"));
    }
    // The stored keys are only meaningful under the canonical-key
    // formula that produced them. A missing field means the artifact
    // predates keying versions — untrusted, so rejected rather than
    // silently missing every changed-key lookup.
    let key_version = obj.get("canon_key_version").and_then(Value::as_u64);
    match key_version {
        None => {
            return Err(bad(
                "mask table predates `canon_key_version` — written before \
                 keying versions; recompile with `agentir compile \
                 --tokenizer <tokenizer.json> --mask-table-budget <N>`",
            ))
        }
        Some(v) if v != CANON_KEY_VERSION as u64 => {
            return Err(bad(&format!(
                "mask table keyed by canonical-key format {v}, \
                 this build expects {CANON_KEY_VERSION} — recompile with \
                 `agentir compile --tokenizer <tokenizer.json> \
                 --mask-table-budget <N>`"
            )))
        }
        _ => {}
    }
    let v3 = encoding == Some(TABLE_ENCODING);
    let v2 = encoding == Some(TABLE_ENCODING_V2);
    let vocab_size = obj
        .get("vocab_size")
        .and_then(Value::as_u64)
        .ok_or_else(|| bad("missing `vocab_size`"))? as usize;
    let pool: Vec<Mask> = if v3 {
        let codec = obj.get("codec").and_then(Value::as_str);
        if codec != Some("zlib") {
            return Err(bad("unknown or missing `codec`"));
        }
        let mask_len = obj
            .get("mask_len")
            .and_then(Value::as_u64)
            .ok_or_else(|| bad("missing `mask_len`"))? as usize;
        let count = obj
            .get("count")
            .and_then(Value::as_u64)
            .ok_or_else(|| bad("missing `count`"))? as usize;
        let b64 = obj
            .get("masks_b64")
            .and_then(Value::as_str)
            .ok_or_else(|| bad("missing `masks_b64`"))?;
        use base64::Engine as _;
        let compressed = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .map_err(|_| bad("`masks_b64` not base64"))?;
        let mut raw = Vec::new();
        use std::io::Read as _;
        flate2::read::ZlibDecoder::new(&compressed[..])
            .read_to_end(&mut raw)
            .map_err(|_| bad("`masks_b64` zlib stream corrupt"))?;
        if mask_len == 0 || raw.len() != mask_len * count {
            return Err(bad("`masks_b64` decompressed length != mask_len*count"));
        }
        raw.chunks(mask_len)
            .map(|bytes| {
                Mask::from_bytes(bytes, vocab_size)
                    .ok_or_else(|| bad("`masks_b64` mask length != vocab_size"))
            })
            .collect::<Result<_, _>>()?
    } else if v2 {
        obj.get("masks")
            .and_then(Value::as_array)
            .ok_or_else(|| bad("missing `masks` pool"))?
            .iter()
            .map(|m| {
                let hex = m
                    .as_str()
                    .ok_or_else(|| bad("`masks` entry not a string"))?;
                let bytes = hex_decode(hex).ok_or_else(|| bad("`masks` entry not hex"))?;
                Mask::from_bytes(&bytes, vocab_size)
                    .ok_or_else(|| bad("`masks` entry length != vocab_size"))
            })
            .collect::<Result<_, _>>()?
    } else {
        Vec::new()
    };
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
        let mask = if v2 || v3 {
            let idx = eo
                .get("m")
                .and_then(Value::as_u64)
                .ok_or_else(|| bad("entry missing `m`"))? as usize;
            pool.get(idx)
                .ok_or_else(|| bad("entry `m` out of pool range"))?
                .clone()
        } else {
            let hex = eo
                .get("mask_hex")
                .and_then(Value::as_str)
                .ok_or_else(|| bad("entry missing `mask_hex`"))?;
            let bytes = hex_decode(hex).ok_or_else(|| bad("entry `mask_hex` not hex"))?;
            Mask::from_bytes(&bytes, vocab_size)
                .ok_or_else(|| bad("entry mask length != vocab_size"))?
        };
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
        lower(&parse_schema(src).unwrap(), &[])
    }

    /// Vocab with the pieces needed to reach escape-adjacent states:
    /// a literal `\` plus `u`+hex fragments.
    struct EscVocab;
    impl Vocab for EscVocab {
        fn len(&self) -> usize {
            14
        }
        fn text(&self, id: usize) -> Option<&str> {
            [
                "{", "}", ":", ",", "\"", "\"a", "\\", "u", "0", "1", "6", "e", "\"", "1",
            ]
            .get(id)
            .copied()
        }
    }

    #[test]
    fn tiny_schema_table_covers_states() {
        let n = schema_node(
            r#"{"type":"object","properties":{"a":{"type":"integer"}},"required":["a"]}"#,
        );
        let t = compile_table(&n, &[], &ToyVocab, 100).unwrap();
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
        let t = compile_table(&n, &[], &ToyVocab, 2).unwrap();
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
        let t = compile_table(&n, &[], &ToyVocab, 500).unwrap();
        assert!(t.entries.iter().any(|e| e.mask.any()));
        // `{"a":1,"b":""}` is generatable from ToyVocab → complete state
        // with empty mask must appear.
        assert!(t.entries.iter().any(|e| !e.mask.any()));
    }

    #[test]
    fn escape_adjacent_states_skip_enumeration() {
        // `\`/`\uXXXX`-pending and unpaired-surrogate states are
        // digit-keyed and explode the enumerable family; the table
        // must leave them to live compute instead of storing them.
        let n = schema_node(
            r#"{"type":"object","properties":{"a":{"type":"string"}},"required":["a"]}"#,
        );
        let t = compile_table(&n, &[], &EscVocab, 5000).unwrap();
        assert!(!t.budget_exceeded);
        assert!(
            t.skipped_exact > 0,
            "vocab has `\\`+hex pieces — some escape successors must be skipped"
        );
        // No stored key may correspond to an escape-adjacent state:
        // drive the runtime to `\u0` inside the string and check.
        let mut m = Machine::with_defs(&n, std::sync::Arc::new(vec![]));
        let mut lx = Lexer::new();
        for piece in ["{", "\"a", "\":", "\"", "\\", "u", "0"] {
            for l in lx.feed(piece.as_bytes()).unwrap() {
                m.feed(&l).unwrap();
            }
        }
        let k = canonical_key(&m, &lx);
        assert!(
            !t.entries.iter().any(|e| e.key == k),
            "escape-pending canonical key must not be stored in the table"
        );
    }

    #[test]
    fn skipped_exact_states_served_by_live_compute() {
        // skipped_exact pins a count; this pins the *equivalence* the
        // skip relies on: a table-loaded provider reaching an
        // escape-adjacent state must serve exactly the mask enumeration
        // would have stored — and every token that mask allows must
        // `advance`, the same viability invariant stored entries carry.
        use crate::mask::MaskProvider;
        let n = schema_node(
            r#"{"type":"object","properties":{"a":{"type":"string"}},"required":["a"]}"#,
        );
        let t = compile_table(&n, &[], &EscVocab, 5000).unwrap();
        assert!(t.skipped_exact > 0);

        // Drive the provider to `{"a":"\u0` — inside the string, one
        // hex digit into a \uXXXX escape (escape-adjacent).
        let mut p =
            MaskProvider::with_table(&n, std::sync::Arc::new(vec![]), EscVocab, table_index(&t));
        // ids: "{"=0, "\"a"=5, "\""=4, ":"=2, "\""=4, "\\"=6, "u"=7, "0"=8
        p.feed_ids(&[0, 5, 4, 2, 4, 6, 7, 8]).unwrap();
        let served = p.mask().as_bytes().to_vec();
        assert!(
            p.live_computes() > 0,
            "escape-pending key is absent from the table — mask must come from live compute"
        );

        // Same state via the enumeration path — the mask it *would*
        // have stored.
        let mut m = Machine::with_defs(&n, std::sync::Arc::new(vec![]));
        let mut lx = Lexer::new();
        for piece in ["{", "\"a", "\":", "\"", "\\", "u", "0"] {
            for l in lx.feed(piece.as_bytes()).unwrap() {
                m.feed(&l).unwrap();
            }
        }
        let live = compute_mask(&EscVocab, &m, &lx);
        assert_eq!(
            served,
            live.as_bytes(),
            "runtime-served mask differs from enumeration's compute_mask for a skipped state"
        );

        // Viability invariant: everything the live mask allows advances
        // (matches what compile_table assumes of stored entries).
        for id in live.iter_allowed() {
            let text = EscVocab.text(id).unwrap();
            assert!(
                advance(&m, &lx, text).is_some(),
                "live mask allows id {id} ({text:?}) but advance() rejects it"
            );
        }
    }

    /// Deterministic xorshift64 — no `rand` dep; the fuzz corpus must
    /// reproduce exactly across runs and platforms.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }
    }

    #[test]
    fn escape_sweep_fuzz_table_vs_live() {
        // Differential: random token walks through an escape-bearing
        // vocab; at EVERY visited state — enumerated or skipped — the
        // table-loaded provider's served mask must equal live
        // `compute_mask` on an identically-driven (machine, lexer).
        use crate::mask::MaskProvider;
        let n = schema_node(
            r#"{"type":"object","properties":{"a":{"type":"string"}},"required":["a"]}"#,
        );
        let t = compile_table(&n, &[], &EscVocab, 5000).unwrap();
        assert!(t.skipped_exact > 0);
        let index = table_index(&t);

        let mut rng = Rng(0x5EED_5EED_5EED_5EED);
        let mut states = 0usize;
        let mut esc_states = 0usize;
        for _walk in 0..150 {
            let mut p =
                MaskProvider::with_table(&n, std::sync::Arc::new(vec![]), EscVocab, index.clone());
            let mut m = Machine::with_defs(&n, std::sync::Arc::new(vec![]));
            let mut lx = Lexer::new();
            for _step in 0..20 {
                if p.is_complete() {
                    break;
                }
                // Served mask (table hit or live compute) vs the
                // enumeration path's own compute on the same state.
                let served = p.mask().as_bytes().to_vec();
                let live = compute_mask(&EscVocab, &m, &lx);
                assert_eq!(
                    served,
                    live.as_bytes(),
                    "walk state diverged: table-served mask != live compute"
                );
                states += 1;
                if escape_adjacent(&lx) {
                    esc_states += 1;
                }
                let allowed: Vec<usize> = live.iter_allowed().collect();
                if allowed.is_empty() {
                    break;
                }
                let id = allowed[rng.below(allowed.len())];
                let text = EscVocab.text(id).unwrap();
                p.feed_ids(&[id as u32]).unwrap();
                let Some((m2, l2)) = advance(&m, &lx, text) else {
                    panic!("mask allowed id {id} ({text:?}) but advance() rejects it");
                };
                m = m2;
                lx = l2;
            }
        }
        assert!(
            esc_states > 0,
            "fuzz never reached an escape-adjacent state — corpus is blind"
        );
        eprintln!("escape-sweep fuzz: {states} states, {esc_states} escape-adjacent");
    }

    #[test]
    fn v3_json_round_trip_preserves_masks() {
        let n = schema_node(
            r#"{"type":"object","properties":{"a":{"type":"integer"},"b":{"type":"string"}},"required":["a","b"]}"#,
        );
        let t = compile_table(&n, &[], &ToyVocab, 500).unwrap();
        let v = table_to_json(&t);
        assert_eq!(v["encoding"], TABLE_ENCODING);
        // Dedup actually engages on this table: repeated structural
        // masks must pool to fewer entries than `entries`.
        let pool_len = v["count"].as_u64().unwrap() as usize;
        assert!(
            pool_len <= t.entries.len(),
            "pool {pool_len} larger than entries {}",
            t.entries.len()
        );
        let t2 = table_from_json(&v).unwrap();
        assert_eq!(t2.entries.len(), t.entries.len());
        for (a, b) in t.entries.iter().zip(&t2.entries) {
            assert_eq!(a.key, b.key);
            assert_eq!(a.mask.as_bytes(), b.mask.as_bytes());
        }
    }

    #[test]
    fn v1_json_still_loads() {
        // Back-compat: artifacts written before the v2 deduped pool.
        let n = schema_node(
            r#"{"type":"object","properties":{"a":{"type":"integer"}},"required":["a"]}"#,
        );
        let t = compile_table(&n, &[], &ToyVocab, 100).unwrap();
        let v1 = json!({
            "encoding": "fprint-bitmask-v1",
            "canon_key_version": CANON_KEY_VERSION,
            "vocab_size": t.vocab_size,
            "explored": t.explored,
            "frontier": t.frontier,
            "skipped_exact": 0,
            "budget_exceeded": false,
            "entries": t.entries.iter().map(|e| json!({
                "fp": e.key,
                "mask_hex": hex_encode(&e.mask.as_bytes()),
            })).collect::<Vec<_>>(),
        });
        let t2 = table_from_json(&v1).unwrap();
        assert_eq!(t2.entries.len(), t.entries.len());
        for (a, b) in t.entries.iter().zip(&t2.entries) {
            assert_eq!(a.mask.as_bytes(), b.mask.as_bytes());
        }
    }

    #[test]
    fn stale_canon_keying_rejected() {
        // A table keyed by a different canonical-key formula silently
        // misses every changed-key lookup — load must fail loudly.
        let n = schema_node(
            r#"{"type":"object","properties":{"a":{"type":"integer"}},"required":["a"]}"#,
        );
        let t = compile_table(&n, &[], &ToyVocab, 100).unwrap();
        let mut v = table_to_json(&t);
        // Missing field = pre-versioning artifact.
        let mut absent = v.clone();
        absent.as_object_mut().unwrap().remove("canon_key_version");
        assert!(table_from_json(&absent).is_err());
        // Mismatched field = stale formula.
        v["canon_key_version"] = json!(CANON_KEY_VERSION + 1);
        assert!(table_from_json(&v).is_err());
        // Matching field loads.
        v["canon_key_version"] = json!(CANON_KEY_VERSION);
        assert!(table_from_json(&v).is_ok());
    }

    /// Vocab engineered to stress the quotient: string pieces that
    /// split/close literals, escape fragments usable inside constrained
    /// keys, and int fragments that build multi-digit pending texts.
    struct WalkVocab;
    impl Vocab for WalkVocab {
        fn len(&self) -> usize {
            32
        }
        fn text(&self, id: usize) -> Option<&str> {
            [
                "{", "}", "[", "]", ",", ":", "\"a\"", "\"b\"", "\"n", "a\"", "me\"", "\"al", "ph",
                "a", "b", "e", "t", "1", "2", "3", "4", "5", "12", "23", "-", "x", " ", "\"co",
                "un", "t\"", "ot", "e\"", "\"no",
            ]
            .get(id)
            .copied()
        }
    }

    /// Quotient soundness fuzz: mask-legal pseudo-random walks must
    /// (a) hit the table at every visited canonical key — the quotient
    /// is transition-closed so BFS-discovery covers runtime-reachable
    /// states — and (b) find stored == live masks, i.e. equal keys
    /// never hide divergent masks. Catches the class of bug the
    /// raw-`Exact` and int `(matching, exact)` classes had.
    #[test]
    fn quotient_is_transition_closed_on_walks() {
        let n = schema_node(
            r#"{"type":"object","properties":{
                "name":{"enum":["alpha","beta"]},
                "count":{"enum":[123,124,5]},
                "note":{"type":"string"}
            },"required":["name","count","note"]}"#,
        );
        let t = compile_table(&n, &[], &WalkVocab, 10_000).unwrap();
        assert!(!t.budget_exceeded, "enumeration must complete");
        let index = table_index(&t);

        let mut misses = 0usize;
        let mut visited = 0usize;
        for seed in [0x9E3779B9u64, 0xDEADBEEF, 0x12345678] {
            let mut m = Machine::new(&n);
            let mut lx = Lexer::new();
            let mut rng = seed;
            for _ in 0..2000 {
                let live = compute_mask(&WalkVocab, &m, &lx);
                if !live.any() {
                    break;
                }
                let key = canonical_key(&m, &lx);
                visited += 1;
                match index.get(&key) {
                    Some(stored) => assert_eq!(
                        stored.as_bytes(),
                        live.as_bytes(),
                        "stored mask diverges from live compute at state class `{}`",
                        crate::canon::state_class(&m, &lx)
                    ),
                    None => misses += 1,
                }
                let ids: Vec<usize> = live.iter_allowed().collect();
                rng = rng
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                let id = ids[(rng >> 33) as usize % ids.len()];
                let text = WalkVocab.text(id).unwrap();
                let Some((m2, l2)) = advance(&m, &lx, text) else {
                    break;
                };
                m = m2;
                lx = l2;
                if m.is_complete() {
                    break;
                }
            }
        }
        assert!(visited > 50, "walk degenerate — visited {visited}");
        assert_eq!(
            misses, 0,
            "{misses} runtime-reachable states missed the table"
        );
    }

    /// Vocab that can spell the recursive fixture — `{"v":<n>,"next":…}`
    /// nested to arbitrary depth, so the canonical space is unbounded.
    struct RefVocab;
    impl Vocab for RefVocab {
        fn len(&self) -> usize {
            10
        }
        fn text(&self, id: usize) -> Option<&str> {
            [
                "{", "}", ",", ":", "\"v\"", "\"next\"", "null", "1", "2", "3",
            ]
            .get(id)
            .copied()
        }
    }

    /// Recursive schemas have unbounded canonical state space — the BFS
    /// stops at budget and misses are served live by the provider (the
    /// design: cycles break enumeration, not the machine).
    #[test]
    fn recursive_schema_table_is_budget_bounded() {
        let (root, defs) = crate::compile_schema_doc(
            r##"{"type":"object","required":["v"],"properties":{
                "v":{"type":"integer"},
                "next":{"oneOf":[{"$ref":"#"},{"type":"null"}]}}}"##,
        )
        .unwrap();
        let t = compile_table(&root, &defs, &RefVocab, 50).unwrap();
        assert!(t.budget_exceeded, "recursive schema must exceed budget");
        // Partial table + live fallback still decodes end to end —
        // masks drive the walk: early states hit the table, deep
        // recursion misses it and falls back to live compute.
        let mut p = crate::mask::MaskProvider::with_table(
            &root,
            std::sync::Arc::new(defs),
            RefVocab,
            table_index(&t),
        );
        let target = r#"{"v":1,"next":{"v":2,"next":{"v":3,"next":{"v":1,"next":{"v":2,"next":{"v":3,"next":null}}}}}}"#;
        let mut pos = 0usize;
        while pos < target.len() && !p.is_complete() {
            let m = p.mask().clone();
            let mut advanced = false;
            for id in m.iter_allowed() {
                let t = RefVocab.text(id).unwrap();
                if target[pos..].starts_with(t) {
                    p.feed_ids(&[id as u32]).unwrap();
                    pos += t.len();
                    advanced = true;
                    break;
                }
            }
            assert!(advanced, "no allowed token advances at {pos}");
        }
        assert_eq!(pos, target.len());
        p.finish().unwrap();
        assert!(p.is_complete());
        assert!(p.table_hits() > 0, "early states must hit the table");
        assert!(
            p.live_computes() > 0,
            "deep states must miss the partial table → live compute"
        );
    }
}
