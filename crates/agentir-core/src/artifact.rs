//! `.air` artifact format — compiled schema → portable grammar package.
//!
//! v0 layout (JSON envelope, spec: docs/architecture/ARTIFACT.md):
//!
//! ```json
//! {
//!   "air_version": 1,
//!   "dialect": "agentir-schema/0.1",
//!   "ir": { "kind": "object", "fields": [...] },
//!   "tokenizer": { "kind": "hf-tokenizer-json", "fingerprint": N,
//!                  "vocab_size": N } | null,
//!   "mask_table": null
//! }
//! ```
//!
//! `mask_table` is reserved for precomputed per-state bitmasks. It stays
//! `null` in v0: reachable-state enumeration is unbounded for string
//! content (the lexer buffers raw bytes; every distinct content prefix is
//! a distinct state). Exact tables require a prefix-trie quotient of the
//! lexer state — tracked as Phase-1 continuation work. Until then masks
//! are computed at runtime by [`MaskProvider`] and cached per session.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::Path;

use crate::error::{ArtifactError, SchemaError, TokenizerError};
use crate::ir::{Field, Node};
use crate::mask::{MaskProvider, Vocab};
use crate::schema::EnumValue;
use crate::{compile_schema, DIALECT_VERSION};

/// Artifact format version (the `air_version` field).
pub const AIR_VERSION: u32 = 1;
/// Magic string — artifacts are JSON envelopes, so magic is a field, not
/// a binary prefix. Kept as a constant for future binary framing.
pub const AIR_MAGIC: &str = "AIR1";
/// Schema dialect identifier recorded inside the artifact.
pub const SCHEMA_DIALECT: &str = DIALECT_VERSION;
/// Maximum IR nesting accepted on artifact load (matches schema bound).
const MAX_IR_DEPTH: usize = 128;

/// A compiled AgentIR artifact.
#[derive(Debug, Clone)]
pub struct Artifact {
    /// Grammar IR — tokenizer-independent validity core.
    pub ir: Node,
    /// Schema dialect the IR was compiled under.
    pub dialect: String,
    /// Optional tokenizer binding: which vocab the artifact was compiled
    /// against. `None` = portable IR only; any vocab may serve it.
    pub tokenizer: Option<TokenizerBinding>,
    /// Reserved: precomputed per-state mask table. Always `None` in v0 —
    /// see module docs for why enumeration is deferred.
    pub mask_table: Option<Value>,
}

/// Tokenizer identity binding — guards against serving an artifact with
/// the wrong vocabulary (plan §9 version-skew / TokenizerMismatch).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenizerBinding {
    /// Adapter kind, e.g. `hf-tokenizer-json`.
    pub kind: String,
    /// [`vocab_fingerprint`] of the bound vocabulary.
    pub fingerprint: u64,
    /// Vocab size at bind time.
    pub vocab_size: usize,
}

/// Wire representation — `ir` is a `serde_json::Value` produced by
/// [`node_to_json`]; hand-rolled because serde derive on the recursive
/// `Node` type overflows trait resolution.
#[derive(Serialize, Deserialize)]
struct ArtifactRepr {
    air_version: u32,
    dialect: String,
    ir: Value,
    tokenizer: Option<TokenizerBinding>,
    mask_table: Option<Value>,
}

/// Stable fingerprint of a vocabulary: len + every token's decoded text.
/// `None` entries hash as a sentinel so special tokens still contribute.
pub fn vocab_fingerprint(vocab: &dyn Vocab) -> u64 {
    let mut h = DefaultHasher::new();
    vocab.len().hash(&mut h);
    for id in 0..vocab.len() {
        match vocab.text(id) {
            Some(t) => {
                1u8.hash(&mut h);
                t.hash(&mut h);
            }
            None => 0u8.hash(&mut h),
        }
    }
    h.finish()
}

// ----- IR ↔ JSON (hand-rolled `.air` schema) -----
//
// Node shapes:
//   {"kind":"object","fields":[{"name":..,"required":..,"ty":<node>}]}
//   {"kind":"array","elem":<node>}
//   {"kind":"string"} | {"kind":"integer"}
//   {"kind":"enum","values":[{"type":"str","value":..}|{"type":"int","value":..}]}

fn node_to_json(n: &Node) -> Value {
    match n {
        Node::Object { fields } => json!({
            "kind": "object",
            "fields": fields.iter().map(|f| json!({
                "name": f.name,
                "required": f.required,
                "ty": node_to_json(&f.ty),
            })).collect::<Vec<_>>(),
        }),
        Node::Array(elem) => json!({ "kind": "array", "elem": node_to_json(elem) }),
        Node::String => json!({ "kind": "string" }),
        Node::Integer => json!({ "kind": "integer" }),
        Node::Enum(values) => json!({
            "kind": "enum",
            "values": values.iter().map(|v| match v {
                EnumValue::Str(s) => json!({ "type": "str", "value": s }),
                EnumValue::Int(i) => json!({ "type": "int", "value": i }),
            }).collect::<Vec<_>>(),
        }),
    }
}

