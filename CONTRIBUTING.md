# Contributing to AgentIR

Thanks for your interest. AgentIR is alpha — the architecture is still
moving, so please open an issue before large changes.

## Ground rules

- Read [`AGENTS.md`](AGENTS.md) first — it is the shared engineering
  standard (ADRs, quality gates, moat policy, design governance).
- Every non-trivial design choice gets an ADR in `docs/adr/`.
- No fabricated claims: benchmarks cite run ID + commit + command;
  docs are evidence registers, not aspirational essays.
- `.air` artifacts and the schema dialect are versioned contracts —
  breaking changes need a version bump and a migration note.
- After changing `crates/agentir-core`, rebuild **every** consumer
  binary — `cargo build --release -p agentir-cli -p agentir-py` (then
  refresh the in-place `python/agentir/agentir.abi3.so` from
  `target/release/libagentir_py.dylib`). A stale `agentir` CLI once
  produced a mask table keyed by an old `canonical_key` formula —
  the runtime missed every string-pending state. Tables now stamp
  `canon_key_version` so that class fails loudly at load, but
  artifacts built under older keying must be recompiled.

## Development setup

```bash
# Rust workspace (CLI + core)
cargo build --workspace
cargo test --workspace
cargo clippy --workspace -- -D warnings
cargo fmt --check

# Python package (mixed Rust/Python layout)
pip install maturin
python3 -m maturin build
pip install target/wheels/agentir-*.whl
```

Python side: `ruff check python/`, type-check strict where practical.

## Testing expectations

- New compiler/mask behavior → unit tests in `crates/agentir-core/tests/`.
- Python surface changes → extend the PyO3 test module.
- Anything touching the `.air` format → round-trip + version-skew tests.
- UI work → `docs/design/DESIGN_QA.md` checklist must pass.

## Pull requests

- Keep PRs focused; one concern per PR.
- CI must be green (`.github/workflows/ci.yml`: fmt, clippy, tests,
  cargo-audit, gitleaks).
- Describe which moat the change serves, or why it doesn't.
