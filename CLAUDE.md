# CLAUDE.md — AgentIR

Read `AGENTS.md` first — it is the shared engineering standard for all
agents (architecture ADRs, Python/Rust quality gates, moat policy,
design governance). This file adds Claude-specific notes.

## Design work

- Canonical design entry point: `DESIGN.md` → `BRAND_GUIDELINES.md`,
  `DESIGN_SYSTEM.md`, `UI_UX_STANDARDS.md`, `ACCESSIBILITY.md`, and
  `docs/design/*`.
- Visual source of truth: Paper file `01M8Z5D67VTMGF3165992C5KHR`.
  When generating UI, use the token names/values in `DESIGN_SYSTEM.md`;
  do not invent new colors or type scales.
- Signature elements: mask-lattice motif (allowed/blocked/active cells),
  JetBrains Mono for all code/metrics/CLI strings, signal amber #E8930C
  as the sole chromatic accent.
- Status badges, artifact lifecycle states, and benchmark metrics follow
  `UI_UX_STANDARDS.md` — never color-only, always cite evidence.

## Repo layout

- `crates/` — Rust core (compiler, FSM, .air artifacts)
- `docs/` — product spec, moat plan, architecture, design system
- `gstack/` — vendored gstack tooling (see its own CLAUDE.md)
- `plugins/` — gitignored local Cursor-plugin cache, not project source
  (runtime integrations for vLLM/SGLang are Phase-4 work, not yet landed)
- `PROJECT_SPEC.md`, `TASKS.md` — product source of truth
