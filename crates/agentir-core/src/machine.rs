//! Decode machine — tokenizer-independent validity core.
//!
//! A pushdown state machine over *JSON lexemes* (structural punctuation +
//! atomic string/integer literals). It answers two questions per step:
//!   - `allowed()` — which lexeme categories the schema admits next
//!   - `feed()`    — advance on an emitted lexeme, or reject
//!
//! Per-tokenizer mask tables (Phase 1 continuation) lower `allowed()`
//! onto BPE token ids; the validity logic lives here once.
//!
//! Error contract (plan §16/§17.7): impossible continuation → `DeadEnd`;
//! EOF mid-value → `IncompleteOutput`; trailing commas and trailing data
//! are rejected; nothing is ever silently accepted.

use std::collections::HashSet;
use std::sync::Arc;

use crate::error::DecodeError;
use crate::ir::{Field, Node};
use crate::schema::EnumValue;

/// Atomic JSON lexemes the machine consumes. The tokenizer layer maps
/// BPE tokens onto these (strings/ints may span multiple tokens there —
/// this level treats each scalar as one lexeme for validity purposes).
#[derive(Debug, Clone, PartialEq)]
pub enum Lexeme {
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Colon,
    Comma,
    Str(String),
    Int(i64),
}

/// What the machine currently admits. Concrete candidates (field names,
/// enum literals) are enumerated for the tokenizer stage to intersect
/// with its vocabulary.
#[derive(Debug, Clone, PartialEq)]
pub enum Allowed {
    Punct(&'static str),
    /// Any JSON string (unconstrained string type).
    AnyString,
    /// Specific string candidates: object field names or enum members.
    Strings(Vec<String>),
    /// Any JSON integer.
    AnyInt,
    /// Specific integer candidates (enum members).
    Ints(Vec<i64>),
}

#[derive(Debug, Clone)]
struct ObjCtx {
    fields: Arc<Vec<Field>>,
    used: HashSet<String>,
    satisfied: HashSet<String>, // required fields completed
}

impl ObjCtx {
    fn new(fields: Arc<Vec<Field>>) -> Self {
        Self {
            fields,
            used: HashSet::new(),
            satisfied: HashSet::new(),
        }
    }
    fn field(&self, name: &str) -> Option<&Field> {
        self.fields.iter().find(|f| f.name == name)
    }
    fn required_done(&self) -> bool {
        self.fields
            .iter()
            .filter(|f| f.required)
            .all(|f| self.satisfied.contains(&f.name))
    }
    fn mark(&mut self, name: &str) {
        self.used.insert(name.to_string());
        if self.field(name).is_some_and(|f| f.required) {
            self.satisfied.insert(name.to_string());
        }
    }
}

/// Continuation applied when a value completes.
#[derive(Debug, Clone)]
enum Kont {
    /// Top-level value finished — only EOF may follow.
    Top,
    /// Completed a field value inside an object; then expect `,`/`}`.
    ObjField {
        ctx: ObjCtx,
        name: String,
        kont: Box<Kont>,
    },
    /// Completed an array element; then expect `,`/`]`.
    ArrElem { elem: Arc<Node>, kont: Box<Kont> },
}

/// One stack entry = what must come next.
#[derive(Debug, Clone)]
enum Expect {
    /// A complete JSON value of `node` type.
    Value { node: Node, kont: Kont },
    /// Inside object: next key string, or `}` if allowed+required done.
    /// `allow_close` is false right after a comma (no trailing commas).
    ObjKeyOrEnd {
        ctx: ObjCtx,
        kont: Kont,
        allow_close: bool,
    },
    /// Saw a key; expect `:`.
    ObjColon {
        ctx: ObjCtx,
        name: String,
        kont: Kont,
    },
    /// Expect the field's value (normalized to `Value` on entry).
    ObjValue {
        ctx: ObjCtx,
        name: String,
        ty: Node,
        kont: Kont,
    },
    /// After an object field value: `,` or `}`.
    ObjNext { ctx: ObjCtx, kont: Kont },
    /// Inside array: next element value, or `]` when `allow_close`.
    ArrValue {
        elem: Arc<Node>,
        kont: Kont,
        allow_close: bool,
    },
    /// After an array element: `,` or `]`.
    ArrNext { elem: Arc<Node>, kont: Kont },
}

/// The decode machine. `accepted` means the top-level value completed;
/// only EOF is legal afterwards.
#[derive(Debug, Clone)]
pub struct Machine {
    stack: Vec<Expect>,
    accepted: bool,
}

impl Machine {
    pub fn new(root: &Node) -> Self {
        Self {
            stack: vec![Expect::Value {
                node: root.clone(),
                kont: Kont::Top,
            }],
            accepted: false,
        }
    }

