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
use crate::ir::{Field, MapSpec, Node};
use crate::schema::{EnumValue, NumBounds};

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

/// Canonical-key material for a pending object key under a map — see
/// `Machine::map_key_cursor` and `canon::Cursor::MapKey`.
pub(crate) struct MapKeyCursor {
    /// `ctx.admits_key_prefix(decoded)` — the whole-prefix viability.
    pub(crate) viable: bool,
    /// Remaining suffix of each unwritten named field still
    /// prefix-matched by the pending key.
    pub(crate) field_rests: Vec<Vec<u8>>,
    /// Per-`patternProperties` DFA state after the pending key.
    pub(crate) pattern_states: Vec<u32>,
    /// `additionalProperties` present (every further key admitted).
    pub(crate) additional_open: bool,
}

#[derive(Debug, Clone)]
struct ObjCtx {
    fields: Arc<Vec<Field>>,
    /// `patternProperties`/`additionalProperties` — `Some` admits keys
    /// beyond `fields` (see `value_ty`); `None` is the closed object.
    map: Option<Arc<MapSpec>>,
    used: HashSet<String>,
    satisfied: HashSet<String>, // required fields completed
    min_props: u32,
    max_props: Option<u32>,
}

impl ObjCtx {
    fn new(
        fields: Arc<Vec<Field>>,
        map: Option<Arc<MapSpec>>,
        min_props: u32,
        max_props: Option<u32>,
    ) -> Self {
        Self {
            fields,
            map,
            used: HashSet::new(),
            satisfied: HashSet::new(),
            min_props,
            max_props,
        }
    }
    /// `}` is legal: required satisfied AND property count ≥ min.
    fn can_close(&self) -> bool {
        self.used.len() as u32 >= self.min_props
    }
    /// `,` may promise another field under `maxProperties`.
    fn can_take_more(&self) -> bool {
        self.max_props.is_none_or(|m| (self.used.len() as u32) < m)
    }
    /// Another key can still be admitted — an unused named field, or
    /// any key under an open map.
    fn admits_more_keys(&self) -> bool {
        self.fields.iter().any(|f| !self.used.contains(&f.name))
            || self
                .map
                .as_ref()
                .is_some_and(|m| m.additional.is_some() || !m.patterns.is_empty())
    }
    fn field(&self, name: &str) -> Option<&Field> {
        self.fields.iter().find(|f| f.name == name)
    }
    /// Value schema for a completed key: named field first, then the
    /// (disjoint) pattern entry that matches, then `additional`.
    /// `None` — key rejected.
    fn value_ty(&self, name: &str) -> Option<Node> {
        if let Some(f) = self.field(name) {
            return Some(f.ty.clone());
        }
        let map = self.map.as_ref()?;
        for (pat, ty) in &map.patterns {
            if pat.matches(name) {
                return Some(ty.clone());
            }
        }
        map.additional.clone()
    }
    /// Could this decoded key *prefix* still complete to an admitted
    /// key? Named-field prefix, or an open `additional` (any key), or
    /// a pattern the prefix can still match (mask-time over-approx —
    /// `value_ty` is the exact check at completion).
    fn admits_key_prefix(&self, decoded: &[u8]) -> bool {
        if self
            .fields
            .iter()
            .filter(|f| !self.used.contains(&f.name))
            .any(|f| f.name.as_bytes().starts_with(decoded))
        {
            return true;
        }
        match &self.map {
            None => false,
            Some(m) => {
                m.additional.is_some() || m.patterns.iter().any(|(p, _)| p.prefix_viable(decoded))
            }
        }
    }
    /// `\uXXXX`-escape viability: could a code point in `[lo, hi]` as
    /// the next key char still extend some admitted key? The mask calls
    /// this while a `\u` escape is pending so hex digits that can only
    /// decode to unreachable chars are rejected before they land —
    /// otherwise the escape completes into a guaranteed dead end one
    /// step later. `committed_high` carries a complete-but-unpaired
    /// high-surrogate escape already in the buffer: the pending escape
    /// is then the pair's LOW half, and `[lo, hi]` bounds the low half
    /// of candidates' supplementary code points.
    fn admits_key_prefix_cp(
        &self,
        decoded: &[u8],
        lo: u32,
        hi: u32,
        committed_high: Option<u32>,
    ) -> bool {
        if self
            .fields
            .iter()
            .filter(|f| !self.used.contains(&f.name))
            .any(|f| next_char_in_range(f.name.as_bytes(), decoded, lo, hi, committed_high))
        {
            return true;
        }
        match &self.map {
            None => false,
            // Open maps admit arbitrary keys; pattern-routed keys keep
            // the documented over-approx stance, tightened by the
            // escape's reachable char interval.
            Some(m) => {
                m.additional.is_some()
                    || m.patterns.iter().any(|(p, _)| {
                        escape_cp_ranges(lo, hi, committed_high)
                            .iter()
                            .any(|&(a, b)| p.prefix_cps_viable(decoded, a, b))
                    })
            }
        }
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

/// Array context — element schema plus cardinality/uniqueness state.
/// `used` holds scalar repr keys (`s:`/`i:`/`f:`/`b:`/`n:` prefixed)
/// and is only populated when `unique` is set.
#[derive(Debug, Clone)]
struct ArrCtx {
    /// Positional element schemas — `elems[0]` applies at index 0, etc.
    /// Homogeneous `items: <schema>` arrays carry `[elem]` and rely on
    /// `rest` for every index past 0.
    elems: Vec<Arc<Node>>,
    /// Schema for indices ≥ `elems.len()` (`additionalItems`); `None`
    /// on a tuple means closed — the index can't advance past the
    /// declared positions.
    rest: Option<Arc<Node>>,
    count: u32,
    min_items: u32,
    max_items: Option<u32>,
    unique: bool,
    used: HashSet<String>,
}

impl ArrCtx {
    fn new(elem: Arc<Node>, min_items: u32, max_items: Option<u32>, unique: bool) -> Self {
        Self {
            elems: vec![elem.clone()],
            rest: Some(elem),
            count: 0,
            min_items,
            max_items,
            unique,
            used: HashSet::new(),
        }
    }
    fn tuple(
        elems: Vec<Arc<Node>>,
        rest: Option<Arc<Node>>,
        min_items: u32,
        max_items: Option<u32>,
        unique: bool,
    ) -> Self {
        Self {
            elems,
            rest,
            count: 0,
            min_items,
            max_items,
            unique,
            used: HashSet::new(),
        }
    }
    /// Element schema for the element about to be pushed (`count` is
    /// the pending index — it increments on completion).
    fn elem_at(&self, index: u32) -> Option<&Node> {
        self.elems
            .get(index as usize)
            .map(|n| &**n)
            .or(self.rest.as_deref())
    }
    fn can_close(&self) -> bool {
        self.count >= self.min_items
    }
    fn can_take_more(&self) -> bool {
        self.max_items.is_none_or(|m| self.count < m)
            && (self.rest.is_some() || (self.count as usize) < self.elems.len())
    }
}

/// Scalar repr key for uniqueItems dedup — `1.5` and `1.50` are the
/// same value (f64 bits), `1` and `1.0` are distinct (int vs float —
/// JSON Schema's equality is type+value... JSON itself treats them as
/// equal numbers; we use the JSON-Schema convention: numeric equality,
/// so `f:` covers both int and float by value).
fn scalar_key(lx: &Lexeme) -> Option<String> {
    match lx {
        Lexeme::Str(t) => Some(format!("s:{t}")),
        Lexeme::Int(i) => Some(format!("n:{}", (*i as f64).to_bits())),
        Lexeme::Float(r) => r.parse::<f64>().ok().map(|v| format!("n:{}", v.to_bits())),
        Lexeme::Bool(b) => Some(format!("b:{b}")),
        Lexeme::Null => Some("x:".to_string()),
        _ => None,
    }
}

/// uniqueItems gate on an element's completing scalar lexeme — when
/// the value completed inside a `Kont::ArrElem` under a unique array,
/// its repr key must be fresh.
fn unique_check(kont: &mut Kont, lx: &Lexeme) -> Result<(), DecodeError> {
    let Kont::ArrElem { ctx, .. } = kont else {
        return Ok(());
    };
    if !ctx.unique {
        return Ok(());
    }
    if let Some(key) = scalar_key(lx) {
        if !ctx.used.insert(key) {
            return Err(dead("duplicate element (uniqueItems)"));
        }
    }
    Ok(())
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
    ArrElem { ctx: ArrCtx, kont: Box<Kont> },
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
        ctx: ArrCtx,
        kont: Kont,
        allow_close: bool,
    },
    /// After an array element: `,` or `]`.
    ArrNext { ctx: ArrCtx, kont: Kont },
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
    /// `$ref` arena — `Node::Ref { id }` resolves through `defs[id]`.
    /// Shared, not owned: every union branch clone bumps a refcount.
    defs: Arc<Vec<Node>>,
}

impl Machine {
    pub fn new(root: &Node) -> Self {
        Self::with_defs(root, Arc::new(Vec::new()))
    }

