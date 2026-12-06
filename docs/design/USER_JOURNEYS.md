# USER_JOURNEYS.md — AgentIR

Personas: **ML platform engineer** (primary), **infra lead** (evaluator),
**agent-framework team** (production). JTBD: valid structured output
without retries; provable speedup; auditable constraints.

## J1 — First compile (activation)

Goal: valid masked output in <10 min.

1. `pip install agentir` — one command, wheel ships Rust core.
2. `agentir doctor` — verifies GPU/driver/runtime; prints fix if not.
3. `agentir compile schema.json -o tool.air` → artifact DRAFT.
4. Playground (console or `agentir bench`): paste schema, watch
   constrained vs unconstrained side-by-side.
5. ✓ First valid masked token stream — the aha moment (100% validity on
   supported fragment).

Failure paths: doctor fails → printed remediation; unsupported schema
fragment → `agentir explain` shows nearest supported form.

## J2 — Skeptic evaluates claims (conversion)

Goal: verify the 2× claim before believing it.

1. `/benchmarks` — public leaderboard; every row links run ID + env
   manifest.
2. Replay: one-command repro (`agentir bench --replay <run-id>`);
   results JSON committed.
3. Mask debugger deep-dive — see *why* tokens are blocked; trust through
   transparency.
4. ✓ Design-partner request → commercial conversation.

## J3 — Production adoption (expansion)

Goal: `.air` artifacts live across runtimes.

1. AW-IR workflow compile — multi-turn agent trace → portable `.air`.
2. Runtime integration — vLLM/SGLang grammar-backend slot; KV-prefix reuse.
3. Cost-per-task dashboard — north-star metric vs independent oracle.
4. ✓ Enterprise runtime contract — SLA, audit log, dedicated optimization.

## Support journeys

- **Schema unsupported**: compile error names the fragment + closest
  supported dialect (`docs/architecture/SCHEMA_DIALECT.md`); playground
  offers fragment-level coverage preview before compile.
- **Artifact went STALE**: schema/runtime version drift detected → badge +
  recompile prompt preserving artifact ID history.
- **Billing**: usage metering visible before invoice; downgrade keeps
  artifacts exportable; cancel = self-serve, data export offered first.
- **Offboarding**: `agentir export` → full bundle → account deletion with
  30-day org soft-delete.

## Success metrics per journey

J1: time-to-first-valid-output, doctor pass rate. J2: benchmark replay
rate, debugger sessions per visitor. J3: artifacts promoted to CERTIFIED,
runtime attach rate, cost-per-task delta.
