use clap::{Parser, Subcommand};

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
    /// Environment diagnostic: GPU, driver, runtimes, tokenizer availability.
    Doctor,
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
    /// Explain a compiled artifact: FSM state, schema position, allow/block reason.
    Explain {
        /// Path to a compiled .air artifact
        artifact: String,
        /// Token index to explain
        #[arg(long)]
        token: Option<usize>,
    },
}

fn main() {
    let cli = Cli::parse();
    match cli.command {
        None => println!(
            "agentir {} — run `agentir doctor` to check your environment",
            env!("CARGO_PKG_VERSION")
        ),
        Some(Command::Doctor) => println!(
            "agentir doctor: core={} — full environment checks land in Phase 4",
            agentir_core::healthcheck()
        ),
        Some(Command::Bench) => println!("agentir bench: not yet implemented (Phase 3)"),
        Some(Command::Compile {
            schema,
            output,
            tokenizer,
            mask_table_budget,
        }) => {
            let src = match std::fs::read_to_string(&schema) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("agentir compile: cannot read {schema}: {e}");
                    std::process::exit(2);
                }
            };
            let artifact = match (&tokenizer, mask_table_budget) {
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
                Ok(bytes) => match &output {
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
        Some(Command::Explain { artifact, token }) => {
            println!("agentir explain: not yet implemented (Phase 4) — artifact={artifact} token={token:?}")
        }
    }
}
