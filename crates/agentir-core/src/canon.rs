//! Canonical decode-state key — the quotient that makes mask-state
//! enumeration finite. Contract: docs/architecture/MASK_TABLE.md.
//!
//! `Machine` + `Lexer` fingerprints are exact but infinite for string
//! content (raw bytes accumulate unboundedly). The canonical key merges
//! lexer string states that provably have identical allowed-token sets:
//!
//! Quotient classes for a pending string's *decoded* content:
//! `Any` (machine admits any string — content irrelevant),
//! `Prefix` (decoded prefix matches ≥1 candidate, kept byte-exact),
//! `Dead` (decoded prefix matches no candidate — futures die at close
//! identically). Decoded-prefix keying is what the machine actually
//! checks at the closing quote, so escaped raws merge correctly and the
//! family stays finite — bounded by candidate lengths or one `Dead`
//! class. A trailing incomplete escape is excluded from the decoded
//! prefix and keyed separately via the `StrEsc` position — for
//! `\uXXXX` the buffered hex DIGITS, not just the depth: the digits
//! bound the decodable interval, and interval-bounded admissibility
//! makes same-depth states with different digits mask-distinct. A
//! complete-but-unpaired high surrogate in the tail is keyed likewise
//! — it pins the pair's low-half admissibility.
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

/// Quotient class for a pending string's decoded content.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Cursor {
    /// Machine admits unconstrained strings at this position.
    Any,
    /// `AnyString` under `minLength`/`maxLength` — viability depends
    /// on the decoded length (max rejects overlong prefixes, min gates
    /// the closing quote), so the char count is the class.
    AnyLen(u32),
    /// `AnyString` under `pattern` — viability depends on the DFA
    /// state reached by the decoded prefix plus the length class
    /// (`0` when no length bound, `1+n` when bounded).
    Pat(u32, u32),
    /// Decoded prefix that is a prefix of ≥1 candidate.
    Prefix(Vec<u8>),
    /// Pending key under a map object — `(remaining suffixes of
    /// prefix-matched unwritten fields, per-pattern DFA states,
    /// additional-open)`. Bounded, unlike the raw key prefix (an open
    /// map admits arbitrary key text).
    MapKey(Vec<Vec<u8>>, Vec<u32>, bool),
    /// Decoded prefix matching no candidate.
    Dead,
}

