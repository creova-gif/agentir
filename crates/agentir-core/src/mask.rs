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

use std::collections::HashMap;
use std::sync::Arc;

use crate::error::DecodeError;
use crate::ir::Node;
use crate::lexer::{Lexer, Pending};
use crate::machine::Machine;

/// Tokenizer vocabulary view: id → decoded text. `None` = token that can
/// never appear in output (special/control tokens, undecodable ids).
/// `Send + Sync` so compiled sessions can cross threads (PyO3, runtimes).
pub trait Vocab: Send + Sync {
    fn len(&self) -> usize;
    /// Decoded text of token `id`, or `None` if it must always be masked.
    fn text(&self, id: usize) -> Option<&str>;
    /// Decode a token-id sequence to text. The default concatenates
    /// per-token texts, which is wrong when BPE merges span token
    /// boundaries (e.g. a space absorbed into a merge) — tokenizers
    /// with joint decoding should override this.
    fn decode(&self, ids: &[u32]) -> String {
        ids.iter().filter_map(|&i| self.text(i as usize)).collect()
    }
    /// Provided for clippy::len_without_is_empty.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Shared references are vocabs too — lets callers pass `&'static V`
/// into APIs that box the vocab (`MaskProvider`, `Artifact::provider`).
impl<V: Vocab + ?Sized> Vocab for &V {
    fn len(&self) -> usize {
        (**self).len()
    }
    fn text(&self, id: usize) -> Option<&str> {
        (**self).text(id)
    }
    fn decode(&self, ids: &[u32]) -> String {
        (**self).decode(ids)
    }
}

/// Bitmask over vocab ids. Bit `i` set = token `i` may be sampled.
#[derive(Debug, Clone)]
pub struct Mask {
    words: Vec<u64>,
    len: usize,
}

impl Mask {
    /// Vocab size this mask covers.
    pub fn len(&self) -> usize {
        self.len
    }

    /// No tokens allowed (dead-end or complete document).
    pub fn is_empty(&self) -> bool {
        !self.any()
    }

    pub fn allowed(&self, id: usize) -> bool {
        id < self.len && (self.words[id / 64] >> (id % 64)) & 1 == 1
    }

    /// Any token allowed at all.
    pub fn any(&self) -> bool {
        self.words.iter().any(|w| *w != 0)
    }

    /// Raw little-endian bitset bytes (v1 mask-table encoding).
    pub fn as_bytes(&self) -> Vec<u8> {
        self.words.iter().flat_map(|w| w.to_le_bytes()).collect()
    }

    /// Reconstruct from [`Mask::as_bytes`] output.
    pub fn from_bytes(bytes: &[u8], len: usize) -> Option<Self> {
        if bytes.len() != len.div_ceil(64) * 8 {
            return None;
        }
        let mut words = Vec::with_capacity(len.div_ceil(64));
        for chunk in bytes.as_chunks::<8>().0 {
            words.push(u64::from_le_bytes(*chunk));
        }
        Some(Self { words, len })
    }

    pub fn iter_allowed(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.len).filter(|&i| self.allowed(i))
    }
}

/// Decode-loop-facing mask provider. Owns the vocab, machine, and lexer
/// cursor; `feed_text`/`feed_ids` advance it with generated output.
pub struct MaskProvider {
    vocab: Box<dyn Vocab>,
    machine: Machine,
    lexer: Lexer,
    cache: HashMap<u64, Mask>,
    /// Precomputed masks keyed by canonical state key (mask-table
    /// lookup path). `Arc` shares the heavily-duplicated masks —
    /// `table_index` dedups, so a 971-entry table may hold ~38
    /// distinct bitsets. Misses fall through to `compute_mask`.
    table: HashMap<u64, Arc<Mask>>,
    /// Observability counters: table lookups that hit, and live
    /// `compute_mask` calls (cache misses). Cache hits count as neither.
    table_hits: u64,
    live_computes: u64,
}

impl MaskProvider {
    /// `root` is the grammar IR node (from `compile_schema`/`lower`).
    pub fn new(root: &Node, vocab: impl Vocab + 'static) -> Self {
        Self::with_defs(root, std::sync::Arc::new(Vec::new()), vocab)
    }

    /// Provider over a `$ref` document — `defs` is the arena
    /// `Node::Ref { id }` resolves through.
    pub fn with_defs(
        root: &Node,
        defs: std::sync::Arc<Vec<Node>>,
        vocab: impl Vocab + 'static,
    ) -> Self {
        Self {
            vocab: Box::new(vocab),
            machine: Machine::with_defs(root, defs),
            lexer: Lexer::new(),
            cache: HashMap::new(),
            table: HashMap::new(),
            table_hits: 0,
            live_computes: 0,
        }
    }

    /// Provider with a precomputed mask table (from a `.air` artifact).
    /// Table entries are consulted by canonical state key before the
    /// live computation path — same masks, O(1) instead of O(vocab).
    /// Pass `table_index(&table)` — it dedups identical masks into
    /// shared `Arc`s.
    pub fn with_table(
        root: &Node,
        defs: std::sync::Arc<Vec<Node>>,
        vocab: impl Vocab + 'static,
        table: HashMap<u64, Arc<Mask>>,
    ) -> Self {
        let mut p = Self::with_defs(root, defs, vocab);
        p.table = table;
        p
    }

    /// Vocab size covered by masks from this provider.
    pub fn vocab_len(&self) -> usize {
        self.vocab.len()
    }

    /// Mask lookups served by the precomputed table.
    pub fn table_hits(&self) -> u64 {
        self.table_hits
    }

