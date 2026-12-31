# Design-Partner Readiness Audit — 2026-12-30

Method: every claim below was exercised live today, from a clean directory
and clean venv, using only what a partner would find — the GitHub Release,
the public wheel index, and the README. Nothing here is assumed.

## Score: 7 / 10 — the product is partner-grade; the adoption path is not

| Axis | Score | Verdict |
|---|---|---|
| Core functionality | 9/10 | Compile → inspect → explain → validate → audit → export all verified on the shipped binary |
| Reliability | 8/10 | 253 Rust + 57 Python tests green; CI replay-verifies committed traces; checksum-verified assets |
| Integrations | 7/10 | HF/vLLM/MLX/SGLang processor paths + MCP all real; no in-server native plugin (Phase 4) |
| Documentation | 7/10 | Strong architecture docs (artifact format, dialect, Python API, errors, threat model); install docs stale |
| Onboarding | 4/10 | **The first 10 minutes are mined.** See blockers B1–B4 |
| UX/UI | 7/10 | Console + playground work live; no dark theme; minor raw-traceback edges |
| Distribution | 6/10 | 3 of 4 channels live (release, crates.io, wheel index); the one partners try first (PyPI) is a landmine |

## What a partner can actually do today (verified)

- `gh release download v0.1.0` → sha256-verified binary → `doctor`, `compile`
  (real 197-state mask table, 100% coverage on Qwen2.5 151k vocab),
  `inspect` (full IR tree), `explain` (per-token allow/block with a real
  reason string), `validate`, `whoami`, `audit`.
- `pip install agentir --index-url https://creova-gif.github.io/agentir/simple/`
  → `agentir.compile(schema_json, tok)` → `MaskSession` →
  `AgentIRLogitsProcessor`. Verified end-to-end.
- `agentir-mcp` → real MCP handshake, 4 tools listed.
- `agentir-console` → playground page + live `/api/validate` JSON.
- `cargo install agentir-cli` → crates.io, live.
- AW-IR workflow docs + evidence-trail format exist and are specified.

## Critical blockers

**B1 — `pip install agentir` silently installs a fake (highest risk).**
On default PyPI the name resolves to the squatter's `0.0.0.dev0`
"Placeholder package name reservation" — it *imports successfully* and
exposes only a `hello` stub. A partner's most natural first command
appears to work and delivers nothing. PEP 541 claim filed
(pypi/support#13793) but transfer is weeks out. Until then, every
install instruction a partner sees must carry the `--index-url` flag
and a warning, or evaluators will silently bounce off a fake.

**B2 — The site's front door is the package index, not the product.**
`creova-gif.github.io/agentir/` serves a monospace stub. The real
15-page site works only under `/site/` (`/site/index.html` → 200,
`/docs.html` → 404 at the expected URL). A partner following the repo
link lands on a stub page.

**B3 — README install section is one release behind reality.**
It instructs `cargo install --path` from a clone and maturin builds;
it does not mention `cargo install agentir-cli`, the release binaries,
or the Pages wheel index. Every partner rediscovers build-from-source
the hard way.

**B4 — No guided first-run.** Every path requires a `tokenizer.json`
fetched manually from HuggingFace (~7 MB, and the partner must know
which repo file). Nothing ships a bundled tokenizer or a
`agentir doctor --fetch-tokenizer`-style helper. First-value requires
external knowledge we never state plainly.

## Non-blocking gaps (fix soon, not gating)

- `agentir-mcp` reports `serverInfo.version = 1.30.0` (the MCP lib's
  version), not 0.1.0 — confusing when verifying an install.
- `agentir.compile` requires a JSON *string*; passing a dict raises a
  raw `TypeError`. Accept dict or raise a typed error.
- `agentir-console` dies with a traceback on port-in-use.
- Bare `agentir` crate name on crates.io is unclaimed (install is
  `cargo install agentir-cli`).
- No dark theme (deliberate defer); 4 of 5 blog posts still Draft;
  no in-server vLLM/SGLang plugin (logits-processor path only).

## Prioritized actions

**P0 — this week (all mechanical):**
1. Restructure `gh-pages`: site at root, index stays under `/simple/`.
2. Rewrite README §Install to lead with the three live channels +
   explicit PyPI landmine warning; same warning on site install docs.
3. Write `docs/business/DESIGN_PARTNER_GUIDE.md` — a 15-minute
   evaluation path: install → tokenizer → compile → integrate → evaluate.
4. Fix `serverInfo.version` → 0.1.0; `compile()` accepts dict;
   friendly port-in-use error.

**P1 — before first partner call:**
5. Bundle a small tokenizer or add `agentir doctor --fetch-tokenizer`.
6. One recorded walkthrough (repo GIF or 3-min video) of the P0 path.

**P2 — external clocks:**
7. PyPI PEP 541 transfer → set `PUBLISH_PYPI=true` → next tag.
8. Domain decision for the site (Pages works meantime).

## Bottom line

A partner who is *walked through* the working install path gets a real,
verifiable product in under 15 minutes. A partner who follows their own
instincts hits a fake PyPI package, a stub landing page, and a
build-from-source README — in that order. Fix the three front doors and
this is ready to put in front of design partners.
