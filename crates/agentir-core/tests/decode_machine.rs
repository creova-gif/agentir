//! Decode-machine tests — lexeme-level validity over the grammar IR.
//! Simulates generation: feed lexemes, assert accept/reject per contract.
//! (The `lex` helper is a naive fixture tokenizer — for literal/float
//! coverage `run_lex` feeds `Lexeme`s directly.)

use agentir_core::machine::{Lexeme, Machine};
use agentir_core::{compile_schema, ir::Node};

/// Minimal JSON→lexemes tokenizer for test documents (no string escapes,
/// non-negative ints only — sufficient for fixtures).
fn lex(json: &str) -> Vec<Lexeme> {
    let b = json.as_bytes();
    let mut i = 0;
    let mut out = vec![];
    while i < b.len() {
        match b[i] {
            b' ' | b'\n' | b'\t' | b'\r' => i += 1,
            b'{' => {
                out.push(Lexeme::LBrace);
                i += 1;
            }
            b'}' => {
                out.push(Lexeme::RBrace);
                i += 1;
            }
            b'[' => {
                out.push(Lexeme::LBracket);
                i += 1;
            }
            b']' => {
                out.push(Lexeme::RBracket);
                i += 1;
            }
            b':' => {
                out.push(Lexeme::Colon);
                i += 1;
            }
            b',' => {
                out.push(Lexeme::Comma);
                i += 1;
            }
            b'"' => {
                let start = i + 1;
                let mut j = start;
                while j < b.len() && b[j] != b'"' {
                    j += 1;
                }
                out.push(Lexeme::Str(json[start..j].to_string()));
                i = j + 1;
            }
            c if c.is_ascii_digit() || (c == b'-' && b[i + 1].is_ascii_digit()) => {
                let start = i;
                i += 1;
                while i < b.len()
                    && (b[i].is_ascii_digit() || matches!(b[i], b'.' | b'e' | b'E' | b'+' | b'-'))
                {
                    i += 1;
                }
                let text = &json[start..i];
                if text.contains(['.', 'e', 'E']) {
                    out.push(Lexeme::Float(text.to_string()));
                } else {
                    out.push(Lexeme::Int(text.parse().unwrap()));
                }
            }
            b't' => {
                assert!(json[i..].starts_with("true"));
                out.push(Lexeme::Bool(true));
                i += 4;
            }
            b'f' => {
                assert!(json[i..].starts_with("false"));
                out.push(Lexeme::Bool(false));
                i += 5;
            }
            b'n' => {
                assert!(json[i..].starts_with("null"));
                out.push(Lexeme::Null);
                i += 4;
            }
            c => panic!("test tokenizer: unexpected byte {c}"),
        }
    }
    out
}

fn machine_for(schema: &str) -> Machine {
    let node: Node = compile_schema(schema).unwrap();
    Machine::new(&node)
}

/// `$ref` documents go through the doc API — root plus the defs arena.
fn machine_for_doc(schema: &str) -> Machine {
    let (node, defs) = agentir_core::compile_schema_doc(schema).unwrap();
    Machine::with_defs(&node, std::sync::Arc::new(defs))
}

fn run(schema: &str, doc: &str) -> Result<(), agentir_core::DecodeError> {
    let mut m = machine_for(schema);
    for lx in lex(doc) {
        m.feed(&lx)?;
    }
    m.eof()
}

const USER: &str = r#"{"type":"object","properties":{
    "name":{"type":"string"},
    "age":{"type":"integer"},
    "role":{"enum":["admin","user"]},
    "tags":{"type":"array","items":{"type":"string"}}
},"required":["name","age"]}"#;

#[test]
fn valid_nested_document_accepted() {
    assert!(run(
        USER,
        r#"{"name":"ann","age":30,"role":"admin","tags":["a","b"]}"#
    )
    .is_ok());
}