    /// Whether the document is complete (top-level value consumed).
    pub fn is_complete(&self) -> bool {
        self.accepted
    }

    /// Lexeme categories admitted at the current position.
    pub fn allowed(&self) -> Vec<Allowed> {
        let Some(top) = self.stack.last() else {
            return vec![];
        };
        match top {
            Expect::Value { node, .. } | Expect::ObjValue { ty: node, .. } => value_allowed(node),
            Expect::ObjKeyOrEnd {
                ctx, allow_close, ..
            } => {
                let mut out = vec![];
                if *allow_close && ctx.required_done() {
                    out.push(Allowed::Punct("}"));
                }
                let names: Vec<String> = ctx
                    .fields
                    .iter()
                    .filter(|f| !ctx.used.contains(&f.name))
                    .map(|f| f.name.clone())
                    .collect();
                if !names.is_empty() {
                    out.push(Allowed::Strings(names));
                }
                out
            }
            Expect::ObjColon { .. } => vec![Allowed::Punct(":")],
            Expect::ObjNext { ctx, .. } => {
                let mut out = vec![];
                if ctx.fields.iter().any(|f| !ctx.used.contains(&f.name)) {
                    out.push(Allowed::Punct(","));
                }
                if ctx.required_done() {
                    out.push(Allowed::Punct("}"));
                }
                out
            }
            Expect::ArrValue {
                elem, allow_close, ..
            } => {
                let mut out = vec![];
                if *allow_close {
                    out.push(Allowed::Punct("]"));
                }
                out.extend(value_allowed(elem));
                out
            }
            Expect::ArrNext { .. } => vec![Allowed::Punct(","), Allowed::Punct("]")],
        }
    }

