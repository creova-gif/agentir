use clap::{Parser, Subcommand};
use std::path::Path;

use agentir_core::Vocab;

/// ANSI semantics per Paper "CLI & Dev Experience" (1C8): green =
/// success/valid, red = error/invalid, amber = action/warning, dim =
/// metadata. Never color-only — every status also carries a glyph
/// (✓ ✗ ! →) or an [E_*] tag, so NO_COLOR output stays unambiguous.
/// Color is suppressed under NO_COLOR, when TERM=dumb, and when the
/// target stream is piped (stdout and stderr are detected separately,
/// so `compile > out.air` keeps styled diagnostics on the terminal).
mod theme {
    use std::io::IsTerminal;

    fn colored() -> bool {
        std::env::var_os("NO_COLOR").is_none()
            && std::env::var("TERM").map(|t| t != "dumb").unwrap_or(true)
    }
    /// Human-facing stdout output (results, status lines).
    fn out() -> bool {
        colored() && std::io::stdout().is_terminal()
    }
    /// Diagnostics on stderr — stay styled even when stdout is piped.
    fn diag() -> bool {
        colored() && std::io::stderr().is_terminal()
    }
    fn paint(code: &str, on: bool, s: &str) -> String {
        if on {
            format!("\x1b[{code}m{s}\x1b[0m")
        } else {
            s.into()
        }
    }
    // stdout targets
    pub fn ok(s: &str) -> String {
        paint("32", out(), s)
    }
    pub fn err(s: &str) -> String {
        paint("31", out(), s)
    }
    pub fn act(s: &str) -> String {
        paint("33", out(), s)
    }
    pub fn dim(s: &str) -> String {
        paint("2", out(), s)
    }
    // stderr targets
    pub fn d_err(s: &str) -> String {
        paint("31", diag(), s)
    }
    pub fn d_act(s: &str) -> String {
        paint("33", diag(), s)
    }
    pub fn d_dim(s: &str) -> String {
        paint("2", diag(), s)
    }
    /// `[E_CODE]` failure tag — red on a terminal.
    pub fn err_tag(code: &str) -> String {
        d_err(&format!("[{code}]"))
    }
    /// `!` warning prefix for stderr notes.
    pub fn d_note() -> String {
        d_act("!")
    }
}

#[derive(Parser)]
#[command(
    name = "agentir",
    version,
    about = "AgentIR — grammar-constrained inference compiler for agent workflows"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Environment diagnostic: core health, tokenizer and artifact checks.
    Doctor {
        /// Optional tokenizer.json to validate vocab loading
        #[arg(long)]
        tokenizer: Option<String>,
        /// Optional .air artifact to validate loading
        #[arg(long)]
        artifact: Option<String>,
        /// Download a tokenizer.json from Hugging Face, then validate it.
        ///
        /// Accepts a repo id ("Qwen/Qwen2.5-7B-Instruct") or an alias:
        /// qwen2.5, mistral-7b. Writes to --tokenizer-out.
        #[arg(long, value_name = "MODEL")]
        fetch_tokenizer: Option<String>,
        /// Where --fetch-tokenizer writes the file (default tokenizer.json)
        #[arg(long, requires = "fetch_tokenizer")]
        tokenizer_out: Option<String>,
    },
    /// Run the reproducible benchmark harness.
    ///
    /// Measures schema compile, vocab load, provider init, and per-step
    /// mask latency by walking first-allowed tokens through the FSM.
    Bench {
        /// Path to a JSON-schema document (v0 dialect)
        #[arg(long)]
        schema: String,
        /// tokenizer.json to bind the benchmark vocab
        #[arg(long)]
        tokenizer: String,
        /// Decode steps to measure (default 32)
        #[arg(long, default_value_t = 32)]
        steps: usize,
        /// Emit machine-readable JSON instead of a table
        #[arg(long)]
        json: bool,
    },
    /// Compile a schema into a .air artifact.
    Compile {
        /// Path to a JSON-schema document (v0 dialect)
        schema: String,
        /// Output path for the .air artifact (default: stdout)
        #[arg(short, long)]
        output: Option<String>,
        /// Optional tokenizer.json to bind the artifact to a vocabulary
        #[arg(long)]
        tokenizer: Option<String>,
        /// Precompute the mask table up to this many states (requires
        /// --tokenizer). 0 = live-compute only (default).
        #[arg(long, default_value_t = 0)]
        mask_table_budget: usize,
        /// External schema resolver — `uri=path` (repeatable).
        #[arg(long, value_parser = parse_external)]
        external: Vec<(String, String)>,
    },
    /// Validate a schema against the v0 dialect without emitting an artifact.
    /// Exit 0 = valid, 1 = invalid, 2 = unreadable.
    Validate {
        /// Path to a JSON-schema document
        schema: String,
        /// Emit machine-readable JSON
        #[arg(long)]
        json: bool,
        /// External schema resolver — `uri=path` supplies the document
        /// body for `{"$ref": "<uri>"}` (repeatable).
        #[arg(long, value_parser = parse_external)]
        external: Vec<(String, String)>,
    },
    /// Inspect a compiled .air artifact: dialect, tokenizer binding,
    /// mask-table coverage, and the grammar IR tree.
    Inspect {
        /// Path to a compiled .air artifact
        artifact: String,
    },
    /// Explain a compiled artifact: FSM state, schema position, allow/block reason.
    Explain {
        /// Path to a compiled .air artifact
        artifact: String,
        /// Token index to explain
        #[arg(long)]
        token: Option<usize>,
        /// Partial document text to feed first — explains the mask at
        /// that position instead of at document start
        #[arg(long)]
        prefix: Option<String>,
        /// tokenizer.json the artifact is served against
        #[arg(long)]
        tokenizer: Option<String>,
    },
    /// AW-IR workflow artifacts: validate or execute a .awir document.
    Awir {
        #[command(subcommand)]
        cmd: AwirCmd,
    },
    /// Who is running: local identity — the CLI needs no account.
    Whoami,
    /// Export a workspace bundle: every .air artifact, the run ledger,
    /// run details and audit trail as a single .tar.gz — the offboarding
    /// half of data portability (console equivalent: GET /api/export).
    Export {
        /// Directory holding the workspace state (default: ./artifacts)
        #[arg(long, default_value = "artifacts")]
        artifacts: String,
        /// Output path for the .tar.gz bundle (required)
        #[arg(short, long)]
        output: String,
    },
    /// Workspace run ledger (artifacts/runs.jsonl) — the console's
    /// runs list + usage derivation, on the CLI.
    Run {
        #[command(subcommand)]
        cmd: RunCmd,
    },
    /// Read the workspace audit trail — the console's audit page,
    /// on the CLI (console equivalent: GET /api/audit).
    Audit {
        /// Directory holding the workspace state (default: ./artifacts)
        #[arg(long, default_value = "artifacts")]
        artifacts: String,
        /// Only show events for this action (e.g. artifact.compile)
        #[arg(long)]
        action: Option<String>,
        /// Only show events from the last N units — 45m, 12h, 30d
        #[arg(long)]
        since: Option<String>,
    },
}

#[derive(Subcommand)]
enum RunCmd {
    /// List recorded decode/trace runs, newest last.
    List {
        /// Directory holding the workspace state (default: ./artifacts)
        #[arg(long, default_value = "artifacts")]
        artifacts: String,
        /// Only show runs from the last N units — 45m, 12h, 30d
        #[arg(long)]
        since: Option<String>,
    },
}

