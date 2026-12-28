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
//! `mask_table` carries the precomputed per-state bitmask table when the
//! artifact was built with one (see docs/architecture/MASK_TABLE.md).
//! States it doesn't cover — and artifacts built without a table — fall
//! back to live [`MaskProvider`] computation; the table is an
//! optimization cache, never a correctness dependency.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::Arc;

use crate::error::{ArtifactError, SchemaError, TokenizerError};
use crate::ir::{Field, Node};
use crate::mask::{MaskProvider, Vocab};
use crate::schema::EnumValue;
use crate::table::{compile_table, table_from_json, table_index, table_to_json, MaskTable};
use crate::DIALECT_VERSION;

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
    /// `$ref` arena — `Node::Ref { id }` resolves through `defs[id]`.
    /// Empty for ref-free documents.
    pub defs: Vec<Node>,
    /// Schema dialect the IR was compiled under.
    pub dialect: String,
    /// Optional tokenizer binding: which vocab the artifact was compiled
    /// against. `None` = portable IR only; any vocab may serve it.
    pub tokenizer: Option<TokenizerBinding>,
    /// Precomputed per-state mask table, if compiled with one. `None`
    /// means all masks are computed live at runtime.
    pub mask_table: Option<MaskTable>,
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
    /// `$ref` arena — omitted when empty (back-compat: ref-free
    /// artifacts carry no `defs` key at all).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    defs: Vec<Value>,
    tokenizer: Option<TokenizerBinding>,
    mask_table: Option<Value>,
    /// SHA-256 of the canonical envelope (this field absent). `None` in
    /// pre-hash v1 artifacts — those still load; writers always emit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sha256: Option<String>,
}

// (ArtifactRepr.mask_table stays a raw Value — the typed MaskTable is
// validated at the Artifact boundary via table_from_json.)

