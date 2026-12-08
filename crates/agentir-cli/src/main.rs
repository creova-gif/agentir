use clap::{Parser, Subcommand};
use std::path::Path;

use agentir_core::Vocab;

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
    },
    /// Validate a schema against the v0 dialect without emitting an artifact.
    /// Exit 0 = valid, 1 = invalid, 2 = unreadable.
    Validate {
        /// Path to a JSON-schema document
        schema: String,
        /// Emit machine-readable JSON
        #[arg(long)]
        json: bool,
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
        /// tokenizer.json the artifact is served against
        #[arg(long)]
        tokenizer: Option<String>,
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
        }) => doctor(tokenizer.as_deref(), artifact.as_deref()),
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
        }) => compile(&schema, output.as_deref(), tokenizer.as_deref(), mask_table_budget),
        Some(Command::Validate { schema, json }) => validate(&schema, json),
        Some(Command::Inspect { artifact }) => inspect(&artifact),
        Some(Command::Explain {
            artifact,
            token,
            tokenizer,
        }) => explain(&artifact, token, tokenizer.as_deref()),
    }
}

fn doctor(tokenizer: Option<&str>, artifact: Option<&str>) {
    let mut ok = true;
    println!("agentir doctor — core: {}", agentir_core::healthcheck());

    if let Some(path) = tokenizer {
        match agentir_core::HfVocab::from_file(path) {
            Ok(v) => println!("  tokenizer {path}: ok — {} tokens", v.len()),
            Err(e) => {
                println!("  tokenizer {path}: FAIL — {e}");
                ok = false;
            }
        }
    }

    if let Some(path) = artifact {
        match agentir_core::Artifact::load(path) {
            Ok(a) => println!(
                "  artifact {path}: ok — dialect {}, mask_table={}",
                a.dialect,
                a.mask_table.is_some()
            ),
            Err(e) => {
                println!("  artifact {path}: FAIL — {e}");
                ok = false;
            }
        }
    }

    if ok {
        println!("doctor: all checks passed");
    } else {
        println!("doctor: failures above");
        std::process::exit(1);
    }
}

fn compile(
    schema: &str,
    output: Option<&str>,
    tokenizer: Option<&str>,
    mask_table_budget: usize,
) {
    let src = match std::fs::read_to_string(schema) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("agentir compile: cannot read {schema}: {e}");
            std::process::exit(2);
        }
    };
    let artifact = match (tokenizer, mask_table_budget) {
        (Some(tok_path), budget) if budget > 0 => {
            let vocab = match agentir_core::HfVocab::from_file(tok_path) {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("agentir compile: tokenizer load failed: {e}");
                    std::process::exit(2);
                }
            };
            match agentir_core::Artifact::compile_with_table(&src, &vocab, budget) {
                Ok((a, t)) => {
                    eprintln!(
                        "agentir compile: mask table — {} states, {} frontier, {} exact-escape skipped, coverage {:.1}%, budget_exceeded={}",
                        t.explored,
                        t.frontier,
                        t.skipped_exact,
                        t.coverage() * 100.0,
                        t.budget_exceeded
                    );
                    Ok(a)
                }
                Err(e) => {
                    eprintln!("agentir compile: {e}");
                    std::process::exit(1);
                }
            }
        }
        (Some(tok_path), _) => {
            let vocab = match agentir_core::HfVocab::from_file(tok_path) {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("agentir compile: tokenizer load failed: {e}");
                    std::process::exit(2);
                }
            };
            agentir_core::Artifact::compile_for_vocab(&src, &vocab)
        }
        (None, budget) if budget > 0 => {
            eprintln!("agentir compile: --mask-table-budget requires --tokenizer");
            std::process::exit(2);
        }
        (None, _) => agentir_core::Artifact::compile(&src),
    };
    let artifact = match artifact {
        Ok(a) => a,
        Err(e) => {
            eprintln!("agentir compile: {e}");
            std::process::exit(1);
        }
    };
    match artifact.to_bytes() {
        Ok(bytes) => match output {
            Some(path) => {
                if let Err(e) = std::fs::write(path, &bytes) {
                    eprintln!("agentir compile: cannot write {path}: {e}");
                    std::process::exit(2);
                }
                eprintln!(
                    "agentir compile: wrote {} ({} bytes, dialect {})",
                    path,
                    bytes.len(),
                    artifact.dialect
                );
            }
            None => {
                use std::io::Write;
                let _ = std::io::stdout().write_all(&bytes);
            }
        },
        Err(e) => {
            eprintln!("agentir compile: {e}");
            std::process::exit(1);
        }
    }
}

fn validate(schema: &str, json_out: bool) {
    let src = match std::fs::read_to_string(schema) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("agentir validate: cannot read {schema}: {e}");
            std::process::exit(2);
        }
    };
    match agentir_core::compile_schema(&src) {
        Ok(node) => {
            let (nodes, fields, enums) = ir_stats(&node);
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
                println!("agentir validate: OK");
                println!("  dialect:       {}", agentir_core::SCHEMA_DIALECT);
                println!("  ir nodes:      {nodes}");
                println!("  object fields: {fields}");
                println!("  enum nodes:    {enums}");
            }
        }
        Err(e) => {
            if json_out {
                println!(
                    "{}",
                    serde_json::json!({ "valid": false, "error": e.to_string() })
                );
            } else {
                eprintln!("agentir validate: {e}");
            }
            std::process::exit(1);
        }
    }
}

