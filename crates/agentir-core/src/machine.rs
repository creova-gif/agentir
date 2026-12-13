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
    /// Non-integer JSON number; raw literal text (e.g. `1.5`, `-2e3`).
    Float(String),
    Bool(bool),
    Null,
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
    /// Any JSON number — integer or float literal.
    AnyNum,
    /// Specific float candidates (enum members), raw literal reprs.
    Floats(Vec<String>),
    /// Specific `true`/`false`/`null` literal candidates.
    Lits(Vec<&'static str>),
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
    /// Nondeterministic union (`oneOf`/`anyOf`/`type` arrays): each
    /// alternative parses on its own expect stack. Every branch's stack
    /// is the *private* continuation of the union position — when a
    /// branch's stack empties its value is complete and the shared
    /// `kont` applies; branches that reject a lexeme are dropped.
    Union {
        branches: Vec<Vec<Expect>>,
        kont: Kont,
    },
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
        match self.stack.last() {
            Some(top) => expect_allowed(top),
            None => vec![],
        }
    }

    /// Advance on an emitted lexeme.
    pub fn feed(&mut self, lx: &Lexeme) -> Result<(), DecodeError> {
        if self.accepted {
            return Err(dead("trailing data after complete document"));
        }
        if feed_on_stack(&mut self.stack, lx)? {
            self.accepted = true;
        }
        Ok(())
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
        self.stack
            .last()
            .is_some_and(|e| expect_admits_string_prefix(e, decoded))
    }

    /// Pending integer text (`-?[0-9]*`) admitted — borrow-based mirror
    /// of `Allowed::AnyInt`/`Ints` admissibility.
    pub(crate) fn admits_int_prefix(&self, text: &str) -> bool {
        self.stack
            .last()
            .is_some_and(|e| expect_admits_int_prefix(e, text))
    }

    /// `true`/`false`/`null` literal prefix viability — the lexer only
    /// surfaces texts that prefix-match one of the three literals; the
    /// machine narrows which literal candidates this position admits.
    pub(crate) fn admits_lit_prefix(&self, text: &str) -> bool {
        self.stack
            .last()
            .is_some_and(|e| expect_admits_lit_prefix(e, text))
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
}