#[derive(Subcommand)]
enum AwirCmd {
    /// Validate a .awir document: version, graph DAG-ness, reference
    /// resolution, artifact content hashes. No execution.
    Validate {
        /// Path to a .awir document
        file: String,
        /// Emit machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// Execute a .awir workflow with the reference executor.
    ///
    /// Generation uses a deterministic first-allowed-token policy (a
    /// pipeline smoke test, NOT a model). Tools are mocked (echo).
    /// Requires --tokenizer for the vocab the schema artifacts bind to.
    Run {
        /// Path to a .awir document
        file: String,
        /// tokenizer.json providing the vocab
        #[arg(long)]
        tokenizer: String,
        /// Per-step token budget (default 512)
        #[arg(long, default_value_t = 512)]
        max_tokens: usize,
        /// Replay mode: path to a JSON file with the text each llm_step
        /// should produce (string, or array of strings per step). Every
        /// replayed token is checked against the live mask — a conformance
        /// check proving the artifact constrains correctly. NOT generation.
        #[arg(long, conflicts_with_all = ["model", "endpoint"])]
        replay: Option<String>,
        /// Generate with a real model via an OpenAI-compatible
        /// /chat/completions endpoint. Requires --tokenizer matching the
        /// served model's vocab. Output is re-encoded and every token is
        /// mask-checked — generation is verified, not assumed.
        #[arg(long)]
        model: Option<String>,
        /// Base URL of the OpenAI-compatible API (e.g.
        /// https://api.openai.com/v1, http://localhost:8000/v1)
        #[arg(long, default_value = "https://api.openai.com/v1")]
        endpoint: String,
        /// Env var holding the API key (empty/unset = no auth header,
        /// e.g. local vLLM/SGLang)
        #[arg(long, default_value = "OPENAI_API_KEY")]
        api_key_env: String,
        /// Structured-output mode sent to the endpoint:
        /// `json_schema` (default, OpenAI/vLLM/SGLang structured outputs)
        /// or `none` (plain chat completion)
        #[arg(long, default_value = "json_schema", value_parser = ["json_schema", "none"])]
        response_format: String,
        /// Write a copy of the input document with the run's
        /// `agentir-exec/0.1` evidence record appended to
        /// `meta.executions` — the doc accumulates its conformance
        /// trail (moat-C). The input file is never modified.
        #[arg(long)]
        evidence_out: Option<String>,
        /// Caller-supplied run identity recorded into the evidence
        /// record's `run_id` (e.g. a CI run or deployment id) — binds
        /// the record to the invocation that produced it
        #[arg(long, requires = "evidence_out")]
        run_id: Option<String>,
        /// Emit the execution trace as JSON
        #[arg(long)]
        json: bool,
    },
    /// Compact `meta.executions`: keep the newest `--keep` records and
    /// fold the rest into a lineage-preserving tombstone
    /// (`agentir-exec-compaction/0.1` — folded count, status tallies,
    /// time bounds). Prior tombstones merge; nothing is silently
    /// deleted. The input file is never modified.
    Compact {
        /// Path to a .awir document carrying evidence records
        file: String,
        /// Records to keep (default 10)
        #[arg(long, default_value_t = 10)]
        keep: usize,
        /// Write the compacted document here (required — never in-place)
        #[arg(long)]
        out: String,
    },
    /// Export `meta.executions` to JSONL — one evidence record per line,
    /// stamped with workflow_id + doc_fingerprint so an external audit
    /// store can key trails across document versions. The doc itself is
    /// unchanged; export is how evidence LEAVES the artifact (data
    /// portability, never hostage).
    ExportEvidence {
        /// Path to a .awir document carrying evidence records
        file: String,
        /// Write JSONL here (required)
        #[arg(long)]
        out: String,
    },
    /// Import an external spec into a new .awir document.
    ///
    /// `json-schema`: the file is a single JSON schema → llm_step →
    /// optional tool_call (--tool NAME) → terminate.
    /// `openai-tools`: an OpenAI `tools`/`functions` spec — each
    /// function becomes llm_step (its `parameters` schema) → tool_call
    /// named after the function, chained sequentially to terminate.
    /// `langgraph`: a `get_graph().to_json()` dump (`{"nodes":[…],
    /// "edges":[…]}`) — __start__/__end__ become entry/terminate,
    /// conditional edges become `branch` nodes (v0: they parse, the
    /// executor rejects them — structure is lossless, semantics are
    /// not executed). An optional top-level `schemas` object binds
    /// `{node_id: <json-schema>}` to mark llm_steps; nodes without one
    /// import as tool_calls (prompts live in user code, not the graph —
    /// `--prompt` sets the step text). Cyclic graphs fail validation:
    /// AW-IR v0 has no loop construct.
    /// Default `auto` detects: a `tools` array or `function` key ⇒
    /// openai-tools; `nodes`+`edges` arrays ⇒ langgraph; else
    /// json-schema.
    Import {
        /// Path to the input spec (JSON)
        file: String,
        /// Input format
        #[arg(long, default_value = "auto", value_parser = ["auto", "json-schema", "openai-tools", "langgraph"])]
        from: String,
        /// workflow_id (default: filename stem / first function name)
        #[arg(long)]
        name: Option<String>,
        /// Prompt for the generated llm_step node(s)
        #[arg(long, default_value = "Produce the tool-call arguments.")]
        prompt: String,
        /// Emit a tool_call with this tool name after generation
        /// (json-schema imports only)
        #[arg(long)]
        tool: Option<String>,
        /// tokenizer.json to bind into the compiled artifacts
        /// (vocab fingerprint + mask table); without it artifacts are
        /// vocab-agnostic
        #[arg(long)]
        tokenizer: Option<String>,
        /// Mask-table exploration budget (requires --tokenizer)
        #[arg(long, default_value_t = 0)]
        mask_table_budget: usize,
        /// Write the .awir document here (required — never in-place)
        #[arg(long)]
        out: String,
    },
    /// Export a .awir document back to a framework spec — the
    /// round-trip half of `awir import`.
    ///
    /// `openai-tools`: regenerates a `tools` array — one function per
    /// `tool_call` node, `parameters` from the paired llm_step
    /// artifact's `source_schema`; extra fields (description, strict,
    /// …) restored from `meta.imports.openai_tools_raw`.
    /// `langgraph`: regenerates a `get_graph().to_json()`-shaped dump —
    /// runnable nodes, `__start__`/`__end__` sentinels, plain edges from
    /// control edges, conditional edges from
    /// `meta.imports.langgraph_conditional_edges`, node `data` from
    /// `langgraph_node_data`, plus a `schemas` sidecar rebuilt from
    /// llm_step artifact `source_schema`s.
    /// `json-schema`: the `source_schema` of the doc's single artifact.
    Export {
        /// Path to a .awir document
        file: String,
        /// Target format
        #[arg(long, value_parser = ["openai-tools", "langgraph", "json-schema"])]
        to: String,
        /// Write the exported spec here
        #[arg(long)]
        out: String,
    },
}

fn main() {
    let cli = Cli::parse();
    match cli.command {
        None => println!(
            "agentir {} — run `agentir doctor` to check your environment",
            env!("CARGO_PKG_VERSION")
        ),
        Some(Command::Doctor {
            tokenizer,
            artifact,
            fetch_tokenizer,
            tokenizer_out,
        }) => doctor(
            tokenizer.as_deref(),
            artifact.as_deref(),
            fetch_tokenizer.as_deref(),
            tokenizer_out.as_deref(),
        ),
        Some(Command::Bench {
            schema,
            tokenizer,
            steps,
            json,
        }) => bench(&schema, &tokenizer, steps, json),
        Some(Command::Compile {
            schema,
            output,
            tokenizer,
            mask_table_budget,
            external,
        }) => compile(
            &schema,
            output.as_deref(),
            tokenizer.as_deref(),
            mask_table_budget,
            external,
        ),
        Some(Command::Validate {
            schema,
            json,
            external,
        }) => validate(&schema, json, external),
        Some(Command::Inspect { artifact }) => inspect(&artifact),
        Some(Command::Explain {
            artifact,
            token,
            prefix,
            tokenizer,
        }) => explain(&artifact, token, prefix.as_deref(), tokenizer.as_deref()),
        Some(Command::Awir { cmd }) => match cmd {
            AwirCmd::Validate { file, json } => awir_validate(&file, json),
            AwirCmd::Run {
                file,
                tokenizer,
                max_tokens,
                replay,
                model,
                endpoint,
                api_key_env,
                response_format,
                evidence_out,
                run_id,
                json,
            } => awir_run(
                &file,
                &tokenizer,
                max_tokens,
                replay.as_deref(),
                ProviderOpts {
                    model: model.as_deref(),
                    endpoint: &endpoint,
                    api_key_env: &api_key_env,
                    response_format: &response_format,
                },
                evidence_out.as_deref().map(|out| EvidenceOpts {
                    out,
                    run_id: run_id.as_deref(),
                }),
                json,
            ),
            AwirCmd::Compact { file, keep, out } => awir_compact(&file, keep, &out),
            AwirCmd::ExportEvidence { file, out } => awir_export_evidence(&file, &out),
            AwirCmd::Import {
                file,
                from,
                name,
                prompt,
                tool,
                tokenizer,
                mask_table_budget,
                out,
            } => awir_import(
                &file,
                &from,
                name.as_deref(),
                &prompt,
                tool.as_deref(),
                tokenizer.as_deref(),
                mask_table_budget,
                &out,
            ),
            AwirCmd::Export { file, to, out } => awir_export(&file, &to, &out),
        },
        Some(Command::Whoami) => whoami(),
        Some(Command::Export { artifacts, output }) => export(&artifacts, &output),
        Some(Command::Audit {
            artifacts,
            action,
            since,
        }) => audit(&artifacts, action.as_deref(), since.as_deref()),
        Some(Command::Run {
            cmd: RunCmd::List { artifacts, since },
        }) => run_list(&artifacts, since.as_deref()),
    }
}

fn whoami() {
    println!(
        "agentir whoami — {} (CLI needs no account)",
        theme::act("local")
    );
    println!("  version: {}", theme::dim(env!("CARGO_PKG_VERSION")));
    println!("  core:    {}", theme::dim(agentir_core::healthcheck()));
    println!(
        "  console: {}",
        theme::dim("python -m agentir.console (pip install agentir)")
    );
}

/// Mirror of the console's /api/export — every file the workspace
/// persists, packed as a portable .tar.gz. Data is never hostage.
fn export(artifacts: &str, output: &str) {
    let dir = Path::new(artifacts);
    if !dir.is_dir() {
        eprintln!(
            "{} agentir export: artifacts dir {artifacts} does not exist — run `agentir compile` first or pass --artifacts",
            theme::err_tag("E_INPUT")
        );
        std::process::exit(2);
    }
    let mut members: Vec<std::path::PathBuf> = Vec::new();
    let mut collect = |sub: &Path, ext: &str| {
        if let Ok(rd) = std::fs::read_dir(sub) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_file() && p.extension().is_some_and(|x| x == ext) {
                    members.push(p);
                }
            }
        }
    };
    collect(dir, "air");
    collect(&dir.join("runs"), "json");
    for extra in ["runs.jsonl", "audit.jsonl"] {
        let p = dir.join(extra);
        if p.is_file() {
            members.push(p);
        }
    }
    members.sort();
    if members.is_empty() {
        eprintln!(
            "{} agentir export: {artifacts} is empty — nothing to export",
            theme::err_tag("E_INPUT")
        );
        std::process::exit(2);
    }

    let file = std::fs::File::create(output).unwrap_or_else(|e| {
        eprintln!(
            "{} agentir export: cannot write {output}: {e}",
            theme::err_tag("E_INPUT")
        );
        std::process::exit(2);
    });
    let gz = flate2::write::GzEncoder::new(file, flate2::Compression::default());
    let mut tar = tar::Builder::new(gz);
    for p in &members {
        let name = p.strip_prefix(dir).unwrap_or(p);
        tar.append_path_with_name(p, name).unwrap_or_else(|e| {
            eprintln!(
                "{} agentir export: cannot pack {}: {e}",
                theme::err_tag("E_INPUT"),
                p.display()
            );
            std::process::exit(2);
        });
    }
    tar.into_inner()
        .and_then(|gz| gz.finish())
        .unwrap_or_else(|e| {
            eprintln!(
                "{} agentir export: write failed: {e}",
                theme::err_tag("E_INPUT")
            );
            std::process::exit(2);
        });
    let size = std::fs::metadata(output).map(|m| m.len()).unwrap_or(0);
    println!(
        "{}",
        theme::act(&format!(
            "exported → {output} ({} files, {} bytes)",
            members.len(),
            size
        ))
    );
}

/// Parse `--since` values ("45m", "12h", "30d") into an epoch cutoff.
fn parse_since(s: &str) -> Result<f64, String> {
    let (num, unit) = s.split_at(s.len().saturating_sub(1));
    let mult = match unit {
        "m" => 60.0,
        "h" => 3600.0,
        "d" => 86400.0,
        _ => return Err(format!("bad --since {s:?} — use 45m, 12h or 30d")),
    };
    let n: f64 = num
        .parse()
        .map_err(|_| format!("bad --since {s:?} — use 45m, 12h or 30d"))?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    Ok(now - n * mult)
}

fn fmt_age(ts: f64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    let ago = (now - ts).max(0.0);
    if ago < 3600.0 {
        format!("{}m ago", (ago / 60.0) as u64)
    } else if ago < 86400.0 {
        format!("{}h ago", (ago / 3600.0) as u64)
    } else {
        format!("{}d ago", (ago / 86400.0) as u64)
    }
}

/// CLI mirror of the console's audit page — reads audit.jsonl and
/// prints filtered events. The console writes it on mutating ops.
fn audit(artifacts: &str, action: Option<&str>, since: Option<&str>) {
    let ledger = Path::new(artifacts).join("audit.jsonl");
    if !ledger.is_file() {
        eprintln!(
            "{} agentir audit: no audit trail at {} — the console writes it on mutating ops (compile, import, decode, trace, delete)",
            theme::err_tag("E_INPUT"),
            ledger.display()
        );
        std::process::exit(2);
    }
    let cutoff = since.map(|s| {
        parse_since(s).unwrap_or_else(|e| {
            eprintln!("{} agentir audit: {e}", theme::err_tag("E_INPUT"));
            std::process::exit(2);
        })
    });
    let text = std::fs::read_to_string(&ledger).unwrap_or_else(|e| {
        eprintln!(
            "{} agentir audit: cannot read {}: {e}",
            theme::err_tag("E_INPUT"),
            ledger.display()
        );
        std::process::exit(2);
    });
    let mut shown = 0usize;
    for line in text.lines() {
        let ev: serde_json::Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(_) => continue,
        };
        if let Some(a) = action {
            if ev.get("action").and_then(|v| v.as_str()) != Some(a) {
                continue;
            }
        }
        if let Some(cut) = cutoff {
            let ts = ev.get("ts").and_then(|v| v.as_f64()).unwrap_or(0.0);
            if ts < cut {
                continue;
            }
        }
        let ts = ev.get("ts").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let act = ev.get("action").and_then(|v| v.as_str()).unwrap_or("?");
        let resource = ev.get("resource").and_then(|v| v.as_str()).unwrap_or("—");
        let source = ev
            .get("source")
            .and_then(|v| v.as_str())
            .unwrap_or("console");
        let ip = ev.get("ip").and_then(|v| v.as_str()).unwrap_or("—");
        // destructive actions in error-red — same signal as the page
        let styled = if act.contains("delete") || act.contains("clear") {
            theme::err(act)
        } else {
            act.to_string()
        };
        println!(
            "{:>7}  {}  {}  {}",
            fmt_age(ts),
            styled,
            resource,
            theme::dim(&format!("({source} · {ip})"))
        );
        shown += 1;
    }
    if shown == 0 {
        println!("{}", theme::dim("no matching audit events"));
    }
}

/// CLI mirror of the console's run list — reads runs.jsonl, the same
/// ledger billing/usage derives from.
fn run_list(artifacts: &str, since: Option<&str>) {
    let ledger = Path::new(artifacts).join("runs.jsonl");
    if !ledger.is_file() {
        eprintln!(
            "{} agentir run list: no run ledger at {} — the console records decode/trace runs there",
            theme::err_tag("E_INPUT"),
            ledger.display()
        );
        std::process::exit(2);
    }
    let cutoff = since.map(|s| {
        parse_since(s).unwrap_or_else(|e| {
            eprintln!("{} agentir run list: {e}", theme::err_tag("E_INPUT"));
            std::process::exit(2);
        })
    });
    let text = std::fs::read_to_string(&ledger).unwrap_or_else(|e| {
        eprintln!(
            "{} agentir run list: cannot read {}: {e}",
            theme::err_tag("E_INPUT"),
            ledger.display()
        );
        std::process::exit(2);
    });
    let mut shown = 0usize;
    for line in text.lines() {
        let ev: serde_json::Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(_) => continue,
        };
        if let Some(cut) = cutoff {
            let ts = ev.get("ts").and_then(|v| v.as_f64()).unwrap_or(0.0);
            if ts < cut {
                continue;
            }
        }
        let ts = ev.get("ts").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let kind = ev.get("kind").and_then(|v| v.as_str()).unwrap_or("?");
        let artifact = ev.get("artifact").and_then(|v| v.as_str()).unwrap_or("—");
        let steps = ev.get("steps").and_then(|v| v.as_u64()).unwrap_or(0);
        let rid = ev.get("run_id").and_then(|v| v.as_str()).unwrap_or("—");
        let status = match ev.get("finished").and_then(|v| v.as_bool()) {
            Some(true) => theme::ok("done"),
            Some(false) => theme::act("partial"),
            None => theme::dim("?"),
        };
        let mean = ev
            .get("mean_us")
            .and_then(|v| v.as_f64())
            .map(|m| format!("{m:.0}µs/step"))
            .unwrap_or_else(|| "—".to_string());
        println!(
            "{:>7}  {:<6} {:<24} {} steps · {} · {} {}",
            fmt_age(ts),
            kind,
            artifact,
            steps,
            mean,
            status,
            theme::dim(rid)
        );
        shown += 1;
    }
    if shown == 0 {
        println!("{}", theme::dim("no matching runs"));
    }
}

/// Resolve a --fetch-tokenizer argument to a Hugging Face repo id.
/// Friendly aliases map to ungated repos; anything containing `/`
/// is treated as an `org/name` repo id directly.
fn tokenizer_repo(spec: &str) -> Result<String, String> {
    let repo = match spec {
        "qwen" | "qwen2" | "qwen2.5" => "Qwen/Qwen2.5-7B-Instruct",
        "mistral" | "mistral-7b" => "mistralai/Mistral-7B-v0.1",
        other => other,
    };
    if repo.contains('/') {
        Ok(repo.to_string())
    } else {
        Err(format!(
            "unknown tokenizer `{spec}` — pass an HF repo id like \
             `Qwen/Qwen2.5-7B-Instruct`, or an alias: qwen2.5, mistral-7b"
        ))
    }
}

