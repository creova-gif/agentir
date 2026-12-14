//! Grammar IR — the tokenizer-independent intermediate representation
//! (plan §15: "tokenizer-independent" means the grammar IR is independent;
//! it is compiled *per* tokenizer downstream).
//!
//! v0 IR mirrors the validated schema dialect; FSM lowering and per-
//! tokenizer mask-table emission land in Phase 1 continuation.

use std::sync::Arc;

use crate::schema::{EnumValue, NumBounds, Schema};

/// Grammar IR node kinds.
///
/// Children are `Arc`-shared so `Node::clone` (invoked per simulated
/// token on the mask hot path) is a refcount bump, not a deep copy.
///
/// Serialization is hand-rolled in `artifact.rs` (`node_to_json` /
/// `node_from_json`) — serde derive on this recursive type overflows
/// trait resolution, and a manual mapping keeps the `.air` schema stable
/// and explicit.
#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    /// JSON object: ordered fields with required/optional markers,
    /// plus minProperties/maxProperties cardinality bounds. `map` is
    /// `Some` when `patternProperties`/`additionalProperties` admit
    /// keys beyond the named fields — `None` is the closed object
    /// (`additionalProperties` absent or `false`, dialect default).
    Object {
        fields: Arc<Vec<Field>>,
        map: Option<Arc<MapSpec>>,
        min_props: u32,
        max_props: Option<u32>,
    },
    /// JSON array of a single element type, plus minItems/maxItems/
    /// uniqueItems (scalar elements only).
    Array {
        elem: Arc<Node>,
        min_items: u32,
        max_items: Option<u32>,
        unique: bool,
    },
    /// JSON array with positional element schemas (`items` tuple form).
    /// `rest` admits elements past `elems.len()` (`additionalItems`);
    /// `None` = closed tuple.
    Tuple {
        elems: Vec<Arc<Node>>,
        rest: Option<Arc<Node>>,
        min_items: u32,
        max_items: Option<u32>,
        unique: bool,
    },
    /// JSON string, plus minLength/maxLength (chars) and an optional
    /// `pattern` (unanchored substring DFA — see `pattern.rs`).
    String {
        min_len: u32,
        max_len: Option<u32>,
        pattern: Option<Arc<crate::pattern::PatternDfa>>,
    },
    /// JSON integer, plus numeric bounds.
    Integer { bounds: NumBounds },
    /// JSON number — integer or float literal, plus bounds.
    Number { bounds: NumBounds },
    /// JSON `true`/`false`.
    Boolean,
    /// JSON `null`.
    Null,
    /// Closed set of literal values.
    Enum(Arc<Vec<EnumValue>>),
    /// Nondeterministic alternatives — from `oneOf`/`anyOf`/`type` arrays.
    /// The machine runs every alternative as a parallel branch and drops
    /// branches as they fail; `oneOf`'s exclusivity is approximated as
    /// `anyOf` (a local mask can't check uniqueness anyway).
    Union(Arc<Vec<Node>>),
    /// `$ref` to a named def — `id` indexes the document's `defs`
    /// arena; `name` is the JSON pointer it was interned under (kept
    /// for schema reconstruction + diagnostics). Cyclic defs are the
    /// point: the machine resolves the arena entry on demand, so a
    /// recursive schema is a finite graph, not an infinite tree.
    Ref { id: u32, name: Arc<str> },
    /// Any JSON value — the `true` schema. Reached via
    /// `additionalProperties: true` (or a `patternProperties`-matched
    /// key under an open object).
    Any,
}

/// One object field: name + type + whether it may be omitted.
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    pub name: String,
    pub ty: Node,
    pub required: bool,
}

/// `patternProperties` + `additionalProperties` — the object admits
/// keys beyond the named `fields`. Key resolution order (JSON Schema):
/// named `fields` first, then each `patterns` entry, then `additional`.
#[derive(Debug, Clone, PartialEq)]
pub struct MapSpec {
    /// Key regexes → value schema. Pairwise disjoint — a key matching
    /// two patterns would need value-level conjunction, so the parser
    /// rejects overlapping pairs (product-DFA emptiness check).
    pub patterns: Vec<(Arc<crate::pattern::PatternDfa>, Node)>,
    /// Fallback schema for keys neither named nor pattern-matched —
    /// `None` is `additionalProperties: false` (also the dialect's
    /// absent-default, consistent with closed `map: None` objects).
    /// `Some(Node::Any)` is `additionalProperties: true`.
    pub additional: Option<Node>,
}

