# Launch Checklist — v0.1.0

Ordered, each step unblocks the next. Human-side items marked **[you]**,
codeable items marked **[devin]**. Status as of 2026-12-27.

## 1. Registry names — decision made: keep `agentir`, ship in days

| Registry | Name | Status |
|---|---|---|
| PyPI | `agentir` | **squatted** (`0.0.0.dev0` placeholder, no author). PEP 541 reclamation takes weeks — parallel track, not a blocker |
| GitHub Release wheels + Pages index | `agentir` | **chosen launch path** — `pip install agentir --index-url https://creova-gif.github.io/agentir/simple/` works on day one, real name, no PyPI needed |
| crates.io | `agentir`, `agentir-cli`, `agentir-core` | **all free** |

## 2. Accounts & setup — **[you]**

- [ ] GitHub billing/spending limit — **all release jobs need runners**
      (CI + Vercel blocked on the same flag)
- [ ] Repo Settings → Pages → source `gh-pages` branch (created in §3)
      — hosts the pip index at `creova-gif.github.io/agentir/simple/`
- [x] crates.io account → API token → repo secret `CARGO_REGISTRY_TOKEN` — agentir-core + agentir-cli 0.1.0 live
- [ ] Repo variables: `PUBLISH_CRATES=true` (leave `PUBLISH_PYPI` unset
      until the name is reclaimed)
- [ ] pypi.org account → open PEP 541 issue at pypi/pypi-support citing
      the `0.0.0.dev0` squat — when it clears, configure trusted
      publishing (`pypi` environment) + set `PUBLISH_PYPI=true`

## 3. Ship — **[you tag, devin builds index]**

- [ ] Merge PR #1 → main
- [ ] `git tag v0.1.0 && git push origin v0.1.0` → release.yml builds
      5-platform CLI binaries + 5 wheels + sdist + GitHub Release +
      crates.io publish
- [ ] **[devin]** `bash scripts/build_wheel_index.sh v0.1.0 wheel-index`
      → push `wheel-index/` to `gh-pages` → verify
      `pip install agentir --index-url https://creova-gif.github.io/agentir/simple/`
      in a clean venv (`scripts/verify_partner_install.sh`)

## 4. Install copy — **[devin]**

- [ ] README / site / llms.txt / docs: install line =
      `pip install agentir --index-url https://creova-gif.github.io/agentir/simple/`
      (index.html button, quickstarts). Per-platform wheel URLs also
      listed for direct download.

## 5. Post-launch — **[devin drafts, you send]**

- [ ] Show HN post (drafted once tag exists)
- [ ] Design-partner outreach wave 1 (DESIGN_PARTNERS.md tier 1) —
      wheel-sharing already verified via `verify_partner_install.sh`
- [ ] NVIDIA Inception application (needs public repo)
- [ ] YC S27 application — on-time deadline **Feb 22, 2027 8pm PT**;
      rolling review, earlier = better
- [ ] Heavybit typeform (rolling)