fn fetch_tokenizer(spec: &str, out: &str) -> Result<(), String> {
    let repo = tokenizer_repo(spec)?;
    let url = format!("https://huggingface.co/{repo}/resolve/main/tokenizer.json");
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(300))
        .user_agent("agentir-cli")
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .get(&url)
        .send()
        .map_err(|e| format!("cannot reach huggingface.co: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "GET {url} → HTTP {} — check the repo id (gated models need a manual download)",
            resp.status()
        ));
    }
    let bytes = resp.bytes().map_err(|e| e.to_string())?;
    std::fs::write(out, &bytes).map_err(|e| format!("cannot write {out}: {e}"))?;
    println!(
        "{} fetched {repo} → {out} ({} MB)",
        theme::ok("✓"),
        theme::dim(&format!("{:.1}", bytes.len() as f64 / 1_048_576.0))
    );
    Ok(())
}

fn doctor(
    tokenizer: Option<&str>,
    artifact: Option<&str>,
    fetch: Option<&str>,
    tokenizer_out: Option<&str>,
) {
    let mut ok = true;
    let mut checks = 1usize; // core healthcheck
    println!(
        "{} core: {}",
        theme::ok("✓"),
        theme::dim(agentir_core::healthcheck())
    );

    let mut tokenizer = tokenizer.map(|s| s.to_string());
    if let Some(spec) = fetch {
        let out = tokenizer_out.unwrap_or("tokenizer.json");
        match fetch_tokenizer(spec, out) {
            Ok(()) => {
                if tokenizer.is_none() {
                    tokenizer = Some(out.to_string());
                }
            }
            Err(e) => {
                eprintln!("{} fetch tokenizer {spec}: {e}", theme::d_err("✗"));
                ok = false;
            }
        }
    }

    if let Some(path) = tokenizer.as_deref() {
        checks += 1;
        match agentir_core::HfVocab::from_file(path) {
            Ok(v) => println!(
                "{} tokenizer {path}: {} tokens",
                theme::ok("✓"),
                theme::dim(&v.len().to_string())
            ),
            Err(e) => {
                eprintln!("{} tokenizer {path}: {e}", theme::d_err("✗"));
                ok = false;
            }
        }
    }

    if let Some(path) = artifact {
        checks += 1;
        match agentir_core::Artifact::load(path) {
            Ok(a) => println!(
                "{} artifact {path}: dialect {}, mask_table={}",
                theme::ok("✓"),
                theme::dim(&a.dialect.to_string()),
                theme::dim(&a.mask_table.is_some().to_string())
            ),
            Err(e) => {
                eprintln!("{} artifact {path}: {e}", theme::d_err("✗"));
                ok = false;
            }
        }
    }

    if ok {
        println!(
            "{}",
            theme::ok(&format!("status READY — {checks} checks passed"))
        );
    } else {
        println!(
            "{}",
            theme::err(&format!("status FAIL — {checks} checks, see errors above"))
        );
        std::process::exit(1);
    }
}

fn compile(
    schema: &str,
    output: Option<&str>,
    tokenizer: Option<&str>,
    mask_table_budget: usize,
    external: Vec<(String, String)>,
) {
    let src = match std::fs::read_to_string(schema) {
        Ok(s) => s,
        Err(e) => {
            eprintln!(
                "{} agentir compile: cannot read {schema}: {e}",
                theme::err_tag("E_INPUT")
            );
            std::process::exit(2);
        }
    };
    let docs = external_docs(&external);
    let mut resolver = |uri: &str| {
        docs.get(uri)
            .cloned()
            .ok_or_else(|| agentir_core::SchemaError::UnsupportedKeyword {
                keyword: format!("external $ref `{uri}` — pass --external {uri}=<path>"),
                path: "$".into(),
            })
    };
    let artifact = match (tokenizer, mask_table_budget) {
        (Some(tok_path), budget) if budget > 0 => {
            let vocab = match agentir_core::HfVocab::from_file(tok_path) {
                Ok(v) => v,
                Err(e) => {
                    eprintln!(
                        "{} agentir compile: tokenizer load failed: {e}",
                        theme::err_tag("E_INPUT")
                    );
                    std::process::exit(2);
                }
            };
            match agentir_core::Artifact::compile_with_table_and(
                &src,
                &vocab,
                budget,
                &mut resolver,
            ) {
                Ok((a, t)) => {
                    eprintln!(
                        "{}",
                        theme::d_dim(&format!(
                            "mask table — {} states, {} frontier, {} escape-adjacent skipped, coverage {:.1}%, budget_exceeded={}",
                            t.explored,
                            t.frontier,
                            t.skipped_exact,
                            t.coverage() * 100.0,
                            t.budget_exceeded
                        ))
                    );
                    Ok(a)
                }
                Err(e) => {
                    eprintln!("{} agentir compile: {e}", theme::err_tag("E_SCHEMA"));
                    std::process::exit(1);
                }
            }
        }
        (Some(tok_path), _) => {
            let vocab = match agentir_core::HfVocab::from_file(tok_path) {
                Ok(v) => v,
                Err(e) => {
                    eprintln!(
                        "{} agentir compile: tokenizer load failed: {e}",
                        theme::err_tag("E_INPUT")
                    );
                    std::process::exit(2);
                }
            };
            agentir_core::Artifact::compile_for_vocab_with(&src, &vocab, &mut resolver)
        }
        (None, budget) if budget > 0 => {
            eprintln!(
                "{} agentir compile: --mask-table-budget requires --tokenizer",
                theme::err_tag("E_INPUT")
            );
            std::process::exit(2);
        }
        (None, _) => agentir_core::Artifact::compile_with(&src, &mut resolver),
    };
    let artifact = match artifact {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{} agentir compile: {e}", theme::err_tag("E_SCHEMA"));
            std::process::exit(1);
        }
    };
    match artifact.to_bytes() {
        Ok(bytes) => match output {
            Some(path) => {
                if let Err(e) = std::fs::write(path, &bytes) {
                    eprintln!(
                        "{} agentir compile: cannot write {path}: {e}",
                        theme::err_tag("E_INPUT")
                    );
                    std::process::exit(2);
                }
                eprintln!(
                    "{}",
                    theme::d_act(&format!(
                        "compiled → {} ({} bytes, dialect {}) · artifact: DRAFT",
                        path,
                        bytes.len(),
                        artifact.dialect
                    ))
                );
            }
            None => {
                use std::io::Write;
                let _ = std::io::stdout().write_all(&bytes);
            }
        },
        Err(e) => {
            eprintln!("{} agentir compile: {e}", theme::err_tag("E_SCHEMA"));
            std::process::exit(1);
        }
    }
}

/// `--external uri=path` — maps a `$ref` document URI to a local file.
fn parse_external(s: &str) -> Result<(String, String), String> {
    let (uri, path) = s
        .split_once('=')
        .ok_or_else(|| "expected uri=path".to_string())?;
    if uri.is_empty() || path.is_empty() {
        return Err("expected non-empty uri and path".to_string());
    }
    Ok((uri.to_string(), path.to_string()))
}

/// Load `uri=path` pairs into a resolver map of parsed JSON docs.
fn external_docs(
    external: &[(String, String)],
) -> std::collections::HashMap<String, serde_json::Value> {
    let mut out = std::collections::HashMap::new();
    for (uri, path) in external {
        match std::fs::read_to_string(path)
            .map_err(|e| e.to_string())
            .and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string()))
        {
            Ok(v) => {
                out.insert(uri.clone(), v);
            }
            Err(e) => {
                eprintln!(
                    "{} agentir: cannot load --external {uri}={path}: {e}",
                    theme::err_tag("E_INPUT")
                );
                std::process::exit(2);
            }
        }
    }
    out
}

fn validate(schema: &str, json_out: bool, external: Vec<(String, String)>) {
    let src = match std::fs::read_to_string(schema) {
        Ok(s) => s,
        Err(e) => {
            eprintln!(
                "{} agentir validate: cannot read {schema}: {e}",
                theme::err_tag("E_INPUT")
            );
            std::process::exit(2);
        }
    };
    let docs = external_docs(&external);
    let mut resolver = |uri: &str| {
        docs.get(uri)
            .cloned()
            .ok_or_else(|| agentir_core::SchemaError::UnsupportedKeyword {
                keyword: format!("external $ref `{uri}` — pass --external {uri}=<path>"),
                path: "$".into(),
            })
    };
    match agentir_core::compile_schema_doc_with(&src, &mut resolver) {
        Ok((node, defs)) => {
            let (mut nodes, mut fields, mut enums) = ir_stats(&node);
            for d in &defs {
                let (n, f, e) = ir_stats(d);
                nodes += n;
                fields += f;
                enums += e;
            }
            if json_out {
                println!(
                    "{}",
                    serde_json::json!({
                        "valid": true,
                        "dialect": agentir_core::SCHEMA_DIALECT,
                        "ir_nodes": nodes,
                        "object_fields": fields,
                        "enum_nodes": enums,
                    })
                );
            } else {
                println!("{} agentir validate: valid", theme::ok("✓"));
                println!(
                    "  dialect:       {}",
                    theme::dim(agentir_core::SCHEMA_DIALECT)
                );
                println!("  ir nodes:      {}", theme::dim(&nodes.to_string()));
                println!("  object fields: {}", theme::dim(&fields.to_string()));
                println!("  enum nodes:    {}", theme::dim(&enums.to_string()));
            }
        }
        Err(e) => {
            if json_out {
                println!(
                    "{}",
                    serde_json::json!({ "valid": false, "error": e.to_string(), "code": "E_SCHEMA" })
                );
            } else {
                eprintln!("{} agentir validate: {e}", theme::err_tag("E_SCHEMA"));
            }
            std::process::exit(1);
        }
    }
}

fn ir_stats(node: &agentir_core::Node) -> (usize, usize, usize) {
    use agentir_core::Node;
    match node {
        Node::Object { fields, map, .. } => {
            let mut n = 1;
            let mut f = fields.len();
            let mut e = 0;
            for field in fields.iter() {
                let (cn, cf, ce) = ir_stats(&field.ty);
                n += cn;
                f += cf;
                e += ce;
            }
            if let Some(m) = map {
                for (_, ty) in m.patterns.iter() {
                    let (cn, cf, ce) = ir_stats(ty);
                    n += cn;
                    f += cf;
                    e += ce;
                }
                if let Some(a) = &m.additional {
                    let (cn, cf, ce) = ir_stats(a);
                    n += cn;
                    f += cf;
                    e += ce;
                }
            }
            (n, f, e)
        }
        Node::Array { elem, .. } => {
            let (n, f, e) = ir_stats(elem);
            (n + 1, f, e)
        }
        Node::Tuple { elems, rest, .. } => {
            let mut n = 1;
            let (mut f, mut e) = (0, 0);
            for el in elems {
                let (cn, cf, ce) = ir_stats(el);
                n += cn;
                f += cf;
                e += ce;
            }
            if let Some(r) = rest {
                let (cn, cf, ce) = ir_stats(r);
                n += cn;
                f += cf;
                e += ce;
            }
            (n, f, e)
        }
        Node::Enum(_) => (1, 0, 1),
        _ => (1, 0, 0),
    }
}

fn inspect(path: &str) {
    let artifact = match agentir_core::Artifact::load(path) {
        Ok(a) => a,
        Err(e) => {
            eprintln!(
                "{} agentir inspect: {e}",
                theme::err_tag("E_ARTIFACT_STALE_KEY")
            );
            std::process::exit(1);
        }
    };
    let file_len = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    println!("artifact: {}", Path::new(path).display());
    println!("  air_version: {}", agentir_core::AIR_VERSION);
    println!("  dialect: {}", artifact.dialect);
    println!("  file_size: {} bytes", file_len);
    match &artifact.tokenizer {
        Some(t) => println!(
            "  tokenizer: {} (vocab {} tokens, fingerprint {:016x})",
            t.kind, t.vocab_size, t.fingerprint
        ),
        None => println!("  tokenizer: unbound (portable IR — any vocab may serve)"),
    }
    match &artifact.mask_table {
        Some(t) => println!(
            "  mask_table: {} entries, vocab {}, explored {}, frontier {}, escape-adjacent skipped {}, coverage {:.1}%, budget_exceeded={}",
            t.entries.len(),
            t.vocab_size,
            t.explored,
            t.frontier,
            t.skipped_exact,
            t.coverage() * 100.0,
            t.budget_exceeded
        ),
        None => println!("  mask_table: none (masks computed live at runtime)"),
    }
    println!("  ir:");
    print_ir(artifact.ir(), 1);
    if !artifact.defs.is_empty() {
        println!("  defs arena:");
        for (i, d) in artifact.defs.iter().enumerate() {
            println!("    [{i}]");
            print_ir(d, 2);
        }
    }
}

fn prop_cons(min: u32, max: Option<u32>) -> String {
    match (min, max) {
        (0, None) => String::new(),
        (lo, hi) => format!(" [{lo}..{}]", hi.map_or("*".into(), |m| m.to_string())),
    }
}

fn bound_cons(b: &agentir_core::NumBounds) -> String {
    let mut parts = vec![];
    if let Some(v) = b.min {
        parts.push(format!("{}{}", if b.min_excl { ">" } else { ">=" }, v));
    }
    if let Some(v) = b.max {
        parts.push(format!("{}{}", if b.max_excl { "<" } else { "<=" }, v));
    }
    if let Some(v) = b.multiple_of {
        parts.push(format!("%{v}"));
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!(" [{}]", parts.join(" "))
    }
}