fn serialize_repr(repr: &ArtifactRepr) -> Result<Vec<u8>, ArtifactError> {
    serde_json::to_vec(repr).map_err(|e| ArtifactError::Corrupt {
        offset: 0,
        reason: format!("serialize: {e}"),
    })
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(64);
    for b in Sha256::digest(bytes) {
        let _ = std::fmt::Write::write_fmt(&mut out, format_args!("{b:02x}"));
    }
    out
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
//   {"kind":"object","fields":[..],"min_props"?,"max_props"?}
//   {"kind":"array","elem":<node>,"min_items"?,"max_items"?,"unique"?}
//   {"kind":"string","min_len"?,"max_len"?} | {"kind":"integer"|"number","min"?,"min_excl"?,"max"?,"max_excl"?,"multiple_of"?}
//   {"kind":"enum","values":[{"type":"str"|"int"|"float"|"bool"|"null","value":..}]}
//   {"kind":"union","alts":[<node>,...]}
//   {"kind":"ref","id":<u32>,"name":<str>} — arena index into top-level `defs`
//   {"kind":"boolean"} / {"kind":"null"} / {"kind":"any"}
// Object `map` member: {"patterns":[{"regex":<str>,"value":<node>},...],
// "additional":<node>|null} — omitted for closed objects.
// Constraint fields are omitted at defaults (back-compat: v1 readers
// default them to unconstrained).

fn node_to_json(n: &Node) -> Value {
    match n {
        Node::Object {
            fields,
            map,
            min_props,
            max_props,
        } => {
            let mut m = json!({
                "kind": "object",
                "fields": fields.iter().map(|f| json!({
                    "name": f.name,
                    "required": f.required,
                    "ty": node_to_json(&f.ty),
                })).collect::<Vec<_>>(),
            });
            if *min_props > 0 {
                m["min_props"] = json!(min_props);
            }
            if let Some(mx) = max_props {
                m["max_props"] = json!(mx);
            }
            if let Some(map) = map {
                m["map"] = json!({
                    "patterns": map.patterns.iter().map(|(p, ty)| json!({
                        "regex": p.source(),
                        "value": node_to_json(ty),
                    })).collect::<Vec<_>>(),
                    "additional": map.additional.as_ref().map(node_to_json)
                        .unwrap_or(Value::Bool(false)),
                });
            }
            m
        }
        Node::Array {
            elem,
            min_items,
            max_items,
            unique,
        } => {
            let mut m = json!({ "kind": "array", "elem": node_to_json(elem) });
            if *min_items > 0 {
                m["min_items"] = json!(min_items);
            }
            if let Some(mx) = max_items {
                m["max_items"] = json!(mx);
            }
            if *unique {
                m["unique"] = json!(true);
            }
            m
        }
        Node::Tuple {
            elems,
            rest,
            min_items,
            max_items,
            unique,
        } => {
            let mut m = json!({
                "kind": "tuple",
                "elems": elems
                    .iter()
                    .map(|e| node_to_json(e))
                    .collect::<Vec<_>>(),
                "rest": rest
                    .as_ref()
                    .map(|r| node_to_json(r))
                    .unwrap_or(Value::Bool(false)),
            });
            if *min_items > 0 {
                m["min_items"] = json!(min_items);
            }
            if let Some(mx) = max_items {
                m["max_items"] = json!(mx);
            }
            if *unique {
                m["unique"] = json!(true);
            }
            m
        }
        Node::String {
            min_len,
            max_len,
            pattern,
        } => {
            let mut m = json!({ "kind": "string" });
            if *min_len > 0 {
                m["min_len"] = json!(min_len);
            }
            if let Some(mx) = max_len {
                m["max_len"] = json!(mx);
            }
            if let Some(p) = pattern {
                m["pattern"] = json!(p.source());
            }
            m
        }
        Node::Integer { bounds } => {
            let mut m = json!({ "kind": "integer" });
            bounds_to_json(&mut m, bounds);
            m
        }
        Node::Number { bounds } => {
            let mut m = json!({ "kind": "number" });
            bounds_to_json(&mut m, bounds);
            m
        }
        Node::Boolean => json!({ "kind": "boolean" }),
        Node::Null => json!({ "kind": "null" }),
        Node::Enum(values) => json!({
            "kind": "enum",
            "values": values.iter().map(|v| match v {
                EnumValue::Str(s) => json!({ "type": "str", "value": s }),
                EnumValue::Int(i) => json!({ "type": "int", "value": i }),
                EnumValue::Float(r) => json!({ "type": "float", "value": r }),
                EnumValue::Bool(b) => json!({ "type": "bool", "value": b }),
                EnumValue::Null => json!({ "type": "null", "value": Value::Null }),
            }).collect::<Vec<_>>(),
        }),
        Node::Union(alts) => json!({
            "kind": "union",
            "alts": alts.iter().map(node_to_json).collect::<Vec<_>>(),
        }),
        Node::Ref { id, name } => json!({ "kind": "ref", "id": id, "name": name.as_ref() }),
        Node::Any => json!({ "kind": "any" }),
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
            let map = match obj.get("map") {
                None => None,
                Some(mv) => {
                    let mo = mv.as_object().ok_or_else(|| bad("map must be an object"))?;
                    let mut patterns = Vec::new();
                    if let Some(ps) = mo.get("patterns").and_then(Value::as_array) {
                        for pv in ps {
                            let po = pv
                                .as_object()
                                .ok_or_else(|| bad("map pattern must be object"))?;
                            let src = po
                                .get("regex")
                                .and_then(Value::as_str)
                                .ok_or_else(|| bad("map pattern missing `regex`"))?;
                            let dfa = Arc::new(
                                crate::pattern::PatternDfa::compile(src)
                                    .map_err(|e| bad(&format!("map pattern: {e}")))?,
                            );
                            let ty = value_to_node(
                                po.get("value")
                                    .ok_or_else(|| bad("map pattern missing `value`"))?,
                                depth + 1,
                            )?;
                            patterns.push((dfa, ty));
                        }
                    }
                    let additional = match mo.get("additional") {
                        None | Some(Value::Bool(false)) => None,
                        Some(av) => Some(value_to_node(av, depth + 1)?),
                    };
                    Some(std::sync::Arc::new(crate::ir::MapSpec {
                        patterns,
                        additional,
                    }))
                }
            };
            Ok(Node::Object {
                fields: std::sync::Arc::new(fields),
                map,
                min_props: u32_field(obj, "min_props")?.unwrap_or(0),
                max_props: u32_field(obj, "max_props")?,
            })
        }
        "array" => Ok(Node::Array {
            elem: std::sync::Arc::new(value_to_node(
                obj.get("elem")
                    .ok_or_else(|| bad("array node missing `elem`"))?,
                depth + 1,
            )?),
            min_items: u32_field(obj, "min_items")?.unwrap_or(0),
            max_items: u32_field(obj, "max_items")?,
            unique: obj.get("unique").and_then(Value::as_bool).unwrap_or(false),
        }),
        "tuple" => {
            let elems = obj
                .get("elems")
                .and_then(Value::as_array)
                .ok_or_else(|| bad("tuple node missing `elems`"))?
                .iter()
                .map(|e| value_to_node(e, depth + 1).map(std::sync::Arc::new))
                .collect::<Result<Vec<_>, _>>()?;
            let rest = match obj.get("rest") {
                None | Some(Value::Bool(false)) | Some(Value::Null) => None,
                Some(v) => Some(std::sync::Arc::new(value_to_node(v, depth + 1)?)),
            };
            Ok(Node::Tuple {
                elems,
                rest,
                min_items: u32_field(obj, "min_items")?.unwrap_or(0),
                max_items: u32_field(obj, "max_items")?,
                unique: obj.get("unique").and_then(Value::as_bool).unwrap_or(false),
            })
        }
        "string" => Ok(Node::String {
            min_len: u32_field(obj, "min_len")?.unwrap_or(0),
            max_len: u32_field(obj, "max_len")?,
            // Stored as source; recompiled here — a corrupt artifact
            // surfaces a load error, not a bad DFA.
            pattern: match obj.get("pattern").and_then(Value::as_str) {
                None => None,
                Some(src) => Some(Arc::new(
                    crate::pattern::PatternDfa::compile(src)
                        .map_err(|e| bad(&format!("node pattern: {e}")))?,
                )),
            },
        }),
        "integer" => Ok(Node::Integer {
            bounds: bounds_from_json(obj)?,
        }),
        "number" => Ok(Node::Number {
            bounds: bounds_from_json(obj)?,
        }),
        "boolean" => Ok(Node::Boolean),
        "null" => Ok(Node::Null),
        "any" => Ok(Node::Any),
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
                    "float" => EnumValue::Float(
                        val.as_str()
                            .ok_or_else(|| bad("float enum value not a repr string"))?
                            .to_string(),
                    ),
                    "bool" => EnumValue::Bool(
                        val.as_bool()
                            .ok_or_else(|| bad("bool enum value not a boolean"))?,
                    ),
                    "null" => EnumValue::Null,
                    _ => return Err(bad("enum value type must be str/int/float/bool/null")),
                });
            }
            Ok(Node::Enum(std::sync::Arc::new(values)))
        }
        "union" => {
            let alts_v = obj
                .get("alts")
                .and_then(Value::as_array)
                .ok_or_else(|| bad("union node missing `alts` array"))?;
            if alts_v.is_empty() {
                return Err(bad("union node `alts` must be non-empty"));
            }
            let mut alts = Vec::with_capacity(alts_v.len());
            for a in alts_v {
                alts.push(value_to_node(a, depth + 1)?);
            }
            Ok(Node::Union(std::sync::Arc::new(alts)))
        }
        "ref" => {
            let id = u32_field(obj, "id")?.ok_or_else(|| bad("ref node missing `id`"))?;
            let name: std::sync::Arc<str> = obj
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .into();
            Ok(Node::Ref { id, name })
        }
        other => Err(bad(&format!("unknown IR node kind `{other}`"))),
    }
}

