//! HF `tokenizers`-backed vocabulary for mask compilation.
//!
//! Loads a `tokenizer.json` (Llama-3, Qwen2.5, …), decodes every token id
//! once into its text form, and marks special/added/control tokens as
//! permanently masked. Per-token decode concatenation matches joint
//! decoding for byte-level BPE except when a multi-byte UTF-8 sequence
//! splits across token boundaries — a known v0 limitation.

use crate::error::TokenizerError;
use crate::mask::Vocab;

/// Vocabulary backed by an HF `tokenizers` tokenizer.
pub struct HfVocab {
    texts: Vec<Option<String>>,
    tok: tokenizers::Tokenizer,
}

impl HfVocab {
    /// Load from a `tokenizer.json` path. Every id is decoded eagerly so
    /// mask simulation never touches the tokenizer hot path.
    pub fn from_file(path: &str) -> Result<Self, TokenizerError> {
        let tok = tokenizers::Tokenizer::from_file(path)
            .map_err(|e| TokenizerError::Load(format!("{path}: {e}")))?;
        Self::from_tokenizer(&tok)
    }

    /// Load from an in-memory `tokenizer.json`.
    pub fn from_json(json: &str) -> Result<Self, TokenizerError> {
        let tok = tokenizers::Tokenizer::from_bytes(json.as_bytes())
            .map_err(|e| TokenizerError::Load(e.to_string()))?;
        Self::from_tokenizer(&tok)
    }

    fn from_tokenizer(tok: &tokenizers::Tokenizer) -> Result<Self, TokenizerError> {
        let len = tok.get_vocab_size(true);
        // Added/special tokens decode to control strings that are never
        // valid JSON — force them masked regardless of decode output.
        let specials: std::collections::HashSet<u32> = tok
            .get_added_tokens_decoder()
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        let mut texts = Vec::with_capacity(len);
        for id in 0..len as u32 {
            if specials.contains(&id) {
                texts.push(None);
                continue;
            }
            match tok.decode(&[id], false) {
                Ok(s) if !s.is_empty() => texts.push(Some(s)),
                _ => texts.push(None),
            }
        }
        Ok(Self {
            texts,
            tok: tok.clone(),
        })
    }

    /// Encode text to token ids (no special tokens added). Used by the
    /// `awir run --replay` conformance path — the inverse of the decode
    /// direction `Vocab::text` serves.
    pub fn encode(&self, text: &str) -> Result<Vec<u32>, TokenizerError> {
        self.tok
            .encode(text, false)
            .map(|e| e.get_ids().to_vec())
            .map_err(|e| TokenizerError::Load(format!("encode failed: {e}")))
    }
}

impl Vocab for HfVocab {
    fn len(&self) -> usize {
        self.texts.len()
    }

    fn text(&self, id: usize) -> Option<&str> {
        self.texts.get(id)?.as_deref()
    }

    /// Joint BPE decode — per-token `text()` concatenation loses
    /// characters when merges span token boundaries. Falls back to
    /// concatenation if the tokenizer rejects the id sequence.
    fn decode(&self, ids: &[u32]) -> String {
        self.tok
            .decode(ids, false)
            .unwrap_or_else(|_| ids.iter().filter_map(|&i| self.text(i as usize)).collect())
    }
}