fn value_to_node(v: &Value, depth: usize) -> Result<Node, ArtifactError> {
    if depth > MAX_IR_DEPTH {
        return Err(ArtifactError::InvalidStructure(format!(
            "IR nesting exceeds {MAX_IR_DEPTH}"
        )));
    }
    let obj = v
        .as_object()
        .ok_or_else(|| bad("IR node must be an object"))?;
    let kind = obj
        .get("kind")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("IR node missing `kind`"))?;
    match kind {
        "object" => {
            let fields_v = obj
                .get("fields")
                .and_then(Value::as_array)
                .ok_or_else(|| bad("object node missing `fields` array"))?;
            let mut fields = Vec::with_capacity(fields_v.len());
            for f in fields_v {
                let fo = f
                    .as_object()
                    .ok_or_else(|| bad("field must be an object"))?;
                let name = fo
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or_else(|| bad("field missing `name`"))?
                    .to_string();
                let required = fo
                    .get("required")
                    .and_then(Value::as_bool)
                    .ok_or_else(|| bad("field missing `required`"))?;
                let ty = value_to_node(
                    fo.get("ty").ok_or_else(|| bad("field missing `ty`"))?,
                    depth + 1,
                )?;
                fields.push(Field { name, ty, required });
            }
            Ok(Node::Object { fields })
        }
        "array" => Ok(Node::Array(Box::new(value_to_node(
            obj.get("elem")
                .ok_or_else(|| bad("array node missing `elem`"))?,
            depth + 1,
        )?))),
        "string" => Ok(Node::String),
        "integer" => Ok(Node::Integer),
        "enum" => {
            let values_v = obj
                .get("values")
                .and_then(Value::as_array)
                .ok_or_else(|| bad("enum node missing `values` array"))?;
            let mut values = Vec::with_capacity(values_v.len());
            for e in values_v {
                let eo = e
                    .as_object()
                    .ok_or_else(|| bad("enum value must be an object"))?;
                let t = eo
                    .get("type")
                    .and_then(Value::as_str)
                    .ok_or_else(|| bad("enum value missing `type`"))?;
                let val = eo
                    .get("value")
                    .ok_or_else(|| bad("enum value missing `value`"))?;
                values.push(match t {
                    "str" => EnumValue::Str(
                        val.as_str()
                            .ok_or_else(|| bad("str enum value not a string"))?
                            .to_string(),
                    ),
                    "int" => EnumValue::Int(
                        val.as_i64()
                            .ok_or_else(|| bad("int enum value not an integer"))?,
                    ),
                    _ => return Err(bad("enum value type must be `str` or `int`")),
                });
            }
            Ok(Node::Enum(values))
        }
        other => Err(bad(&format!("unknown IR node kind `{other}`"))),
    }
}

fn bad(reason: &str) -> ArtifactError {
    ArtifactError::InvalidStructure(reason.to_string())
}

impl Artifact {
    /// Compile a schema document into an unbound artifact (portable IR).
    pub fn compile(schema_src: &str) -> Result<Self, SchemaError> {
        Ok(Self {
            ir: compile_schema(schema_src)?,
            dialect: SCHEMA_DIALECT.to_string(),
            tokenizer: None,
            mask_table: None,
        })
    }

    /// Compile and bind to a specific vocabulary.
    pub fn compile_for_vocab(schema_src: &str, vocab: &dyn Vocab) -> Result<Self, SchemaError> {
        let mut a = Self::compile(schema_src)?;
        a.tokenizer = Some(TokenizerBinding {
            kind: "hf-tokenizer-json".into(),
            fingerprint: vocab_fingerprint(vocab),
            vocab_size: vocab.len(),
        });
        Ok(a)
    }

    /// Serialize to `.air` bytes (compact JSON envelope).
    pub fn to_bytes(&self) -> Result<Vec<u8>, ArtifactError> {
        let repr = ArtifactRepr {
            air_version: AIR_VERSION,
            dialect: self.dialect.clone(),
            ir: node_to_json(&self.ir),
            tokenizer: self.tokenizer.clone(),
            mask_table: self.mask_table.clone(),
        };
        serde_json::to_vec(&repr).map_err(|e| ArtifactError::Corrupt {
            offset: 0,
            reason: format!("serialize: {e}"),
        })
    }

