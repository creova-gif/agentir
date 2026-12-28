# Release Readiness — AgentIR v0.1.0

Assessment date: 2026-12-28 · target: `v0.1.0` open-core release ·
gates mapped to the completion directive §13.

## Gate report

| Gate | Status | Evidence / gap |
|---|---|---|
| 1 — Product completeness | **PASS** | All advertised workflows verified end-to-end (compile→serve→audit); zero production-facing fakes; `verify_partner_install.sh` PASS in clean venv |
| 2 — Architecture | **PASS** | `PRODUCT_ARCHITECTURE.md` + 6 arch docs + 3 ADRs; `.air` contract stable; loopback-only console |
| 3 — Brand | **PASS** | Paper kit audited; canonical mark unified across 14 pages; tokens only; `DESIGN_SYSTEM_AUDIT.md` |
| 4 — UI/UX | **PASS** | All pages measured (align/optical 0 findings); focus ring added; real states; no slop |
| 5 — Marketing | **MOSTLY PASS** | Site complete w/ OG meta + og.png; messaging matches shipped capability; gap: domain undecided, blog thin (1 real post) |
| 6 — Repository | **PASS** | README/CONTRIBUTING/SECURITY/CHANGELOG/LICENSE + issue templates + CODEOWNERS + ADRs; ci.yml covers fmt/clippy/test/secret-scan/replay-verify |
| 7 — Quality | **PASS** | 253 Rust + 57 Python tests green; `cargo audit` clean (1 accepted transitive advisory); secret scan clean |
| 8 — Release | **BLOCKED (external)** | Needs: billing→merge PR #1→tag `v0.1.0`→Pages on gh-pages→`CARGO_REGISTRY_TOKEN`. All repo-side prep done. |

## Release-critical path (user actions)

1. GitHub billing unblocked → CI runs on PR #1 → merge
2. `git tag v0.1.0 && git push --tags` → release.yml builds 5-platform
   wheels + binaries; crates publish gated on `PUBLISH_CRATES` +
   `CARGO_REGISTRY_TOKEN`
3. Enable GitHub Pages on `gh-pages` → run
   `scripts/build_wheel_index.sh` → `pip install agentir --index-url
   https://creova-gif.github.io/agentir/simple/` works
4. File PEP 541 for PyPI `agentir` in parallel; set `PUBLISH_PYPI=true`
   when it clears

## Known accepted risks

- PyPI name squat (weeks to reclaim; interim index mitigates)
- `paste` transitive advisory (no fix upstream; monitor)
- Single-theme UI (deliberate; dark theme deferred)
- Site domain unchosen — OG image currently points at
  raw.githubusercontent post-merge

## What "released" means here

Open-core v0.1.0 = installable compiler + runtime + local console +
honest marketing site. Not a hosted service — no uptime, SLO, or
migration story is required for this release. Gate 8 flips to PASS the
day the tag lands and Pages serves the index.
