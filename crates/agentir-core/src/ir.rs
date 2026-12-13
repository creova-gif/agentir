//! Grammar IR — the tokenizer-independent intermediate representation
//! (plan §15: "tokenizer-independent" means the grammar IR is independent;
//! it is compiled *per* tokenizer downstream).
//!
//! v0 IR mirrors the validated schema dialect; FSM lowering and per-
//! tokenizer mask-table emission land in Phase 1 continuation.

use std::sync::Arc;

use crate::schema::{EnumValue, Schema};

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
    /// JSON object: ordered fields with required/optional markers.
    Object { fields: Arc<Vec<Field>> },
    /// JSON array of a single element type.
    Array(Arc<Node>),
    /// JSON string (any content in v0 — pattern constraints unsupported).
    String,
    /// JSON integer.
    Integer,
    /// JSON number — integer or float literal.
    Number,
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
                for f in fields.iter() {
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
            Node::Number => json!({"type": "number"}),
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
            fields: Arc::new(
                properties
                    .iter()
                    .map(|(name, sub)| Field {
                        name: name.clone(),
                        ty: lower(sub),
                        required: required.contains(name),
                    })
                    .collect(),
            ),
        },
        Schema::Array(inner) => Node::Array(Arc::new(lower(inner))),
        Schema::String => Node::String,
        Schema::Integer => Node::Integer,
        Schema::Number => Node::Number,
        Schema::Boolean => Node::Boolean,
        Schema::Null => Node::Null,
        Schema::Enum(values) => Node::Enum(Arc::new(values.clone())),
        Schema::Union(subs) => {
            // Flatten nested unions and dedup identical alternatives —
            // the machine pays a branch per alternative at every feed.
            let mut alts: Vec<Node> = Vec::new();
            for sub in subs {
                match lower(sub) {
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
    }
}
