# ADR-0001: Cargo workspace layout — 3 crates at Phase 0
- **Status:** Accepted
- **Owner:** Justin Mafie
- **Date:** 2026-12-03

## Context
Greenfield repo. Eng review (D13) chose the Original arrangement: a Cargo
workspace whose crate boundaries enforce the artifact/compiler/runtime
contract — not a single crate where the seam is only convention. Phase-1
scope needs a compiler core, a CLI surface (bench/doctor/explain), and
Python bindings (the stated adoption surface, `pip install agentir`).

## Decision
Workspace with three crates:
- `crates/agentir-core` — schema→grammar-IR→FSM compiler, artifact format,
  mask provider. The contract boundary (tokenizer-hash rejection, version
  skew, artifact integrity) lives here.
- `crates/agentir-cli` — `agentir` binary: doctor, bench, explain.
- `crates/agentir-py` — PyO3 bindings (`cdylib` + `rlib` so `cargo test`
  links; maturin adds `extension-module` at packaging time).

Split toward ~7 crates (grammar-ir, tokenizer-adapter, artifact,
mask-provider, py03, bench-cli) only when a boundary proves necessary.

## Alternatives Considered
- Single crate with modules — rejected: makes the artifact/runtime seam a
  `pub` convention, not a wall (eng review structure decision).
- Full 7-crate split now — rejected: premature abstraction; boundaries
  haven't proven themselves.

## Consequences & Failure Modes
- `cargo test` builds all three crates including PyO3 (needs Python dev
  libs; anaconda 3.11 present on dev machine — CI needs `python` setup or
  pyo3 auto-config).
- Merging crates later is cheap; splitting a merged crate is painful —
  asymmetric cost favors starting split.
- Failure mode: PyO3 build breaks `cargo test` on machines without Python
  → mitigate by keeping agentir-py thin and documenting the requirement.