fn ir_stats(node: &agentir_core::Node) -> (usize, usize, usize) {
    use agentir_core::Node;
    match node {
        Node::Object { fields } => {
            let mut n = 1;
            let mut f = fields.len();
            let mut e = 0;
            for field in fields {
                let (cn, cf, ce) = ir_stats(&field.ty);
                n += cn;
                f += cf;
                e += ce;
            }
            (n, f, e)
        }
        Node::Array(inner) => {
            let (n, f, e) = ir_stats(inner);
            (n + 1, f, e)
        }
        Node::Enum(_) => (1, 0, 1),
        _ => (1, 0, 0),
    }
}

fn inspect(path: &str) {
    let artifact = match agentir_core::Artifact::load(path) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("agentir inspect: {e}");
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
            "  mask_table: {} entries, vocab {}, explored {}, frontier {}, exact-escape skipped {}, coverage {:.1}%, budget_exceeded={}",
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
}

fn print_ir(node: &agentir_core::ir::Node, depth: usize) {
    use agentir_core::ir::Node;
    let pad = "  ".repeat(depth);
    match node {
        Node::Object { fields } => {
            println!("{pad}object ({} fields)", fields.len());
            for f in fields {
                let req = if f.required { "required" } else { "optional" };
                println!("{pad}  .{} ({req})", f.name);
                print_ir(&f.ty, depth + 2);
            }
        }
        Node::Array(inner) => {
            println!("{pad}array");
            print_ir(inner, depth + 1);
        }
        Node::String => println!("{pad}string"),
        Node::Integer => println!("{pad}integer"),
        Node::Enum(values) => {
            let names: Vec<String> = values
                .iter()
                .map(|v| match v {
                    agentir_core::schema::EnumValue::Str(s) => format!("\"{s}\""),
                    agentir_core::schema::EnumValue::Int(i) => i.to_string(),
                })
                .collect();
            println!("{pad}enum [{}]", names.join(", "));
        }
    }
}

fn bench(schema: &str, tokenizer: &str, steps: usize, json_out: bool) {
    use std::time::Instant;

    let src = match std::fs::read_to_string(schema) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("agentir bench: cannot read {schema}: {e}");
            std::process::exit(2);
        }
    };

    let t = Instant::now();
    let node = match agentir_core::compile_schema(&src) {
        Ok(n) => n,
        Err(e) => {
            eprintln!("agentir bench: schema compile failed: {e}");
            std::process::exit(1);
        }
    };
    let schema_ms = t.elapsed().as_secs_f64() * 1e3;

    let t = Instant::now();
    let vocab = match agentir_core::HfVocab::from_file(tokenizer) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("agentir bench: tokenizer load failed: {e}");
            std::process::exit(2);
        }
    };
    let vocab_ms = t.elapsed().as_secs_f64() * 1e3;
    let vocab_len = vocab.len();

    let t = Instant::now();
    let mut provider = agentir_core::MaskProvider::new(&node, vocab);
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

fn explain(artifact_path: &str, token: Option<usize>, tokenizer: Option<&str>) {
    let artifact = match agentir_core::Artifact::load(artifact_path) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("agentir explain: {e}");
            std::process::exit(1);
        }
    };
    let tok_path = match tokenizer {
        Some(p) => p.to_string(),
        None => match &artifact.tokenizer {
            Some(t) => {
                eprintln!(
                    "agentir explain: artifact is bound to vocab fingerprint {:016x} — pass --tokenizer <path> to the matching tokenizer.json",
                    t.fingerprint
                );
                std::process::exit(2);
            }
            None => {
                eprintln!("agentir explain: pass --tokenizer <tokenizer.json>");
                std::process::exit(2);
            }
        },
    };
    let vocab = match agentir_core::HfVocab::from_file(&tok_path) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("agentir explain: tokenizer load failed: {e}");
            std::process::exit(2);
        }
    };
    let mut provider = match artifact.provider(vocab) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("agentir explain: {e}");
            std::process::exit(1);
        }
    };
    match token {
        None => {
            // Start-state explanation: allowed count and a sample of ids.
            // Per-position reasons land with the mask debugger (Phase 4).
            let mask = provider.mask();
            let sample: Vec<usize> = mask.iter_allowed().take(20).collect();
            println!("state: start (document root)");
            println!("vocab: {} tokens", mask.len());
            println!("allowed at start: {} tokens", mask.iter_allowed().count());
            println!("sample allowed ids: {:?}", sample);
        }
        Some(id) => {
            let allowed = provider.mask().iter_allowed().any(|i| i == id);
            println!("token {id}: {} at document start", if allowed { "ALLOWED" } else { "BLOCKED" });
            println!("note: per-position reasons land with the mask debugger (Phase 4)");
        }
    }
}
