# AgentIR: Grammar-Constrained Inference Compiler for Agent Workflows — Moat Architecture

**Repository:** `agent-ir`

## Where defensibility lives in the code
| Layer | Moat surface | Location |
|---|---|---|
| Schema→IR lowering | dialect whitelist + rejection contract | `crates/agentir-core/src/schema.rs` |
| Token-mask FSM | per-position allowed sets, DeadEnd diagnostics | `crates/agentir-core/src/machine.rs` |
| Mask tables | canonical-keyed precomputed states, observability | `crates/agentir-core/src/table.rs` |
| .air artifacts | portable compiled IR + vocab binding + sha256 | `crates/agentir-core/src/artifact.rs` |
| AW-IR executor | control-flow semantics, KV-prefix checks | `crates/agentir-core/src/awexec.rs` |
| Runtime shims | HF/MLX/vLLM logits processors | `python/agentir/` |

## Compile-time invariants that carry the moat
Untrusted-schema caps (T3), canonical-key versioning (stale tables
rejected), artifact self-hash (T4), KV-prefix invalidation (T2).

## Source
MASTER_PLAN §14; moat-register.yaml code_locations.
