//! v0 schema dialect — the named supported fragment (plan §9, §17.7).
//!
//! Whitelist (anything else → `UnsupportedKeyword` with JSON path):
//!   type            — any scalar kind | "object" | "array" | array of kinds
//!   enum            — non-empty array of string/int/float/bool/null literals
//!   oneOf, anyOf    — unions (oneOf exclusivity unenforced = anyOf)
//!   properties      — object of property-name → subschema
//!   required        — array of property names (subset of `properties`)
//!   items           — single subschema (tuple form unsupported)
//!   additionalProperties — `false` (default-closed) | `true` (→ Node::Any) | subschema
//!   patternProperties — disjoint regex → subschema; may not collide with named fields
//!   minItems/maxItems/uniqueItems, minLength/maxLength, pattern,
//!   minProperties/maxProperties, minimum/maximum/exclusive*/multipleOf —
//!   per-kind constraint families; constraints filter `enum` members and
//!   reject on union nodes (conjunction unexpressible)
//!   $ref/$defs/definitions — local `#/…` pointers through the defs arena
//!   description, title, default, $comment, $id, $schema, examples,
//!   deprecated, format, readOnly/writeOnly, markdown*, allowComments,
//!   and any `x-` vendor key — annotations, ignored by compilation
//!
//!   `enum` may co-declare `type` when every member's JSON kind matches
//!   ({"type":"string","enum":[...]} — the `type` is redundant, not a
//!   constraint). See benchmarks/DIALECT_AUDIT.md for the real-schema
//!   frequencies that motivate this.
//!
//! `oneOf`/`anyOf` lower to nondeterministic unions (oneOf's exclusivity
//! is unenforced — treated as anyOf, a conformant superset); `type` arrays
//! of supported kinds lower the same way. Unions are exclusive
//! with enum/properties/items/other-union keywords on the same node.
//!
//! `$ref` resolves local JSON pointers (`#/...`) against the document
//! root through a cycle-safe arena: `parse_schema_doc` returns a
//! `SchemaDoc` whose `defs` arena backs every `Schema::Ref(id)`.
//! External refs, `$ref` with constraint-bearing siblings, and
//! unresolvable pointers are rejected. `parse_schema` keeps the strict
//! single-node contract and rejects `$ref` outright — ref-bearing
//! documents must go through `parse_schema_doc`.
//!
//! `additionalProperties` absent ⇒ closed object — an intentional
//! deviation from stock JSON Schema keeping the uniform invariant
//! "unlisted = unpermitted". Open maps spell it explicitly
//! (`additionalProperties: true` or a subschema).
//!
//! Explicitly unsupported: allOf/not/if-then-else, tuple items,
//! external $ref, validation-bearing $ref siblings.
//!
//! Bounds: nesting depth <= 16; these caps are the DoS surface controls
//! (compile-budget enforcement lands with the FSM lowerer).

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::Value;

use crate::error::SchemaError;

pub const MAX_DEPTH: usize = 16;

/// Schema-document byte cap — untrusted schemas are a DoS surface
/// (MASTER_PLAN T3). 1 MiB is far above any legitimate tool schema.
const MAX_SCHEMA_BYTES: usize = 1 << 20;
/// `enum` member cap — each member becomes mask states; tens is
/// typical, 1024 is generous.
const MAX_ENUM_MEMBERS: usize = 1024;
/// `pattern`/`patternProperties` source byte cap. The denylist for
/// catastrophic regexes is structural — the engine compiles to a dense
/// DFA (no backtracking) and regex-automata's own size limit fires
/// first; this bounds the *source* input.
const MAX_PATTERN_BYTES: usize = 4096;

fn budget_exceeded(path: &str, stat: String) -> SchemaError {
    SchemaError::CompileBudgetExceeded {
        path: path.to_string(),
        stat,
    }
}

/// Keywords recognized by the v0 dialect — constraint-bearing terms plus
/// ignorable annotations (non-validating metadata real schemas carry:
/// defaults, comments, formats, editor hints, vendor docs).
pub const ALLOWED_KEYWORDS: &[&str] = &[
    "type",
    "enum",
    "const",
    "oneOf",
    "anyOf",
    "allOf",
    "not",
    "properties",
    "required",
    "items",
    "additionalItems",
    "additionalProperties",
    "patternProperties",
    "minItems",
    "maxItems",
    "uniqueItems",
    "minLength",
    "maxLength",
    "pattern",
    "minProperties",
    "maxProperties",
    "minimum",
    "maximum",
    "exclusiveMinimum",
    "exclusiveMaximum",
    "multipleOf",
    "description",
    "title",
    "default",
    "$comment",
    "$id",
    "$schema",
    "examples",
    "deprecated",
    "format",
    "readOnly",
    "writeOnly",
    "markdownDescription",
    "markdownEnumDescriptions",
    "doNotSuggest",
    "allowComments",
    // vendor annotations observed in the wild (schemastore) — hints
    // with no validation semantics, whitelisted like `x-*`
    "tsType",
    "explainer",
    "reference",
    "reference metadata",
    "refUrl",
    "allowTrailingCommas",
    "deprecationMessage",
    "allowComments",
    "url",
    "import",
    "directory",
    "allowScripts",
    "options",
    "value",
    "$ref",
    "$defs",
    "definitions",
];

/// `x-*` vendor extension keys are always ignorable annotations.
fn ignorable_key(key: &str) -> bool {
    ALLOWED_KEYWORDS.contains(&key) || key.starts_with("x-")
}

/// Keywords that may sit beside a `$ref` without changing its meaning:
/// pure annotations plus the `$defs`/`definitions` containers the ref
/// itself may resolve into. Every other keyword conjoins a constraint —
/// unexpressible — so it must reject rather than silently drop.
const REF_SIBLING_OK: &[&str] = &[
    "$defs",
    "definitions",
    "$comment",
    "$id",
    "$schema",
    "title",
    "description",
    "default",
    "examples",
    "deprecated",
    "format",
    "readOnly",
    "writeOnly",
    "markdownDescription",
    "markdownEnumDescriptions",
    "doNotSuggest",
    "allowComments",
];

fn ref_sibling_ok(key: &str) -> bool {
    REF_SIBLING_OK.contains(&key) || key.starts_with("x-")
}

/// A validated subschema in the supported fragment.
#[derive(Debug, Clone, PartialEq)]
pub enum Schema {
    /// `{"type": "object", "properties": {...}, "required": [...]}`
    /// plus `minProperties`/`maxProperties` cardinality bounds and an
    /// optional `patternProperties`/`additionalProperties` map. `map`
    /// absent = closed object (the dialect's default — unknown keys
    /// reject, stricter than the spec's open default).
    Object {
        properties: Vec<(String, Schema)>,
        required: Vec<String>,
        map: Option<ObjectMap>,
        min_props: u32,
        max_props: Option<u32>,
    },
    /// `{"type": "array", "items": <schema>}` plus `minItems`/
    /// `maxItems`/`uniqueItems` (`unique` is scalar-elements only).
    Array {
        elem: Box<Schema>,
        min_items: u32,
        max_items: Option<u32>,
        unique: bool,
    },
    /// `{"type": "array", "items": [<schemas>]}` — positional tuple
    /// elements. `rest` (`additionalItems`) admits elements past
    /// `elems.len()`; absent = closed tuple (index ≥ len rejects —
    /// the dialect's unlisted=unpermitted convention, stricter than
    /// the spec where absent `additionalItems` is unconstrained).
    Tuple {
        elems: Vec<Schema>,
        rest: Option<Box<Schema>>,
        min_items: u32,
        max_items: Option<u32>,
        unique: bool,
    },
    /// `{"type": "string"}` plus `minLength`/`maxLength` (chars) and
    /// an optional `pattern` (unanchored regex — ECMA-262 semantics via
    /// a substring DFA; lookarounds/backrefs reject at parse).
    String {
        min_len: u32,
        max_len: Option<u32>,
        pattern: Option<Arc<crate::pattern::PatternDfa>>,
    },
    /// `{"type": "integer"}` plus numeric bounds.
    Integer { bounds: NumBounds },
    /// `{"type": "number"}` — integer or float literal, plus bounds.
    Number { bounds: NumBounds },
    /// `{"type": "boolean"}`
    Boolean,
    /// `{"type": "null"}`
    Null,
    /// `{"enum": [...]}` — string or integer literals only
    Enum(Vec<EnumValue>),
    /// `{"oneOf": [...]}` / `{"anyOf": [...]}` — nondeterministic
    /// alternatives. `oneOf`'s exclusivity constraint cannot be checked
    /// by a local token mask (a value matching two alternatives would
    /// only be detectable after the fact), so both keywords lower to
    /// the same union: the mask admits a prefix whenever ANY
    /// alternative still does. Sound (never masks a valid choice), a
    /// superset for `oneOf` (may admit an ambiguous-but-conformant
    /// value) — the standard approximation in constrained decoding.
    Union(Vec<Schema>),
    /// `{"$ref": "#<pointer>"}` — arena index into `SchemaDoc::defs`.
    /// The arena makes recursion expressible: a def's body may contain
    /// `Ref` back to itself or its ancestors.
    Ref(u32),
    /// `{"not": <schema>}` — parse-only: `not` never lowers to a node;
    /// it exists only to be consumed by `conjoin` (closed-object
    /// ∩ `not{required: [ks]}` = union of objects each forbidding one
    /// key). A `Not` surviving to lowering is a compile error.
    Not(Box<Schema>),
    /// The `true` schema — any JSON value. Written explicitly as
    /// `true` in subschema position, and used internally for
    /// `additionalProperties: true`.
    Any,
}

/// `patternProperties` + `additionalProperties` on an object —
/// admits keys beyond the named `properties`. Key resolution order
/// (JSON Schema): named property first, then each pattern entry,
/// then `additional`.
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectMap {
    /// Key regexes → value schema, pairwise disjoint. A key matching
    /// two patterns would need value-level conjunction (unexpressible),
    /// so parse rejects overlapping pairs and named keys that also
    /// match a pattern.
    pub patterns: Vec<(Arc<crate::pattern::PatternDfa>, Schema)>,
    /// Fallback for keys neither named nor pattern-matched. `None` is
    /// `additionalProperties: false` — also the dialect's default when
    /// the keyword is absent (stricter than spec, documented).
    /// `Some(Any)` is `additionalProperties: true`.
    pub additional: Option<Box<Schema>>,
}