fn print_ir(node: &agentir_core::ir::Node, depth: usize) {
    use agentir_core::ir::Node;
    let pad = "  ".repeat(depth);
    match node {
        Node::Object {
            fields,
            map,
            min_props,
            max_props,
        } => {
            let cons = prop_cons(*min_props, *max_props);
            println!("{pad}object ({} fields{cons})", fields.len());
            for f in fields.iter() {
                let req = if f.required { "required" } else { "optional" };
                println!("{pad}  .{} ({req})", f.name);
                print_ir(&f.ty, depth + 2);
            }
            if let Some(m) = map {
                for (p, ty) in m.patterns.iter() {
                    println!("{pad}  /{}/ (pattern)", p.source());
                    print_ir(ty, depth + 2);
                }
                if let Some(a) = &m.additional {
                    println!("{pad}  * (additional)");
                    print_ir(a, depth + 2);
                }
            }
        }
        Node::Array {
            elem,
            min_items,
            max_items,
            unique,
        } => {
            let mut cons = prop_cons(*min_items, *max_items);
            if *unique {
                cons.push_str(" unique");
            }
            println!("{pad}array{cons}");
            print_ir(elem, depth + 1);
        }
        Node::Tuple {
            elems,
            rest,
            min_items,
            max_items,
            unique,
        } => {
            let mut cons = prop_cons(*min_items, *max_items);
            if *unique {
                cons.push_str(" unique");
            }
            println!("{pad}tuple{cons}");
            for (i, el) in elems.iter().enumerate() {
                println!("{pad}  [{i}]");
                print_ir(el, depth + 2);
            }
            if let Some(r) = rest {
                println!("{pad}  * (additionalItems)");
                print_ir(r, depth + 2);
            }
        }
        Node::String {
            min_len,
            max_len,
            pattern,
        } => {
            let pat = pattern
                .as_ref()
                .map(|p| format!(" pattern:{:?}", p.source()))
                .unwrap_or_default();
            println!("{pad}string{}{pat}", prop_cons(*min_len, *max_len))
        }
        Node::Integer { bounds } => println!("{pad}integer{}", bound_cons(bounds)),
        Node::Number { bounds } => println!("{pad}number{}", bound_cons(bounds)),
        Node::Boolean => println!("{pad}boolean"),
        Node::Null => println!("{pad}null"),
        Node::Enum(values) => {
            let names: Vec<String> = values
                .iter()
                .map(|v| match v {
                    agentir_core::schema::EnumValue::Str(s) => format!("\"{s}\""),
                    agentir_core::schema::EnumValue::Int(i) => i.to_string(),
                    agentir_core::schema::EnumValue::Float(r) => r.clone(),
                    agentir_core::schema::EnumValue::Bool(b) => b.to_string(),
                    agentir_core::schema::EnumValue::Null => "null".to_string(),
                })
                .collect();
            println!("{pad}enum [{}]", names.join(", "));
        }
        Node::Union(alts) => {
            println!("{pad}union ({} alternatives)", alts.len());
            for a in alts.iter() {
                print_ir(a, depth + 1);
            }
        }
        Node::Ref { id, name } => println!("{pad}$ref → defs[{id}] ({name})"),
        Node::Any => println!("{pad}any"),
    }
}

fn bench(schema: &str, tokenizer: &str, steps: usize, json_out: bool) {
    use std::time::Instant;

    let src = match std::fs::read_to_string(schema) {
        Ok(s) => s,
        Err(e) => {
            eprintln!(
                "{} agentir bench: cannot read {schema}: {e}",
                theme::err_tag("E_INPUT")
            );
            std::process::exit(2);
        }
    };

    let t = Instant::now();
    let (node, defs) = match agentir_core::compile_schema_doc(&src) {
        Ok(nd) => nd,
        Err(e) => {
            eprintln!(
                "{} agentir bench: schema compile failed: {e}",
                theme::err_tag("E_SCHEMA")
            );
            std::process::exit(1);
        }
    };
    let schema_ms = t.elapsed().as_secs_f64() * 1e3;

    let t = Instant::now();
    let vocab = match agentir_core::HfVocab::from_file(tokenizer) {
        Ok(v) => v,
        Err(e) => {
            eprintln!(
                "{} agentir bench: tokenizer load failed: {e}",
                theme::err_tag("E_INPUT")
            );
            std::process::exit(2);
        }
    };
    let vocab_ms = t.elapsed().as_secs_f64() * 1e3;
    let vocab_len = vocab.len();

    let t = Instant::now();
    let mut provider =
        agentir_core::MaskProvider::with_defs(&node, std::sync::Arc::new(defs), vocab);
    let provider_ms = t.elapsed().as_secs_f64() * 1e3;

    // Per-step mask latency: mask() then feed the first allowed id.
    // Walks real FSM states; stops early on dead-end (reported honestly).
    let mut latencies: Vec<f64> = Vec::new();
    let mut completed = 0usize;
    for _ in 0..steps {
        if provider.is_complete() {
            break;
        }
        let t = Instant::now();
        let first = provider.mask().iter_allowed().next();
        latencies.push(t.elapsed().as_secs_f64() * 1e3);
        match first {
            Some(id) => {
                if provider.feed_ids(&[id as u32]).is_err() {
                    break;
                }
            }
            None => break,
        }
        completed += 1;
    }
    latencies.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let pct = |p: f64| -> f64 {
        if latencies.is_empty() {
            0.0
        } else {
            latencies[((latencies.len() - 1) as f64 * p) as usize]
        }
    };

    if json_out {
        println!(
            "{}",
            serde_json::json!({
                "schema": schema,
                "tokenizer": tokenizer,
                "vocab_size": vocab_len,
                "schema_compile_ms": schema_ms,
                "vocab_load_ms": vocab_ms,
                "provider_init_ms": provider_ms,
                "steps_completed": completed,
                "mask_ms_p50": pct(0.50),
                "mask_ms_p99": pct(0.99),
                "mask_ms_max": latencies.last().copied().unwrap_or(0.0),
            })
        );
        return;
    }

    println!("agentir bench");
    println!("  schema:      {schema}");
    println!("  tokenizer:   {tokenizer} ({} tokens)", vocab_len);
    println!("  compile:     {schema_ms:.2} ms");
    println!("  vocab load:  {vocab_ms:.2} ms");
    println!("  provider:    {provider_ms:.2} ms");
    println!(
        "  mask/step:   p50 {:.3} ms · p99 {:.3} ms · max {:.3} ms ({} steps)",
        pct(0.50),
        pct(0.99),
        latencies.last().copied().unwrap_or(0.0),
        completed
    );
}

fn explain(
    artifact_path: &str,
    token: Option<usize>,
    prefix: Option<&str>,
    tokenizer: Option<&str>,
) {
    let artifact = match agentir_core::Artifact::load(artifact_path) {
        Ok(a) => a,
        Err(e) => {
            eprintln!(
                "{} agentir explain: {e}",
                theme::err_tag("E_ARTIFACT_STALE_KEY")
            );
            std::process::exit(1);
        }
    };
    let tok_path = match tokenizer {
        Some(p) => p.to_string(),
        None => match &artifact.tokenizer {
            Some(t) => {
                eprintln!(
                    "{} agentir explain: artifact is bound to vocab fingerprint {:016x} — pass --tokenizer <path> to the matching tokenizer.json",
                    theme::err_tag("E_INPUT"),
                    t.fingerprint
                );
                std::process::exit(2);
            }
            None => {
                eprintln!(
                    "{} agentir explain: pass --tokenizer <tokenizer.json>",
                    theme::err_tag("E_INPUT")
                );
                std::process::exit(2);
            }
        },
    };
    let vocab = match agentir_core::HfVocab::from_file(&tok_path) {
        Ok(v) => v,
        Err(e) => {
            eprintln!(
                "{} agentir explain: tokenizer load failed: {e}",
                theme::err_tag("E_INPUT")
            );
            std::process::exit(2);
        }
    };
    let mut provider = match artifact.provider(vocab) {
        Ok(p) => p,
        Err(e) => {
            eprintln!(
                "{} agentir explain: {e}",
                theme::err_tag("E_ARTIFACT_STALE_KEY")
            );
            std::process::exit(1);
        }
    };
    let at = match prefix {
        Some(text) => {
            if let Err(e) = provider.feed_text(text) {
                eprintln!(
                    "{} agentir explain: --prefix is not a viable document prefix: {e}",
                    theme::err_tag("E_SCHEMA")
                );
                std::process::exit(1);
            }
            format!("after prefix {:?}", text)
        }
        None => "document start".to_string(),
    };
    for line in provider.describe_position() {
        println!("position: {line}");
    }
    match token {
        None => {
            let mask = provider.mask();
            let sample: Vec<usize> = mask.iter_allowed().take(20).collect();
            println!("vocab: {} tokens", mask.len());
            println!("allowed at {at}: {} tokens", mask.iter_allowed().count());
            println!("sample allowed ids: {sample:?}");
        }
        Some(id) => {
            let e = provider.explain_id(id);
            println!(
                "token {id}{}: {} at {at}",
                e.text
                    .as_deref()
                    .map(|t| format!(" ({t:?})"))
                    .unwrap_or_default(),
                if e.allowed {
                    theme::ok("✓ ALLOWED")
                } else {
                    theme::err("✗ BLOCKED")
                }
            );
            println!("reason: {}", e.reason);
        }
    }
}

// ----- AW-IR -----

/// Deterministic demo generator: prefers closing lexemes (`"`, `}`, `]`)
/// then shortest non-whitespace tokens, then lowest id — biased toward
/// reaching accept states on real vocabs. This is a pipeline smoke test
/// — NOT a model. A real runtime plugs in via the `Generator` trait.
struct FirstAllowedGen {
    vocab: &'static agentir_core::HfVocab,
}
impl agentir_core::Generator for FirstAllowedGen {
    fn pick(&mut self, allowed: &[u32]) -> Result<Option<u32>, agentir_core::AwError> {
        let mut best: Option<(u8, usize, u32)> = None;
        for &id in allowed {
            let Some(t) = self.vocab.text(id as usize) else {
                continue;
            };
            // Skip whitespace, escapes (`\` opens a pending escape lexeme),
            // and non-ASCII (multi-byte splits can false-reject) — the
            // demo generator must never strand the lexer mid-lexeme.
            if t.trim().is_empty() || t.contains('\\') || !t.is_ascii() {
                continue;
            }
            // `"` first: it is the only token guaranteed to close an
            // open string (in-string states allow everything, so `]`/`}`
            // there are content, not closers). `}`/`]` next for container
            // ends; openers last so containers complete before nesting.
            let rank = if t == "\"" {
                0
            } else if t == "}" {
                1
            } else if t == "]" {
                2
            } else if t.starts_with(['{', '[']) {
                4
            } else {
                3
            };
            let key = (rank, t.len(), id);
            if best.is_none_or(|b| key < b) {
                best = Some(key);
            }
        }
        Ok(best.map(|b| b.2).or_else(|| allowed.first().copied()))
    }

    fn describe(&self) -> Option<serde_json::Value> {
        Some(serde_json::json!({"kind": "first_allowed"}))
    }
}

/// Echo tool runner for `awir run` demos — NOT a real tool backend.
struct EchoTools;
impl agentir_core::ToolRunner for EchoTools {
    fn call(&mut self, tool: &str, args_json: &str) -> Result<String, agentir_core::AwError> {
        Ok(format!("{tool}({args_json})"))
    }
}

/// Replay generator: emits a pre-encoded token sequence, verifying each
/// id against the live allowed-mask. This is a conformance check — it
/// proves the artifact admits exactly the intended document — not a
/// generative model.
/// Multi-step replay: one token queue per `llm_step` (execution
/// order). `begin_step` advances the active queue and rewinds it; a
/// workflow with more step *invocations* than provided queues reuses
/// the last queue — including `repeat` bodies, which re-invoke the
/// same node and so re-serve the same doc each iteration
/// (documented for homogeneous repeat loops).
struct ReplayGen {
    queues: Vec<Vec<u32>>,
    step: usize,
    pos: usize,
    tok_pos: usize,
    source: String,
}
impl agentir_core::Generator for ReplayGen {
    fn begin_step(
        &mut self,
        _prompt: &str,
        _schema: &serde_json::Value,
    ) -> Result<(), agentir_core::AwError> {
        self.step += 1;
        self.pos = 0;
        Ok(())
    }
    fn pick(&mut self, allowed: &[u32]) -> Result<Option<u32>, agentir_core::AwError> {
        let qi = (self.step.max(1) - 1).min(self.queues.len().saturating_sub(1));
        let Some(&id) = self.queues.get(qi).and_then(|q| q.get(self.pos)) else {
            return Ok(None);
        };
        if !allowed.contains(&id) {
            return Err(agentir_core::AwError::Masked {
                token: id,
                step: self.tok_pos,
            });
        }
        self.pos += 1;
        self.tok_pos += 1;
        Ok(Some(id))
    }

    fn describe(&self) -> Option<serde_json::Value> {
        Some(serde_json::json!({
            "kind": "replay",
            "source": self.source,
        }))
    }
}