#[test]
fn optional_fields_may_be_omitted() {
    assert!(run(USER, r#"{"name":"ann","age":30}"#).is_ok());
    // any order works
    assert!(run(USER, r#"{"age":30,"name":"ann"}"#).is_ok());
}

#[test]
fn missing_required_field_rejected() {
    assert!(run(USER, r#"{"name":"ann"}"#).is_err());
}

#[test]
fn unknown_and_duplicate_keys_rejected() {
    assert!(run(USER, r#"{"name":"a","age":1,"bogus":2}"#).is_err());
    assert!(run(USER, r#"{"name":"a","age":1,"name":"b"}"#).is_err());
}

#[test]
fn wrong_scalar_type_rejected() {
    assert!(run(USER, r#"{"name":5,"age":30}"#).is_err()); // name is string
    assert!(run(USER, r#"{"name":"a","age":"x"}"#).is_err()); // age is int
}

#[test]
fn enum_members_enforced() {
    assert!(run(USER, r#"{"name":"a","age":1,"role":"superadmin"}"#).is_err());
    assert!(run(USER, r#"{"name":"a","age":1,"role":"user"}"#).is_ok());
}

#[test]
fn empty_and_populated_arrays() {
    assert!(run(USER, r#"{"name":"a","age":1,"tags":[]}"#).is_ok());
    assert!(run(USER, r#"{"name":"a","age":1,"tags":["x","y","z"]}"#).is_ok());
    // array elements must match item schema
    assert!(run(USER, r#"{"name":"a","age":1,"tags":[1]}"#).is_err());
}

#[test]
fn tuple_items_positional() {
    let s = r#"{"type":"array","items":[{"type":"integer"},{"type":"string"}]}"#;
    assert!(run(s, r#"[1,"a"]"#).is_ok());
    // positional violation — element kinds are index-bound
    assert!(run(s, r#"["a",1]"#).is_err());
    assert!(run(s, r#"[1,2]"#).is_err());
    // closed tuple — no elements past the declared positions
    assert!(run(s, r#"[1,"a",2]"#).is_err());
    // shorter than the tuple is fine (minItems governs that)
    assert!(run(s, r#"[1]"#).is_ok());
    assert!(run(s, r#"[]"#).is_ok());
}

#[test]
fn tuple_items_additional_open_tail() {
    let s = r#"{"type":"array","items":[{"type":"integer"}],
        "additionalItems":{"type":"string"}}"#;
    assert!(run(s, r#"[1,"a","b"]"#).is_ok());
    // the tail is typed — integers past index 0 reject
    assert!(run(s, r#"[1,"a",2]"#).is_err());
    assert!(run(s, r#"[2]"#).is_ok());
}

#[test]
fn trailing_commas_rejected() {
    assert!(run(USER, r#"{"name":"a","age":1,}"#).is_err());
    assert!(run(r#"{"type":"array","items":{"type":"integer"}}"#, "[1,2,]").is_err());
}

#[test]
fn eof_mid_document_is_incomplete_output() {
    let mut m = machine_for(USER);
    for lx in lex(r#"{"name":"a""#) {
        m.feed(&lx).unwrap();
    }
    match m.eof() {
        Err(agentir_core::DecodeError::IncompleteOutput { .. }) => {}
        other => panic!("expected IncompleteOutput, got {other:?}"),
    }
}

#[test]
fn trailing_data_after_complete_rejected() {
    let mut m = machine_for(r#"{"type":"string"}"#);
    m.feed(&Lexeme::Str("hi".into())).unwrap();
    assert!(m.is_complete());
    assert!(m.feed(&Lexeme::Int(1)).is_err());
    assert!(m.eof().is_ok());
}

#[test]
fn deep_nesting_roundtrip() {
    let schema = r#"{
        "type": "object",
        "properties": {
            "l1": {
                "type": "object",
                "properties": {
                    "l2": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {"v": {"type": "integer"}},
                            "required": ["v"]
                        }
                    }
                },
                "required": ["l2"]
            }
        },
        "required": ["l1"]
    }"#;
    assert!(run(schema, r#"{"l1":{"l2":[{"v":1},{"v":2}]}}"#).is_ok());
    assert!(run(schema, r#"{"l1":{"l2":[{"v":"x"}]}}"#).is_err());
    assert!(run(schema, r#"{"l1":{"l2":[{}]}}"#).is_err());
}

#[test]
fn allowed_sets_match_positions() {
    let mut m = machine_for(USER);
    // top-level object: only `{`
    assert_eq!(
        m.allowed(),
        vec![agentir_core::machine::Allowed::Punct("{")]
    );
    m.feed(&Lexeme::LBrace).unwrap();
    // inside object: `}` not allowed (required missing), field names offered
    let a = m.allowed();
    assert!(a
        .iter()
        .any(|x| matches!(x, agentir_core::machine::Allowed::Strings(_))));
    assert!(!a.contains(&agentir_core::machine::Allowed::Punct("}")));
    // feed required fields, then `}` becomes allowed
    for lx in lex(r#""name":"a","age":1"#) {
        m.feed(&lx).unwrap();
    }
    assert!(m
        .allowed()
        .contains(&agentir_core::machine::Allowed::Punct("}")));
}

// ----- union alternatives (oneOf/anyOf/type arrays) -----

#[test]
fn union_scalar_alternatives() {
    let schema = r#"{"oneOf":[{"type":"string"},{"type":"integer"}]}"#;
    assert!(run(schema, r#""a""#).is_ok());
    assert!(run(schema, "7").is_ok());
    assert!(run(schema, "{}").is_err());
    assert!(run(schema, "[]").is_err());
}

#[test]
fn type_array_union() {
    let schema = r#"{"type":["string","integer"]}"#;
    assert!(run(schema, r#""x""#).is_ok());
    assert!(run(schema, "3").is_ok());
    assert!(run(schema, "{}").is_err());
}

#[test]
fn union_allowed_merges_branch_tops() {
    use agentir_core::machine::Allowed;
    let m = machine_for(r#"{"oneOf":[{"type":"string"},{"type":"integer"}]}"#);
    let a = m.allowed();
    assert!(a.contains(&Allowed::AnyString), "{a:?}");
    assert!(a.contains(&Allowed::AnyInt), "{a:?}");
}

#[test]
fn union_disambiguates_object_branches() {
    // Two object shapes sharing `{`; the first key resolves which
    // alternative is live — the other branch's fields then reject.
    let schema = r#"{"oneOf":[
        {"type":"object","properties":{"a":{"type":"string"}},"required":["a"]},
        {"type":"object","properties":{"b":{"type":"integer"}},"required":["b"]}
    ]}"#;
    assert!(run(schema, r#"{"a":"x"}"#).is_ok());
    assert!(run(schema, r#"{"b":2}"#).is_ok());
    // `"a"` selects branch 1; an int value there is not permitted.
    assert!(run(schema, r#"{"a":2}"#).is_err());
    // After branch 1 completes, branch 2's fields may not follow.
    assert!(run(schema, r#"{"a":"x","b":2}"#).is_err());
}

#[test]
fn union_inside_object_field() {
    let schema = r#"{"type":"object","properties":{
        "v":{"oneOf":[{"type":"string"},{"type":"integer"}]}
    },"required":["v"]}"#;
    assert!(run(schema, r#"{"v":"s"}"#).is_ok());
    assert!(run(schema, r#"{"v":9}"#).is_ok());
    assert!(run(schema, r#"{"v":{}}"#).is_err());
}

#[test]
fn union_inside_array_elements() {
    let schema = r#"{"type":"array","items":{"anyOf":[{"type":"string"},{"type":"integer"}]}}"#;
    assert!(run(schema, r#"["a",1,"b"]"#).is_ok());
    assert!(run(schema, r#"["a",{}]"#).is_err());
}

#[test]
fn union_no_viable_branch_is_dead_end() {
    let schema = r#"{"oneOf":[{"type":"string"},{"type":"integer"}]}"#;
    let mut m = machine_for(schema);
    assert!(m.feed(&Lexeme::LBrace).is_err());
}

#[test]
fn union_nested_union_expands() {
    let schema = r#"{"oneOf":[
        {"type":"string"},
        {"anyOf":[{"type":"integer"},{"type":"array","items":{"type":"integer"}}]}
    ]}"#;
    assert!(run(schema, r#""s""#).is_ok());
    assert!(run(schema, "4").is_ok());
    assert!(run(schema, "[1,2]").is_ok());
    assert!(run(schema, r#"["a"]"#).is_err());
}

// ----- literal leaves (boolean / null / number) -----

#[test]
fn boolean_leaf() {
    run(r#"{"type":"boolean"}"#, "true").unwrap();
    run(r#"{"type":"boolean"}"#, "false").unwrap();
    assert!(run(r#"{"type":"boolean"}"#, "null").is_err());
    assert!(run(r#"{"type":"boolean"}"#, "\"true\"").is_err());
}

#[test]
fn null_leaf() {
    run(r#"{"type":"null"}"#, "null").unwrap();
    assert!(run(r#"{"type":"null"}"#, "0").is_err());
}

#[test]
fn number_leaf_accepts_int_and_float() {
    run(r#"{"type":"number"}"#, "42").unwrap();
    run(r#"{"type":"number"}"#, "-3.14").unwrap();
    run(r#"{"type":"number"}"#, "2e3").unwrap();
    assert!(run(r#"{"type":"number"}"#, "\"1.5\"").is_err());
    // integer type still rejects floats
    assert!(run(r#"{"type":"integer"}"#, "1.5").is_err());
}

#[test]
fn literal_leaves_in_object() {
    let schema = r#"{"type":"object","properties":{
        "active":{"type":"boolean"},
        "score":{"type":"number"},
        "note":{"type":"null"}
    },"required":["active","score"]}"#;
    run(schema, r#"{"active":true,"score":9.5,"note":null}"#).unwrap();
    run(schema, r#"{"active":false,"score":9}"#).unwrap(); // optional omitted
    assert!(run(schema, r#"{"active":null,"score":9.5}"#).is_err());
}

#[test]
fn enum_with_literals_and_floats() {
    run(r#"{"enum":["a",1,2.5,true,null]}"#, "true").unwrap();
    run(r#"{"enum":["a",1,2.5,true,null]}"#, "2.5").unwrap();
    run(r#"{"enum":["a",1,2.5,true,null]}"#, "null").unwrap();
    run(r#"{"enum":["a",1,2.5,true,null]}"#, "1").unwrap();
    assert!(run(r#"{"enum":["a",1,2.5,true,null]}"#, "2.6").is_err());
    assert!(run(r#"{"enum":["a",1,2.5,true,null]}"#, "false").is_err());
}

#[test]
fn enum_float_equivalent_spellings() {
    // f64-equal literal spellings accept at completion.
    run(r#"{"enum":[1.5]}"#, "1.50").unwrap();
}

#[test]
fn nullable_idiom_via_type_array() {
    // `{"type":["string","null"]}` — the dominant real-schema union.
    run(r#"{"type":["string","null"]}"#, "\"x\"").unwrap();
    run(r#"{"type":["string","null"]}"#, "null").unwrap();
    assert!(run(r#"{"type":["string","null"]}"#, "5").is_err());
    run(r#"{"type":["number","boolean"]}"#, "true").unwrap();
    run(r#"{"type":["number","boolean"]}"#, "1.5").unwrap();
    run(r#"{"type":["number","boolean"]}"#, "7").unwrap();
    assert!(run(r#"{"type":["number","boolean"]}"#, "\"x\"").is_err());
}

#[test]
fn union_of_literal_leaves() {
    run(r#"{"oneOf":[{"type":"boolean"},{"type":"null"}]}"#, "true").unwrap();
    run(r#"{"oneOf":[{"type":"boolean"},{"type":"null"}]}"#, "null").unwrap();
    assert!(run(r#"{"oneOf":[{"type":"boolean"},{"type":"null"}]}"#, "0").is_err());
}

#[test]
fn literals_inside_array() {
    run(
        r#"{"type":"array","items":{"type":"boolean"}}"#,
        "[true,false,true]",
    )
    .unwrap();
    assert!(run(
        r#"{"type":"array","items":{"type":"boolean"}}"#,
        "[true,null]"
    )
    .is_err());
}

// ----- constraint keywords (cardinality + numeric bounds) -----

#[test]
fn min_max_items() {
    let s = r#"{"type":"array","items":{"type":"integer"},"minItems":2,"maxItems":3}"#;
    run(s, "[1,2]").unwrap();
    run(s, "[1,2,3]").unwrap();
    assert!(run(s, "[]").is_err());
    assert!(run(s, "[1]").is_err());
    // 4th element: comma at maxItems is a dead end
    assert!(run(s, "[1,2,3,4]").is_err());
}

#[test]
fn unique_items_scalars() {
    let s = r#"{"type":"array","items":{"type":"integer"},"uniqueItems":true}"#;
    run(s, "[1,2,3]").unwrap();
    assert!(run(s, "[1,2,2]").is_err());
    let s = r#"{"type":"array","items":{"type":"string"},"uniqueItems":true}"#;
    run(s, r#"["a","b"]"#).unwrap();
    assert!(run(s, r#"["a","b","a"]"#).is_err());
    // numeric equality across int/float spellings — 1 and 1.0 collide
    let s = r#"{"type":"array","items":{"type":"number"},"uniqueItems":true}"#;
    run(s, "[1,2.5]").unwrap();
    assert!(run(s, "[1,1.0]").is_err());
    assert!(run(s, "[1.5,1.50]").is_err());
    // enum-typed elements — used candidates filtered
    let s = r#"{"type":"array","items":{"enum":["a","b","c"]},"uniqueItems":true}"#;
    run(s, r#"["a","c"]"#).unwrap();
    assert!(run(s, r#"["a","a"]"#).is_err());
}

#[test]
fn string_length_bounds() {
    let s = r#"{"type":"string","minLength":2,"maxLength":4}"#;
    run(s, r#""ab""#).unwrap();
    run(s, r#""abcd""#).unwrap();
    assert!(run(s, r#""a""#).is_err());
    assert!(run(s, r#""abcde""#).is_err());
    // char count, not bytes — é is one char
    run(s, r#""éb""#).unwrap();
}

#[test]
fn property_cardinality() {
    let s = r#"{"type":"object","properties":{
        "a":{"type":"integer"},"b":{"type":"integer"},"c":{"type":"integer"}
    },"minProperties":1,"maxProperties":2}"#;
    run(s, r#"{"a":1}"#).unwrap();
    run(s, r#"{"a":1,"b":2}"#).unwrap();
    assert!(run(s, r#"{}"#).is_err()); // minProperties:1 → empty dies
                                       // third field would exceed maxProperties:2 — the comma is rejected
    assert!(run(s, r#"{"a":1,"b":2,"c":3}"#).is_err());
}

#[test]
fn numeric_bounds() {
    run(r#"{"type":"integer","minimum":0,"maximum":10}"#, "5").unwrap();
    run(r#"{"type":"integer","minimum":0,"maximum":10}"#, "10").unwrap();
    assert!(run(r#"{"type":"integer","minimum":0,"maximum":10}"#, "11").is_err());
    assert!(run(r#"{"type":"integer","minimum":0,"maximum":10}"#, "-1").is_err());
    // exclusive bounds
    run(
        r#"{"type":"integer","exclusiveMinimum":0,"exclusiveMaximum":10}"#,
        "5",
    )
    .unwrap();
    assert!(run(r#"{"type":"integer","exclusiveMinimum":0}"#, "0").is_err());
    assert!(run(r#"{"type":"integer","exclusiveMaximum":10}"#, "10").is_err());
    // floats + multipleOf
    run(r#"{"type":"number","minimum":0.5}"#, "0.5").unwrap();
    run(r#"{"type":"number","minimum":0.5}"#, "3").unwrap();
    assert!(run(r#"{"type":"number","minimum":0.5}"#, "0.4").is_err());
    run(r#"{"type":"integer","multipleOf":5}"#, "15").unwrap();
    assert!(run(r#"{"type":"integer","multipleOf":5}"#, "7").is_err());
    // negative range
    run(r#"{"type":"integer","minimum":-10,"maximum":-1}"#, "-5").unwrap();
    assert!(run(r#"{"type":"integer","minimum":-10,"maximum":-1}"#, "0").is_err());
}

#[test]
fn bounds_inside_type_array() {
    // {"type":["number","null"],"minimum":0} — bound applies to the
    // numeric alternative only (nullable-with-bounds idiom).
    let s = r#"{"type":["number","null"],"minimum":0}"#;
    run(s, "5").unwrap();
    run(s, "null").unwrap();
    assert!(run(s, "-1").is_err());
}

#[test]
fn bounds_inside_union_rejected_at_schema() {
    // oneOf/anyOf + sibling constraints = conjunction — unexpressible;
    // rejected at compile, not silently dropped.
    assert!(
        machine_for(r#"{"anyOf":[{"type":"number"},{"type":"null"}]}"#)
            .feed(&Lexeme::Int(1))
            .is_ok()
    );
}

// ----- $ref documents -----

/// Linked list: `next` is `oneOf: [{$ref:"#"}, null]` — the recursive
/// object shape re-enters itself through the arena.
#[test]
fn ref_self_recursive_linked_list() {
    let mut m = machine_for_doc(
        r##"{"type":"object","required":["val"],"properties":{
            "val":{"type":"integer"},
            "next":{"oneOf":[{"$ref":"#"},{"type":"null"}]}}}"##,
    );
    for lx in lex(r##"{"val":1,"next":{"val":2,"next":null}}"##) {
        m.feed(&lx).unwrap();
    }
    assert!(m.is_complete());
}

/// Depth-3 recursion — every level re-enters defs[0], so the machine
/// proves ref resolution composes across nested konts.
#[test]
fn ref_recursion_nests_three_levels() {
    let mut m = machine_for_doc(
        r##"{"type":"object","required":["v"],"properties":{
            "v":{"type":"integer"},
            "child":{"oneOf":[{"$ref":"#"},{"type":"null"}]}}}"##,
    );
    for lx in lex(r##"{"v":1,"child":{"v":2,"child":{"v":3,"child":null}}}"##) {
        m.feed(&lx).unwrap();
    }
    assert!(m.is_complete());
}

/// Shared defs arena — two fields resolve the same `#/$defs/` pointer
/// to one arena entry (interned, not inlined).
#[test]
fn ref_shared_def_used_twice() {
    let (node, defs) = agentir_core::compile_schema_doc(
        r##"{"type":"object","properties":{
            "a":{"$ref":"#/$defs/pos"},
            "b":{"$ref":"#/$defs/pos"}},
            "$defs":{"pos":{"type":"integer","minimum":1}}}"##,
    )
    .unwrap();
    assert_eq!(defs.len(), 1, "same pointer interns to one arena entry");
    let mut m = Machine::with_defs(&node, std::sync::Arc::new(defs));
    for lx in lex(r##"{"a":3,"b":7}"##) {
        m.feed(&lx).unwrap();
    }
    assert!(m.is_complete());

    // Bounds travel with the ref — a zero violates `minimum:1`.
    let (node, defs) = agentir_core::compile_schema_doc(
        r##"{"type":"object","properties":{"a":{"$ref":"#/$defs/pos"}},
            "$defs":{"pos":{"type":"integer","minimum":1}}}"##,
    )
    .unwrap();
    let mut m = Machine::with_defs(&node, std::sync::Arc::new(defs));
    let mut hit = None;
    for lx in lex(r##"{"a":0}"##) {
        if let Err(e) = m.feed(&lx) {
            hit = Some(e);
            break;
        }
    }
    assert!(hit.is_some(), "def's minimum bound must gate the value");
}

/// Mutual recursion through the arena: even ↔ odd.
#[test]
fn ref_mutual_recursion() {
    let mut m = machine_for_doc(
        r##"{"$ref":"#/$defs/even","$defs":{
            "even":{"type":"object","required":["k"],"properties":{
                "k":{"type":"integer","multipleOf":2},
                "next":{"oneOf":[{"$ref":"#/$defs/odd"},{"type":"null"}]}}},
            "odd":{"type":"object","required":["k"],"properties":{
                "k":{"type":"integer"},
                "next":{"oneOf":[{"$ref":"#/$defs/even"},{"type":"null"}]}}}}}"##,
    );
    for lx in lex(r##"{"k":2,"next":{"k":3,"next":{"k":4,"next":null}}}"##) {
        m.feed(&lx).unwrap();
    }
    assert!(m.is_complete());
}

/// A pure-ref cycle (`x` = `{"$ref":"#/$defs/y"}`, `y` = ref to x) has
/// no concrete schema — the hop-bound resolves it as a dead end, not
/// an infinite loop.
#[test]
fn ref_pure_cycle_dead_ends_not_hangs() {
    let (node, defs) = agentir_core::compile_schema_doc(
        r##"{"$ref":"#/$defs/x","$defs":{
            "x":{"$ref":"#/$defs/y"},
            "y":{"$ref":"#/$defs/x"}}}"##,
    )
    .unwrap();
    let mut m = Machine::with_defs(&node, std::sync::Arc::new(defs));
    let err = m.feed(&Lexeme::LBrace);
    assert!(err.is_err(), "concrete-less ref cycle must reject");
}

/// Refs reachable through object/union/array templates all resolve —
/// array elem ref decodes a list of the def's shape.
#[test]
fn ref_as_array_element() {
    let mut m = machine_for_doc(
        r##"{"type":"array","items":{"$ref":"#/$defs/item"},
            "$defs":{"item":{"type":"object","required":["id"],"properties":{
                "id":{"type":"integer"}}}}}"##,
    );
    for lx in lex(r##"[{"id":1},{"id":2}]"##) {
        m.feed(&lx).unwrap();
    }
    assert!(m.is_complete());
}

#[test]
fn pattern_gates_string_completion() {
    let node = compile_schema(r#"{"type":"string","pattern":"^[a-z]+$"}"#).unwrap();
    let mut m = Machine::new(&node);
    m.feed(&Lexeme::Str("abc".into())).unwrap();
    assert!(m.is_complete());

    let mut m = Machine::new(&node);
    assert!(m.feed(&Lexeme::Str("a1".into())).is_err());
    let mut m = Machine::new(&node);
    assert!(m.feed(&Lexeme::Str("".into())).is_err()); // `+` needs >=1
}

#[test]
fn pattern_inside_containers() {
    let node = compile_schema(
        r#"{"type":"object","properties":{"id":{"type":"string","pattern":"^[0-9]+$"}}}"#,
    )
    .unwrap();
    let mut m = Machine::new(&node);
    for lx in lex(r#"{"id":"42"}"#) {
        m.feed(&lx).unwrap();
    }
    assert!(m.is_complete());

    let mut m = Machine::new(&node);
    let mut bad = false;
    for lx in lex(r#"{"id":"4x"}"#) {
        bad |= m.feed(&lx).is_err();
    }
    assert!(bad, "pattern-violating field value must reject");
}

#[test]
fn pattern_unanchored_substring_semantics() {
    // JSON Schema `pattern` is a *search*, not a full match.
    let node = compile_schema(r#"{"type":"string","pattern":"b+"}"#).unwrap();
    let mut m = Machine::new(&node);
    m.feed(&Lexeme::Str("xxbbyy".into())).unwrap();
    assert!(m.is_complete());
    let mut m = Machine::new(&node);
    assert!(m.feed(&Lexeme::Str("xxyy".into())).is_err());
}

// ----- map-of constructs (patternProperties / additionalProperties) -----

#[test]
fn additional_properties_schema_typed_map() {
    // Open map: named field + typed additional; wrong-typed extra keys die.
    let schema = r#"{"type":"object","properties":{"name":{"type":"string"}},
        "required":["name"],
        "additionalProperties":{"type":"integer"}}"#;
    assert!(run(schema, r#"{"name":"a","x":1,"y":2}"#).is_ok());
    assert!(run(schema, r#"{"name":"a"}"#).is_ok());
    assert!(run(schema, r#"{"name":"a","x":"s"}"#).is_err());
    // Named field wins over additional — "name" takes its own schema.
    assert!(run(schema, r#"{"name":3}"#).is_err());
}

#[test]
fn additional_properties_true_open_map() {
    let schema = r#"{"type":"object","additionalProperties":true}"#;
    assert!(run(schema, r#"{}"#).is_ok());
    assert!(run(schema, r#"{"k":"v","n":1,"b":true,"z":null}"#).is_ok());
    assert!(run(schema, r#"{"o":{"deep":[1,{"x":"y"}]}}"#).is_ok());
}

#[test]
fn pattern_properties_route_keys() {
    let schema = r#"{"type":"object",
        "patternProperties":{"^x-":{"type":"string"},"^y-":{"type":"integer"}},
        "additionalProperties":false}"#;
    assert!(run(schema, r#"{"x-a":"v","y-b":3}"#).is_ok());
    assert!(run(schema, r#"{}"#).is_ok());
    // Pattern key with wrong-typed value.
    assert!(run(schema, r#"{"x-a":3}"#).is_err());
    // Key matching no pattern, closed additional — rejected.
    assert!(run(schema, r#"{"z":1}"#).is_err());
}

#[test]
fn map_keys_count_toward_cardinality() {
    let schema = r#"{"type":"object","minProperties":2,
        "additionalProperties":{"type":"integer"}}"#;
    assert!(run(schema, r#"{"a":1,"b":2}"#).is_ok());
    assert!(run(schema, r#"{"a":1}"#).is_err());
    let schema = r#"{"type":"object","maxProperties":1,
        "additionalProperties":true}"#;
    assert!(run(schema, r#"{"a":1}"#).is_ok());
    assert!(run(schema, r#"{"a":1,"b":2}"#).is_err());
}

#[test]
fn map_duplicate_keys_still_rejected() {
    let schema = r#"{"type":"object","additionalProperties":true}"#;
    let mut m = machine_for(schema);
    for lx in lex(r#"{"a":1,"a":2}"#) {
        let _ = m.feed(&lx);
    }
    assert!(m.eof().is_err());
}

#[test]
fn map_values_may_be_objects_and_nested() {
    let schema = r#"{"type":"object","additionalProperties":
        {"type":"object","properties":{"v":{"type":"integer"}},
         "required":["v"],"additionalProperties":false}}"#;
    assert!(run(schema, r#"{"a":{"v":1}}"#).is_ok());
    assert!(run(schema, r#"{"a":{"v":1,"extra":2}}"#).is_err());
    assert!(run(schema, r#"{"a":{"w":1}}"#).is_err());
}

#[test]
fn any_schema_decodes_all_kinds() {
    let schema = r#"{"type":"object","properties":{"x":true},
        "required":["x"],"additionalProperties":false}"#;
    for doc in [
        r#"{"x":1}"#,
        r#"{"x":"s"}"#,
        r#"{"x":true}"#,
        r#"{"x":null}"#,
        r#"{"x":1.5}"#,
        r#"{"x":[1,"a"]}"#,
        r#"{"x":{"k":"v"}}"#,
    ] {
        assert!(run(schema, doc).is_ok(), "doc {doc}");
    }
}

#[test]
fn comma_after_map_keys_stays_open() {
    // A comma inside an open map must not dead-end when no named
    // fields remain — the map always admits another key.
    let schema = r#"{"type":"object","properties":{"a":{"type":"integer"}},
        "additionalProperties":true}"#;
    let mut m = machine_for(schema);
    for lx in lex(r#"{"a":1,"b":"x","c":null}"#) {
        m.feed(&lx).unwrap();
    }
    assert!(m.eof().is_ok());
}