/// A named def entry — `name` is the JSON pointer it was interned
/// under (`#/$defs/foo`, `#` for the document root).
#[derive(Debug, Clone, PartialEq)]
pub struct SchemaDef {
    pub name: String,
    pub schema: Schema,
}

/// A parsed schema document — root schema plus the `$ref` arena.
/// Documents without refs have an empty `defs`.
#[derive(Debug, Clone, PartialEq)]
pub struct SchemaDoc {
    pub root: Schema,
    pub defs: Vec<SchemaDef>,
}

/// Numeric bounds from `minimum`/`maximum`/`exclusiveMinimum`/
/// `exclusiveMaximum`/`multipleOf` (draft-2020 numeric form only —
/// the draft-4 boolean exclusive flags are rejected upstream).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct NumBounds {
    pub min: Option<f64>,
    pub min_excl: bool,
    pub max: Option<f64>,
    pub max_excl: bool,
    pub multiple_of: Option<f64>,
}

impl NumBounds {
    /// Any bound or modulus declared.
    pub fn any(&self) -> bool {
        self.min.is_some() || self.max.is_some() || self.multiple_of.is_some()
    }
    /// Value satisfies every declared bound (completion check).
    pub fn admits(&self, v: f64) -> bool {
        if let Some(m) = self.min {
            if if self.min_excl { v <= m } else { v < m } {
                return false;
            }
        }
        if let Some(m) = self.max {
            if if self.max_excl { v >= m } else { v > m } {
                return false;
            }
        }
        if let Some(m) = self.multiple_of {
            let r = v % m;
            if r.abs() > f64::EPSILON
                && (r - m).abs() > f64::EPSILON
                && (r + m).abs() > f64::EPSILON
            {
                return false;
            }
        }
        true
    }

    /// Serialize back to constraint keywords (for `to_json_schema`).
    pub fn to_json(&self) -> serde_json::Map<String, Value> {
        let mut m = serde_json::Map::new();
        if let Some(v) = self.min {
            let k = if self.min_excl {
                "exclusiveMinimum"
            } else {
                "minimum"
            };
            m.insert(k.into(), serde_json::json!(v));
        }
        if let Some(v) = self.max {
            let k = if self.max_excl {
                "exclusiveMaximum"
            } else {
                "maximum"
            };
            m.insert(k.into(), serde_json::json!(v));
        }
        if let Some(v) = self.multiple_of {
            m.insert("multipleOf".into(), serde_json::json!(v));
        }
        m
    }
}

/// Enum member — scalar JSON literals.
#[derive(Debug, Clone, PartialEq)]
pub enum EnumValue {
    Str(String),
    Int(i64),
    /// Non-integer number, stored as its source literal repr (e.g.
    /// `1.5`, `2e-3`). Completion compares by parsed f64; prefix
    /// admission compares the pending text against the repr — an
    /// equivalent-but-differently-spelled literal the model emits (e.g.
    /// `1.50` for member `1.5`) is admitted by text but rejected at
    /// completion... no: it compares equal by f64 and accepts. A
    /// different-precision *prefix* (e.g. member `1.5`, pending `1.50`)
    /// is conservatively rejected during buffering — documented
    /// completeness gap, same class as `oneOf`→`anyOf`.
    Float(String),
    Bool(bool),
    Null,
}

/// Parse + validate a schema node (JSON text) into the dialect AST.
/// Strict single-node contract: `$ref` is rejected — documents using
/// refs must go through `parse_schema_doc`.
pub fn parse_schema(source: &str) -> Result<Schema, SchemaError> {
    let doc = parse_schema_doc(source)?;
    if !doc.defs.is_empty() {
        return Err(SchemaError::UnsupportedKeyword {
            keyword: "$ref (use parse_schema_doc for ref-bearing documents)".into(),
            path: "$".into(),
        });
    }
    Ok(doc.root)
}

/// Parse a full schema document — resolves local `$ref` pointers
/// against the document root into the `defs` arena (cycle-safe:
/// `Schema::Ref` is an arena index, never inlined).
pub fn parse_schema_doc(source: &str) -> Result<SchemaDoc, SchemaError> {
    if source.len() > MAX_SCHEMA_BYTES {
        return Err(budget_exceeded(
            "$",
            format!("schema_bytes={} cap={MAX_SCHEMA_BYTES}", source.len()),
        ));
    }
    let value: Value = serde_json::from_str(source).map_err(|e| SchemaError::Parse {
        line: e.line(),
        column: e.column(),
        message: e.to_string(),
    })?;
    if !value.is_object() {
        return Err(SchemaError::NotAnObject {
            got: json_kind(&value).to_string(),
        });
    }
    parse_schema_doc_with(source, &mut |_| {
        Err(SchemaError::UnsupportedKeyword {
            keyword: "external $ref (no resolver supplied)".into(),
            path: "$".into(),
        })
    })
}

/// Parse a full schema document with an external-ref resolver —
/// `{"$ref": "eslintrc.json"}` / `{"$ref": "https://…/x.json#/y"}`
/// consult `resolver` for the document body; each external doc parses
/// into the same arena with URI-qualified pointers.
pub fn parse_schema_doc_with<R: FnMut(&str) -> Result<Value, SchemaError>>(
    source: &str,
    resolver: &mut R,
) -> Result<SchemaDoc, SchemaError> {
    if source.len() > MAX_SCHEMA_BYTES {
        return Err(budget_exceeded(
            "$",
            format!("schema_bytes={} cap={MAX_SCHEMA_BYTES}", source.len()),
        ));
    }
    let value: Value = serde_json::from_str(source).map_err(|e| SchemaError::Parse {
        line: e.line(),
        column: e.column(),
        message: e.to_string(),
    })?;
    if !value.is_object() {
        return Err(SchemaError::NotAnObject {
            got: json_kind(&value).to_string(),
        });
    }
    let mut interned = HashMap::new();
    let mut defs_table: Vec<(String, Option<Schema>)> = Vec::new();
    let mut ctx = ParseCtx {
        root: &value,
        doc_base: "",
        interned: &mut interned,
        defs: &mut defs_table,
        externals: Some(resolver),
    };
    let root = parse_node(&value, "$", 0, &mut ctx)?;
    for (name, schema) in ctx.defs.iter() {
        if let Some(s) = schema {
            reject_nots(s, name)?;
        }
    }
    reject_nots(&root, "$")?;
    let defs = defs_table
        .into_iter()
        .map(|(name, schema)| SchemaDef {
            name,
            schema: schema.expect("interned def unparsed"),
        })
        .collect();
    Ok(SchemaDoc { root, defs })
}