/// Advance one expect-stack on an emitted lexeme. Returns `Ok(true)`
/// when the stack was emptied by `Kont::Top` — i.e. the value this
/// stack was parsing completed. Only reachable inside union branches;
/// the top-level machine surfaces Top completion via `accepted`.
fn feed_on_stack(stack: &mut Vec<Expect>, lx: &Lexeme) -> Result<bool, DecodeError> {
    // `]` closes an array only where a close is allowed (fresh position,
    // not after a comma — JSON forbids trailing commas).
    if lx == &Lexeme::RBracket {
        if let Some(Expect::ArrValue { allow_close, .. }) = stack.last() {
            if *allow_close {
                let Some(Expect::ArrValue { kont, .. }) = stack.pop() else {
                    return Err(dead("internal: stack underflow"));
                };
                return complete_on(stack, &kont);
            }
            return Err(dead("trailing comma in array"));
        }
    }

    let Some(top) = stack.pop() else {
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

    // Union values expand into parallel branch stacks *before* the
    // lexeme is consumed — re-dispatch the same lexeme at the union.
    // Each branch is a private machine for the alternative's *value*
    // (Kont::Top root); the union's shared kont applies once, on the
    // main stack, when a branch's stack empties.
    if let Expect::Value {
        node: Node::Union(alts),
        kont,
    } = top
    {
        stack.push(Expect::Union {
            branches: alts
                .iter()
                .map(|alt| {
                    vec![Expect::Value {
                        node: alt.clone(),
                        kont: Kont::Top,
                    }]
                })
                .collect(),
            kont,
        });
        return feed_on_stack(stack, lx);
    }

    match (top, lx.clone()) {
        // ----- scalar completions -----
        (Expect::Value { node, kont }, Lexeme::Str(s)) => match node {
            Node::String => complete_on(stack, &kont),
            Node::Enum(values) => {
                if values.contains(&EnumValue::Str(s)) {
                    complete_on(stack, &kont)
                } else {
                    Err(dead("string not in enum"))
                }
            }
            _ => Err(dead("string where non-string expected")),
        },
        (Expect::Value { node, kont }, Lexeme::Int(i)) => match node {
            Node::Integer | Node::Number => complete_on(stack, &kont),
            Node::Enum(values) => {
                if values.contains(&EnumValue::Int(i)) {
                    complete_on(stack, &kont)
                } else {
                    Err(dead("integer not in enum"))
                }
            }
            _ => Err(dead("integer where non-integer expected")),
        },
        (Expect::Value { node, kont }, Lexeme::Float(text)) => match node {
            Node::Number => complete_on(stack, &kont),
            Node::Enum(values) => {
                if values.iter().any(|v| match v {
                    EnumValue::Float(r) => r.parse::<f64>().ok() == text.parse::<f64>().ok(),
                    EnumValue::Int(i) => text.parse::<f64>().ok() == Some(*i as f64),
                    _ => false,
                }) {
                    complete_on(stack, &kont)
                } else {
                    Err(dead("number not in enum"))
                }
            }
            _ => Err(dead("number where non-number expected")),
        },
        (Expect::Value { node, kont }, Lexeme::Bool(b)) => match node {
            Node::Boolean => complete_on(stack, &kont),
            Node::Enum(values) => {
                if values.contains(&EnumValue::Bool(b)) {
                    complete_on(stack, &kont)
                } else {
                    Err(dead("boolean not in enum"))
                }
            }
            _ => Err(dead("boolean where non-boolean expected")),
        },
        (Expect::Value { node, kont }, Lexeme::Null) => match node {
            Node::Null => complete_on(stack, &kont),
            Node::Enum(values) => {
                if values.contains(&EnumValue::Null) {
                    complete_on(stack, &kont)
                } else {
                    Err(dead("null not in enum"))
                }
            }
            _ => Err(dead("null where non-null expected")),
        },

        // ----- container opens -----
        (Expect::Value { node, kont }, Lexeme::LBrace) => match node {
            Node::Object { fields } => {
                stack.push(Expect::ObjKeyOrEnd {
                    ctx: ObjCtx::new(fields),
                    kont,
                    allow_close: true,
                });
                Ok(false)
            }
            _ => Err(dead("`{` where non-object expected")),
        },
        (Expect::Value { node, kont }, Lexeme::LBracket) => match node {
            Node::Array(elem) => {
                stack.push(Expect::ArrValue {
                    elem,
                    kont,
                    allow_close: true,
                });
                Ok(false)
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
                complete_on(stack, &kont)
            } else if !allow_close {
                Err(dead("trailing comma in object"))
            } else {
                Err(dead("object closed with required fields missing"))
            }
        }
        (Expect::ObjKeyOrEnd { ctx, kont, .. }, Lexeme::Str(name)) => match ctx.field(&name) {
            Some(_) if !ctx.used.contains(&name) => {
                stack.push(Expect::ObjColon { ctx, name, kont });
                Ok(false)
            }
            _ => Err(dead("key not permitted here (unknown or duplicate)")),
        },
        (Expect::ObjColon { ctx, name, kont }, Lexeme::Colon) => {
            let ty = ctx
                .field(&name)
                .map(|f| f.ty.clone())
                .ok_or_else(|| dead("internal: colon for unknown field"))?;
            stack.push(Expect::ObjValue {
                ctx,
                name,
                ty,
                kont,
            });
            Ok(false)
        }
        (Expect::ObjNext { ctx, kont }, Lexeme::Comma) => {
            // A comma promises another field; in a closed object
            // where every field is used, nothing can follow — the
            // next position (no close, no candidates) is a certain
            // dead end, so reject the comma here instead.
            if !ctx.fields.iter().any(|f| !ctx.used.contains(&f.name)) {
                return Err(dead("comma after last field"));
            }
            stack.push(Expect::ObjKeyOrEnd {
                ctx,
                kont,
                allow_close: false,
            });
            Ok(false)
        }
        (Expect::ObjNext { ctx, kont }, Lexeme::RBrace) => {
            if ctx.required_done() {
                complete_on(stack, &kont)
            } else {
                Err(dead("object closed with required fields missing"))
            }
        }

        // ----- array internals -----
        (Expect::ArrNext { elem, kont }, Lexeme::Comma) => {
            stack.push(Expect::ArrValue {
                elem,
                kont,
                allow_close: false,
            });
            Ok(false)
        }
        (Expect::ArrNext { kont, .. }, Lexeme::RBracket) => complete_on(stack, &kont),

        // ----- union alternatives -----
        (Expect::Union { branches, kont }, lx) => {
            let mut survivors = Vec::with_capacity(branches.len());
            let mut completed = false;
            for mut b in branches {
                match feed_on_stack(&mut b, &lx) {
                    // Branch stack emptied — its value is done;
                    // the union's shared kont applies.
                    Ok(true) => {
                        completed = true;
                        break;
                    }
                    Ok(false) => survivors.push(b),
                    // Dead alternative — drop the branch.
                    Err(_) => {}
                }
            }
            if completed {
                return complete_on(stack, &kont);
            }
            if survivors.is_empty() {
                return Err(dead("no union alternative admits this lexeme"));
            }
            stack.push(Expect::Union {
                branches: survivors,
                kont,
            });
            Ok(false)
        }

        // ----- anything else is a dead end -----
        (expect, got) => Err(DecodeError::DeadEnd {
            path: format!("expected {}, got {got:?}", expect_kind(&expect)),
        }),
    }
}

/// Apply a completed value's continuation to an expect-stack. Returns
/// `Ok(true)` on `Kont::Top` — the stack is cleared and the value the
/// stack was parsing is complete.
fn complete_on(stack: &mut Vec<Expect>, kont: &Kont) -> Result<bool, DecodeError> {
    match kont {
        Kont::Top => {
            stack.clear();
            Ok(true)
        }
        Kont::ObjField { ctx, name, kont } => {
            let mut ctx = ctx.clone();
            ctx.mark(name);
            stack.push(Expect::ObjNext {
                ctx,
                kont: (**kont).clone(),
            });
            Ok(false)
        }
        Kont::ArrElem { elem, kont } => {
            stack.push(Expect::ArrNext {
                elem: elem.clone(),
                kont: (**kont).clone(),
            });
            Ok(false)
        }
    }
}

/// Lexeme categories admitted by a single expect — extracted so union
/// branches (private expect stacks) can query their top the same way.
fn expect_allowed(e: &Expect) -> Vec<Allowed> {
    match e {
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
        Expect::Union { branches, .. } => {
            let mut out = vec![];
            for b in branches {
                if let Some(top) = b.last() {
                    merge_allowed(&mut out, expect_allowed(top));
                }
            }
            out
        }
    }
}

/// Set-union of allowed categories — `AnyString` subsumes `Strings`,
/// `AnyInt` subsumes `Ints`, puncts and candidates dedup.
fn merge_allowed(dst: &mut Vec<Allowed>, src: Vec<Allowed>) {
    for a in src {
        match a {
            Allowed::AnyString => {
                dst.retain(|x| !matches!(x, Allowed::Strings(_) | Allowed::AnyString));
                dst.push(Allowed::AnyString);
            }
            Allowed::AnyInt => {
                dst.retain(|x| !matches!(x, Allowed::Ints(_) | Allowed::AnyInt));
                dst.push(Allowed::AnyInt);
            }
            Allowed::Strings(ss) => {
                if dst.iter().any(|x| matches!(x, Allowed::AnyString)) {
                    continue;
                }
                if let Some(Allowed::Strings(prev)) =
                    dst.iter_mut().find(|x| matches!(x, Allowed::Strings(_)))
                {
                    for s in ss {
                        if !prev.contains(&s) {
                            prev.push(s);
                        }
                    }
                } else {
                    dst.push(Allowed::Strings(ss));
                }
            }
            Allowed::Ints(is) => {
                if dst.iter().any(|x| matches!(x, Allowed::AnyInt)) {
                    continue;
                }
                if let Some(Allowed::Ints(prev)) =
                    dst.iter_mut().find(|x| matches!(x, Allowed::Ints(_)))
                {
                    for i in is {
                        if !prev.contains(&i) {
                            prev.push(i);
                        }
                    }
                } else {
                    dst.push(Allowed::Ints(is));
                }
            }
            Allowed::AnyNum => {
                dst.retain(|x| {
                    !matches!(
                        x,
                        Allowed::Ints(_) | Allowed::Floats(_) | Allowed::AnyInt | Allowed::AnyNum
                    )
                });
                dst.push(Allowed::AnyNum);
            }
            Allowed::Floats(fs) => {
                if dst.iter().any(|x| matches!(x, Allowed::AnyNum)) {
                    continue;
                }
                if let Some(Allowed::Floats(prev)) =
                    dst.iter_mut().find(|x| matches!(x, Allowed::Floats(_)))
                {
                    for f in fs {
                        if !prev.contains(&f) {
                            prev.push(f);
                        }
                    }
                } else {
                    dst.push(Allowed::Floats(fs));
                }
            }
            Allowed::Lits(ls) => {
                if let Some(Allowed::Lits(prev)) =
                    dst.iter_mut().find(|x| matches!(x, Allowed::Lits(_)))
                {
                    for l in ls {
                        if !prev.contains(&l) {
                            prev.push(l);
                        }
                    }
                } else {
                    dst.push(Allowed::Lits(ls));
                }
            }
            Allowed::Punct(p) => {
                if !dst
                    .iter()
                    .any(|x| matches!(x, Allowed::Punct(q) if *q == p))
                {
                    dst.push(Allowed::Punct(p));
                }
            }
        }
    }
}

/// Borrow-based string-prefix admissibility for a single expect —
/// union recursion goes through branch tops.
fn expect_admits_string_prefix(e: &Expect, decoded: &[u8]) -> bool {
    match e {
        Expect::Value { node, .. } | Expect::ObjValue { ty: node, .. } => {
            node_admits_string_prefix(node, decoded)
        }
        Expect::ArrValue { elem, .. } => node_admits_string_prefix(elem, decoded),
        Expect::ObjKeyOrEnd { ctx, .. } => ctx
            .fields
            .iter()
            .filter(|f| !ctx.used.contains(&f.name))
            .any(|f| f.name.as_bytes().starts_with(decoded)),
        Expect::Union { branches, .. } => branches.iter().any(|b| {
            b.last()
                .is_some_and(|t| expect_admits_string_prefix(t, decoded))
        }),
        _ => false,
    }
}

/// Borrow-based int-prefix admissibility for a single expect.
fn expect_admits_int_prefix(e: &Expect, text: &str) -> bool {
    match e {
        Expect::Value { node, .. } | Expect::ObjValue { ty: node, .. } => {
            node_admits_num_prefix(node, text)
        }
        Expect::ArrValue { elem, .. } => node_admits_num_prefix(elem, text),
        Expect::Union { branches, .. } => branches
            .iter()
            .any(|b| b.last().is_some_and(|t| expect_admits_int_prefix(t, text))),
        _ => false,
    }
}

/// Pending-number viability. The lexer guarantees `text` is a
/// JSON-shaped number prefix (`-?[0-9]*([.][0-9]*)?([eE][+-]?[0-9]*)?`
/// possibly truncated); `Node::Number` admits any such shape,
/// `Node::Integer` only shapes still completable as integers.
fn node_admits_num_prefix(node: &Node, text: &str) -> bool {
    match node {
        Node::Number => true,
        // Float syntax has begun (`.`/`e` present) — no integer
        // completion exists.
        Node::Integer => !text.contains(['.', 'e', 'E']),
        Node::Enum(values) => {
            // `-0` lexes to Int(0): normalize before prefix comparison.
            let cmp = if text == "-0" { "0" } else { text };
            values.iter().any(|v| match v {
                EnumValue::Int(i) => i.to_string().starts_with(cmp),
                EnumValue::Float(r) => r.starts_with(cmp),
                _ => false,
            })
        }
        Node::Union(alts) => alts.iter().any(|a| node_admits_num_prefix(a, text)),
        _ => false,
    }
}

fn expect_admits_lit_prefix(e: &Expect, text: &str) -> bool {
    match e {
        Expect::Value { node, .. } => node_admits_lit_prefix(node, text),
        Expect::ObjValue { ty, .. } => node_admits_lit_prefix(ty, text),
        Expect::ArrValue { elem, .. } => node_admits_lit_prefix(elem, text),
        Expect::Union { branches, .. } => branches
            .iter()
            .any(|b| b.last().is_some_and(|e| expect_admits_lit_prefix(e, text))),
        _ => false,
    }
}

fn node_admits_lit_prefix(node: &Node, text: &str) -> bool {
    match node {
        Node::Boolean => "true".starts_with(text) || "false".starts_with(text),
        Node::Null => "null".starts_with(text),
        Node::Enum(values) => values.iter().any(|v| match v {
            EnumValue::Bool(b) => {
                let lit: &str = if *b { "true" } else { "false" };
                lit.starts_with(text)
            }
            EnumValue::Null => "null".starts_with(text),
            _ => false,
        }),
        Node::Union(alts) => alts.iter().any(|a| node_admits_lit_prefix(a, text)),
        _ => false,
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
        Node::Number => 6u8.hash(h),
        Node::Boolean => 7u8.hash(h),
        Node::Null => 8u8.hash(h),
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
                    crate::schema::EnumValue::Float(r) => {
                        2u8.hash(h);
                        r.hash(h);
                    }
                    crate::schema::EnumValue::Bool(b) => {
                        3u8.hash(h);
                        b.hash(h);
                    }
                    crate::schema::EnumValue::Null => 4u8.hash(h),
                }
            }
        }
        Node::Union(alts) => {
            5u8.hash(h);
            alts.len().hash(h);
            for a in alts.iter() {
                hash_node(h, a);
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
        Expect::Union { branches, kont } => {
            7u8.hash(h);
            hash_kont(h, kont);
            branches.len().hash(h);
            for b in branches {
                b.len().hash(h);
                for e in b {
                    hash_expect(h, e);
                }
            }
        }
    }
}

