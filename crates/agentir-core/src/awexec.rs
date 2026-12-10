//! AW-IR v0 reference executor (docs/architecture/AW_IR.md §Executor).
//!
//! In-process, deterministic-order executor for sequential chains:
//! `llm_step → tool_call → … → terminate`. `branch`/`parallel_join`
//! parse and validate but are rejected with `IRUnsupported`.
//!
//! Placement decision (Phase-2 gate A-1): in-process reference executor.
//! Real decoding is supplied through the [`Generator`] seam; tool
//! execution through [`ToolRunner`]. A runtime plugin (vLLM/SGLang) can
//! implement these traits without format changes.

use crate::awir::{AwDoc, AwError, AwNode, AwNodeKind, EdgeKind};
use crate::{Artifact, Vocab};
use std::collections::HashMap;

/// One recorded step of a workflow execution — the observability surface.
#[derive(Debug, Clone)]
pub struct TraceEvent {
    pub node: String,
    pub kind: &'static str,
    /// Tokens emitted by an `llm_step` (empty for other node kinds).
    pub token_ids: Vec<u32>,
    /// Text output of the node.
    pub output: String,
    /// Tool name for `tool_call` nodes.
    pub tool: Option<String>,
}

/// Supplies the next token id during constrained generation.
///
/// Implementations receive the live allowed-id set each step and must
/// return an id from it (or signal completion). This is the seam a real
/// runtime (vLLM logits processor, SGLang grammar backend) plugs into.
pub trait Generator {
    /// Called once before each `llm_step`'s pick loop. `prompt` is the
    /// node's prompt text; `schema` is the JSON Schema the step's
    /// artifact was compiled from ([`crate::ir::Node::to_json_schema`]).
    /// Generators that call remote models use this hook to issue the
    /// request; token-at-a-time generators can ignore it.
    fn begin_step(
        &mut self,
        _prompt: &str,
        _schema: &serde_json::Value,
    ) -> Result<(), AwError> {
        Ok(())
    }

    /// Pick the next token from `allowed` ids. Return `None` to stop
    /// (treated as EOS; `MaskProvider::finish` still validates).
    fn pick(&mut self, allowed: &[u32]) -> Result<Option<u32>, AwError>;
}

/// Executes workflow tool calls. Implementations own credential access
/// and side-effect policy — the executor never invents tool behavior.
pub trait ToolRunner {
    fn call(&mut self, tool: &str, args_json: &str) -> Result<String, AwError>;
}

/// Result of a completed workflow run.
#[derive(Debug)]
pub struct RunResult {
    pub output: String,
    pub trace: Vec<TraceEvent>,
    /// Node ids in execution order.
    pub executed: Vec<String>,
}

/// Reference executor. Owns no I/O; all effects go through the traits.
///
/// `vocab` must be `'static` because `MaskProvider` boxes it — pass a
/// `&'static` reference (e.g. a leaked or lazily-initialized vocab) or
/// an owned `'static` type. The AW-IR executor is typically driven once
/// per process, so this is not a practical constraint.
pub struct Executor<'a, V: Vocab + 'static> {
    doc: &'a AwDoc,
    vocab: &'static V,
    generator: Box<dyn Generator>,
    tools: Box<dyn ToolRunner>,
    max_step_tokens: usize,
}

