# AgentIR: Grammar-Constrained Inference Compiler for Agent Workflows — Competitive Moats

**Repository:** `agent-ir`

## Moat set (per `moat-register.yaml` at repo root)
Seven-moat evaluation per AGENTS.md policy; primary: **Process Power**
(grammar→FSM compile path, canonical mask tables), **Proprietary
Resources** (artifact corpus, bench methodology), **Counter-Positioning**
(correctness-as-decode-property vs. retries/validation wrappers).

## Maturity (honest)
- Mask engine + artifacts + AW-IR executor: **M2 prototype** (works,
  tests green, no production workloads yet)
- Benchmarks: approaching **M3** — committed RESULTS.md + re-runnable
  `benchmarks/mask_compare.py`, single-machine env (not independent re-run)
- Everything M4+: **no evidence yet**

## Source
`moat-register.yaml`, `docs/strategy/moat_register.yaml`, MASTER_PLAN §14.
