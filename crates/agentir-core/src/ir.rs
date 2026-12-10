//! Grammar IR — the tokenizer-independent intermediate representation
//! (plan §15: "tokenizer-independent" means the grammar IR is independent;
//! it is compiled *per* tokenizer downstream).
//!
//! v0 IR mirrors the validated schema dialect; FSM lowering and per-
//! tokenizer mask-table emission land in Phase 1 continuation.

use crate::schema::{EnumValue, Schema};

/// Grammar IR node kinds.
///
/// Serialization is hand-rolled in `artifact.rs` (`node_to_json` /
/// `node_from_json`) — serde derive on this recursive type overflows
/// trait resolution, and a manual mapping keeps the `.air` schema stable
/// and explicit.
#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    /// JSON object: ordered fields with required/optional markers.
    Object { fields: Vec<Field> },
    /// JSON array of a single element type.
    Array(Box<Node>),
    /// JSON string (any content in v0 — pattern constraints unsupported).
    String,
    /// JSON integer.
    Integer,
    /// Closed set of literal values.
    Enum(Vec<EnumValue>),
}

/// One object field: name + type + whether it may be omitted.
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    pub name: String,
    pub ty: Node,
    pub required: bool,
}

impl Node {
    /// Reconstruct the JSON Schema document (agentir-schema/0.1 dialect)
    /// this IR was lowered from. Lossless for the supported fragment —
    /// used by provider adapters that accept `response_format` /
    /// guided-decoding schema parameters.
    pub fn to_json_schema(&self) -> serde_json::Value {
        use serde_json::{json, Map, Value};
        match self {
            Node::Object { fields } => {
                let mut props = Map::new();
                let mut required = Vec::new();
                for f in fields {
                    props.insert(f.name.clone(), f.ty.to_json_schema());
                    if f.required {
                        required.push(Value::String(f.name.clone()));
                    }
                }
                json!({
                    "type": "object",
                    "properties": Value::Object(props),
                    "required": Value::Array(required),
                })
            }
            Node::Array(inner) => json!({
                "type": "array",
                "items": inner.to_json_schema(),
            }),
            Node::String => json!({"type": "string"}),
            Node::Integer => json!({"type": "integer"}),
            Node::Enum(values) => json!({
                "enum": values
                    .iter()
                    .map(|v| match v {
                        crate::schema::EnumValue::Str(s) => Value::String(s.clone()),
                        crate::schema::EnumValue::Int(i) => json!(i),
                    })
                    .collect::<Vec<_>>(),
            }),
        }
    }
}

/// Lower a validated schema AST into the grammar IR.
///
/// Currently a normalization pass (ordering is preserved from the schema);
/// this is where future grammar-level optimizations (common-prefix factoring,
/// enum merging) will live — before any tokenizer coupling.
pub fn lower(schema: &Schema) -> Node {
    match schema {
        Schema::Object {
            properties,
            required,
        } => Node::Object {
            fields: properties
                .iter()
                .map(|(name, sub)| Field {
                    name: name.clone(),
                    ty: lower(sub),
                    required: required.contains(name),
                })
                .collect(),
        },
        Schema::Array(inner) => Node::Array(Box::new(lower(inner))),
        Schema::String => Node::String,
        Schema::Integer => Node::Integer,
        Schema::Enum(values) => Node::Enum(values.clone()),
    }
}