impl<'a, V: Vocab + 'static> Executor<'a, V> {
    pub fn new(
        doc: &'a AwDoc,
        vocab: &'static V,
        generator: Box<dyn Generator>,
        tools: Box<dyn ToolRunner>,
    ) -> Self {
        Self {
            doc,
            vocab,
            generator,
            tools,
            max_step_tokens: 4096,
        }
    }

    pub fn with_max_step_tokens(mut self, n: usize) -> Self {
        self.max_step_tokens = n;
        self
    }

    /// Execute the workflow. Control flow must form a single chain —
    /// the first control-edge source in declaration order is the entry;
    /// nodes are visited via control successors until `terminate`.
    pub fn run(&mut self) -> Result<RunResult, AwError> {
        let entry = self
            .doc
            .nodes
            .iter()
            .find(|n| {
                !self
                    .doc
                    .edges
                    .iter()
                    .any(|e| e.kind == EdgeKind::Control && e.to == n.id)
            })
            .ok_or_else(|| AwError::IRInvalid("workflow has no entry node".into()))?;

        let mut outputs: HashMap<String, String> = HashMap::new();
        let mut trace = Vec::new();
        let mut executed = Vec::new();
        let mut current = entry.id.clone();

        loop {
            let node = self
                .doc
                .node(&current)
                .ok_or_else(|| AwError::IRInvalid(format!("missing node `{current}`")))?;
            executed.push(node.id.clone());

            let (kind_tag, output, token_ids, tool) = match &node.kind {
                AwNodeKind::LlmStep {
                    schema_artifact,
                    prompt,
                    ..
                } => {
                    let (text, ids) = self.run_llm_step(node, schema_artifact, prompt)?;
                    ("llm_step", text, ids, None)
                }
                AwNodeKind::ToolCall {
                    tool,
                    args_schema_artifact,
                    input_from,
                } => {
                    let args = input_from
                        .as_ref()
                        .and_then(|id| outputs.get(id).cloned())
                        .unwrap_or_else(|| "{}".into());
                    // If the producer emitted non-JSON, pass it through as a
                    // JSON string literal so the tool sees faithful input.
                    let args_json = if serde_json::from_str::<serde_json::Value>(&args).is_ok() {
                        args
                    } else {
                        serde_json::to_string(&args).unwrap_or_else(|_| "{}".into())
                    };
                    let _ = args_schema_artifact; // v0: args are JSON passthrough; schema-validated args land with dynamic tool schemas (Phase 2b)
                    let out = self.tools.call(tool, &args_json).map_err(|e| match e {
                        AwError::Tool { .. } => e,
                        other => AwError::Tool {
                            tool: tool.clone(),
                            reason: other.to_string(),
                        },
                    })?;
                    ("tool_call", out, vec![], Some(tool.clone()))
                }
                AwNodeKind::Terminate { output_from } => {
                    let out = output_from
                        .as_ref()
                        .and_then(|id| outputs.get(id).cloned())
                        .unwrap_or_default();
                    trace.push(TraceEvent {
                        node: node.id.clone(),
                        kind: "terminate",
                        token_ids: vec![],
                        output: out.clone(),
                        tool: None,
                    });
                    return Ok(RunResult {
                        output: out,
                        trace,
                        executed,
                    });
                }
                AwNodeKind::Branch { condition } => {
                    return Err(AwError::IRUnsupported {
                        ty: format!("branch ({condition})"),
                        path: node.id.clone(),
                    })
                }
                AwNodeKind::ParallelJoin => {
                    return Err(AwError::IRUnsupported {
                        ty: "parallel_join".into(),
                        path: node.id.clone(),
                    })
                }
            };

            trace.push(TraceEvent {
                node: node.id.clone(),
                kind: kind_tag,
                token_ids,
                output: output.clone(),
                tool,
            });
            outputs.insert(node.id.clone(), output);

            let succ = self.doc.successors(&node.id);
            match succ.len() {
                0 => {
                    return Err(AwError::IRInvalid(format!(
                        "node `{}` has no control successor and is not terminate",
                        node.id
                    )))
                }
                1 => current = succ[0].id.clone(),
                _ => {
                    return Err(AwError::IRUnsupported {
                        ty: "fan-out control flow".into(),
                        path: node.id.clone(),
                    })
                }
            }
        }
    }

    fn run_llm_step(
        &mut self,
        node: &AwNode,
        schema_artifact: &str,
        prompt: &str,
    ) -> Result<(String, Vec<u32>), AwError> {
        let sa = self
            .doc
            .artifact(schema_artifact)
            .ok_or_else(|| AwError::ArtifactMissing {
                node: node.id.clone(),
                id: schema_artifact.to_string(),
            })?;
        let bytes = serde_json::to_vec(&sa.air)
            .map_err(|e| AwError::Parse(format!("artifact reserialize: {e}")))?;
        let artifact = Artifact::from_bytes(&bytes).map_err(|e| AwError::ArtifactInvalid {
            id: sa.id.clone(),
            source: e,
        })?;
        let schema_json = artifact.ir.to_json_schema();
        let mut provider = artifact.provider(self.vocab).map_err(AwError::Tokenizer)?;
        self.generator.begin_step(prompt, &schema_json)?;

        // Feed the prompt as context — unconstrained prefix. The schema
        // FSM starts fresh; prompt tokens are not part of the document.
        let _ = prompt; // v0: prompt is metadata for the runtime; constrained output starts at the FSM root.

        let mut ids_out = Vec::new();
        for _ in 0..self.max_step_tokens {
            if provider.is_complete() {
                break;
            }
            let allowed: Vec<u32> = provider
                .mask()
                .iter_allowed()
                .map(|i| i as u32)
                .collect();
            let Some(id) = self.generator.pick(&allowed)? else { break };
            provider.feed_ids(&[id])?;
            ids_out.push(id);
        }
        provider.finish()?;
        // Joint decode: per-token text() concatenation corrupts output
        // when BPE merges span token boundaries.
        let produced = self.vocab.decode(&ids_out);
        let _ = node;
        Ok((produced, ids_out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::awir::{hash_artifact, parse_awir};

    struct ToyVocab;
    impl Vocab for ToyVocab {
        fn len(&self) -> usize {
            7
        }
        fn text(&self, id: usize) -> Option<&str> {
            // No bare `"` token: it would open an unterminated string and
            // trap any first-fit generator. `"x"` is a complete lexeme.
            ["{", "}", ",", ":", "\"x\"", "1", " "].get(id).copied()
        }
    }

    static TOY: &ToyVocab = &ToyVocab;

    /// Completion-biased generator: prefers `}` when allowed (so the FSM
    /// reaches an accept state instead of looping on `,`), else the
    /// first allowed id. Deterministic — a scripted stand-in for a model.
    struct FirstAllowed;
    impl Generator for FirstAllowed {
        fn pick(&mut self, allowed: &[u32]) -> Result<Option<u32>, AwError> {
            if let Some(&id) = allowed
                .iter()
                .find(|&&id| TOY.text(id as usize) == Some("}"))
            {
                return Ok(Some(id));
            }
            Ok(allowed.first().copied())
        }
    }

    struct EchoTools;
    impl ToolRunner for EchoTools {
        fn call(&mut self, tool: &str, args_json: &str) -> Result<String, AwError> {
            Ok(format!("{tool}({args_json})"))
        }
    }

    fn air_value(schema_src: &str) -> serde_json::Value {
        let art = Artifact::compile(schema_src).unwrap();
        serde_json::from_slice(&art.to_bytes().unwrap()).unwrap()
    }

    fn awir_doc() -> String {
        let air = air_value(
            r#"{"type":"object","properties":{"x":{"type":"integer"}},"required":["x"]}"#,
        );
        let h = hash_artifact(&air);
        format!(
            r#"{{"awir_version":"0.1","workflow_id":"t","version":"0.1.0",
            "schema_artifacts":[{{"id":"sa1","sha256":"{h}","artifact":{}}}],
            "nodes":[
              {{"id":"gen","type":"llm_step","schema_artifact":"sa1","prompt":"produce x"}},
              {{"id":"call","type":"tool_call","tool":"lookup","input_from":"gen"}},
              {{"id":"end","type":"terminate","output_from":"call"}}
            ],
            "edges":[
              {{"from":"gen","to":"call"}},
              {{"from":"call","to":"end"}}
            ]}}"#,
            serde_json::to_string(&air).unwrap()
        )
    }

    #[test]
    fn executes_tool_chain_end_to_end() {
        let doc = parse_awir(&awir_doc()).unwrap();
        let mut ex = Executor::new(&doc, TOY, Box::new(FirstAllowed), Box::new(EchoTools));
        let res = ex.run().unwrap();
        assert_eq!(res.executed, vec!["gen", "call", "end"]);
        assert!(res.output.starts_with("lookup("));
        assert_eq!(res.trace.len(), 3);
        assert_eq!(res.trace[0].kind, "llm_step");
        assert!(!res.trace[0].token_ids.is_empty());
        assert_eq!(res.trace[1].tool.as_deref(), Some("lookup"));
    }

    #[test]
    fn branch_is_unsupported_at_exec_time() {
        let air = air_value(r#"{"type":"string"}"#);
        let d = format!(
            r#"{{"awir_version":"0.1","workflow_id":"t","version":"0.1.0",
            "schema_artifacts":[{{"id":"sa1","artifact":{}}}],
            "nodes":[{{"id":"b","type":"branch","condition":"x"}},
                     {{"id":"e","type":"terminate"}}],
            "edges":[{{"from":"b","to":"e"}}]}}"#,
            serde_json::to_string(&air).unwrap()
        );
        let doc = parse_awir(&d).unwrap();
        let mut ex = Executor::new(&doc, TOY, Box::new(FirstAllowed), Box::new(EchoTools));
        assert!(matches!(ex.run(), Err(AwError::IRUnsupported { .. })));
    }

    #[test]
    fn llm_step_produces_schema_valid_output() {
        let doc = parse_awir(&awir_doc()).unwrap();
        let mut ex = Executor::new(&doc, TOY, Box::new(FirstAllowed), Box::new(EchoTools));
        let res = ex.run().unwrap();
        let gen_out = &res.trace[0].output;
        let v: serde_json::Value = serde_json::from_str(gen_out).unwrap();
        assert!(v.get("x").is_some());
    }
}
