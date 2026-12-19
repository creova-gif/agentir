//! Error taxonomy for AgentIR (plan §16 edge cases + eng review Q-2).
//!
//! Every failure is explicit — never a silent unconstrained continuation.
//! `path` carries the JSON-path (schema side) or node path (AW-IR side)
//! of the offending construct so callers can point at it.

use thiserror::Error;

/// A supported-fragment violation that is still a *valid* schema dialect
/// input but outside the compilable subset, or a malformed schema document.
#[derive(Debug, Error)]
pub enum SchemaError {
    /// Malformed JSON / wrong JSON type where a schema object was expected.
    #[error("schema parse error at line {line}, column {column}: {message}")]
    Parse {
        line: usize,
        column: usize,
        message: String,
    },
    /// Schema document is not a JSON object.
    #[error("schema must be a JSON object, got {got}")]
    NotAnObject { got: String },
    /// A keyword outside the v0 dialect whitelist.
    #[error("unsupported keyword `{keyword}` at {path}")]
    UnsupportedKeyword { keyword: String, path: String },
    /// A `type` value outside the supported fragment.
    #[error("unsupported type `{ty}` at {path} (supported: object, array, string, integer)")]
    UnsupportedType { ty: String, path: String },
    /// Nesting deeper than the supported bound.
    #[error("schema nesting depth {depth} exceeds maximum {max} at {path}")]
    DepthExceeded {
        depth: usize,
        max: usize,
        path: String,
    },
    /// `enum` with unsupported member types or empty member list.
    #[error("invalid enum at {path}: {reason}")]
    InvalidEnum { path: String, reason: String },
    /// Compile exceeded its bounded budget (FSM states, compile time).
    /// Never produces a truncated mask — always an error.
    #[error("compile budget exceeded at {path}: {stat}")]
    CompileBudgetExceeded { path: String, stat: String },
}

impl SchemaError {
    /// JSON-path style location, e.g. `$.properties.user.properties.name`.
    pub fn path(&self) -> &str {
        match self {
            Self::Parse { .. } => "",
            Self::NotAnObject { .. } => "$",
            Self::UnsupportedKeyword { path, .. }
            | Self::UnsupportedType { path, .. }
            | Self::DepthExceeded { path, .. }
            | Self::InvalidEnum { path, .. }
            | Self::CompileBudgetExceeded { path, .. } => path,
        }
    }
}

/// Tokenizer-related failures.
#[derive(Debug, Error)]
pub enum TokenizerError {
    #[error("tokenizer mismatch: artifact compiled for {expected}, serving {actual}")]
    Mismatch { expected: String, actual: String },
    #[error("tokenizer load failed: {0}")]
    Load(String),
}

/// Artifact (.air) load/validation failures.
#[derive(Debug, Error)]
pub enum ArtifactError {
    #[error("artifact corrupt at {offset}: {reason}")]
    Corrupt { offset: usize, reason: String },
    #[error("artifact version {found} unsupported (supported: {supported})")]
    VersionSkew { found: u32, supported: String },
    #[error("artifact failed structural validation: {0}")]
    InvalidStructure(String),
}

/// Decode-time failures (runtime, surfaced through the mask provider).
#[derive(Debug, Error)]
pub enum DecodeError {
    /// Schema path admits no valid continuation — all tokens masked.
    /// Points at `agentir explain` — per-position allow/block reasons.
    #[error(
        "dead-end: schema rejects all continuations at {path} \
         — inspect with `agentir explain <artifact.air> --prefix <partial-doc>`"
    )]
    DeadEnd { path: String },
    /// Token budget exhausted or premature EOS before a complete value.
    /// Rejected before tool execution — partial output is never emitted.
    #[error("incomplete output: {reason}")]
    IncompleteOutput { reason: String },
    /// Mask backend failed mid-generation; request aborts loudly.
    #[error("mask backend failure: {0}")]
    BackendFailure(String),
}

/// AW-IR (agent workflow) failures — Phase 2, declared now so the taxonomy
/// is complete per plan §16.
#[derive(Debug, Error)]
pub enum IrError {
    #[error("unsupported IR construct `{construct}` at {path}")]
    UnsupportedConstruct { construct: String, path: String },
    #[error("control-flow cycle detected at {path}")]
    Cycle { path: String },
    #[error("KV-prefix invalid at {path}: {reason}")]
    PrefixInvalid { path: String, reason: String },
}