    /// Advance on an emitted lexeme.
    pub fn feed(&mut self, lx: &Lexeme) -> Result<(), DecodeError> {
        if self.accepted {
            return Err(dead("trailing data after complete document"));
        }

        // `]` closes an array only where a close is allowed (fresh position,
        // not after a comma — JSON forbids trailing commas).
        if lx == &Lexeme::RBracket {
            if let Some(Expect::ArrValue { allow_close, .. }) = self.stack.last() {
                if *allow_close {
                    let Some(Expect::ArrValue { kont, .. }) = self.stack.pop() else {
                        return Err(dead("internal: stack underflow"));
                    };
                    return self.complete(kont);
                }
                return Err(dead("trailing comma in array"));
            }
        }

        let Some(top) = self.stack.pop() else {
            return Err(dead("internal: empty expectation stack"));
        };

        // Normalize value positions into `Value` with the right continuation.
        let top = match top {
            Expect::ObjValue {
                ctx,
                name,
                ty,
                kont,
            } => Expect::Value {
                node: ty,
                kont: Kont::ObjField {
                    ctx,
                    name,
                    kont: Box::new(kont),
                },
            },
            Expect::ArrValue { elem, kont, .. } => Expect::Value {
                node: (*elem).clone(),
                kont: Kont::ArrElem {
                    elem,
                    kont: Box::new(kont),
                },
            },
            other => other,
        };

        match (top, lx.clone()) {
            // ----- scalar completions -----
            (Expect::Value { node, kont }, Lexeme::Str(s)) => match node {
                Node::String => self.complete(kont),
                Node::Enum(values) => {
                    if values.contains(&EnumValue::Str(s)) {
                        self.complete(kont)
                    } else {
                        Err(dead("string not in enum"))
                    }
                }
                _ => Err(dead("string where non-string expected")),
            },
            (Expect::Value { node, kont }, Lexeme::Int(i)) => match node {
                Node::Integer => self.complete(kont),
                Node::Enum(values) => {
                    if values.contains(&EnumValue::Int(i)) {
                        self.complete(kont)
                    } else {
                        Err(dead("integer not in enum"))
                    }
                }
                _ => Err(dead("integer where non-integer expected")),
            },

            // ----- container opens -----
            (Expect::Value { node, kont }, Lexeme::LBrace) => match node {
                Node::Object { fields } => {
                    self.stack.push(Expect::ObjKeyOrEnd {
                        ctx: ObjCtx::new(fields),
                        kont,
                        allow_close: true,
                    });
                    Ok(())
                }
                _ => Err(dead("`{` where non-object expected")),
            },
            (Expect::Value { node, kont }, Lexeme::LBracket) => match node {
                Node::Array(elem) => {
                    self.stack.push(Expect::ArrValue {
                        elem,
                        kont,
                        allow_close: true,
                    });
                    Ok(())
                }
                _ => Err(dead("`[` where non-array expected")),
            },

            // ----- object internals -----
            (
                Expect::ObjKeyOrEnd {
                    ctx,
                    kont,
                    allow_close,
                },
                Lexeme::RBrace,
            ) => {
                if allow_close && ctx.required_done() {
                    self.complete(kont)
                } else if !allow_close {
                    Err(dead("trailing comma in object"))
                } else {
                    Err(dead("object closed with required fields missing"))
                }
            }
            (Expect::ObjKeyOrEnd { ctx, kont, .. }, Lexeme::Str(name)) => match ctx.field(&name) {
                Some(_) if !ctx.used.contains(&name) => {
                    self.stack.push(Expect::ObjColon { ctx, name, kont });
                    Ok(())
                }
                _ => Err(dead("key not permitted here (unknown or duplicate)")),
            },
            (Expect::ObjColon { ctx, name, kont }, Lexeme::Colon) => {
                let ty = ctx
                    .field(&name)
                    .map(|f| f.ty.clone())
                    .ok_or_else(|| dead("internal: colon for unknown field"))?;
                self.stack.push(Expect::ObjValue {
                    ctx,
                    name,
                    ty,
                    kont,
                });
                Ok(())
            }
            (Expect::ObjNext { ctx, kont }, Lexeme::Comma) => {
                // A comma promises another field; in a closed object
                // where every field is used, nothing can follow — the
                // next position (no close, no candidates) is a certain
                // dead end, so reject the comma here instead.
                if !ctx.fields.iter().any(|f| !ctx.used.contains(&f.name)) {
                    return Err(dead("comma after last field"));
                }
                self.stack.push(Expect::ObjKeyOrEnd {
                    ctx,
                    kont,
                    allow_close: false,
                });
                Ok(())
            }
            (Expect::ObjNext { ctx, kont }, Lexeme::RBrace) => {
                if ctx.required_done() {
                    self.complete(kont)
                } else {
                    Err(dead("object closed with required fields missing"))
                }
            }

            // ----- array internals -----
            (Expect::ArrNext { elem, kont }, Lexeme::Comma) => {
                self.stack.push(Expect::ArrValue {
                    elem,
                    kont,
                    allow_close: false,
                });
                Ok(())
            }
            (Expect::ArrNext { kont, .. }, Lexeme::RBracket) => self.complete(kont),

            // ----- anything else is a dead end -----
            (expect, got) => Err(DecodeError::DeadEnd {
                path: format!("expected {}, got {got:?}", expect_kind(&expect)),
            }),
        }
    }

