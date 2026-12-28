# AgentIR: Grammar-Constrained Inference Compiler for Agent Workflows — Venture Thesis

**Repository:** `agent-ir`
**Status:** evidence register — cites real runs/commits or marks "no evidence yet"

## Thesis
Agent workflows (tool calls, multi-step plans, typed outputs) fail on
silent schema violations. AgentIR makes validity a property of the
decode loop, not a post-hoc check: compile a JSON-schema subset to a
token-mask FSM once, apply it per-position at decode, emit auditable
evidence (`explain`, `export-evidence`).

## Evidence
- `benchmarks/RESULTS.md` — mask-compare numbers vs llguidance (run IDs + env)
- `crates/` — compiler, FSM, .air artifact, AW-IR executor implemented
- `python/agentir/` — HF/MLX/vLLM logits-processor integrations
- PR #1 branch `devin/design-audit-20261220`

## Open questions
- Willingness-to-pay for constrained-decoding correctness vs. free
  server-side `response_format` — **no evidence yet** (builder
  conversations pending).

## Source
`docs/product/MASTER_PLAN.md` §1–2; venture program Phase 8.
