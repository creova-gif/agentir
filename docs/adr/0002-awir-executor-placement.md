# ADR-0002: AW-IR executor placement — in-process reference, trait-seamed runtime
- **Status:** Accepted
- **Owner:** Justin Mafie
- **Date:** 2026-12-08

## Context
MASTER_PLAN §10 Phase-2 exit gate requires one agent workload to run
end-to-end via an AW-IR artifact AND a recorded executor placement
decision (eng review A-1). The candidates were: (a) runtime plugin
inside vLLM/SGLang, (b) in-process executor in agentir-core, (c)
external scheduler/orchestrator. The AW-IR format (docs/architecture/
AW_IR.md) is designed so all three can consume the same artifact.

## Decision
Ship a **reference executor in-process** (`agentir-core::awexec`) for
v0, behind two traits — `Generator` (token production + mask
consultation) and `ToolExecutor` (tool_call dispatch). Placement of
production execution is explicitly deferred behind those traits:

- `llm_step` nodes already consume `MaskProvider`, so a serving stack
  (vLLM/SGLang plugin, or any OpenAI-compatible endpoint wrapper)
  implements `Generator` and gets grammar-constrained decoding for
  free — no executor fork required.
- `tool_call` nodes route through `ToolExecutor`, so a remote
  scheduler can own dispatch, retries, and audit while the artifact
  remains the contract.

The CLI `awir run` command uses this executor with two drivers:
`--replay` (mask-checked scripted tokens, deterministic CI path) and
a picking generator (first-allowed-token, for smoke tests). Real
model-backed generation is out of scope until a provider adapter
exists.

## Alternatives Considered
- **Runtime plugin first (vLLM/SGLang):** rejected for v0 — couples
  the format to one serving stack before the IR has proven itself;
  plugins/ already sketches this seam and can land independently.
- **External scheduler first:** rejected — no orchestration infra
  exists yet; premature distribution.
- **In-process only, no traits:** rejected — would bake the
  reference executor's limits (no branch/parallel execution, echo
  tools) into the public API.

## Consequences & Failure Modes
- Phase-2 exit gate is met for the "one workload end-to-end" half;
  the placement decision is recorded here and revisited when the
  first real provider adapter lands.
- `branch`/`parallel_join` nodes validate statically but fail at
  execution time — acceptable v0 limitation, documented in
  AW_IR.md; closing it requires a scheduler decision, not an
  executor one.
- Failure mode: consumers treat the reference executor as the
  production runtime → mitigate via docs wording ("reference") and
  keeping execution behind traits so swapping is non-breaking.

## Amendment — 2026-12-22

`branch` now executes when it declares `cases` (literal `eq` matching
on a JSON-pointer `condition` resolved against the predecessor's
output, plus an optional `default` arm; case targets must be declared
control successors). This is consistent with the original decision:
single-successor routing is still an executor concern, while
`parallel_join` — the part that genuinely requires a scheduler — stays
`IRUnsupported`. Imported `router:*` conditions carry no cases and
still reject honestly. See `docs/architecture/AW_IR.md` §Branch
semantics.

## Amendment — 2026-12-22 (branch operator set + bounded repeat)

Two follow-ons completing §10a semantics in the reference executor:

1. **Branch cases now take the full §10a operator set** — `eq`, `ne`,
   `exists`, `lt`, `gt` — evaluated deterministically on scalars via a
   shared `eval_predicate` (also used by `repeat.until`). `{"eq":lit}`
   remains sugar for `{"op":"eq","value":lit}`.

2. **`repeat` executes**: `{body, max_iterations, until}` — the body is
   a single `llm_step`/`tool_call` dispatched through the same
   `dispatch_step` path as linear steps, re-run until the `until`
   predicate matches its output or the bound trips. Design choice:
   **the loop is internal to the repeat node** — the body is a declared
   control successor owned solely by the repeat with no edges of its
   own, so the control graph stays a DAG and the "unbounded cycles are
   a compile error" contract is preserved. This covers the agent
   self-loop shape (poll/retry until output matches) without a
   scheduler. Nested `repeat`/`branch`/`parallel_join` bodies are
   well-formed but `IRUnsupported`; `parallel_join` itself still
   requires a scheduler and stays rejected. See
   `docs/architecture/AW_IR.md` §Repeat semantics.
