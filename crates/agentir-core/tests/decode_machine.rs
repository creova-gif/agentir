//! Decode-machine tests — lexeme-level validity over the grammar IR.
//! Simulates generation: feed lexemes, assert accept/reject per contract.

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
            c if c.is_ascii_digit() => {
                let start = i;
                while i < b.len() && b[i].is_ascii_digit() {
                    i += 1;
                }
                out.push(Lexeme::Int(json[start..i].parse().unwrap()));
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
    let mut m = machine_for(r#"{"oneOf":[{"type":"string"},{"type":"integer"}]}"#);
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
