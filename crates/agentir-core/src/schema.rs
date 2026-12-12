//! v0 schema dialect — the named supported fragment (plan §9, §17.7).
//!
//! Whitelist (anything else → `UnsupportedKeyword` with JSON path):
//!   type            — "object" | "array" | "string" | "integer"
//!   enum            — non-empty array of string/integer literals
//!   properties      — object of property-name → subschema
//!   required        — array of property names (subset of `properties`)
//!   items           — single subschema (tuple form unsupported)
//!   additionalProperties — absent or `false` only
//!   description, title — annotations, ignored by compilation
//!   `enum` may co-declare `type` when every member's JSON kind matches
//!   ({"type":"string","enum":[...]} — the `type` is redundant, not a
//!   constraint). Ignorable annotations (default, $comment, format, etc,
//!   and any `x-` vendor key) are whitelisted and dropped — they carry no
//!   mask-relevant constraint. See benchmarks/DIALECT_AUDIT.md for the
//!   real-schema frequencies that motivate this.
//!
//! Explicitly unsupported in v0: $ref/$defs, anyOf/oneOf/allOf/not,
//! pattern/minLength/maxLength/minimum/maximum/multipleOf, boolean/null/
//! number types, tuple items, additionalProperties: true|schema.
//!
//! Bounds: nesting depth <= 8; these caps are the DoS surface controls
//! (compile-budget enforcement lands with the FSM lowerer).

use serde_json::Value;

use crate::error::SchemaError;

pub const MAX_DEPTH: usize = 8;

/// Keywords recognized by the v0 dialect — constraint-bearing terms plus
/// ignorable annotations (non-validating metadata real schemas carry:
/// defaults, comments, formats, editor hints, vendor docs).
pub const ALLOWED_KEYWORDS: &[&str] = &[
    "type",
    "enum",
    "properties",
    "required",
    "items",
    "additionalProperties",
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
];

/// `x-*` vendor extension keys are always ignorable annotations.
fn ignorable_key(key: &str) -> bool {
    ALLOWED_KEYWORDS.contains(&key) || key.starts_with("x-")
}

/// A validated subschema in the supported fragment.
#[derive(Debug, Clone, PartialEq)]
pub enum Schema {
    /// `{"type": "object", "properties": {...}, "required": [...]}`
    Object {
        properties: Vec<(String, Schema)>,
        required: Vec<String>,
    },
    /// `{"type": "array", "items": <schema>}`
    Array(Box<Schema>),
    /// `{"type": "string"}`
    String,
    /// `{"type": "integer"}`
    Integer,
    /// `{"enum": [...]}` — string or integer literals only
    Enum(Vec<EnumValue>),
}

/// Enum member — v0 restricts to string/integer literals.
#[derive(Debug, Clone, PartialEq)]
pub enum EnumValue {
    Str(String),
    Int(i64),
}

/// Parse + validate a schema document (JSON text) into the dialect AST.
pub fn parse_schema(source: &str) -> Result<Schema, SchemaError> {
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
    parse_node(&value, "$", 0)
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

fn parse_node(value: &Value, path: &str, depth: usize) -> Result<Schema, SchemaError> {
    let obj = value.as_object().ok_or_else(|| SchemaError::NotAnObject {
        got: json_kind(value).to_string(),
    })?;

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

    // `enum` may co-declare `type` when redundant — every member's JSON
    // kind must agree with the declared type (real schemas write
    // {"type":"string","enum":[...]} routinely). `properties`/`items`
    // remain mutually exclusive.
    if obj.contains_key("enum") {
        if obj.contains_key("properties") || obj.contains_key("items") {
            return Err(SchemaError::InvalidEnum {
                path: path.to_string(),
                reason: "enum cannot be combined with properties/items in v0".into(),
            });
        }
        let schema = parse_enum(obj.get("enum").unwrap(), path)?;
        if let Some(ty) = obj.get("type").and_then(Value::as_str) {
            let Schema::Enum(members) = &schema else {
                unreachable!()
            };
            let ok = members.iter().all(|m| {
                matches!(
                    (ty, m),
                    ("string", EnumValue::Str(_)) | ("integer", EnumValue::Int(_))
                )
            });
            if !ok {
                return Err(SchemaError::InvalidEnum {
                    path: path.to_string(),
                    reason: format!("enum members do not match declared type {ty}"),
                });
            }
        }
        return Ok(schema);
    }

    let ty =
        obj.get("type")
            .and_then(Value::as_str)
            .ok_or_else(|| SchemaError::UnsupportedType {
                ty: format!(
                    "missing (keys: {})",
                    obj.keys().cloned().collect::<Vec<_>>().join(",")
                ),
                path: path.to_string(),
            })?;

    match ty {
        "object" => parse_object(obj, path, depth),
        "array" => parse_array(obj, path, depth),
        "string" => Ok(Schema::String),
        "integer" => Ok(Schema::Integer),
        other => Err(SchemaError::UnsupportedType {
            ty: other.to_string(),
            path: path.to_string(),
        }),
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
    let mut values = Vec::with_capacity(arr.len());
    for (i, v) in arr.iter().enumerate() {
        let member = match v {
            Value::String(s) => EnumValue::Str(s.clone()),
            Value::Number(n) => {
                n.as_i64()
                    .map(EnumValue::Int)
                    .ok_or_else(|| SchemaError::InvalidEnum {
                        path: child_path(path, &format!("enum[{i}]")),
                        reason: "non-integer number".into(),
                    })?
            }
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

fn parse_object(
    obj: &serde_json::Map<String, Value>,
    path: &str,
    depth: usize,
) -> Result<Schema, SchemaError> {
    // additionalProperties: absent or false only in v0.
    if let Some(ap) = obj.get("additionalProperties") {
        if ap != &Value::Bool(false) {
            return Err(SchemaError::UnsupportedKeyword {
                keyword: "additionalProperties (only `false` supported in v0)".into(),
                path: child_path(path, "additionalProperties"),
            });
        }
    }

    let mut properties = Vec::new();
    if let Some(props) = obj.get("properties") {
        let props = props.as_object().ok_or_else(|| SchemaError::NotAnObject {
            got: json_kind(props).to_string(),
        })?;
        for (name, subschema) in props {
            let p = child_path(path, &format!("properties.{name}"));
            properties.push((name.clone(), parse_node(subschema, &p, depth + 1)?));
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

    Ok(Schema::Object {
        properties,
        required,
    })
}

fn parse_array(
    obj: &serde_json::Map<String, Value>,
    path: &str,
    depth: usize,
) -> Result<Schema, SchemaError> {
    let items = obj.get("items").ok_or_else(|| SchemaError::Parse {
        line: 0,
        column: 0,
        message: format!("array schema at {path} missing `items`"),
    })?;
    if items.is_array() {
        return Err(SchemaError::UnsupportedKeyword {
            keyword: "items (tuple form)".into(),
            path: child_path(path, "items"),
        });
    }
    Ok(Schema::Array(Box::new(parse_node(
        items,
        &child_path(path, "items"),
        depth + 1,
    )?)))
}
