# AgentIR: Grammar-Constrained Inference Compiler for Agent Workflows — Experiment Registry

**Repository:** `agent-ir`

## Registered experiments
| Experiment | Artifact | Result |
|---|---|---|
| mask_compare vs llguidance | `benchmarks/RESULTS.md` | committed numbers (see file) |
| AW-IR e2e replay corpus | `benchmarks/*.json` replays, `traces/` | all pass mask-check |
| vLLM 0.35.0 contract verification | `scripts/vllm_contract_check.py` | ALL CONTRACT CHECKS PASS (real types, no engine) |
| vLLM aarch64 CPU engine e2e | `scripts/vllm_cpu_e2e.py` | BLOCKED upstream — no-Triton CPU runner rejects custom LPs |

## Discipline
Synthetic/lab/pilot/production results labeled separately; every number
cites run ID + commit + command (AGENTS.md §no fabricated claims).