    /// Machine over a document with a `$ref` arena — `defs[id]` is the
    /// node `Node::Ref { id }` resolves to.
    pub fn with_defs(root: &Node, defs: Arc<Vec<Node>>) -> Self {
        Self {
            stack: vec![Expect::Value {
                node: root.clone(),
                kont: Kont::Top,
            }],
            accepted: false,
            defs,
        }
    }

    /// Whether the document is complete (top-level value consumed).
    pub fn is_complete(&self) -> bool {
        self.accepted
    }

    /// Lexeme categories admitted at the current position.
    pub fn allowed(&self) -> Vec<Allowed> {
        match self.stack.last() {
            Some(top) => expect_allowed(top, &self.defs),
            None => vec![],
        }
    }

    /// Advance on an emitted lexeme.
    pub fn feed(&mut self, lx: &Lexeme) -> Result<(), DecodeError> {
        if self.accepted {
            return Err(dead("trailing data after complete document"));
        }
        if feed_on_stack(&mut self.stack, lx, &self.defs)? {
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
            .is_some_and(|e| expect_admits_string_prefix(e, decoded, &self.defs))
    }

    /// Viability of a *pending `\uXXXX` escape*: the code point range
    /// `[lo, hi]` the remaining hex digits can still produce, mapped
    /// against candidate next-chars. Free strings admit any char
    /// (subject to `maxLength`); bounded strings (keys, enums) require
    /// a candidate whose next char is reachable. `committed_high` — a
    /// complete-but-unpaired high-surrogate escape sits in the buffer;
    /// the pending escape is then the pair's low half and `[lo, hi]`
    /// bounds its range.
    pub(crate) fn admits_string_prefix_cp(
        &self,
        decoded: &[u8],
        lo: u32,
        hi: u32,
        committed_high: Option<u32>,
    ) -> bool {
        self.stack.last().is_some_and(|e| {
            expect_admits_string_prefix_cp(e, decoded, lo, hi, committed_high, &self.defs)
        })
    }

    /// Pending integer text (`-?[0-9]*`) admitted — borrow-based mirror
    /// of `Allowed::AnyInt`/`Ints` admissibility.
    pub(crate) fn admits_int_prefix(&self, text: &str) -> bool {
        self.stack
            .last()
            .is_some_and(|e| expect_admits_int_prefix(e, text, &self.defs))
    }

    /// `true`/`false`/`null` literal prefix viability — the lexer only
    /// surfaces texts that prefix-match one of the three literals; the
    /// machine narrows which literal candidates this position admits.
    /// String-length bounds on the current expectation (if a
    /// `String` node is expected) — `(min_len, max_len)`.
    pub(crate) fn str_bounds(&self) -> Option<(u32, Option<u32>)> {
        fn top<'a>(e: &'a Expect, defs: &'a [Node]) -> Option<(u32, Option<u32>)> {
            let node = match e {
                Expect::Value { node, .. } | Expect::ObjValue { ty: node, .. } => Some(node),
                Expect::ArrValue { ctx, .. } => ctx.elem_at(ctx.count),
                Expect::Union { branches, .. } => {
                    return branches
                        .iter()
                        .find_map(|b| b.last().and_then(|t| top(t, defs)))
                }
                _ => None,
            };
            match resolve(defs, node?) {
                Node::String {
                    min_len, max_len, ..
                } => Some((*min_len, *max_len)),
                _ => None,
            }
        }
        self.stack.last().and_then(|e| top(e, &self.defs))
    }

    /// Compiled `pattern` on the current string expectation (if any) —
    /// the canonical cursor carries the DFA state so two prefixes in
    /// different automaton states quotient apart.
    pub(crate) fn str_pattern(&self) -> Option<Arc<crate::pattern::PatternDfa>> {
        fn top<'a>(e: &'a Expect, defs: &'a [Node]) -> Option<Arc<crate::pattern::PatternDfa>> {
            let node = match e {
                Expect::Value { node, .. } | Expect::ObjValue { ty: node, .. } => Some(node),
                Expect::ArrValue { ctx, .. } => ctx.elem_at(ctx.count),
                Expect::Union { branches, .. } => {
                    return branches
                        .iter()
                        .find_map(|b| b.last().and_then(|t| top(t, defs)))
                }
                _ => None,
            };
            match resolve(defs, node?) {
                Node::String { pattern, .. } => pattern.clone(),
                _ => None,
            }
        }
        self.stack.last().and_then(|e| top(e, &self.defs))
    }

    /// Key-prefix viability at a map-admitting `ObjKeyOrEnd` (None
    /// otherwise). Under a map the pending key text changes the mask —
    /// a prefix that can complete to no admitted key is dead — so the
    /// canonical cursor must carry viability, not just `AnyString`.
    /// Bounded quotient material for a pending key under a map object —
    /// see `map_key_cursor`. Two prefixes with equal fields admit
    /// identical continuation masks; unlike the raw prefix this is
    /// bounded (fields finite, DFA states finite).
    pub(crate) fn map_key_cursor(&self, decoded: &[u8]) -> Option<MapKeyCursor> {
        fn top(e: &Expect, decoded: &[u8]) -> Option<MapKeyCursor> {
            match e {
                Expect::ObjKeyOrEnd { ctx, .. } => ctx.map.as_ref().map(|m| MapKeyCursor {
                    viable: ctx.admits_key_prefix(decoded),
                    field_rests: ctx
                        .fields
                        .iter()
                        .filter(|f| {
                            !ctx.used.contains(&f.name) && f.name.as_bytes().starts_with(decoded)
                        })
                        .map(|f| f.name.as_bytes()[decoded.len()..].to_vec())
                        .collect(),
                    pattern_states: m
                        .patterns
                        .iter()
                        .map(|(p, _)| p.state_after(decoded).as_usize() as u32)
                        .collect(),
                    additional_open: m.additional.is_some(),
                }),
                Expect::Union { branches, .. } => branches
                    .iter()
                    .find_map(|b| b.last().and_then(|t| top(t, decoded))),
                _ => None,
            }
        }
        self.stack.last().and_then(|e| top(e, decoded))
    }

