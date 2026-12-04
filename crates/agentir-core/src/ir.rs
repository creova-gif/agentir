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
