# YC Application Draft — AgentIR

Draft for the YC application. Answers use only committed evidence — run
IDs, repo paths, and measured numbers. `[FOUNDER]` marks fields only the
founder can fill. Nothing here is fabricated; where we lack evidence it
says so — that honesty is a strength with YC readers.

## Company

**Name:** AgentIR (`creova-gif/agentir` on GitHub — private until PR #1 merges)

**One-liner:** A compiler for agent tool calls — schemas become
token-mask artifacts served inside the decode loop, so invalid output
is unreachable rather than retried.

## Application answers

### What does your company do? What's the product?

Production LLM agents fail on structured output: a schema-violating tool
call is a burned turn, a retry loop, or a wrong downstream action. The
industry answer today is post-hoc validation — which spends the tokens
first and discovers the failure after.

AgentIR is an inference compiler. JSON Schema / Pydantic schemas compile
into `.air` artifacts — per-tokenizer token-mask finite-state machines —
that run inside the decode loop. Invalid tokens are unreachable, not
repaired. It is compile-time what xgrammar is at runtime — and our
measured overhead is at parity (0.89×–1.07×) on identical benchmarks.

The product extends beyond single schemas: **AW-IR** compiles an entire
multi-turn agent run — tool-call sequences, branching, cross-turn
KV-prefix graphs — into one versioned, inspectable, replay-verifiable
artifact.

### Who are your users?

Two, by design:

- **Agent product engineers** — teams shipping tool-calling agents whose
  reliability SLO is bounded by structured-output validity.
- **Inference/platform engineers** — serving teams on vLLM/SGLang who
  integrate at the logits layer and care about mask overhead, tokenizer
  bindings, and auditability.

### What are you measuring? (traction/evidence)

Pre-revenue, open-core; we measure what exists:

- **Parity benchmarks:** 29.3µs/step walk-table mask overhead,
  0.89×–1.07× vs xgrammar (run IDs `mistral32k_walk_table_v2`,
  `mask_compare_mistral32k_greedy_r5`); 0.53× on the 151k-vocab Qwen
  artifact (`qwen151k_walk_table_v2`). All committed in
  `benchmarks/results/` — replayable, not modeled.
- **Distribution readiness:** partner install path verified end-to-end
  (`scripts/verify_partner_install.sh` — wheel → compile → serve →
  doctor, clean venv PASS).
- **Pilot pipeline:** design-partner outreach tiers defined
  (`docs/business/DESIGN_PARTNERS.md`); target 3–5 named pilots before
  the batch starts.

### Why will this win?

Three compounding edges, each engineered not claimed:

1. **Compile-time vs runtime** — incumbent grammars enumerate masks per
   token at runtime. We move that work to compile time and ship a
   versioned, inspectable, cacheable artifact. Same results, different
   cost structure, and the artifact is auditable in a way runtime
   grammars aren't.
2. **The artifact IS the moat** — `.air` is a stable, hash-addressed
   contract bound to a tokenizer fingerprint. Skew fails loudly at
   load. Enterprise teams need exactly this: a grammar they can version,
   diff, sign, and audit — `docs/architecture/ARTIFACT.md`.
3. **AW-IR is uncontested ground** — single-schema masking is a
   component. Compiling whole agent *runs* (with replay-verified
   evidence records, CI-enforced) is a layer nobody else builds.
   Replication challenge documented in `docs/strategy/`.

### What do you understand that competitors don't?

That schema validity is a compile-time property, not a runtime
tax — and that the artifact, not the algorithm, is what enterprises
will pay for. vLLM/SGLang/xgrammar optimized the algorithm; nobody
made the grammar a versioned, distributable, auditable unit. We did.

### How will you make money?

Open-core: Apache-2.0 compiler + hosted enterprise runtime — VPC
deploys, signed artifacts, SLA, workload-specific optimization.
Committed direction targets $2k–$10k/mo enterprise
(`docs/business/BUSINESS_MODEL.md`, `OPEN_CORE_BOUNDARY.md`). WTP is
being validated with design partners now — no revenue claims we can't
back.

### Progress & timeline

- Compiler + artifact format + CLI + Python SDK: **shipped and tested**
  (253 Rust tests, 57 pytest, CI replay-verification)
- Local console + MCP server: implemented
- Distribution: release pipeline built (5-platform wheels, crates.io
  ready, PEP 503 index); PyPI name claim in flight
- Next 90 days: tag v0.1.0 → public repo → 3–5 design partners →
  Phase-4 native vLLM/SGLang integrations

### Founder questions — [FOUNDER]

- Who are the founders / equity split: `[FOUNDER]`
- Technical credentials / why you: `[FOUNDER — cite systems/PL
  background; the compiler-workspace rigor is self-evident in repo]`
- How did you get the idea / domain knowledge: `[FOUNDER — likely: hit
  structured-output failures operating agents in production]`
- How long have you worked on this: `[FOUNDER — repo history shows
  sustained single-author development]`
- How will you get users: `[FOUNDER — design-partner tiers + OSS
  distribution + inference-community integration are drafted; confirm
  personal channels]`

## Honest self-assessment (for our own submission decision)

**Strengths the app should lead with:** measured parity vs the
incumbent on committed run IDs; a real artifact format with real docs;
a 7-moat engineering mandate enforced in-repo; partner install path
already verified.

**Weaknesses to pre-empt:** pre-revenue and pre-pilot (mitigate by
submitting with named pilots in motion); solo founder signal; PyPI
distribution not yet live.

## Before submitting

1. Repo public + `pip install agentir` resolves (release critical path)
2. Two named pilots in flight — replace the pipeline bullet with names
3. `[FOUNDER]` fields filled