    /// Numeric bounds on the current numeric expectation (if any) —
    /// the canonical quotient includes the pending digits verbatim
    /// under bounds since viability is text-dependent.
    pub(crate) fn num_bounds(&self) -> Option<NumBounds> {
        fn top<'a>(e: &'a Expect, defs: &'a [Node]) -> Option<NumBounds> {
            let node = match e {
                Expect::Value { node, .. } | Expect::ObjValue { ty: node, .. } => Some(node),
                Expect::ArrValue { ctx, .. } => ctx.elem_at(ctx.count),
                Expect::Union { branches, .. } => {
                    return branches
                        .iter()
                        .find_map(|b| b.last().and_then(|t| top(t, defs)))
                }
                _ => None,
            };
            match resolve(defs, node?) {
                Node::Integer { bounds } | Node::Number { bounds } if bounds.any() => Some(*bounds),
                _ => None,
            }
        }
        self.stack.last().and_then(|e| top(e, &self.defs))
    }

    pub(crate) fn admits_lit_prefix(&self, text: &str) -> bool {
        self.stack
            .last()
            .is_some_and(|e| expect_admits_lit_prefix(e, text, &self.defs))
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
    /// Hashed into every `canonical_key` — any change here MUST bump
    /// `canon::CANON_KEY_VERSION` or stored mask tables go stale.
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

    /// Debug surface for `agentir explain`: the current expectation(s)
    /// as human-readable lines. Union positions enumerate live branches.
    pub fn describe(&self) -> Vec<String> {
        if self.accepted {
            return vec!["document complete — only EOF may follow".to_string()];
        }
        match self.stack.last() {
            None => vec!["document complete".to_string()],
            Some(top) => describe_expect(top, &self.defs),
        }
    }
}

/// Render a schema node tersely for position descriptions —
/// `object{name*, age}`, `string pattern /^x-/ len<=8`, `integer in [0, 120]`.
fn node_brief(node: &Node, defs: &[Node], depth: u32) -> String {
    use crate::schema::EnumValue;
    match node {
        Node::Any => "any value".to_string(),
        Node::Boolean => "boolean".to_string(),
        Node::Null => "null".to_string(),
        Node::Ref { id, name } if depth < 3 => match defs.get(*id as usize) {
            Some(t) => format!("{} (= {})", name, node_brief(t, defs, depth + 1)),
            None => format!("$ref {name}"),
        },
        Node::Ref { name, .. } => format!("$ref {name}"),
        Node::Integer { bounds } => format!("integer{}", bounds_brief(bounds)),
        Node::Number { bounds } => format!("number{}", bounds_brief(bounds)),
        Node::String {
            min_len,
            max_len,
            pattern,
        } => {
            let mut parts = Vec::new();
            if let Some(p) = pattern {
                parts.push(format!("pattern /{}/", p.source()));
            }
            if *min_len > 0 {
                parts.push(format!("len>={min_len}"));
            }
            if let Some(m) = max_len {
                parts.push(format!("len<={m}"));
            }
            if parts.is_empty() {
                "string".to_string()
            } else {
                format!("string ({})", parts.join(", "))
            }
        }
        Node::Object {
            fields,
            map,
            min_props,
            max_props,
        } => {
            let names: Vec<String> = fields
                .iter()
                .map(|f| {
                    if f.required {
                        format!("{}*", f.name)
                    } else {
                        f.name.clone()
                    }
                })
                .collect();
            let mut s = format!("object{{{}}}", names.join(", "));
            if let Some(m) = map {
                let mut extra: Vec<String> = m
                    .patterns
                    .iter()
                    .map(|(p, _)| format!("pattern /{}/", p.source()))
                    .collect();
                if let Some(ty) = &m.additional {
                    extra.push(format!("additional:{}", node_brief(ty, defs, depth + 1)));
                }
                if !extra.is_empty() {
                    s.push_str(&format!(" + {}", extra.join(" + ")));
                }
            }
            if *min_props > 0 {
                s.push_str(&format!(" props>={min_props}"));
            }
            if let Some(m) = max_props {
                s.push_str(&format!(" props<={m}"));
            }
            s
        }
        Node::Array {
            elem,
            min_items,
            max_items,
            unique,
        } => format!(
            "array of {}{}{}",
            node_brief(elem, defs, depth + 1),
            cardinality_brief(*min_items, *max_items),
            if *unique { ", unique" } else { "" }
        ),
        Node::Tuple {
            elems,
            rest,
            min_items,
            max_items,
            unique,
        } => {
            let arms: Vec<String> = elems
                .iter()
                .map(|e| node_brief(e, defs, depth + 1))
                .collect();
            format!(
                "tuple[{}]{}{}{}",
                arms.join(", "),
                if rest.is_some() { ", …" } else { "" },
                cardinality_brief(*min_items, *max_items),
                if *unique { ", unique" } else { "" }
            )
        }
        Node::Enum(members) => {
            let reprs: Vec<String> = members
                .iter()
                .take(6)
                .map(|v| match v {
                    EnumValue::Str(s) => format!("\"{s}\""),
                    EnumValue::Int(i) => i.to_string(),
                    EnumValue::Float(f) => f.clone(),
                    EnumValue::Bool(b) => b.to_string(),
                    EnumValue::Null => "null".to_string(),
                })
                .collect();
            let more = if members.len() > 6 {
                format!(", …+{}", members.len() - 6)
            } else {
                String::new()
            };
            format!("enum[{}{}]", reprs.join(", "), more)
        }
        Node::Union(arms) => {
            let briefs: Vec<String> = arms
                .iter()
                .take(5)
                .map(|a| node_brief(a, defs, depth + 1))
                .collect();
            let more = if arms.len() > 5 {
                format!(" | …+{}", arms.len() - 5)
            } else {
                String::new()
            };
            format!("({}{})", briefs.join(" | "), more)
        }
    }
}

fn bounds_brief(b: &crate::schema::NumBounds) -> String {
    if !b.any() {
        return String::new();
    }
    let lo = match (b.min, b.min_excl) {
        (Some(v), true) => format!("({v}, "),
        (Some(v), false) => format!("[{v}, "),
        (None, _) => "(-∞, ".to_string(),
    };
    let hi = match (b.max, b.max_excl) {
        (Some(v), true) => format!("{v})"),
        (Some(v), false) => format!("{v}]"),
        (None, _) => "∞)".to_string(),
    };
    let mult = b.multiple_of.map(|m| format!(", x{m}")).unwrap_or_default();
    format!(" in {lo}{hi}{mult}")
}

fn cardinality_brief(min: u32, max: Option<u32>) -> String {
    match (min, max) {
        (0, None) => String::new(),
        (m, None) => format!(" items>={m}"),
        (0, Some(m)) => format!(" items<={m}"),
        (m, Some(x)) if m == x => format!(" items={m}"),
        (m, Some(x)) => format!(" items {m}-{x}"),
    }
}