    /// Parse + validate `.air` bytes.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ArtifactError> {
        let repr: ArtifactRepr =
            serde_json::from_slice(bytes).map_err(|e| ArtifactError::Corrupt {
                offset: 0,
                reason: format!("parse: {e}"),
            })?;
        Self::from_repr(repr)
    }

    /// Load from a `.air` file path.
    pub fn load(path: impl AsRef<Path>) -> Result<Self, ArtifactError> {
        let bytes = std::fs::read(path.as_ref()).map_err(|e| ArtifactError::Corrupt {
            offset: 0,
            reason: format!("read {}: {e}", path.as_ref().display()),
        })?;
        Self::from_bytes(&bytes)
    }

    fn from_repr(repr: ArtifactRepr) -> Result<Self, ArtifactError> {
        if repr.air_version != AIR_VERSION {
            return Err(ArtifactError::VersionSkew {
                found: repr.air_version,
                supported: format!("{AIR_VERSION}"),
            });
        }
        if repr.dialect != SCHEMA_DIALECT {
            return Err(ArtifactError::InvalidStructure(format!(
                "dialect `{}` unsupported (expected `{SCHEMA_DIALECT}`)",
                repr.dialect
            )));
        }
        if repr.mask_table.is_some() {
            return Err(ArtifactError::InvalidStructure(
                "mask_table present but unsupported in air_version 1".into(),
            ));
        }
        Ok(Self {
            ir: value_to_node(&repr.ir, 0)?,
            dialect: repr.dialect,
            tokenizer: repr.tokenizer,
            mask_table: repr.mask_table,
        })
    }

    /// Build a runtime mask provider over this artifact's IR.
    ///
    /// If the artifact carries a tokenizer binding, `vocab` must match its
    /// fingerprint — serving with the wrong vocab is a hard error, never
    /// a silent mis-mask (plan §16 TokenizerMismatch).
    pub fn provider(&self, vocab: impl Vocab + 'static) -> Result<MaskProvider, TokenizerError> {
        if let Some(b) = &self.tokenizer {
            let fp = vocab_fingerprint(&vocab);
            if fp != b.fingerprint || vocab.len() != b.vocab_size {
                return Err(TokenizerError::Mismatch {
                    expected: format!("{}#{}", b.kind, b.fingerprint),
                    actual: format!("vocab#{}", fp),
                });
            }
        }
        Ok(MaskProvider::new(&self.ir, vocab))
    }

    /// The compiled grammar IR.
    pub fn ir(&self) -> &Node {
        &self.ir
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mask::Vocab;

    struct TinyVocab;
    impl Vocab for TinyVocab {
        fn len(&self) -> usize {
            4
        }
        fn text(&self, id: usize) -> Option<&str> {
            ["{", "\"a\"", "1", "}"].get(id).copied()
        }
    }

    const SCHEMA: &str =
        r#"{"type":"object","properties":{"a":{"type":"integer"}},"required":["a"]}"#;

    #[test]
    fn round_trip_unbound() {
        let a = Artifact::compile(SCHEMA).unwrap();
        let bytes = a.to_bytes().unwrap();
        let b = Artifact::from_bytes(&bytes).unwrap();
        assert_eq!(a.ir, b.ir);
        assert!(b.tokenizer.is_none());
    }

    #[test]
    fn round_trip_nested_ir() {
        let schema = r#"{"type":"object","properties":{
            "user":{"type":"object","properties":{"name":{"type":"string"},"tags":{"type":"array","items":{"type":"integer"}}},"required":["name"]},
            "mode":{"enum":["fast","safe"]}},"required":["user","mode"]}"#;
        let a = Artifact::compile(schema).unwrap();
        let b = Artifact::from_bytes(&a.to_bytes().unwrap()).unwrap();
        assert_eq!(a.ir, b.ir);
    }

    #[test]
    fn round_trip_bound_and_provider_ok() {
        let a = Artifact::compile_for_vocab(SCHEMA, &TinyVocab).unwrap();
        let b = Artifact::from_bytes(&a.to_bytes().unwrap()).unwrap();
        assert!(b.provider(TinyVocab).is_ok());
    }

    #[test]
    fn provider_rejects_wrong_vocab() {
        struct OtherVocab;
        impl Vocab for OtherVocab {
            fn len(&self) -> usize {
                4
            }
            fn text(&self, id: usize) -> Option<&str> {
                ["[", "x", "2", "]"].get(id).copied()
            }
        }
        let a = Artifact::compile_for_vocab(SCHEMA, &TinyVocab).unwrap();
        assert!(matches!(
            a.provider(OtherVocab),
            Err(TokenizerError::Mismatch { .. })
        ));
    }

    #[test]
    fn version_skew_rejected() {
        let a = Artifact::compile(SCHEMA).unwrap();
        let mut v: Value = serde_json::from_slice(&a.to_bytes().unwrap()).unwrap();
        v.as_object_mut()
            .unwrap()
            .insert("air_version".into(), json!(99));
        let bytes = serde_json::to_vec(&v).unwrap();
        assert!(matches!(
            Artifact::from_bytes(&bytes),
            Err(ArtifactError::VersionSkew { .. })
        ));
    }

    #[test]
    fn bad_input_rejected() {
        assert!(Artifact::from_bytes(b"not json").is_err());
        assert!(Artifact::from_bytes(br#"{"air_version":1}"#).is_err());
    }

    #[test]
    fn ir_depth_bomb_rejected() {
        // Deeply nested arrays beyond MAX_IR_DEPTH.
        let mut v = json!({"kind":"integer"});
        for _ in 0..200 {
            v = json!({"kind":"array","elem":v});
        }
        let repr = ArtifactRepr {
            air_version: AIR_VERSION,
            dialect: SCHEMA_DIALECT.into(),
            ir: v,
            tokenizer: None,
            mask_table: None,
        };
        assert!(Artifact::from_repr(repr).is_err());
    }
}