fn bounds_to_json(m: &mut Value, b: &crate::schema::NumBounds) {
    if let Some(v) = b.min {
        m["min"] = json!(v);
    }
    if b.min_excl {
        m["min_excl"] = json!(true);
    }
    if let Some(v) = b.max {
        m["max"] = json!(v);
    }
    if b.max_excl {
        m["max_excl"] = json!(true);
    }
    if let Some(v) = b.multiple_of {
        m["multiple_of"] = json!(v);
    }
}

fn u32_field(
    obj: &serde_json::Map<String, Value>,
    name: &str,
) -> Result<Option<u32>, ArtifactError> {
    match obj.get(name) {
        None => Ok(None),
        Some(v) => v
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .map(Some)
            .ok_or_else(|| {
                bad(&format!(
                    "node field `{name}` must be a non-negative integer"
                ))
            }),
    }
}

fn bounds_from_json(
    obj: &serde_json::Map<String, Value>,
) -> Result<crate::schema::NumBounds, ArtifactError> {
    let f = |name: &str| -> Result<Option<f64>, ArtifactError> {
        match obj.get(name) {
            None => Ok(None),
            Some(v) => v
                .as_f64()
                .map(Some)
                .ok_or_else(|| bad(&format!("node field `{name}` must be a number"))),
        }
    };
    Ok(crate::schema::NumBounds {
        min: f("min")?,
        min_excl: obj
            .get("min_excl")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        max: f("max")?,
        max_excl: obj
            .get("max_excl")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        multiple_of: f("multiple_of")?,
    })
}

