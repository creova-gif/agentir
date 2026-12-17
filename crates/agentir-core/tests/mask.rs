//! Mask-compiler tests — synthetic vocab exercising token/lexeme splits,
//! partial scalars, and dead-end rejection.

use agentir_core::mask::{MaskProvider, Vocab};
use agentir_core::{compile_schema, Node};

const PIECES: &[&str] = &[
    "{",
    "}",
    "[",
    "]",
    ":",
    ",",
    "\"",
    " ",
    "name",
    "age",
    "role",
    "level",
    "admin",
    "user",
    "adm",
    "in\"",
    "us\"",
    "er\"",
    "\"u",
    "ser\"",
    "na",
    "me\"",
    "\"name",
    "x",
    "1",
    "12",
    "-",
    "-1",
    "0",
    "2",
    "true",
    "1.5",
    "\":",
    "\"}",
    "a",
    "\\",
    "\\u",
    "u",
    "n",
    "6",
    "e",
    "b",
    "d",
    "8",
    "3",
    "f",
    "00",
    "0a",
    "\u{1F600}",
];

/// Tiny hand-built vocab: id → decoded text (all `Some` here).
struct ToyVocab {
    texts: Vec<String>,
}

impl ToyVocab {
    fn new() -> Self {
        Self {
            texts: PIECES.iter().map(|s| s.to_string()).collect(),
        }
    }
    fn id(&self, text: &str) -> usize {
        self.texts
            .iter()
            .position(|t| t == text)
            .unwrap_or_else(|| panic!("no token {text:?}"))
    }
}

impl Vocab for ToyVocab {
    fn len(&self) -> usize {
        self.texts.len()
    }
    fn text(&self, id: usize) -> Option<&str> {
        self.texts.get(id).map(String::as_str)
    }
}

const USER: &str = r#"{"type":"object","properties":{
    "name":{"type":"string"},
    "age":{"type":"integer"},
    "role":{"enum":["admin","user"]},
    "level":{"enum":[10,20]}
},"required":["name"]}"#;

fn node() -> Node {
    compile_schema(USER).unwrap()
}

fn allowed(p: &mut MaskProvider, _v: &ToyVocab) -> Vec<usize> {
    p.mask().iter_allowed().collect()
}

fn allowed_ids<V: Vocab>(p: &mut MaskProvider, _v: &V) -> Vec<usize> {
    p.mask().iter_allowed().collect()
}

#[test]
fn start_state_only_allows_object_open() {
    let v = ToyVocab::new();
    let n = node();
    let mut p = MaskProvider::new(&n, ToyVocab::new());
    let ids = allowed(&mut p, &v);
    assert!(ids.contains(&v.id("{")));
    // a bare string can never start an object document
    assert!(!ids.contains(&v.id("\"name")));
    assert!(!ids.contains(&v.id("name")));
    assert!(!ids.contains(&v.id("1")));
    assert!(!ids.contains(&v.id("true")));
    assert!(ids.contains(&v.id(" "))); // whitespace token is a no-op
}

#[test]
fn object_open_then_key_position() {
    let v = ToyVocab::new();
    let n = node();
    let mut p = MaskProvider::new(&n, ToyVocab::new());
    p.feed_text("{").unwrap();
    let ids = allowed(&mut p, &v);
    // field-name strings (whole or partial) allowed
    assert!(ids.contains(&v.id("\"")));
    assert!(ids.contains(&v.id("\"name")));
    // bare letters error at lex time outside a string
    assert!(!ids.contains(&v.id("na")));
    assert!(!ids.contains(&v.id("name")));
    // } not allowed: required "name" missing
    assert!(!ids.contains(&v.id("}")));
    assert!(!ids.contains(&v.id(",")));
}