fn awir_validate(file: &str, json_out: bool) {
    let src = match std::fs::read_to_string(file) {
        Ok(s) => s,
        Err(e) => {
            eprintln!(
                "{} agentir awir validate: cannot read {file}: {e}",
                theme::err_tag("E_INPUT")
            );
            std::process::exit(2);
        }
    };
    match agentir_core::parse_awir(&src) {
        Ok(doc) => {
            let llm = doc
                .nodes
                .iter()
                .filter(|n| matches!(n.kind, agentir_core::AwNodeKind::LlmStep { .. }))
                .count();
            let tools = doc
                .nodes
                .iter()
                .filter(|n| matches!(n.kind, agentir_core::AwNodeKind::ToolCall { .. }))
                .count();
            if json_out {
                println!(
                    "{}",
                    serde_json::json!({
                        "valid": true,
                        "workflow_id": doc.workflow_id,
                        "version": doc.version,
                        "source_framework": doc.source_framework,
                        "verification": doc.verification,
                        "nodes": doc.nodes.len(),
                        "llm_steps": llm,
                        "tool_calls": tools,
                        "schema_artifacts": doc.schema_artifacts.len(),
                        "warnings": doc.warnings,
                    })
                );
            } else {
                println!("{} agentir awir validate: valid", theme::ok("✓"));
                println!("  workflow:   {} v{}", doc.workflow_id, doc.version);
                println!("  framework:  {}", doc.source_framework);
                println!(
                    "  nodes:      {} ({} llm, {} tool)",
                    doc.nodes.len(),
                    llm,
                    tools
                );
                println!(
                    "  artifacts:  {} schema_artifacts, {} kv_prefixes",
                    doc.schema_artifacts.len(),
                    doc.kv_prefixes.len()
                );
                for w in &doc.warnings {
                    println!("  {} {w}", theme::act("!"));
                }
            }
        }
        Err(e) => {
            if json_out {
                println!(
                    "{}",
                    serde_json::json!({"valid": false, "error": e.to_string()})
                );
            } else {
                eprintln!("{} agentir awir validate: {e}", theme::err_tag("E_SCHEMA"));
            }
            std::process::exit(1);
        }
    }
}

/// HTTP generator: one chat-completion request per `llm_step`, then the
/// returned text is re-encoded through the same vocab and every token is
/// verified against the live mask — identical conformance checking to
/// [`ReplayGen`], but with a real model producing the document.
///
/// This is generate-then-verify, not decode-time constraint: the
/// endpoint may constrain via `response_format` (json_schema mode), but
/// AgentIR's artifact remains the authority — any token the model emits
/// that the schema forbids fails the run.
struct HttpGen {
    client: reqwest::blocking::Client,
    url: String,
    model: String,
    api_key: Option<String>,
    vocab: &'static agentir_core::HfVocab,
    response_format: String,
    max_tokens: usize,
    ids: std::collections::VecDeque<u32>,
}

impl agentir_core::Generator for HttpGen {
    fn begin_step(
        &mut self,
        prompt: &str,
        schema: &serde_json::Value,
    ) -> Result<(), agentir_core::AwError> {
        let user = if self.response_format == "json_schema" {
            format!("{prompt}\n\nOutput a single JSON document and nothing else.")
        } else {
            format!(
                "{prompt}\n\nOutput a single JSON document that validates against this JSON Schema, and nothing else:\n{}",
                serde_json::to_string(schema).unwrap_or_else(|_| "{}".into())
            )
        };
        let mut body = serde_json::json!({
            "model": self.model,
            "messages": [
                {"role": "system", "content": "You are a structured-output engine. Emit only the JSON document — no prose, no markdown fences."},
                {"role": "user", "content": user},
            ],
            "temperature": 0.0,
            "max_tokens": self.max_tokens,
        });
        if self.response_format == "json_schema" {
            body["response_format"] = serde_json::json!({
                "type": "json_schema",
                "json_schema": {
                    "name": "agentir_output",
                    "schema": schema,
                    "strict": true,
                }
            });
        }
        let mut req = self.client.post(&self.url).json(&body);
        if let Some(key) = &self.api_key {
            req = req.bearer_auth(key);
        }
        let resp = req.send().map_err(|e| {
            // Transport failures (connect/timeout) are transient —
            // callers can retry; everything else is not.
            let cls = if e.is_connect() || e.is_timeout() {
                "retryable"
            } else {
                "non-retryable"
            };
            agentir_core::AwError::Generator(format!("provider request failed ({cls}): {e}"))
        })?;
        let status = resp.status();
        let payload: serde_json::Value = resp.json().map_err(|e| {
            agentir_core::AwError::Generator(format!(
                "provider response parse failed (non-retryable): {e}"
            ))
        })?;
        if !status.is_success() {
            // 429 + 5xx are transient provider conditions; other 4xx are
            // caller errors — retrying only changes the failure class.
            let cls = if status.as_u16() == 429 || status.is_server_error() {
                "retryable"
            } else {
                "non-retryable"
            };
            return Err(agentir_core::AwError::Generator(format!(
                "provider HTTP {status} ({cls}): {}",
                payload
                    .get("error")
                    .map(|e| e.to_string())
                    .unwrap_or_else(|| payload.to_string())
            )));
        }
        let message = payload.pointer("/choices/0/message").ok_or_else(|| {
            agentir_core::AwError::Generator("provider response missing choices[0].message".into())
        })?;
        let content = message.get("content").and_then(|c| c.as_str());
        // Reasoning models (qwen3, deepseek-r1, o-series) can exhaust
        // max_tokens on reasoning and return empty content — name the
        // cause instead of a bare "empty" failure.
        if content.is_none_or(|c| c.is_empty()) {
            let reasoning = message
                .get("reasoning")
                .or_else(|| message.get("reasoning_content"))
                .and_then(|r| r.as_str())
                .is_some_and(|r| !r.is_empty());
            let finish = payload
                .pointer("/choices/0/finish_reason")
                .and_then(|f| f.as_str())
                .unwrap_or("?");
            return Err(agentir_core::AwError::Generator(if reasoning {
                format!(
                    "provider returned empty content: the model spent the completion \
                     budget on reasoning (finish_reason={finish}) — raise --max-tokens \
                     or disable thinking"
                )
            } else {
                format!("provider returned empty content (finish_reason={finish})")
            }));
        }
        let ids = self
            .vocab
            .encode(content.unwrap_or_default())
            .map_err(|e| {
                agentir_core::AwError::Generator(format!("provider output encode failed: {e}"))
            })?;
        self.ids = ids.into_iter().collect();
        Ok(())
    }

    fn pick(&mut self, allowed: &[u32]) -> Result<Option<u32>, agentir_core::AwError> {
        let Some(id) = self.ids.pop_front() else {
            return Ok(None);
        };
        if !allowed.contains(&id) {
            return Err(agentir_core::AwError::Generator(format!(
                "provider token {id} is MASKED — model output violates the schema artifact"
            )));
        }
        Ok(Some(id))
    }

    fn describe(&self) -> Option<serde_json::Value> {
        Some(serde_json::json!({
            "kind": "openai_chat_completions",
            "model": self.model,
            "endpoint": sanitized_endpoint(&self.url),
            "response_format": self.response_format,
        }))
    }
}

/// Strip credentials from a provider URL before it lands in an
/// evidence record — `https://user:pass@host/...` must not persist the
/// userinfo segment into committed JSON. URLs without credentials are
/// returned verbatim (the request path still uses the raw URL, so auth
/// keeps working; only provenance is sanitized).
fn sanitized_endpoint(url: &str) -> String {
    let trimmed = url.trim_end_matches("/chat/completions");
    match reqwest::Url::parse(trimmed) {
        Ok(mut u) if !u.username().is_empty() || u.password().is_some() => {
            let _ = u.set_username("");
            let _ = u.set_password(None);
            u.to_string()
        }
        _ => trimmed.to_string(),
    }
}

/// Provider connection settings for `awir run --model`.
struct ProviderOpts<'a> {
    model: Option<&'a str>,
    endpoint: &'a str,
    api_key_env: &'a str,
    response_format: &'a str,
}

/// Evidence-record options for `awir run --evidence-out`.
struct EvidenceOpts<'a> {
    out: &'a str,
    run_id: Option<&'a str>,
}

fn awir_run(
    file: &str,
    tokenizer: &str,
    max_tokens: usize,
    replay: Option<&str>,
    provider: ProviderOpts<'_>,
    evidence: Option<EvidenceOpts<'_>>,
    json_out: bool,
) {
    let src = match std::fs::read_to_string(file) {
        Ok(s) => s,
        Err(e) => {
            eprintln!(
                "{} agentir awir run: cannot read {file}: {e}",
                theme::err_tag("E_INPUT")
            );
            std::process::exit(2);
        }
    };
    let doc = match agentir_core::parse_awir(&src) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("{} agentir awir run: {e}", theme::err_tag("E_INPUT"));
            std::process::exit(1);
        }
    };
    let vocab = match agentir_core::HfVocab::from_file(tokenizer) {
        Ok(v) => v,
        Err(e) => {
            eprintln!(
                "{} agentir awir run: tokenizer load failed: {e}",
                theme::err_tag("E_INPUT")
            );
            std::process::exit(2);
        }
    };
    // MaskProvider boxes the vocab ('static) — leak once per process;
    // a CLI run is single-shot so this is bounded and intentional.
    let vocab: &'static agentir_core::HfVocab = Box::leak(Box::new(vocab));

    let generator: Box<dyn agentir_core::Generator> = match replay {
        Some(path) => {
            let text = std::fs::read_to_string(path).unwrap_or_else(|e| {
                eprintln!(
                    "{} agentir awir run: cannot read replay file {path}: {e}",
                    theme::err_tag("E_INPUT")
                );
                std::process::exit(2);
            });
            // Replay file: a JSON string, or an array of strings (one per
            // llm_step in execution order; last entry repeats).
            let docs: Vec<String> = match serde_json::from_str::<serde_json::Value>(&text) {
                Ok(serde_json::Value::Array(a)) => a
                    .iter()
                    .map(|v| v.as_str().unwrap_or_default().to_string())
                    .collect(),
                // A JSON string holds the document itself — use its
                // decoded content, not the quoted/escaped source text.
                Ok(serde_json::Value::String(s)) => vec![s],
                _ => vec![text.trim().to_string()],
            };
            if docs.is_empty() || docs.iter().all(|d| d.is_empty()) {
                eprintln!(
                    "{} agentir awir run: replay file produced no documents",
                    theme::err_tag("E_INPUT")
                );
                std::process::exit(2);
            }
            // Multi-step replay: docs[i] feeds llm_step i (execution
            // order); fewer docs than steps reuses the last doc.
            let llm_steps = doc
                .nodes
                .iter()
                .filter(|n| matches!(n.kind, agentir_core::AwNodeKind::LlmStep { .. }))
                .count();
            if docs.len() > llm_steps {
                eprintln!(
                    "{} agentir awir run: replay has {} documents but the workflow has {llm_steps} llm_step(s)",
                    theme::err_tag("E_INPUT"),
                    docs.len()
                );
                std::process::exit(2);
            }
            if docs.len() != llm_steps {
                eprintln!(
                    "{} {} replay doc(s) for {llm_steps} llm_step(s); last doc repeats",
                    theme::d_note(),
                    docs.len()
                );
            }
            let mut queues: Vec<Vec<u32>> = docs
                .iter()
                .enumerate()
                .map(|(i, d)| {
                    vocab.encode(d).unwrap_or_else(|e| {
                        eprintln!(
                            "{} agentir awir run: replay encode failed (doc {i}): {e}",
                            theme::err_tag("E_INPUT")
                        );
                        std::process::exit(2);
                    })
                })
                .collect();
            // Fewer docs than steps: each remaining step replays the
            // last doc's tokens (queues rewind per begin_step).
            while queues.len() < llm_steps {
                if let Some(last) = queues.last() {
                    queues.push(last.clone());
                } else {
                    break;
                }
            }
            eprintln!(
                "{}",
                theme::d_dim(&format!(
                    "replay mode — {} doc(s), {} tokens mask-checked",
                    queues.len(),
                    queues.iter().map(|q| q.len()).sum::<usize>()
                ))
            );
            Box::new(ReplayGen {
                queues,
                step: 0,
                pos: 0,
                tok_pos: 0,
                source: path.to_string(),
            })
        }
        None => match provider.model {
            Some(model) => {
                let client = reqwest::blocking::Client::builder()
                    .timeout(std::time::Duration::from_secs(600))
                    .build()
                    .unwrap_or_else(|e| {
                        eprintln!(
                            "{} agentir awir run: HTTP client init failed: {e}",
                            theme::err_tag("E_PROVIDER")
                        );
                        std::process::exit(2);
                    });
                let api_key = std::env::var(provider.api_key_env)
                    .ok()
                    .filter(|k| !k.is_empty());
                if api_key.is_none() && !provider.api_key_env.is_empty() {
                    eprintln!(
                        "{} ${} unset; sending request without auth (ok for local servers)",
                        theme::d_note(),
                        provider.api_key_env
                    );
                }
                eprintln!(
                    "{}",
                    theme::d_dim(&format!(
                        "model mode — {model} @ {} (response_format={}), output mask-verified",
                        provider.endpoint, provider.response_format
                    ))
                );
                Box::new(HttpGen {
                    client,
                    url: format!(
                        "{}/chat/completions",
                        provider.endpoint.trim_end_matches('/')
                    ),
                    model: model.to_string(),
                    api_key,
                    vocab,
                    response_format: provider.response_format.to_string(),
                    max_tokens,
                    ids: std::collections::VecDeque::new(),
                })
            }
            None => Box::new(FirstAllowedGen { vocab }),
        },
    };
    let mut ex = agentir_core::Executor::new(&doc, vocab, generator, Box::new(EchoTools))
        .with_max_step_tokens(max_tokens);

    match ex.run() {
        Ok(res) => {
            if let Some(EvidenceOpts {
                out: out_path,
                run_id,
            }) = evidence
            {
                let recorded_at = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let record = res.evidence(&doc, run_id, Some(&recorded_at.to_string()));
                match write_evidence(&src, record, out_path) {
                    Ok(n) => eprintln!(
                        "{}",
                        theme::d_act(&format!(
                            "evidence → {out_path} ({n} execution record(s) appended)"
                        ))
                    ),
                    Err(e) => {
                        eprintln!(
                            "{} agentir awir run: run completed but evidence write failed: {e} \
                             — recover by re-running with a writable --evidence-out path",
                            theme::err_tag("E_INPUT")
                        );
                        std::process::exit(2);
                    }
                }
            }
            if json_out {
                let trace: Vec<serde_json::Value> = res
                    .trace
                    .iter()
                    .map(|t| {
                        serde_json::json!({
                            "node": t.node, "kind": t.kind,
                            "tokens": t.token_ids.len(), "output": t.output,
                            "tool": t.tool, "kv_prefix": t.kv_prefix,
                            "prefix_reused": t.prefix_reused,
                        })
                    })
                    .collect();
                println!(
                    "{}",
                    serde_json::json!({
                        "workflow_id": doc.workflow_id,
                        "output": res.output,
                        "executed": res.executed,
                        "trace": trace,
                    })
                );
            } else {
                println!("agentir awir run: {}", doc.workflow_id);
                for t in &res.trace {
                    let tool = t
                        .tool
                        .as_deref()
                        .map(|s| format!(" tool={s}"))
                        .unwrap_or_default();
                    let prefix = t
                        .kv_prefix
                        .as_deref()
                        .map(|p| {
                            format!(
                                " prefix={p}({})",
                                if t.prefix_reused { "hit" } else { "miss" }
                            )
                        })
                        .unwrap_or_default();
                    println!(
                        "  {:<12} {:<10} tokens={:<4} out={}{}{}",
                        t.node,
                        t.kind,
                        t.token_ids.len(),
                        if t.output.len() > 60 {
                            format!("{}…", &t.output[..60])
                        } else {
                            t.output.clone()
                        },
                        tool,
                        prefix
                    );
                }
                println!("  output: {}", res.output);
            }
        }
        Err(e) => {
            if let Some(EvidenceOpts {
                out: out_path,
                run_id,
            }) = evidence
            {
                // A conformance trail that only records successes is
                // self-serving — failed/violated runs get records too.
                let recorded_at = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let record = ex.failure_evidence(&doc, &e, run_id, Some(&recorded_at.to_string()));
                match write_evidence(&src, record, out_path) {
                    Ok(n) => eprintln!(
                        "{}",
                        theme::d_act(&format!(
                            "evidence → {out_path} ({n} execution record(s) appended)"
                        ))
                    ),
                    Err(we) => {
                        eprintln!(
                            "{} agentir awir run: run failed (error follows) and evidence write failed: {we} \
                             — recover by re-running with a writable --evidence-out path",
                            theme::err_tag("E_INPUT")
                        );
                        std::process::exit(2);
                    }
                }
            }
            eprintln!("{} agentir awir run: {e}", theme::err_tag("E_EXEC"));
            std::process::exit(1);
        }
    }
}

