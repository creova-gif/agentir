//! AW-IR v0 reference executor (docs/architecture/AW_IR.md §Executor).
//!
//! In-process, deterministic-order executor for sequential chains:
//! `llm_step → tool_call → … → terminate`, plus `branch` nodes with
//! declared `cases` (deterministic eq/ne/exists/lt/gt routing on a JSON
//! pointer into the control predecessor's output). `parallel_join`
//! parses and validates but is rejected with `IRUnsupported`.
//!
//! Placement decision (Phase-2 gate A-1): in-process reference executor.
//! Real decoding is supplied through the [`Generator`] seam; tool
//! execution through [`ToolRunner`]. A runtime plugin (vLLM/SGLang) can
//! implement these traits without format changes.

use crate::awir::{
    eval_predicate, fnv1a64, AwBranchOp, AwDoc, AwError, AwNode, AwNodeKind, EdgeKind,
};
use crate::{Artifact, Vocab};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Cross-run KV-prefix accounting — the prototype half of the
/// cross-turn reuse gate (MASTER_PLAN §10, Phase 2).
///
/// v0 semantics: a step's prefix content is its `prompt` text, hashed
/// with FNV-1a. A [`PrefixCache`] shared across `run()` calls (via
/// [`Executor::with_prefix_cache`]) models cross-turn reuse — turn N+1
/// hits the prefix turn N registered. Identical id + different content
/// is a hard [`AwError::StalePrefix`]: the executor refuses to reuse
/// KV that does not match.
#[derive(Debug, Default)]
pub struct PrefixCache {
    seen: HashMap<String, u64>,
    /// Same id + same content seen before.
    pub hits: u64,
    /// First-time prefix registrations.
    pub misses: u64,
}

impl PrefixCache {
    /// Record use of `prefix` bound to content hash `h`.
    /// `Ok(true)` = hit, `Ok(false)` = miss; `Err` = same id, different
    /// content ([`AwError::StalePrefix`]).
    pub fn record(&mut self, prefix: &str, h: u64) -> Result<bool, AwError> {
        match self.seen.get(prefix) {
            Some(&cached) if cached != h => Err(AwError::StalePrefix {
                prefix: prefix.to_string(),
                cached,
                got: h,
            }),
            Some(_) => {
                self.hits += 1;
                Ok(true)
            }
            None => {
                self.seen.insert(prefix.to_string(), h);
                self.misses += 1;
                Ok(false)
            }
        }
    }
}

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
    /// KV-prefix id for `llm_step` nodes that declare one.
    pub kv_prefix: Option<String>,
    /// Whether this step's prefix content was already registered in the
    /// prefix cache (a KV-reuse hit).
    pub prefix_reused: bool,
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
    fn begin_step(&mut self, _prompt: &str, _schema: &serde_json::Value) -> Result<(), AwError> {
        Ok(())
    }

    /// Pick the next token from `allowed` ids. Return `None` to stop
    /// (treated as EOS; `MaskProvider::finish` still validates).
    fn pick(&mut self, allowed: &[u32]) -> Result<Option<u32>, AwError>;

    /// Provenance descriptor recorded into `agentir-exec/0.1` evidence
    /// records (`generator` field) — which producer emitted the tokens:
    /// provider endpoint/model/mode for HTTP generators, replay path for
    /// conformance replays. Must never carry credentials.
    fn describe(&self) -> Option<serde_json::Value> {
        None
    }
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
    /// Generator provenance recorded into evidence records
    /// (`Generator::describe`).
    pub generator: Option<serde_json::Value>,
}

impl RunResult {
    /// Execution-evidence record (`agentir-exec/0.1`) — the
    /// conformance/lineage unit callers append to `meta.executions`
    /// in the AW-IR document (spec: docs/architecture/AW_IR.md).
    ///
    /// Deterministic: identical runs produce identical records except
    /// for the caller-supplied `run_id`/`recorded_at`. The executor
    /// owns no I/O, so wall-clock identity is the caller's job.
    /// Hashes are fnv1a-64 — integrity/lineage, not signatures.
    pub fn evidence(
        &self,
        doc: &AwDoc,
        run_id: Option<&str>,
        recorded_at: Option<&str>,
    ) -> serde_json::Value {
        let events = evidence_events(doc, &self.trace);
        serde_json::json!({
            "record": "agentir-exec/0.1",
            "run_id": run_id,
            "recorded_at": recorded_at,
            "workflow_id": doc.workflow_id,
            "workflow_version": doc.version,
            "source_framework": doc.source_framework,
            "doc_fingerprint": crate::awir::doc_fingerprint(doc),
            "generator": self.generator,
            "status": "conformant",
            "executed": self.executed,
            "events": events,
            "output": self.output,
            "output_hash": format!("{:016x}", fnv1a64(self.output.as_bytes())),
        })
    }
}

/// Per-event serialization shared by conformant and failed-run
/// evidence records (`agentir-exec/0.1`).
fn evidence_events(doc: &AwDoc, trace: &[TraceEvent]) -> Vec<serde_json::Value> {
    let artifact_hash = |id: &str| {
        doc.artifact(id)
            .and_then(|a| a.content_hash)
            .map(|h| format!("{h:016x}"))
    };
    trace
        .iter()
        .map(|t| {
            let schema_artifact = doc.node(&t.node).and_then(|n| match &n.kind {
                AwNodeKind::LlmStep {
                    schema_artifact, ..
                } => Some(schema_artifact.as_str()),
                AwNodeKind::ToolCall {
                    args_schema_artifact: Some(id),
                    ..
                } => Some(id.as_str()),
                _ => None,
            });
            serde_json::json!({
                "node": t.node,
                "kind": t.kind,
                "schema_artifact": schema_artifact,
                "artifact_hash": schema_artifact.and_then(artifact_hash),
                "tokens": t.token_ids.len(),
                "output": t.output,
                "output_hash": format!("{:016x}", fnv1a64(t.output.as_bytes())),
                "tool": t.tool,
                "kv_prefix": t.kv_prefix,
                "prefix_reused": t.prefix_reused,
            })
        })
        .collect()
}