impl Node {
    /// Reconstruct the JSON Schema document (agentir-schema/0.1 dialect)
    /// this IR was lowered from. Lossless for the supported fragment —
    /// used by provider adapters that accept `response_format` /
    /// guided-decoding schema parameters.
    pub fn to_json_schema(&self) -> serde_json::Value {
        use serde_json::{json, Map, Value};
        match self {
            Node::Object {
                fields,
                map,
                min_props,
                max_props,
            } => {
                let mut props = Map::new();
                let mut required = Vec::new();
                for f in fields.iter() {
                    props.insert(f.name.clone(), f.ty.to_json_schema());
                    if f.required {
                        required.push(Value::String(f.name.clone()));
                    }
                }
                let mut m = Map::new();
                m.insert("type".into(), json!("object"));
                m.insert("properties".into(), Value::Object(props));
                m.insert("required".into(), Value::Array(required));
                if let Some(map) = map {
                    if !map.patterns.is_empty() {
                        let pp: Map<String, Value> = map
                            .patterns
                            .iter()
                            .map(|(p, ty)| (p.source().to_string(), ty.to_json_schema()))
                            .collect();
                        m.insert("patternProperties".into(), Value::Object(pp));
                    }
                    m.insert(
                        "additionalProperties".into(),
                        map.additional
                            .as_ref()
                            .map(|a| a.to_json_schema())
                            .unwrap_or(Value::Bool(false)),
                    );
                }
                if *min_props > 0 {
                    m.insert("minProperties".into(), json!(min_props));
                }
                if let Some(mx) = max_props {
                    m.insert("maxProperties".into(), json!(mx));
                }
                Value::Object(m)
            }
            Node::Array {
                elem,
                min_items,
                max_items,
                unique,
            } => {
                let mut m = Map::new();
                m.insert("type".into(), json!("array"));
                m.insert("items".into(), elem.to_json_schema());
                if *min_items > 0 {
                    m.insert("minItems".into(), json!(min_items));
                }
                if let Some(mx) = max_items {
                    m.insert("maxItems".into(), json!(mx));
                }
                if *unique {
                    m.insert("uniqueItems".into(), json!(true));
                }
                Value::Object(m)
            }
            Node::Tuple {
                elems,
                rest,
                min_items,
                max_items,
                unique,
            } => {
                let mut m = Map::new();
                m.insert("type".into(), json!("array"));
                m.insert(
                    "items".into(),
                    Value::Array(elems.iter().map(|e| e.to_json_schema()).collect()),
                );
                if let Some(r) = rest {
                    m.insert("additionalItems".into(), r.to_json_schema());
                }
                if *min_items > 0 {
                    m.insert("minItems".into(), json!(min_items));
                }
                if let Some(mx) = max_items {
                    m.insert("maxItems".into(), json!(mx));
                }
                if *unique {
                    m.insert("uniqueItems".into(), json!(true));
                }
                Value::Object(m)
            }
            Node::String {
                min_len,
                max_len,
                pattern,
            } => {
                let mut m = Map::new();
                m.insert("type".into(), json!("string"));
                if *min_len > 0 {
                    m.insert("minLength".into(), json!(min_len));
                }
                if let Some(mx) = max_len {
                    m.insert("maxLength".into(), json!(mx));
                }
                if let Some(p) = pattern {
                    m.insert("pattern".into(), json!(p.source()));
                }
                Value::Object(m)
            }
            Node::Integer { bounds } => {
                let mut m = bounds.to_json();
                m.insert("type".into(), json!("integer"));
                Value::Object(m)
            }
            Node::Number { bounds } => {
                let mut m = bounds.to_json();
                m.insert("type".into(), json!("number"));
                Value::Object(m)
            }
            Node::Boolean => json!({"type": "boolean"}),
            Node::Null => json!({"type": "null"}),
            Node::Enum(values) => json!({
                "enum": values
                    .iter()
                    .map(|v| match v {
                        crate::schema::EnumValue::Str(s) => Value::String(s.clone()),
                        crate::schema::EnumValue::Int(i) => json!(i),
                        crate::schema::EnumValue::Float(r) => {
                            serde_json::from_str(r).unwrap_or(Value::Null)
                        }
                        crate::schema::EnumValue::Bool(b) => json!(b),
                        crate::schema::EnumValue::Null => Value::Null,
                    })
                    .collect::<Vec<_>>(),
            }),
            Node::Union(alts) => json!({
                "anyOf": alts
                    .iter()
                    .map(|a| a.to_json_schema())
                    .collect::<Vec<_>>(),
            }),
            Node::Ref { name, .. } => json!({ "$ref": name.as_ref() }),
            Node::Any => Value::Bool(true),
        }
    }
}

