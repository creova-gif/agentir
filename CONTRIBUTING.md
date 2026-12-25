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

## Releasing

Releases are tag-driven. Pushing a `v*` tag runs
`.github/workflows/release.yml`, which builds:

- CLI binaries — macOS (arm64, x86_64), Linux (x86_64, aarch64),
  Windows (x86_64) → attached to a GitHub Release
- Python wheels — `cp310-abi3` for manylinux x86_64+aarch64, macOS
  arm64+x86_64, Windows amd64, plus sdist → attached to the same
  release

Registry publishing is opt-in so a tag cannot publish accidentally:

| Variable / secret                | Where               | Effect |
|----------------------------------|---------------------|--------|
| `vars.PUBLISH_PYPI` = `true`     | repo → Actions vars | enables the `publish-pypi` job |
| `secrets.PYPI_API_TOKEN`         | repo → Actions secrets | PyPI upload credential (omit to use OIDC trusted publishing if configured) |
| `vars.PUBLISH_CRATES` = `true`   | repo → Actions vars | enables the `publish-crates` job |
| `secrets.CARGO_REGISTRY_TOKEN`   | repo → Actions secrets | crates.io token; core publishes before cli |

Before tagging: `cargo publish -p agentir-core --dry-run` is enforced
in CI on every push; `agentir-cli` is verified at release time since
it resolves `agentir-core` from the registry. Check `CHANGELOG.md` has
a section for the version, and sync `Cargo.toml` workspace version and
`pyproject.toml` version together.
