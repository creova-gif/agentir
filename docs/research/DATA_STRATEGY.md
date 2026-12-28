# AgentIR: Grammar-Constrained Inference Compiler for Agent Workflows — Data Strategy

**Repository:** `agent-ir`

## Principles (AGENTS.md §5)
Never train on or reuse customer data without explicit authorization;
customer data stays exportable/portable; value-driven switching costs
only.

## Data surfaces
- Schema corpus: repo-committed fixtures only (tests/, benchmarks/)
- Execution traces: `awir export-evidence` — user-owned, replayable
- Benchmark numbers: `benchmarks/RESULTS.md` — committed, reproducible

## Customer-data posture
No telemetry, no collection — **by design**. Any future opt-in trace
sharing needs explicit consent + the same export contract.
