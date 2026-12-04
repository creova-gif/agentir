//! AgentIR compiler core.
//!
//! Phase 1 (in progress): schema dialect → grammar IR. FSM lowering,
//! per-tokenizer mask tables, artifact format and the mask provider land
//! next per docs/product/MASTER_PLAN.md. Crate boundaries enforce the
//! artifact/compiler/runtime contract (eng review D13, ADR-0001).

pub mod error;
pub mod ir;
pub mod machine;
pub mod schema;

pub use error::{ArtifactError, DecodeError, IrError, SchemaError, TokenizerError};
pub use ir::{lower, Field, Node};
pub use machine::{Allowed, Lexeme, Machine};
pub use schema::{parse_schema, EnumValue, Schema, ALLOWED_KEYWORDS, MAX_DEPTH};

/// Compile a JSON-schema document (v0 dialect) into the grammar IR.
///
/// Pipeline: parse+validate dialect → lower to tokenizer-independent IR.
/// Tokenizer coupling happens in the (upcoming) mask-table stage.
pub fn compile_schema(source: &str) -> Result<Node, SchemaError> {
    let schema = parse_schema(source)?;
    Ok(lower(&schema))
}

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