/// Append an `agentir-exec` record to `meta.executions` of the source
/// document and write the merged copy — JSON-level merge so prior
/// records and unmodeled meta fields survive verbatim. Returns the
/// total record count after appending.
fn write_evidence(src: &str, record: serde_json::Value, out_path: &str) -> Result<usize, String> {
    let mut v: serde_json::Value =
        serde_json::from_str(src).map_err(|e| format!("source doc not JSON: {e}"))?;
    let meta = v
        .as_object_mut()
        .ok_or("source doc is not a JSON object")?
        .entry("meta")
        .or_insert_with(|| serde_json::json!({}));
    let execs = meta
        .as_object_mut()
        .ok_or("`meta` is not an object")?
        .entry("executions")
        .or_insert_with(|| serde_json::json!([]));
    let arr = execs
        .as_array_mut()
        .ok_or("`meta.executions` exists but is not an array")?;
    arr.push(record);
    let n = arr.len();
    let out = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
    std::fs::write(out_path, out).map_err(|e| format!("write {out_path}: {e}"))?;
    Ok(n)
}

/// `agentir awir compact FILE --keep N --out OUT` — fold all but the
/// newest N `meta.executions` records into a lineage-preserving
/// tombstone (see `agentir_core::awir::compact_executions`). JSON-level
/// merge: every other field survives verbatim.
fn awir_compact(file: &str, keep: usize, out_path: &str) {
    let src = std::fs::read_to_string(file).unwrap_or_else(|e| {
        eprintln!(
            "{} agentir awir compact: cannot read {file}: {e}",
            theme::err_tag("E_INPUT")
        );
        std::process::exit(2);
    });
    let mut v: serde_json::Value = serde_json::from_str(&src).unwrap_or_else(|e| {
        eprintln!(
            "{} agentir awir compact: source doc not JSON: {e}",
            theme::err_tag("E_INPUT")
        );
        std::process::exit(2);
    });
    let folded = agentir_core::awir::compact_executions(&mut v, keep);
    if folded == 0 {
        println!("agentir awir compact: {file} already within --keep {keep} — nothing folded");
    } else {
        let out = serde_json::to_string_pretty(&v).unwrap_or_else(|e| {
            eprintln!(
                "{} agentir awir compact: serialize: {e}",
                theme::err_tag("E_INTERNAL")
            );
            std::process::exit(2);
        });
        std::fs::write(out_path, out).unwrap_or_else(|e| {
            eprintln!(
                "{} agentir awir compact: write {out_path}: {e}",
                theme::err_tag("E_INPUT")
            );
            std::process::exit(2);
        });
        println!(
            "{}",
            theme::act(&format!(
                "compact → {out_path} (folded {folded} record(s) into a tombstone, kept {keep})"
            ))
        );
    }
}

/// `agentir awir export-evidence FILE --out trail.jsonl` — dump
/// `meta.executions` to JSONL for external audit stores. Each line is
/// the record verbatim plus `workflow_id` + `doc_fingerprint` (so the
/// store can key the trail to the exact doc that produced it); a
/// tombstone (`agentir-exec-compaction/0.1`) exports like any other
/// entry — compacted history stays visible.
fn awir_export_evidence(file: &str, out_path: &str) {
    let src = std::fs::read_to_string(file).unwrap_or_else(|e| {
        eprintln!(
            "{} agentir awir export-evidence: cannot read {file}: {e}",
            theme::err_tag("E_INPUT")
        );
        std::process::exit(2);
    });
    let v: serde_json::Value = serde_json::from_str(&src).unwrap_or_else(|e| {
        eprintln!(
            "{} agentir awir export-evidence: source doc not JSON: {e}",
            theme::err_tag("E_INPUT")
        );
        std::process::exit(2);
    });
    let doc = agentir_core::parse_awir(&src).unwrap_or_else(|e| {
        eprintln!(
            "{} agentir awir export-evidence: {e}",
            theme::err_tag("E_INPUT")
        );
        std::process::exit(2);
    });
    let execs = v
        .pointer("/meta/executions")
        .and_then(|e| e.as_array())
        .cloned()
        .unwrap_or_default();
    if execs.is_empty() {
        eprintln!(
            "{} agentir awir export-evidence: {file} has no meta.executions records",
            theme::err_tag("E_INPUT")
        );
        std::process::exit(2);
    }
    let fingerprint = agentir_core::awir::doc_fingerprint(&doc);
    let mut lines = String::new();
    for rec in &execs {
        let mut r = rec.clone();
        if let Some(o) = r.as_object_mut() {
            o.insert("workflow_id".into(), serde_json::json!(doc.workflow_id));
            o.insert("doc_fingerprint".into(), serde_json::json!(fingerprint));
        }
        lines.push_str(&serde_json::to_string(&r).unwrap_or_default());
        lines.push('\n');
    }
    std::fs::write(out_path, lines).unwrap_or_else(|e| {
        eprintln!(
            "{} agentir awir export-evidence: write {out_path}: {e}",
            theme::err_tag("E_INPUT")
        );
        std::process::exit(2);
    });
    println!(
        "{}",
        theme::act(&format!(
            "export → {out_path} ({} evidence record(s))",
            execs.len()
        ))
    );
}

/// A (name, schema) pair extracted from an external tool spec.
struct ImportedTool {
    name: String,
    schema: serde_json::Value,
}

/// Extract (name, parameters) pairs from OpenAI tool formats:
/// `{"tools":[…]}`, `[{"type":"function","function":{…}}]`,
/// `{"type":"function","function":{…}}`, or a bare
/// `{"name":…,"parameters":{…}}` function object.
fn parse_openai_tools(v: &serde_json::Value) -> Result<Vec<ImportedTool>, String> {
    fn one(tool: &serde_json::Value) -> Result<ImportedTool, String> {
        // unwrap {"type":"function","function":{…}}
        let f = tool.get("function").unwrap_or(tool);
        let name = f
            .get("name")
            .and_then(|n| n.as_str())
            .ok_or_else(|| "tool entry has no function.name".to_string())?;
        let params = f
            .get("parameters")
            .cloned()
            .unwrap_or_else(|| serde_json::json!({"type": "object", "properties": {}}));
        Ok(ImportedTool {
            name: name.to_string(),
            schema: params,
        })
    }
    if let Some(tools) = v.get("tools").and_then(|t| t.as_array()) {
        tools.iter().map(one).collect()
    } else if let Some(arr) = v.as_array() {
        arr.iter().map(one).collect()
    } else {
        one(v).map(|t| vec![t])
    }
}

/// Compile a schema into the .air JSON envelope, optionally binding a
/// vocab + mask table. Mirrors `agentir compile` without file output.
fn compile_air(
    schema: &serde_json::Value,
    vocab: Option<&agentir_core::HfVocab>,
    mask_table_budget: usize,
) -> Result<serde_json::Value, String> {
    let src = serde_json::to_string(schema).map_err(|e| e.to_string())?;
    let artifact = match (vocab, mask_table_budget) {
        (Some(v), b) if b > 0 => agentir_core::Artifact::compile_with_table(&src, v, b)
            .map(|(a, _)| a)
            .map_err(|e| e.to_string())?,
        (Some(v), _) => {
            agentir_core::Artifact::compile_for_vocab(&src, v).map_err(|e| e.to_string())?
        }
        (None, _) => agentir_core::Artifact::compile(&src).map_err(|e| e.to_string())?,
    };
    let bytes = artifact.to_bytes().map_err(|e| e.to_string())?;
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}

fn artifact_id(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    format!("args-{clean}")
}

