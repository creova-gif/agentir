//! Canonical decode-state key — the quotient that makes mask-state
//! enumeration finite. Contract: docs/architecture/MASK_TABLE.md.
//!
//! `Machine` + `Lexer` fingerprints are exact but infinite for string
//! content (raw bytes accumulate unboundedly). The canonical key merges
//! lexer string states that provably have identical allowed-token sets:
//!
//! Quotient classes for a pending string's buffered content:
//! `Any` (machine admits any string — content irrelevant),
//! `Prefix` (escape-free raw prefixing ≥1 candidate, kept exact),
//! `Dead` (escape-free raw prefixing no candidate — futures die at
//! close identically), `Exact` (escape-encoded raw, byte-exact).
//!
//! Int-pending is quotiented by *viability class*, not literal text:
//! what a pending integer's future allowed-set depends on is (a) lexer
//! shape — bare `-`, leading-zero `0`/`-0` (digit continuations die),
//! or ordinary digits; (b) `Allowed::AnyInt` vs enum candidates — with
//! `AnyInt` the value is irrelevant to the machine; (c) for enum
//! candidates, which candidates still prefix-match, and whether the
//! pending text already *is* a candidate (a closer completes it).
//! Two pending texts in the same class have identical allowed-token
//! sets. Exact-text keying made integer states infinite (`"1"`, `"12"`,
//! `"123"`… are all distinct) and blew the enumeration budget — see
//! MASK_TABLE.md residual risks.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use crate::lexer::{Lexer, Pending, StrEsc};
use crate::machine::{Allowed, Machine};

/// Quotient class for a pending string's buffered content.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Cursor {
    /// Machine admits unconstrained strings at this position.
    Any,
    /// Escape-free raw bytes that are a prefix of ≥1 candidate.
    Prefix(Vec<u8>),
    /// Escape-free raw bytes prefixing no candidate.
    Dead,
    /// Escape-encoded raw — kept byte-exact.
    Exact(Vec<u8>),
}

/// Classify a pending string's content against the candidate strings the
/// machine currently admits (`Allowed::Strings` entries; `AnyString`
/// short-circuits to `Cursor::Any`).
fn string_cursor(machine: &Machine, raw: &[u8]) -> Cursor {
    let allowed = machine.allowed();
    if allowed.iter().any(|a| matches!(a, Allowed::AnyString)) {
        return Cursor::Any;
    }
    let cands: Vec<&[u8]> = allowed
        .iter()
        .flat_map(|a| match a {
            Allowed::Strings(v) => v.iter().map(|s| s.as_bytes()).collect::<Vec<_>>(),
            _ => Vec::new(),
        })
        .collect();
    if cands.is_empty() {
        // String not admissible here at all — unreachable via valid masks;
        // Dead is the safe quotient (close always fails).
        return Cursor::Dead;
    }
    if raw.contains(&b'\\') {
        return Cursor::Exact(raw.to_vec());
    }
    if cands.iter().any(|c| c.starts_with(raw)) {
        Cursor::Prefix(raw.to_vec())
    } else {
        Cursor::Dead
    }
}

/// Viability class for a pending integer's literal text — see module
/// docs. Hashed into the canonical key in place of the raw text.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum IntClass {
    /// Bare `-`: only digit continuations viable (no value yet).
    BareMinus,
    /// `0` or `-0`: digit continuations rejected (leading-zero rule).
    Zero,
    /// `AnyInt` admitted and text is ordinary digits — value irrelevant.
    Any,
    /// Enum-int candidates only: (sorted still-matching candidates,
    /// whether pending text already equals one).
    Cands(Vec<i64>, bool),
}

/// Classify pending int `text` against what the machine admits —
/// mirrors `mask::int_admissible`'s candidate logic exactly.
fn int_cursor(machine: &Machine, text: &str) -> IntClass {
    if text == "-" {
        return IntClass::BareMinus;
    }
    if text == "0" || text == "-0" {
        // Zero class only applies when AnyInt would otherwise merge;
        // for candidate ints the Cands class below captures it via
        // matching ("0" prefix-matches candidate 0 distinctly).
        let allowed = machine.allowed();
        if allowed.iter().any(|a| matches!(a, Allowed::AnyInt)) {
            return IntClass::Zero;
        }
    }
    let allowed = machine.allowed();
    let any_int = allowed.iter().any(|a| matches!(a, Allowed::AnyInt));
    if any_int {
        return IntClass::Any;
    }
    let cands: Vec<i64> = allowed
        .iter()
        .flat_map(|a| match a {
            Allowed::Ints(v) => v.to_vec(),
            _ => Vec::new(),
        })
        .collect();
    let cmp = if text == "-0" { "0" } else { text };
    let mut matching: Vec<i64> = cands
        .iter()
        .copied()
        .filter(|c| c.to_string().starts_with(cmp))
        .collect();
    matching.sort_unstable();
    matching.dedup();
    // "-0" normalizes to 0 for value comparison.
    let val = if text == "-0" {
        Some(0)
    } else {
        text.parse::<i64>().ok()
    };
    let exact = val.map(|v| cands.contains(&v)).unwrap_or(false);
    IntClass::Cands(matching, exact)
}

