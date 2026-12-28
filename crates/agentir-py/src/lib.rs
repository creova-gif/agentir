//! Python bindings for AgentIR.
//!
//! v0 surface (FFI error mapping per eng review Q-2 — see
//! docs/architecture/PYTHON_API.md):
//!
//!   import agentir
//!   s = agentir.compile(schema_json, "tokenizer.json")
//!   mask = s.bitmask()          # bytes, bit i = token i allowed
//!   s.feed_ids([...])           # advance cursor with sampled ids
//!   s.is_complete()             # -> emit EOS, don't sample
//!
//! Error mapping: SchemaError/TokenizerError/DeadEndError/
//! IncompleteOutputError are distinct Python exception types so callers
//! can branch; BackendFailure maps to RuntimeError.

use pyo3::create_exception;
use pyo3::exceptions::PyRuntimeError;
use pyo3::prelude::*;
use pyo3::types::PyBytes;

use agentir_core::{compile_schema_doc, Artifact, DecodeError, HfVocab, MaskProvider};

create_exception!(agentir, SchemaError, pyo3::exceptions::PyException);
create_exception!(agentir, TokenizerError, pyo3::exceptions::PyException);
create_exception!(agentir, ArtifactError, pyo3::exceptions::PyException);
create_exception!(agentir, DeadEndError, pyo3::exceptions::PyException);
create_exception!(
    agentir,
    IncompleteOutputError,
    pyo3::exceptions::PyException
);

fn schema_err(e: agentir_core::SchemaError) -> PyErr {
    SchemaError::new_err(format!("{} (at {})", e, e.path()))
}

fn tok_err(e: agentir_core::TokenizerError) -> PyErr {
    TokenizerError::new_err(e.to_string())
}

fn artifact_err(e: agentir_core::ArtifactError) -> PyErr {
    ArtifactError::new_err(e.to_string())
}

fn decode_err(e: DecodeError) -> PyErr {
    match e {
        DecodeError::DeadEnd { path } => DeadEndError::new_err(path),
        DecodeError::IncompleteOutput { reason } => IncompleteOutputError::new_err(reason),
        DecodeError::BackendFailure(m) => PyRuntimeError::new_err(m),
    }
}

/// A compiled schema + tokenizer session: the decode-loop cursor.
#[pyclass]
struct MaskSession {
    inner: MaskProvider,
}

#[pymethods]
impl MaskSession {
    /// Vocab size the bitmask covers.
    fn vocab_size(&self) -> usize {
        // MaskProvider doesn't expose vocab len directly; derive from
        // a mask's coverage by asking for the bitmask length instead.
        // Stored separately to avoid recomputation — see bitmask_len.
        self.inner.vocab_len()
    }

    /// Bit `i` of byte `i/8` (LSB-first) = token `i` allowed.
    fn bitmask(&mut self, py: Python<'_>) -> PyResult<Py<PyBytes>> {
        let m = self.inner.mask();
        let n = m.len();
        let mut bytes = vec![0u8; n.div_ceil(8)];
        for id in m.iter_allowed() {
            bytes[id / 8] |= 1 << (id % 8);
        }
        Ok(PyBytes::new(py, &bytes).unbind())
    }

    /// Raw mask words, little-endian u64 bitset — bit `i` of the flat
    /// bit stream = token `i` allowed. O(vocab/64) copy, no per-id
    /// iteration; the fast path for logits processors that apply the
    /// mask themselves (vLLM/SGLang-style backends).
    fn mask_words(&mut self, py: Python<'_>) -> Py<PyBytes> {
        let bytes = self.inner.mask().as_bytes();
        PyBytes::new(py, &bytes).unbind()
    }

    /// Convenience: allowed token ids as a list (small vocabs/tests).
    fn allowed_ids(&mut self) -> Vec<u32> {
        self.inner.mask().iter_allowed().map(|i| i as u32).collect()
    }

    /// Document complete — caller should emit EOS, not sample.
    fn is_complete(&self) -> bool {
        self.inner.is_complete()
    }

    /// End-of-generation contract check: raises IncompleteOutputError
    /// if EOS/budget arrived mid-document. Call after generation ends.
    fn finish(&self) -> PyResult<()> {
        self.inner.finish().map_err(decode_err)
    }

    /// Advance with sampled token ids (HF LogitsProcessor path).
    fn feed_ids(&mut self, ids: Vec<u32>) -> PyResult<()> {
        self.inner.feed_ids(&ids).map_err(decode_err)
    }

    /// Advance with raw generated text.
    fn feed_text(&mut self, text: &str) -> PyResult<()> {
        self.inner.feed_text(text).map_err(decode_err)
    }

    /// Mask lookups served by the precomputed mask table (artifact
    /// sessions only; 0 for live-compile sessions).
    fn table_hits(&self) -> u64 {
        self.inner.table_hits()
    }

