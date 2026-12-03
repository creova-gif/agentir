# AgentIR: Grammar-Constrained Inference Compiler for Agent Workflows

- **Model:** Open-Core Rust/Python Compiler + Enterprise Inference Runtime ($2k-$10k/mo)
- **YC RFS Alignment:** #13 Inference Chips & Runtimes for Agent Workflows, #66 Agent Infra
- **Google Doc:** [AgentIR: Grammar-Constrained Inference Compiler for Agent Workflows](https://docs.google.com/document/d/1OsJpHyEiEfaqiE4Z5v8hHG46p3QukvDypiruv_YNuIs/edit?usp=drivesdk&ouid=110227624285917376281)

## Goal
Compile Pydantic/JSON tool schemas into Rust token-mask FSMs with deterministic jump-forward decoding for 2x+ structured agent speedups.

## Evaluation & Acceptance Thresholds
100% first-pass JSON/tool-schema validity; >= 2.0x speedup on schema-heavy tool calls; mask overhead < 0.5ms/token.

## Day 1–5 Quickstart
- [ ] Implement Rust JSON-Schema to token-mask FSM compiler for objects, strings, enums, and ints
- [ ] Expose PyTorch LogitsProcessor via PyO3 verifying 100% valid JSON on 50 generations
- [ ] Add deterministic jump-forward decoding for fixed JSON keys
- [ ] Benchmark forward-passes saved (%) vs. unconstrained decoding