    /// Pending decoded string prefix admitted at the current position —
    /// borrow-based, no `Allowed` materialization (mask hot path).
    ///
    /// Candidate-bounded positions (object keys, enum strings) require the
    /// decoded prefix to still extend at least one remaining candidate: a
    /// string that can no longer reach any candidate would dead-end at the
    /// closing quote, so pruning here converts an unrecoverable dead end
    /// into a live mask restriction. Free `Node::String` admits anything.
    pub(crate) fn admits_string_prefix(&self, decoded: &[u8]) -> bool {
        match self.stack.last() {
            Some(Expect::Value { node, .. }) | Some(Expect::ObjValue { ty: node, .. }) => {
                node_admits_string_prefix(node, decoded)
            }
            Some(Expect::ArrValue { elem, .. }) => node_admits_string_prefix(elem, decoded),
            Some(Expect::ObjKeyOrEnd { ctx, .. }) => ctx
                .fields
                .iter()
                .filter(|f| !ctx.used.contains(&f.name))
                .any(|f| f.name.as_bytes().starts_with(decoded)),
            _ => false,
        }
    }

    /// Pending integer text (`-?[0-9]*`) admitted — borrow-based mirror
    /// of `Allowed::AnyInt`/`Ints` admissibility.
    pub(crate) fn admits_int_prefix(&self, text: &str) -> bool {
        let node: &Node = match self.stack.last() {
            Some(Expect::Value { node, .. }) | Some(Expect::ObjValue { ty: node, .. }) => node,
            Some(Expect::ArrValue { elem, .. }) => elem,
            _ => return false,
        };
        match node {
            // Lexer guarantees `-?[0-9]*`; digit count is bounded at 19.
            Node::Integer => true,
            Node::Enum(values) => {
                // `-0` lexes to Int(0): normalize before prefix comparison.
                let cmp = if text == "-0" { "0" } else { text };
                values
                    .iter()
                    .any(|v| matches!(v, EnumValue::Int(i) if i.to_string().starts_with(cmp)))
            }
            _ => false,
        }
    }

    /// Signal end-of-input. Errors if the document is incomplete.
    pub fn eof(&self) -> Result<(), DecodeError> {
        if self.accepted {
            Ok(())
        } else {
            Err(DecodeError::IncompleteOutput {
                reason: format!("{} expectation(s) unresolved", self.stack.len()),
            })
        }
    }

    /// Stable fingerprint of the full cursor state — used as the mask
    /// cache key. Deterministic across clones (sets are sorted).
    pub fn fingerprint(&self) -> u64 {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};
        let mut h = DefaultHasher::new();
        self.accepted.hash(&mut h);
        for e in &self.stack {
            hash_expect(&mut h, e);
        }
        h.finish()
    }

    /// Apply a completed value's continuation.
    fn complete(&mut self, kont: Kont) -> Result<(), DecodeError> {
        match kont {
            Kont::Top => {
                self.stack.clear();
                self.accepted = true;
                Ok(())
            }
            Kont::ObjField {
                mut ctx,
                name,
                kont,
            } => {
                ctx.mark(&name);
                self.stack.push(Expect::ObjNext { ctx, kont: *kont });
                Ok(())
            }
            Kont::ArrElem { elem, kont } => {
                self.stack.push(Expect::ArrNext { elem, kont: *kont });
                Ok(())
            }
        }
    }
}

// ----- state fingerprinting (mask cache keys) -----

use std::collections::hash_map::DefaultHasher;
use std::hash::Hash;

fn hash_node(h: &mut DefaultHasher, n: &Node) {
    match n {
        Node::Object { fields } => {
            0u8.hash(h);
            fields.len().hash(h);
            for f in fields.iter() {
                f.name.hash(h);
                f.required.hash(h);
                hash_node(h, &f.ty);
            }
        }
        Node::Array(elem) => {
            1u8.hash(h);
            hash_node(h, elem);
        }
        Node::String => 2u8.hash(h),
        Node::Integer => 3u8.hash(h),
        Node::Enum(values) => {
            4u8.hash(h);
            values.len().hash(h);
            for v in values.iter() {
                match v {
                    crate::schema::EnumValue::Str(s) => {
                        0u8.hash(h);
                        s.hash(h);
                    }
                    crate::schema::EnumValue::Int(i) => {
                        1u8.hash(h);
                        i.hash(h);
                    }
                }
            }
        }
    }
}

