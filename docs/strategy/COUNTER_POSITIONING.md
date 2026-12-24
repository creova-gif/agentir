# AgentIR: Grammar-Constrained Inference Compiler for Agent Workflows — Counter-Positioning

**Repository:** `agent-ir`

## Thesis
Incumbent constrained-decoding tools sell "generate then validate" or
"server-side enforcement with no artifact". AgentIR counter-positions as
the *evidence-producing* path: every masked position is explainable,
every artifact is hash-verified, every workflow run exports a replayable
trace.

## Why incumbents can't trivially follow
- Evidence capture requires per-position mask provenance — engines that
  only return valid text would need to expose internals they abstract away
- .air artifacts bind dialect + vocab + mask table + sha256 — a portable
  artifact format is a different product than a serving flag

## Evidence
- Implemented: `agentir explain`, `awir export-evidence`, mask-table
  observability (`fsm_states`, `table_hits`)
- **No evidence yet** for market defensibility — needs design-partner
  validation.
