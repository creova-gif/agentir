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
    let Node::Object { fields, .. } = node else {
        panic!("expected object")
    };
    assert_eq!(fields.len(), 3);
    assert!(fields.iter().find(|f| f.name == "name").unwrap().required);
    assert!(!fields.iter().find(|f| f.name == "age").unwrap().required);
    assert!(matches!(
        fields.iter().find(|f| f.name == "tags").unwrap().ty,
        Node::Array { .. }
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
    for _ in 0..17 {
        src = format!(r#"{{"type":"object","properties":{{"n":{src}}}}}"#);
    }
    match err(&src) {
        SchemaError::DepthExceeded { depth, max, .. } => {
            assert_eq!(max, 16);
            assert!(depth > 16);
        }
        other => panic!("expected DepthExceeded, got {other}"),
    }
}

#[test]
fn unsupported_keyword_names_path() {
    match err(r#"{"type":"object","properties":{"x":{"dependentRequired":{}}}}"#) {
        SchemaError::UnsupportedKeyword { keyword, path } => {
            assert_eq!(keyword, "dependentRequired");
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
        assert_eq!(
            format!("{node:?}").split(['(', ' ']).next().unwrap(),
            want,
            "{ty}"
        );
    }
}

#[test]
fn ref_and_combinators_rejected() {
    // `allOf`/`not` conjoin — string ∩ integer and `not{Any}` both
    // reject honestly; a dangling `$ref` fails to intern.
    err(r##"{"type":"string","$ref":"#/$defs/x"}"##);
    for kw in [r#""allOf":[{"type":"integer"}]"#, r#""not":{}"#] {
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
    // Union + sibling keywords conjoin (the sibling intersects the
    // union): `{oneOf, enum}` filters members through the arms,
    // `{oneOf, properties}` distributes the shape arm.
    assert!(matches!(
        compile_ok(r#"{"oneOf":[{"type":"string"},{"type":"integer"}],"enum":["a"]}"#),
        Node::Enum(_)
    ));
    assert!(matches!(
        compile_ok(r#"{"oneOf":[{"type":"string"},{"type":"integer"}],"properties":{}}"#),
        Node::Union(_)
    ));
    // Two union keywords on one node still reject — ambiguous authoring.
    err(r#"{"oneOf":[{"type":"string"}],"anyOf":[{"type":"string"}]}"#);
    // Non-array and empty alternatives are parse errors.
    err(r#"{"oneOf":{"type":"string"}}"#);
    err(r#"{"anyOf":[]}"#);
}

#[test]
fn type_array_of_scalars_lowers_to_union() {
    let node = compile_ok(r#"{"type":["string","integer"]}"#);
    assert!(matches!(node, Node::Union(ref alts) if alts.len() == 2));
    // Single-element array behaves like the scalar form.
    assert!(matches!(
        compile_ok(r#"{"type":["string"]}"#),
        Node::String { .. }
    ));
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
fn additional_properties_map_lowering() {
    // `additionalProperties:false` (and any shape-declared object
    // without an explicit additional) lowers to a closed object.
    // Bare `{type:object}` is spec-exact "any object" — an open map.
    let Node::Object { map, .. } = compile_ok(r#"{"type":"object","additionalProperties":false}"#)
    else {
        panic!("expected object")
    };
    assert!(map.is_none());
    let Node::Object { map, .. } = compile_ok(r#"{"type":"object"}"#) else {
        panic!("expected object")
    };
    assert!(matches!(
        map.expect("bare type:object opens").additional,
        Some(Node::Any)
    ));
    let Node::Object { map, .. } = compile_ok(r#"{"type":"object","properties":{}}"#) else {
        panic!("expected object")
    };
    assert!(map.is_none());
    // `true` lowers to an open map over `Any`; a schema lowers to
    // its node.
    let Node::Object { map, .. } = compile_ok(r#"{"type":"object","additionalProperties":true}"#)
    else {
        panic!("expected object")
    };
    let map = map.expect("map for additionalProperties:true");
    assert!(map.patterns.is_empty());
    assert!(matches!(map.additional, Some(Node::Any)));
    let Node::Object { map, .. } =
        compile_ok(r#"{"type":"object","additionalProperties":{"type":"integer"}}"#)
    else {
        panic!("expected object")
    };
    assert!(matches!(
        map.expect("map for additionalProperties:schema").additional,
        Some(Node::Integer { .. })
    ));
}

#[test]
fn pattern_properties_parse_and_checks() {
    // Disjoint patterns + named fields + typed additional.
    let Node::Object { map, .. } = compile_ok(
        r#"{"type":"object",
            "properties":{"a":{"type":"integer"}},
            "patternProperties":{"^x-":{"type":"string"},"^y-":{"type":"boolean"}},
            "additionalProperties":{"type":"null"}}"#,
    ) else {
        panic!("expected object")
    };
    let map = map.expect("map for patternProperties");
    assert_eq!(map.patterns.len(), 2);
    // Named key colliding with a pattern — spec needs both schemas
    // (conjunction), rejected honestly.
    assert!(matches!(
        err(r#"{"type":"object","properties":{"x-a":{"type":"integer"}},
              "patternProperties":{"^x-":{"type":"string"}}}"#),
        SchemaError::UnsupportedKeyword { .. }
    ));
    // Overlapping patterns — a key could match both (conjunction).
    assert!(matches!(
        err(
            r#"{"type":"object","patternProperties":{"^x":{"type":"string"},"x-z$":{"type":"boolean"}}}"#
        ),
        SchemaError::UnsupportedKeyword { .. }
    ));
    // patternProperties without additionalProperties is closed for
    // non-matching keys (dialect's strict default).
    let Node::Object { map, .. } =
        compile_ok(r#"{"type":"object","patternProperties":{"^x-":{"type":"string"}}}"#)
    else {
        panic!("expected object")
    };
    assert!(map.unwrap().additional.is_none());
}

#[test]
fn boolean_subschemas_lower() {
    // `true` as a subschema is `Any`; `false` rejects honestly.
    assert!(compile_ok(r#"{"type":"object","properties":{"x":true}}"#)
        .to_json_schema()
        .is_object());
    assert!(matches!(
        err(r#"{"type":"object","properties":{"x":false}}"#),
        SchemaError::UnsupportedKeyword { .. }
    ));
}

#[test]
fn tuple_items_lower_positional() {
    // `items` array form = positional schemas; absent `additionalItems`
    // = closed tuple (index past the declared positions rejects).
    let node = compile_ok(r#"{"type":"array","items":[{"type":"integer"},{"type":"string"}]}"#);
    let Node::Tuple { elems, rest, .. } = node else {
        panic!("expected tuple, got {node:?}")
    };
    assert_eq!(elems.len(), 2);
    assert!(rest.is_none());

    // `additionalItems` opens the tail
    let node = compile_ok(
        r#"{"type":"array","items":[{"type":"integer"}],
            "additionalItems":{"type":"string"}}"#,
    );
    let Node::Tuple { elems, rest, .. } = node else {
        panic!("expected tuple, got {node:?}")
    };
    assert_eq!(elems.len(), 1);
    assert!(rest.is_some());

    // additionalItems without tuple items rejects (meaningless, would
    // silently drop a validation keyword)
    assert!(compile_schema(
        r#"{"type":"array","items":{"type":"integer"},
            "additionalItems":{"type":"string"}}"#
    )
    .is_err());

    // uniqueItems on a tuple with a composite element rejects
    assert!(compile_schema(
        r#"{"type":"array","items":[{"type":"object","properties":{}}],
            "uniqueItems":true}"#
    )
    .is_err());
}

#[test]
fn string_and_integer_leaf_types() {
    assert!(matches!(
        compile_ok(r#"{"type":"string"}"#),
        Node::String { .. }
    ));
    assert!(matches!(
        compile_ok(r#"{"type":"integer"}"#),
        Node::Integer { .. }
    ));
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

// ----- constraint keywords -----

#[test]
fn cardinality_keywords_lower() {
    let node = compile_ok(
        r#"{"type":"array","items":{"type":"integer"},
            "minItems":1,"maxItems":5,"uniqueItems":true}"#,
    );
    let Node::Array {
        min_items,
        max_items,
        unique,
        ..
    } = node
    else {
        panic!("expected array")
    };
    assert_eq!((min_items, max_items, unique), (1, Some(5), true));

    let node = compile_ok(r#"{"type":"string","minLength":2,"maxLength":8}"#);
    assert!(matches!(
        node,
        Node::String {
            min_len: 2,
            max_len: Some(8),
            pattern: None,
        }
    ));

    let node = compile_ok(
        r#"{"type":"object","properties":{"a":{"type":"string"}},"minProperties":1,"maxProperties":3}"#,
    );
    assert!(matches!(
        node,
        Node::Object {
            min_props: 1,
            max_props: Some(3),
            ..
        }
    ));
}

#[test]
fn numeric_bounds_lower() {
    let node = compile_ok(r#"{"type":"integer","minimum":0,"exclusiveMaximum":10,"multipleOf":2}"#);
    let Node::Integer { bounds } = node else {
        panic!("expected integer")
    };
    assert_eq!(bounds.min, Some(0.0));
    assert!(!bounds.min_excl);
    assert_eq!(bounds.max, Some(10.0));
    assert!(bounds.max_excl);
    assert_eq!(bounds.multiple_of, Some(2.0));
}

#[test]
fn constraint_misplacement_rejected() {
    for bad in [
        r#"{"type":"string","minItems":1}"#,
        r#"{"type":"string","minimum":0}"#,
        r#"{"type":"array","items":{"type":"string"},"minLength":1}"#,
        r#"{"type":"array","items":{"type":"string"},"minProperties":1}"#,
        r#"{"type":"object","properties":{},"maxItems":2}"#,
        r#"{"type":"boolean","minimum":0}"#,
        r#"{"type":"null","minLength":0}"#,
        r#"{"type":"integer","maxLength":2}"#,
    ] {
        err(bad);
    }
    // union + sibling constraint conjoins: bounds apply to the
    // compatible arms ({number|null, minimum:0} = int|num ≥0 | null)
    compile_ok(r#"{"anyOf":[{"type":"number"},{"type":"null"}],"minimum":0}"#);
    // type-array: constraint applies to the compatible member
    compile_ok(r#"{"type":["number","null"],"minimum":0}"#);
    compile_ok(r#"{"type":["string","null"],"maxLength":5}"#);
    // no compatible member → misplaced
    err(r#"{"type":["string","null"],"minimum":0}"#);
    err(r#"{"type":["number","null"],"minLength":2}"#);
}

#[test]
fn constraint_validation() {
    for bad in [
        r#"{"type":"string","minLength":5,"maxLength":2}"#, // min>max
        r#"{"type":"string","minLength":-1}"#,              // negative
        r#"{"type":"string","minLength":"2"}"#,             // non-int
        r#"{"type":"array","items":{"type":"string"},"minItems":3,"maxItems":1}"#,
        r#"{"type":"array","items":{"type":"string"},"uniqueItems":"yes"}"#,
        r#"{"type":"integer","minimum":10,"maximum":5}"#, // empty range
        r#"{"type":"integer","exclusiveMinimum":5,"exclusiveMaximum":5}"#,
        r#"{"type":"integer","multipleOf":0}"#, // non-positive
        r#"{"type":"integer","minimum":true}"#, // boolean bound
        r#"{"type":"integer","exclusiveMinimum":true,"minimum":0}"#, // draft-4 form
        r#"{"type":"array","items":{"type":"object","properties":{}},"uniqueItems":true}"#, // composite unique
        // unsatisfiable: minProperties exceeds declared fields
        r#"{"type":"object","properties":{"a":{"type":"string"}},"minProperties":2}"#,
        // unsatisfiable: maxProperties below required count
        r#"{"type":"object","properties":{"a":{"type":"string"}},"required":["a"],"maxProperties":0}"#,
    ] {
        err(bad);
    }
}

#[test]
fn enum_filtered_by_constraints() {
    // {"type":"integer","minimum":2,"enum":[1,2,3]} → enum ∩ bound
    let node = compile_ok(r#"{"type":"integer","minimum":2,"enum":[1,2,3]}"#);
    let Node::Enum(members) = node else {
        panic!("expected enum")
    };
    assert_eq!(members.len(), 2);
    // string enum under minLength
    let node = compile_ok(r#"{"type":"string","minLength":2,"enum":["a","bb","ccc"]}"#);
    let Node::Enum(members) = node else {
        panic!("expected enum")
    };
    assert_eq!(members.len(), 2);
    // constraint excluding every member → error
    err(r#"{"type":"integer","minimum":10,"enum":[1,2]}"#);
    // incompatible constraint family on enum → misplaced
    err(r#"{"enum":["a"],"minItems":1}"#);
}

// ----- $ref documents (doc API) -----

#[test]
fn ref_doc_local_defs_resolve() {
    let doc = agentir_core::parse_schema_doc(
        r##"{"type":"object","properties":{"a":{"$ref":"#/$defs/s"}},
            "$defs":{"s":{"type":"string"}}}"##,
    )
    .unwrap();
    assert_eq!(doc.defs.len(), 1);
    assert_eq!(doc.defs[0].name, "#/$defs/s");
}

#[test]
fn ref_doc_definitions_form_supported() {
    let doc = agentir_core::parse_schema_doc(
        r##"{"$ref":"#/definitions/x",
            "definitions":{"x":{"type":"integer"}}}"##,
    )
    .unwrap();
    assert_eq!(doc.defs.len(), 1);
}

#[test]
fn ref_external_rejected() {
    for src in [
        r##"{"$ref":"http://example.com/s.json#"}"##,
        r##"{"$ref":"./other.json#/x"}"##,
        r##"{"$ref":"file:///s.json"}"##,
    ] {
        assert!(
            agentir_core::parse_schema_doc(src).is_err(),
            "external ref must reject: {src}"
        );
    }
}

#[test]
fn ref_external_resolves_via_resolver() {
    // whole-document external ref + fragment ref into the same doc —
    // the fetched doc interns into the shared defs arena.
    let src = r##"{"type":"object","properties":{
        "cfg":{"$ref":"eslintrc.json"},
        "rule":{"$ref":"eslintrc.json#/$defs/rule"}}}"##;
    let ext = serde_json::json!({
        "type": "object",
        "properties": {"root": {"type": "boolean"}},
        "$defs": {"rule": {"type": "string"}}
    });
    let doc = agentir_core::parse_schema_doc_with(src, &mut |uri: &str| {
        if uri == "eslintrc.json" {
            Ok(ext.clone())
        } else {
            Err(agentir_core::SchemaError::UnsupportedKeyword {
                keyword: format!("unknown doc {uri}"),
                path: "$".into(),
            })
        }
    })
    .unwrap();
    assert_eq!(doc.defs.len(), 2);
    assert!(doc.defs.iter().any(|d| d.name == "eslintrc.json#"));
    assert!(doc
        .defs
        .iter()
        .any(|d| d.name == "eslintrc.json#/$defs/rule"));
}

#[test]
fn ref_external_fragment_into_doc() {
    let doc = agentir_core::parse_schema_doc_with(
        r##"{"$ref":"shared.json#/definitions/x"}"##,
        &mut |_| {
            Ok(serde_json::json!({
                "definitions": {"x": {"type": "integer"}}
            }))
        },
    )
    .unwrap();
    assert_eq!(doc.defs.len(), 1);
    assert!(matches!(
        doc.defs[0].schema,
        agentir_core::Schema::Integer { .. }
    ));
}

#[test]
fn ref_external_resolver_error_surfaces() {
    let r = agentir_core::parse_schema_doc_with(r##"{"$ref":"missing.json"}"##, &mut |_| {
        Err(agentir_core::SchemaError::UnsupportedKeyword {
            keyword: "no such doc".into(),
            path: "$".into(),
        })
    });
    assert!(r.is_err());
}

#[test]
fn ref_unknown_pointer_rejected() {
    assert!(agentir_core::parse_schema_doc(
        r##"{"$ref":"#/$defs/missing","$defs":{"a":{"type":"string"}}}"##
    )
    .is_err());
}

#[test]
fn ref_non_schema_target_rejected() {
    assert!(agentir_core::parse_schema_doc(
        r##"{"$ref":"#/definitions","definitions":{"x":{"type":"string"}}}"##
    )
    .is_err());
}

#[test]
fn ref_constraint_siblings_conjoin() {
    // `{$ref, siblings}` = target ∩ sibling — merges where expressible.
    let doc = agentir_core::parse_schema_doc(
        r##"{"$ref":"#/$defs/s","type":"string","$defs":{"s":{"type":"string"}}}"##,
    )
    .unwrap();
    assert!(matches!(
        doc.root,
        agentir_core::schema::Schema::String { .. }
    ));
    // constraint-bearing sibling routes through the implicit union —
    // {minimum:5} typeless ∩ integer = bounded integer
    let doc = agentir_core::parse_schema_doc(
        r##"{"$ref":"#/$defs/s","minimum":5,"$defs":{"s":{"type":"integer"}}}"##,
    )
    .unwrap();
    assert!(matches!(
        doc.root,
        agentir_core::schema::Schema::Integer { .. }
    ));
}

#[test]
fn ref_sibling_unsatisfiable_rejected() {
    // string ∩ array = empty intersection → honest reject
    assert!(agentir_core::parse_schema_doc(
        r##"{"$ref":"#/$defs/s","type":"array",
            "$defs":{"s":{"type":"string"}}}"##
    )
    .is_err());
    // contradictory bounds
    assert!(agentir_core::parse_schema_doc(
        r##"{"$ref":"#/$defs/s","type":"integer","minimum":50,"maximum":10,
            "$defs":{"s":{"type":"integer"}}}"##
    )
    .is_err());
}

#[test]
fn ref_sibling_union_distributes() {
    // github-workflow idiom: ref target is a union; sibling's type
    // drops the incompatible arms.
    let doc = agentir_core::parse_schema_doc(
        r##"{"$ref":"#/$defs/t","type":"array",
            "items":{"type":"string","enum":["a","b"]},
            "$defs":{"t":{"oneOf":[
                {"type":"array","items":{"type":"string","enum":["a","b","c"]}},
                {"type":"string"}]}}}"##,
    )
    .unwrap();
    // intersection = array{items: {a,b} ∩ {a,b,c}} = array of {a,b}
    match &doc.root {
        agentir_core::schema::Schema::Array { elem, .. } => {
            assert!(matches!(&**elem, agentir_core::schema::Schema::Enum(m) if m.len() == 2));
        }
        other => panic!("expected array, got {other:?}"),
    }
}

#[test]
fn ref_annotation_siblings_allowed() {
    // title/description are ignorable — real schemas annotate refs.
    let doc = agentir_core::parse_schema_doc(
        r##"{"type":"object","properties":{
            "x":{"$ref":"#/$defs/s","title":"the s","description":"annotated"}},
            "$defs":{"s":{"type":"string"}}}"##,
    )
    .unwrap();
    assert_eq!(doc.defs.len(), 1);
}

#[test]
fn ref_tilde_escapes_resolve() {
    // RFC 6901: ~0 = "~", ~1 = "/" — a def key containing a slash.
    let doc = agentir_core::parse_schema_doc(
        r##"{"$ref":"#/$defs/a~1b","$defs":{"a/b":{"type":"integer"}}}"##,
    )
    .unwrap();
    assert_eq!(doc.defs.len(), 1);
}

#[test]
fn ref_strict_parse_schema_rejects() {
    // The single-node contract stays strict — refs need the doc API.
    assert!(agentir_core::parse_schema(
        r##"{"$ref":"#/$defs/s","$defs":{"s":{"type":"string"}}}"##
    )
    .is_err());
}

#[test]
fn ref_recursive_doc_parses_terminating() {
    // Cycle safety lives at intern time — a self-ref must return, not hang.
    let doc =
        agentir_core::parse_schema_doc(r##"{"type":"object","properties":{"next":{"$ref":"#"}}}"##)
            .unwrap();
    assert_eq!(doc.defs.len(), 1);
}

#[test]
fn pattern_on_string_parses() {
    let node = compile_ok(r#"{"type":"string","pattern":"^[a-z]+$"}"#);
    match node {
        Node::String {
            pattern: Some(p), ..
        } => {
            assert_eq!(p.source(), "^[a-z]+$");
            assert!(p.matches("abc"));
            assert!(!p.matches("a1"));
        }
        other => panic!("expected patterned string, got {other:?}"),
    }
}

#[test]
fn pattern_misplaced_on_non_string() {
    for ty in ["integer", "number", "boolean", "object", "array", "null"] {
        match err(&format!(r#"{{"type":"{ty}","pattern":"x"}}"#)) {
            SchemaError::UnsupportedKeyword { .. } => {}
            other => panic!("pattern on {ty}: expected UnsupportedKeyword, got {other}"),
        }
    }
}

#[test]
fn pattern_must_be_string_and_valid() {
    assert!(err(r#"{"type":"string","pattern":42}"#)
        .to_string()
        .contains("must be a string"));
    // Rust-regex syntax: lookarounds are unsupported — rejected at
    // schema parse, not silently approximated.
    assert!(err(r#"{"type":"string","pattern":"(?=a)b"}"#)
        .to_string()
        .contains("look-around"));
    assert!(err(r#"{"type":"string","pattern":"(a\\1"}"#)
        .to_string()
        .contains("backreference"));
    assert!(err(r#"{"type":"string","pattern":"[unclosed"}"#)
        .to_string()
        .contains("unclosed"));
}

#[test]
fn pattern_filters_enum_members() {
    let node = compile_ok(r#"{"enum":["abc","a1","def","123"],"pattern":"^[a-z]+$"}"#);
    match node {
        Node::Enum(vs) => {
            let strs: Vec<_> = vs
                .iter()
                .filter_map(|v| match v {
                    agentir_core::schema::EnumValue::Str(s) => Some(s.as_str()),
                    _ => None,
                })
                .collect();
            assert_eq!(strs, ["abc", "def"]);
        }
        other => panic!("expected filtered enum, got {other:?}"),
    }
    // All members filtered out → unsatisfiable → parse error.
    match err(r#"{"enum":["a1","123"],"pattern":"^[a-z]+$"}"#) {
        SchemaError::InvalidEnum { .. } => {}
        other => panic!("expected InvalidEnum for empty enum∩pattern, got {other}"),
    }
}

#[test]
fn pattern_applies_in_type_arrays() {
    let node = compile_ok(r#"{"type":["string","null"],"pattern":"^a"}"#);
    match node {
        Node::Union(alts) => {
            assert!(alts.iter().any(|a| matches!(
                a,
                Node::String {
                    pattern: Some(_),
                    ..
                }
            )));
        }
        other => panic!("expected union, got {other:?}"),
    }
}

#[test]
fn typeless_pattern_routes_to_string_arm() {
    // `{"pattern": p}` typeless = "if a string, matches p; other kinds
    // unconstrained" — a 7-arm union with only the string arm carrying
    // the constraint.
    let node = compile_ok(r##"{"pattern":"^[Ee][Ss][567]$"}"##);
    let Node::Union(alts) = node else {
        panic!("expected union, got {node:?}")
    };
    assert_eq!(alts.len(), 7);
    let mut seen_string = false;
    for a in &*alts {
        match a {
            Node::String { pattern, .. } => {
                assert!(pattern.is_some());
                seen_string = true;
            }
            Node::Object { map, .. } => assert!(map.as_ref().unwrap().additional.is_some()),
            Node::Array { elem, .. } => assert!(matches!(**elem, Node::Any)),
            _ => {}
        }
    }
    assert!(seen_string);
}

#[test]
fn typeless_only_annotations_is_any() {
    let node = compile_ok(r#"{"description":"anything","title":"t"}"#);
    assert!(matches!(node, Node::Any));
}

#[test]
fn type_array_routes_shape_to_container_arms() {
    // package.json idiom: {"type":["object","string"], required, properties}
    // = Object{name-required} | String.
    let node = compile_ok(
        r#"{"type":["object","string"],"required":["name"],
            "properties":{"name":{"type":"string"}}}"#,
    );
    let Node::Union(alts) = node else {
        panic!("expected union, got {node:?}")
    };
    assert_eq!(alts.len(), 2);
    assert!(alts.iter().any(|a| matches!(
        a,
        Node::Object { fields, .. }
            if fields.iter().any(|f| f.name == "name" && f.required)
    )));
    assert!(alts.iter().any(|a| matches!(a, Node::String { .. })));
}

#[test]
fn type_array_container_keywords_without_arm_reject() {
    // `properties` with no object arm — nothing may drop silently.
    match err(r#"{"type":["string","integer"],"properties":{"a":{"type":"string"}}}"#) {
        SchemaError::UnsupportedKeyword { .. } => {}
        other => panic!("expected misplaced constraint error, got {other}"),
    }
    match err(r#"{"type":["string"],"items":{"type":"string"}}"#) {
        SchemaError::UnsupportedKeyword { .. } | SchemaError::UnsupportedType { .. } => {}
        other => panic!("expected reject, got {other}"),
    }
    match err(r#"{"type":"string","properties":{"a":{"type":"string"}}}"#) {
        SchemaError::UnsupportedKeyword { .. } => {}
        other => panic!("expected misplaced shape keywords on scalar, got {other}"),
    }
}

#[test]
fn typeless_numeric_bounds_apply_to_both_num_arms() {
    let node = compile_ok(r#"{"minimum":5}"#);
    let Node::Union(alts) = node else {
        panic!("expected union, got {node:?}")
    };
    let bounded = alts
        .iter()
        .filter(|a| matches!(a, Node::Integer { .. } | Node::Number { .. }))
        .count();
    assert_eq!(bounded, 2);
}

#[test]
fn enum_compat_check_covers_type_arrays() {
    match err(r#"{"enum":["a",1],"type":["string"]}"#) {
        SchemaError::InvalidEnum { .. } => {}
        other => panic!("expected InvalidEnum, got {other}"),
    }
    compile_ok(r#"{"enum":["a","b"],"type":["string","null"]}"#);
}

// ----- conjunction: allOf / not / union+shape / const -----

#[test]
fn const_lowers_to_single_member_enum() {
    assert!(matches!(compile_ok(r#"{"const":"bun"}"#), Node::Enum(_)));
    // const inside a oneOf arm (github-workflow input-type idiom)
    let node =
        compile_ok(r#"{"oneOf":[{"const":"string"},{"const":"boolean"},{"const":"number"}]}"#);
    let Node::Union(alts) = node else {
        panic!("expected union")
    };
    assert_eq!(alts.len(), 3);
    // both declared — const must be an enum member
    compile_ok(r#"{"enum":["a","b"],"const":"a"}"#);
    assert!(matches!(
        err(r#"{"enum":["a","b"],"const":"c"}"#),
        SchemaError::InvalidEnum { .. }
    ));
}

#[test]
fn bare_type_object_is_open() {
    // `{type:object}` with no shape keys = "any object" (spec-exact).
    let Node::Object { map, .. } = compile_ok(r#"{"type":"object"}"#) else {
        panic!("expected object")
    };
    assert!(map.is_some_and(|m| matches!(m.additional, Some(Node::Any))));
    // with only cardinality bounds: open object, bounded.
    let Node::Object {
        min_props,
        max_props,
        ..
    } = compile_ok(r#"{"type":"object","minProperties":1,"maxProperties":3}"#)
    else {
        panic!("expected object")
    };
    assert_eq!((min_props, max_props), (1, Some(3)));
}

#[test]
fn allof_merges_object_fields() {
    // open objects: {a} ∩ {b} = {a,b} — keys admitted by both sides.
    let node = compile_ok(
        r#"{"allOf":[
            {"type":"object","properties":{"a":{"type":"string"}},
             "required":["a"],"additionalProperties":true},
            {"type":"object","properties":{"b":{"type":"integer"}},
             "required":["b"],"additionalProperties":true}
        ]}"#,
    );
    let Node::Object { fields, .. } = node else {
        panic!("expected object, got {node:?}")
    };
    assert_eq!(fields.len(), 2);
    assert!(fields.iter().all(|f| f.required));
    // closed∩closed with disjoint keys intersects to nothing —
    // honest rejection, not silent field union.
    err(r#"{"allOf":[
        {"type":"object","properties":{"a":{"type":"string"}},"required":["a"]},
        {"type":"object","properties":{"b":{"type":"integer"}},"required":["b"]}
    ]}"#);
}

#[test]
fn allof_shared_field_conjoins() {
    // {a: string} ∩ {a: string-with-pattern} — same-name fields merge.
    let node = compile_ok(
        r#"{"allOf":[
            {"type":"object","properties":{"a":{"type":"string","minLength":2}}},
            {"type":"object","properties":{"a":{"type":"string","maxLength":5}}}
        ]}"#,
    );
    let Node::Object { fields, .. } = node else {
        panic!("expected object")
    };
    assert_eq!(fields.len(), 1);
    let Node::String { .. } = &fields[0].ty else {
        panic!("expected string field")
    };
}

#[test]
fn not_mutual_exclusion_over_closed_object() {
    // github-workflow idiom: `{allOf: [obj, not{required:[a,b]}]}` =
    // "a absent OR b absent" — union of closed objects each
    // forbidding one key.
    let node = compile_ok(
        r#"{"allOf":[
            {"type":"object",
             "properties":{"branches":{"type":"string"},
                           "branches-ignore":{"type":"string"}},
             "additionalProperties":false},
            {"not":{"type":"object","required":["branches","branches-ignore"]}}
        ]}"#,
    );
    let Node::Union(alts) = node else {
        panic!("expected union of minus-key objects, got {node:?}")
    };
    assert_eq!(alts.len(), 2);
    for alt in alts.iter() {
        let Node::Object { fields, .. } = alt else {
            panic!("expected object arm")
        };
        assert_eq!(fields.len(), 1);
    }
}

#[test]
fn not_outside_conjunction_rejects() {
    // bare `{not:…}` can't lower — only inside allOf/$ref conjunction.
    assert!(matches!(
        err(r#"{"not":{"type":"object","required":["a"]}}"#),
        SchemaError::UnsupportedKeyword { .. }
    ));
    // `not` inside a property position rejects too.
    err(r#"{"type":"object","properties":{"x":{"not":{"type":"string"}}}}"#);
    // unsupported not-targets inside allOf reject honestly.
    err(r#"{"allOf":[{"type":"object"},{"not":{"type":"string"}}]}"#);
}

#[test]
fn union_with_shape_sibling_conjoins() {
    // `{type:object, oneOf:[uses-obj, run-obj]}` = object ∩ union —
    // distributes to the two object arms.
    let node = compile_ok(
        r#"{"type":"object","oneOf":[
            {"type":"object","properties":{"uses":true},"required":["uses"],
             "additionalProperties":false},
            {"type":"object","properties":{"run":true},"required":["run"],
             "additionalProperties":false}
        ]}"#,
    );
    let Node::Union(alts) = node else {
        panic!("expected union, got {node:?}")
    };
    assert_eq!(alts.len(), 2);
}

#[test]
fn allof_sibling_keys_conjoin() {
    // `{"allOf":[…], "type":object}` — node-level siblings intersect
    // with the folded arms.
    let node = compile_ok(
        r#"{"type":"object",
            "allOf":[{"type":"object","properties":{"a":{"type":"string"}}}]}"#,
    );
    let Node::Object { fields, .. } = node else {
        panic!("expected object, got {node:?}")
    };
    assert_eq!(fields.len(), 1);
}

// ---- compile-budget caps (MASTER_PLAN T3 — untrusted-schema DoS) ----

#[test]
fn schema_bytes_cap_rejected() {
    // 1 MiB + change of whitespace around a valid doc.
    let mut src = String::with_capacity((1 << 20) + 64);
    src.push_str(r#"{"type":"string"}"#);
    src.push_str(&" ".repeat(1 << 20));
    let e = err(&src);
    assert!(
        matches!(e, SchemaError::CompileBudgetExceeded { .. }),
        "expected CompileBudgetExceeded, got {e:?}"
    );
}

#[test]
fn enum_members_cap_rejected() {
    let members: Vec<String> = (0..1100).map(|i| format!("\"m{i}\"")).collect();
    let src = format!("{{\"type\":\"string\",\"enum\":[{}]}}", members.join(","));
    let e = err(&src);
    assert!(
        matches!(e, SchemaError::CompileBudgetExceeded { ref stat, .. } if stat.contains("enum_members")),
        "expected enum_members budget error, got {e:?}"
    );
}

#[test]
fn pattern_bytes_cap_rejected() {
    let long_pattern = "a".repeat(5000);
    let src = format!(r#"{{"type":"string","pattern":"{long_pattern}"}}"#);
    let e = err(&src);
    assert!(
        matches!(e, SchemaError::CompileBudgetExceeded { ref stat, .. } if stat.contains("pattern_bytes")),
        "expected pattern_bytes budget error, got {e:?}"
    );
}

#[test]
fn pattern_properties_key_bytes_cap_rejected() {
    let long_key = "b".repeat(5000);
    let src =
        format!(r#"{{"type":"object","patternProperties":{{"{long_key}":{{"type":"string"}}}}}}"#);
    let e = err(&src);
    assert!(
        matches!(e, SchemaError::CompileBudgetExceeded { ref stat, .. } if stat.contains("pattern_bytes")),
        "expected pattern_bytes budget error, got {e:?}"
    );
}
