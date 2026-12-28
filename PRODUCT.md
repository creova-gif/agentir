# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Users

Two primary users, designed for equally:

- **Inference/platform engineers** — serving teams running vLLM/SGLang who
  integrate at the logits layer. They evaluate mask overhead, tokenizer
  bindings, table coverage, and auditability.
- **Agent product engineers** — builders shipping tool-calling agents who
  need structured output to be valid on the first pass. They need a fast
  path: schema in → compiled artifact → valid calls out.

## Product Purpose

AgentIR compiles JSON Schema / Pydantic tool schemas into `.air` artifacts —
token-mask FSMs served at decode time — so schema validity is a property of
the decode loop, not a post-hoc check. The primary wedge is the Agent
Workflow IR (AW-IR): a compilable artifact for an entire multi-turn agent
run; single-schema masks are a component, not the product.

North-star metric: **cost per successfully completed, fixed task**
(including failed attempts and retries). Invocation-level metrics are
diagnostic only.

Success right now: **developer adoption** — pip installs, GitHub traction,
quickstart completion — ahead of the commercial push.

## Positioning

Compiled, versioned, inspectable grammar artifacts vs. runtime-interpreted
grammars. Mechanisms a neighbor could not truthfully copy without the same
compiler:

- The tokenizer fingerprint binding — a bound artifact can never be
  silently served by the wrong vocabulary; version skew fails loudly at
  load (`TokenizerMismatch`).
- The mask table as optimization cache, never a correctness dependency —
  misses fall back to live compute, and partial coverage is serialized
  honestly (`explored`/`frontier`/`skipped_exact`/`budget_exceeded`).
- Evidence-backed everything: benchmark numbers cite run IDs and pinned
  env manifests; unbuilt capabilities are labeled previews, never rendered
  as operational.

## Operating Context

- CLI (`agentir compile/inspect/explain/serve/bench/doctor/whoami/export/
  audit/run list`), packaged local console (`python -m agentir.console`,
  loopback-only, no telemetry), Python integrations (HF/MLX/vLLM/SGLang
  logits processors), `agentir-mcp` MCP server.
- Workspace: an artifacts dir with append-only `runs.jsonl` / `audit.jsonl`
  ledgers; every console capability names its CLI equivalent.
- Evaluation posture: baselines are optimized paths (xgrammar/vLLM/SGLang
  structured), never vanilla-only; synthetic/lab/production results are
  labeled separately.

## Capabilities and Constraints

Confirmed: schema→artifact compile (portable or tokenizer-bound), mask
table precompute with honest coverage reporting, `explain` per-token
reasons, workspace export bundles, audit/run ledgers, 2 GiB artifact
quota with atomic publishes, drift-guarded packaged assets.

Commercial direction is committed: **open-core compiler + hosted
enterprise runtime** (spec targets $2k–$10k/mo); the site pricing tiers
are labeled previews of that intent. Willingness-to-pay itself is
unvalidated — venture thesis marks it "no evidence yet" pending
design-partner conversations.

Explicitly undecided: repo visibility, PyPI/crates publishing accounts +
secrets, the `agentir.dev` domain, `v0.1.0` tag timing. Hosted-phase
features (auth, orgs, billing, invites) exist as labeled design previews.

## Brand Commitments

Name: AgentIR (a Sorvex Labs product). Canonical mark: the 2×2
mask-lattice — amber top-left cell `#E8930C`, three neutral `#D7DBDF`
cells, `rx=2` (BRAND_GUIDELINES.md is binding). Signal amber is the sole
chromatic accent; JetBrains Mono carries all code, metrics, and CLI
strings.

Voice: honest engineering — precise, evidence-citing, comfortable saying
what something does *not* do (e.g. the artifact self-hash is "integrity,
not authenticity"). Never fabricate logos, testimonials, or numbers.

## Evidence on Hand

- `benchmarks/RESULTS.md` + `benchmarks/results/` run JSONs — measured
  numbers cited by name: `mistral32k_walk_table_v2` (29.3µs, 0.89×
  vs xgrammar), `mask_compare_mistral32k_greedy_r5` (37.3µs, 1.07×),
  `qwen151k_walk_table_v2` (0.53×), artifact dedupe 36.9MB → 1.5MB.
- `docs/architecture/ARTIFACT.md`, `MASK_TABLE.md` — implemented spec
  docs the site/blog cite directly.
- Absent (do not fabricate): testimonials, customer logos, named case
  studies, production deployment claims, verified `agentir.dev` domain.

## Product Principles

1. **Evidence over assertion** — metrics cite run IDs; unbuilt is labeled
   preview; "no evidence yet" is an acceptable answer.
2. **Compile-time verification, decode-time speed** — slow work moves off
   the hot path; correctness never depends on a cache.
3. **Local-first, export-always** — loopback console, no telemetry;
   deletion means deleting the directory.
4. **Loud failure, never silent skew** — fingerprint bindings, version
   checks, serialized coverage fields.
5. **Serve both sides of the handoff** — infra depth and builder speed in
   parallel; the console shows the receipts behind the site's claims.

## Accessibility & Inclusion

WCAG 2.2 AA is mandated by `ACCESSIBILITY.md` and repo governance: visible
focus on every interactive element, no color-only meaning (status = color
+ glyph + text), reduced-motion support.