#[test]
fn string_content_tokens_allowed_inside_string() {
    let v = ToyVocab::new();
    let n = node();
    let mut p = MaskProvider::new(&n, ToyVocab::new());
    p.feed_text("{\"").unwrap(); // open key string
    let ids = allowed(&mut p, &v);
    assert!(ids.contains(&v.id("name"))); // content bytes
    assert!(ids.contains(&v.id("na")));
    // `me"` would complete Str("me") — not a field → masked
    assert!(!ids.contains(&v.id("me\"")));
    // but after "na" content, `me"` completes "name" → allowed
    p.feed_text("na").unwrap();
    let ids = allowed(&mut p, &v);
    assert!(ids.contains(&v.id("me\"")));
}

#[test]
fn str_enum_value_position() {
    let v = ToyVocab::new();
    let n = node();
    let mut p = MaskProvider::new(&n, ToyVocab::new());
    p.feed_text("{\"name\":\"a\",\"role\":").unwrap();
    let ids = allowed(&mut p, &v);
    // string-open allowed; bare content letters are not (lexer error)
    assert!(ids.contains(&v.id("\"")));
    assert!(!ids.contains(&v.id("adm")));
    assert!(!ids.contains(&v.id("1"))); // role enum has no ints
    assert!(!ids.contains(&v.id("}")));

    // candidate-prefix pruning: `"ar` (direct feed, unreachable under the
    // mask) leaves "ar" extending no enum candidate — nothing can rescue
    // it, so the mask is empty: the dead end is fully exposed, not delayed
    // to the closing quote.
    p.feed_text("\"ar").unwrap();
    let ids = allowed(&mut p, &v);
    assert!(ids.is_empty());

    // fresh path: "admin" completes cleanly
    let n2 = node();
    let mut p2 = MaskProvider::new(&n2, ToyVocab::new());
    p2.feed_text("{\"name\":\"a\",\"role\":\"adm").unwrap();
    let ids = allowed(&mut p2, &v);
    assert!(ids.contains(&v.id("in\""))); // → Str("admin") ∈ enum
    assert!(!ids.contains(&v.id("er\""))); // → Str("adm er"?) no: "adm"+"er" = "admer" ∉ enum
}

#[test]
fn integer_position_and_prefix_rules() {
    let v = ToyVocab::new();
    let n = node();
    let mut p = MaskProvider::new(&n, ToyVocab::new());
    p.feed_text("{\"name\":\"a\",\"age\":").unwrap();
    let ids = allowed(&mut p, &v);
    assert!(ids.contains(&v.id("1")));
    assert!(ids.contains(&v.id("12")));
    assert!(ids.contains(&v.id("-")));
    assert!(ids.contains(&v.id("-1")));
    assert!(!ids.contains(&v.id("1.5"))); // float → lexer error
    assert!(!ids.contains(&v.id("\""))); // string inadmissible at int position
    assert!(!ids.contains(&v.id("true")));
}

#[test]
fn int_enum_prefix_prunes() {
    let v = ToyVocab::new();
    let n = node();
    let mut p = MaskProvider::new(&n, ToyVocab::new());
    p.feed_text("{\"name\":\"a\",\"level\":").unwrap();
    let ids = allowed(&mut p, &v);
    // enum [10,20]: "1" prefixes "10", "2" prefixes "20"
    assert!(ids.contains(&v.id("1")));
    assert!(ids.contains(&v.id("2")));
    assert!(!ids.contains(&v.id("12"))); // "12" prefixes neither
    assert!(!ids.contains(&v.id("0")));
    assert!(!ids.contains(&v.id("-"))); // no negative candidates
}

#[test]
fn string_position_trap_rejected() {
    // After a complete field value the machine expects , or } — a `"`
    // token would open a string that can never complete validly.
    let v = ToyVocab::new();
    let n = node();
    let mut p = MaskProvider::new(&n, ToyVocab::new());
    p.feed_text("{\"name\":\"a\"").unwrap();
    let ids = allowed(&mut p, &v);
    assert!(!ids.contains(&v.id("\"")));
    assert!(!ids.contains(&v.id("\"name")));
    assert!(ids.contains(&v.id(",")));
    assert!(ids.contains(&v.id("}"))); // required name satisfied → close ok
}

