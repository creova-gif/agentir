//! Dialect conformance tests — per-keyword valid/invalid fixtures
//! (eng review T-2 / ET3). Every whitelist keyword gets accept + reject
//! coverage; every named exclusion gets an explicit-error test.

use agentir_core::{compile_schema, ir::Node, schema::EnumValue, SchemaError};

fn compile_ok(src: &str) -> Node {
    compile_schema(src).unwrap_or_else(|e| panic!("expected ok, got {e}"))
}

fn err(src: &str) -> SchemaError {
    compile_schema(src).expect_err("expected schema error")
}

#[test]
fn object_with_required_and_optional() {
    let node = compile_ok(
        r#"{"type":"object","properties":{
            "name":{"type":"string"},
            "age":{"type":"integer"},
            "tags":{"type":"array","items":{"type":"string"}}
        },"required":["name"]}"#,
    );
    let Node::Object { fields } = node else {
        panic!("expected object")
    };
    assert_eq!(fields.len(), 3);
    assert!(fields.iter().find(|f| f.name == "name").unwrap().required);
    assert!(!fields.iter().find(|f| f.name == "age").unwrap().required);
    assert!(matches!(
        fields.iter().find(|f| f.name == "tags").unwrap().ty,
        Node::Array(_)
    ));
}

#[test]
fn nested_object_within_depth_bound() {
    // depth 8 is the max; build a chain of nested objects.
    let mut src = r#"{"type":"string"}"#.to_string();
    for _ in 0..8 {
        src = format!(r#"{{"type":"object","properties":{{"n":{src}}},"required":["n"]}}"#);
    }
    assert!(
        compile_schema(&src).is_ok(),
        "depth-8 nesting should compile"
    );
}

#[test]
fn depth_exceeded_is_explicit_error() {
    let mut src = r#"{"type":"string"}"#.to_string();
    for _ in 0..9 {
        src = format!(r#"{{"type":"object","properties":{{"n":{src}}}}}"#);
    }
    match err(&src) {
        SchemaError::DepthExceeded { depth, max, .. } => {
            assert_eq!(max, 8);
            assert!(depth > 8);
        }
        other => panic!("expected DepthExceeded, got {other}"),
    }
}

#[test]
fn unsupported_keyword_names_path() {
    match err(r#"{"type":"object","properties":{"x":{"type":"string","pattern":"^a"}}}"#) {
        SchemaError::UnsupportedKeyword { keyword, path } => {
            assert_eq!(keyword, "pattern");
            assert!(path.contains("properties.x"), "path was {path}");
        }
        other => panic!("expected UnsupportedKeyword, got {other}"),
    }
}

#[test]
fn unsupported_type_rejected() {
    for ty in ["date", "uint32", "any"] {
        match err(&format!(r#"{{"type":"{ty}"}}"#)) {
            SchemaError::UnsupportedType { .. } => {}
            other => panic!("type {ty}: expected UnsupportedType, got {other}"),
        }
    }
}

#[test]
fn literal_leaf_types_accepted() {
    for (ty, want) in [
        ("boolean", "Boolean"),
        ("null", "Null"),
        ("number", "Number"),
    ] {
        let node = compile_ok(&format!(r#"{{"type":"{ty}"}}"#));
        assert_eq!(format!("{node:?}").split('(').next().unwrap(), want, "{ty}");
    }
}

#[test]
fn ref_and_combinators_rejected() {
    for kw in [
        r##""$ref":"#/$defs/x""##,
        r#""allOf":[{"type":"string"}]"#,
        r#""not":{}"#,
    ] {
        let src = format!(r#"{{"type":"string",{kw}}}"#);
        assert!(
            matches!(err(&src), SchemaError::UnsupportedKeyword { .. }),
            "{kw}"
        );
    }
}

#[test]
fn oneof_anyof_lower_to_union() {
    for kw in ["oneOf", "anyOf"] {
        let node = compile_ok(&format!(
            r#"{{"{kw}":[{{"type":"string"}},{{"type":"integer"}}]}}"#
        ));
        let Node::Union(alts) = node else {
            panic!("expected union for {kw}")
        };
        assert_eq!(alts.len(), 2);
    }
}

#[test]
fn union_combinations_rejected() {
    // A union node cannot co-declare enum/properties/items or a second
    // union keyword — one shape per node.
    for src in [
        r#"{"oneOf":[{"type":"string"},{"type":"integer"}],"enum":["a"]}"#,
        r#"{"oneOf":[{"type":"string"},{"type":"integer"}],"properties":{}}"#,
        r#"{"oneOf":[{"type":"string"},{"type":"integer"}],"anyOf":[{"type":"string"},{"type":"integer"}]}"#,
    ] {
        err(src);
    }
    // Non-array and empty alternatives are parse errors.
    err(r#"{"oneOf":{"type":"string"}}"#);
    err(r#"{"anyOf":[]}"#);
}

#[test]
fn type_array_of_scalars_lowers_to_union() {
    let node = compile_ok(r#"{"type":["string","integer"]}"#);
    assert!(matches!(node, Node::Union(ref alts) if alts.len() == 2));
    // Single-element array behaves like the scalar form.
    assert!(matches!(compile_ok(r#"{"type":["string"]}"#), Node::String));
    // Literal leaf types participate in type arrays too — the dominant
    // `["T","null"]` nullable idiom.
    for ty in ["null", "boolean", "number"] {
        let src = format!(r#"{{"type":["{ty}","string"]}}"#);
        assert!(
            matches!(compile_ok(&src), Node::Union(ref a) if a.len() == 2),
            "{src}"
        );
    }
    // Genuinely unknown members still reject.
    err(r#"{"type":["string","uint32"]}"#);
}

#[test]
fn required_must_reference_declared_property() {
    match err(r#"{"type":"object","properties":{"a":{"type":"string"}},"required":["b"]}"#) {
        SchemaError::Parse { message, .. } => assert!(message.contains("`b`")),
        other => panic!("expected Parse, got {other}"),
    }
}

#[test]
fn additional_properties_true_rejected_false_ok() {
    assert!(compile_schema(r#"{"type":"object","additionalProperties":false}"#).is_ok());
    assert!(matches!(
        err(r#"{"type":"object","additionalProperties":true}"#),
        SchemaError::UnsupportedKeyword { .. }
    ));
}

#[test]
fn tuple_items_rejected_single_schema_ok() {
    assert!(compile_schema(r#"{"type":"array","items":[{"type":"string"}]}"#).is_err());
    assert!(compile_schema(r#"{"type":"array","items":{"type":"integer"}}"#).is_ok());
}

#[test]
fn string_and_integer_leaf_types() {
    assert_eq!(compile_ok(r#"{"type":"string"}"#), Node::String);
    assert_eq!(compile_ok(r#"{"type":"integer"}"#), Node::Integer);
}

#[test]
fn enum_accepts_string_and_integer_literals() {
    let node = compile_ok(r#"{"enum":["red","green",1,2,3]}"#);
    let Node::Enum(values) = node else {
        panic!("expected enum")
    };
    assert_eq!(values.len(), 5);
    assert!(values.contains(&EnumValue::Str("red".into())));
    assert!(values.contains(&EnumValue::Int(2)));
}

#[test]
fn enum_rejects_empty_and_object_members() {
    for bad in [
        r#"{"enum":[]}"#,
        r#"{"enum":[{}]}"#,
        r#"{"enum":[["a"]]}"#,
        r#"{"enum":"red"}"#,
    ] {
        assert!(matches!(err(bad), SchemaError::InvalidEnum { .. }), "{bad}");
    }
    // Literal members — bool, null, float — are accepted (literal leaves).
    for (src, n) in [
        (r#"{"enum":[true,false]}"#, 2),
        (r#"{"enum":[null]}"#, 1),
        (r#"{"enum":[1.5,"x",true]}"#, 3),
    ] {
        assert!(
            matches!(compile_ok(src), Node::Enum(ref v) if v.len() == n),
            "{src}"
        );
    }
}

#[test]
fn enum_may_codeclare_matching_type() {
    // {"type":"string","enum":[...]} — the type is redundant, allowed
    // when every member's kind agrees (real schemas write this).
    compile_ok(r#"{"type":"string","enum":["a","b"]}"#);
    compile_ok(r#"{"type":"integer","enum":[1,2]}"#);
    // kind mismatch still rejects honestly
    assert!(matches!(
        err(r#"{"type":"string","enum":[1]}"#),
        SchemaError::InvalidEnum { .. }
    ));
    // structural combos remain rejected
    assert!(matches!(
        err(r#"{"type":"object","enum":["a"],"properties":{"a":{"type":"string"}}}"#),
        SchemaError::InvalidEnum { .. }
    ));
}

#[test]
fn ignorable_annotations_accepted() {
    compile_ok(
        r#"{"type":"string","default":"x","$comment":"note","format":"f","x-vendor":1,"markdownDescription":"m","deprecated":true}"#,
    );
}

#[test]
fn malformed_json_reports_position() {
    match err(r#"{"type":"object","properties":{"#) {
        SchemaError::Parse { line, column, .. } => {
            assert!(
                line > 0 || column > 0,
                "expected position, got {line}:{column}"
            )
        }
        other => panic!("expected Parse, got {other}"),
    }
}

#[test]
fn non_object_schema_rejected() {
    assert!(matches!(
        err(r#"["not","an","object"]"#),
        SchemaError::NotAnObject { .. }
    ));
    assert!(matches!(
        err(r#""just a string""#),
        SchemaError::NotAnObject { .. }
    ));
}

#[test]
fn annotations_are_ignored() {
    assert!(compile_schema(
        r#"{"type":"object","title":"User","description":"a user","properties":{"id":{"type":"integer","title":"ID"}}}"#
    )
    .is_ok());
}