/// Lower a validated schema AST into the grammar IR.
///
/// Currently a normalization pass (ordering is preserved from the schema);
/// this is where future grammar-level optimizations (common-prefix factoring,
/// enum merging) will live — before any tokenizer coupling.
///
/// `def_names` maps `Schema::Ref` arena ids to their interned pointer
/// names (empty for documents without refs).
pub fn lower(schema: &Schema, def_names: &[String]) -> Node {
    match schema {
        Schema::Object {
            properties,
            required,
            map,
            min_props,
            max_props,
        } => Node::Object {
            fields: Arc::new(
                properties
                    .iter()
                    .map(|(name, sub)| Field {
                        name: name.clone(),
                        ty: lower(sub, def_names),
                        required: required.contains(name),
                    })
                    .collect(),
            ),
            map: map.as_ref().map(|m| {
                Arc::new(MapSpec {
                    patterns: m
                        .patterns
                        .iter()
                        .map(|(p, sub)| (p.clone(), lower(sub, def_names)))
                        .collect(),
                    additional: m.additional.as_ref().map(|a| lower(a, def_names)),
                })
            }),
            min_props: *min_props,
            max_props: *max_props,
        },
        Schema::Array {
            elem,
            min_items,
            max_items,
            unique,
        } => Node::Array {
            elem: Arc::new(lower(elem, def_names)),
            min_items: *min_items,
            max_items: *max_items,
            unique: *unique,
        },
        Schema::Tuple {
            elems,
            rest,
            min_items,
            max_items,
            unique,
        } => Node::Tuple {
            elems: elems
                .iter()
                .map(|e| Arc::new(lower(e, def_names)))
                .collect(),
            rest: rest.as_ref().map(|r| Arc::new(lower(r, def_names))),
            min_items: *min_items,
            max_items: *max_items,
            unique: *unique,
        },
        Schema::String {
            min_len,
            max_len,
            pattern,
        } => Node::String {
            min_len: *min_len,
            max_len: *max_len,
            pattern: pattern.clone(),
        },
        Schema::Integer { bounds } => Node::Integer { bounds: *bounds },
        Schema::Number { bounds } => Node::Number { bounds: *bounds },
        Schema::Boolean => Node::Boolean,
        Schema::Null => Node::Null,
        Schema::Enum(values) => Node::Enum(Arc::new(values.clone())),
        Schema::Union(subs) => {
            // Flatten nested unions and dedup identical alternatives —
            // the machine pays a branch per alternative at every feed.
            let mut alts: Vec<Node> = Vec::new();
            for sub in subs {
                match lower(sub, def_names) {
                    Node::Union(inner) => {
                        for a in inner.iter() {
                            if !alts.contains(a) {
                                alts.push(a.clone());
                            }
                        }
                    }
                    other => {
                        if !alts.contains(&other) {
                            alts.push(other);
                        }
                    }
                }
            }
            if let [only] = alts.as_slice() {
                only.clone()
            } else {
                Node::Union(Arc::new(alts))
            }
        }
        Schema::Ref(id) => Node::Ref {
            id: *id,
            name: def_names
                .get(*id as usize)
                .cloned()
                .unwrap_or_default()
                .into(),
        },
        // `not` is consumed by `conjoin` at parse; `reject_nots` keeps
        // it from reaching here. Fails closed (empty enum admits
        // nothing) if that invariant is ever violated.
        Schema::Not(_) => {
            debug_assert!(false, "Schema::Not reached lower");
            Node::Enum(Arc::new(Vec::new()))
        }
        Schema::Any => Node::Any,
    }
}

/// Lower a full schema document — root plus the `$ref` defs arena,
/// with pointer names carried into `Node::Ref::name`.
pub fn lower_doc(doc: &crate::schema::SchemaDoc) -> (Node, Vec<Node>) {
    let names: Vec<String> = doc.defs.iter().map(|d| d.name.clone()).collect();
    (
        lower(&doc.root, &names),
        doc.defs.iter().map(|d| lower(&d.schema, &names)).collect(),
    )
}