/// True when this state's canonical class is byte-exact: a constrained
/// string position whose buffered raw contains an escape. These states
/// form an unbounded family (every content byte is a new key) — spec
/// MASK_TABLE.md caps them out of table enumeration; runtime falls back
/// to live `compute_mask`, which is always exact.
pub fn is_exact_escape_state(machine: &Machine, lexer: &Lexer) -> bool {
    if !matches!(lexer.pending(), Pending::Str) {
        return false;
    }
    let Some((raw, _)) = lexer.str_state() else {
        return false;
    };
    raw.contains(&b'\\')
        && !machine
            .allowed()
            .iter()
            .any(|a| matches!(a, Allowed::AnyString))
}

/// Canonical fingerprint of `(machine, lexer)` — the mask-cache and
/// mask-table key. Two states with equal keys have identical
/// allowed-token sets (see module docs for the quotient argument).
pub fn canonical_key(machine: &Machine, lexer: &Lexer) -> u64 {
    let mut h = DefaultHasher::new();
    machine.fingerprint().hash(&mut h);
    match lexer.pending() {
        Pending::None => 0u8.hash(&mut h),
        Pending::Int(text) => {
            1u8.hash(&mut h);
            int_cursor(machine, &text).hash(&mut h);
        }
        Pending::Str => {
            2u8.hash(&mut h);
            let (raw, esc) = lexer.str_state().expect("Pending::Str implies str_state");
            match esc {
                StrEsc::None => 0u8.hash(&mut h),
                StrEsc::Backslash => 1u8.hash(&mut h),
                StrEsc::Unicode(n) => {
                    2u8.hash(&mut h);
                    n.hash(&mut h);
                }
            }
            string_cursor(machine, raw).hash(&mut h);
        }
    }
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::Node;
    use crate::machine::Lexeme;

    fn obj_schema() -> Node {
        // {"type":"object","properties":{"name":{"type":"string"},"age":{"type":"integer"}},"required":["name","age"]}
        crate::compile_schema(
            r#"{"type":"object","properties":{"name":{"type":"string"},"age":{"type":"integer"}},"required":["name","age"]}"#,
        )
        .unwrap()
    }

    /// Drive (machine, lexer) to just inside an object-key string.
    fn at_key_string() -> (Machine, Lexer) {
        let mut m = Machine::new(&obj_schema());
        let mut lx = Lexer::new();
        for t in ["{", "\""] {
            for l in lx.feed(t.as_bytes()).unwrap() {
                m.feed(&l).unwrap();
            }
        }
        (m, lx)
    }

    #[test]
    fn any_string_collapses_contents() {
        // Schema: {"type":"object","properties":{"bio":{"type":"string"}},"required":["bio"]}
        let n = crate::compile_schema(
            r#"{"type":"object","properties":{"bio":{"type":"string"}},"required":["bio"]}"#,
        )
        .unwrap();
        let mut m = Machine::new(&n);
        let mut lx = Lexer::new();
        for t in ["{", "\"bio\"", ":", "\""] {
            for l in lx.feed(t.as_bytes()).unwrap() {
                m.feed(&l).unwrap();
            }
        }
        // Two different string contents must canonicalize identically.
        let mut lx2 = lx.clone();
        lx2.feed(b"hello world").unwrap();
        assert_eq!(canonical_key(&m, &lx), canonical_key(&m, &lx2));
    }

    #[test]
    fn prefix_states_stay_distinct() {
        let (m, mut lx) = at_key_string();
        lx.feed(b"n").unwrap();
        let k_n = canonical_key(&m, &lx);
        let mut lx2 = Lexer::new();
        let mut m2 = Machine::new(&obj_schema());
        for t in ["{", "\"na"] {
            for l in lx2.feed(t.as_bytes()).unwrap() {
                m2.feed(&l).unwrap();
            }
        }
        let k_na = canonical_key(&m2, &lx2);
        assert_ne!(k_n, k_na, "\"n\" and \"na\" must not merge");
    }

    #[test]
    fn dead_prefixes_collapse() {
        let (m, mut lx) = at_key_string();
        lx.feed(b"x").unwrap();
        let k_x = canonical_key(&m, &lx);
        let mut lx2 = Lexer::new();
        let mut m2 = Machine::new(&obj_schema());
        for t in ["{", "\"xyzw"] {
            for l in lx2.feed(t.as_bytes()).unwrap() {
                m2.feed(&l).unwrap();
            }
        }
        assert_eq!(k_x, canonical_key(&m2, &lx2), "dead prefixes merge");
    }

    #[test]
    fn escape_raw_stays_exact() {
        let (m, mut lx) = at_key_string();
        lx.feed(b"a\\n").unwrap(); // raw contains backslash escape
        let k1 = canonical_key(&m, &lx);
        let mut lx2 = Lexer::new();
        let mut m2 = Machine::new(&obj_schema());
        for t in ["{", "\"a\\t"] {
            for l in lx2.feed(t.as_bytes()).unwrap() {
                m2.feed(&l).unwrap();
            }
        }
        assert_ne!(k1, canonical_key(&m2, &lx2), "escape raws stay exact");
    }

    #[test]
    fn int_pending_keeps_text() {
        let n = crate::compile_schema(r#"{"type":"integer"}"#).unwrap();
        let m = Machine::new(&n);
        let mut lx = Lexer::new();
        lx.feed(b"0").unwrap();
        let k0 = canonical_key(&m, &lx);
        let mut lx2 = Lexer::new();
        lx2.feed(b"1").unwrap();
        assert_ne!(k0, canonical_key(&m, &lx2));
    }

    fn at_int() -> (Machine, Lexer) {
        // {"type":"object","properties":{"age":{"type":"integer"}},"required":["age"]}
        // driven to just inside the age value.
        let n = crate::compile_schema(
            r#"{"type":"object","properties":{"age":{"type":"integer"}},"required":["age"]}"#,
        )
        .unwrap();
        let mut m = Machine::new(&n);
        let mut lx = Lexer::new();
        for t in ["{", "\"age\"", ":"] {
            for l in lx.feed(t.as_bytes()).unwrap() {
                m.feed(&l).unwrap();
            }
        }
        (m, lx)
    }

    #[test]
    fn any_int_prefixes_collapse() {
        let (m, mut lx) = at_int();
        lx.feed(b"1").unwrap();
        let k1 = canonical_key(&m, &lx);
        let (_, mut lx3) = at_int();
        lx3.feed(b"12").unwrap();
        let (m3, _) = at_int();
        // "1" and "12" are both ordinary AnyInt prefixes → same class.
        assert_eq!(
            k1,
            canonical_key(&m3, &lx3),
            "AnyInt prefixes must collapse"
        );
    }

    #[test]
    fn zero_and_minus_zero_merge_under_any_int() {
        let (m, mut lx) = at_int();
        lx.feed(b"0").unwrap();
        let k0 = canonical_key(&m, &lx);
        let (m2, mut lx2) = at_int();
        lx2.feed(b"-0").unwrap();
        assert_eq!(k0, canonical_key(&m2, &lx2));
    }

    #[test]
    fn enum_int_prefix_vs_exact_stay_distinct() {
        // {"type":"object","properties":{"n":{"enum":[123,124]}},"required":["n"]}
        let n = crate::compile_schema(
            r#"{"type":"object","properties":{"n":{"enum":[123,124]}},"required":["n"]}"#,
        )
        .unwrap();
        let drive = |text: &str| {
            let mut m = Machine::new(&n);
            let mut lx = Lexer::new();
            for t in ["{", "\"n\"", ":", text] {
                for l in lx.feed(t.as_bytes()).unwrap() {
                    m.feed(&l).unwrap();
                }
            }
            canonical_key(&m, &lx)
        };
        // "12" prefix-matches {123,124} but is not a candidate;
        // "123" is itself a candidate — different allowed sets.
        assert_ne!(drive("12"), drive("123"));
        // "12" and "124"-prefix... "124" IS a candidate → distinct too.
        assert_ne!(drive("12"), drive("124"));
        // Two non-exact prefixes of the same candidate set merge:
        // not constructible here ("1" matches both, "12" matches both —
        // actually both match {123,124} and neither is exact → merge).
        assert_eq!(drive("1"), drive("12"));
    }

    #[test]
    fn clean_states_use_plain_fingerprint() {
        let n = obj_schema();
        let m = Machine::new(&n);
        let lx = Lexer::new();
        // Same inputs → same key; different machine → different key.
        assert_eq!(canonical_key(&m, &lx), canonical_key(&m, &Lexer::new()));
        let mut m2 = m.clone();
        m2.feed(&Lexeme::LBrace).unwrap();
        assert_ne!(canonical_key(&m, &lx), canonical_key(&m2, &lx));
    }
}
