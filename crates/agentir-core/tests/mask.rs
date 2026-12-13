//! Mask-compiler tests — synthetic vocab exercising token/lexeme splits,
//! partial scalars, and dead-end rejection.

use agentir_core::mask::{MaskProvider, Vocab};
use agentir_core::{compile_schema, Node};

const PIECES: &[&str] = &[
    "{", "}", "[", "]", ":", ",", "\"", " ", "name", "age", "role", "level", "admin", "user",
    "adm", "in\"", "us\"", "er\"", "\"u", "ser\"", "na", "me\"", "\"name", "x", "1", "12", "-",
    "-1", "0", "2", "true", "1.5", "\":", "\"}", "a",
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