fn hash_ctx(h: &mut DefaultHasher, ctx: &ObjCtx) {
    ctx.fields.len().hash(h);
    for f in ctx.fields.iter() {
        f.name.hash(h);
        f.required.hash(h);
        hash_node(h, &f.ty);
    }
    let mut used: Vec<&String> = ctx.used.iter().collect();
    used.sort();
    used.hash(h);
    let mut sat: Vec<&String> = ctx.satisfied.iter().collect();
    sat.sort();
    sat.hash(h);
}

fn hash_kont(h: &mut DefaultHasher, k: &Kont) {
    match k {
        Kont::Top => 0u8.hash(h),
        Kont::ObjField { ctx, name, kont } => {
            1u8.hash(h);
            hash_ctx(h, ctx);
            name.hash(h);
            hash_kont(h, kont);
        }
        Kont::ArrElem { elem, kont } => {
            2u8.hash(h);
            hash_node(h, elem);
            hash_kont(h, kont);
        }
    }
}

fn hash_expect(h: &mut DefaultHasher, e: &Expect) {
    match e {
        Expect::Value { node, kont } => {
            0u8.hash(h);
            hash_node(h, node);
            hash_kont(h, kont);
        }
        Expect::ObjKeyOrEnd {
            ctx,
            kont,
            allow_close,
        } => {
            1u8.hash(h);
            hash_ctx(h, ctx);
            hash_kont(h, kont);
            allow_close.hash(h);
        }
        Expect::ObjColon { ctx, name, kont } => {
            2u8.hash(h);
            hash_ctx(h, ctx);
            name.hash(h);
            hash_kont(h, kont);
        }
        Expect::ObjValue {
            ctx,
            name,
            ty,
            kont,
        } => {
            3u8.hash(h);
            hash_ctx(h, ctx);
            name.hash(h);
            hash_node(h, ty);
            hash_kont(h, kont);
        }
        Expect::ObjNext { ctx, kont } => {
            4u8.hash(h);
            hash_ctx(h, ctx);
            hash_kont(h, kont);
        }
        Expect::ArrValue {
            elem,
            kont,
            allow_close,
        } => {
            5u8.hash(h);
            hash_node(h, elem);
            hash_kont(h, kont);
            allow_close.hash(h);
        }
        Expect::ArrNext { elem, kont } => {
            6u8.hash(h);
            hash_node(h, elem);
            hash_kont(h, kont);
        }
    }
}

fn node_admits_string_prefix(n: &Node, decoded: &[u8]) -> bool {
    match n {
        Node::String => true,
        Node::Enum(values) => values
            .iter()
            .any(|v| matches!(v, EnumValue::Str(s) if s.as_bytes().starts_with(decoded))),
        _ => false,
    }
}

fn value_allowed(node: &Node) -> Vec<Allowed> {
    match node {
        Node::Object { .. } => vec![Allowed::Punct("{")],
        Node::Array(_) => vec![Allowed::Punct("[")],
        Node::String => vec![Allowed::AnyString],
        Node::Integer => vec![Allowed::AnyInt],
        Node::Enum(values) => {
            let strs: Vec<String> = values
                .iter()
                .filter_map(|v| match v {
                    EnumValue::Str(s) => Some(s.clone()),
                    _ => None,
                })
                .collect();
            let ints: Vec<i64> = values
                .iter()
                .filter_map(|v| match v {
                    EnumValue::Int(i) => Some(*i),
                    _ => None,
                })
                .collect();
            let mut out = vec![];
            if !strs.is_empty() {
                out.push(Allowed::Strings(strs));
            }
            if !ints.is_empty() {
                out.push(Allowed::Ints(ints));
            }
            out
        }
    }
}

fn dead(reason: &str) -> DecodeError {
    DecodeError::DeadEnd {
        path: reason.to_string(),
    }
}

fn expect_kind(e: &Expect) -> &'static str {
    match e {
        Expect::Value { .. } => "value",
        Expect::ObjKeyOrEnd { .. } => "object-key-or-}",
        Expect::ObjColon { .. } => "colon",
        Expect::ObjValue { .. } => "field-value",
        Expect::ObjNext { .. } => "comma-or-}",
        Expect::ArrValue { .. } => "array-value-or-]",
        Expect::ArrNext { .. } => "comma-or-]",
    }
}
