#![recursion_limit = "256"]

//! AgentIR compiler core.
//!
//! Phase 1 (in progress): schema dialect → grammar IR. FSM lowering,
//! per-tokenizer mask tables, artifact format and the mask provider land
//! next per docs/product/MASTER_PLAN.md. Crate boundaries enforce the
//! artifact/compiler/runtime contract (eng review D13, ADR-0001).

pub mod artifact;
pub mod awexec;
pub mod awir;
pub mod canon;
pub mod error;
pub mod ir;
pub mod lexer;
pub mod machine;
pub mod mask;
pub mod pattern;
pub mod schema;
pub mod table;
pub mod tokenizer;

pub use artifact::{vocab_fingerprint, Artifact, AIR_MAGIC, AIR_VERSION, SCHEMA_DIALECT};
pub use awexec::{Executor, Generator, PrefixCache, RunResult, ToolRunner, TraceEvent};
pub use awir::{
    content_hash, fnv1a64, hash_artifact, parse_awir, AwDoc, AwError, AwNode, AwNodeKind, EdgeKind,
    KvPrefix, SchemaArtifact,
};
pub use canon::canonical_key;
pub use error::{ArtifactError, DecodeError, IrError, SchemaError, TokenizerError};
pub use ir::{lower, Field, Node};
pub use lexer::{Lexer, Pending};
pub use machine::{Allowed, Lexeme, Machine};
pub use mask::{Mask, MaskProvider, TokenExplanation, Vocab};
pub use pattern::PatternDfa;
pub use schema::{
    parse_schema, parse_schema_doc, parse_schema_doc_with, EnumValue, NumBounds, Schema, SchemaDoc,
    ALLOWED_KEYWORDS, MAX_DEPTH,
};
pub use table::{compile_table, table_index, MaskTable, TableEntry};
pub use tokenizer::HfVocab;

/// Compile a JSON-schema document (v0 dialect) into the grammar IR.
///
/// Pipeline: parse+validate dialect → lower to tokenizer-independent IR.
/// Tokenizer coupling happens in the (upcoming) mask-table stage.
pub fn compile_schema(source: &str) -> Result<Node, SchemaError> {
    let schema = parse_schema(source)?;
    Ok(lower(&schema, &[]))
}

/// Compile a schema document that may use local `$ref`s — returns the
/// root IR plus the defs arena `Node::Ref { id }` indexes into.
pub fn compile_schema_doc(source: &str) -> Result<(Node, Vec<Node>), SchemaError> {
    let doc = parse_schema_doc(source)?;
    Ok(crate::ir::lower_doc(&doc))
}

/// Compile with an external-ref resolver — `{"$ref": "eslintrc.json"}`
/// consults `resolver` for the document body.
pub fn compile_schema_doc_with<R: FnMut(&str) -> Result<serde_json::Value, SchemaError>>(
    source: &str,
    resolver: &mut R,
) -> Result<(Node, Vec<Node>), SchemaError> {
    let doc = crate::schema::parse_schema_doc_with(source, resolver)?;
    Ok(crate::ir::lower_doc(&doc))
}

/// Schema dialect version tag — recorded in `.air` artifacts so a
/// dialect bump is a detectable version skew, not silent miscompiles.
pub const DIALECT_VERSION: &str = "agentir-schema/0.1";

/// Placeholder healthcheck retained from the original stub.
pub fn healthcheck() -> &'static str {
    "ok"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke_test() {
        assert_eq!(healthcheck(), "ok");
    }
}