fn bad(reason: &str) -> ArtifactError {
    ArtifactError::InvalidStructure(reason.to_string())
}

/// Reject `Node::Ref` ids beyond the arena — every ref reachable from
/// the IR (and inside defs themselves) must resolve at load, not at
/// a mid-decode `DeadEnd`.
fn validate_ref_ids(n: &Node, len: u32) -> Result<(), ArtifactError> {
    match n {
        Node::Ref { id, name } => {
            if *id >= len {
                return Err(bad(&format!(
                    "ref id {id} (`{name}`) out of range — {len} defs"
                )));
            }
            Ok(())
        }
        Node::Object { fields, map, .. } => {
            fields
                .iter()
                .try_for_each(|f| validate_ref_ids(&f.ty, len))?;
            if let Some(m) = map {
                m.patterns
                    .iter()
                    .try_for_each(|(_, ty)| validate_ref_ids(ty, len))?;
                if let Some(a) = &m.additional {
                    validate_ref_ids(a, len)?;
                }
            }
            Ok(())
        }
        Node::Array { elem, .. } => validate_ref_ids(elem, len),
        Node::Tuple { elems, rest, .. } => {
            for e in elems {
                validate_ref_ids(e, len)?;
            }
            if let Some(r) = rest {
                validate_ref_ids(r, len)?;
            }
            Ok(())
        }
        Node::Union(alts) => alts.iter().try_for_each(|a| validate_ref_ids(a, len)),
        _ => Ok(()),
    }
}

impl Artifact {
    /// Compile a schema document into an unbound artifact (portable IR).
    /// `$ref` documents lower to `Node::Ref` + the defs arena.
    pub fn compile(schema_src: &str) -> Result<Self, SchemaError> {
        Self::compile_with(schema_src, &mut |_| {
            Err(SchemaError::UnsupportedKeyword {
                keyword: "external $ref (no resolver supplied)".into(),
                path: "$".into(),
            })
        })
    }

