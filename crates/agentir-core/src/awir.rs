//! AW-IR v0 — Agent Workflow IR artifact format (docs/architecture/AW_IR.md).
//!
//! Parse + static validation only; execution lives in `awexec`.
//! Unknown/unsupported constructs are hard errors with node paths —
//! never silent approximation (MASTER_PLAN §10).

use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

/// Supported AW-IR format version. Loaders reject other majors.
pub const AWIR_VERSION: &str = "0.1";

/// Known `source_framework` values; anything else falls back to `raw`
/// with a warning surfaced via [`AwDoc::framework_warnings`].
pub const KNOWN_FRAMEWORKS: &[&str] = &[
    "raw",
    "langchain",
    "llamaindex",
    "crewai",
    "autogen",
    "openai-tools",
    "json-schema",
    "langgraph",
];

#[derive(Debug, thiserror::Error)]
pub enum AwError {
    #[error("unsupported awir_version `{0}` (this build supports 0.x)")]
    VersionSkew(String),
    #[error("malformed .awir document: {0}")]
    Parse(String),
    #[error("unsupported node type `{ty}` at {path}")]
    IRUnsupported { ty: String, path: String },
    #[error("control-flow cycle detected involving node `{0}`")]
    IRCycle(String),
    #[error("edge references unknown node `{0}`")]
    IRInvalid(String),
    #[error("duplicate node id `{0}`")]
    DuplicateId(String),
    #[error("node `{node}` references missing schema_artifact `{id}`")]
    ArtifactMissing { node: String, id: String },
    #[error("node `{node}` references missing kv_prefix `{id}`")]
    PrefixInvalid { node: String, id: String },
    #[error(
        "kv_prefix `{prefix}` is claimed by llm_steps with different prompt content — \
         a shared KV prefix requires identical prefix tokens"
    )]
    PrefixConflict { prefix: String },
    #[error(
        "kv_prefix `{prefix}` diverged at runtime: cached content hash {cached:#x}, \
         step presents {got:#x} — refusing to reuse stale KV"
    )]
    StalePrefix {
        prefix: String,
        cached: u64,
        got: u64,
    },
    #[error("schema_artifact `{id}` content hash mismatch (expected {expected}, got {got})")]
    ArtifactCorrupt {
        id: String,
        expected: String,
        got: String,
    },
    #[error("schema artifact `{id}` is not a valid .air document: {source}")]
    ArtifactInvalid {
        id: String,
        #[source]
        source: crate::ArtifactError,
    },
    #[error("schema compile failed for artifact `{id}`: {source}")]
    SchemaCompile {
        id: String,
        #[source]
        source: crate::SchemaError,
    },
    #[error("{0}")]
    Decode(#[from] crate::DecodeError),
    #[error("{0}")]
    Tokenizer(#[from] crate::TokenizerError),
    #[error("generator failure: {0}")]
    Generator(String),
    #[error("token {token} is MASKED at step {step} — the artifact rejects the emitted output")]
    Masked { token: u32, step: usize },
    #[error("tool failure: {tool}: {reason}")]
    Tool { tool: String, reason: String },
}

/// A parsed, statically-validated AW-IR document.
#[derive(Debug)]
pub struct AwDoc {
    pub workflow_id: String,
    pub version: String,
    pub source_framework: String,
    pub verification: String,
    pub kv_prefixes: Vec<KvPrefix>,
    pub schema_artifacts: Vec<SchemaArtifact>,
    pub nodes: Vec<AwNode>,
    pub edges: Vec<AwEdge>,
    /// Non-fatal issues (e.g. unknown framework collapsed to `raw`).
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct KvPrefix {
    pub id: String,
    pub hash: String,
}

/// A compiled `.air` artifact embedded in the document, content-hashed.
#[derive(Debug)]
pub struct SchemaArtifact {
    pub id: String,
    /// Non-cryptographic content hash (DefaultHasher hex) — integrity,
    /// not a signature. `None` = unhashed (accepted with warning).
    pub content_hash: Option<u64>,
    /// The `.air` JSON envelope, verbatim.
    pub air: serde_json::Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeKind {
    Control,
    Data,
}

#[derive(Debug)]
pub struct AwEdge {
    pub from: String,
    pub to: String,
    pub kind: EdgeKind,
}

#[derive(Debug)]
pub enum AwNodeKind {
    /// Constrained LLM generation step.
    LlmStep {
        schema_artifact: String,
        prompt: String,
        kv_prefix: Option<String>,
    },
    /// Deterministic tool invocation.
    ToolCall {
        tool: String,
        args_schema_artifact: Option<String>,
        input_from: Option<String>,
    },
    /// Conditional control flow: `condition` is a JSON pointer into the
    /// sole control predecessor's output; `cases` route on predicate
    /// ops (`eq/ne/exists/lt/gt`) or serve as fallback (`default`). A
    /// branch with no cases (e.g. a `router:*` import) still parses —
    /// the executor rejects it honestly.
    Branch {
        condition: String,
        cases: Vec<AwBranchCase>,
    },
    /// Bounded repetition: `body` names a single-node body (declared as
    /// a control successor — edges stay truth) re-executed until the
    /// `until` predicate matches its output or `max_iterations` trips.
    /// The loop is internal to this node — no cycle edges exist, so
    /// "unbounded cycles are a compile error" stays intact.
    Repeat {
        body: String,
        max_iterations: u32,
        until: Option<AwPredicate>,
    },
    /// Fan-out/fan-in (v0: parses, executor rejects).
    ParallelJoin,
    /// Workflow end; emits the final output.
    Terminate { output_from: Option<String> },
}

/// §10a branch predicate operators, evaluated deterministically on
/// scalar condition values — never LLM-in-the-loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AwBranchOp {
    Eq,
    Ne,
    /// Condition pointer resolves at all (ignores `value`).
    Exists,
    Lt,
    Gt,
    /// Fallback arm — evaluated only when no real case matches.
    Default,
}

/// One route out of a branch node.
#[derive(Debug)]
pub struct AwBranchCase {
    pub op: AwBranchOp,
    pub value: Option<serde_json::Value>,
    pub to: String,
}

/// An `until`-style exit predicate: `condition` is a JSON pointer
/// (leading `/` optional) resolved against a node's output; `op` is
/// evaluated against `value`. No `Default` — exits need a real test.
#[derive(Debug)]
pub struct AwPredicate {
    pub condition: String,
    pub op: AwBranchOp,
    pub value: Option<serde_json::Value>,
}

/// Resolve `condition` in `input` and evaluate `op` against `value`.
/// A missing pointer matches `ne` (absent ≠ anything) and `exists`
/// (negatively); everything else never matches.
pub fn eval_predicate(
    input: &serde_json::Value,
    condition: &str,
    op: AwBranchOp,
    value: Option<&serde_json::Value>,
) -> bool {
    let ptr = if condition.starts_with('/') {
        condition.to_string()
    } else {
        format!("/{condition}")
    };
    let resolved = input.pointer(&ptr);
    match op {
        AwBranchOp::Eq => resolved == value,
        AwBranchOp::Ne => resolved != value,
        AwBranchOp::Exists => resolved.is_some(),
        AwBranchOp::Lt => resolved
            .zip(value)
            .and_then(|(r, v)| scalar_cmp(r, v))
            .is_some_and(|o| o == std::cmp::Ordering::Less),
        AwBranchOp::Gt => resolved
            .zip(value)
            .and_then(|(r, v)| scalar_cmp(r, v))
            .is_some_and(|o| o == std::cmp::Ordering::Greater),
        AwBranchOp::Default => false,
    }
}

/// Numeric-then-lexical scalar comparison for `lt`/`gt`. Mismatched or
/// non-scalar types never match — an honest miss, not a guess.
pub fn scalar_cmp(a: &serde_json::Value, b: &serde_json::Value) -> Option<std::cmp::Ordering> {
    match (a, b) {
        (serde_json::Value::Number(x), serde_json::Value::Number(y)) => {
            x.as_f64().and_then(|x| y.as_f64().map(|y| x.total_cmp(&y)))
        }
        (serde_json::Value::String(x), serde_json::Value::String(y)) => Some(x.cmp(y)),
        _ => None,
    }
}

#[derive(Debug)]
pub struct AwNode {
    pub id: String,
    pub kind: AwNodeKind,
}

// ----- parsing -----

#[derive(Deserialize)]
struct RawDoc {
    awir_version: String,
    workflow_id: String,
    version: String,
    source_framework: Option<String>,
    meta: Option<RawMeta>,
    kv_prefixes: Option<Vec<RawKvPrefix>>,
    schema_artifacts: Option<Vec<RawSchemaArtifact>>,
    nodes: Vec<RawNode>,
    edges: Option<Vec<RawEdge>>,
}

#[derive(Deserialize)]
struct RawMeta {
    verification: Option<String>,
}

#[derive(Deserialize)]
struct RawKvPrefix {
    id: String,
    hash: String,
}

#[derive(Deserialize)]
struct RawSchemaArtifact {
    id: String,
    #[serde(rename = "sha256")]
    hash: Option<String>,
    artifact: serde_json::Value,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum RawNodeKind {
    LlmStep {
        schema_artifact: String,
        prompt: String,
        kv_prefix: Option<String>,
    },
    ToolCall {
        tool: String,
        args_schema_artifact: Option<String>,
        input_from: Option<String>,
    },
    Branch {
        condition: String,
        #[serde(default)]
        cases: Vec<RawBranchCase>,
    },
    Repeat {
        body: String,
        max_iterations: u32,
        until: Option<RawUntil>,
    },
    ParallelJoin,
    Terminate {
        output_from: Option<String>,
    },
}

/// `{"eq": <lit>, "to": <node>}` (sugar for `{"op":"eq","value":<lit>}`),
/// `{"op": "eq|ne|exists|lt|gt", "value": <lit>, "to": <node>}`, or
/// `{"default": true, "to": <node>}`.
#[derive(Deserialize)]
struct RawBranchCase {
    eq: Option<serde_json::Value>,
    op: Option<String>,
    #[serde(default)]
    value: Option<serde_json::Value>,
    #[serde(default)]
    default: Option<bool>,
    to: String,
}

/// `{"condition": <pointer>, "op": "eq|ne|exists|lt|gt", "value": <lit>}`
/// — an exit predicate evaluated against a repeat body's output.
#[derive(Deserialize)]
struct RawUntil {
    condition: String,
    op: String,
    #[serde(default)]
    value: Option<serde_json::Value>,
}

fn parse_branch_op(name: &str) -> Result<AwBranchOp, AwError> {
    match name {
        "eq" => Ok(AwBranchOp::Eq),
        "ne" => Ok(AwBranchOp::Ne),
        "exists" => Ok(AwBranchOp::Exists),
        "lt" => Ok(AwBranchOp::Lt),
        "gt" => Ok(AwBranchOp::Gt),
        other => Err(AwError::IRInvalid(format!(
            "predicate op `{other}` is not in eq/ne/exists/lt/gt"
        ))),
    }
}

#[derive(Deserialize)]
struct RawNode {
    id: String,
    #[serde(flatten)]
    kind: RawNodeKind,
}

#[derive(Deserialize)]
struct RawEdge {
    from: String,
    to: String,
    #[serde(default)]
    kind: Option<String>,
}

/// Parse and statically validate an `.awir` JSON document.
pub fn parse_awir(source: &str) -> Result<AwDoc, AwError> {
    let raw: RawDoc = serde_json::from_str(source).map_err(|e| AwError::Parse(e.to_string()))?;

    let major = raw.awir_version.split('.').next().unwrap_or("");
    if major != "0" {
        return Err(AwError::VersionSkew(raw.awir_version));
    }

    let mut warnings = Vec::new();
    let source_framework = raw.source_framework.unwrap_or_else(|| "raw".into());
    let source_framework = if KNOWN_FRAMEWORKS.contains(&source_framework.as_str()) {
        source_framework
    } else {
        warnings.push(format!(
            "unknown source_framework `{source_framework}`; treating as `raw`"
        ));
        "raw".to_string()
    };

    let mut seen = HashSet::new();
    let mut nodes = Vec::with_capacity(raw.nodes.len());
    for n in raw.nodes {
        if !seen.insert(n.id.clone()) {
            return Err(AwError::DuplicateId(n.id));
        }
        let kind = match n.kind {
            RawNodeKind::LlmStep {
                schema_artifact,
                prompt,
                kv_prefix,
            } => AwNodeKind::LlmStep {
                schema_artifact,
                prompt,
                kv_prefix,
            },
            RawNodeKind::ToolCall {
                tool,
                args_schema_artifact,
                input_from,
            } => AwNodeKind::ToolCall {
                tool,
                args_schema_artifact,
                input_from,
            },
            RawNodeKind::Branch { condition, cases } => AwNodeKind::Branch {
                condition,
                cases: cases
                    .into_iter()
                    .map(|c| {
                        if c.default.unwrap_or(false) {
                            return Ok(AwBranchCase {
                                op: AwBranchOp::Default,
                                value: None,
                                to: c.to,
                            });
                        }
                        let (op, value) = match (c.op.as_deref(), c.eq) {
                            (None, Some(eq)) => (AwBranchOp::Eq, Some(eq)),
                            (Some(name), None) => (parse_branch_op(name)?, c.value),
                            _ => {
                                return Err(AwError::IRInvalid(
                                    "branch case needs `eq`, `op`, or `default: true`".into(),
                                ))
                            }
                        };
                        Ok(AwBranchCase {
                            op,
                            value,
                            to: c.to,
                        })
                    })
                    .collect::<Result<_, AwError>>()?,
            },
            RawNodeKind::Repeat {
                body,
                max_iterations,
                until,
            } => AwNodeKind::Repeat {
                body,
                max_iterations,
                until: until
                    .map(|u| {
                        Ok::<AwPredicate, AwError>(AwPredicate {
                            condition: u.condition,
                            op: parse_branch_op(&u.op)?,
                            value: u.value,
                        })
                    })
                    .transpose()?,
            },
            RawNodeKind::ParallelJoin => AwNodeKind::ParallelJoin,
            RawNodeKind::Terminate { output_from } => AwNodeKind::Terminate { output_from },
        };
        nodes.push(AwNode { id: n.id, kind });
    }

    let kv_prefixes: Vec<KvPrefix> = raw
        .kv_prefixes
        .unwrap_or_default()
        .into_iter()
        .map(|p| KvPrefix {
            id: p.id,
            hash: p.hash,
        })
        .collect();
    let declared_prefixes: HashSet<&str> = kv_prefixes.iter().map(|p| p.id.as_str()).collect();

    let schema_artifacts: Vec<SchemaArtifact> = raw
        .schema_artifacts
        .unwrap_or_default()
        .into_iter()
        .map(|a| SchemaArtifact {
            id: a.id,
            content_hash: a.hash.as_deref().and_then(parse_hash_hex),
            air: a.artifact,
        })
        .collect();
    let declared_artifacts: HashMap<&str, &SchemaArtifact> = schema_artifacts
        .iter()
        .map(|a| (a.id.as_str(), a))
        .collect();

    // Reference resolution.
    for n in &nodes {
        match &n.kind {
            AwNodeKind::LlmStep {
                schema_artifact,
                kv_prefix,
                ..
            } => {
                if !declared_artifacts.contains_key(schema_artifact.as_str()) {
                    return Err(AwError::ArtifactMissing {
                        node: n.id.clone(),
                        id: schema_artifact.clone(),
                    });
                }
                if let Some(p) = kv_prefix {
                    if !declared_prefixes.contains(p.as_str()) {
                        return Err(AwError::PrefixInvalid {
                            node: n.id.clone(),
                            id: p.clone(),
                        });
                    }
                }
            }
            AwNodeKind::ToolCall {
                args_schema_artifact,
                input_from,
                ..
            } => {
                if let Some(sa) = args_schema_artifact {
                    if !declared_artifacts.contains_key(sa.as_str()) {
                        return Err(AwError::ArtifactMissing {
                            node: n.id.clone(),
                            id: sa.clone(),
                        });
                    }
                }
                if let Some(src) = input_from {
                    if !seen.contains(src.as_str()) {
                        return Err(AwError::IRInvalid(format!(
                            "node `{}` input_from unknown node `{src}`",
                            n.id
                        )));
                    }
                }
            }
            AwNodeKind::Terminate {
                output_from: Some(src),
            } if !seen.contains(src.as_str()) => {
                return Err(AwError::IRInvalid(format!(
                    "node `{}` output_from unknown node `{src}`",
                    n.id
                )));
            }
            _ => {}
        }
    }
    // Edges: endpoints exist, kind valid.
    let mut edges = Vec::new();
    let mut control_pairs: Vec<(usize, usize)> = Vec::new();
    let id_to_idx: HashMap<&str, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();
    for e in raw.edges.unwrap_or_default() {
        let (Some(&fi), Some(&ti)) = (id_to_idx.get(e.from.as_str()), id_to_idx.get(e.to.as_str()))
        else {
            let missing = if id_to_idx.contains_key(e.from.as_str()) {
                &e.to
            } else {
                &e.from
            };
            return Err(AwError::IRInvalid(format!(
                "edge references unknown node `{missing}`"
            )));
        };
        let kind = match e.kind.as_deref() {
            None | Some("control") => EdgeKind::Control,
            Some("data") => EdgeKind::Data,
            Some(other) => {
                return Err(AwError::IRUnsupported {
                    ty: format!("edge kind `{other}`"),
                    path: format!("{}->{}", e.from, e.to),
                })
            }
        };
        if kind == EdgeKind::Control {
            control_pairs.push((fi, ti));
        }
        edges.push(AwEdge {
            from: e.from,
            to: e.to,
            kind,
        });
    }

    // Branch cases must route to declared control successors — the edge
    // set is the honest control graph; cases only select among it.
    for n in &nodes {
        if let AwNodeKind::Branch { cases, .. } = &n.kind {
            let succs: HashSet<&str> = edges
                .iter()
                .filter(|e| e.kind == EdgeKind::Control && e.from == n.id)
                .map(|e| e.to.as_str())
                .collect();
            for c in cases {
                if !succs.contains(c.to.as_str()) {
                    return Err(AwError::IRInvalid(format!(
                        "branch `{}` case targets `{}`, which is not a control successor",
                        n.id, c.to
                    )));
                }
            }
            if !cases.is_empty() {
                for s in succs {
                    if !cases.iter().any(|c| c.to == s) {
                        warnings.push(format!(
                            "branch `{}` has control edge to `{s}` no case reaches — dead path",
                            n.id
                        ));
                    }
                }
            }
        }
    }

    // Repeat bodies: the body is a single-node subroutine — declared as
    // a control successor of the repeat (edges stay truth), owned
    // solely by it, and edge-free of its own. The loop is internal to
    // the repeat node, so the control graph stays acyclic and
    // `max_iterations` is the boundedness guarantee.
    for n in &nodes {
        if let AwNodeKind::Repeat {
            body,
            max_iterations,
            ..
        } = &n.kind
        {
            if *max_iterations == 0 {
                return Err(AwError::IRInvalid(format!(
                    "repeat `{}` has max_iterations 0 — nothing is bounded",
                    n.id
                )));
            }
            let Some(&bi) = id_to_idx.get(body.as_str()) else {
                return Err(AwError::IRInvalid(format!(
                    "repeat `{}` body `{body}` is not a declared node",
                    n.id
                )));
            };
            match &nodes[bi].kind {
                AwNodeKind::LlmStep { .. } | AwNodeKind::ToolCall { .. } => {}
                AwNodeKind::Repeat { .. } => {
                    return Err(AwError::IRUnsupported {
                        ty: "nested repeat body — v0 bodies are llm_step or tool_call".into(),
                        path: n.id.clone(),
                    })
                }
                AwNodeKind::Branch { .. } => {
                    return Err(AwError::IRUnsupported {
                        ty: "branch repeat body — v0 bodies are llm_step or tool_call".into(),
                        path: n.id.clone(),
                    })
                }
                AwNodeKind::ParallelJoin => {
                    return Err(AwError::IRUnsupported {
                        ty: "parallel_join repeat body — v0 bodies are llm_step or tool_call"
                            .into(),
                        path: n.id.clone(),
                    })
                }
                AwNodeKind::Terminate { .. } => {
                    return Err(AwError::IRInvalid(format!(
                        "repeat `{}` body `{body}` is terminate — a loop that ends the workflow is malformed",
                        n.id
                    )))
                }
            }
            let succs: Vec<&str> = edges
                .iter()
                .filter(|e| e.kind == EdgeKind::Control && e.from == n.id)
                .map(|e| e.to.as_str())
                .collect();
            if succs.len() != 2 || !succs.contains(&body.as_str()) {
                return Err(AwError::IRInvalid(format!(
                    "repeat `{}` needs exactly two control successors: its body `{body}` and one exit node",
                    n.id
                )));
            }
            let body_preds: Vec<&str> = edges
                .iter()
                .filter(|e| e.kind == EdgeKind::Control && e.to == *body)
                .map(|e| e.from.as_str())
                .collect();
            if body_preds != [n.id.as_str()] {
                return Err(AwError::IRInvalid(format!(
                    "repeat body `{body}` must be entered only from repeat `{}`",
                    n.id
                )));
            }
            if edges
                .iter()
                .any(|e| e.kind == EdgeKind::Control && e.from == *body)
            {
                return Err(AwError::IRInvalid(format!(
                    "repeat body `{body}` has outgoing control edges — v0 bodies are single nodes",
                )));
            }
        }
    }

    // Iterative DFS three-color cycle check on control edges.
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    for (f, t) in control_pairs {
        adj[f].push(t);
    }
    let mut state = vec![0u8; nodes.len()]; // 0=unvisited, 1=in-stack, 2=done
    for start in 0..nodes.len() {
        if state[start] != 0 {
            continue;
        }
        let mut stack: Vec<(usize, usize)> = vec![(start, 0)];
        state[start] = 1;
        while let Some((node, idx)) = stack.last_mut() {
            let node = *node;
            if *idx < adj[node].len() {
                let next = adj[node][*idx];
                *idx += 1;
                match state[next] {
                    1 => return Err(AwError::IRCycle(nodes[next].id.clone())),
                    2 => {}
                    _ => {
                        state[next] = 1;
                        stack.push((next, 0));
                    }
                }
            } else {
                state[node] = 2;
                stack.pop();
            }
        }
    }

    // KV-prefix group consistency: nodes sharing a prefix id must present
    // identical prompt content — anything else means the annotation claims
    // KV reuse that cannot be correct. Also verify `fnv1a:<hex>` declared
    // hashes against the prompt they bind (warning only: hash semantics
    // are provisional until the runtime integration lands).
    {
        let mut by_prefix: HashMap<&str, Vec<&str>> = HashMap::new();
        for n in &nodes {
            if let AwNodeKind::LlmStep {
                prompt,
                kv_prefix: Some(p),
                ..
            } = &n.kind
            {
                by_prefix
                    .entry(p.as_str())
                    .or_default()
                    .push(prompt.as_str());
            }
        }
        for (pid, prompts) in &by_prefix {
            if prompts.iter().any(|p| *p != prompts[0]) {
                return Err(AwError::PrefixConflict {
                    prefix: (*pid).to_string(),
                });
            }
            let declared = kv_prefixes.iter().find(|k| k.id == *pid);
            if let Some(k) = declared {
                if let Some(hex) = k.hash.strip_prefix("fnv1a:") {
                    if let Ok(expected) = u64::from_str_radix(hex, 16) {
                        let got = fnv1a64(prompts[0].as_bytes());
                        if got != expected {
                            warnings.push(format!(
                                "kv_prefix `{pid}` declares fnv1a hash {expected:016x} but bound prompt hashes to {got:016x}"
                            ));
                        }
                    }
                }
            }
        }
    }

    // Content-hash verification for hashed artifacts.
    for sa in &schema_artifacts {
        if let Some(expected) = sa.content_hash {
            let got = content_hash(&sa.air);
            if got != expected {
                return Err(AwError::ArtifactCorrupt {
                    id: sa.id.clone(),
                    expected: format!("{expected:016x}"),
                    got: format!("{got:016x}"),
                });
            }
        }
    }

    Ok(AwDoc {
        workflow_id: raw.workflow_id,
        version: raw.version,
        source_framework,
        verification: raw
            .meta
            .and_then(|m| m.verification)
            .unwrap_or_else(|| "tested".into()),
        kv_prefixes,
        schema_artifacts,
        nodes,
        edges,
        warnings,
    })
}

/// Non-cryptographic content hash over a JSON value's canonical
/// serialization (serde_json maps are BTreeMap-ordered → deterministic).
pub fn content_hash(value: &serde_json::Value) -> u64 {
    let s = serde_json::to_string(value).unwrap_or_default();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

/// FNV-1a 64-bit hash — the `fnv1a:<hex>` binding used by `kv_prefixes`
/// and suitable for non-adversarial content addressing.
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

fn parse_hash_hex(s: &str) -> Option<u64> {
    u64::from_str_radix(s.trim_start_matches("0x"), 16).ok()
}

/// Hash a schema-artifact JSON value for writers (CLI `awir` tooling).
pub fn hash_artifact(air: &serde_json::Value) -> String {
    format!("{:016x}", content_hash(air))
}

/// Compaction record kind for `meta.executions` retention.
pub const COMPACTION_RECORD: &str = "agentir-exec-compaction/0.1";

/// Compact `meta.executions` in a parsed document JSON value: keep the
/// newest `keep` records and replace the rest with one tombstone that
/// preserves lineage — total folded count, per-status tallies, and
/// first/last `recorded_at` bounds. Prior tombstones are *merged*
/// (their counts fold forward), so repeated compaction never loses
/// history. An auditor can always see that compaction happened and
/// what it swallowed; nothing is silently deleted.
///
/// Returns the number of execution records folded into the tombstone
/// (0 = nothing to compact).
pub fn compact_executions(doc: &mut serde_json::Value, keep: usize) -> usize {
    let execs = doc
        .get_mut("meta")
        .and_then(|m| m.get_mut("executions"))
        .and_then(|e| e.as_array_mut());
    let Some(execs) = execs else { return 0 };
    let head_is_tombstone = execs
        .first()
        .and_then(|r| r.get("record"))
        .and_then(|r| r.as_str())
        == Some(COMPACTION_RECORD);
    if execs.len() <= keep || (execs.len() == keep + 1 && head_is_tombstone) {
        // `keep` records + at most one tombstone is already compact.
        return 0;
    }
    let split = execs.len() - keep;
    let dropped: Vec<serde_json::Value> = execs.drain(..split).collect();

    let mut folded = 0usize;
    let mut status_counts: serde_json::Map<String, serde_json::Value> = serde_json::Map::new();
    let mut first_at: Option<serde_json::Value> = None;
    let mut last_at: Option<serde_json::Value> = None;
    for rec in &dropped {
        if rec.get("record").and_then(|r| r.as_str()) == Some(COMPACTION_RECORD) {
            // Fold a prior tombstone forward instead of counting it.
            folded += rec.get("compacted").and_then(|c| c.as_u64()).unwrap_or(0) as usize;
            if let Some(prev) = rec.get("status_counts").and_then(|s| s.as_object()) {
                for (k, v) in prev {
                    let cur = status_counts
                        .entry(k.clone())
                        .or_insert_with(|| serde_json::json!(0));
                    *cur = serde_json::json!(cur.as_u64().unwrap_or(0) + v.as_u64().unwrap_or(0));
                }
            }
        } else {
            folded += 1;
            let status = rec
                .get("status")
                .and_then(|s| s.as_str())
                .unwrap_or("unknown")
                .to_string();
            let cur = status_counts
                .entry(status)
                .or_insert_with(|| serde_json::json!(0));
            *cur = serde_json::json!(cur.as_u64().unwrap_or(0) + 1);
        }
        if first_at.is_none() {
            first_at = rec.get("recorded_at").cloned();
        }
        if let Some(at) = rec.get("recorded_at") {
            last_at = Some(at.clone());
        }
    }

    execs.insert(
        0,
        serde_json::json!({
            "record": COMPACTION_RECORD,
            "compacted": folded,
            "status_counts": status_counts,
            "first_recorded_at": first_at,
            "last_recorded_at": last_at,
        }),
    );
    folded
}

/// Stable document fingerprint for execution-evidence records: hashes
/// the canonical tuple of workflow identity + bound artifacts +
/// graph structure — two byte-different serializations of the same
/// workflow share a fingerprint. Non-cryptographic (integrity, not
/// signatures); 16-hex-digit string like `hash_artifact`.
pub fn doc_fingerprint(doc: &AwDoc) -> String {
    let v = serde_json::json!({
        "workflow_id": doc.workflow_id,
        "version": doc.version,
        "source_framework": doc.source_framework,
        "artifacts": doc.schema_artifacts.iter().map(|a| serde_json::json!({
            "id": a.id,
            "content_hash": a.content_hash.map(|h| format!("{h:016x}")),
        })).collect::<Vec<_>>(),
        "nodes": doc.nodes.iter().map(|n| &n.id).collect::<Vec<_>>(),
        "edges": doc.edges.iter().map(|e| format!("{}->{}:{:?}", e.from, e.to, e.kind)).collect::<Vec<_>>(),
    });
    format!("{:016x}", content_hash(&v))
}

/// Artifact lookup by id.
impl AwDoc {
    pub fn artifact(&self, id: &str) -> Option<&SchemaArtifact> {
        self.schema_artifacts.iter().find(|a| a.id == id)
    }
    pub fn node(&self, id: &str) -> Option<&AwNode> {
        self.nodes.iter().find(|n| n.id == id)
    }
    /// Control-edge successors of a node, in declaration order.
    pub fn successors(&self, id: &str) -> Vec<&AwNode> {
        self.edges
            .iter()
            .filter(|e| e.kind == EdgeKind::Control && e.from == id)
            .filter_map(|e| self.node(&e.to))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(nodes: &str, extra: &str) -> String {
        format!(
            r#"{{"awir_version":"0.1","workflow_id":"t","version":"0.1.0",
            "nodes":[{nodes}]{extra}}}"#
        )
    }

    fn air_stub() -> String {
        // Minimal valid .air envelope shape is not required for parse
        // validation — artifact bodies are opaque at this layer.
        r#"{"air_version":"AIR1","dialect":"agentir-schema/0.1","ir":{"kind":"string"},"tokenizer":null,"mask_table":null}"#.into()
    }

    #[test]
    fn parses_minimal_chain() {
        let air = air_stub();
        let d = doc(
            r#"{"id":"a","type":"llm_step","schema_artifact":"sa1","prompt":"hi"},
                {"id":"b","type":"terminate","output_from":"a"}"#,
            &format!(
                r#","schema_artifacts":[{{"id":"sa1","artifact":{air}}}],
                "edges":[{{"from":"a","to":"b"}}]"#
            ),
        );
        let doc = parse_awir(&d).unwrap();
        assert_eq!(doc.nodes.len(), 2);
        assert_eq!(doc.successors("a")[0].id, "b");
    }

    #[test]
    fn rejects_cycle() {
        let air = air_stub();
        let d = doc(
            r#"{"id":"a","type":"terminate"},{"id":"b","type":"terminate"}"#,
            &format!(
                r#","schema_artifacts":[{{"id":"sa1","artifact":{air}}}],
                "edges":[{{"from":"a","to":"b"}},{{"from":"b","to":"a"}}]"#
            ),
        );
        assert!(matches!(parse_awir(&d), Err(AwError::IRCycle(_))));
    }

    #[test]
    fn rejects_missing_artifact_ref() {
        let d = doc(
            r#"{"id":"a","type":"llm_step","schema_artifact":"nope","prompt":"x"}"#,
            "",
        );
        assert!(matches!(
            parse_awir(&d),
            Err(AwError::ArtifactMissing { .. })
        ));
    }

    #[test]
    fn rejects_version_skew() {
        let d = doc(r#"{"id":"a","type":"terminate"}"#, "").replace("\"0.1\"", "\"1.0\"");
        assert!(matches!(parse_awir(&d), Err(AwError::VersionSkew(_))));
    }

    #[test]
    fn unknown_framework_falls_back_with_warning() {
        let air = air_stub();
        let d = doc(
            r#"{"id":"a","type":"terminate"}"#,
            &format!(
                r#","source_framework":"not-a-framework","schema_artifacts":[{{"id":"sa1","artifact":{air}}}]"#
            ),
        );
        let doc = parse_awir(&d).unwrap();
        assert_eq!(doc.source_framework, "raw");
        assert_eq!(doc.warnings.len(), 1);
    }

    #[test]
    fn hash_mismatch_detected() {
        let air = air_stub();
        let d = doc(
            r#"{"id":"a","type":"terminate"}"#,
            &format!(
                r#","schema_artifacts":[{{"id":"sa1","sha256":"deadbeef","artifact":{air}}}]"#
            ),
        );
        assert!(matches!(
            parse_awir(&d),
            Err(AwError::ArtifactCorrupt { .. })
        ));
    }

    #[test]
    fn compact_executions_folds_and_preserves_lineage() {
        let mut doc = serde_json::json!({"meta":{"executions":[
            {"record":"agentir-exec/0.1","status":"conformant","recorded_at":"1"},
            {"record":"agentir-exec/0.1","status":"violated","recorded_at":"2"},
            {"record":"agentir-exec/0.1","status":"conformant","recorded_at":"3"},
            {"record":"agentir-exec/0.1","status":"failed","recorded_at":"4"}
        ]}});
        assert_eq!(compact_executions(&mut doc, 2), 2);
        let execs = doc["meta"]["executions"].as_array().unwrap();
        assert_eq!(execs.len(), 3); // tombstone + 2 kept
        let t = &execs[0];
        assert_eq!(t["record"], COMPACTION_RECORD);
        assert_eq!(t["compacted"], 2);
        assert_eq!(t["status_counts"]["conformant"], 1);
        assert_eq!(t["status_counts"]["violated"], 1);
        assert_eq!(t["first_recorded_at"], "1");
        assert_eq!(t["last_recorded_at"], "2");

        // Second compaction folds the prior tombstone — counts survive.
        assert_eq!(compact_executions(&mut doc, 1), 3);
        let execs = doc["meta"]["executions"].as_array().unwrap();
        assert_eq!(execs.len(), 2);
        let t = &execs[0];
        assert_eq!(t["compacted"], 3); // 2 folded + 1 newly dropped
        assert_eq!(t["status_counts"]["conformant"], 2);
        assert_eq!(t["status_counts"]["violated"], 1);

        // No-op cases: small trail, missing meta.
        assert_eq!(compact_executions(&mut doc, 10), 0);
        let mut bare = serde_json::json!({"workflow_id": "x"});
        assert_eq!(compact_executions(&mut bare, 5), 0);
    }

    #[test]
    fn hash_roundtrip() {
        let v: serde_json::Value = serde_json::from_str(&air_stub()).unwrap();
        let h = hash_artifact(&v);
        let d = doc(
            r#"{"id":"a","type":"terminate"}"#,
            &format!(
                r#","schema_artifacts":[{{"id":"sa1","sha256":"{h}","artifact":{}}}]"#,
                serde_json::to_string(&v).unwrap()
            ),
        );
        assert!(parse_awir(&d).is_ok());
    }
}