/// `Schema::Not` is parse-only — consumed inside `conjoin`; any
/// surviving node means `not` appeared outside an expressible
/// conjunction and must reject before lowering.
fn reject_nots(s: &Schema, path: &str) -> Result<(), SchemaError> {
    match s {
        Schema::Not(_) => Err(SchemaError::UnsupportedKeyword {
            keyword: "not (only expressible inside conjunction)".into(),
            path: path.into(),
        }),
        Schema::Object {
            properties, map, ..
        } => {
            for (n, sub) in properties {
                reject_nots(sub, &format!("{path}.{n}"))?;
            }
            if let Some(m) = map {
                for (i, (_, sub)) in m.patterns.iter().enumerate() {
                    reject_nots(sub, &format!("{path}.patternProperties[{i}]"))?;
                }
                if let Some(a) = &m.additional {
                    reject_nots(a, &format!("{path}.additionalProperties"))?;
                }
            }
            Ok(())
        }
        Schema::Array { elem, .. } => reject_nots(elem, &format!("{path}.items")),
        Schema::Tuple { elems, rest, .. } => {
            for (i, e) in elems.iter().enumerate() {
                reject_nots(e, &format!("{path}.items[{i}]"))?;
            }
            if let Some(r) = rest {
                reject_nots(r, &format!("{path}.additionalItems"))?;
            }
            Ok(())
        }
        Schema::Union(arms) => {
            for (i, a) in arms.iter().enumerate() {
                reject_nots(a, &format!("{path}[{i}]"))?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// `$ref` interning state for one document parse. `interned` maps a
/// JSON pointer to its arena id — registered *before* the body parses,
/// so a ref back to a still-parsing def resolves to its id immediately
/// (that's what makes cycles terminate).
struct ParseCtx<'a, R> {
    /// Root `Value` of the document THIS ctx parses — the main doc or
    /// an external doc mid-resolution. Local `#/x` pointers resolve
    /// against it.
    root: &'a Value,
    /// Prefix qualifying arena keys for this doc's pointers — `""` for
    /// the main doc, the URI for externals (`doc#/x` can't collide
    /// with `#/x`).
    doc_base: &'a str,
    interned: &'a mut HashMap<String, u32>,
    defs: &'a mut Vec<(String, Option<Schema>)>,
    externals: Option<&'a mut R>,
}

impl<'a, R> ParseCtx<'a, R>
where
    R: FnMut(&str) -> Result<Value, SchemaError>,
{
    /// Resolve a local `#/a/b` pointer against the document root.
    /// `~0`/`~1` unescaping applied per RFC 6901.
    fn resolve_pointer(&self, ptr: &str) -> Result<&'a Value, SchemaError> {
        let mut cur = self.root;
        if ptr == "#" {
            return Ok(cur);
        }
        let segs = ptr
            .strip_prefix("#/")
            .ok_or_else(|| SchemaError::UnsupportedKeyword {
                keyword: format!("non-local or malformed $ref `{ptr}`"),
                path: "$".into(),
            })?;
        for raw in segs.split('/') {
            let seg = raw.replace("~1", "/").replace("~0", "~");
            cur = cur
                .get(&seg)
                .ok_or_else(|| SchemaError::UnsupportedKeyword {
                    keyword: format!("unresolvable $ref `{ptr}`"),
                    path: "$".into(),
                })?;
        }
        Ok(cur)
    }

    /// Intern a `$ref` pointer → arena id, parsing the target body
    /// once. Registration precedes body parsing so cyclic refs
    /// terminate (`defs[id]` filled after the body returns).
    /// Non-`#` pointers route to the external resolver.
    fn intern(&mut self, ptr: &str, path: &str) -> Result<u32, SchemaError> {
        let key = if self.doc_base.is_empty() {
            ptr.to_string()
        } else {
            format!("{}{}", self.doc_base, ptr)
        };
        if let Some(id) = self.interned.get(&key) {
            return Ok(*id);
        }
        let (doc, frag) = match ptr.split_once('#') {
            Some((d, f)) => (d, format!("#{f}")),
            None => (ptr, "#".to_string()),
        };
        if !doc.is_empty() {
            return self.intern_external(doc, &frag, path);
        }
        let target = self.resolve_pointer(ptr)?;
        if !target.is_object() {
            return Err(SchemaError::UnsupportedKeyword {
                keyword: format!("$ref `{ptr}` targets a non-schema value"),
                path: path.into(),
            });
        }
        let id = self.defs.len() as u32;
        self.interned.insert(key.clone(), id);
        self.defs.push((key, None));
        // Refs inside a def body are resolved at *use* depth 0 —
        // the arena makes pointer indirection, not text nesting.
        let body = parse_node(target, ptr, 0, self)?;
        self.defs[id as usize].1 = Some(body);
        Ok(id)
    }

    /// Resolve an external ref `doc#frag`: the resolver supplies the
    /// document; a sub-context parses `frag` inside it with `doc` as
    /// the arena-key base, sharing the same defs/interned tables.
    fn intern_external(&mut self, doc: &str, frag: &str, path: &str) -> Result<u32, SchemaError> {
        // already interned under the external doc's base — skip the
        // resolver round-trip (may be a file read or network fetch)
        if let Some(id) = self.interned.get(&format!("{doc}{frag}")) {
            return Ok(*id);
        }
        let resolver =
            self.externals
                .as_deref_mut()
                .ok_or_else(|| SchemaError::UnsupportedKeyword {
                    keyword: format!("external $ref `{doc}` (no resolver supplied)"),
                    path: path.into(),
                })?;
        let doc_value = resolver(doc)?;
        if !doc_value.is_object() {
            return Err(SchemaError::UnsupportedKeyword {
                keyword: format!("external $ref `{doc}` is not a schema document"),
                path: path.into(),
            });
        }
        let mut sub = ParseCtx {
            root: &doc_value,
            doc_base: doc,
            interned: self.interned,
            defs: self.defs,
            externals: self.externals.as_deref_mut(),
        };
        sub.intern(frag, path)
    }
}

fn json_kind(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn child_path(parent: &str, key: &str) -> String {
    format!("{parent}.{key}")
}

fn parse_node<R>(
    value: &Value,
    path: &str,
    depth: usize,
    ctx: &mut ParseCtx<'_, R>,
) -> Result<Schema, SchemaError>
where
    R: FnMut(&str) -> Result<Value, SchemaError>,
{
    // Boolean subschemas (draft-6+): `true` accepts any value —
    // `additionalProperties: true` and `items: true` land here.
    // `false` (nothing accepts) can't lower — no empty-set node.
    if let Some(b) = value.as_bool() {
        return if b {
            Ok(Schema::Any)
        } else {
            Err(SchemaError::UnsupportedKeyword {
                keyword: "boolean `false` schema (unsatisfiable, unexpressible)".into(),
                path: path.to_string(),
            })
        };
    }
    let obj = value.as_object().ok_or_else(|| SchemaError::NotAnObject {
        got: json_kind(value).to_string(),
    })?;

    // `$ref` — local pointers only. Constraint-bearing siblings conjoin
    // with the ref target (`{$ref: T, type:…, oneOf:…}` = T ∩ sibling —
    // the github-workflow `types`/`eventObject` idiom). `conjoin` is a
    // bounded engine: it merges provably-compatible shapes (unions
    // distribute, open arms absorb, enums intersect, constraints merge)
    // and rejects honestly where intersection is unexpressible.
    // Annotations may co-exist freely.
    if let Some(r) = obj.get("$ref") {
        let ptr = r.as_str().ok_or_else(|| SchemaError::Parse {
            line: 0,
            column: 0,
            message: "$ref must be a string".into(),
        })?;
        let mut sib_map = serde_json::Map::new();
        for (key, v) in obj {
            if key != "$ref" && !ref_sibling_ok(key) {
                sib_map.insert(key.clone(), v.clone());
            }
        }
        let id = ctx.intern(ptr, path)?;
        if sib_map.is_empty() {
            return Ok(Schema::Ref(id));
        }
        let sib = parse_node(&Value::Object(sib_map), path, depth, ctx)?;
        let Some(target) = ctx.defs[id as usize].1.clone() else {
            // A ref still mid-body (self-recursive through a conjoined
            // ref) can't be intersected eagerly — honest reject.
            return Err(SchemaError::UnsupportedKeyword {
                keyword: format!("cyclic $ref `{ptr}` with constraint siblings"),
                path: path.to_string(),
            });
        };
        return conjoin(&target, &sib, ctx, path);
    }

    if depth > MAX_DEPTH {
        return Err(SchemaError::DepthExceeded {
            depth,
            max: MAX_DEPTH,
            path: path.to_string(),
        });
    }

    for key in obj.keys() {
        if !ignorable_key(key) {
            return Err(SchemaError::UnsupportedKeyword {
                keyword: key.clone(),
                path: child_path(path, key),
            });
        }
    }

    let cons = parse_cons(obj, path)?;

    // `enum` may co-declare `type` when redundant — every member's JSON
    // kind must agree with the declared type (real schemas write
    // {"type":"string","enum":[...]} routinely). `properties`/`items`
    // remain mutually exclusive. `const` is a single-member enum —
    // when both appear, `const` must be a member.
    // A union keyword takes precedence — `enum`/`const` conjoins with
    // the union in the union dispatch below (members filter through
    // the arms via `member_satisfies`).
    if (obj.contains_key("enum") || obj.contains_key("const"))
        && !(obj.contains_key("oneOf") || obj.contains_key("anyOf"))
    {
        if obj.contains_key("properties") || obj.contains_key("items") {
            return Err(SchemaError::InvalidEnum {
                path: path.to_string(),
                reason: "enum/const cannot be combined with properties/items".into(),
            });
        }
        if cons.array() || cons.object() {
            return Err(cons.misplaced(path));
        }
        let enum_src = match (obj.get("enum"), obj.get("const")) {
            (Some(e), None) => e.clone(),
            (None, Some(c)) => Value::Array(vec![c.clone()]),
            (Some(e), Some(c)) => {
                // both declared — const must be a member of enum
                let ok = e.as_array().is_some_and(|ms| ms.iter().any(|m| m == c));
                if !ok {
                    return Err(SchemaError::InvalidEnum {
                        path: child_path(path, "const"),
                        reason: "const is not a member of the declared enum".into(),
                    });
                }
                e.clone()
            }
            _ => {
                return Err(SchemaError::Parse {
                    line: 0,
                    column: 0,
                    message: "unreachable enum/const dispatch".into(),
                })
            }
        };
        let schema = parse_enum(&enum_src, path)?;
        let Schema::Enum(members) = schema else {
            unreachable!()
        };
        let members: Vec<EnumValue> = members
            .into_iter()
            .filter(|m| {
                match m {
                    EnumValue::Str(t) => {
                        let n = t.chars().count() as u32;
                        cons.min_len.is_none_or(|lo| n >= lo)
                            && cons.max_len.is_none_or(|hi| n <= hi)
                            && cons.pattern.as_ref().is_none_or(|p| p.matches(t))
                    }
                    EnumValue::Int(i) => cons.bounds.admits(*i as f64),
                    EnumValue::Float(r) => cons.bounds.admits(r.parse::<f64>().unwrap_or(f64::NAN)),
                    // non-string/number members accept no constraints;
                    // if string/num cons were declared the node errors
                    // below (no member carries them compatibly — but
                    // JSON Schema keeps bool/null members untouched).
                    _ => true,
                }
            })
            .collect();
        if members.is_empty() {
            return Err(SchemaError::InvalidEnum {
                path: path.to_string(),
                reason: "constraints exclude every enum member".into(),
            });
        }
        let schema = Schema::Enum(members);
        // `type` (string or kind array) may co-declare when redundant —
        // every member's JSON kind must match a declared kind.
        if let Some(t) = obj.get("type") {
            let declared: Vec<&str> = match t {
                Value::String(s) => vec![s.as_str()],
                Value::Array(kinds) => kinds.iter().filter_map(Value::as_str).collect(),
                _ => Vec::new(),
            };
            if !declared.is_empty() {
                let Schema::Enum(members) = &schema else {
                    unreachable!()
                };
                let ok = members.iter().all(|m| {
                    declared.iter().any(|d| {
                        matches!(
                            (*d, m),
                            ("string", EnumValue::Str(_))
                                | ("integer", EnumValue::Int(_))
                                | ("number", EnumValue::Int(_) | EnumValue::Float(_))
                                | ("boolean", EnumValue::Bool(_))
                                | ("null", EnumValue::Null)
                        )
                    })
                });
                if !ok {
                    return Err(SchemaError::InvalidEnum {
                        path: path.to_string(),
                        reason: format!("enum members do not match declared type {t}"),
                    });
                }
            }
        }
        return Ok(schema);
    }

    // `allOf` — conjunction of arms, folded through `conjoin`. The
    // merge engine is bounded: arms that can't intersect (distinct
    // patterns, unresolvable `not`, etc.) reject honestly.
    if let Some(all_of) = obj.get("allOf") {
        let arr = all_of.as_array().ok_or_else(|| SchemaError::Parse {
            line: 0,
            column: 0,
            message: "allOf must be a non-empty array of subschemas".into(),
        })?;
        if arr.is_empty() {
            return Err(SchemaError::Parse {
                line: 0,
                column: 0,
                message: "allOf must be a non-empty array of subschemas".into(),
            });
        }
        // node's own keys conjoin too — `{"allOf":…, "type":…}` =
        // sibling-shape ∩ fold(arms), same as `$ref` siblings.
        let mut sib_map = serde_json::Map::new();
        for (k, v) in obj {
            if k != "allOf" {
                sib_map.insert(k.clone(), v.clone());
            }
        }
        let mut it = arr.iter().enumerate();
        let (i0, first) = it.next().unwrap_or((0, &Value::Null));
        let mut acc = parse_node(
            first,
            &child_path(path, &format!("allOf[{i0}]")),
            depth + 1,
            ctx,
        )?;
        for (i, arm) in it {
            let arm = parse_node(
                arm,
                &child_path(path, &format!("allOf[{i}]")),
                depth + 1,
                ctx,
            )?;
            acc = conjoin(&acc, &arm, ctx, path)?;
        }
        if !sib_map.is_empty() {
            let sib = parse_node(&Value::Object(sib_map), path, depth, ctx)?;
            acc = conjoin(&acc, &sib, ctx, path)?;
        }
        return Ok(acc);
    }

    // `not` — parse-only `Schema::Not`; expressible only inside a
    // conjunction (`allOf` arm, or `$ref`/shape conjoin). A `Not`
    // reaching any other position fails to lower.
    if let Some(inner) = obj.get("not") {
        // node's own siblings conjoin: `{"not": X, "type": …}` =
        // shape ∩ Not(X).
        let mut sib_map = serde_json::Map::new();
        for (k, v) in obj {
            if k != "not" {
                sib_map.insert(k.clone(), v.clone());
            }
        }
        // The supported `not` target — `{type:object, required:[ks]}`
        // — is a *spec* object (open, keys required); the dialect's
        // closed-default would make required∉properties a parse error
        // before conjoin sees it. Synthesize the marker directly when
        // the form matches; anything else parses normally and
        // `conjoin_not` rejects it later.
        let inner_schema = match not_required_only(inner) {
            Some(required) => Schema::Object {
                properties: Vec::new(),
                required,
                map: Some(ObjectMap {
                    patterns: Vec::new(),
                    additional: Some(Box::new(Schema::Any)),
                }),
                min_props: 0,
                max_props: None,
            },
            None => parse_node(inner, &child_path(path, "not"), depth + 1, ctx)?,
        };
        let not = Schema::Not(Box::new(inner_schema));
        if sib_map.is_empty() {
            return Ok(not);
        }
        let sib = parse_node(&Value::Object(sib_map), path, depth, ctx)?;
        return conjoin(&sib, &not, ctx, path);
    }

    // `oneOf`/`anyOf` — union alternatives. A co-declared
    // `enum`/`properties`/`items`/`type`/constraints node conjoins
    // the union with its sibling shape (`{properties:…, oneOf:…}` =
    // Object ∩ Union — distributes per arm).
    for key in ["oneOf", "anyOf"] {
        if let Some(alts) = obj.get(key) {
            if (key == "oneOf" && obj.contains_key("anyOf"))
                || (key == "anyOf" && obj.contains_key("oneOf"))
            {
                return Err(SchemaError::UnsupportedKeyword {
                    keyword: format!("{key} combined with other-union"),
                    path: child_path(path, key),
                });
            }
            let arr = alts.as_array().ok_or_else(|| SchemaError::Parse {
                line: 0,
                column: 0,
                message: format!("{key} must be a non-empty array of subschemas"),
            })?;
            if arr.is_empty() {
                return Err(SchemaError::Parse {
                    line: 0,
                    column: 0,
                    message: format!("{key} must be a non-empty array of subschemas"),
                });
            }
            let mut subs = Vec::with_capacity(arr.len());
            for (i, sub) in arr.iter().enumerate() {
                subs.push(parse_node(
                    sub,
                    &child_path(path, &format!("{key}[{i}]")),
                    depth + 1,
                    ctx,
                )?);
            }
            let union = Schema::Union(subs);
            let mut sib_map = serde_json::Map::new();
            for (k, v) in obj {
                if k != key {
                    sib_map.insert(k.clone(), v.clone());
                }
            }
            if sib_map.is_empty() {
                return Ok(union);
            }
            let sib = parse_node(&Value::Object(sib_map), path, depth, ctx)?;
            return conjoin(&sib, &union, ctx, path);
        }
    }

    // `type` may be a single kind, an array of kinds, or absent. Absent
    // `type` means "the node's keywords constrain whichever kind they
    // apply to" — `{"pattern": p}` admits any value, constraining only
    // strings — which lowers to a union over all kinds. A node with no
    // interpretable keywords at all is the `true` schema.
    let (names, implicit): (Vec<&str>, bool) = match obj.get("type") {
        Some(Value::Array(kinds)) => {
            let mut names = Vec::with_capacity(kinds.len());
            for (i, k) in kinds.iter().enumerate() {
                names.push(k.as_str().ok_or_else(|| SchemaError::Parse {
                    line: 0,
                    column: 0,
                    message: format!("type[{i}] must be a kind-name string"),
                })?);
            }
            if names.is_empty() {
                return Err(SchemaError::Parse {
                    line: 0,
                    column: 0,
                    message: "type must name at least one kind".into(),
                });
            }
            (names, false)
        }
        Some(Value::String(s)) => (vec![s.as_str()], false),
        None => {
            let has_interpreted = obj.keys().any(|k| INTERPRETED_KEYS.contains(&k.as_str()));
            if !has_interpreted {
                return Ok(Schema::Any);
            }
            (ALL_KINDS.to_vec(), true)
        }
        Some(_) => {
            return Err(SchemaError::UnsupportedType {
                ty: "non-string type value".into(),
                path: child_path(path, "type"),
            })
        }
    };

    // A single explicit kind takes the single-type dispatch below;
    // multi-kind `type` arrays and typeless nodes route every keyword to
    // whichever kind arm it constrains — `{"type":["object","string"],
    // properties:…}` is `Object{…} | String`, `{"pattern":…}` typeless is
    // `String{pattern} | <six unconstrained kinds>`.
    if names.len() > 1 || implicit {
        return routed_union(obj, path, depth, &cons, ctx, &names);
    }
    let ty = names[0];

    match ty {
        "object" => {
            if cons.string() || cons.array() || cons.bounds.any() {
                return Err(cons.misplaced(path));
            }
            // bare `{type:object}` (no shape keywords) is "any object" —
            // matching `routed_union`'s unconstrained object arm. The
            // closed-object default applies only to shapes that carry
            // their own `properties`/map keywords.
            let has_shape = obj.keys().any(|k| {
                matches!(
                    k.as_str(),
                    "properties" | "required" | "additionalProperties" | "patternProperties"
                )
            });
            if has_shape {
                parse_object(obj, path, depth, &cons, ctx)
            } else {
                let mut o = open_object();
                if let Schema::Object {
                    min_props,
                    max_props,
                    ..
                } = &mut o
                {
                    *min_props = cons.min_props.unwrap_or(0);
                    *max_props = cons.max_props;
                }
                Ok(o)
            }
        }
        "array" => {
            if cons.string() || cons.object() || cons.bounds.any() {
                return Err(cons.misplaced(path));
            }
            // bare `{type:array}` = "array of anything" (spec-exact)
            if obj.contains_key("items") || obj.contains_key("additionalItems") {
                parse_array(obj, path, depth, &cons, ctx)
            } else {
                // `uniqueItems` on Any-elements can't dedupe composites
                if cons.unique {
                    return Err(SchemaError::UnsupportedKeyword {
                        keyword: "uniqueItems on composite elements".into(),
                        path: child_path(path, "uniqueItems"),
                    });
                }
                let mut a = open_array();
                if let Schema::Array {
                    min_items,
                    max_items,
                    ..
                } = &mut a
                {
                    *min_items = cons.min_items.unwrap_or(0);
                    *max_items = cons.max_items;
                }
                Ok(a)
            }
        }
        "string" => {
            if cons.array() || cons.object() || cons.bounds.any() || shape_keys(obj) {
                return Err(cons.misplaced(path));
            }
            Ok(Schema::String {
                min_len: cons.min_len.unwrap_or(0),
                max_len: cons.max_len,
                pattern: cons.pattern.clone(),
            })
        }
        "integer" => {
            if cons.string() || cons.array() || cons.object() || shape_keys(obj) {
                return Err(cons.misplaced(path));
            }
            Ok(Schema::Integer {
                bounds: cons.bounds,
            })
        }
        "number" => {
            if cons.string() || cons.array() || cons.object() || shape_keys(obj) {
                return Err(cons.misplaced(path));
            }
            Ok(Schema::Number {
                bounds: cons.bounds,
            })
        }
        "boolean" | "null" => {
            if cons.any() || shape_keys(obj) {
                return Err(cons.misplaced(path));
            }
            Ok(if ty == "boolean" {
                Schema::Boolean
            } else {
                Schema::Null
            })
        }
        other => Err(SchemaError::UnsupportedType {
            ty: other.to_string(),
            path: path.to_string(),
        }),
    }
}

/// Every supported kind — the implicit kind set for a typeless node
/// carrying interpretable keywords.
const ALL_KINDS: &[&str] = &[
    "object", "array", "string", "integer", "number", "boolean", "null",
];

/// Keywords that carry a mask-relevant constraint (vs. pure annotations).
/// A typeless node with none of these is `Any`.
const INTERPRETED_KEYS: &[&str] = &[
    "type",
    "enum",
    "oneOf",
    "anyOf",
    "properties",
    "required",
    "items",
    "additionalItems",
    "additionalProperties",
    "patternProperties",
    "minItems",
    "maxItems",
    "uniqueItems",
    "minLength",
    "maxLength",
    "pattern",
    "minProperties",
    "maxProperties",
    "minimum",
    "maximum",
    "exclusiveMinimum",
    "exclusiveMaximum",
    "multipleOf",
    "$ref",
];

/// Container shape keywords — `properties`/`required`/… — present on a
/// scalar `type` is a schema-author bug the strict dialect rejects rather
/// than silently drops.
fn shape_keys(obj: &serde_json::Map<String, Value>) -> bool {
    obj.keys().any(|k| {
        matches!(
            k.as_str(),
            "properties"
                | "required"
                | "items"
                | "additionalItems"
                | "additionalProperties"
                | "patternProperties"
        )
    })
}

/// Unconstrained object arm — any object (`map.additional = Any`). Used
/// for union members that declare `object`/`array` without shape keywords
/// (unconstrained members admit the whole kind, unlike the dialect's
/// closed default for an explicitly declared `{type:object}`).
fn open_object() -> Schema {
    Schema::Object {
        properties: Vec::new(),
        required: Vec::new(),
        map: Some(ObjectMap {
            patterns: Vec::new(),
            additional: Some(Box::new(Schema::Any)),
        }),
        min_props: 0,
        max_props: None,
    }
}

fn open_array() -> Schema {
    Schema::Array {
        elem: Box::new(Schema::Any),
        min_items: 0,
        max_items: None,
        unique: false,
    }
}

/// Multi-kind `type` array or typeless node: every interpreted keyword
/// routes to whichever kind arm it constrains; unconstrained kinds admit
/// the whole kind. A keyword finding no compatible arm rejects — nothing
/// is silently dropped.
fn routed_union<R>(
    obj: &serde_json::Map<String, Value>,
    path: &str,
    depth: usize,
    cons: &Cons,
    ctx: &mut ParseCtx<'_, R>,
    names: &[&str],
) -> Result<Schema, SchemaError>
where
    R: FnMut(&str) -> Result<Value, SchemaError>,
{
    if obj.contains_key("enum") {
        return Err(SchemaError::UnsupportedKeyword {
            keyword: "type-array combined with enum".into(),
            path: child_path(path, "type"),
        });
    }
    let obj_keys = obj.keys().any(|k| {
        matches!(
            k.as_str(),
            "properties" | "required" | "additionalProperties" | "patternProperties"
        )
    });
    let arr_keys = obj.contains_key("items") || obj.contains_key("additionalItems");
    let mut subs = Vec::with_capacity(names.len());
    let (mut str_ok, mut num_ok, mut obj_ok, mut arr_ok) = (false, false, false, false);
    for name in names {
        let sub = match *name {
            "object" => {
                obj_ok = true;
                if obj_keys || cons.object() {
                    parse_object(obj, path, depth, cons, ctx)?
                } else {
                    open_object()
                }
            }
            "array" => {
                arr_ok = true;
                if arr_keys || cons.array() {
                    parse_array(obj, path, depth, cons, ctx)?
                } else {
                    open_array()
                }
            }
            scalar => {
                let mut sub = scalar_kind(scalar, path)?;
                match &mut sub {
                    Schema::String {
                        min_len,
                        max_len,
                        pattern,
                    } if cons.string() => {
                        *min_len = cons.min_len.unwrap_or(0);
                        *max_len = cons.max_len;
                        *pattern = cons.pattern.clone();
                        str_ok = true;
                    }
                    Schema::Integer { bounds } | Schema::Number { bounds } if cons.bounds.any() => {
                        *bounds = cons.bounds;
                        num_ok = true;
                    }
                    _ => {}
                }
                sub
            }
        };
        subs.push(sub);
    }
    if (cons.string() && !str_ok)
        || (cons.bounds.any() && !num_ok)
        || (cons.array() && !arr_ok)
        || (cons.object() && !obj_ok)
        || (obj_keys && !obj_ok)
        || (arr_keys && !arr_ok)
    {
        return Err(cons.misplaced(path));
    }
    Ok(Schema::Union(subs))
}

/// Scalar kind name inside a `type` array — `{"type":["string","integer"]}`.
/// Every supported scalar kind lowers; object/array remain rejected
/// (a union entry needs its own shape keywords).
fn scalar_kind(name: &str, path: &str) -> Result<Schema, SchemaError> {
    match name {
        "string" => Ok(Schema::String {
            min_len: 0,
            max_len: None,
            pattern: None,
        }),
        "integer" => Ok(Schema::Integer {
            bounds: NumBounds::default(),
        }),
        "number" => Ok(Schema::Number {
            bounds: NumBounds::default(),
        }),
        "boolean" => Ok(Schema::Boolean),
        "null" => Ok(Schema::Null),
        other => Err(SchemaError::UnsupportedType {
            ty: other.to_string(),
            path: path.to_string(),
        }),
    }
}

/// Constraint keyword bag extracted from a schema node — applied to
/// whichever compatible node kind the node declares; a keyword present
/// with no compatible kind is an error.
#[derive(Default)]
struct Cons {
    min_len: Option<u32>,
    max_len: Option<u32>,
    pattern: Option<Arc<crate::pattern::PatternDfa>>,
    min_items: Option<u32>,
    max_items: Option<u32>,
    unique: bool,
    min_props: Option<u32>,
    max_props: Option<u32>,
    bounds: NumBounds,
}

fn u32_kw(
    obj: &serde_json::Map<String, Value>,
    name: &str,
    path: &str,
) -> Result<Option<u32>, SchemaError> {
    match obj.get(name) {
        None => Ok(None),
        Some(v) => v
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .map(Some)
            .ok_or_else(|| SchemaError::Parse {
                line: 0,
                column: 0,
                message: format!("{name} at {path} must be a non-negative integer"),
            }),
    }
}

fn f64_kw(
    obj: &serde_json::Map<String, Value>,
    name: &str,
    path: &str,
) -> Result<Option<f64>, SchemaError> {
    match obj.get(name) {
        None => Ok(None),
        Some(v) => v
            .as_f64()
            .filter(|n| n.is_finite())
            .map(Some)
            .ok_or_else(|| SchemaError::Parse {
                line: 0,
                column: 0,
                message: format!("{name} at {path} must be a finite number"),
            }),
    }
}

fn parse_cons(obj: &serde_json::Map<String, Value>, path: &str) -> Result<Cons, SchemaError> {
    let mut c = Cons {
        min_len: u32_kw(obj, "minLength", path)?,
        max_len: u32_kw(obj, "maxLength", path)?,
        // `pattern` compiles eagerly — a malformed regex surfaces at
        // parse with the source, not mid-compile.
        pattern: match obj.get("pattern") {
            None => None,
            Some(v) => {
                let src = v.as_str().ok_or_else(|| SchemaError::Parse {
                    line: 0,
                    column: 0,
                    message: format!("pattern at {path} must be a string"),
                })?;
                if src.len() > MAX_PATTERN_BYTES {
                    return Err(budget_exceeded(
                        path,
                        format!("pattern_bytes={} cap={MAX_PATTERN_BYTES}", src.len()),
                    ));
                }
                Some(Arc::new(crate::pattern::PatternDfa::compile(src).map_err(
                    |e| SchemaError::Parse {
                        line: 0,
                        column: 0,
                        message: format!("pattern at {path}: {e}"),
                    },
                )?))
            }
        },
        min_items: u32_kw(obj, "minItems", path)?,
        max_items: u32_kw(obj, "maxItems", path)?,
        unique: matches!(obj.get("uniqueItems"), Some(Value::Bool(true))),
        min_props: u32_kw(obj, "minProperties", path)?,
        max_props: u32_kw(obj, "maxProperties", path)?,
        bounds: NumBounds {
            min: f64_kw(obj, "minimum", path)?,
            max: f64_kw(obj, "maximum", path)?,
            multiple_of: f64_kw(obj, "multipleOf", path)?,
            ..NumBounds::default()
        },
    };
    // `uniqueItems: false` is an accepted no-op; non-bool is an error.
    if let Some(v) = obj.get("uniqueItems") {
        if !v.is_boolean() {
            return Err(SchemaError::Parse {
                line: 0,
                column: 0,
                message: format!("uniqueItems at {path} must be a boolean"),
            });
        }
    }
    // exclusiveMinimum/Maximum: draft-2020 numeric form only; the
    // draft-4 boolean flags are rejected rather than silently shifted.
    for (kw, is_min) in [("exclusiveMinimum", true), ("exclusiveMaximum", false)] {
        if let Some(v) = obj.get(kw) {
            match v.as_f64().filter(|n| n.is_finite()) {
                Some(n) => {
                    if is_min {
                        c.bounds.min = Some(n);
                        c.bounds.min_excl = true;
                    } else {
                        c.bounds.max = Some(n);
                        c.bounds.max_excl = true;
                    }
                }
                None => {
                    return Err(SchemaError::UnsupportedKeyword {
                        keyword: format!("{kw} (boolean draft-4 form unsupported)"),
                        path: child_path(path, kw),
                    })
                }
            }
        }
    }
    // Sanity: declared min<=max pairs and positive modulus.
    if let (Some(a), Some(b)) = (c.min_len, c.max_len) {
        if a > b {
            return Err(SchemaError::Parse {
                line: 0,
                column: 0,
                message: format!("minLength {a} > maxLength {b} at {path}"),
            });
        }
    }
    if let (Some(a), Some(b)) = (c.min_items, c.max_items) {
        if a > b {
            return Err(SchemaError::Parse {
                line: 0,
                column: 0,
                message: format!("minItems {a} > maxItems {b} at {path}"),
            });
        }
    }
    if let (Some(a), Some(b)) = (c.min_props, c.max_props) {
        if a > b {
            return Err(SchemaError::Parse {
                line: 0,
                column: 0,
                message: format!("minProperties {a} > maxProperties {b} at {path}"),
            });
        }
    }
    let b = &c.bounds;
    if let (Some(lo), Some(hi)) = (b.min, b.max) {
        if lo > hi || (lo == hi && (b.min_excl || b.max_excl)) {
            return Err(SchemaError::Parse {
                line: 0,
                column: 0,
                message: format!("empty numeric range [{lo},{hi}] at {path}"),
            });
        }
    }
    if let Some(m) = b.multiple_of {
        if m <= 0.0 {
            return Err(SchemaError::Parse {
                line: 0,
                column: 0,
                message: format!("multipleOf at {path} must be positive"),
            });
        }
    }
    Ok(c)
}

impl Cons {
    fn any(&self) -> bool {
        self.min_len.is_some()
            || self.max_len.is_some()
            || self.min_items.is_some()
            || self.max_items.is_some()
            || self.unique
            || self.min_props.is_some()
            || self.max_props.is_some()
            || self.bounds.any()
            || self.pattern.is_some()
    }
    /// String constraints present (length bounds or `pattern`).
    fn string(&self) -> bool {
        self.min_len.is_some() || self.max_len.is_some() || self.pattern.is_some()
    }
    /// Array constraints present.
    fn array(&self) -> bool {
        self.min_items.is_some() || self.max_items.is_some() || self.unique
    }
    /// Object-cardinality constraints present.
    fn object(&self) -> bool {
        self.min_props.is_some() || self.max_props.is_some()
    }
    fn misplaced(&self, path: &str) -> SchemaError {
        SchemaError::UnsupportedKeyword {
            keyword: "constraint keyword on incompatible type".into(),
            path: path.to_string(),
        }
    }
}

fn parse_enum(value: &Value, path: &str) -> Result<Schema, SchemaError> {
    let arr = value.as_array().ok_or_else(|| SchemaError::InvalidEnum {
        path: path.to_string(),
        reason: "enum must be an array".into(),
    })?;
    if arr.is_empty() {
        return Err(SchemaError::InvalidEnum {
            path: path.to_string(),
            reason: "enum must be non-empty".into(),
        });
    }
    if arr.len() > MAX_ENUM_MEMBERS {
        return Err(budget_exceeded(
            path,
            format!("enum_members={} cap={MAX_ENUM_MEMBERS}", arr.len()),
        ));
    }
    let mut values = Vec::with_capacity(arr.len());
    for (i, v) in arr.iter().enumerate() {
        let member = match v {
            Value::String(s) => EnumValue::Str(s.clone()),
            Value::Number(n) => {
                if let Some(i) = n.as_i64() {
                    EnumValue::Int(i)
                } else {
                    EnumValue::Float(n.to_string())
                }
            }
            Value::Bool(b) => EnumValue::Bool(*b),
            Value::Null => EnumValue::Null,
            other => {
                return Err(SchemaError::InvalidEnum {
                    path: child_path(path, &format!("enum[{i}]")),
                    reason: format!("unsupported member type {}", json_kind(other)),
                })
            }
        };
        values.push(member);
    }
    Ok(Schema::Enum(values))
}

fn parse_object<R>(
    obj: &serde_json::Map<String, Value>,
    path: &str,
    depth: usize,
    cons: &Cons,
    ctx: &mut ParseCtx<'_, R>,
) -> Result<Schema, SchemaError>
where
    R: FnMut(&str) -> Result<Value, SchemaError>,
{
    // patternProperties — key regexes → value schemas. Pairwise
    // disjointness is required: a key matching two entries would need
    // value-level conjunction the mask can't express, so overlap
    // (product-DFA emptiness) and named-key collisions reject at parse.
    let mut patterns: Vec<(Arc<crate::pattern::PatternDfa>, Schema)> = Vec::new();
    if let Some(pp) = obj.get("patternProperties") {
        let pp = pp.as_object().ok_or_else(|| SchemaError::NotAnObject {
            got: json_kind(pp).to_string(),
        })?;
        for (src, subschema) in pp {
            let p = child_path(path, &format!("patternProperties.{src}"));
            if src.len() > MAX_PATTERN_BYTES {
                return Err(budget_exceeded(
                    &p,
                    format!("pattern_bytes={} cap={MAX_PATTERN_BYTES}", src.len()),
                ));
            }
            let dfa = Arc::new(crate::pattern::PatternDfa::compile(src).map_err(|e| {
                SchemaError::Parse {
                    line: 0,
                    column: 0,
                    message: format!("patternProperties at {p}: {e}"),
                }
            })?);
            for (prev, _) in &patterns {
                if dfa.intersects(prev) {
                    return Err(SchemaError::UnsupportedKeyword {
                        keyword: format!(
                            "overlapping patternProperties `{src}` (multi-match needs conjunction)"
                        ),
                        path: p,
                    });
                }
            }
            patterns.push((dfa, parse_node(subschema, &p, depth + 1, ctx)?));
        }
    }

    // additionalProperties — absent or `false` = closed (dialect
    // default for non-matching keys, stricter than the spec's open
    // default); `true` = `Schema::Any`; a schema object parses
    // recursively.
    let mut additional: Option<Box<Schema>> = None;
    if let Some(ap) = obj.get("additionalProperties") {
        match ap {
            Value::Bool(false) => {}
            _ => {
                let p = child_path(path, "additionalProperties");
                additional = Some(Box::new(parse_node(ap, &p, depth + 1, ctx)?));
            }
        }
    }

    let mut properties = Vec::new();
    if let Some(props) = obj.get("properties") {
        let props = props.as_object().ok_or_else(|| SchemaError::NotAnObject {
            got: json_kind(props).to_string(),
        })?;
        for (name, subschema) in props {
            let p = child_path(path, &format!("properties.{name}"));
            properties.push((name.clone(), parse_node(subschema, &p, depth + 1, ctx)?));
        }
    }

    let mut required = Vec::new();
    if let Some(req) = obj.get("required") {
        let req = req.as_array().ok_or_else(|| SchemaError::Parse {
            line: 0,
            column: 0,
            message: "required must be an array of strings".into(),
        })?;
        for (i, r) in req.iter().enumerate() {
            let name = r.as_str().ok_or_else(|| SchemaError::Parse {
                line: 0,
                column: 0,
                message: format!("required[{i}] must be a string"),
            })?;
            if !properties.iter().any(|(n, _)| n == name) {
                return Err(SchemaError::Parse {
                    line: 0,
                    column: 0,
                    message: format!("required name `{name}` at {path} is not in properties"),
                });
            }
            required.push(name.to_string());
        }
    }

    // A named key that also matches a `patternProperties` regex would
    // need BOTH schemas to hold on its value (spec conjunction) —
    // unexpressible; reject at parse, exactly.
    for (name, _) in &properties {
        for (pat, _) in &patterns {
            if pat.matches(name) {
                return Err(SchemaError::UnsupportedKeyword {
                    keyword: format!(
                        "properties key `{name}` also matches patternProperties (conjunction)"
                    ),
                    path: path.to_string(),
                });
            }
        }
    }

    let map = if !patterns.is_empty() || additional.is_some() {
        Some(ObjectMap {
            patterns,
            additional,
        })
    } else {
        None
    };

    let min_props = cons.min_props.unwrap_or(0);
    let n_props = properties.len() as u32;
    // `min_props > n_props` is unsatisfiable only in a closed object —
    // a map admits unbounded extra keys toward the floor.
    if (map.is_none() && min_props > n_props)
        || cons.max_props.is_some_and(|m| m < required.len() as u32)
    {
        return Err(SchemaError::Parse {
            line: 0,
            column: 0,
            message: format!("property-cardinality bounds unsatisfiable at {path}"),
        });
    }
    Ok(Schema::Object {
        properties,
        required,
        map,
        min_props,
        max_props: cons.max_props,
    })
}

fn parse_array<R>(
    obj: &serde_json::Map<String, Value>,
    path: &str,
    depth: usize,
    cons: &Cons,
    ctx: &mut ParseCtx<'_, R>,
) -> Result<Schema, SchemaError>
where
    R: FnMut(&str) -> Result<Value, SchemaError>,
{
    // Absent `items` = unconstrained elements (spec semantics —
    // `{"type":"array","minItems":1}` is "non-empty array of anything").
    let min_items = cons.min_items.unwrap_or(0);
    match obj.get("items") {
        Some(Value::Array(elems)) => {
            // tuple form — positional element schemas; `additionalItems`
            // admits elements past the tuple (absent = closed).
            let mut parsed = Vec::with_capacity(elems.len());
            for (i, e) in elems.iter().enumerate() {
                parsed.push(parse_node(
                    e,
                    &format!("{path}.items[{i}]"),
                    depth + 1,
                    ctx,
                )?);
            }
            let rest = match obj.get("additionalItems") {
                None => None,
                Some(ai) => Some(Box::new(parse_node(
                    ai,
                    &child_path(path, "additionalItems"),
                    depth + 1,
                    ctx,
                )?)),
            };
            if cons.unique
                && (parsed.iter().any(|e| !uniqueable(e))
                    || rest.as_deref().is_some_and(|r| !uniqueable(r)))
            {
                return Err(SchemaError::UnsupportedKeyword {
                    keyword: "uniqueItems on composite elements".into(),
                    path: child_path(path, "uniqueItems"),
                });
            }
            Ok(Schema::Tuple {
                elems: parsed,
                rest,
                min_items,
                max_items: cons.max_items,
                unique: cons.unique,
            })
        }
        _ => {
            let elem = match obj.get("items") {
                None => Schema::Any,
                Some(items) => parse_node(items, &child_path(path, "items"), depth + 1, ctx)?,
            };
            // `additionalItems` without tuple items is meaningless —
            // reject rather than silently ignore a validation keyword.
            if obj.contains_key("additionalItems") {
                return Err(SchemaError::UnsupportedKeyword {
                    keyword: "additionalItems requires tuple-form items".into(),
                    path: child_path(path, "additionalItems"),
                });
            }
            if cons.unique && !uniqueable(&elem) {
                return Err(SchemaError::UnsupportedKeyword {
                    keyword: "uniqueItems on composite elements".into(),
                    path: child_path(path, "uniqueItems"),
                });
            }
            Ok(Schema::Array {
                elem: Box::new(elem),
                min_items,
                max_items: cons.max_items,
                unique: cons.unique,
            })
        }
    }
}

/// `uniqueItems` requires scalar-only elements — composite dedup needs
/// deep-equality tracking the lexeme-level FSM can't express.
fn uniqueable(s: &Schema) -> bool {
    matches!(
        s,
        Schema::String { .. }
            | Schema::Integer { .. }
            | Schema::Number { .. }
            | Schema::Boolean
            | Schema::Null
            | Schema::Enum(_)
    )
}

// ─── Conjunction engine (`{$ref, siblings}` merging) ─────────────────

/// Fuel for ref-resolution hops inside `conjoin`/`member_satisfies` —
/// each hop costs one; chains deeper than this reject.
const CONJOIN_FUEL: u8 = 16;

/// Arms product cap for union∩union distribution.
const CONJOIN_ARMS_CAP: usize = 64;

fn conjunction_err(path: &str, why: &str) -> SchemaError {
    SchemaError::UnsupportedKeyword {
        keyword: format!("$ref sibling conjunction unsatisfiable ({why})"),
        path: path.to_string(),
    }
}

/// `A ∩ B` where the intersection is expressible in the dialect.
/// Mergeable: `Any` absorbs, `Ref` resolves through the defs arena,
/// unions distribute (unsatisfiable arms drop), enums intersect/filter,
/// same-kind leaves merge constraints. Everything else rejects.
fn conjoin<R>(
    a: &Schema,
    b: &Schema,
    ctx: &ParseCtx<'_, R>,
    path: &str,
) -> Result<Schema, SchemaError> {
    conjoin_inner(a, b, ctx, path, CONJOIN_FUEL)
}

fn resolve_def<'a, R>(
    ctx: &'a ParseCtx<'a, R>,
    id: u32,
    path: &str,
) -> Result<&'a Schema, SchemaError> {
    ctx.defs
        .get(id as usize)
        .and_then(|d| d.1.as_ref())
        .ok_or_else(|| conjunction_err(path, "cyclic $ref in conjunction"))
}

fn conjoin_inner<R>(
    a: &Schema,
    b: &Schema,
    ctx: &ParseCtx<'_, R>,
    path: &str,
    fuel: u8,
) -> Result<Schema, SchemaError> {
    if fuel == 0 {
        return Err(conjunction_err(path, "ref-resolution depth"));
    }
    match (a, b) {
        (Schema::Any, _) => Ok(b.clone()),
        (_, Schema::Any) => Ok(a.clone()),
        (Schema::Ref(id), _) => conjoin_inner(resolve_def(ctx, *id, path)?, b, ctx, path, fuel - 1),
        (_, Schema::Ref(id)) => conjoin_inner(a, resolve_def(ctx, *id, path)?, ctx, path, fuel - 1),
        (Schema::Union(arms), Schema::Union(other)) => {
            if arms.len().saturating_mul(other.len()) > CONJOIN_ARMS_CAP {
                return Err(conjunction_err(path, "union product too large"));
            }
            let mut out = Vec::with_capacity(arms.len());
            for arm in arms.iter() {
                for arm2 in other.iter() {
                    if let Ok(c) = conjoin_inner(arm, arm2, ctx, path, fuel - 1) {
                        match c {
                            Schema::Union(cs) => {
                                for c in cs {
                                    if !out.contains(&c) {
                                        out.push(c);
                                    }
                                }
                            }
                            c if !out.contains(&c) => out.push(c),
                            _ => {}
                        }
                    }
                }
            }
            if out.is_empty() {
                Err(conjunction_err(path, "empty intersection"))
            } else if out.len() == 1 {
                match out.pop() {
                    Some(c) => Ok(c),
                    None => Err(conjunction_err(path, "empty intersection")),
                }
            } else {
                Ok(Schema::Union(out))
            }
        }
        (Schema::Union(arms), _) => {
            let mut out = Vec::with_capacity(arms.len());
            for arm in arms.iter() {
                if let Ok(c) = conjoin_inner(arm, b, ctx, path, fuel - 1) {
                    match c {
                        Schema::Union(cs) => {
                            for c in cs {
                                if !out.contains(&c) {
                                    out.push(c);
                                }
                            }
                        }
                        c if !out.contains(&c) => out.push(c),
                        _ => {}
                    }
                }
            }
            if out.is_empty() {
                Err(conjunction_err(path, "empty intersection"))
            } else if out.len() == 1 {
                match out.pop() {
                    Some(c) => Ok(c),
                    None => Err(conjunction_err(path, "empty intersection")),
                }
            } else {
                Ok(Schema::Union(out))
            }
        }
        (_, Schema::Union(arms)) => {
            let mut out = Vec::with_capacity(arms.len());
            for arm in arms.iter() {
                if let Ok(c) = conjoin_inner(a, arm, ctx, path, fuel - 1) {
                    match c {
                        Schema::Union(cs) => {
                            for c in cs {
                                if !out.contains(&c) {
                                    out.push(c);
                                }
                            }
                        }
                        c if !out.contains(&c) => out.push(c),
                        _ => {}
                    }
                }
            }
            if out.is_empty() {
                Err(conjunction_err(path, "empty intersection"))
            } else if out.len() == 1 {
                match out.pop() {
                    Some(c) => Ok(c),
                    None => Err(conjunction_err(path, "empty intersection")),
                }
            } else {
                Ok(Schema::Union(out))
            }
        }
        (Schema::Enum(members), _) => filter_enum(members, b, ctx, path, fuel),
        (_, Schema::Enum(members)) => filter_enum(members, a, ctx, path, fuel),
        // `Not{required-only object} ∩ closed object` — "not all of
        // [ks] present" = union over each k of the object with k
        // forbidden (github-workflow's branches/branches-ignore
        // mutual-exclusion idiom). Other `not` shapes reject.
        (Schema::Not(inner), _) => conjoin_not(inner, b, ctx, path, fuel),
        (_, Schema::Not(inner)) => conjoin_not(inner, a, ctx, path, fuel),
        (
            Schema::String {
                min_len: l1,
                max_len: h1,
                pattern: p1,
            },
            Schema::String {
                min_len: l2,
                max_len: h2,
                pattern: p2,
            },
        ) => {
            let pattern = match (p1, p2) {
                (None, p) | (p, None) => p.clone(),
                (Some(x), Some(y)) if x.source() == y.source() => Some(x.clone()),
                _ => {
                    return Err(conjunction_err(
                        path,
                        "two distinct `pattern` regexes can't conjoin",
                    ))
                }
            };
            let (min_len, max_len) = (*l1.max(l2), opt_min(*h1, *h2));
            if let Some(hi) = max_len {
                if min_len > hi {
                    return Err(conjunction_err(path, "contradictory length bounds"));
                }
            }
            Ok(Schema::String {
                min_len,
                max_len,
                pattern,
            })
        }
        (Schema::Integer { bounds: b1 }, Schema::Integer { bounds: b2 })
        | (Schema::Integer { bounds: b1 }, Schema::Number { bounds: b2 })
        | (Schema::Number { bounds: b2 }, Schema::Integer { bounds: b1 }) => {
            // integer ⊆ number — the integer arm carries the merged bounds
            Ok(Schema::Integer {
                bounds: merge_bounds(b1, b2)
                    .ok_or_else(|| conjunction_err(path, "contradictory numeric bounds"))?,
            })
        }
        (Schema::Number { bounds: b1 }, Schema::Number { bounds: b2 }) => Ok(Schema::Number {
            bounds: merge_bounds(b1, b2)
                .ok_or_else(|| conjunction_err(path, "contradictory numeric bounds"))?,
        }),
        (Schema::Boolean, Schema::Boolean) => Ok(Schema::Boolean),
        (Schema::Null, Schema::Null) => Ok(Schema::Null),
        (
            Schema::Array {
                elem: e1,
                min_items: m1,
                max_items: h1,
                unique: u1,
            },
            Schema::Array {
                elem: e2,
                min_items: m2,
                max_items: h2,
                unique: u2,
            },
        ) => {
            let (min_items, max_items) = (*m1.max(m2), opt_min(*h1, *h2));
            if let Some(hi) = max_items {
                if min_items > hi {
                    return Err(conjunction_err(path, "contradictory item bounds"));
                }
            }
            Ok(Schema::Array {
                elem: Box::new(conjoin_inner(e1, e2, ctx, path, fuel - 1)?),
                min_items,
                max_items,
                unique: *u1 || *u2,
            })
        }
        (Schema::Object { .. }, Schema::Object { .. }) => conjoin_objects(a, b, ctx, path, fuel),
        _ => Err(conjunction_err(path, "kind mismatch")),
    }
}

fn opt_min(a: Option<u32>, b: Option<u32>) -> Option<u32> {
    match (a, b) {
        (Some(x), Some(y)) => Some(x.min(y)),
        (x, y) => x.or(y),
    }
}

/// Enum members surviving `member_satisfies` against `s`.
fn filter_enum<R>(
    members: &[EnumValue],
    s: &Schema,
    ctx: &ParseCtx<'_, R>,
    path: &str,
    fuel: u8,
) -> Result<Schema, SchemaError> {
    let out: Vec<EnumValue> = members
        .iter()
        .filter(|m| member_satisfies(m, s, ctx, fuel))
        .cloned()
        .collect();
    if out.is_empty() {
        Err(conjunction_err(path, "enum ∩ sibling is empty"))
    } else {
        Ok(Schema::Enum(out))
    }
}

/// Does literal `v` satisfy schema `s`? (Scalar members only — enum
/// members can't be objects/arrays, so composite schemas reject.)
fn member_satisfies<R>(v: &EnumValue, s: &Schema, ctx: &ParseCtx<'_, R>, fuel: u8) -> bool {
    if fuel == 0 {
        return false;
    }
    match s {
        Schema::Any => true,
        Schema::Ref(id) => ctx
            .defs
            .get(*id as usize)
            .and_then(|d| d.1.as_ref())
            .is_some_and(|t| member_satisfies(v, t, ctx, fuel - 1)),
        Schema::Union(arms) => arms.iter().any(|a| member_satisfies(v, a, ctx, fuel - 1)),
        Schema::Enum(ms) => ms.contains(v),
        Schema::String {
            min_len,
            max_len,
            pattern,
        } => match v {
            EnumValue::Str(t) => {
                let n = t.chars().count() as u32;
                n >= *min_len
                    && max_len.is_none_or(|h| n <= h)
                    && pattern.as_ref().is_none_or(|p| p.matches(t))
            }
            _ => false,
        },
        Schema::Integer { bounds } => match v {
            EnumValue::Int(i) => bounds.admits(*i as f64),
            _ => false,
        },
        Schema::Number { bounds } => match v {
            EnumValue::Int(i) => bounds.admits(*i as f64),
            EnumValue::Float(r) => bounds.admits(r.parse::<f64>().unwrap_or(f64::NAN)),
            _ => false,
        },
        Schema::Boolean => matches!(v, EnumValue::Bool(_)),
        Schema::Null => matches!(v, EnumValue::Null),
        Schema::Object { .. } | Schema::Array { .. } | Schema::Tuple { .. } | Schema::Not(_) => {
            false
        }
    }
}

/// Tighter-of-two for one-sided numeric bounds: `None` loses; on equal
/// values the exclusive side is tighter.
fn tighter(a: Option<(f64, bool)>, b: Option<(f64, bool)>, is_min: bool) -> Option<(f64, bool)> {
    match (a, b) {
        (Some(x), Some(y)) => {
            let a_tighter = if is_min { x.0 > y.0 } else { x.0 < y.0 };
            Some(if x.0 == y.0 {
                (x.0, x.1 || y.1)
            } else if a_tighter {
                x
            } else {
                y
            })
        }
        (x, y) => x.or(y),
    }
}

/// Merge two `NumBounds` — `None` when contradictory or when both
/// moduli are incompatible.
fn merge_bounds(a: &NumBounds, b: &NumBounds) -> Option<NumBounds> {
    let (min, min_excl) = tighter(
        a.min.map(|v| (v, a.min_excl)),
        b.min.map(|v| (v, b.min_excl)),
        true,
    )
    .map_or((None, false), |(v, e)| (Some(v), e));
    let (max, max_excl) = tighter(
        a.max.map(|v| (v, a.max_excl)),
        b.max.map(|v| (v, b.max_excl)),
        false,
    )
    .map_or((None, false), |(v, e)| (Some(v), e));
    let multiple_of = match (a.multiple_of, b.multiple_of) {
        (None, m) | (m, None) => m,
        (Some(x), Some(y)) => {
            if x == y || (y != 0.0 && (x % y) == 0.0) {
                Some(x)
            } else if x != 0.0 && (y % x) == 0.0 {
                Some(y)
            } else {
                return None;
            }
        }
    };
    // min must not exceed max (strict when either side is exclusive)
    if let (Some(lo), Some(hi)) = (min, max) {
        if lo > hi || (lo == hi && (min_excl || max_excl)) {
            return None;
        }
    }
    Some(NumBounds {
        min,
        min_excl,
        max,
        max_excl,
        multiple_of,
    })
}

/// Fully-open object — `fields` empty, `additional: Any`, no patterns,
/// no cardinality bounds. Admits every object; intersects to the other
/// side.
fn is_open_object(s: &Schema) -> bool {
    matches!(
        s,
        Schema::Object {
            properties,
            required,
            map: Some(ObjectMap {
                patterns,
                additional: Some(add),
            }),
            min_props: 0,
            max_props: None,
        } if properties.is_empty()
            && required.is_empty()
            && patterns.is_empty()
            && matches!(**add, Schema::Any)
    )
}

/// Restricted `Object ∩ Object`: an open side absorbs, identical sides
/// collapse — everything deeper (shared-field subschema intersections,
/// map/field-name conjunction) is honest-Err for now.
/// Raw-JSON check for the supported `not` target:
/// `{type:"object"?, required:[<strings>+], <annotations only>}`.
/// Synthesized rather than `parse_node`'d because the dialect's
/// closed-default would reject required∉properties outright — and the
/// complement semantics we implement need only the key list.
fn not_required_only(v: &Value) -> Option<Vec<String>> {
    let obj = v.as_object()?;
    let required = obj.get("required")?.as_array()?;
    let ty_ok = obj.get("type").is_none_or(|t| t.as_str() == Some("object"));
    let rest_ok = obj
        .keys()
        .all(|k| matches!(k.as_str(), "required" | "type") || ignorable_key(k));
    if !ty_ok || !rest_ok || required.is_empty() {
        return None;
    }
    required
        .iter()
        .map(|v| v.as_str().map(str::to_string))
        .collect()
}

/// `not{<inner>} ∩ s`. Supported inner shape: a required-only object
/// (`{type:object, required:[ks]}`) intersected with a CLOSED object —
/// "not all of `ks` present" = union over each k of `s` with k
/// forbidden. Any key `s` already can't carry makes the whole `not`
/// vacuous → `s` passes unchanged.
fn conjoin_not<R>(
    inner: &Schema,
    s: &Schema,
    ctx: &ParseCtx<'_, R>,
    path: &str,
    fuel: u8,
) -> Result<Schema, SchemaError> {
    if fuel == 0 {
        return Err(conjunction_err(path, "ref-resolution depth"));
    }
    // resolve refs on the not-target
    if let Schema::Ref(id) = inner {
        return conjoin_not(resolve_def(ctx, *id, path)?, s, ctx, path, fuel - 1);
    }
    let Schema::Object {
        properties,
        required,
        map,
        ..
    } = inner
    else {
        return Err(conjunction_err(
            path,
            "`not` needs a required-only object target",
        ));
    };
    let _ = map;
    if !properties.is_empty() || required.is_empty() {
        return Err(conjunction_err(
            path,
            "`not` supports only {type:object, required:[…]} targets",
        ));
    }
    let Schema::Object {
        properties: sp,
        required: sr,
        map: sm,
        min_props,
        max_props,
    } = s
    else {
        // `Not{required-obj} ∩ non-object` — non-objects trivially
        // satisfy "not all keys present" → pass through.
        return Ok(s.clone());
    };
    if !map_is_closed(sm) {
        return Err(conjunction_err(
            path,
            "`not` over an open/mapped object can't negate keys",
        ));
    }
    let mut arms = Vec::with_capacity(required.len());
    for k in required {
        if !sp.iter().any(|(n, _)| n == k) {
            // s already can't carry k — "k absent" is always true.
            return Ok(s.clone());
        }
        if sr.contains(k) {
            // s always carries k — the "k absent" arm is empty.
            continue;
        }
        arms.push(Schema::Object {
            properties: sp.iter().filter(|(n, _)| n != k).cloned().collect(),
            required: sr.clone(),
            map: sm.clone(),
            min_props: *min_props,
            max_props: *max_props,
        });
    }
    if arms.is_empty() {
        Err(conjunction_err(path, "`not` excludes every key s requires"))
    } else if arms.len() == 1 {
        match arms.pop() {
            Some(c) => Ok(c),
            None => Err(conjunction_err(path, "empty intersection")),
        }
    } else {
        Ok(Schema::Union(arms))
    }
}

/// Object map admits no key beyond `properties` — the `map: None` case
/// (keyword absent) and `{patterns: [], additional: None}` both count.
fn map_is_closed(map: &Option<ObjectMap>) -> bool {
    match map {
        None => true,
        Some(m) => m.patterns.is_empty() && m.additional.is_none(),
    }
}

/// The schema a key routes to on one object side: named `properties`
/// first, then first matching `patternProperties`, then `additional`.
fn key_route<'s>(
    properties: &'s [(String, Schema)],
    map: &'s Option<ObjectMap>,
    key: &str,
) -> Option<&'s Schema> {
    if let Some((_, s)) = properties.iter().find(|(n, _)| n == key) {
        return Some(s);
    }
    let m = map.as_ref()?;
    for (dfa, s) in &m.patterns {
        if dfa.matches(key) {
            return Some(s);
        }
    }
    m.additional.as_deref()
}

