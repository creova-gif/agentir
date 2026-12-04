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
        Some(Command::Explain { artifact, token }) => {
            println!("agentir explain: not yet implemented (Phase 4) — artifact={artifact} token={token:?}")
        }
    }
}