    /// Compile with an external-ref resolver — the resolver maps a
    /// document URI (`eslintrc.json`, `https://…/x.json`) to its
    /// JSON body; external defs intern into the same arena.
    pub fn compile_with<R: FnMut(&str) -> Result<serde_json::Value, SchemaError>>(
        schema_src: &str,
        resolver: &mut R,
    ) -> Result<Self, SchemaError> {
        let doc = crate::schema::parse_schema_doc_with(schema_src, resolver)?;
        let (ir, defs) = crate::ir::lower_doc(&doc);
        Ok(Self {
            ir,
            defs,
            dialect: SCHEMA_DIALECT.to_string(),
            tokenizer: None,
            mask_table: None,
        })
    }

    /// Compile and bind to a specific vocabulary.
    pub fn compile_for_vocab(schema_src: &str, vocab: &dyn Vocab) -> Result<Self, SchemaError> {
        Self::compile_for_vocab_with(schema_src, vocab, &mut |_| {
            Err(SchemaError::UnsupportedKeyword {
                keyword: "external $ref (no resolver supplied)".into(),
                path: "$".into(),
            })
        })
    }

    /// Vocabulary-bound compile with an external-ref resolver.
    pub fn compile_for_vocab_with<R: FnMut(&str) -> Result<serde_json::Value, SchemaError>>(
        schema_src: &str,
        vocab: &dyn Vocab,
        resolver: &mut R,
    ) -> Result<Self, SchemaError> {
        let mut a = Self::compile_with(schema_src, resolver)?;
        a.bind_vocab(vocab);
        Ok(a)
    }

    /// Compile, bind to `vocab`, and precompute the mask table up to
    /// `budget` expanded states (docs/architecture/MASK_TABLE.md).
    /// The returned table reports `budget_exceeded`/`coverage` honestly —
    /// a partial table is still useful (misses fall back to live compute).
    pub fn compile_with_table(
        schema_src: &str,
        vocab: &dyn Vocab,
        budget: usize,
    ) -> Result<(Self, MaskTable), SchemaError> {
        Self::compile_with_table_and(schema_src, vocab, budget, &mut |_| {
            Err(SchemaError::UnsupportedKeyword {
                keyword: "external $ref (no resolver supplied)".into(),
                path: "$".into(),
            })
        })
    }

    /// Table-bound compile with an external-ref resolver.
    pub fn compile_with_table_and<R: FnMut(&str) -> Result<serde_json::Value, SchemaError>>(
        schema_src: &str,
        vocab: &dyn Vocab,
        budget: usize,
        resolver: &mut R,
    ) -> Result<(Self, MaskTable), SchemaError> {
        let mut a = Self::compile_with(schema_src, resolver)?;
        a.bind_vocab(vocab);
        let table = compile_table(&a.ir, &a.defs, vocab, budget)?;
        a.mask_table = Some(table.clone());
        Ok((a, table))
    }

    fn bind_vocab(&mut self, vocab: &dyn Vocab) {
        self.tokenizer = Some(TokenizerBinding {
            kind: "hf-tokenizer-json".into(),
            fingerprint: vocab_fingerprint(vocab),
            vocab_size: vocab.len(),
        });
    }

    /// Serialize to `.air` bytes (compact JSON envelope) — the canonical
    /// payload is hashed first, then the `sha256` field is embedded.
    pub fn to_bytes(&self) -> Result<Vec<u8>, ArtifactError> {
        let mut repr = self.to_repr();
        repr.sha256 = Some(sha256_hex(&serialize_repr(&repr)?));
        serialize_repr(&repr)
    }