#[test]
fn trailing_comma_blocks_close() {
    let v = ToyVocab::new();
    let n = node();
    let mut p = MaskProvider::new(&n, ToyVocab::new());
    p.feed_text("{\"name\":\"a\",").unwrap();
    let ids = allowed(&mut p, &v);
    assert!(!ids.contains(&v.id("}")));
    assert!(ids.contains(&v.id("\"")));
}

#[test]
fn multi_lexeme_token_allowed() {
    let v = ToyVocab::new();
    let n = node();
    let mut p = MaskProvider::new(&n, ToyVocab::new());
    p.feed_text("{\"name").unwrap(); // pending: inside key string "name
    let ids = allowed(&mut p, &v);
    // token `":` closes the string AND emits colon — both valid
    assert!(ids.contains(&v.id("\":")));
}

#[test]
fn complete_document_empties_mask() {
    let n = node();
    let mut p = MaskProvider::new(&n, ToyVocab::new());
    p.feed_text("{\"name\":\"a\"}").unwrap();
    assert!(p.is_complete());
    assert!(!p.mask().any());
}

#[test]
fn incomplete_output_contract() {
    use agentir_core::DecodeError;
    let n = node();

    // premature end mid-document → IncompleteOutput
    let mut p = MaskProvider::new(&n, ToyVocab::new());
    p.feed_text("{\"name\":\"a\",\"age\":").unwrap();
    assert!(matches!(
        p.finish(),
        Err(DecodeError::IncompleteOutput { .. })
    ));

    // mid-string pending lexeme → IncompleteOutput
    let mut p2 = MaskProvider::new(&n, ToyVocab::new());
    p2.feed_text("{\"nam").unwrap();
    assert!(matches!(
        p2.finish(),
        Err(DecodeError::IncompleteOutput { .. })
    ));

    // complete document → Ok
    let mut p3 = MaskProvider::new(&n, ToyVocab::new());
    p3.feed_text("{\"name\":\"a\"}").unwrap();
    assert!(p3.finish().is_ok());
}

#[test]
fn feed_text_rejects_invalid() {
    let n = node();
    let mut p = MaskProvider::new(&n, ToyVocab::new());
    assert!(p.feed_text("{").is_ok());
    assert!(p.feed_text("}").is_err()); // } with required missing → DeadEnd
}

#[test]
fn trailing_comma_dead_end() {
    let v = ToyVocab::new();
    let n = node();

    // All declared fields used → at ObjNext the comma promises a further key
    // that can never arrive: admitting it would step into a state with no
    // legal continuation. The mask must gate the comma on remaining fields.
    let mut p = MaskProvider::new(&n, ToyVocab::new());
    p.feed_text("{\"name\":\"a\",\"age\":1,\"role\":\"admin\",\"level\":10")
        .unwrap();
    let ids = allowed(&mut p, &v);
    assert!(ids.contains(&v.id("}")));
    assert!(!ids.contains(&v.id(",")));
    // and the lexer rejects it outright — no dead state is reachable
    assert!(p.feed_text(",").is_err());

    // With unused fields remaining the comma stays admissible.
    let mut p2 = MaskProvider::new(&n, ToyVocab::new());
    p2.feed_text("{\"name\":\"a\",\"age\":1").unwrap();
    let ids = allowed(&mut p2, &v);
    assert!(ids.contains(&v.id(",")));
    assert!(ids.contains(&v.id("}")));
}

