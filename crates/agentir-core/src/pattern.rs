//! `pattern` keyword support — JSON Schema patterns are ECMA-262
//! regular expressions applied *unanchored* (the string matches when
//! the pattern matches anywhere inside it).
//!
//! The source is compiled once into a byte-level dense DFA wrapped for
//! substring semantics (`.*P.*` under DOTALL — `.` covers newlines, so
//! the automaton accepts iff the input *contains* a match). One build
//! serves both checks the machine needs:
//!
//! - **feed-time exact** — a complete `Lexeme::Str` runs the DFA to
//!   its end state; `is_match_state(end)` is the verdict.
//! - **mask-time prefix viability** — a pending string's decoded
//!   prefix runs the DFA; viability is "some suffix can still reach an
//!   accept state". `reach_accept` answers that per state — computed
//!   once at build over the *reachable* subautomaton (forward BFS, the
//!   public trait exposes no state iteration), so the per-token hot
//!   path is a hash probe, not a search.
//!
//! Syntax limits come from `regex-automata` (Rust regex syntax):
//! lookarounds and backreferences fail at compile — schemas using them
//! reject at parse, honestly.

use regex_automata::dfa::{dense, Automaton};
use regex_automata::util::primitives::StateID;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// A compiled `pattern` — the unanchored substring automaton plus the
/// set of states that can still reach an accept state.
#[derive(Debug, Clone)]
pub struct PatternDfa {
    /// Original pattern source — artifact wire representation and
    /// canonical-hash identity (the compiled form is derivable).
    source: Arc<str>,
    /// `.*PATTERN.*` substring automaton (DOTALL `.`).
    dfa: Arc<dense::DFA<Vec<u32>>>,
    /// Start state for byte-driven runs.
    start: StateID,
    /// States from which some continuation can reach a match state.
    /// A prefix whose run lands outside this set can never complete a
    /// match — the token is unviable.
    reach_accept: Arc<HashSet<StateID>>,
}

/// `dense::BuildError` displays only "error building NFA" — the real
/// reason (look-around, backref, unclosed class) lives in the source chain.
fn err_chain(e: &dense::BuildError) -> String {
    let mut msg = e.to_string();
    let mut src = std::error::Error::source(e);
    while let Some(s) = src {
        msg.push_str(": ");
        msg.push_str(&s.to_string());
        src = std::error::Error::source(s);
    }
    msg
}

impl PartialEq for PatternDfa {
    fn eq(&self, other: &Self) -> bool {
        self.source == other.source
    }
}
impl Eq for PatternDfa {}

impl PatternDfa {
    /// Compile `source` into the unanchored substring DFA. `source` is
    /// Rust-regex syntax — lookarounds/backrefs/unsupported constructs
    /// surface here as `Err(reason)`.
    pub fn compile(source: &str) -> Result<Self, String> {
        let wrapped = format!("(?s:.)*(?:{source})(?s:.)*");
        let dfa = dense::Builder::new()
            .build(&wrapped)
            .map_err(|e| format!("pattern `{source}`: {}", err_chain(&e)))?;
        let dfa = Arc::new(dfa);
        // `^` anchors are position-0 semantics: the forward start state
        // for an input that begins now (no look-behind bytes).
        let start = dfa
            .start_state_forward(&regex_automata::Input::new(""))
            .map_err(|e| format!("pattern `{source}`: {e}"))?;
        let reach_accept = Arc::new(Self::compute_reach(&dfa, start));
        Ok(Self {
            source: source.into(),
            dfa,
            start,
            reach_accept,
        })
    }

    /// Does the complete decoded string contain a match?
    /// The EOI transition resolves `$`/`\Z`/`\b` at end-of-input —
    /// raw `is_match_state` after the last byte misses them.
    pub fn matches(&self, s: &str) -> bool {
        self.dfa
            .is_match_state(self.dfa.next_eoi_state(self.state_after(s.as_bytes())))
    }

    /// Could this decoded prefix be extended into a matching string?
    /// (∃ suffix — the mask's over-approximate "still alive" test; the
    /// feed-time check stays exact.)
    pub fn prefix_viable(&self, prefix: &[u8]) -> bool {
        self.reach_accept.contains(&self.state_after(prefix))
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    /// Can `state` still reach accept? (canonical-cursor companion to
    /// `prefix_viable`, which composes `state_after` + this.)
    pub(crate) fn state_viable(&self, state: StateID) -> bool {
        self.reach_accept.contains(&state)
    }

    /// Could one key match BOTH patterns? (`patternProperties` applies
    /// every matching schema — an overlap would require value-level
    /// conjunction the IR can't express, so the parser rejects it.
    /// Product-DFA reachability: BFS over (s1, s2) byte-step pairs,
    /// overlap iff a pair is reached where both EOI states match.)
    pub fn intersects(&self, other: &PatternDfa) -> bool {
        let mut seen: HashSet<(usize, usize)> = HashSet::new();
        let mut work = vec![(self.start, other.start)];
        seen.insert((self.start.as_usize(), other.start.as_usize()));
        while let Some((a, b)) = work.pop() {
            if self.dfa.is_match_state(self.dfa.next_eoi_state(a))
                && other.dfa.is_match_state(other.dfa.next_eoi_state(b))
            {
                return true;
            }
            for byte in 0..=255u8 {
                let pair = (self.dfa.next_state(a, byte), other.dfa.next_state(b, byte));
                if seen.insert((pair.0.as_usize(), pair.1.as_usize())) {
                    work.push(pair);
                }
            }
        }
        false
    }

    /// DFA state after consuming `bytes` — exposed for the canonical
    /// fingerprint (same state ⇒ same completion set ⇒ same mask).
    pub(crate) fn state_after(&self, bytes: &[u8]) -> StateID {
        let mut s = self.start;
        for &b in bytes {
            s = self.dfa.next_state(s, b);
        }
        s
    }

    /// Reachability-to-accept over the reachable subautomaton.
    /// 1. Forward BFS from `start` over all 256 byte transitions —
    ///    enumerates reachable states and reverse edges in one pass.
    /// 2. Worklist backwards from every reachable match state.
    ///
    /// One-time O(states × alphabet) at compile.
    fn compute_reach(dfa: &dense::DFA<Vec<u32>>, start: StateID) -> HashSet<StateID> {
        let mut seen: HashSet<StateID> = HashSet::new();
        let mut rev: HashMap<StateID, Vec<StateID>> = HashMap::new();
        let mut work = vec![start];
        seen.insert(start);
        while let Some(s) = work.pop() {
            for b in 0..=255u8 {
                let t = dfa.next_state(s, b);
                rev.entry(t).or_default().push(s);
                if seen.insert(t) {
                    work.push(t);
                }
            }
        }
        // Terminal states = states whose EOI transition is a match —
        // `$`/`\Z`/`\b` only resolve on that edge, so seeding from raw
        // match flags would miss anchor-suffixed patterns entirely.
        let mut reach: HashSet<StateID> = HashSet::new();
        let mut work: Vec<StateID> = seen
            .iter()
            .copied()
            .filter(|&s| dfa.is_match_state(dfa.next_eoi_state(s)))
            .collect();
        reach.extend(work.iter().copied());
        while let Some(s) = work.pop() {
            if let Some(preds) = rev.get(&s) {
                for &p in preds {
                    if reach.insert(p) {
                        work.push(p);
                    }
                }
            }
        }
        reach
    }
}