#[allow(clippy::too_many_arguments)]
fn awir_import(
    file: &str,
    from: &str,
    name: Option<&str>,
    prompt: &str,
    tool: Option<&str>,
    tokenizer: Option<&str>,
    mask_table_budget: usize,
    out_path: &str,
) {
    let src = std::fs::read_to_string(file).unwrap_or_else(|e| {
        eprintln!(
            "{} agentir awir import: cannot read {file}: {e}",
            theme::err_tag("E_INPUT")
        );
        std::process::exit(2);
    });
    let input: serde_json::Value = serde_json::from_str(&src).unwrap_or_else(|e| {
        eprintln!(
            "{} agentir awir import: input is not JSON: {e}",
            theme::err_tag("E_INPUT")
        );
        std::process::exit(2);
    });
    if mask_table_budget > 0 && tokenizer.is_none() {
        eprintln!(
            "{} agentir awir import: --mask-table-budget requires --tokenizer",
            theme::err_tag("E_INPUT")
        );
        std::process::exit(2);
    }

    // Format detection: `tools`/`function` keys ⇒ openai; a
    // `nodes`+`edges` graph dump ⇒ langgraph; else bare json-schema.
    let detected = if input.get("tools").is_some()
        || input.get("function").is_some()
        || input
            .as_array()
            .map(|a| {
                a.iter()
                    .all(|t| t.get("function").is_some() || t.get("name").is_some())
            })
            .unwrap_or(false)
    {
        "openai-tools"
    } else if input.get("nodes").is_some() && input.get("edges").is_some() {
        "langgraph"
    } else {
        "json-schema"
    };
    let format = if from == "auto" { detected } else { from };

    let vocab = tokenizer.map(|p| {
        agentir_core::HfVocab::from_file(p).unwrap_or_else(|e| {
            eprintln!(
                "{} agentir awir import: tokenizer load failed: {e}",
                theme::err_tag("E_INPUT")
            );
            std::process::exit(2);
        })
    });

    // Plan the document: (artifact_id, schema) pairs + node/edge JSON.
    let plan = match format {
        "langgraph" => langgraph_plan(&input, prompt),
        "openai-tools" | "json-schema" => sequential_plan(&input, format, prompt, tool),
        other => Err(format!(
            "unknown --from {other} (auto|json-schema|openai-tools|langgraph)"
        )),
    }
    .unwrap_or_else(|e| {
        eprintln!("{} agentir awir import: {e}", theme::err_tag("E_SCHEMA"));
        std::process::exit(2);
    });
    let ImportPlan {
        artifacts,
        nodes,
        edges,
        workflow_id_hint,
        meta_extra,
    } = plan;

    // Compile every schema into a hashed .air artifact.
    let mut artifact_json = Vec::new();
    for (aid, schema) in &artifacts {
        let air = compile_air(schema, vocab.as_ref(), mask_table_budget).unwrap_or_else(|e| {
            eprintln!(
                "{} agentir awir import: schema compile failed for {aid}: {e}",
                theme::err_tag("E_SCHEMA")
            );
            std::process::exit(2);
        });
        artifact_json.push(serde_json::json!({
            "id": aid,
            "sha256": agentir_core::awir::hash_artifact(&air),
            "artifact": air,
            "source_schema": schema,
        }));
    }

    let workflow_id = name.map(str::to_string).unwrap_or_else(|| {
        workflow_id_hint.unwrap_or_else(|| {
            std::path::Path::new(file)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "imported".into())
        })
    });

    let mut meta = serde_json::json!({
        "purpose": "imported workflow",
        "provenance": format!("imported by `agentir awir import` from {format} ({file})"),
        "imported_from": file,
    });
    if let (Some(m), Some(x)) = (meta.as_object_mut(), meta_extra.as_object()) {
        for (k, v) in x {
            m.insert(k.clone(), v.clone());
        }
    }

    let doc = serde_json::json!({
        "awir_version": "0.1",
        "workflow_id": workflow_id,
        "version": "0.1.0",
        "source_framework": format,
        "meta": meta,
        "schema_artifacts": artifact_json,
        "nodes": nodes,
        "edges": edges,
    });
    let text = serde_json::to_string_pretty(&doc).unwrap_or_default();

    // Self-check: the emitted document must parse + validate.
    if let Err(e) = agentir_core::parse_awir(&text) {
        eprintln!(
            "{} agentir awir import: internal error — emitted doc fails validation: {e}",
            theme::err_tag("E_INTERNAL")
        );
        std::process::exit(1);
    }
    std::fs::write(out_path, format!("{text}\n")).unwrap_or_else(|e| {
        eprintln!(
            "{} agentir awir import: write {out_path}: {e}",
            theme::err_tag("E_INPUT")
        );
        std::process::exit(2);
    });
    println!(
        "{}",
        theme::act(&format!(
            "imported {format} → {out_path} (workflow_id={workflow_id}, {} artifact(s), {} nodes)",
            artifacts.len(),
            nodes_len(&doc),
        ))
    );
}

/// An import plan: artifacts to compile + the doc's graph.
struct ImportPlan {
    /// (artifact_id, schema_json) — one per llm_step
    artifacts: Vec<(String, serde_json::Value)>,
    nodes: Vec<serde_json::Value>,
    edges: Vec<serde_json::Value>,
    workflow_id_hint: Option<String>,
    /// Extra meta keys (e.g. preserved raw conditional edges)
    meta_extra: serde_json::Value,
}

/// json-schema + openai-tools plans: each import → llm_step →
/// (optional) tool_call, chained sequentially into terminate.
fn sequential_plan(
    input: &serde_json::Value,
    format: &str,
    prompt: &str,
    tool: Option<&str>,
) -> Result<ImportPlan, String> {
    // (artifact_id, tool_name, schema)
    let imports: Vec<(String, Option<String>, serde_json::Value)> = match format {
        "openai-tools" => match parse_openai_tools(input) {
            Ok(tools) if !tools.is_empty() => tools
                .into_iter()
                .map(|t| (artifact_id(&t.name), Some(t.name), t.schema))
                .collect(),
            Ok(_) => return Err("no tools found in input".into()),
            Err(e) => return Err(e),
        },
        "json-schema" => {
            let tname = tool.map(str::to_string);
            let aid = tname
                .as_deref()
                .map(artifact_id)
                .unwrap_or_else(|| "args".into());
            vec![(aid, tname, input.clone())]
        }
        other => return Err(format!("unknown format {other}")),
    };

    let mut artifacts = Vec::new();
    let mut nodes = Vec::new();
    let mut edges = Vec::new();
    let single = imports.len() == 1 && format == "json-schema";
    let mut prev: Option<String> = None;
    for (i, (aid, tname, schema)) in imports.iter().enumerate() {
        artifacts.push((aid.clone(), schema.clone()));
        let gen_id = if single {
            "gen".into()
        } else {
            format!("gen-{i}")
        };
        nodes.push(serde_json::json!({
            "id": gen_id, "type": "llm_step",
            "prompt": prompt, "schema_artifact": aid,
        }));
        if let Some(p) = prev.take() {
            edges.push(serde_json::json!({"from": p, "to": gen_id}));
        }
        let mut last = gen_id.clone();
        if let Some(t) = tname {
            let call_id = if single {
                "call".into()
            } else {
                format!("call-{i}")
            };
            nodes.push(serde_json::json!({
                "id": call_id, "type": "tool_call",
                "tool": t, "input_from": gen_id,
            }));
            edges.push(serde_json::json!({"from": gen_id, "to": call_id}));
            last = call_id;
        }
        prev = Some(last);
    }
    let last = prev.unwrap_or_default();
    nodes.push(serde_json::json!({
        "id": "done", "type": "terminate", "output_from": last,
    }));
    edges.push(serde_json::json!({"from": last, "to": "done"}));

    let hint = if format == "openai-tools" {
        imports
            .first()
            .and_then(|(_, t, _)| t.clone())
            .map(|first| {
                if imports.len() == 1 {
                    first
                } else {
                    format!("{first}-et-al")
                }
            })
    } else {
        None
    };
    Ok(ImportPlan {
        artifacts,
        nodes,
        edges,
        workflow_id_hint: hint,
        meta_extra: if format == "openai-tools" {
            serde_json::json!({"imports": {"openai_tools_raw": input}})
        } else {
            serde_json::json!({})
        },
    })
}

/// langgraph `get_graph().to_json()` plan. The dump carries structure
/// only — llm/tool classification comes from an optional top-level
/// `schemas` object ({node_id: <json-schema>}); nodes without a schema
/// import as tool_calls. Conditional edges group into synthetic
/// `branch-<src>` nodes (router conditions carry no evaluable cases,
/// so the executor still rejects them — honest non-execution, never
/// silent loss); the raw conditional edge
/// list is preserved verbatim in meta.imports.langgraph_conditional_edges.
fn langgraph_plan(input: &serde_json::Value, prompt: &str) -> Result<ImportPlan, String> {
    const START: &str = "__start__";
    const END: &str = "__end__";

    let nodes_in = input
        .get("nodes")
        .and_then(|n| n.as_array())
        .ok_or("langgraph import: missing `nodes` array (expected get_graph().to_json())")?;
    let edges_in = input
        .get("edges")
        .and_then(|e| e.as_array())
        .ok_or("langgraph import: missing `edges` array")?;
    let schemas = input
        .get("schemas")
        .and_then(|s| s.as_object())
        .cloned()
        .unwrap_or_default();

    // Provenance: node `data` objects and plain-edge extras are kept so
    // `awir export --to langgraph` can restore them verbatim.
    let mut node_data: serde_json::Map<String, serde_json::Value> = serde_json::Map::new();
    for n in nodes_in {
        if let (Some(id), Some(d)) = (n.get("id").and_then(|i| i.as_str()), n.get("data")) {
            node_data.insert(id.to_string(), d.clone());
        }
    }

    // Map a langgraph id to an AW-IR node id.
    let aw_id = |id: &str| -> Option<String> {
        match id {
            s if s == START => None,
            s if s == END => Some("done".into()),
            s => Some(s.to_string()),
        }
    };

    // Node names from to_json: {"id", "data":{"name"}?}.
    let mut artifacts = Vec::new();
    let mut nodes = Vec::new();
    let mut regular_ids: Vec<String> = Vec::new();
    for n in nodes_in {
        let id = n.get("id").and_then(|i| i.as_str()).unwrap_or_default();
        if id.is_empty() || id == START || id == END {
            continue;
        }
        regular_ids.push(id.to_string());
        if let Some(schema) = schemas.get(id) {
            let aid = artifact_id(id);
            artifacts.push((aid.clone(), schema.clone()));
            nodes.push(serde_json::json!({
                "id": id, "type": "llm_step",
                "prompt": prompt, "schema_artifact": aid,
            }));
        } else {
            let tname = n
                .pointer("/data/name")
                .and_then(|x| x.as_str())
                .unwrap_or(id)
                .to_string();
            nodes.push(serde_json::json!({
                "id": id, "type": "tool_call", "tool": tname,
            }));
        }
    }
    if regular_ids.is_empty() {
        return Err("langgraph import: graph has no user nodes".into());
    }

    // Split edges into unconditional and conditional (grouped by source).
    let mut plain: Vec<(String, String)> = Vec::new();
    let mut plain_edge_extra: Vec<serde_json::Value> = Vec::new();
    let mut cond: std::collections::BTreeMap<String, Vec<serde_json::Value>> =
        std::collections::BTreeMap::new();
    for e in edges_in {
        let src = e.get("source").and_then(|s| s.as_str()).unwrap_or_default();
        let dst = e.get("target").and_then(|s| s.as_str()).unwrap_or_default();
        if src == START || src.is_empty() || dst.is_empty() {
            continue; // entry edges are implicit
        }
        if e.get("conditional")
            .and_then(|c| c.as_bool())
            .unwrap_or(false)
        {
            cond.entry(src.to_string()).or_default().push(e.clone());
        } else {
            let extra: serde_json::Map<String, serde_json::Value> = e
                .as_object()
                .map(|o| {
                    o.iter()
                        .filter(|(k, _)| k.as_str() != "source" && k.as_str() != "target")
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect()
                })
                .unwrap_or_default();
            if !extra.is_empty() {
                plain_edge_extra
                    .push(serde_json::json!({"source": src, "target": dst, "extra": extra}));
            }
            plain.push((src.to_string(), dst.to_string()));
        }
    }

    // Unconditional edges → control edges (__end__ → done).
    let mut edges = Vec::new();
    for (src, dst) in &plain {
        let (f, t) = (aw_id(src), aw_id(dst));
        if let (Some(f), Some(t)) = (f, t) {
            edges.push(serde_json::json!({"from": f, "to": t}));
        }
    }

    // Conditional edge groups → synthetic branch nodes.
    let mut cond_meta: Vec<serde_json::Value> = Vec::new();
    for (src, group) in &cond {
        let Some(src_aw) = aw_id(src) else { continue };
        let bid = format!("branch-{src_aw}");
        nodes.push(serde_json::json!({
            "id": bid, "type": "branch",
            "condition": format!("router:{src_aw}"),
        }));
        edges.push(serde_json::json!({"from": src_aw, "to": bid}));
        for e in group {
            let dst = e.get("target").and_then(|s| s.as_str()).unwrap_or_default();
            if let Some(t) = aw_id(dst) {
                edges.push(serde_json::json!({"from": bid, "to": t}));
            }
        }
        cond_meta.extend(group.iter().cloned());
    }
    // A conditional source with NO plain edges keeps control reachability
    // only via the branch — fine; a source with both keeps both paths.

    // Terminate: done, output_from the sole plain-edge __end__ predecessor.
    let end_preds: Vec<&String> = plain
        .iter()
        .filter(|(_, d)| d == END)
        .map(|(s, _)| s)
        .collect();
    let output_from = if end_preds.len() == 1 {
        aw_id(end_preds[0])
    } else {
        None
    };
    nodes.push(match output_from {
        Some(of) => serde_json::json!({"id": "done", "type": "terminate", "output_from": of}),
        None => serde_json::json!({"id": "done", "type": "terminate"}),
    });

    // tool_call input_from: sole plain (non-branch) predecessor, if unique.
    let mut preds: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    let mut pred_of: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
    for (src, dst) in &plain {
        if dst == END {
            continue;
        }
        *preds.entry(dst.clone()).or_default() += 1;
        pred_of.insert(dst.clone(), src.clone());
    }
    for n in nodes.iter_mut() {
        if n.get("type").and_then(|t| t.as_str()) != Some("tool_call") {
            continue;
        }
        let id = n
            .get("id")
            .and_then(|i| i.as_str())
            .unwrap_or_default()
            .to_string();
        if preds.get(&id) == Some(&1) {
            if let Some(p) = pred_of.get(&id) {
                n.as_object_mut()
                    .map(|o| o.insert("input_from".into(), serde_json::json!(p)));
            }
        }
    }

    Ok(ImportPlan {
        artifacts,
        nodes,
        edges,
        workflow_id_hint: regular_ids.first().map(|f| {
            if regular_ids.len() == 1 {
                f.clone()
            } else {
                format!("{f}-et-al")
            }
        }),
        meta_extra: serde_json::json!({
            "imports": {
                "langgraph_conditional_edges": cond_meta,
                "langgraph_node_data": node_data,
                "langgraph_edge_extra": plain_edge_extra,
                "langgraph_notes": "conditional edges became branch nodes (parse-only in v0); node prompts/tool impls are not serialized by get_graph().to_json()",
            }
        }),
    })
}