#[test]
fn literal_prefix_tokens_admitted() {
    // Vocab pieces that split `true`/`false`/`null` mid-literal.
    const LIT_PIECES: &[&str] = &[
        "t", "tr", "tru", "true", "f", "fal", "false", "n", "nu", "nul", "null", "u", "ue", "x",
    ];
    struct LitVocab {
        texts: Vec<String>,
    }
    impl Vocab for LitVocab {
        fn len(&self) -> usize {
            self.texts.len()
        }
        fn text(&self, id: usize) -> Option<&str> {
            self.texts.get(id).map(String::as_str)
        }
    }
    let v = LitVocab {
        texts: LIT_PIECES.iter().map(|s| s.to_string()).collect(),
    };
    let id = |t: &str| v.texts.iter().position(|x| x == t).unwrap();

    // boolean: t*/f* pieces viable, n*/x not
    let n = compile_schema(r#"{"type":"boolean"}"#).unwrap();
    let mut p = MaskProvider::new(
        &n,
        LitVocab {
            texts: LIT_PIECES.iter().map(|s| s.to_string()).collect(),
        },
    );
    let ids = allowed_ids(&mut p, &v);
    for t in ["t", "tr", "tru", "true", "f", "fal", "false"] {
        assert!(ids.contains(&id(t)), "boolean should admit {t:?}");
    }
    for t in ["n", "nu", "nul", "null", "x"] {
        assert!(!ids.contains(&id(t)), "boolean must not admit {t:?}");
    }

    // after feeding "tr", only pieces that *extend* the pending buffer
    // toward `true` stay viable — "tr"+token must itself be a valid
    // prefix or completion. "true" is rejected: "trtrue" is malformed.
    p.feed_text("tr").unwrap();
    let ids = allowed_ids(&mut p, &v);
    for t in ["u", "ue"] {
        assert!(ids.contains(&id(t)), "pending `tr` should admit {t:?}");
    }
    for t in [
        "t", "tr", "tru", "true", "f", "fal", "false", "n", "nu", "nul", "null", "x",
    ] {
        assert!(!ids.contains(&id(t)), "pending `tr` must not admit {t:?}");
    }
    p.feed_text("ue").unwrap(); // completes `true`
    assert!(p.feed_text("x").is_err());
}

#[test]
fn numeric_bounds_mask_digit_continuations() {
    let v = ToyVocab::new();
    // {"type":"integer","minimum":10,"maximum":15}
    let n = compile_schema(r#"{"type":"integer","minimum":10,"maximum":15}"#).unwrap();
    let mut p = MaskProvider::new(&n, ToyVocab::new());
    p.feed_text("1").unwrap(); // pending "1"
    let ids = allowed(&mut p, &v);
    // "10" and "12" stay in range; "112" exceeds 15; "-1" is below 10.
    assert!(ids.contains(&v.id("0")), "pending 1 + 0 → 10 in [10,15]");
    assert!(ids.contains(&v.id("2")), "pending 1 + 2 → 12 in [10,15]");
    assert!(!ids.contains(&v.id("12")), "pending 1 + 12 → 112 > 15");
    assert!(!ids.contains(&v.id("-")), "pending 1 + - malformed");
    p.feed_text("2").unwrap(); // pending "12" — in range, no digit can extend
    let ids = allowed(&mut p, &v);
    for t in ["0", "1", "12", "2", "-1", "1.5"] {
        assert!(!ids.contains(&v.id(t)), "pending 12 + {t} leaves [10,15]");
    }
    assert!(ids.contains(&v.id(" ")), "ws leaves pending 12 completable");
}

#[test]
fn string_length_bounds_mask() {
    let v = ToyVocab::new();
    // minLength:2, maxLength:2 — exactly two chars
    let n = compile_schema(r#"{"type":"string","minLength":2,"maxLength":2}"#).unwrap();
    let mut p = MaskProvider::new(&n, ToyVocab::new());
    p.feed_text("\"a").unwrap(); // pending "a" (1 char)
    let ids = allowed(&mut p, &v);
    // `"` would complete a 1-char string — below minLength.
    assert!(!ids.contains(&v.id("\"")), "close under minLength masked");
    // "na" pushes the pending string to 3 chars — over maxLength.
    assert!(
        !ids.contains(&v.id("na")),
        "extension over maxLength masked"
    );
    // "x" keeps it at 2 chars — still pending, viable.
    assert!(ids.contains(&v.id("x")));
    p.feed_text("x").unwrap(); // pending "ax" (2 chars)
    let ids = allowed(&mut p, &v);
    assert!(ids.contains(&v.id("\"")), "close at exactly minLen..maxLen");
    assert!(!ids.contains(&v.id("x")), "any char exceeds maxLength");
}

#[test]
fn pattern_prunes_string_continuations() {
    // `[a-z]+` (unanchored contains): digit prefixes can still complete
    // (e.g. "1a"), but the closing quote stays blocked until a match exists.
    let id = |t: &str| PIECES.iter().position(|x| *x == t).unwrap();
    let n = compile_schema(r#"{"type":"string","pattern":"[a-z]+"}"#).unwrap();
    let mut p = MaskProvider::new(&n, ToyVocab::new());

    p.feed_text("\"").unwrap(); // open quote -- pending ""
    let ids = allowed(&mut p, &ToyVocab::new());
    assert!(
        !ids.contains(&id("\"")),
        "empty string violates `+` -- close blocked"
    );
    assert!(ids.contains(&id("a")));
    assert!(ids.contains(&id("1"))); // "1a" still reachable

    p.feed_text("1").unwrap(); // pending "1"
    let ids = allowed(&mut p, &ToyVocab::new());
    assert!(
        !ids.contains(&id("\"")),
        "pending `1` has no match -- close blocked"
    );
    assert!(ids.contains(&id("a")), "`1a` still reachable");

    p.feed_text("a").unwrap(); // pending "1a" -- contains a match
    let ids = allowed(&mut p, &ToyVocab::new());
    assert!(ids.contains(&id("\"")), "`1a` matches -- close viable");

    p.feed_text("\"").unwrap(); // close -> feed-time exact check passes
}

#[test]
fn pattern_dead_prefix_prunes_all_continuations() {
    // `^a+$`: pending "1b" can never match (anchored at start), so the
    // whole continuation set is dead.
    let id = |t: &str| PIECES.iter().position(|x| *x == t).unwrap();
    let n = compile_schema(r#"{"type":"string","pattern":"^a+$"}"#).unwrap();
    let mut p = MaskProvider::new(&n, ToyVocab::new());
    p.feed_text("\"").unwrap();
    let ids = allowed(&mut p, &ToyVocab::new());
    assert!(ids.contains(&id("a")));
    assert!(!ids.contains(&id("1")), "`1` can't anchor `^a+$`");
    p.feed_text("a").unwrap();
    let ids = allowed(&mut p, &ToyVocab::new());
    assert!(ids.contains(&id("\"")), "`a` is complete -- close ok");
    assert!(!ids.contains(&id("1")), "`a1` leaves the anchored run");
}

// ----- map-key prefix viability -----

#[test]
fn map_key_prefix_viability_gates_continuations() {
    let v = ToyVocab::new();
    // Pattern-routed map, closed — keys must start "x-".
    let n = compile_schema(
        r#"{"type":"object","patternProperties":{"^x-":{"type":"integer"}},
            "additionalProperties":false}"#,
    )
    .unwrap();
    let mut p = MaskProvider::new(&n, ToyVocab::new());
    p.feed_text("{\"").unwrap();
    // Empty pending: 'x' opens a viable key; 'na' cannot reach `^x-`.
    let ids = allowed(&mut p, &v);
    assert!(ids.contains(&v.id("x")));
    assert!(!ids.contains(&v.id("na")));
    p.feed_text("x").unwrap();
    let ids = allowed(&mut p, &v);
    assert!(ids.contains(&v.id("-"))); // "x-" still alive
    p.feed_text("-").unwrap();
    p.feed_text("a").unwrap();
    // Key "x-a" matches `^x-` — `":"` completes key+colon; `me"` also
    // completes a key ("x-ame") that still matches; `"}"` dies because
    // `}` can't follow the key without a colon.
    let ids = allowed(&mut p, &v);
    assert!(ids.contains(&v.id("\":")));
    assert!(ids.contains(&v.id("me\"")));
    assert!(!ids.contains(&v.id("\"}")));

    // A pending key that can reach nothing masks every token.
    let mut p = MaskProvider::new(&n, ToyVocab::new());
    p.feed_text("{\"").unwrap();
    p.feed_text("na").unwrap();
    assert!(allowed(&mut p, &v).is_empty());
}

#[test]
fn open_map_keys_all_viable() {
    let v = ToyVocab::new();
    let n = compile_schema(r#"{"type":"object","additionalProperties":true}"#).unwrap();
    let mut p = MaskProvider::new(&n, ToyVocab::new());
    p.feed_text("{\"").unwrap();
    p.feed_text("na").unwrap();
    let ids = allowed(&mut p, &v);
    assert!(ids.contains(&v.id("me\""))); // completes key "name"
    assert!(ids.contains(&v.id("-")));
    // Named-field prefixes stay viable under an open map too.
    let n = compile_schema(
        r#"{"type":"object","properties":{"name":{"type":"string"}},
            "additionalProperties":true}"#,
    )
    .unwrap();
    let mut p = MaskProvider::new(&n, ToyVocab::new());
    p.feed_text("{\"").unwrap();
    p.feed_text("na").unwrap();
    assert!(allowed(&mut p, &v).contains(&v.id("me\"")));
}

// ----- \uXXXX escapes inside candidate-bounded strings -----
//
// The mask must look INSIDE a pending escape, not just at the decoded
// prefix: `decoded_str_prefix` drops the trailing partial escape, so a
// one-token check alone admits hex digits whose every completion can
// never reach a candidate char — the string then starves at the next
// token (real decode-loop crash: `lex: bad \u escape`).

#[test]
fn unicode_escape_in_key_prunes_hex_to_candidates() {
    let v = ToyVocab::new();
    let n = node(); // keys: name / age / role / level
    let mut p = MaskProvider::new(&n, ToyVocab::new());
    p.feed_text("{\"").unwrap();
    // Both escape-entry forms stay viable — `\u006e` can spell "name".
    let ids = allowed(&mut p, &v);
    assert!(ids.contains(&v.id("\\")));
    assert!(ids.contains(&v.id("\\u")));
    p.feed_text("\\u").unwrap();
    // n=0: only '0' reaches a candidate char ('a'=0x61, 'n'=0x6E).
    let ids = allowed(&mut p, &v);
    assert!(ids.contains(&v.id("0")));
    assert!(ids.contains(&v.id("00"))); // multi-digit piece: [\u0000,\u00FF]
    assert!(!ids.contains(&v.id("a"))); // [\uA000,\uAFFF] — dead
    assert!(!ids.contains(&v.id("0a"))); // [\u0A00,\u0AFF] — dead
    assert!(!ids.contains(&v.id("f")));
    assert!(!ids.contains(&v.id("name"))); // non-hex lexes error
    p.feed_text("0").unwrap();
    // \u0_: still only '0' — 0x61/0x6E < 0x100.
    let ids = allowed(&mut p, &v);
    assert!(ids.contains(&v.id("0")));
    assert!(!ids.contains(&v.id("6")));
    p.feed_text("0").unwrap();
    // \u00_: '6' → [\u0060,\u006F] contains both candidates.
    let ids = allowed(&mut p, &v);
    assert!(ids.contains(&v.id("6")));
    assert!(!ids.contains(&v.id("0")));
    p.feed_text("6").unwrap();
    // \u006_: '1' → 'a' (age), 'e' → 'n' (name); everything else dead.
    let ids = allowed(&mut p, &v);
    assert!(ids.contains(&v.id("1")));
    assert!(ids.contains(&v.id("e")));
    assert!(!ids.contains(&v.id("0")));
    assert!(!ids.contains(&v.id("f")));
    p.feed_text("e").unwrap();
    // Escape decoded to 'n' — plain text continues "na…".
    let ids = allowed(&mut p, &v);
    assert!(ids.contains(&v.id("a"))); // "na" extends "name"
    assert!(!ids.contains(&v.id("me\""))); // "nme" reaches nothing
}

#[test]
fn unicode_escape_dead_end_exposes_empty_mask() {
    let v = ToyVocab::new();
    let n = node();
    let mut p = MaskProvider::new(&n, ToyVocab::new());
    p.feed_text("{\"").unwrap();
    p.feed_text("\\u").unwrap();
    // Regression: 'a' as first hex digit dead-ends — every \uaXXX
    // completion lands in U+A000..U+AFFF, which no key starts with. The
    // mask must refuse it immediately, not one token later.
    assert!(!allowed(&mut p, &v).contains(&v.id("a")));
    // Drive past the mask to the poisoned state: the dead end is fully
    // exposed (empty mask), not deferred to the closing quote.
    p.feed_text("a").unwrap();
    p.feed_text("a").unwrap();
    assert!(allowed(&mut p, &v).is_empty());
}

#[test]
fn backslash_escape_in_key_converges_to_viable_escapes() {
    let v = ToyVocab::new();
    let n = node();
    let mut p = MaskProvider::new(&n, ToyVocab::new());
    p.feed_text("{\"").unwrap();
    p.feed_text("\\").unwrap();
    // After `\`: `u` keeps the \uXXXX path to 'a'/'n' alive. Every fixed
    // escape decodes to a char no key starts with (\n→0x0A, \b→0x08,
    // \"→'"', \\→'\'), and non-escape chars error at lex time.
    let ids = allowed(&mut p, &v);
    assert!(ids.contains(&v.id("u")));
    // `\\u` here means escape `\\` + literal 'u' — not an escape start.
    assert!(!ids.contains(&v.id("\\u")));
    assert!(!ids.contains(&v.id("n")));
    assert!(!ids.contains(&v.id("b")));
    assert!(!ids.contains(&v.id("f")));
    assert!(!ids.contains(&v.id("\"")));
    assert!(!ids.contains(&v.id("\\")));
    assert!(!ids.contains(&v.id("0"))); // \0 is not a JSON escape
}

#[test]
fn surrogate_pair_escape_reaches_supplementary_enum() {
    let v = ToyVocab::new();
    // 😀 = U+1F600 — encodable only as the pair \uD83D\uDE00.
    let n = compile_schema(
        r#"{"type":"object","properties":{"e":{"enum":["😀"]}},
            "required":["e"]}"#,
    )
    .unwrap();
    let mut p = MaskProvider::new(&n, ToyVocab::new());
    p.feed_text("{\"e\":\"").unwrap();
    let ids = allowed(&mut p, &v);
    assert!(ids.contains(&v.id("\u{1F600}"))); // literal token viable too
    assert!(ids.contains(&v.id("\\u")));
    p.feed_text("\\u").unwrap();
    // High half must be 0xD83D: first digit 'd' only.
    let ids = allowed(&mut p, &v);
    assert!(ids.contains(&v.id("d")));
    assert!(!ids.contains(&v.id("0")));
    p.feed_text("d").unwrap();
    let ids = allowed(&mut p, &v);
    assert!(ids.contains(&v.id("8"))); // [\uD800,\uD8FF] ∋ 0xD83D
    assert!(!ids.contains(&v.id("0")));
    p.feed_text("8").unwrap();
    let ids = allowed(&mut p, &v);
    assert!(ids.contains(&v.id("3"))); // [\uD830,\uD83F] ∋ 0xD83D
    p.feed_text("3").unwrap();
    let ids = allowed(&mut p, &v);
    assert!(ids.contains(&v.id("d"))); // [\uD83D,\uD83D] exact
    assert!(!ids.contains(&v.id("e"))); // 0xD83E is a lone high surrogate
    p.feed_text("d").unwrap();
    // High half complete. Only the low-half escape continues — a literal
    // emoji can't pair, and closing now would strand a lone surrogate.
    let ids = allowed(&mut p, &v);
    assert!(ids.contains(&v.id("\\u")));
    assert!(!ids.contains(&v.id("\u{1F600}")));
    assert!(!ids.contains(&v.id("\"")));
    p.feed_text("\\u").unwrap();
    // Low half must be 0xDE00: 'd','e','0','0' is the only path.
    let ids = allowed(&mut p, &v);
    assert!(ids.contains(&v.id("d")));
    assert!(!ids.contains(&v.id("0")));
    p.feed_text("d").unwrap();
    let ids = allowed(&mut p, &v);
    assert!(ids.contains(&v.id("e"))); // [\uDE00,\uDEFF]
    p.feed_text("e").unwrap();
    let ids = allowed(&mut p, &v);
    assert!(ids.contains(&v.id("0"))); // [\uDE00,\uDE0F]
    p.feed_text("0").unwrap();
    let ids = allowed(&mut p, &v);
    assert!(ids.contains(&v.id("0"))); // [\uDE00,\uDE00] exact
    p.feed_text("0").unwrap();
    // Pair complete — the string is exactly "😀"; closing quote now legal.
    let ids = allowed(&mut p, &v);
    assert!(ids.contains(&v.id("\"")));
}

#[test]
fn unicode_escape_in_pattern_string_bounds_by_interval() {
    let v = ToyVocab::new();
    // ^[a-z]+$ — escapes must decode inside a-z or the string dead-ends.
    let n = compile_schema(
        r#"{"type":"object","properties":{"code":{"type":"string","pattern":"^[a-z]+$"}},
            "required":["code"]}"#,
    )
    .unwrap();
    let mut p = MaskProvider::new(&n, ToyVocab::new());
    p.feed_text("{\"code\":\"").unwrap();
    p.feed_text("\\u00").unwrap();
    // \u00_: '6' → [\u0060,\u006F] and '7' → [\u0070,\u007F] both
    // intersect a-z; '0' → [\u0000,\u000F] is all control chars — dead.
    let ids = allowed(&mut p, &v);
    assert!(ids.contains(&v.id("6")));
    assert!(!ids.contains(&v.id("0")));
    assert!(!ids.contains(&v.id("a"))); // \u00aX — above 0x7F, dead
    p.feed_text("6").unwrap();
    // \u006_: digits 1-F land in a-o; '0' → '`' (0x60) fails ^[a-z].
    let ids = allowed(&mut p, &v);
    assert!(ids.contains(&v.id("1")));
    assert!(ids.contains(&v.id("f")));
    assert!(!ids.contains(&v.id("0")));
    // A pending escape whose whole interval misses a-z starves NOW.
    let mut p = MaskProvider::new(&n, ToyVocab::new());
    p.feed_text("{\"code\":\"").unwrap();
    p.feed_text("\\u009").unwrap();
    assert!(allowed(&mut p, &v).is_empty()); // [\u0090,\u009F] — all dead
}

/// Regression: real-decode trajectories must be served by the compiled
/// mask table — a provider fed token-by-token (the runtime path) should
/// hit table keys at every state, including mid-string `str-prefix`
/// positions. Found via mlx-lm decode: all str-prefix lookups missed
/// the artifact's table (~45% of steps fell back to live compute).
#[test]
fn table_serves_runtime_str_prefix_states() {
    use agentir_core::table::{compile_table, table_index};
    // Minimal vocab that can reach mid-key and mid-enum-value
    // prefix positions (string pieces split inside the lexemes).
    struct PrefixVocab;
    impl Vocab for PrefixVocab {
        fn len(&self) -> usize {
            12
        }
        fn text(&self, id: usize) -> Option<&str> {
            [
                "{", "}", ":", ",", "\"", "\"na", "me\"", "ag", "e\"", "\"adm", "in\"", "x",
            ]
            .get(id)
            .copied()
        }
    }
    let n = node();
    let table = compile_table(&n, &[], &PrefixVocab, 10_000).unwrap();
    assert!(!table.budget_exceeded, "enumeration must complete");
    let index = table_index(&table);
    let mut p = MaskProvider::with_table(&n, std::sync::Arc::new(Vec::new()), PrefixVocab, index);
    // Drive into key-prefix and enum-value-prefix positions — the
    // states real decoding visits between token boundaries.
    for piece in ["{", "\"na", "me\"", ":", "\"adm", "in\""] {
        p.feed_text(piece).unwrap();
        p.mask();
    }
    assert_eq!(
        p.live_computes(),
        0,
        "runtime-reachable str-prefix states missed the table"
    );
}
