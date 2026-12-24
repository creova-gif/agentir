# AgentIR: Grammar-Constrained Inference Compiler for Agent Workflows — Proprietary IP Register

**Repository:** `agent-ir`

## Candidate IP surfaces
- `.air` artifact format (dialect + vocab binding + mask table + sha256) —
  spec in `docs/architecture/ARTIFACT.md`
- Canonical-key scheme for mask-table cache (`canon_key_version`)
- AW-IR node vocabulary + executor semantics (`docs/architecture/AW_IR.md`)
- Pattern-DFA prefix-viability mask integration (`crates/agentir-core/src/pattern.rs`)

## Open-core boundary
`docs/business/OPEN_CORE_BOUNDARY.md` defines what's Apache-2.0 vs
commercial. No patent filings — **no evidence yet / none filed**.
