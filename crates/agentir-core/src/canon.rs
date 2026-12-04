//! Canonical decode-state key — the quotient that makes mask-state
//! enumeration finite. Contract: docs/architecture/MASK_TABLE.md.
//!
//! `Machine` + `Lexer` fingerprints are exact but infinite for string
//! content (raw bytes accumulate unboundedly). The canonical key merges
//! lexer string states that provably have identical allowed-token sets:
//!
//! - `Any`     — machine admits any string here; content irrelevant
//! - `Prefix`  — escape-free raw that prefixes ≥1 candidate; kept exact
//!               because different prefixes admit different completions
//! - `Dead`    — escape-free raw prefixing no candidate; all futures die
//!               at close identically
//! - `Exact`   — escape-encoded raw; decoded-prefix tracking deferred,
//!               kept byte-exact (budget-capped upstream)
//!
//! Int-pending keeps its literal text: `"0"`/`"-0"` reject digit
//! continuations (leading-zero rule) where `"1"` accepts them, so int
//! states cannot be quotiented.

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
    let mut candidates = allowed.iter().filter_map(|a| match a {
        Allowed::Strings(v) => Some(v.iter().map(String::as_bytes)),
        _ => None,
    });
    let mut any_candidate = false;
    let mut is_prefix = false;
    for mut iter in candidates {
        for cand in iter {
            any_candidate = true;
            if cand.starts_with(raw) {
                is_prefix = true;
                break;
            }
        }
        if is_prefix {
            break;
        }
    }
    if !any_candidate {
        // String not admissible here at all — unreachable via valid masks;
        // Dead is the safe quotient (close always fails).
        return Cursor::Dead;
    }
    if raw.contains(&b'\\') {
        return Cursor::Exact(raw.to_vec());
    }
    if is_prefix {
        Cursor::Prefix(raw.to_vec())
    } else {
        Cursor::Dead
    }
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
            text.hash(&mut h);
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
        let mut m = Machine::new(&n);
        let mut lx = Lexer::new();
        lx.feed(b"0").unwrap();
        let k0 = canonical_key(&m, &lx);
        let mut lx2 = Lexer::new();
        lx2.feed(b"1").unwrap();
        assert_ne!(k0, canonical_key(&m, &lx2));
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