/// Outstanding required fields, sorted for deterministic output.
fn required_outstanding(ctx: &ObjCtx) -> Vec<String> {
    let mut v: Vec<String> = ctx
        .fields
        .iter()
        .filter(|f| f.required && !ctx.satisfied.contains(&f.name))
        .map(|f| f.name.clone())
        .collect();
    v.sort();
    v
}

/// Candidate key summary for an object awaiting a key.
fn key_policy_brief(ctx: &ObjCtx) -> String {
    let mut parts = Vec::new();
    let remaining: Vec<String> = ctx
        .fields
        .iter()
        .filter(|f| !ctx.used.contains(&f.name))
        .map(|f| {
            if f.required {
                format!("{}*", f.name)
            } else {
                f.name.clone()
            }
        })
        .collect();
    if !remaining.is_empty() {
        parts.push(format!("named [{}]", remaining.join(", ")));
    }
    if let Some(m) = &ctx.map {
        for (p, ty) in &m.patterns {
            parts.push(format!(
                "pattern /{}/ → {}",
                p.source(),
                node_brief(ty, &[], 0)
            ));
        }
        if let Some(ty) = &m.additional {
            parts.push(format!("any key → {}", node_brief(ty, &[], 0)));
        }
    }
    if parts.is_empty() {
        "no further keys admitted".to_string()
    } else {
        parts.join("; ")
    }
}

fn describe_expect(e: &Expect, defs: &[Node]) -> Vec<String> {
    match e {
        Expect::Value { node, .. } => {
            vec![format!("expecting value: {}", node_brief(node, defs, 0))]
        }
        Expect::ObjKeyOrEnd {
            ctx, allow_close, ..
        } => {
            let mut lines = vec![format!(
                "inside object ({} key(s) written): expecting key{}",
                ctx.used.len(),
                if *allow_close { " or '}'" } else { "" }
            )];
            lines.push(format!("  keys: {}", key_policy_brief(ctx)));
            let req = required_outstanding(ctx);
            if !req.is_empty() {
                lines.push(format!("  required outstanding: [{}]", req.join(", ")));
            }
            if !*allow_close && !required_outstanding(ctx).is_empty() {
                // `}` printed above is already honest; nothing further.
            }
            lines
        }
        Expect::ObjColon { name, .. } => {
            vec![format!("expecting ':' after key \"{name}\"")]
        }
        Expect::ObjValue { name, ty, .. } => {
            vec![format!(
                "expecting value for key \"{name}\": {}",
                node_brief(ty, defs, 0)
            )]
        }
        Expect::ObjNext { ctx, .. } => {
            let mut line = "after field value: expecting ',' or '}'".to_string();
            let req = required_outstanding(ctx);
            if !req.is_empty() {
                line.push_str(&format!(
                    " — close blocked, required outstanding: [{}]",
                    req.join(", ")
                ));
            }
            vec![line]
        }
        Expect::ArrValue {
            ctx, allow_close, ..
        } => {
            let elem = ctx
                .elems
                .get(ctx.count as usize)
                .or(ctx.rest.as_ref())
                .map(|e| node_brief(e, defs, 0))
                .unwrap_or_else(|| "closed tuple tail".to_string());
            let mut line = format!(
                "expecting array element #{}{}: {}",
                ctx.count,
                if *allow_close { " or ']'" } else { "" },
                elem
            );
            if ctx.count < ctx.min_items {
                line.push_str(&format!(" (minItems {} outstanding)", ctx.min_items));
            }
            vec![line]
        }
        Expect::ArrNext { ctx, .. } => vec![format!(
            "after element #{}: expecting ',' or ']'",
            ctx.count.saturating_sub(1)
        )],
        Expect::Union { branches, .. } => {
            let mut lines = vec![format!(
                "union position — {} live branch(es):",
                branches.len()
            )];
            for (i, branch) in branches.iter().enumerate() {
                match branch.last() {
                    Some(top) => {
                        for line in describe_expect(top, defs) {
                            lines.push(format!("  branch {i}: {line}"));
                        }
                    }
                    None => lines.push(format!("  branch {i}: value complete")),
                }
            }
            lines
        }
    }
}