fn node_admits_string_prefix(n: &Node, decoded: &[u8]) -> bool {
    match n {
        Node::String => true,
        Node::Enum(values) => values
            .iter()
            .any(|v| matches!(v, EnumValue::Str(s) if s.as_bytes().starts_with(decoded))),
        Node::Union(alts) => alts.iter().any(|a| node_admits_string_prefix(a, decoded)),
        _ => false,
    }
}

fn value_allowed(node: &Node) -> Vec<Allowed> {
    match node {
        Node::Object { .. } => vec![Allowed::Punct("{")],
        Node::Array(_) => vec![Allowed::Punct("[")],
        Node::String => vec![Allowed::AnyString],
        Node::Integer => vec![Allowed::AnyInt],
        Node::Number => vec![Allowed::AnyNum],
        Node::Boolean => vec![Allowed::Lits(vec!["true", "false"])],
        Node::Null => vec![Allowed::Lits(vec!["null"])],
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
            let floats: Vec<String> = values
                .iter()
                .filter_map(|v| match v {
                    EnumValue::Float(r) => Some(r.clone()),
                    _ => None,
                })
                .collect();
            let mut lits: Vec<&'static str> = vec![];
            if values.iter().any(|v| matches!(v, EnumValue::Bool(true))) {
                lits.push("true");
            }
            if values.iter().any(|v| matches!(v, EnumValue::Bool(false))) {
                lits.push("false");
            }
            if values.iter().any(|v| matches!(v, EnumValue::Null)) {
                lits.push("null");
            }
            let mut out = vec![];
            if !strs.is_empty() {
                out.push(Allowed::Strings(strs));
            }
            if !ints.is_empty() {
                out.push(Allowed::Ints(ints));
            }
            if !floats.is_empty() {
                out.push(Allowed::Floats(floats));
            }
            if !lits.is_empty() {
                out.push(Allowed::Lits(lits));
            }
            out
        }
        Node::Union(alts) => {
            let mut out = vec![];
            for a in alts.iter() {
                merge_allowed(&mut out, value_allowed(a));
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
        Expect::Union { .. } => "union-alternative",
    }
}