    /// Parse + validate `.air` bytes. When `sha256` is present the
    /// envelope is re-hashed with the field stripped — any tamper or
    /// bit-rot in `ir`/`defs`/`mask_table` is rejected before use.
    /// Pre-hash v1 artifacts (no field) load unchanged.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ArtifactError> {
        let mut repr: ArtifactRepr =
            serde_json::from_slice(bytes).map_err(|e| ArtifactError::Corrupt {
                offset: 0,
                reason: format!("parse: {e}"),
            })?;
        if let Some(declared) = repr.sha256.take() {
            let canonical = serialize_repr(&repr)?;
            let found = sha256_hex(&canonical);
            if found != declared {
                return Err(ArtifactError::Corrupt {
                    offset: 0,
                    reason: format!("sha256 mismatch: declared {declared}, computed {found}"),
                });
            }
        }
        Self::from_repr(repr)
    }

    fn to_repr(&self) -> ArtifactRepr {
        ArtifactRepr {
            air_version: AIR_VERSION,
            dialect: self.dialect.clone(),
            ir: node_to_json(&self.ir),
            defs: self.defs.iter().map(node_to_json).collect(),
            tokenizer: self.tokenizer.clone(),
            mask_table: self.mask_table.as_ref().map(table_to_json),
            sha256: None,
        }
    }

    /// Load from a `.air` file path.
    pub fn load(path: impl AsRef<Path>) -> Result<Self, ArtifactError> {
        let bytes = std::fs::read(path.as_ref()).map_err(|e| ArtifactError::Corrupt {
            offset: 0,
            reason: format!("read {}: {e}", path.as_ref().display()),
        })?;
        // Structural errors carry no file context — name the artifact
        // so `agentir inspect/explain/serve` failures are actionable.
        Self::from_bytes(&bytes).map_err(|e| match e {
            ArtifactError::InvalidStructure(msg) => {
                ArtifactError::InvalidStructure(format!("{}: {msg}", path.as_ref().display()))
            }
            other => other,
        })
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
        let mask_table = repr.mask_table.map(|v| table_from_json(&v)).transpose()?;
        let defs: Vec<Node> = repr
            .defs
            .iter()
            .map(|v| value_to_node(v, 0))
            .collect::<Result<_, _>>()?;
        let ir = value_to_node(&repr.ir, 0)?;
        // Arena-bound check — a dangling ref id is a corrupt artifact,
        // not a runtime dead-end surprise.
        let n = defs.len() as u32;
        validate_ref_ids(&ir, n)?;
        for d in &defs {
            validate_ref_ids(d, n)?;
        }
        Ok(Self {
            ir,
            defs,
            dialect: repr.dialect,
            tokenizer: repr.tokenizer,
            mask_table,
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
        if let Some(t) = &self.mask_table {
            if t.vocab_size != vocab.len() {
                return Err(TokenizerError::Mismatch {
                    expected: format!("mask-table-vocab#{}", t.vocab_size),
                    actual: format!("vocab#{}", vocab.len()),
                });
            }
            return Ok(MaskProvider::with_table(
                &self.ir,
                std::sync::Arc::new(self.defs.clone()),
                vocab,
                table_index(t),
            )
            .with_table_states(t.explored));
        }
        Ok(MaskProvider::with_defs(
            &self.ir,
            std::sync::Arc::new(self.defs.clone()),
            vocab,
        ))
    }

    /// The compiled grammar IR.
    pub fn ir(&self) -> &Node {
        &self.ir
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machine::{Lexeme, Machine};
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
    fn round_trip_union_ir() {
        let schema =
            r#"{"anyOf":[{"type":"string"},{"enum":["MIT","Apache-2.0"]},{"type":"integer"}]}"#;
        let a = Artifact::compile(schema).unwrap();
        let b = Artifact::from_bytes(&a.to_bytes().unwrap()).unwrap();
        assert_eq!(a.ir, b.ir);
    }

    #[test]
    fn round_trip_literal_leaves() {
        let schema = r#"{"type":"object","properties":{
            "ok":{"type":"boolean"},"n":{"type":"null"},"f":{"type":"number"},
            "pick":{"enum":[1.5,true,null,"x"]}},"required":["ok","pick"]}"#;
        let a = Artifact::compile(schema).unwrap();
        let b = Artifact::from_bytes(&a.to_bytes().unwrap()).unwrap();
        assert_eq!(a.ir, b.ir);
    }

    #[test]
    fn round_trip_constrained_nodes() {
        let schema = r#"{"type":"object","properties":{
            "tags":{"type":"array","items":{"type":"string","maxLength":8},
                    "minItems":1,"maxItems":4,"uniqueItems":true},
            "age":{"type":"integer","minimum":0,"exclusiveMaximum":150},
            "score":{"type":"number","multipleOf":0.5},
            "code":{"type":"string","minLength":2}
        },"required":["tags"],"minProperties":1,"maxProperties":4}"#;
        let a = Artifact::compile(schema).unwrap();
        let b = Artifact::from_bytes(&a.to_bytes().unwrap()).unwrap();
        assert_eq!(a.ir, b.ir);
        // unconstrained nodes stay identical to the pre-constraint wire
        let c = Artifact::compile(r#"{"type":"string"}"#).unwrap();
        let d = Artifact::from_bytes(&c.to_bytes().unwrap()).unwrap();
        assert_eq!(c.ir, d.ir);
    }

    #[test]
    fn round_trip_bound_and_provider_ok() {
        let a = Artifact::compile_for_vocab(SCHEMA, &TinyVocab).unwrap();
        let b = Artifact::from_bytes(&a.to_bytes().unwrap()).unwrap();
        assert!(b.provider(TinyVocab).is_ok());
    }

    #[test]
    fn artifact_with_mask_table_round_trip() {
        let (a, table) = Artifact::compile_with_table(SCHEMA, &TinyVocab, 64).unwrap();
        assert!(table.explored > 0);
        assert!(a.mask_table.is_some());
        let b = Artifact::from_bytes(&a.to_bytes().unwrap()).unwrap();
        assert_eq!(
            b.mask_table.as_ref().map(|t| t.explored),
            Some(table.explored)
        );
        let mut p = b.provider(TinyVocab).unwrap();
        // Provider carries the enumerated FSM-state count for
        // observability (bench matrix dimension); live-only providers
        // report None.
        assert_eq!(p.table_states(), Some(table.explored));
        // Start state must be table-covered: mask allows "{" (id 0).
        assert!(p.mask().allowed(0));
        p.feed_text("{").unwrap();
        assert!(p.mask().allowed(1)); // "\"a\"" field-name token
    }

    #[test]
    fn provider_without_table_reports_no_fsm_states() {
        let a = Artifact::compile_for_vocab(SCHEMA, &TinyVocab).unwrap();
        let p = a.provider(TinyVocab).unwrap();
        assert_eq!(p.table_states(), None);
    }

    #[test]
    fn corrupt_mask_table_rejected() {
        let (a, _) = Artifact::compile_with_table(SCHEMA, &TinyVocab, 8).unwrap();
        let mut v: Value = serde_json::from_slice(&a.to_bytes().unwrap()).unwrap();
        v.as_object_mut().unwrap().insert(
            "mask_table".into(),
            json!({"encoding":"bogus","entries":[]}),
        );
        // Strip the self-hash so the structural error (not tamper
        // rejection) is under test.
        v.as_object_mut().unwrap().remove("sha256");
        let bytes = serde_json::to_vec(&v).unwrap();
        assert!(matches!(
            Artifact::from_bytes(&bytes),
            Err(ArtifactError::InvalidStructure(_))
        ));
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
        // Strip the self-hash — version-skew diagnostic is under test.
        v.as_object_mut().unwrap().remove("sha256");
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
    fn self_hash_roundtrip_and_tamper_rejected() {
        let a = Artifact::compile(SCHEMA).unwrap();
        let bytes = a.to_bytes().unwrap();
        // Round-trip preserves the payload.
        assert!(Artifact::from_bytes(&bytes).is_ok());

        // Any payload edit with the declared hash intact → Corrupt.
        let mut v: Value = serde_json::from_slice(&bytes).unwrap();
        let obj = v.as_object_mut().unwrap();
        obj.insert("ir".into(), json!({"kind":"literal","value":"tampered"}));
        let tampered = serde_json::to_vec(&v).unwrap();
        match Artifact::from_bytes(&tampered) {
            Err(ArtifactError::Corrupt { reason, .. }) => {
                assert!(reason.contains("sha256 mismatch"), "{reason}")
            }
            other => panic!("expected sha256 Corrupt, got {other:?}"),
        }

        // A forged hash over the tampered payload verifies — integrity
        // check binds content to hash, it doesn't authenticate the writer.
        // (It still can't forge structure: recompute + structural checks
        // both run on every load.)
        let mut v2: Value = serde_json::from_slice(&bytes).unwrap();
        v2.as_object_mut().unwrap().remove("sha256");
        // Hashless v1 artifacts (written before the field existed) load.
        assert!(Artifact::from_bytes(&serde_json::to_vec(&v2).unwrap()).is_ok());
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
            defs: vec![],
            tokenizer: None,
            mask_table: None,
            sha256: None,
        };
        assert!(Artifact::from_repr(repr).is_err());
    }

    #[test]
    fn ref_doc_round_trip_preserves_defs() {
        let a = Artifact::compile(
            r##"{"type":"object","required":["v"],"properties":{
                "v":{"type":"integer"},
                "next":{"oneOf":[{"$ref":"#"},{"type":"null"}]}}}"##,
        )
        .unwrap();
        assert_eq!(a.defs.len(), 1);
        let b = Artifact::from_bytes(&a.to_bytes().unwrap()).unwrap();
        assert_eq!(b.defs.len(), 1);
        // Same decode behaviour through the round-trip.
        let mut m = Machine::with_defs(&b.ir, std::sync::Arc::new(b.defs.clone()));
        for lx in [
            Lexeme::LBrace,
            Lexeme::Str("v".into()),
            Lexeme::Colon,
            Lexeme::Int(1),
            Lexeme::Comma,
            Lexeme::Str("next".into()),
            Lexeme::Colon,
            Lexeme::Null,
            Lexeme::RBrace,
        ] {
            m.feed(&lx).unwrap();
        }
        assert!(m.is_complete());
    }

    #[test]
    fn dangling_ref_id_rejected_at_load() {
        let mut a =
            Artifact::compile(r##"{"$ref":"#/$defs/s","$defs":{"s":{"type":"string"}}}"##).unwrap();
        a.defs.clear();
        assert!(Artifact::from_bytes(&a.to_bytes().unwrap()).is_err());
    }

    #[test]
    fn round_trip_pattern_string() {
        let schema = r#"{"type":"object","properties":{
            "id":{"type":"string","pattern":"^v[0-9]+$"},
            "note":{"type":"string"}
        },"required":["id"]}"#;
        let a = Artifact::compile(schema).unwrap();
        let b = Artifact::from_bytes(&a.to_bytes().unwrap()).unwrap();
        assert_eq!(a.ir, b.ir);
    }

    #[test]
    fn round_trip_map_object() {
        let schema = r#"{"type":"object","patternProperties":{
            "^x-":{"type":"integer"}},
            "additionalProperties":{"type":"string"}}"#;
        let a = Artifact::compile(schema).unwrap();
        let b = Artifact::from_bytes(&a.to_bytes().unwrap()).unwrap();
        assert_eq!(a.ir, b.ir);
        // `additionalProperties:true` lowers to the open `any` node.
        let a = Artifact::compile(r#"{"type":"object","additionalProperties":true}"#).unwrap();
        let b = Artifact::from_bytes(&a.to_bytes().unwrap()).unwrap();
        assert_eq!(a.ir, b.ir);
    }
}
