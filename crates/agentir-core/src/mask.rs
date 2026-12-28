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
use crate::lexer::{Lexer, Pending, StrEsc};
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
    /// Canonical FSM states enumerated into the precomputed table
    /// (`MaskTable::explored`); `None` when serving live-only.
    table_states: Option<usize>,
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
            table_states: None,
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

    /// Record the enumerated FSM-state count of the table this provider
    /// serves (`MaskTable::explored`). Observability only — the table
    /// hash map itself is dedup'd and loses the count.
    pub fn with_table_states(mut self, states: usize) -> Self {
        self.table_states = Some(states);
        self
    }

    /// Vocab size covered by masks from this provider.
    pub fn vocab_len(&self) -> usize {
        self.vocab.len()
    }

    /// Canonical FSM states enumerated into the served table; `None`
    /// when no mask table was bound (live-compute path).
    pub fn table_states(&self) -> Option<usize> {
        self.table_states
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

    /// Debug surface (`agentir explain`): the machine's current
    /// expectation(s) as human-readable lines.
    pub fn describe_position(&self) -> Vec<String> {
        self.machine.describe()
    }

    /// Debug surface (`agentir explain --token`): why a token's decoded
    /// text is or isn't viable at the current position.
    pub fn explain_id(&self, id: usize) -> TokenExplanation {
        let text = self.vocab.text(id).map(|s| s.to_string());
        match &text {
            None => TokenExplanation {
                id,
                text,
                allowed: false,
                reason: "token decodes to nothing or a special/control token — permanently masked"
                    .to_string(),
            },
            Some(t) if self.machine.is_complete() && self.lexer.pending() == Pending::None => {
                TokenExplanation {
                    id,
                    text: Some(t.clone()),
                    allowed: false,
                    reason: "document already complete — any further token is trailing data"
                        .to_string(),
                }
            }
            Some(t) => match explain_sim(&self.machine, &self.lexer, t) {
                Ok(()) => TokenExplanation {
                    id,
                    text: Some(t.clone()),
                    allowed: true,
                    reason: "text advances the document toward a valid completion".to_string(),
                },
                Err(reason) => TokenExplanation {
                    id,
                    text: Some(t.clone()),
                    allowed: false,
                    reason,
                },
            },
        }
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

/// Debug verdict for `MaskProvider::explain_id` — why a token is or
/// isn't admitted at the current position.
#[derive(Debug)]
pub struct TokenExplanation {
    /// Token index into the bound vocabulary.
    pub id: usize,
    /// Decoded text (`None` for special/undecodable tokens).
    pub text: Option<String>,
    /// `mask().allowed(id)` equivalent.
    pub allowed: bool,
    /// Human-readable divergence point or admission summary.
    pub reason: String,
}

/// `advance` with diagnostics: returns the first divergence reason.
fn explain_sim(machine: &Machine, lexer: &Lexer, text: &str) -> Result<(), String> {
    let mut lx = lexer.clone();
    let mut m = machine.clone();
    match lx.feed(text.as_bytes()) {
        Err(e) => return Err(format!("text does not lex as JSON from this position: {e}")),
        Ok(lexemes) => {
            for (i, l) in lexemes.iter().enumerate() {
                if let Err(e) = m.feed(l) {
                    return Err(format!("rejected at lexeme {i} ({l:?}) — {e}"));
                }
            }
        }
    }
    if !pending_ok(&m, &lx) {
        return Err(pending_reason(&m, &lx));
    }
    Ok(())
}

/// Name the constraint a buffered partial lexeme fails.
fn pending_reason(m: &Machine, lx: &Lexer) -> String {
    match lx.pending() {
        Pending::Str => {
            let prefix = lx
                .decoded_str_prefix()
                .map(|b| String::from_utf8_lossy(&b).into_owned())
                .unwrap_or_default();
            let mut why = Vec::new();
            if let Some(p) = m.str_pattern() {
                why.push(format!("pattern /{}/", p.source()));
            }
            if let Some((min, max)) = m.str_bounds() {
                if let Some(max) = max {
                    why.push(format!("len<={max}"));
                }
                if min > 0 {
                    why.push(format!("len>={min}"));
                }
            }
            if why.is_empty() {
                format!(
                    "partial string \"{prefix}\" dead-ends — no admitted key/enum candidate can complete it"
                )
            } else {
                format!(
                    "partial string \"{prefix}\" cannot satisfy {}",
                    why.join(" + ")
                )
            }
        }
        Pending::Int(text) => {
            let bounds = m
                .num_bounds()
                .map(|b| format!(" under numeric bounds {b:?}"))
                .unwrap_or_default();
            format!("partial number \"{text}\" cannot complete{bounds}")
        }
        Pending::Lit(text) => {
            format!("partial literal \"{text}\" matches no admitted literal (true/false/null)")
        }
        Pending::None => "no admitted continuation".to_string(),
    }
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
        Pending::Str => {
            let (raw, esc) = lx.str_state().unwrap_or((&[], StrEsc::None));
            let mut decoded = lx.decoded_str_prefix().unwrap_or_default();
            // Completed body before any pending escape.
            let head = raw.len()
                - match esc {
                    StrEsc::Unicode(n) => 2 + n as usize,
                    StrEsc::Backslash => 1,
                    StrEsc::None => 0,
                };
            // A trailing complete-but-unpaired high-surrogate escape is
            // undecided content — the pair's low half may still arrive.
            // Its decoded bytes are a raw UTF-8 triple no candidate can
            // match, so strip them from the viability view; the pending
            // escape then bounds the pair's LOW half and the committed
            // high half pins which supplementary chars remain reachable.
            let committed_high = pending_high_surrogate(&raw[..head]);
            if committed_high.is_some() {
                decoded.truncate(decoded.len().saturating_sub(3));
            }
            match esc {
                StrEsc::Unicode(n) => {
                    // raw ends `\u` + n hex digits; the remaining 4-n
                    // digits bound the decodable code point to
                    // [base<<4r, base<<4r + 16^r - 1]. Reject hex
                    // continuations whose every completion lands on a
                    // char no candidate can use — one-token lookahead
                    // alone can't see that forced dead end.
                    let digits = &raw[raw.len() - n as usize..];
                    let base = digits.iter().fold(0u32, |v, &b| (v << 4) | hex_val(b));
                    let shift = 4 * (4 - n);
                    let lo = base << shift;
                    let hi = lo + (1 << shift) - 1;
                    m.admits_string_prefix_cp(&decoded, lo, hi, committed_high)
                }
                // `\` may become any fixed escape char or `\u` — every
                // escapable char is < 0x10000, so the whole-BMP range is
                // the reachability set. With a committed high surrogate
                // the escape must produce the pair's low half instead.
                StrEsc::Backslash => {
                    if committed_high.is_some() {
                        m.admits_string_prefix_cp(&decoded, 0xDC00, 0xDFFF, committed_high)
                    } else {
                        m.admits_string_prefix_cp(&decoded, 0, 0xFFFF, None)
                    }
                }
                StrEsc::None => match committed_high {
                    // High surrogate committed and still unpaired: only a
                    // candidate whose next char is supplementary with a
                    // matching high half can still complete the pair.
                    Some(_) => m.admits_string_prefix_cp(&decoded, 0xDC00, 0xDFFF, committed_high),
                    None => m.admits_string_prefix(&decoded),
                },
            }
        }
        Pending::Int(text) => m.admits_int_prefix(&text),
        Pending::Lit(text) => m.admits_lit_prefix(&text),
    }
}

fn hex_val(b: u8) -> u32 {
    match b {
        b'0'..=b'9' => (b - b'0') as u32,
        b'a'..=b'f' => (b - b'a' + 10) as u32,
        b'A'..=b'F' => (b - b'A' + 10) as u32,
        _ => 0,
    }
}

/// Buffered string tail is a complete `\uD800`-`\uDBFF` escape — the
/// high half of a surrogate pair awaiting its low half. Returns the
/// committed code point so the pending low-half escape can be bounded
/// against candidates sharing that same high half.
pub(crate) fn pending_high_surrogate(raw: &[u8]) -> Option<u32> {
    let n = raw.len();
    if n < 6 || raw[n - 6] != b'\\' || raw[n - 5] != b'u' {
        return None;
    }
    let cp = raw[n - 4..]
        .iter()
        .fold(0u32, |v, &b| (v << 4) | hex_val(b));
    (0xD800..0xDC00).contains(&cp).then_some(cp)
}