    /// Live `compute_mask` calls — canonical states absent from the
    /// table (and not already session-cached). The expensive path.
    pub fn live_computes(&self) -> u64 {
        self.live_computes
    }

    /// Quotient-class tag of the current state — hit/miss observability.
    pub fn state_class(&self) -> &'static str {
        crate::canon::state_class(&self.machine, &self.lexer)
    }

    /// Token ids whose decoded text is whitespace-only. At `clean`
    /// between-lexeme states they are vacuous no-ops (legal JSON, no
    /// machine progress — a sampler can livelock on them); inside
    /// pending strings they are real content and must not be penalized.
    /// For samplers that deprioritize no-progress tokens (liveness).
    pub fn vacuous_ids(&self) -> Vec<u32> {
        (0..self.vocab.len())
            .filter(|&id| {
                self.vocab
                    .text(id)
                    .is_some_and(|t| !t.is_empty() && t.chars().all(|c| c.is_whitespace()))
            })
            .map(|id| id as u32)
            .collect()
    }

    /// End-of-generation check (plan §17.7 `IncompleteOutput` contract):
    /// call when the model emits EOS or the token budget is exhausted.
    /// `Ok` only if a complete document was produced with no pending
    /// partial lexeme; otherwise `IncompleteOutput` — partial output is
    /// never silently accepted.
    pub fn finish(&self) -> Result<(), DecodeError> {
        if self.lexer.pending() != Pending::None {
            return Err(DecodeError::IncompleteOutput {
                reason: "partial lexeme pending at end of generation".into(),
            });
        }
        self.machine.eof()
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

    /// Advance the cursor over sampled token *ids* — the decode-loop
    /// entry point. Each id's decoded text is concatenated and fed.
    /// Returns `BackendFailure` on ids with no decodable text.
    pub fn feed_ids(&mut self, ids: &[u32]) -> Result<(), DecodeError> {
        let mut text = String::new();
        for &id in ids {
            match self.vocab.text(id as usize) {
                Some(t) => text.push_str(t),
                None => {
                    return Err(DecodeError::BackendFailure(format!(
                        "token id {id} has no decodable text"
                    )))
                }
            }
        }
        self.feed_text(&text)
    }

    /// Allowed-token mask at the current position (cached per state).
    /// Lookup order: session cache → precomputed table → live compute.
    pub fn mask(&mut self) -> &Mask {
        let key = self.state_key();
        if let Some(m) = self.table.get(&key) {
            self.table_hits += 1;
            return m;
        }
        if !self.cache.contains_key(&key) {
            self.live_computes += 1;
            let m = compute_mask(&*self.vocab, &self.machine, &self.lexer);
            self.cache.insert(key, m);
        }
        &self.cache[&key]
    }

    fn state_key(&self) -> u64 {
        // Canonical key (docs/architecture/MASK_TABLE.md): merges string
        // states with provably identical masks so the cache — and the
        // future precomputed mask table — stays finite.
        crate::canon::canonical_key(&self.machine, &self.lexer)
    }
}

/// Parallel threshold: per-token simulation is independent, so large
/// vocabs fan out across cores; small vocabs stay sequential to avoid
/// rayon dispatch overhead.
const PAR_VOCAB_THRESHOLD: usize = 4096;

pub(crate) fn compute_mask(vocab: &dyn Vocab, machine: &Machine, lexer: &Lexer) -> Mask {
    let len = vocab.len();
    let mut words = vec![0u64; len.div_ceil(64)];
    if machine.is_complete() && lexer.pending() == Pending::None {
        return Mask { words, len };
    }
    let viable = |id: usize| -> bool {
        match vocab.text(id) {
            Some(text) => simulate(machine, lexer, text),
            None => false,
        }
    };
    if len >= PAR_VOCAB_THRESHOLD {
        use rayon::prelude::*;
        let bits: Vec<bool> = (0..len).into_par_iter().map(viable).collect();
        for (id, ok) in bits.iter().enumerate() {
            if *ok {
                words[id / 64] |= 1 << (id % 64);
            }
        }
    } else {
        for id in 0..len {
            if viable(id) {
                words[id / 64] |= 1 << (id % 64);
            }
        }
    }
    Mask { words, len }
}

/// Would feeding `text` keep the document viable? On success returns
/// the advanced (machine, lexer) pair — used by mask-table enumeration.
pub(crate) fn advance(machine: &Machine, lexer: &Lexer, text: &str) -> Option<(Machine, Lexer)> {
    let mut lx = lexer.clone();
    let mut m = machine.clone();
    let lexemes = lx.feed(text.as_bytes()).ok()?;
    for l in &lexemes {
        m.feed(l).ok()?;
    }
    if pending_ok(&m, &lx) {
        Some((m, lx))
    } else {
        None
    }
}

/// Would feeding `text` keep the document viable?
fn simulate(machine: &Machine, lexer: &Lexer, text: &str) -> bool {
    advance(machine, lexer, text).is_some()
}

/// Is the buffered partial lexeme compatible with what the machine
/// currently admits? Borrow-based (`Machine::admits_*`) — the per-token
/// hot path must not materialize `Allowed` vectors.
fn pending_ok(m: &Machine, lx: &Lexer) -> bool {
    match lx.pending() {
        Pending::None => true,
        // Prefix-prune inside candidate-bounded strings (keys, enums): the
        // decoded prefix must still extend some candidate, else the string
        // dead-ends at its closing quote. Free strings admit anything.
        Pending::Str => m.admits_string_prefix(&lx.decoded_str_prefix().unwrap_or_default()),
        Pending::Int(text) => m.admits_int_prefix(&text),
        Pending::Lit(text) => m.admits_lit_prefix(&text),
    }
}