/// `awir export` — regenerate a framework spec from a .awir doc.
/// Structure is rebuilt from nodes/edges/artifacts; fields the dialect
/// can't represent (function descriptions, node `data` objects, edge
/// extras) are restored from the `meta.imports` provenance the importer
/// records. Missing provenance fails loudly — export never guesses.
fn awir_export(file: &str, to: &str, out_path: &str) {
    let src = std::fs::read_to_string(file).unwrap_or_else(|e| {
        eprintln!(
            "{} agentir awir export: cannot read {file}: {e}",
            theme::err_tag("E_INPUT")
        );
        std::process::exit(2);
    });
    // Only export docs that validate.
    if let Err(e) = agentir_core::parse_awir(&src) {
        eprintln!(
            "{} agentir awir export: doc fails validation: {e}",
            theme::err_tag("E_SCHEMA")
        );
        std::process::exit(1);
    }
    let doc: serde_json::Value = serde_json::from_str(&src).unwrap_or_else(|e| {
        eprintln!(
            "{} agentir awir export: doc is not JSON: {e}",
            theme::err_tag("E_INPUT")
        );
        std::process::exit(2);
    });
    let spec = match to {
        "openai-tools" => export_openai_tools(&doc),
        "langgraph" => export_langgraph(&doc),
        "json-schema" => export_json_schema(&doc),
        _ => unreachable!("clap restricts --to"),
    }
    .unwrap_or_else(|e| {
        eprintln!("{} agentir awir export: {e}", theme::err_tag("E_SCHEMA"));
        std::process::exit(1);
    });
    let text = serde_json::to_string_pretty(&spec).unwrap_or_default();
    std::fs::write(out_path, format!("{text}\n")).unwrap_or_else(|e| {
        eprintln!(
            "{} agentir awir export: write {out_path}: {e}",
            theme::err_tag("E_INPUT")
        );
        std::process::exit(2);
    });
    println!("agentir awir export: → {to} spec at {out_path}");
}

/// artifact id → source_schema, for docs written by `awir import`.
fn source_schemas(doc: &serde_json::Value) -> serde_json::Map<String, serde_json::Value> {
    let mut m = serde_json::Map::new();
    if let Some(arts) = doc.get("schema_artifacts").and_then(|a| a.as_array()) {
        for a in arts {
            if let (Some(id), Some(schema)) =
                (a.get("id").and_then(|i| i.as_str()), a.get("source_schema"))
            {
                m.insert(id.to_string(), schema.clone());
            }
        }
    }
    m
}

fn nodes_of<'a>(doc: &'a serde_json::Value, ty: &str) -> Vec<&'a serde_json::Value> {
    doc.get("nodes")
        .and_then(|n| n.as_array())
        .map(|ns| {
            ns.iter()
                .filter(|n| n.get("type").and_then(|t| t.as_str()) == Some(ty))
                .collect()
        })
        .unwrap_or_default()
}

fn export_json_schema(doc: &serde_json::Value) -> Result<serde_json::Value, String> {
    let arts = doc
        .get("schema_artifacts")
        .and_then(|a| a.as_array())
        .ok_or("doc has no schema_artifacts")?;
    if arts.len() != 1 {
        return Err(format!(
            "json-schema export needs exactly 1 artifact, doc has {}",
            arts.len()
        ));
    }
    arts[0]
        .get("source_schema")
        .cloned()
        .ok_or_else(|| "artifact has no source_schema (doc predates provenance recording)".into())
}

fn export_openai_tools(doc: &serde_json::Value) -> Result<serde_json::Value, String> {
    let schemas = source_schemas(doc);
    let raw = doc
        .pointer("/meta/imports/openai_tools_raw")
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    // Index raw function entries by name for extra-field restoration.
    let mut raw_fn: serde_json::Map<String, serde_json::Value> = serde_json::Map::new();
    let tools_raw: Vec<&serde_json::Value> = match &raw {
        serde_json::Value::Object(o) => o
            .get("tools")
            .and_then(|t| t.as_array())
            .map(|a| a.iter().collect())
            .unwrap_or_default(),
        serde_json::Value::Array(a) => a.iter().collect(),
        _ => Vec::new(),
    };
    for t in tools_raw {
        let f = t.get("function").unwrap_or(t);
        if let Some(n) = f.get("name").and_then(|n| n.as_str()) {
            raw_fn.insert(n.to_string(), f.clone());
        }
    }

    let calls = nodes_of(doc, "tool_call");
    if calls.is_empty() {
        return Err("doc has no tool_call nodes".into());
    }
    let steps: serde_json::Map<String, serde_json::Value> = nodes_of(doc, "llm_step")
        .iter()
        .filter_map(|n| {
            n.get("id")
                .and_then(|i| i.as_str())
                .map(|i| (i.to_string(), (*n).clone()))
        })
        .collect();

    let mut tools = Vec::new();
    for c in calls {
        let name = c
            .get("tool")
            .and_then(|t| t.as_str())
            .ok_or("tool_call node missing `tool`")?;
        // parameters: the llm_step this call takes input_from → its
        // artifact's source_schema; fall back to args-<name>.
        let step_aid = c
            .get("input_from")
            .and_then(|i| i.as_str())
            .and_then(|sid| steps.get(sid))
            .and_then(|st| st.get("schema_artifact"))
            .and_then(|a| a.as_str());
        let parameters = step_aid
            .and_then(|aid| schemas.get(aid))
            .or_else(|| schemas.get(&format!("args-{name}")))
            .cloned()
            .ok_or_else(|| format!("no schema provenance for tool `{name}`"))?;
        // Extra fields (description, strict, …) restored from raw spec.
        let mut func = serde_json::Map::new();
        if let Some(rf) = raw_fn.get(name).and_then(|r| r.as_object()) {
            for (k, v) in rf {
                if k != "name" && k != "parameters" {
                    func.insert(k.clone(), v.clone());
                }
            }
        }
        func.insert("name".into(), serde_json::json!(name));
        func.insert("parameters".into(), parameters);
        tools.push(serde_json::json!({"type": "function", "function": func}));
    }
    Ok(serde_json::json!({"tools": tools}))
}

fn export_langgraph(doc: &serde_json::Value) -> Result<serde_json::Value, String> {
    const START: &str = "__start__";
    const END: &str = "__end__";
    let node_data = doc
        .pointer("/meta/imports/langgraph_node_data")
        .and_then(|m| m.as_object())
        .cloned()
        .unwrap_or_default();
    let cond_edges = doc
        .pointer("/meta/imports/langgraph_conditional_edges")
        .and_then(|e| e.as_array())
        .cloned()
        .unwrap_or_default();
    let edge_extra = doc
        .pointer("/meta/imports/langgraph_edge_extra")
        .and_then(|e| e.as_array())
        .cloned()
        .unwrap_or_default();

    let all = doc
        .get("nodes")
        .and_then(|n| n.as_array())
        .cloned()
        .unwrap_or_default();
    let regular: Vec<&serde_json::Value> = all
        .iter()
        .filter(|n| {
            let id = n.get("id").and_then(|i| i.as_str()).unwrap_or_default();
            n.get("type").and_then(|t| t.as_str()) != Some("terminate")
                && !id.starts_with("branch-")
        })
        .collect();
    if regular.is_empty() {
        return Err("doc has no exportable nodes".into());
    }
    // A hand-authored branch (not from a langgraph import) can't be
    // re-expressed — conditional structure lives only in provenance.
    let stray_branch = all.iter().any(|n| {
        n.get("type").and_then(|t| t.as_str()) == Some("branch")
            && !n
                .get("id")
                .and_then(|i| i.as_str())
                .map(|i| i.starts_with("branch-"))
                .unwrap_or(false)
    });
    if stray_branch {
        return Err("doc has a branch node with no langgraph provenance".into());
    }

    let mut nodes_out = Vec::new();
    nodes_out.push(match node_data.get(START) {
        Some(d) => serde_json::json!({"id": START, "type": "runnable", "data": d}),
        None => serde_json::json!({"id": START}),
    });
    for n in &regular {
        let id = n.get("id").and_then(|i| i.as_str()).unwrap_or_default();
        let data = node_data
            .get(id)
            .cloned()
            .unwrap_or_else(|| serde_json::json!({"name": id}));
        nodes_out.push(serde_json::json!({"id": id, "type": "runnable", "data": data}));
    }
    nodes_out.push(match node_data.get(END) {
        Some(d) => serde_json::json!({"id": END, "type": "runnable", "data": d}),
        None => serde_json::json!({"id": END}),
    });

    // Entry: the unique regular node with no incoming control edges.
    let mut incoming: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    if let Some(es) = doc.get("edges").and_then(|e| e.as_array()) {
        for e in es {
            if let Some(t) = e.get("to").and_then(|t| t.as_str()) {
                incoming.insert(t.to_string());
            }
        }
    }
    let entries: Vec<String> = regular
        .iter()
        .filter_map(|n| n.get("id").and_then(|i| i.as_str()))
        .filter(|id| !incoming.contains(*id))
        .map(str::to_string)
        .collect();
    if entries.len() != 1 {
        return Err(format!(
            "cannot determine a unique entry node (candidates: {})",
            entries.join(", ")
        ));
    }

    let mut edges_out = vec![serde_json::json!({"source": START, "target": entries[0]})];
    // Plain edges: control edges between regular nodes; →done maps to __end__.
    let mut edge_index: serde_json::Map<String, serde_json::Value> = serde_json::Map::new();
    for x in &edge_extra {
        if let (Some(s0), Some(t0)) = (
            x.get("source").and_then(|s| s.as_str()),
            x.get("target").and_then(|t| t.as_str()),
        ) {
            edge_index.insert(
                format!("{s0}->{t0}"),
                x.get("extra").cloned().unwrap_or_default(),
            );
        }
    }
    if let Some(es) = doc.get("edges").and_then(|e| e.as_array()) {
        for e in es {
            let f = e.get("from").and_then(|f| f.as_str()).unwrap_or_default();
            let t = e.get("to").and_then(|t| t.as_str()).unwrap_or_default();
            if f.starts_with("branch-") || t.starts_with("branch-") {
                continue; // conditional edges come from provenance
            }
            let src = f.to_string();
            let dst = if t == "done" {
                END.to_string()
            } else {
                t.to_string()
            };
            let mut obj = serde_json::Map::new();
            obj.insert("source".into(), serde_json::json!(src));
            obj.insert("target".into(), serde_json::json!(dst));
            if let Some(ex) = edge_index
                .get(&format!("{src}->{dst}"))
                .and_then(|x| x.as_object())
            {
                for (k, v) in ex {
                    obj.insert(k.clone(), v.clone());
                }
            }
            edges_out.push(serde_json::Value::Object(obj));
        }
    }
    edges_out.extend(cond_edges.iter().cloned());

    // schemas sidecar: llm_step id → source_schema.
    let schemas = source_schemas(doc);
    let mut sidecar = serde_json::Map::new();
    for n in nodes_of(doc, "llm_step") {
        let id = n.get("id").and_then(|i| i.as_str()).unwrap_or_default();
        if let Some(schema) = n
            .get("schema_artifact")
            .and_then(|a| a.as_str())
            .and_then(|aid| schemas.get(aid))
        {
            sidecar.insert(id.to_string(), schema.clone());
        }
    }
    let mut out = serde_json::json!({"nodes": nodes_out, "edges": edges_out});
    if !sidecar.is_empty() {
        out.as_object_mut()
            .map(|o| o.insert("schemas".into(), serde_json::Value::Object(sidecar)));
    }
    Ok(out)
}

fn nodes_len(doc: &serde_json::Value) -> usize {
    doc.pointer("/nodes")
        .and_then(|n| n.as_array())
        .map_or(0, |a| a.len())
}

#[cfg(test)]
mod tests {
    use super::{sanitized_endpoint, write_evidence};

    #[test]
    fn endpoint_strips_userinfo_credentials() {
        assert_eq!(
            sanitized_endpoint("https://user:s3cret@api.example.com/chat/completions"),
            "https://api.example.com/"
        );
    }

    #[test]
    fn endpoint_clean_url_verbatim() {
        assert_eq!(
            sanitized_endpoint("https://api.example.com/chat/completions"),
            "https://api.example.com"
        );
    }

    #[test]
    fn endpoint_password_only_is_stripped() {
        assert_eq!(
            sanitized_endpoint("https://:token@host.test/chat/completions"),
            "https://host.test/"
        );
    }

    #[test]
    fn endpoint_unparseable_passes_through() {
        // Not a URL — trim suffix still applies, nothing else mutates.
        assert_eq!(sanitized_endpoint("not-a-url"), "not-a-url");
    }

    #[test]
    fn evidence_write_unwritable_path_errors() {
        // A conformance trail that silently drops records is worse than
        // none — the write failure must surface as Err (caller exits 2).
        let src = r#"{"workflow_id":"w","nodes":[],"edges":[]}"#;
        let rec = serde_json::json!({"kind": "agentir-exec/0.1"});
        let err = write_evidence(src, rec, "/nonexistent-dir-xyz/out.json")
            .expect_err("unwritable path must surface as Err");
        assert!(err.contains("write"), "error should name the op: {err}");
    }

    #[test]
    fn evidence_write_non_json_source_errors() {
        let rec = serde_json::json!({"kind": "agentir-exec/0.1"});
        let err = write_evidence("not json", rec, "/tmp/evidence-x.json")
            .expect_err("non-JSON source must surface as Err");
        assert!(err.contains("not JSON"), "{err}");
    }
}
