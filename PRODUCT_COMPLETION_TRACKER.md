# Product Completion Tracker — AgentIR

Living tracker per the completion directive. Statuses: Not started /
Investigating / In progress / Implemented / Testing / PR open /
Approved / Merged / Deployed / Verified.

Last audited: 2026-12-28 (branch `devin/design-audit-20261220`, PR #1).

## Core product surface

| Feature | Required outcome | Status | Evidence |
|---|---|---|---|
| `agentir compile` | JSON Schema / Pydantic → `.air` artifact (envelope, dialect, IR, mask table, sha256) | Verified | 253 Rust tests; `verify_partner_install.sh` PASS |
| `agentir inspect` | Artifact envelope + mask table inspection | Verified | CLI + pytest |
| `agentir explain` | Human-readable artifact explanation with real next-step hints | Verified | commit 51b7048 |
| `agentir serve` | Masked serving surface | Verified | console smoke in verify script |
| `agentir run list` | List runs from local ledger | Verified | commit 51b7048 |
| `agentir audit` | Audit command promised by console UI | Verified | commit 992dcad |
| `agentir doctor` | First-run self-diagnosis | Verified | verify script PASS |
| AW-IR executor | Compilable artifact for multi-turn agent runs | Implemented | `crates/`, ADR-0002, replay-verified traces in CI |
| Mask table serving | Per-tokenizer compiled token masks | Verified | `docs/architecture/MASK_TABLE.md`, 20 committed benchmark runs |
| Python SDK (`python/agentir`) | compile/hash/load APIs + HF/MLX/vLLM/SGLang logits processors | Verified | 57 pytest tests, wheel builds via maturin |
| Local console | Loopback-only UI: runs, artifacts, ledgers | Verified | `python -m agentir.console`, asset-synced `ui/` + `python/agentir/ui/` |
| MCP server | Agent-facing tool surface | Implemented | `docs/MCP.md`, `test_mcp_server.py` |
| CLI parity | Every console capability has a documented CLI equivalent | Implemented | AGENTS.md rule enforced; parity sweep done |

## Distribution & launch

| Item | Required outcome | Status | Blocker |
|---|---|---|---|
| Repo public + PR #1 merge | Public repo, green CI | **Deployed** | Merged `e28de38`; test/bench/mcp green on public runners |
| GitHub release wheels | 5-platform wheels + binaries on tag | **Shipped** | `v0.1.0` release live: 5 wheels + sdist + 5 CLI binaries + SHA256SUMS (macOS assets built locally — retired `macos-13`/`macos-14` labels fixed to `macos-15`/`macos-15-intel` for future tags) |
| PEP 503 wheel index | `--index-url` install path day one | **Verified working** | `pip install agentir --index-url https://creova-gif.github.io/agentir/simple/` installs 0.1.0 in a clean venv (verified e2e) |
| PyPI `agentir` | `pip install agentir` resolves | In progress | PEP 541 claim drafted (`docs/business/PEP541_CLAIM.md`), needs PyPI account to file |
| crates.io | `agentir-cli` / `agentir-core` published | **Shipped** | v0.1.0 live on crates.io; `CARGO_REGISTRY_TOKEN` + `PUBLISH_CRATES=true` set |
| Marketing site | `site/` — 15 pages, OG meta, real copy | Implemented | Deploy target (domain/Pages) undecided |
| OG/social assets | `site/assets/og.png` + og:/twitter: meta | Implemented | org-name typo fixed (`creova-gif`); resolves post-merge |
| Blog | Real posts, no fabricated dates | Implemented | 1 real post (air-artifact-format); 4 marked Draft |

## Engineering quality

| Item | Status | Evidence |
|---|---|---|
| Rust quality gates | Verified | CI: `cargo fmt --check`, `clippy --workspace -D warnings`, `cargo test --workspace` (253 tests) |
| Python tests | Verified | 57 pytest tests in `python/agentir/tests/` |
| Replay verification | Verified | CI replay-verifies committed replays + real-model traces |
| Secret scan | Verified | CI job + manual sweep 2026-12-28: clean |
| Dependency audit | Verified | `cargo audit` clean except RUSTSEC-2024-0436 (`paste`, transitive, no vuln) |
| ADRs | Implemented | 0001 workspace layout, 0002 AW-IR executor placement, 0003 execution evidence records |
| Issue templates + CODEOWNERS | Implemented | `.github/ISSUE_TEMPLATE/`, `.github/CODEOWNERS` |
| Placeholder/fake sweep | Verified | Clean; honest demo generator (`FirstAllowedGen`) + `healthcheck` stub labeled |

## Blockers (all external — none agent-side)

1. ~~Repo public + merge~~ ✅ done 2026-12-28
2. ~~Pages on gh-pages~~ ✅ live at creova-gif.github.io/agentir
3. ~~`CARGO_REGISTRY_TOKEN` for crates.io publish~~ — done; both crates live
4. PEP 541 claim for PyPI `agentir` — drafted, needs filing (weeks)
5. Public-site domain decision (`agentir.dev` vs GitHub Pages URL)
