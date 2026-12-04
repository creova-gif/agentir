//! Per-tokenizer mask compilation.
//!
//! Lowers the lexeme-level [`Machine`] onto BPE token ids: for each vocab
//! entry, simulate feeding its decoded text through a cloned
//! (lexer, machine) pair. A token is allowed iff the simulation neither
//! errors nor ends in an unviable partial lexeme.
//!
//! Correctness note: scalar contents (string bodies, digits) are *not*
//! prefix-checked against enum/field candidates — a token that opens a
//! string in an admissible position is allowed, and membership is
//! enforced when the closing-quote lexeme completes. This is conservative:
//! the mask may allow tokens that later dead-end, but never allows a
//! token that produces an invalid *completed* lexeme. Dead-end states
//! surface as an empty mask, per plan §16.
//!
//! Masks are cached by a fingerprint of (machine stack, lexer pending
//! state); each unique decode position pays one O(vocab) simulation pass.

use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use crate::error::DecodeError;
use crate::ir::Node;
use crate::lexer::{Lexer, Pending};
use crate::machine::{Allowed, Machine};

/// Tokenizer vocabulary view: id → decoded text. `None` = token that can
/// never appear in output (special/control tokens, undecodable ids).
pub trait Vocab {
    fn len(&self) -> usize;
    /// Decoded text of token `id`, or `None` if it must always be masked.
    fn text(&self, id: usize) -> Option<&str>;
    /// Provided for clippy::len_without_is_empty.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Bitmask over vocab ids. Bit `i` set = token `i` may be sampled.
#[derive(Debug, Clone)]
pub struct Mask {
    words: Vec<u64>,
    len: usize,
}

impl Mask {
    pub fn allowed(&self, id: usize) -> bool {
        id < self.len && (self.words[id / 64] >> (id % 64)) & 1 == 1
    }

    /// Any token allowed at all.
    pub fn any(&self) -> bool {
        self.words.iter().any(|w| *w != 0)
    }

    pub fn iter_allowed(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.len).filter(|&i| self.allowed(i))
    }
}

/// Decode-loop-facing mask provider. Owns the machine + lexer cursor;
/// `feed_text` advances it with sampled token text.
pub struct MaskProvider<'a> {
    vocab: &'a dyn Vocab,
    machine: Machine,
    lexer: Lexer,
    cache: HashMap<u64, Mask>,
}

impl<'a> MaskProvider<'a> {
    /// `root` is the grammar IR node (from `compile_schema`/`lower`).
    pub fn new(root: &Node, vocab: &'a dyn Vocab) -> Self {
        Self {
            vocab,
            machine: Machine::new(root),
            lexer: Lexer::new(),
            cache: HashMap::new(),
        }
    }

    /// The document is complete and no partial lexeme is pending — the
    /// caller should emit EOS rather than consult `mask()`.
    pub fn is_complete(&self) -> bool {
        self.machine.is_complete() && self.lexer.pending() == Pending::None
    }

    /// Advance the cursor over generated text (one sampled token's
    /// decoded text, or any byte span).
    pub fn feed_text(&mut self, text: &str) -> Result<(), DecodeError> {
        let lexemes = self.lexer.feed(text.as_bytes())?;
        for lx in &lexemes {
            self.machine.feed(lx)?;
        }
        Ok(())
    }

    /// Allowed-token mask at the current position (cached per state).
    pub fn mask(&mut self) -> &Mask {
        let key = self.state_key();
        if !self.cache.contains_key(&key) {
            let m = compute_mask(self.vocab, &self.machine, &self.lexer);
            self.cache.insert(key, m);
        }
        &self.cache[&key]
    }

    fn state_key(&self) -> u64 {
        let mut h = DefaultHasher::new();
        self.machine.fingerprint().hash(&mut h);
        self.lexer.fingerprint().hash(&mut h);
        h.finish()
    }
}

fn compute_mask(vocab: &dyn Vocab, machine: &Machine, lexer: &Lexer) -> Mask {
    let len = vocab.len();
    let mut words = vec![0u64; len.div_ceil(64)];
    if machine.is_complete() && lexer.pending() == Pending::None {
        return Mask { words, len };
    }
    for id in 0..len {
        let Some(text) = vocab.text(id) else {
            continue;
        };
        if simulate(machine, lexer, text) {
            words[id / 64] |= 1 << (id % 64);
        }
    }
    Mask { words, len }
}

/// Would feeding `text` keep the document viable?
fn simulate(machine: &Machine, lexer: &Lexer, text: &str) -> bool {
    let mut lx = lexer.clone();
    let mut m = machine.clone();
    let lexemes = match lx.feed(text.as_bytes()) {
        Ok(l) => l,
        Err(_) => return false,
    };
    for l in &lexemes {
        if m.feed(l).is_err() {
            return false;
        }
    }
    pending_ok(&m, &lx)
}

/// Is the buffered partial lexeme compatible with what the machine
/// currently admits?
fn pending_ok(m: &Machine, lx: &Lexer) -> bool {
    match lx.pending() {
        Pending::None => true,
        Pending::Str => string_admissible(&m.allowed()),
        Pending::Int(text) => int_admissible(&m.allowed(), &text),
    }
}

fn string_admissible(allowed: &[Allowed]) -> bool {
    allowed.iter().any(|a| match a {
        Allowed::AnyString => true,
        Allowed::Strings(v) => !v.is_empty(),
        _ => false,
    })
}

fn int_admissible(allowed: &[Allowed], text: &str) -> bool {
    let mut any_int = false;
    let mut cands: Vec<i64> = Vec::new();
    for a in allowed {
        match a {
            Allowed::AnyInt => any_int = true,
            Allowed::Ints(v) => cands.extend(v.iter().copied()),
            _ => {}
        }
    }
    if !any_int && cands.is_empty() {
        return false;
    }
    if any_int {
        // Lexer guarantees `-?[0-9]*`; digit count is bounded at 19.
        return true;
    }
    // `-0` lexes to Int(0): normalize before prefix comparison.
    let cmp = if text == "-0" { "0" } else { text };
    cands.iter().any(|c| c.to_string().starts_with(cmp))
}