/// `Object ∩ Object` — key-level intersection. A key survives iff both
/// sides admit it; its value schema conjoins both sides' routes. Named
/// keys fold through the other side's map routing; un-named-key
/// admission merges patterns (one side patternless, or equal sources)
/// and additional (both open) — anything deeper rejects honestly.
fn conjoin_objects<R>(
    a: &Schema,
    b: &Schema,
    ctx: &ParseCtx<'_, R>,
    path: &str,
    fuel: u8,
) -> Result<Schema, SchemaError> {
    if fuel == 0 {
        return Err(conjunction_err(path, "ref-resolution depth"));
    }
    if is_open_object(a) {
        return Ok(b.clone());
    }
    if is_open_object(b) {
        return Ok(a.clone());
    }
    let (
        Schema::Object {
            properties: pa,
            required: ra,
            map: ma,
            min_props: mna,
            max_props: mxa,
        },
        Schema::Object {
            properties: pb,
            required: rb,
            map: mb,
            min_props: mnb,
            max_props: mxb,
        },
    ) = (a, b)
    else {
        return Err(conjunction_err(path, "object ∩ non-object"));
    };

    // named-key intersection: every name admitted on both sides.
    let mut names: Vec<&str> = Vec::new();
    for (n, _) in pa.iter().chain(pb.iter()) {
        if !names.contains(&n.as_str()) {
            names.push(n);
        }
    }
    let mut properties: Vec<(String, Schema)> = Vec::new();
    for k in names {
        // one side not admitting a key drops it from the intersection
        if let (Some(sa), Some(sb)) = (key_route(pa, ma, k), key_route(pb, mb, k)) {
            let c = conjoin_inner(sa, sb, ctx, path, fuel - 1)?;
            properties.push((k.to_string(), c));
        }
    }

    // un-named-key admission: patterns merge only when a side has none
    // (the other side's patterns fold through its `additional`), or
    // both sides share identical pattern source lists.
    let (pat_a, pat_b) = (
        ma.as_ref().map(|m| &m.patterns[..]).unwrap_or(&[]),
        mb.as_ref().map(|m| &m.patterns[..]).unwrap_or(&[]),
    );
    let (add_a, add_b) = (
        ma.as_ref().and_then(|m| m.additional.as_deref()),
        mb.as_ref().and_then(|m| m.additional.as_deref()),
    );
    let mut patterns: Vec<(Arc<crate::pattern::PatternDfa>, Schema)> = Vec::new();
    if !pat_a.is_empty() && !pat_b.is_empty() {
        let same_sources = pat_a.len() == pat_b.len()
            && pat_a
                .iter()
                .zip(pat_b.iter())
                .all(|((x, _), (y, _))| x.source() == y.source());
        if !same_sources {
            return Err(conjunction_err(
                path,
                "patternProperties ∩ patternProperties needs identical source lists",
            ));
        }
        for ((dfa, sa), (_, sb)) in pat_a.iter().zip(pat_b.iter()) {
            patterns.push((dfa.clone(), conjoin_inner(sa, sb, ctx, path, fuel - 1)?));
        }
    } else {
        let (pat, other_add) = if !pat_a.is_empty() {
            (pat_a, add_b)
        } else {
            (pat_b, add_a)
        };
        if let Some(oa) = other_add {
            for (dfa, s) in pat {
                patterns.push((dfa.clone(), conjoin_inner(s, oa, ctx, path, fuel - 1)?));
            }
        }
    }
    let additional = match (add_a, add_b) {
        (Some(x), Some(y)) => Some(Box::new(conjoin_inner(x, y, ctx, path, fuel - 1)?)),
        _ => None,
    };

    // required: union of both sides; every required name must still be
    // admissible (named prop, pattern match, or open additional).
    let mut required: Vec<String> = ra.clone();
    for k in rb {
        if !required.contains(k) {
            required.push(k.clone());
        }
    }
    for k in &required {
        let admitted = properties.iter().any(|(n, _)| n == k)
            || patterns.iter().any(|(d, _)| d.matches(k))
            || additional.is_some();
        if !admitted {
            return Err(conjunction_err(
                path,
                &format!("required key `{k}` is unadmissible in the intersection"),
            ));
        }
    }

    let (min_props, max_props) = ((*mna).max(*mnb), opt_min(*mxa, *mxb));
    if let Some(hi) = max_props {
        if min_props > hi {
            return Err(conjunction_err(path, "contradictory property bounds"));
        }
    }
    Ok(Schema::Object {
        properties,
        required,
        map: if patterns.is_empty() && additional.is_none() {
            None
        } else {
            Some(ObjectMap {
                patterns,
                additional,
            })
        },
        min_props,
        max_props,
    })
}
