# Product Audit — AgentIR

Audit date: 2026-12-28 · branch `devin/design-audit-20261220` · method:
full-tree inspection + CLI verification + test runs + pattern sweeps.

## What the product is (verified, not aspirational)

AgentIR compiles JSON Schema / Pydantic tool schemas into `.air`
artifacts — per-tokenizer token-mask FSMs served at decode time so invalid
tokens are unreachable rather than retried. The strategic wedge is the
Agent Workflow IR (AW-IR): a compilable artifact for an entire multi-turn
agent run. Source of truth: `PRODUCT.md`, `PROJECT_SPEC.md`,
`docs/product/MASTER_PLAN.md`.

## Verified-real functionality

| Surface | Evidence |
|---|---|
| Compile → inspect → explain → serve pipeline | `verify_partner_install.sh` end-to-end PASS in clean venv; 253 Rust tests |
| Mask-mask decode integration | HF/MLX/vLLM/SGLang logits processors; parity measured vs xgrammar (`benchmarks/results/` — 20 committed run artifacts) |
| Local console | Real runs/artifacts/ledgers over loopback; no fake metrics — every number traces to a ledger or run record |
| AW-IR executor | ADR-0002; CI replay-verifies committed replays and real-model traces |
| CLI surface | `compile, inspect, explain, serve, run list, audit, doctor` — all functional |

## Fake/placeholder sweep results (2026-12-28)

Patterns swept: TODO, FIXME, MOCK, DEMO, PLACEHOLDER, HARDCODED,
TEMPORARY, SAMPLE, STATIC, SIMULATED across production paths
(`crates/`, `python/agentir/`, `ui/`, `site/`).

- **Findings: none in production paths.** Test fixtures, benchmark
  corpora, and replay traces legitimately contain sample data — kept.
- `FirstAllowedGen` demo generator: honestly labeled as a demo — kept.
- `healthcheck` endpoint: trivial real stub — kept.
- Dead `.stub` CSS rule removed from `site/assets/site.css` (fixed).
- Blog: one real post (`site/blog/air-artifact-format.html`), four
  others marked **Draft** and unlinked — no fabricated dates (fixed earlier).

## Unslop check (design surfaces)

- No arbitrary gradients, glassmorphism, decorative blobs, or fake charts
  found in `ui/assets/console.css`, `site/assets/site.css`, or page HTML.
- `impeccable measure align` and `measure optical`: **0 findings** on all
  pages after the polish pass (`.badge--run-partial` glyph offset,
  `.notice` border compensation).
- Brand drift fixed: all 14 nav-brand SVGs unified to the canonical
  2×2 mask-lattice mark per `BRAND_GUIDELINES.md`.
- A11y gap fixed: site-wide `:focus-visible` ring added (WCAG 2.2 AA).

## Security & supply chain

- `cargo audit`: clean; only RUSTSEC-2024-0436 (`paste` unmaintained,
  transitive, no active vulnerability) — accepted risk, monitored.
- Secret scan (strict patterns + high-entropy spot check): **zero hits**.
- Console binds loopback only — verified in `python/agentir/console/`.
- `.air` sha256 documented as integrity-not-authenticity (blog post + docs).

## Honest gaps (not hidden)

1. **Phase-4 native runtime integrations** (vLLM/SGLang plugin hooks into
   serving stacks) are not yet landed — logits processors exist; in-server
   integration is forward work. `plugins/` is a gitignored local cache,
   not shipped code.
2. **PyPI `agentir` name is squatted** — interim PEP 503 index planned;
   PEP 541 claim is weeks out.
3. **No production deployment** — console is local-first by design; site
   deploy target undecided.
4. **No dark theme** — single light theme, consistent with brand; logged
   as a design-system gap, not a defect.
5. **Blog content** — one real post; remaining four are Draft-marked
   placeholders pending real writing.

## Verdict

Gate 1 (product completeness): **PASS for v0.1 open-core scope** —
every advertised feature works end-to-end; nothing user-facing is faked.
The product is real, local-first, evidence-cited, and installable. The
remaining distance to "shipped" is distribution plumbing (tag, Pages,
tokens), all external to the codebase.