/// `llm_step` output: produced text, emitted token ids, and the
/// KV-prefix use record — `Some((prefix_id, was_cache_hit))` when the
/// node declares a `kv_prefix`.
type LlmStepOutput = (String, Vec<u32>, Option<(String, bool)>);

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
    /// Per-run prefix accounting (used when no shared cache is set).
    prefix_cache: PrefixCache,
    /// Optional cross-run prefix cache — share one `Arc` across
    /// `Executor`s/runs to model cross-turn KV-prefix reuse.
    shared_prefix_cache: Option<Arc<Mutex<PrefixCache>>>,
    /// Events for nodes completed so far — retained on failure so
    /// [`Executor::failure_evidence`] can record the partial trail.
    trace: Vec<TraceEvent>,
    /// Node ids visited so far, in order. The last entry is the node a
    /// failed run died in (it has no matching trace event).
    executed: Vec<String>,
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
            prefix_cache: PrefixCache::default(),
            shared_prefix_cache: None,
            trace: Vec::new(),
            executed: Vec::new(),
        }
    }

    pub fn with_max_step_tokens(mut self, n: usize) -> Self {
        self.max_step_tokens = n;
        self
    }

    /// Share a [`PrefixCache`] across runs — the cross-turn KV-prefix
    /// reuse prototype. Hits/misses accumulate on the shared cache.
    pub fn with_prefix_cache(mut self, cache: Arc<Mutex<PrefixCache>>) -> Self {
        self.shared_prefix_cache = Some(cache);
        self
    }

    /// Execution-evidence record for a FAILED run — the same
    /// `agentir-exec/0.1` schema as [`RunResult::evidence`], with
    /// `status` reflecting the failure and `events` covering only the
    /// nodes that completed before it. `failed_at` names the node the
    /// run died in; `error`/`error_kind` carry the cause. A conformance
    /// trail that only records successes would be self-serving — mask
    /// violations are the auditable event this exists for.
    ///
    /// Call after [`Executor::run`] returns `Err`; the partial trace is
    /// retained on the executor for exactly this purpose.
    pub fn failure_evidence(
        &self,
        doc: &AwDoc,
        err: &AwError,
        run_id: Option<&str>,
        recorded_at: Option<&str>,
    ) -> serde_json::Value {
        // Decode failures are conformance verdicts — the model emitted
        // output the schema rejected. Everything else is infra.
        let (status, error_kind) = match err {
            AwError::Masked { .. } => ("violated", "masked"),
            AwError::Decode(crate::DecodeError::DeadEnd { .. }) => ("violated", "dead_end"),
            AwError::Decode(crate::DecodeError::IncompleteOutput { .. }) => {
                ("violated", "incomplete_output")
            }
            AwError::Decode(crate::DecodeError::BackendFailure(_)) => ("failed", "mask_backend"),
            AwError::Tool { .. } => ("failed", "tool"),
            AwError::Generator(_) => ("failed", "generator"),
            AwError::StalePrefix { .. } => ("failed", "stale_prefix"),
            AwError::ArtifactCorrupt { .. } => ("failed", "artifact_corrupt"),
            _ => ("failed", "internal"),
        };
        serde_json::json!({
            "record": "agentir-exec/0.1",
            "run_id": run_id,
            "recorded_at": recorded_at,
            "workflow_id": doc.workflow_id,
            "workflow_version": doc.version,
            "source_framework": doc.source_framework,
            "doc_fingerprint": crate::awir::doc_fingerprint(doc),
            "generator": self.generator.describe(),
            "status": status,
            "failed_at": self.executed.last(),
            "error": err.to_string(),
            "error_kind": error_kind,
            "executed": self.executed,
            "events": evidence_events(doc, &self.trace),
            "output": null,
            "output_hash": null,
        })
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
        self.trace.clear();
        self.executed.clear();
        let mut current = entry.id.clone();

        loop {
            let node = self
                .doc
                .node(&current)
                .ok_or_else(|| AwError::IRInvalid(format!("missing node `{current}`")))?;
            self.executed.push(node.id.clone());

            let (kind_tag, output, token_ids, tool, prefix) = match &node.kind {
                AwNodeKind::LlmStep { .. } | AwNodeKind::ToolCall { .. } => {
                    self.dispatch_step(node, &outputs)?
                }
                AwNodeKind::Terminate { output_from } => {
                    let out = output_from
                        .as_ref()
                        .and_then(|id| outputs.get(id).cloned())
                        .unwrap_or_default();
                    self.trace.push(TraceEvent {
                        node: node.id.clone(),
                        kind: "terminate",
                        token_ids: vec![],
                        output: out.clone(),
                        tool: None,
                        kv_prefix: None,
                        prefix_reused: false,
                    });
                    return Ok(RunResult {
                        output: out,
                        trace: std::mem::take(&mut self.trace),
                        executed: std::mem::take(&mut self.executed),
                        generator: self.generator.describe(),
                    });
                }
                AwNodeKind::Branch { condition, cases } => {
                    let preds: Vec<&str> = self
                        .doc
                        .edges
                        .iter()
                        .filter(|e| e.kind == EdgeKind::Control && e.to == node.id)
                        .map(|e| e.from.as_str())
                        .collect();
                    if preds.len() != 1 {
                        return Err(AwError::IRInvalid(format!(
                            "branch `{}` has {} control predecessors — exactly one required",
                            node.id,
                            preds.len()
                        )));
                    }
                    if cases.is_empty() {
                        return Err(AwError::IRUnsupported {
                            ty: format!(
                                "branch ({condition}) — no cases declared; imported `router:*` conditions cannot execute"
                            ),
                            path: node.id.clone(),
                        });
                    }
                    let input_str = outputs.get(preds[0]).cloned().unwrap_or_default();
                    let input: serde_json::Value =
                        serde_json::from_str(&input_str).map_err(|_| {
                            AwError::IRInvalid(format!(
                                "branch `{}` input is not JSON — cannot evaluate `{condition}`",
                                node.id
                            ))
                        })?;
                    let ptr = if condition.starts_with('/') {
                        condition.clone()
                    } else {
                        format!("/{condition}")
                    };
                    let resolved = input
                        .pointer(&ptr)
                        .cloned()
                        .unwrap_or(serde_json::Value::Null);
                    let took = cases
                        .iter()
                        .find(|c| eval_predicate(&input, &ptr, c.op, c.value.as_ref()))
                        .or_else(|| cases.iter().find(|c| c.op == AwBranchOp::Default))
                        .map(|c| c.to.clone())
                        .ok_or_else(|| {
                            AwError::IRInvalid(format!(
                                "branch `{}` matched no case at `{condition}` (resolved {resolved}) and has no default",
                                node.id
                            ))
                        })?;
                    self.trace.push(TraceEvent {
                        node: node.id.clone(),
                        kind: "branch",
                        token_ids: vec![],
                        output: serde_json::json!({"resolved": resolved, "took": took}).to_string(),
                        tool: None,
                        kv_prefix: None,
                        prefix_reused: false,
                    });
                    outputs.insert(node.id.clone(), resolved.to_string());
                    current = took;
                    continue;
                }
                AwNodeKind::Repeat {
                    body,
                    max_iterations,
                    until,
                } => {
                    // Validation guarantees: `body` is an llm_step/tool_call,
                    // a declared control successor owned solely by this node,
                    // and the only other successor is the exit edge.
                    let doc = self.doc;
                    let body_node = doc.node(body).ok_or_else(|| {
                        AwError::IRInvalid(format!("repeat `{}` missing body `{body}`", node.id))
                    })?;
                    let exit = doc
                        .successors(&node.id)
                        .into_iter()
                        .find(|s| s.id != *body)
                        .map(|s| s.id.clone())
                        .ok_or_else(|| {
                            AwError::IRInvalid(format!("repeat `{}` has no exit edge", node.id))
                        })?;
                    let mut iterations = 0u32;
                    let mut last;
                    let mut exited_on = "max_iterations";
                    loop {
                        let (tag, out, ids, tool_used, prefix) =
                            self.dispatch_step(body_node, &outputs)?;
                        iterations += 1;
                        self.executed.push(body_node.id.clone());
                        let (kv_prefix, prefix_reused) = match prefix {
                            Some((id, hit)) => (Some(id), hit),
                            None => (None, false),
                        };
                        self.trace.push(TraceEvent {
                            node: body_node.id.clone(),
                            kind: tag,
                            token_ids: ids,
                            output: out.clone(),
                            tool: tool_used,
                            kv_prefix,
                            prefix_reused,
                        });
                        outputs.insert(body_node.id.clone(), out.clone());
                        last = out;
                        if let Some(pred) = until {
                            let parsed: serde_json::Value =
                                serde_json::from_str(&last).map_err(|_| {
                                    AwError::IRInvalid(format!(
                                        "repeat `{}` body output is not JSON — cannot evaluate `until`",
                                        node.id
                                    ))
                                })?;
                            if eval_predicate(
                                &parsed,
                                &pred.condition,
                                pred.op,
                                pred.value.as_ref(),
                            ) {
                                exited_on = "until";
                                break;
                            }
                        }
                        if iterations >= *max_iterations {
                            break;
                        }
                    }
                    self.trace.push(TraceEvent {
                        node: node.id.clone(),
                        kind: "repeat",
                        token_ids: vec![],
                        output: serde_json::json!({
                            "body": body,
                            "iterations": iterations,
                            "exited_on": exited_on,
                        })
                        .to_string(),
                        tool: None,
                        kv_prefix: None,
                        prefix_reused: false,
                    });
                    outputs.insert(node.id.clone(), last);
                    current = exit;
                    continue;
                }
                AwNodeKind::ParallelJoin => {
                    return Err(AwError::IRUnsupported {
                        ty: "parallel_join".into(),
                        path: node.id.clone(),
                    })
                }
            };

            let (kv_prefix, prefix_reused) = match prefix {
                Some((id, hit)) => (Some(id), hit),
                None => (None, false),
            };
            self.trace.push(TraceEvent {
                node: node.id.clone(),
                kind: kind_tag,
                token_ids,
                output: output.clone(),
                tool,
                kv_prefix,
                prefix_reused,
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

    /// Run one `llm_step`/`tool_call` node and return its trace tuple
    /// `(kind_tag, output, token_ids, tool, prefix)`. Shared by the
    /// control-flow loop and `repeat` bodies — the body of a repeat is
    /// dispatched through exactly the same path as a linear step.
    #[allow(clippy::type_complexity)]
    fn dispatch_step(
        &mut self,
        node: &AwNode,
        outputs: &HashMap<String, String>,
    ) -> Result<
        (
            &'static str,
            String,
            Vec<u32>,
            Option<String>,
            Option<(String, bool)>,
        ),
        AwError,
    > {
        match &node.kind {
            AwNodeKind::LlmStep {
                schema_artifact,
                prompt,
                kv_prefix,
            } => {
                let (text, ids, pfx) =
                    self.run_llm_step(node, schema_artifact, prompt, kv_prefix.as_deref())?;
                Ok(("llm_step", text, ids, None, pfx))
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
                Ok(("tool_call", out, vec![], Some(tool.clone()), None))
            }
            _ => Err(AwError::IRUnsupported {
                ty: "node as repeat body — v0 bodies are llm_step or tool_call".into(),
                path: node.id.clone(),
            }),
        }
    }

    /// Returns [`LlmStepOutput`].
    fn run_llm_step(
        &mut self,
        node: &AwNode,
        schema_artifact: &str,
        prompt: &str,
        kv_prefix: Option<&str>,
    ) -> Result<LlmStepOutput, AwError> {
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

        // KV-prefix accounting: v0 binds prefix content to the prompt
        // text (FNV-1a). Same id + different content = StalePrefix.
        let prefix_use = match kv_prefix {
            Some(pid) => {
                let h = fnv1a64(prompt.as_bytes());
                let hit = if let Some(shared) = &self.shared_prefix_cache {
                    let mut g = shared
                        .lock()
                        .map_err(|_| AwError::Generator("prefix cache poisoned".into()))?;
                    g.record(pid, h)?
                } else {
                    self.prefix_cache.record(pid, h)?
                };
                Some((pid.to_string(), hit))
            }
            None => None,
        };

        // Feed the prompt as context — unconstrained prefix. The schema
        // FSM starts fresh; prompt tokens are not part of the document.
        let _ = prompt; // v0: prompt is metadata for the runtime; constrained output starts at the FSM root.

        let mut ids_out = Vec::new();
        for _ in 0..self.max_step_tokens {
            if provider.is_complete() {
                break;
            }
            let allowed: Vec<u32> = provider.mask().iter_allowed().map(|i| i as u32).collect();
            let Some(id) = self.generator.pick(&allowed)? else {
                break;
            };
            provider.feed_ids(&[id])?;
            ids_out.push(id);
        }
        provider.finish()?;
        // Joint decode: per-token text() concatenation corrupts output
        // when BPE merges span token boundaries.
        let produced = self.vocab.decode(&ids_out);
        let _ = node;
        Ok((produced, ids_out, prefix_use))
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
    fn evidence_record_is_deterministic_and_linked() {
        let doc = parse_awir(&awir_doc()).unwrap();
        let run = || {
            Executor::new(&doc, TOY, Box::new(FirstAllowed), Box::new(EchoTools))
                .run()
                .unwrap()
        };
        let e1 = run().evidence(&doc, None, None);
        let e2 = run().evidence(&doc, None, None);
        assert_eq!(e1, e2, "same run must produce identical evidence");
        assert_eq!(e1["record"], "agentir-exec/0.1");
        assert_eq!(e1["status"], "conformant");
        assert_eq!(e1["executed"], serde_json::json!(["gen", "call", "end"]));
        // Lineage: doc fingerprint + per-event artifact hashes.
        assert_eq!(
            e1["doc_fingerprint"].as_str().unwrap(),
            crate::awir::doc_fingerprint(&doc)
        );
        let gen = &e1["events"][0];
        assert_eq!(gen["schema_artifact"], "sa1");
        assert!(gen["artifact_hash"].is_string());
        assert!(gen["output_hash"].is_string());
        assert_eq!(
            gen["output_hash"].as_str().unwrap(),
            format!(
                "{:016x}",
                crate::awir::fnv1a64(gen["output"].as_str().unwrap().as_bytes())
            )
        );
        // Caller-supplied fields surface; hashes stay identical.
        let e3 = run().evidence(&doc, Some("run-7"), Some("1733"));
        assert_eq!(e3["run_id"], "run-7");
        assert_eq!(e3["doc_fingerprint"], e1["doc_fingerprint"]);
    }

    #[test]
    fn meta_executions_parse_tolerantly() {
        // Prior evidence records in the doc are data, not inputs —
        // parse must neither reject nor mangle them.
        let mut v: serde_json::Value = serde_json::from_str(&awir_doc()).unwrap();
        v["meta"] = serde_json::json!({
            "verification": "verified",
            "executions": [{"record": "agentir-exec/0.1", "status": "conformant"}],
        });
        let doc = parse_awir(&v.to_string()).unwrap();
        assert_eq!(doc.verification, "verified");
    }

    /// Tool runner that emits fixed JSON — gives a branch real input
    /// to resolve its condition against.
    struct JsonTools;
    impl ToolRunner for JsonTools {
        fn call(&mut self, _tool: &str, _args_json: &str) -> Result<String, AwError> {
            Ok(r#"{"severity":"high"}"#.into())
        }
    }

    /// gen(tool_call) → b(branch on `condition`) → {hi,lo} → end.
    fn branch_doc_on(condition: &str, cases: &str) -> String {
        format!(
            r#"{{"awir_version":"0.1","workflow_id":"t","version":"0.1.0",
            "nodes":[
              {{"id":"gen","type":"tool_call","tool":"triage"}},
              {{"id":"b","type":"branch","condition":"{condition}","cases":{cases}}},
              {{"id":"hi","type":"tool_call","tool":"escalate","input_from":"gen"}},
              {{"id":"lo","type":"tool_call","tool":"log","input_from":"gen"}},
              {{"id":"end","type":"terminate"}}
            ],
            "edges":[
              {{"from":"gen","to":"b"}},
              {{"from":"b","to":"hi"}},
              {{"from":"b","to":"lo"}},
              {{"from":"hi","to":"end"}},
              {{"from":"lo","to":"end"}}
            ]}}"#
        )
    }

    fn branch_doc(cases: &str) -> String {
        branch_doc_on("severity", cases)
    }

    /// Tool runner answering fixed JSON per tool name — sequential
    /// responses pop in order, last response repeats (steady state).
    struct MapTools(Vec<(&'static str, Vec<&'static str>)>);
    impl ToolRunner for MapTools {
        fn call(&mut self, tool: &str, _args_json: &str) -> Result<String, AwError> {
            let Some((_, queue)) = self.0.iter_mut().find(|(name, _)| *name == tool) else {
                return Err(AwError::Tool {
                    tool: tool.into(),
                    reason: "unmapped tool".into(),
                });
            };
            let out = queue.first().copied().unwrap_or("{}").to_string();
            if queue.len() > 1 {
                queue.remove(0);
            }
            Ok(out)
        }
    }

    #[test]
    fn branch_without_cases_is_unsupported() {
        // Imported `router:*` conditions carry no cases — structure parses,
        // the executor refuses rather than guessing a route.
        let doc = parse_awir(&branch_doc("[]")).unwrap();
        let mut ex = Executor::new(&doc, TOY, Box::new(FirstAllowed), Box::new(JsonTools));
        assert!(matches!(ex.run(), Err(AwError::IRUnsupported { .. })));
    }

    #[test]
    fn branch_routes_on_eq() {
        let doc = parse_awir(&branch_doc(
            r#"[{"eq":"high","to":"hi"},{"default":true,"to":"lo"}]"#,
        ))
        .unwrap();
        let mut ex = Executor::new(&doc, TOY, Box::new(FirstAllowed), Box::new(JsonTools));
        let res = ex.run().unwrap();
        assert_eq!(res.executed, vec!["gen", "b", "hi", "end"]);
        // The routing decision lands in the trace as evidence.
        let ev = res.trace.iter().find(|e| e.kind == "branch").unwrap();
        let routing: serde_json::Value = serde_json::from_str(&ev.output).unwrap();
        assert_eq!(routing["resolved"], "high");
        assert_eq!(routing["took"], "hi");
    }

    #[test]
    fn branch_falls_to_default() {
        // Resolved "high" matches no `eq` — the default arm wins.
        let doc = parse_awir(&branch_doc(
            r#"[{"eq":"low","to":"hi"},{"default":true,"to":"lo"}]"#,
        ))
        .unwrap();
        let mut ex = Executor::new(&doc, TOY, Box::new(FirstAllowed), Box::new(JsonTools));
        let res = ex.run().unwrap();
        assert_eq!(res.executed, vec!["gen", "b", "lo", "end"]);
    }

    #[test]
    fn branch_dead_end_is_an_honest_error() {
        // No match and no default → IRInvalid, never a guessed route.
        let doc = parse_awir(&branch_doc(r#"[{"eq":"low","to":"lo"}]"#)).unwrap();
        let mut ex = Executor::new(&doc, TOY, Box::new(FirstAllowed), Box::new(JsonTools));
        assert!(matches!(ex.run(), Err(AwError::IRInvalid(_))));
    }

    #[test]
    fn branch_case_must_target_a_control_successor() {
        // Edges are the truth — a case pointing outside the branch's
        // declared successors fails at parse time.
        let d = r#"{"awir_version":"0.1","workflow_id":"t","version":"0.1.0",
            "nodes":[
              {"id":"gen","type":"tool_call","tool":"triage"},
              {"id":"b","type":"branch","condition":"severity",
               "cases":[{"eq":"high","to":"lo"}]},
              {"id":"hi","type":"tool_call","tool":"escalate"},
              {"id":"lo","type":"tool_call","tool":"log"},
              {"id":"end","type":"terminate"}
            ],
            "edges":[
              {"from":"gen","to":"b"},
              {"from":"b","to":"hi"},
              {"from":"hi","to":"end"}
            ]}"#;
        assert!(matches!(parse_awir(d), Err(AwError::IRInvalid(_))));
    }

    // ---- §10a semantics integration tests ----
    //
    // Each row of the §10a semantics table gets a test that fails if the
    // semantic is removed: branch predicates (eq/ne/exists/lt/gt),
    // bounded repeat, name-binding, unbounded-cycle rejection, and the
    // `<runtime>`/`pin` contract.

    #[test]
    fn branch_routes_on_ne() {
        // "high" != "low" → ne case wins over the default.
        let doc = parse_awir(&branch_doc(
            r#"[{"op":"ne","value":"low","to":"hi"},{"default":true,"to":"lo"}]"#,
        ))
        .unwrap();
        let mut ex = Executor::new(&doc, TOY, Box::new(FirstAllowed), Box::new(JsonTools));
        let res = ex.run().unwrap();
        assert_eq!(res.executed, vec!["gen", "b", "hi", "end"]);
    }

    #[test]
    fn branch_routes_on_exists() {
        // `severity` resolves → exists case wins.
        let doc = parse_awir(&branch_doc(
            r#"[{"op":"exists","to":"hi"},{"default":true,"to":"lo"}]"#,
        ))
        .unwrap();
        let mut ex = Executor::new(&doc, TOY, Box::new(FirstAllowed), Box::new(JsonTools));
        let res = ex.run().unwrap();
        assert_eq!(res.executed, vec!["gen", "b", "hi", "end"]);
    }

    #[test]
    fn branch_exists_miss_falls_to_default() {
        // Pointer resolves nothing → exists does not match → default.
        let doc = parse_awir(&branch_doc_on(
            "missing",
            r#"[{"op":"exists","to":"hi"},{"default":true,"to":"lo"}]"#,
        ))
        .unwrap();
        let mut ex = Executor::new(&doc, TOY, Box::new(FirstAllowed), Box::new(JsonTools));
        let res = ex.run().unwrap();
        assert_eq!(res.executed, vec!["gen", "b", "lo", "end"]);
    }

    #[test]
    fn branch_routes_on_lt_and_gt() {
        // Scalar comparison on the resolved value — 7 > 3, not < 3.
        let tools = || {
            MapTools(vec![
                ("triage", vec![r#"{"n":7}"#]),
                ("escalate", vec!["{}"]),
                ("log", vec!["{}"]),
            ])
        };
        let doc = parse_awir(&branch_doc_on(
            "n",
            r#"[{"op":"gt","value":3,"to":"hi"},{"op":"lt","value":3,"to":"lo"}]"#,
        ))
        .unwrap();
        let mut ex = Executor::new(&doc, TOY, Box::new(FirstAllowed), Box::new(tools()));
        let res = ex.run().unwrap();
        assert_eq!(res.executed, vec!["gen", "b", "hi", "end"]);

        // Type-mismatched lt/gt operands never match — honest miss.
        let doc = parse_awir(&branch_doc_on(
            "n",
            r#"[{"op":"lt","value":"seven","to":"hi"},{"default":true,"to":"lo"}]"#,
        ))
        .unwrap();
        let mut ex = Executor::new(&doc, TOY, Box::new(FirstAllowed), Box::new(tools()));
        let res = ex.run().unwrap();
        assert_eq!(res.executed, vec!["gen", "b", "lo", "end"]);
    }

    #[test]
    fn branch_rejects_unknown_case_op() {
        assert!(matches!(
            parse_awir(&branch_doc(r#"[{"op":"in","value":"x","to":"hi"}]"#)),
            Err(AwError::IRInvalid(_))
        ));
        // A case with no predicate at all is malformed, not a default.
        assert!(matches!(
            parse_awir(&branch_doc(r#"[{"to":"hi"}]"#)),
            Err(AwError::IRInvalid(_))
        ));
    }

    // ---- §10a: bounded repeat ----

    /// gen(tool_call) → r(repeat body=poll, exit=next) → next → end.
    /// The loop is internal to `r` — `poll` is a declared successor with
    /// no edges of its own, so the control graph stays a DAG.
    fn repeat_doc(until: &str, max_iterations: u32) -> String {
        format!(
            r#"{{"awir_version":"0.1","workflow_id":"t","version":"0.1.0",
            "nodes":[
              {{"id":"gen","type":"tool_call","tool":"kickoff"}},
              {{"id":"r","type":"repeat","body":"poll","max_iterations":{max_iterations}{until}}},
              {{"id":"poll","type":"tool_call","tool":"poll_status","input_from":"gen"}},
              {{"id":"next","type":"tool_call","tool":"finalize","input_from":"r"}},
              {{"id":"end","type":"terminate","output_from":"next"}}
            ],
            "edges":[
              {{"from":"gen","to":"r"}},
              {{"from":"r","to":"poll"}},
              {{"from":"r","to":"next"}},
              {{"from":"next","to":"end"}}
            ]}}"#
        )
    }

    #[test]
    fn repeat_exits_on_until() {
        // Poll returns pending twice then done — the exit predicate
        // evaluates the body's output each iteration.
        let doc = parse_awir(&repeat_doc(
            r#","until":{"condition":"status","op":"eq","value":"done"}"#,
            5,
        ))
        .unwrap();
        let tools = MapTools(vec![
            ("kickoff", vec![r#"{"job":"j1"}"#]),
            (
                "poll_status",
                vec![
                    r#"{"status":"pending"}"#,
                    r#"{"status":"pending"}"#,
                    r#"{"status":"done"}"#,
                ],
            ),
            ("finalize", vec![r#"{"ok":true}"#]),
        ]);
        let mut ex = Executor::new(&doc, TOY, Box::new(FirstAllowed), Box::new(tools));
        let res = ex.run().unwrap();
        assert_eq!(
            res.executed,
            vec!["gen", "r", "poll", "poll", "poll", "next", "end"]
        );
        // The repeat event lands in the trace as routing evidence.
        let ev = res.trace.iter().find(|e| e.kind == "repeat").unwrap();
        let summary: serde_json::Value = serde_json::from_str(&ev.output).unwrap();
        assert_eq!(summary["iterations"], 3);
        assert_eq!(summary["exited_on"], "until");
        // The repeat's bound output is the body's last output — `next`
        // saw {"status":"done"} via input_from.
    }

    #[test]
    fn repeat_hits_max_iterations() {
        // Exit predicate never matches — max_iterations bounds the loop.
        let doc = parse_awir(&repeat_doc(
            r#","until":{"condition":"status","op":"eq","value":"done"}"#,
            4,
        ))
        .unwrap();
        let tools = MapTools(vec![
            ("kickoff", vec![r#"{"job":"j1"}"#]),
            ("poll_status", vec![r#"{"status":"pending"}"#]),
            ("finalize", vec![r#"{"ok":true}"#]),
        ]);
        let mut ex = Executor::new(&doc, TOY, Box::new(FirstAllowed), Box::new(tools));
        let res = ex.run().unwrap();
        assert_eq!(
            res.executed,
            vec!["gen", "r", "poll", "poll", "poll", "poll", "next", "end"]
        );
        let ev = res.trace.iter().find(|e| e.kind == "repeat").unwrap();
        let summary: serde_json::Value = serde_json::from_str(&ev.output).unwrap();
        assert_eq!(summary["iterations"], 4);
        assert_eq!(summary["exited_on"], "max_iterations");
    }

    #[test]
    fn repeat_without_until_runs_exactly_max_iterations() {
        let doc = parse_awir(&repeat_doc("", 3)).unwrap();
        let tools = MapTools(vec![
            ("kickoff", vec![r#"{"job":"j1"}"#]),
            ("poll_status", vec![r#"{"status":"pending"}"#]),
            ("finalize", vec![r#"{"ok":true}"#]),
        ]);
        let mut ex = Executor::new(&doc, TOY, Box::new(FirstAllowed), Box::new(tools));
        let res = ex.run().unwrap();
        assert_eq!(res.executed.iter().filter(|n| **n == "poll").count(), 3);
    }

    #[test]
    fn repeat_requires_bounded_iterations_and_two_successors() {
        // max_iterations 0 is not a bound.
        assert!(matches!(
            parse_awir(&repeat_doc("", 0)),
            Err(AwError::IRInvalid(_))
        ));
        // No exit edge — the loop would have nowhere to go.
        let no_exit = r#"{"awir_version":"0.1","workflow_id":"t","version":"0.1.0",
            "nodes":[
              {"id":"gen","type":"tool_call","tool":"kickoff"},
              {"id":"r","type":"repeat","body":"poll","max_iterations":3},
              {"id":"poll","type":"tool_call","tool":"poll_status"},
              {"id":"end","type":"terminate"}
            ],
            "edges":[
              {"from":"gen","to":"r"},
              {"from":"r","to":"poll"},
              {"from":"gen","to":"end"}
            ]}"#;
        assert!(matches!(parse_awir(no_exit), Err(AwError::IRInvalid(_))));
    }

    #[test]
    fn repeat_body_is_a_subroutine() {
        // Body not a declared control successor of the repeat.
        let stray_body = r#"{"awir_version":"0.1","workflow_id":"t","version":"0.1.0",
            "nodes":[
              {"id":"gen","type":"tool_call","tool":"kickoff"},
              {"id":"r","type":"repeat","body":"poll","max_iterations":3},
              {"id":"poll","type":"tool_call","tool":"poll_status"},
              {"id":"next","type":"tool_call","tool":"finalize"},
              {"id":"end","type":"terminate"}
            ],
            "edges":[
              {"from":"gen","to":"r"},
              {"from":"r","to":"next"},
              {"from":"next","to":"end"}
            ]}"#;
        assert!(matches!(parse_awir(stray_body), Err(AwError::IRInvalid(_))));

        // Body shared with another predecessor — ambiguous ownership.
        let shared_body = r#"{"awir_version":"0.1","workflow_id":"t","version":"0.1.0",
            "nodes":[
              {"id":"gen","type":"tool_call","tool":"kickoff"},
              {"id":"r","type":"repeat","body":"poll","max_iterations":3},
              {"id":"poll","type":"tool_call","tool":"poll_status"},
              {"id":"next","type":"tool_call","tool":"finalize"},
              {"id":"end","type":"terminate"}
            ],
            "edges":[
              {"from":"gen","to":"r"},
              {"from":"gen","to":"poll"},
              {"from":"r","to":"poll"},
              {"from":"r","to":"next"},
              {"from":"next","to":"end"}
            ]}"#;
        assert!(matches!(
            parse_awir(shared_body),
            Err(AwError::IRInvalid(_))
        ));

        // Body with its own control edges is a chain, not a single node.
        let chained_body = r#"{"awir_version":"0.1","workflow_id":"t","version":"0.1.0",
            "nodes":[
              {"id":"gen","type":"tool_call","tool":"kickoff"},
              {"id":"r","type":"repeat","body":"poll","max_iterations":3},
              {"id":"poll","type":"tool_call","tool":"poll_status"},
              {"id":"side","type":"tool_call","tool":"extra"},
              {"id":"next","type":"tool_call","tool":"finalize"},
              {"id":"end","type":"terminate"}
            ],
            "edges":[
              {"from":"gen","to":"r"},
              {"from":"r","to":"poll"},
              {"from":"poll","to":"side"},
              {"from":"r","to":"next"},
              {"from":"side","to":"end"},
              {"from":"next","to":"end"}
            ]}"#;
        assert!(matches!(
            parse_awir(chained_body),
            Err(AwError::IRInvalid(_))
        ));

        // A terminate body ends the workflow inside a loop — malformed.
        let terminating = r#"{"awir_version":"0.1","workflow_id":"t","version":"0.1.0",
            "nodes":[
              {"id":"gen","type":"tool_call","tool":"kickoff"},
              {"id":"r","type":"repeat","body":"end","max_iterations":3},
              {"id":"next","type":"tool_call","tool":"finalize"},
              {"id":"end","type":"terminate"}
            ],
            "edges":[
              {"from":"gen","to":"r"},
              {"from":"r","to":"end"},
              {"from":"r","to":"next"},
              {"from":"next","to":"end"}
            ]}"#;
        assert!(matches!(
            parse_awir(terminating),
            Err(AwError::IRInvalid(_))
        ));

        // A nested repeat is well-formed but not executed in v0.
        let nested = r#"{"awir_version":"0.1","workflow_id":"t","version":"0.1.0",
            "nodes":[
              {"id":"gen","type":"tool_call","tool":"kickoff"},
              {"id":"r","type":"repeat","body":"inner","max_iterations":3},
              {"id":"inner","type":"repeat","body":"poll","max_iterations":2},
              {"id":"poll","type":"tool_call","tool":"poll_status"},
              {"id":"next","type":"tool_call","tool":"finalize"},
              {"id":"end","type":"terminate"}
            ],
            "edges":[
              {"from":"gen","to":"r"},
              {"from":"r","to":"inner"},
              {"from":"r","to":"next"},
              {"from":"inner","to":"poll"},
              {"from":"inner","to":"next"},
              {"from":"next","to":"end"}
            ]}"#;
        assert!(matches!(
            parse_awir(nested),
            Err(AwError::IRUnsupported { .. })
        ));
    }

    #[test]
    fn repeat_rejects_unknown_until_op() {
        assert!(matches!(
            parse_awir(&repeat_doc(
                r#","until":{"condition":"status","op":"matches","value":"done"}"#,
                3
            )),
            Err(AwError::IRInvalid(_))
        ));
    }

    // ---- §10a: tool-result binding by name ----

    #[test]
    fn name_binding_feeds_named_output_at_runtime() {
        // §10a: outputs bind to downstream `input_from` refs at runtime —
        // the artifact stores wiring, not values. `next` must receive the
        // repeat's bound output (the body's last output), not a constant.
        let doc = parse_awir(&repeat_doc("", 2)).unwrap();
        struct Capture;
        impl ToolRunner for Capture {
            fn call(&mut self, tool: &str, args_json: &str) -> Result<String, AwError> {
                Ok(match tool {
                    "kickoff" => r#"{"job":"j1"}"#.into(),
                    "poll_status" => r#"{"status":"done"}"#.into(),
                    _ => format!("got:{args_json}"),
                })
            }
        }
        let mut ex = Executor::new(&doc, TOY, Box::new(FirstAllowed), Box::new(Capture));
        let res = ex.run().unwrap();
        let next_ev = res.trace.iter().find(|e| e.node == "next").unwrap();
        assert_eq!(next_ev.output, r#"got:{"status":"done"}"#);
    }

    #[test]
    fn name_binding_unknown_reference_is_rejected() {
        // `input_from` must name a declared node — a dangling binding is
        // a compile error, not a runtime null.
        let d = r#"{"awir_version":"0.1","workflow_id":"t","version":"0.1.0",
            "nodes":[
              {"id":"gen","type":"tool_call","tool":"kickoff"},
              {"id":"call","type":"tool_call","tool":"lookup","input_from":"nope"},
              {"id":"end","type":"terminate"}
            ],
            "edges":[{"from":"gen","to":"call"},{"from":"call","to":"end"}]}"#;
        assert!(matches!(parse_awir(d), Err(AwError::IRInvalid(_))));
    }

    // ---- §10a: <runtime>/pin contract ----

    #[test]
    fn runtime_marker_gets_no_special_binding() {
        // §10a trace-derived inputs: values bind by name only — a literal
        // `<runtime>` is not a binding keyword. The format has no constant
        // fields where captured outputs could hide, so `pin` marking has
        // nothing to attach to yet; both are documented spec-vs-v0 gaps.
        let d = r#"{"awir_version":"0.1","workflow_id":"t","version":"0.1.0",
            "nodes":[
              {"id":"gen","type":"tool_call","tool":"kickoff"},
              {"id":"call","type":"tool_call","tool":"lookup","input_from":"<runtime>"},
              {"id":"end","type":"terminate"}
            ],
            "edges":[{"from":"gen","to":"call"},{"from":"call","to":"end"}]}"#;
        assert!(matches!(parse_awir(d), Err(AwError::IRInvalid(_))));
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

    /// Two llm_steps sharing a kv_prefix id must present identical
    /// prompts (parse-time PrefixConflict otherwise).
    fn two_step_doc(prompt_a: &str, prompt_b: &str) -> String {
        let air = air_value(
            r#"{"type":"object","properties":{"x":{"type":"integer"}},"required":["x"]}"#,
        );
        let h = hash_artifact(&air);
        let pfx_hash = format!("fnv1a:{:016x}", fnv1a64(prompt_a.as_bytes()));
        format!(
            r#"{{"awir_version":"0.1","workflow_id":"t","version":"0.1.0",
            "kv_prefixes":[{{"id":"p1","hash":"{pfx_hash}"}}],
            "schema_artifacts":[{{"id":"sa1","sha256":"{h}","artifact":{}}}],
            "nodes":[
              {{"id":"g1","type":"llm_step","schema_artifact":"sa1","prompt":"{prompt_a}","kv_prefix":"p1"}},
              {{"id":"g2","type":"llm_step","schema_artifact":"sa1","prompt":"{prompt_b}","kv_prefix":"p1"}},
              {{"id":"call","type":"tool_call","tool":"lookup","input_from":"g2"}},
              {{"id":"end","type":"terminate","output_from":"call"}}
            ],
            "edges":[
              {{"from":"g1","to":"g2"}},
              {{"from":"g2","to":"call"}},
              {{"from":"call","to":"end"}}
            ]}}"#,
            serde_json::to_string(&air).unwrap()
        )
    }

    #[test]
    fn shared_kv_prefix_second_step_is_hit() {
        let doc = parse_awir(&two_step_doc("same prompt", "same prompt")).unwrap();
        let mut ex = Executor::new(&doc, TOY, Box::new(FirstAllowed), Box::new(EchoTools));
        let res = ex.run().unwrap();
        assert_eq!(res.trace[0].kv_prefix.as_deref(), Some("p1"));
        assert!(!res.trace[0].prefix_reused);
        assert!(res.trace[1].prefix_reused);
    }

    #[test]
    fn divergent_prompts_under_one_prefix_are_rejected() {
        let err = parse_awir(&two_step_doc("prompt a", "prompt b")).unwrap_err();
        assert!(matches!(err, AwError::PrefixConflict { .. }));
    }

    #[test]
    fn shared_cache_flags_stale_prefix_across_runs() {
        // Two different workflow docs claim the same prefix id with
        // different content — legal individually, conflicting under a
        // shared cross-turn cache.
        let cache = Arc::new(Mutex::new(PrefixCache::default()));
        let doc_a = parse_awir(&two_step_doc("turn one", "turn one")).unwrap();
        let doc_b = parse_awir(&two_step_doc("turn two", "turn two")).unwrap();
        // Doc B has a different prompt → different content hash under
        // the same prefix id. Build a single-step variant of B so its
        // own nodes don't conflict: reuse two_step_doc but prompts are
        // identical within B, so parse passes; the cross-doc divergence
        // is what the shared cache must catch.
        let mut ex_a = Executor::new(&doc_a, TOY, Box::new(FirstAllowed), Box::new(EchoTools))
            .with_prefix_cache(cache.clone());
        ex_a.run().unwrap();
        let mut ex_b = Executor::new(&doc_b, TOY, Box::new(FirstAllowed), Box::new(EchoTools))
            .with_prefix_cache(cache.clone());
        // B's g1 prompt differs from A's → StalePrefix on first step.
        assert!(matches!(ex_b.run(), Err(AwError::StalePrefix { .. })));
    }

    /// Generator that conforms on its first `llm_step` then goes rogue —
    /// returns a token id the mask did NOT allow. The mask check, not
    /// the generator's honesty, is what catches this.
    struct RogueGen {
        step: usize,
    }
    impl Generator for RogueGen {
        fn begin_step(
            &mut self,
            _prompt: &str,
            _schema: &serde_json::Value,
        ) -> Result<(), AwError> {
            self.step += 1;
            Ok(())
        }
        fn pick(&mut self, allowed: &[u32]) -> Result<Option<u32>, AwError> {
            if self.step >= 2 {
                let rogue = (0..TOY.len() as u32)
                    .find(|id| !allowed.contains(id))
                    .expect("toy vocab must offer a masked token here");
                return Ok(Some(rogue));
            }
            if let Some(&id) = allowed
                .iter()
                .find(|&&id| TOY.text(id as usize) == Some("}"))
            {
                return Ok(Some(id));
            }
            Ok(allowed.first().copied())
        }
    }

    struct FailTools;
    impl ToolRunner for FailTools {
        fn call(&mut self, tool: &str, _args: &str) -> Result<String, AwError> {
            Err(AwError::Tool {
                tool: tool.into(),
                reason: "boom".into(),
            })
        }
    }

    #[test]
    fn mask_violation_produces_violated_evidence() {
        let doc = parse_awir(&two_step_doc("same prompt", "same prompt")).unwrap();
        let mut ex = Executor::new(
            &doc,
            TOY,
            Box::new(RogueGen { step: 0 }),
            Box::new(EchoTools),
        );
        let err = ex.run().unwrap_err();
        assert!(matches!(
            err,
            AwError::Decode(crate::DecodeError::DeadEnd { .. })
        ));
        let e = ex.failure_evidence(&doc, &err, Some("run-x"), Some("999"));
        assert_eq!(e["record"], "agentir-exec/0.1");
        assert_eq!(e["status"], "violated");
        assert_eq!(e["error_kind"], "dead_end");
        assert_eq!(e["failed_at"], "g2");
        assert_eq!(e["executed"], serde_json::json!(["g1", "g2"]));
        // Only g1 completed — its event survives; g2 has none.
        assert_eq!(e["events"].as_array().unwrap().len(), 1);
        assert_eq!(e["events"][0]["node"], "g1");
        assert!(e["output"].is_null());
        assert_eq!(
            e["doc_fingerprint"].as_str().unwrap(),
            crate::awir::doc_fingerprint(&doc)
        );
    }

    #[test]
    fn masked_error_produces_violated_evidence() {
        struct MaskedGen;
        impl Generator for MaskedGen {
            fn pick(&mut self, _allowed: &[u32]) -> Result<Option<u32>, AwError> {
                Err(AwError::Masked { token: 3, step: 0 })
            }
        }
        let doc = parse_awir(&awir_doc()).unwrap();
        let mut ex = Executor::new(&doc, TOY, Box::new(MaskedGen), Box::new(EchoTools));
        let err = ex.run().unwrap_err();
        let e = ex.failure_evidence(&doc, &err, None, None);
        assert_eq!(e["status"], "violated");
        assert_eq!(e["error_kind"], "masked");
        assert_eq!(e["failed_at"], "gen");
        assert!(e["events"].as_array().unwrap().is_empty());
    }

    #[test]
    fn tool_failure_produces_failed_evidence() {
        let doc = parse_awir(&awir_doc()).unwrap();
        let mut ex = Executor::new(&doc, TOY, Box::new(FirstAllowed), Box::new(FailTools));
        let err = ex.run().unwrap_err();
        assert!(matches!(err, AwError::Tool { .. }));
        let e = ex.failure_evidence(&doc, &err, None, None);
        assert_eq!(e["status"], "failed");
        assert_eq!(e["error_kind"], "tool");
        assert_eq!(e["failed_at"], "call");
        assert_eq!(e["events"].as_array().unwrap().len(), 1);
        assert_eq!(e["events"][0]["node"], "gen");
    }
}