/// Advance one expect-stack on an emitted lexeme. Returns `Ok(true)`
/// when the stack was emptied by `Kont::Top` — i.e. the value this
/// stack was parsing completed. Only reachable inside union branches;
/// the top-level machine surfaces Top completion via `accepted`.
fn feed_on_stack(stack: &mut Vec<Expect>, lx: &Lexeme, defs: &[Node]) -> Result<bool, DecodeError> {
    // `]` closes an array only where a close is allowed (fresh position,
    // not after a comma — JSON forbids trailing commas).
    if lx == &Lexeme::RBracket {
        if let Some(Expect::ArrValue {
            ctx, allow_close, ..
        }) = stack.last()
        {
            if !*allow_close {
                return Err(dead("trailing comma in array"));
            }
            if !ctx.can_close() {
                return Err(dead("array closed below minItems"));
            }
            let Some(Expect::ArrValue { kont, .. }) = stack.pop() else {
                return Err(dead("internal: stack underflow"));
            };
            return complete_on(stack, &kont);
        }
    }

    let Some(top) = stack.pop() else {
        return Err(dead("internal: empty expectation stack"));
    };

    // Normalize value positions into `Value` with the right continuation.
    let mut top = match top {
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
        Expect::ArrValue { ctx, kont, .. } => Expect::Value {
            node: ctx
                .elem_at(ctx.count)
                .cloned()
                .unwrap_or_else(|| Node::Enum(Arc::new(Vec::new()))),
            kont: Kont::ArrElem {
                ctx,
                kont: Box::new(kont),
            },
        },
        other => other,
    };

    // `$ref` resolution — the arena indirection lands here, not at
    // push time, so `Ref` nodes inside ctx templates (ArrCtx.elem,
    // Field.ty) need no special casing anywhere else. A chain of
    // pure refs (def body is itself a `$ref`) resolves in a loop;
    // more hops than the arena size means a cycle with no concrete
    // schema — a pathological but reachable shape, rejected honestly.
    let mut hops = 0usize;
    while let Expect::Value {
        node: Node::Ref { .. },
        ..
    } = &top
    {
        let Expect::Value { node, kont } = top else {
            unreachable!()
        };
        let Node::Ref { id, .. } = node else {
            unreachable!()
        };
        let Some(body) = defs.get(id as usize) else {
            return Err(dead("internal: dangling $ref id"));
        };
        hops += 1;
        if hops > defs.len() {
            return Err(dead("$ref cycle with no concrete schema"));
        }
        top = Expect::Value {
            node: body.clone(),
            kont,
        };
    }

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
        return feed_on_stack(stack, lx, defs);
    }

    match (top, lx.clone()) {
        // ----- scalar completions -----
        (Expect::Value { node, mut kont }, Lexeme::Str(s)) => match node {
            Node::String {
                min_len,
                max_len,
                pattern,
            } => {
                let n = s.chars().count() as u32;
                if n < min_len || max_len.is_some_and(|m| n > m) {
                    return Err(dead("string length out of bounds"));
                }
                if pattern.as_ref().is_some_and(|p| !p.matches(&s)) {
                    return Err(dead("string does not match pattern"));
                }
                unique_check(&mut kont, &Lexeme::Str(s))?;
                complete_on(stack, &kont)
            }
            Node::Enum(values) => {
                if values
                    .iter()
                    .any(|v| matches!(v, EnumValue::Str(t) if t == &s))
                {
                    unique_check(&mut kont, &Lexeme::Str(s))?;
                    complete_on(stack, &kont)
                } else {
                    Err(dead("string not in enum"))
                }
            }
            Node::Any => {
                unique_check(&mut kont, &Lexeme::Str(s))?;
                complete_on(stack, &kont)
            }
            _ => Err(dead("string where non-string expected")),
        },
        (Expect::Value { node, mut kont }, Lexeme::Int(i)) => match node {
            Node::Integer { bounds } | Node::Number { bounds } => {
                if !bounds.admits(i as f64) {
                    return Err(dead("integer out of bounds"));
                }
                unique_check(&mut kont, &Lexeme::Int(i))?;
                complete_on(stack, &kont)
            }
            Node::Enum(values) => {
                if values.contains(&EnumValue::Int(i)) {
                    unique_check(&mut kont, &Lexeme::Int(i))?;
                    complete_on(stack, &kont)
                } else {
                    Err(dead("integer not in enum"))
                }
            }
            Node::Any => {
                unique_check(&mut kont, &Lexeme::Int(i))?;
                complete_on(stack, &kont)
            }
            _ => Err(dead("integer where non-integer expected")),
        },
        (Expect::Value { node, mut kont }, Lexeme::Float(text)) => match node {
            Node::Number { bounds } => {
                let v = text.parse::<f64>().unwrap_or(f64::NAN);
                if !bounds.admits(v) {
                    return Err(dead("number out of bounds"));
                }
                unique_check(&mut kont, &Lexeme::Float(text))?;
                complete_on(stack, &kont)
            }
            Node::Enum(values) => {
                if values.iter().any(|v| match v {
                    EnumValue::Float(r) => r.parse::<f64>().ok() == text.parse::<f64>().ok(),
                    EnumValue::Int(i) => text.parse::<f64>().ok() == Some(*i as f64),
                    _ => false,
                }) {
                    unique_check(&mut kont, &Lexeme::Float(text))?;
                    complete_on(stack, &kont)
                } else {
                    Err(dead("number not in enum"))
                }
            }
            Node::Any => {
                unique_check(&mut kont, &Lexeme::Float(text))?;
                complete_on(stack, &kont)
            }
            _ => Err(dead("number where non-number expected")),
        },
        (Expect::Value { node, mut kont }, Lexeme::Bool(b)) => match node {
            Node::Boolean => {
                unique_check(&mut kont, &Lexeme::Bool(b))?;
                complete_on(stack, &kont)
            }
            Node::Enum(values) => {
                if values.contains(&EnumValue::Bool(b)) {
                    unique_check(&mut kont, &Lexeme::Bool(b))?;
                    complete_on(stack, &kont)
                } else {
                    Err(dead("boolean not in enum"))
                }
            }
            Node::Any => {
                unique_check(&mut kont, &Lexeme::Bool(b))?;
                complete_on(stack, &kont)
            }
            _ => Err(dead("boolean where non-boolean expected")),
        },
        (Expect::Value { node, mut kont }, Lexeme::Null) => match node {
            Node::Null => {
                unique_check(&mut kont, &Lexeme::Null)?;
                complete_on(stack, &kont)
            }
            Node::Enum(values) => {
                if values.contains(&EnumValue::Null) {
                    unique_check(&mut kont, &Lexeme::Null)?;
                    complete_on(stack, &kont)
                } else {
                    Err(dead("null not in enum"))
                }
            }
            Node::Any => {
                unique_check(&mut kont, &Lexeme::Null)?;
                complete_on(stack, &kont)
            }
            _ => Err(dead("null where non-null expected")),
        },

        // ----- container opens -----
        (Expect::Value { node, kont }, Lexeme::LBrace) => match node {
            Node::Object {
                fields,
                map,
                min_props,
                max_props,
            } => {
                stack.push(Expect::ObjKeyOrEnd {
                    ctx: ObjCtx::new(fields, map, min_props, max_props),
                    kont,
                    allow_close: true,
                });
                Ok(false)
            }
            // `Node::Any` opens an unconstrained object — every key
            // maps to `Any`.
            Node::Any => {
                stack.push(Expect::ObjKeyOrEnd {
                    ctx: ObjCtx::new(
                        Arc::new(Vec::new()),
                        Some(Arc::new(MapSpec {
                            patterns: Vec::new(),
                            additional: Some(Node::Any),
                        })),
                        0,
                        None,
                    ),
                    kont,
                    allow_close: true,
                });
                Ok(false)
            }
            _ => Err(dead("`{` where non-object expected")),
        },
        (Expect::Value { node, kont }, Lexeme::LBracket) => match node {
            Node::Array {
                elem,
                min_items,
                max_items,
                unique,
            } => {
                stack.push(Expect::ArrValue {
                    ctx: ArrCtx::new(elem, min_items, max_items, unique),
                    kont,
                    allow_close: true,
                });
                Ok(false)
            }
            Node::Tuple {
                elems,
                rest,
                min_items,
                max_items,
                unique,
            } => {
                stack.push(Expect::ArrValue {
                    ctx: ArrCtx::tuple(elems, rest, min_items, max_items, unique),
                    kont,
                    allow_close: true,
                });
                Ok(false)
            }
            // `Node::Any` opens an unconstrained `Any[]`.
            Node::Any => {
                stack.push(Expect::ArrValue {
                    ctx: ArrCtx::new(Arc::new(Node::Any), 0, None, false),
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
            if allow_close && ctx.required_done() && ctx.can_close() {
                complete_on(stack, &kont)
            } else if !allow_close {
                Err(dead("trailing comma in object"))
            } else if ctx.required_done() {
                Err(dead("object closed below minProperties"))
            } else {
                Err(dead("object closed with required fields missing"))
            }
        }
        (Expect::ObjKeyOrEnd { ctx, kont, .. }, Lexeme::Str(name)) => match ctx.value_ty(&name) {
            Some(_) if !ctx.used.contains(&name) => {
                stack.push(Expect::ObjColon { ctx, name, kont });
                Ok(false)
            }
            _ => Err(dead("key not permitted here (unknown or duplicate)")),
        },
        (Expect::ObjColon { ctx, name, kont }, Lexeme::Colon) => {
            let ty = ctx
                .value_ty(&name)
                .ok_or_else(|| dead("internal: colon for unknown key"))?;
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
            // dead end, so reject the comma here instead. An open map
            // always admits another key.
            if !ctx.admits_more_keys() {
                return Err(dead("comma after last field"));
            }
            if !ctx.can_take_more() {
                return Err(dead("comma at maxProperties"));
            }
            stack.push(Expect::ObjKeyOrEnd {
                ctx,
                kont,
                allow_close: false,
            });
            Ok(false)
        }
        (Expect::ObjNext { ctx, kont }, Lexeme::RBrace) => {
            if ctx.required_done() && ctx.can_close() {
                complete_on(stack, &kont)
            } else if ctx.required_done() {
                Err(dead("object closed below minProperties"))
            } else {
                Err(dead("object closed with required fields missing"))
            }
        }

        // ----- array internals -----
        (Expect::ArrNext { ctx, kont }, Lexeme::Comma) => {
            if !ctx.can_take_more() {
                return Err(dead("comma at maxItems"));
            }
            stack.push(Expect::ArrValue {
                ctx,
                kont,
                allow_close: false,
            });
            Ok(false)
        }
        (Expect::ArrNext { ctx, kont }, Lexeme::RBracket) => {
            if ctx.can_close() {
                complete_on(stack, &kont)
            } else {
                Err(dead("array closed below minItems"))
            }
        }

        // ----- union alternatives -----
        (Expect::Union { branches, kont }, lx) => {
            let mut survivors = Vec::with_capacity(branches.len());
            let mut completed = false;
            for mut b in branches {
                match feed_on_stack(&mut b, &lx, defs) {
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
        Kont::ArrElem { ctx, kont } => {
            let mut ctx = ctx.clone();
            ctx.count += 1;
            stack.push(Expect::ArrNext {
                ctx,
                kont: (**kont).clone(),
            });
            Ok(false)
        }
    }
}

/// Lexeme categories admitted by a single expect — extracted so union
/// branches (private expect stacks) can query their top the same way.
fn expect_allowed(e: &Expect, defs: &[Node]) -> Vec<Allowed> {
    match e {
        Expect::Value { node, .. } | Expect::ObjValue { ty: node, .. } => {
            value_allowed(resolve(defs, node), defs)
        }
        Expect::ObjKeyOrEnd {
            ctx, allow_close, ..
        } => {
            let mut out = vec![];
            if *allow_close && ctx.required_done() && ctx.can_close() {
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
            // An open map admits arbitrary key strings alongside the
            // remaining named fields — exact key acceptance happens at
            // `value_ty` on the completed string.
            if ctx
                .map
                .as_ref()
                .is_some_and(|m| m.additional.is_some() || !m.patterns.is_empty())
            {
                out.push(Allowed::AnyString);
            }
            out
        }
        Expect::ObjColon { .. } => vec![Allowed::Punct(":")],
        Expect::ObjNext { ctx, .. } => {
            let mut out = vec![];
            if ctx.can_take_more() && ctx.admits_more_keys() {
                out.push(Allowed::Punct(","));
            }
            if ctx.required_done() && ctx.can_close() {
                out.push(Allowed::Punct("}"));
            }
            out
        }
        Expect::ArrValue {
            ctx, allow_close, ..
        } => {
            let mut out = vec![];
            if *allow_close && ctx.can_close() {
                out.push(Allowed::Punct("]"));
            }
            let mut vals = match ctx.elem_at(ctx.count) {
                Some(e) => value_allowed(resolve(defs, e), defs),
                None => vec![],
            };
            if ctx.unique {
                for a in vals.iter_mut() {
                    filter_used_candidates(a, &ctx.used);
                }
            }
            out.extend(vals);
            out
        }
        Expect::ArrNext { ctx, .. } => {
            let mut out = vec![];
            if ctx.can_take_more() {
                out.push(Allowed::Punct(","));
            }
            if ctx.can_close() {
                out.push(Allowed::Punct("]"));
            }
            out
        }
        Expect::Union { branches, .. } => {
            let mut out = vec![];
            for b in branches {
                if let Some(top) = b.last() {
                    merge_allowed(&mut out, expect_allowed(top, defs));
                }
            }
            out
        }
    }
}

/// Follow a `Node::Ref` chain through the defs arena. Pure-ref cycles
/// (`{"$ref":"#"}` as a def body) can't resolve to a concrete kind —
/// returned unresolved after `defs.len()` hops; downstream treats a
/// bare `Ref` as admitting nothing, which is the honest dead end.
fn resolve<'a>(defs: &'a [Node], mut n: &'a Node) -> &'a Node {
    let mut hops = 0usize;
    while let Node::Ref { id, .. } = n {
        let Some(body) = defs.get(*id as usize) else {
            return n;
        };
        n = body;
        hops += 1;
        if hops > defs.len() {
            return n;
        }
    }
    n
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
fn expect_admits_string_prefix(e: &Expect, decoded: &[u8], defs: &[Node]) -> bool {
    match e {
        Expect::Value { node, .. } | Expect::ObjValue { ty: node, .. } => {
            node_admits_string_prefix(resolve(defs, node), decoded, defs)
        }
        Expect::ArrValue { ctx, .. } => match ctx.elem_at(ctx.count) {
            Some(e) => node_admits_string_prefix(resolve(defs, e), decoded, defs),
            None => false,
        },
        Expect::ObjKeyOrEnd { ctx, .. } => ctx.admits_key_prefix(decoded),
        Expect::Union { branches, .. } => branches.iter().any(|b| {
            b.last()
                .is_some_and(|t| expect_admits_string_prefix(t, decoded, defs))
        }),
        _ => false,
    }
}

/// Decoded-char code point ranges a pending `\uXXXX` interval can
/// still produce, for DFA-based checks (string patterns, pattern-routed
/// keys) where candidates can't be enumerated. BMP chars map through
/// directly; a HIGH-surrogate interval maps to the supplementary range
/// its pair could decode to; lone LOW surrogates decode to no real
/// char — dead. With a committed high surrogate the interval bounds
/// the pair's low half (clamped to `0xDC00..=0xDFFF`).
fn escape_cp_ranges(lo: u32, hi: u32, committed_high: Option<u32>) -> Vec<(u32, u32)> {
    if let Some(h) = committed_high {
        let l = lo.max(0xDC00);
        let r = hi.min(0xDFFF);
        return if l <= r {
            let base = 0x10000 + ((h - 0xD800) << 10);
            vec![(base + (l - 0xDC00), base + (r - 0xDC00))]
        } else {
            Vec::new()
        };
    }
    let mut v = Vec::new();
    if lo <= hi.min(0xD7FF) {
        v.push((lo, hi.min(0xD7FF)));
    }
    let sh_lo = lo.max(0xD800);
    let sh_hi = hi.min(0xDBFF);
    if sh_lo <= sh_hi {
        v.push((
            0x10000 + ((sh_lo - 0xD800) << 10),
            0x10000 + ((sh_hi - 0xD800) << 10) + 0x3FF,
        ));
    }
    let bmp2_lo = lo.max(0xE000);
    if bmp2_lo <= hi {
        v.push((bmp2_lo, hi));
    }
    v
}

/// Is the next char of `name` past `decoded` reachable by a `\uXXXX`
/// escape producing a code point in `[lo, hi]`? Supplementary chars
/// (`cp ≥ 0x10000`) arrive as surrogate pairs: the FIRST escape must
/// encode the high half. `committed_high` is `Some(h)` when a complete
/// high-surrogate escape `h` already sits in the buffer — the char must
/// then be supplementary with `high(cp) == h` and the interval bounds
/// its LOW half instead.
fn next_char_in_range(
    name: &[u8],
    decoded: &[u8],
    lo: u32,
    hi: u32,
    committed_high: Option<u32>,
) -> bool {
    if !name.starts_with(decoded) || name.len() <= decoded.len() {
        return false;
    }
    let Some(c) = std::str::from_utf8(&name[decoded.len()..])
        .ok()
        .and_then(|s| s.chars().next())
    else {
        return false;
    };
    let cp = c as u32;
    if let Some(h) = committed_high {
        return cp >= 0x10000
            && 0xD800 + ((cp - 0x10000) >> 10) == h
            && (lo..=hi).contains(&(0xDC00 + ((cp - 0x10000) & 0x3FF)));
    }
    if cp < 0x10000 {
        return lo <= cp && cp <= hi;
    }
    let high = 0xD800 + ((cp - 0x10000) >> 10);
    lo <= high && high <= hi
}

/// `\u`-escape-interval admissibility for a single expect — mirrors
/// `expect_admits_string_prefix`; union recursion goes through tops.
fn expect_admits_string_prefix_cp(
    e: &Expect,
    decoded: &[u8],
    lo: u32,
    hi: u32,
    committed_high: Option<u32>,
    defs: &[Node],
) -> bool {
    match e {
        Expect::Value { node, .. } | Expect::ObjValue { ty: node, .. } => {
            node_admits_string_prefix_cp(resolve(defs, node), decoded, lo, hi, committed_high, defs)
        }
        Expect::ArrValue { ctx, .. } => match ctx.elem_at(ctx.count) {
            Some(e) => node_admits_string_prefix_cp(
                resolve(defs, e),
                decoded,
                lo,
                hi,
                committed_high,
                defs,
            ),
            None => false,
        },
        Expect::ObjKeyOrEnd { ctx, .. } => {
            ctx.admits_key_prefix_cp(decoded, lo, hi, committed_high)
        }
        Expect::Union { branches, .. } => branches.iter().any(|b| {
            b.last().is_some_and(|t| {
                expect_admits_string_prefix_cp(t, decoded, lo, hi, committed_high, defs)
            })
        }),
        _ => false,
    }
}

/// `\u`-escape-interval admissibility for a schema node. Free strings
/// admit any char within `maxLength`; enums need a reachable candidate
/// char; patterns keep the documented over-approx stance.
fn node_admits_string_prefix_cp(
    n: &Node,
    decoded: &[u8],
    lo: u32,
    hi: u32,
    committed_high: Option<u32>,
    defs: &[Node],
) -> bool {
    match n {
        Node::Ref { id, .. } => defs
            .get(*id as usize)
            .is_some_and(|b| node_admits_string_prefix_cp(b, decoded, lo, hi, committed_high, defs)),
        Node::String {
            max_len, pattern, ..
        } => {
            max_len.is_none_or(|m| {
                let n = std::str::from_utf8(decoded)
                    .map(|t| t.chars().count())
                    .unwrap_or(decoded.len()) as u32;
                n < m
            }) && pattern.as_ref().is_none_or(|p| {
                escape_cp_ranges(lo, hi, committed_high)
                    .iter()
                    .any(|&(a, b)| p.prefix_cps_viable(decoded, a, b))
            })
        }
        Node::Enum(values) => values.iter().any(|v| {
            matches!(v, EnumValue::Str(s) if next_char_in_range(s.as_bytes(), decoded, lo, hi, committed_high))
        }),
        Node::Union(alts) => alts
            .iter()
            .any(|a| node_admits_string_prefix_cp(a, decoded, lo, hi, committed_high, defs)),
        Node::Any => true,
        _ => false,
    }
}

/// Borrow-based int-prefix admissibility for a single expect.
fn expect_admits_int_prefix(e: &Expect, text: &str, defs: &[Node]) -> bool {
    match e {
        Expect::Value { node, .. } | Expect::ObjValue { ty: node, .. } => {
            node_admits_num_prefix(resolve(defs, node), text, defs)
        }
        Expect::ArrValue { ctx, .. } => match ctx.elem_at(ctx.count) {
            Some(e) => node_admits_num_prefix(resolve(defs, e), text, defs),
            None => false,
        },
        Expect::Union { branches, .. } => branches.iter().any(|b| {
            b.last()
                .is_some_and(|t| expect_admits_int_prefix(t, text, defs))
        }),
        _ => false,
    }
}

/// Pending-number viability. The lexer guarantees `text` is a
/// JSON-shaped number prefix (`-?[0-9]*([.][0-9]*)?([eE][+-]?[0-9]*)?`
/// possibly truncated); `Node::Number` admits any such shape,
/// `Node::Integer` only shapes still completable as integers.
fn node_admits_num_prefix(node: &Node, text: &str, defs: &[Node]) -> bool {
    match node {
        Node::Ref { id, .. } => defs
            .get(*id as usize)
            .is_some_and(|b| node_admits_num_prefix(b, text, defs)),
        Node::Number { bounds } => num_prefix_in_bounds(text, bounds, false),
        // Float syntax has begun (`.`/`e` present) — no integer
        // completion exists.
        Node::Integer { bounds } => {
            !text.contains(['.', 'e', 'E']) && num_prefix_in_bounds(text, bounds, true)
        }
        Node::Enum(values) => {
            // `-0` lexes to Int(0): normalize before prefix comparison.
            let cmp = if text == "-0" { "0" } else { text };
            values.iter().any(|v| match v {
                EnumValue::Int(i) => i.to_string().starts_with(cmp),
                EnumValue::Float(r) => r.starts_with(cmp),
                _ => false,
            })
        }
        Node::Union(alts) => alts.iter().any(|a| node_admits_num_prefix(a, text, defs)),
        Node::Any => true,
        _ => false,
    }
}

fn expect_admits_lit_prefix(e: &Expect, text: &str, defs: &[Node]) -> bool {
    match e {
        Expect::Value { node, .. } => node_admits_lit_prefix(resolve(defs, node), text, defs),
        Expect::ObjValue { ty, .. } => node_admits_lit_prefix(resolve(defs, ty), text, defs),
        Expect::ArrValue { ctx, .. } => match ctx.elem_at(ctx.count) {
            Some(e) => node_admits_lit_prefix(resolve(defs, e), text, defs),
            None => false,
        },
        Expect::Union { branches, .. } => branches.iter().any(|b| {
            b.last()
                .is_some_and(|e| expect_admits_lit_prefix(e, text, defs))
        }),
        _ => false,
    }
}

fn node_admits_lit_prefix(node: &Node, text: &str, defs: &[Node]) -> bool {
    match node {
        Node::Ref { id, .. } => defs
            .get(*id as usize)
            .is_some_and(|b| node_admits_lit_prefix(b, text, defs)),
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
        Node::Union(alts) => alts.iter().any(|a| node_admits_lit_prefix(a, text, defs)),
        Node::Any => true,
        _ => false,
    }
}

// ----- state fingerprinting (mask cache keys) -----

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

fn hash_node(h: &mut DefaultHasher, n: &Node) {
    match n {
        Node::Object {
            fields,
            map,
            min_props,
            max_props,
        } => {
            0u8.hash(h);
            min_props.hash(h);
            max_props.hash(h);
            fields.len().hash(h);
            for f in fields.iter() {
                f.name.hash(h);
                f.required.hash(h);
                hash_node(h, &f.ty);
            }
            match map {
                None => 0u8.hash(h),
                Some(m) => {
                    1u8.hash(h);
                    m.patterns.len().hash(h);
                    for (p, ty) in m.patterns.iter() {
                        p.source().hash(h);
                        hash_node(h, ty);
                    }
                    match &m.additional {
                        None => 0u8.hash(h),
                        Some(a) => {
                            1u8.hash(h);
                            hash_node(h, a);
                        }
                    }
                }
            }
        }
        Node::Array {
            elem,
            min_items,
            max_items,
            unique,
        } => {
            1u8.hash(h);
            hash_node(h, elem);
            min_items.hash(h);
            max_items.hash(h);
            unique.hash(h);
        }
        Node::Tuple {
            elems,
            rest,
            min_items,
            max_items,
            unique,
        } => {
            9u8.hash(h);
            elems.len().hash(h);
            for e in elems {
                hash_node(h, e);
            }
            match rest {
                Some(r) => {
                    1u8.hash(h);
                    hash_node(h, r);
                }
                None => 0u8.hash(h),
            }
            min_items.hash(h);
            max_items.hash(h);
            unique.hash(h);
        }
        Node::String {
            min_len,
            max_len,
            pattern,
        } => {
            2u8.hash(h);
            min_len.hash(h);
            max_len.hash(h);
            pattern.as_ref().map(|p| p.source()).unwrap_or("").hash(h);
        }
        Node::Integer { bounds } => {
            3u8.hash(h);
            hash_bounds(h, bounds);
        }
        Node::Number { bounds } => {
            6u8.hash(h);
            hash_bounds(h, bounds);
        }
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
        // Arena id only — hashing the resolved body would recurse
        // forever on cyclic defs; ids are stable within an artifact.
        Node::Ref { id, .. } => {
            9u8.hash(h);
            id.hash(h);
        }
        Node::Any => 10u8.hash(h),
    }
}

fn hash_bounds(h: &mut DefaultHasher, b: &NumBounds) {
    b.min.map(f64::to_bits).hash(h);
    b.min_excl.hash(h);
    b.max.map(f64::to_bits).hash(h);
    b.max_excl.hash(h);
    b.multiple_of.map(f64::to_bits).hash(h);
}

fn hash_arr_ctx(h: &mut DefaultHasher, ctx: &ArrCtx) {
    ctx.elems.len().hash(h);
    for e in &ctx.elems {
        hash_node(h, e);
    }
    match &ctx.rest {
        Some(r) => {
            h.write_u8(1);
            hash_node(h, r);
        }
        None => h.write_u8(0),
    }
    ctx.count.hash(h);
    ctx.min_items.hash(h);
    ctx.max_items.hash(h);
    ctx.unique.hash(h);
    let mut keys: Vec<&String> = ctx.used.iter().collect();
    keys.sort();
    keys.hash(h);
}

fn hash_ctx(h: &mut DefaultHasher, ctx: &ObjCtx) {
    ctx.min_props.hash(h);
    ctx.max_props.hash(h);
    ctx.fields.len().hash(h);
    for f in ctx.fields.iter() {
        f.name.hash(h);
        f.required.hash(h);
        hash_node(h, &f.ty);
    }
    match &ctx.map {
        None => 0u8.hash(h),
        Some(m) => {
            1u8.hash(h);
            m.patterns.len().hash(h);
            for (p, ty) in m.patterns.iter() {
                p.source().hash(h);
                hash_node(h, ty);
            }
            match &m.additional {
                None => 0u8.hash(h),
                Some(a) => {
                    1u8.hash(h);
                    hash_node(h, a);
                }
            }
        }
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
        Kont::ArrElem { ctx, kont } => {
            2u8.hash(h);
            hash_arr_ctx(h, ctx);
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
            ctx,
            kont,
            allow_close,
        } => {
            5u8.hash(h);
            hash_arr_ctx(h, ctx);
            hash_kont(h, kont);
            allow_close.hash(h);
        }
        Expect::ArrNext { ctx, kont } => {
            6u8.hash(h);
            hash_arr_ctx(h, ctx);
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

fn node_admits_string_prefix(n: &Node, decoded: &[u8], defs: &[Node]) -> bool {
    match n {
        Node::Ref { id, .. } => defs
            .get(*id as usize)
            .is_some_and(|b| node_admits_string_prefix(b, decoded, defs)),
        Node::String {
            max_len, pattern, ..
        } => {
            max_len.is_none_or(|m| {
                let n = std::str::from_utf8(decoded)
                    .map(|t| t.chars().count())
                    .unwrap_or(decoded.len()) as u32;
                n <= m
            }) && pattern.as_ref().is_none_or(|p| p.prefix_viable(decoded))
        }
        Node::Enum(values) => values
            .iter()
            .any(|v| matches!(v, EnumValue::Str(s) if s.as_bytes().starts_with(decoded))),
        Node::Union(alts) => alts
            .iter()
            .any(|a| node_admits_string_prefix(a, decoded, defs)),
        Node::Any => true,
        _ => false,
    }
}

fn value_allowed(node: &Node, defs: &[Node]) -> Vec<Allowed> {
    match node {
        Node::Ref { id, .. } => defs
            .get(*id as usize)
            .map(|b| value_allowed(b, defs))
            .unwrap_or_default(),
        Node::Object { .. } => vec![Allowed::Punct("{")],
        Node::Array { .. } | Node::Tuple { .. } => vec![Allowed::Punct("[")],
        Node::String { .. } => vec![Allowed::AnyString],
        Node::Integer { .. } => vec![Allowed::AnyInt],
        Node::Number { .. } => vec![Allowed::AnyNum],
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
                merge_allowed(&mut out, value_allowed(a, defs));
            }
            out
        }
        Node::Any => vec![
            Allowed::Punct("{"),
            Allowed::Punct("["),
            Allowed::AnyString,
            Allowed::AnyNum,
            Allowed::Lits(vec!["true", "false", "null"]),
        ],
    }
}

/// Is there a numeric completion of the pending text within `bounds`?
/// Achievable-range analysis on the decimal prefix: a positive prefix
/// `P` completes to values in `[P, +∞)` (more digits, `.`, `e`), a
/// negative prefix `-P` to `(-∞, -P]`; incomplete prefixes (`-`, `1e`,
/// `1e-`, `1.`) get the optimistic half-line toward their sign. A
/// prefix that already parses to a value inside the range is viable;
/// one whose achievable interval misses the range is dead.
fn num_prefix_in_bounds(text: &str, bounds: &NumBounds, _int_only: bool) -> bool {
    if !bounds.any() {
        return true;
    }
    let neg = text.starts_with('-');
    // The minimum (positive) / maximum (negative) achievable value:
    // the prefix parsed as a number, or the sign's limit when the
    // text is still mid-shape.
    let pivot = text.parse::<f64>().unwrap_or(0.0);
    let (ach_min, ach_max) = if neg {
        (f64::NEG_INFINITY, pivot.min(0.0))
    } else {
        (pivot.max(0.0), f64::INFINITY)
    };
    let lo = bounds.min.unwrap_or(f64::NEG_INFINITY);
    let hi = bounds.max.unwrap_or(f64::INFINITY);
    // Intervals intersect ⇒ some completion can land in bounds.
    ach_min <= hi && ach_max >= lo
}

/// Drop already-used scalar candidates from an `Allowed` set —
/// the uniqueItems pre-filter for enum-typed elements. `AnyString`/
/// `AnyInt`/`AnyNum` can't be filtered at this granularity (over-admit;
/// the feed-time check still rejects the duplicate).
fn filter_used_candidates(a: &mut Allowed, used: &HashSet<String>) {
    match a {
        Allowed::Strings(v) => v.retain(|s| !used.contains(&format!("s:{s}"))),
        Allowed::Ints(v) => v.retain(|i| !used.contains(&format!("n:{}", (*i as f64).to_bits()))),
        Allowed::Floats(v) => v.retain(|r| {
            r.parse::<f64>()
                .ok()
                .is_none_or(|v| !used.contains(&format!("n:{}", v.to_bits())))
        }),
        Allowed::Lits(v) => v.retain(|l| {
            let key = match *l {
                "true" => "b:true",
                "false" => "b:false",
                _ => "x:",
            };
            !used.contains(key)
        }),
        _ => {}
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
