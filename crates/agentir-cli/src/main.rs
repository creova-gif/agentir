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
    /// Run the reproducible benchmark harness (Phase 3).
    Bench,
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
        Some(Command::Bench) => println!("agentir bench: not yet implemented (Phase 3)"),
        Some(Command::Compile {
            schema,
            output,
            tokenizer,
            mask_table_budget,
        }) => compile(&schema, output.as_deref(), tokenizer.as_deref(), mask_table_budget),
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