    /// Live `compute_mask` calls — canonical states absent from the
    /// table. Each costs O(vocab); the expensive path.
    fn live_computes(&self) -> u64 {
        self.inner.live_computes()
    }

    /// Canonical FSM states enumerated into the served mask table
    /// (`None` for live-compile sessions — states are then
    /// unenumerated and masks computed on demand).
    fn fsm_states(&self) -> Option<usize> {
        self.inner.table_states()
    }

    /// Quotient-class tag of the current decode state —
    /// hit/miss observability (e.g. "clean", "str-prefix").
    fn state_class(&self) -> &'static str {
        self.inner.state_class()
    }

    /// Whitespace-only token ids — vacuous no-ops at `clean` states,
    /// real content inside pending strings. For progress-biased
    /// sampling (see AgentIRLogitsProcessor(progress_bias=...)).
    fn vacuous_ids(&self) -> Vec<u32> {
        self.inner.vacuous_ids()
    }
}

/// Compile a schema against a tokenizer.json → decode session.
#[pyfunction]
fn compile(schema_json: &str, tokenizer_json_path: &str) -> PyResult<MaskSession> {
    let (node, defs) = compile_schema_doc(schema_json).map_err(schema_err)?;
    let vocab = HfVocab::from_file(tokenizer_json_path).map_err(tok_err)?;
    Ok(MaskSession {
        inner: MaskProvider::with_defs(&node, std::sync::Arc::new(defs), vocab),
    })
}

/// Compile a schema into a `.air` artifact file. `mask_table_budget`
/// precomputes the mask table up to that many states against
/// `tokenizer_json_path` (binding the artifact to that vocab — same
/// contract as `agentir compile --mask-table-budget`); without it the
/// artifact stays portable IR with masks computed live at runtime.
#[pyfunction]
#[pyo3(signature = (schema_json, air_path, mask_table_budget=None, tokenizer_json_path=None))]
fn compile_artifact(
    schema_json: &str,
    air_path: &str,
    mask_table_budget: Option<usize>,
    tokenizer_json_path: Option<&str>,
) -> PyResult<()> {
    let artifact = match mask_table_budget {
        Some(budget) => {
            let tok = tokenizer_json_path.ok_or_else(|| {
                pyo3::exceptions::PyValueError::new_err(
                    "mask_table_budget requires tokenizer_json_path",
                )
            })?;
            let vocab = HfVocab::from_file(tok).map_err(tok_err)?;
            Artifact::compile_with_table(schema_json, &vocab, budget)
                .map_err(schema_err)?
                .0
        }
        None => Artifact::compile(schema_json).map_err(schema_err)?,
    };
    let bytes = artifact.to_bytes().map_err(artifact_err)?;
    std::fs::write(air_path, bytes)
        .map_err(|e| pyo3::exceptions::PyOSError::new_err(format!("write {air_path}: {e}")))
}

/// Hash a serialized `.air` artifact JSON — the `sha256` field
/// writers attach to AW-IR `schema_artifacts` entries (same
/// `hash_artifact` convention the Rust CLI uses; non-cryptographic
/// integrity/lineage hash, not a signature).
#[pyfunction]
fn hash_artifact(artifact_json: &str) -> PyResult<String> {
    let v: serde_json::Value = serde_json::from_str(artifact_json).map_err(|e| {
        pyo3::exceptions::PyValueError::new_err(format!("artifact JSON parse: {e}"))
    })?;
    Ok(agentir_core::awir::hash_artifact(&v))
}

/// Open a `.air` artifact against a tokenizer.json → decode session.
/// Raises TokenizerError if the artifact's vocab binding doesn't match.
#[pyfunction]
fn session_from_artifact(air_path: &str, tokenizer_json_path: &str) -> PyResult<MaskSession> {
    let artifact = Artifact::load(air_path).map_err(artifact_err)?;
    let vocab = HfVocab::from_file(tokenizer_json_path).map_err(tok_err)?;
    let inner = artifact.provider(vocab).map_err(tok_err)?;
    Ok(MaskSession { inner })
}

#[pymodule]
fn agentir(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<MaskSession>()?;
    m.add_function(wrap_pyfunction!(compile, m)?)?;
    m.add_function(wrap_pyfunction!(compile_artifact, m)?)?;
    m.add_function(wrap_pyfunction!(hash_artifact, m)?)?;
    m.add_function(wrap_pyfunction!(session_from_artifact, m)?)?;
    m.add("SchemaError", m.py().get_type::<SchemaError>())?;
    m.add("TokenizerError", m.py().get_type::<TokenizerError>())?;
    m.add("ArtifactError", m.py().get_type::<ArtifactError>())?;
    m.add("DeadEndError", m.py().get_type::<DeadEndError>())?;
    m.add(
        "IncompleteOutputError",
        m.py().get_type::<IncompleteOutputError>(),
    )?;
    Ok(())
}