/// Classify a pending string's decoded prefix against the candidate
/// strings the machine currently admits (`Allowed::Strings` entries;
/// `AnyString` short-circuits to `Cursor::Any`).
fn string_cursor(machine: &Machine, decoded: &[u8]) -> Cursor {
    let allowed = machine.allowed();
    // Map-key positions advertise `AnyString` but gate the *completed*
    // key — the bounded quotient is (remaining field-name suffixes,
    // per-pattern DFA states, additional-open); two prefixes with the
    // same tuple admit identical continuation masks.
    if let Some(c) = machine.map_key_cursor(decoded) {
        return if c.viable {
            Cursor::MapKey(c.field_rests, c.pattern_states, c.additional_open)
        } else {
            Cursor::Dead
        };
    }
    if allowed.iter().any(|a| matches!(a, Allowed::AnyString)) {
        if let Some(pat) = machine.str_pattern() {
            let state = pat.state_after(decoded);
            if !pat.state_viable(state) {
                // Prefix already excludes every match — no string
                // completes here; dead quotient.
                return Cursor::Dead;
            }
            let len_class = match machine.str_bounds() {
                Some((min, max)) if min > 0 || max.is_some() => (std::str::from_utf8(decoded)
                    .map(|t| t.chars().count())
                    .unwrap_or(decoded.len())
                    as u32)
                    .saturating_add(1),
                _ => 0,
            };
            return Cursor::Pat(state.as_usize() as u32, len_class);
        }
        if let Some((min, max)) = machine.str_bounds() {
            if min > 0 || max.is_some() {
                let n = std::str::from_utf8(decoded)
                    .map(|t| t.chars().count())
                    .unwrap_or(decoded.len()) as u32;
                return Cursor::AnyLen(n);
            }
        }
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
    if cands.iter().any(|c| c.starts_with(decoded)) {
        Cursor::Prefix(decoded.to_vec())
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
    /// `float_ok` distinguishes AnyInt (int-only future) from AnyNum
    /// (`.5`/`e3` continuations also viable).
    Zero { float_ok: bool },
    /// Unconstrained admission and text is ordinary digits — value
    /// irrelevant. `float_ok` distinguishes AnyInt from AnyNum.
    Any { float_ok: bool },
    /// AnyNum admitted and float syntax has begun (`.`/`e` present) —
    /// every well-shaped continuation is viable.
    FloatAny,
    /// Enum-number candidates only: sorted suffix each candidate still
    /// needs (`""` present = pending text completes a candidate). Int
    /// candidates contribute their decimal repr; float candidates their
    /// source repr — pending text prefixes either uniformly.
    Cands(Vec<String>),
    /// Bounds constrain the numeric expectation — viability is
    /// digit-text-dependent (`"9"` vs `"99"` under `maximum:50`), so
    /// the pending text itself is the class.
    Bounded(String),
}

/// Classify pending int `text` against what the machine admits —
/// mirrors `Machine::admits_int_prefix`'s candidate logic exactly.
fn int_cursor(machine: &Machine, text: &str) -> IntClass {
    // Bounded numeric expectations: mask viability depends on the
    // exact digits, so the quotient carries them verbatim.
    if machine.num_bounds().is_some() {
        return IntClass::Bounded(text.to_string());
    }
    if text == "-" {
        return IntClass::BareMinus;
    }
    let allowed = machine.allowed();
    let has_float = text.contains(['.', 'e', 'E']);
    let any_num = allowed.iter().any(|a| matches!(a, Allowed::AnyNum));
    let any_int = allowed.iter().any(|a| matches!(a, Allowed::AnyInt));
    if any_num {
        if has_float {
            return IntClass::FloatAny;
        }
        return if text == "0" || text == "-0" {
            IntClass::Zero { float_ok: true }
        } else {
            IntClass::Any { float_ok: true }
        };
    }
    if any_int && !has_float {
        // `0`/`-0` stay distinct: digit continuations die via the
        // leading-zero rule, unlike ordinary digits under AnyInt.
        return if text == "0" || text == "-0" {
            IntClass::Zero { float_ok: false }
        } else {
            IntClass::Any { float_ok: false }
        };
    }
    let cands: Vec<String> = allowed
        .iter()
        .flat_map(|a| match a {
            Allowed::Ints(v) => v.iter().map(i64::to_string).collect(),
            Allowed::Floats(v) => v.clone(),
            _ => Vec::new(),
        })
        .collect();
    // `-0` lexes to Int(0): normalize before prefix comparison.
    let cmp = if text == "-0" { "0" } else { text };
    let mut suffixes: Vec<String> = cands
        .iter()
        .filter_map(|c| c.strip_prefix(cmp).map(str::to_string))
        .collect();
    suffixes.sort_unstable();
    suffixes.dedup();
    IntClass::Cands(suffixes)
}

/// Quotient for a pending `true`/`false`/`null` literal — always
/// candidate-bounded, so the remaining-suffix set is the whole class
/// (max 3 literals × ≤5 chars; the empty set means dead).
fn lit_cursor(machine: &Machine, text: &str) -> Vec<String> {
    let mut suffixes: Vec<String> = machine
        .allowed()
        .iter()
        .flat_map(|a| match a {
            Allowed::Lits(v) => v.clone(),
            _ => Vec::new(),
        })
        .filter_map(|c| c.strip_prefix(text).map(str::to_string))
        .collect();
    suffixes.sort_unstable();
    suffixes.dedup();
    suffixes
}

/// Human-readable quotient-class tag for a `(machine, lexer)` state —
/// observability for table hit/miss analysis.
pub fn state_class(machine: &Machine, lexer: &Lexer) -> &'static str {
    match lexer.pending() {
        Pending::None => "clean",
        Pending::Int(text) => match int_cursor(machine, &text) {
            IntClass::BareMinus => "num-bare-minus",
            IntClass::Zero { .. } => "num-zero",
            IntClass::Any { .. } => "num-any",
            IntClass::FloatAny => "num-float-any",
            IntClass::Cands(..) => "num-cands",
            IntClass::Bounded(..) => "num-bounded",
        },
        Pending::Lit(_) => "lit",
        Pending::Str => {
            let dec = lexer.decoded_str_prefix().unwrap_or_default();
            match string_cursor(machine, &dec) {
                Cursor::Any | Cursor::AnyLen(_) => "str-any",
                Cursor::Pat(..) => "str-pat",
                Cursor::Prefix(_) => "str-prefix",
                Cursor::MapKey(..) => "str-mapkey",
                Cursor::Dead => "str-dead",
            }
        }
    }
}

/// Version of the [`canonical_key`] hashing contract — bumped whenever
/// ANY input to the key changes, including `Machine::fingerprint` (it
/// is hashed into every key) and the pending-lexeme components below.
/// Recorded in `.air` mask tables so a table compiled under a different
/// formula is rejected at load instead of silently missing every
/// changed-key lookup (a stale artifact once cost a debugging session:
/// every `Pending::Str` key mismatched, all str-pending lookups fell
/// back to live compute).
/// Version history:
///   1 — pre-versioning formula era (artifacts with no field)
///   2 — pending `\uXXXX` digits + unpaired high surrogate keyed
///       distinctly (post-`177bc9e`)
pub const CANON_KEY_VERSION: u32 = 2;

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
        Pending::Lit(text) => {
            3u8.hash(&mut h);
            lit_cursor(machine, &text).hash(&mut h);
        }
        Pending::Str => {
            2u8.hash(&mut h);
            let (raw, esc) = lexer.str_state().expect("Pending::Str implies str_state");
            // Completed body before any pending escape.
            let head = raw.len()
                - match esc {
                    StrEsc::Unicode(n) => 2 + n as usize,
                    StrEsc::Backslash => 1,
                    StrEsc::None => 0,
                };
            match esc {
                StrEsc::None => 0u8.hash(&mut h),
                StrEsc::Backslash => 1u8.hash(&mut h),
                // The buffered hex digits bound the decodable interval —
                // same-`n` states with different digits admit different
                // continuations, so `n` alone is not a valid key.
                StrEsc::Unicode(n) => {
                    2u8.hash(&mut h);
                    raw[raw.len() - n as usize..].hash(&mut h);
                }
            }
            // A complete-but-unpaired high surrogate in the tail pins
            // the pair's low-half admissibility — part of the mask
            // identity even when the decoded cursor merges the states.
            crate::mask::pending_high_surrogate(&raw[..head]).hash(&mut h);
            let dec = lexer.decoded_str_prefix().unwrap_or_default();
            string_cursor(machine, &dec).hash(&mut h);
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
    fn escape_raws_merge_by_decoded_prefix() {
        // `na` plain vs `n\u0061` escaped — same decoded prefix ("na",
        // a prefix of candidate "name") → same canonical key. The
        // decoded-prefix quotient keeps escaped string states finite
        // (see MASK_TABLE.md).
        let (m, mut lx) = at_key_string();
        lx.feed(b"na").unwrap();
        let k1 = canonical_key(&m, &lx);
        let mut lx2 = Lexer::new();
        let mut m2 = Machine::new(&obj_schema());
        for t in ["{", "\"n\\u0061"] {
            for l in lx2.feed(t.as_bytes()).unwrap() {
                m2.feed(&l).unwrap();
            }
        }
        assert_eq!(k1, canonical_key(&m2, &lx2), "decoded-equal raws merge");
        // A decoded prefix matching no candidate is Dead — distinct.
        let mut lx3 = Lexer::new();
        let mut m3 = Machine::new(&obj_schema());
        for t in ["{", "\"z"] {
            for l in lx3.feed(t.as_bytes()).unwrap() {
                m3.feed(&l).unwrap();
            }
        }
        assert_ne!(k1, canonical_key(&m3, &lx3), "distinct decoded content");
    }

    #[test]
    fn unicode_pending_digits_stay_distinct() {
        // Pending-escape digits bound the decodable interval — `\u0`
        // and `\uc` both sit at n=1 with the same decoded prefix, but
        // admit entirely different continuations. Keying by `n` alone
        // collided them: a mask computed for one interval was served to
        // the other (real decode-loop `lex: bad \u escape` on a token
        // the stale mask had admitted).
        let drive = |tail: &str| -> u64 {
            let mut m = Machine::new(&obj_schema());
            let mut lx = Lexer::new();
            for t in ["{", "\"", tail] {
                for l in lx.feed(t.as_bytes()).unwrap() {
                    m.feed(&l).unwrap();
                }
            }
            canonical_key(&m, &lx)
        };
        assert_ne!(drive("\\u0"), drive("\\uc"), "different hex digits");
        assert_eq!(drive("\\u0"), drive("\\u0"), "same digits merge");
        assert_ne!(drive("\\u00"), drive("\\u0"), "depth differs");
        // Committed high surrogates: \uD83D and \uD83E both decode to
        // unpaired placeholder triples (Dead cursor) — the committed
        // code point still pins different low-half admissibility.
        assert_ne!(
            drive("\\uD83D\\u"),
            drive("\\uD83E\\u"),
            "different committed high surrogates"
        );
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
        // "1" and "12" both match {123,124} but have different suffix
        // spaces — the transition-closed quotient keeps them distinct
        // (merging them was the soundness bug fixed 2026-12-10).
        assert_ne!(drive("1"), drive("12"));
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
