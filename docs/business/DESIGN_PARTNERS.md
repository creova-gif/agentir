# Design Partner Program — AgentIR

Status: active (2026-12-27). Purpose: validate willingness-to-pay (the
venture thesis's open question) and produce the install/pilot evidence the
YC application and pre-seed raise need.

## What a partner gets

- Free compiled `.air` artifacts for their schemas during the pilot
- Direct integration support (HF/MLX/vLLM/SGLang logits-processor paths)
- Roadmap input — pilot feedback shapes Phase 4 runtime integrations
- A named case study *only with written permission* — no fabricated
  endorsements, ever

## What we ask

1. A real production schema (or a representative subset) to compile
2. One 30-minute integration call
3. A 2–4 week pilot: run our masks on their decode path, share
   validity/latency observations
4. Honest feedback — "this didn't help" is a valid pilot outcome and
   worth more than politeness

## Install path (verified 2026-12-27, `scripts/verify_partner_install.sh`)

- **Python + console:** `pip install agentir-0.1.0-*.whl` → `import
  agentir` → `compile_artifact` → `agentir-console` — works in a clean
  venv, no repo checkout
- **CLI:** `cargo install --path crates/agentir-cli --locked` from a
  collaborator-visible checkout → `agentir doctor` → `compile` →
  `inspect` — verified end to end
- Pre-PyPI access: GitHub collaborator invite + the wheel from
  `target/wheels/` (macOS arm64; build per-platform with
  `maturin build --release`)

## Target list — direct outreach

Names are public ecosystem contacts, reached through public channels.
No relationship is implied; this is a cold-outreach map.

### Tier 1 — teams that *feel* the pain (agent products with structured output)

| Who | Why them | Channel |
|---|---|---|
| Cognition (Devin) | Multi-step agent runs where invalid tool calls cost entire sessions; we dogfood the adjacent problem | X/LinkedIn eng outreach, warm via SF network |
| Anysphere (Cursor) | Agent mode issues structured tool calls at massive scale | Eng/X outreach |
| Sourcegraph (Amp) | Coding agent on production stacks | Eng/X outreach |
| All Hands AI (OpenHands) | OSS agent — can pilot publicly, co-visible evidence | GitHub Discussions, Discord |
| Continue / Aider communities | OSS agent tooling, fast feedback cycles | GitHub, Discord |
| Support-agent startups (Sierra/Decagon/Maven class) | JSON tool-call validity is their production SLO | Founder-to-founder |

### Tier 2 — infrastructure buyers (serve structured output at scale)

| Who | Why them | Channel |
|---|---|---|
| Baseten, Fireworks AI, Together AI, Modal, DeepInfra | Run guided decoding for many tenants; mask overhead is their margin | Eng outreach, their OSS repos |
| vLLM maintainers | Integration surface for the real hot path (Phase 4) | vLLM Slack, GitHub Discussions |
| SGLang / LMSYS | Radix-cache + constrained decode — most natural deep integration | SGLang Slack, GitHub |
| xgrammar / MLC-LLM team | Grammar-engine incumbents; benchmark comparison partners, potential integrators | GitHub, MLC community |
| dottxt (Outlines) | Structured-generation veterans; research-grade feedback | GitHub, X |

### Tier 3 — distribution + credibility

| Who | Why | Channel |
|---|---|---|
| NVIDIA Inception | GPU credits, GTM support, zero equity | nvidia.com/startups application |
| HF community / Hub | tokenizer.json is our binding input — visibility where our users already are | HF forums, Hub org |
| YC alumni reviewers | App review before submission | YC alumni network, Bookface |
| Heavybit | Devtools-specialist investor — rolling application doubles as partner lead-gen | heavybit.typeform.com |

## Outreach copy (edit per recipient; keep it under 90 words)

> Subject: compile your tool-call schema into a decode-time mask
>
> We built AgentIR: an open-core compiler that turns JSON Schema into a
> per-tokenizer token-mask artifact (`.air`) served inside the decode
> loop — invalid tool-call tokens become unreachable instead of
> retried. Mask overhead is measured at ~29µs/step on Mistral-32k
> vocab, at parity with xgrammar on our published runs.
>
> Would you give us one real schema to compile? 30 minutes, free
> artifact, honest verdict. If it doesn't help we'll say so.

Honesty rules for outreach: only numbers in `benchmarks/RESULTS.md`;
say "pilot," not "customer"; the xgrammar comparison cites
`mask_compare_mistral32k_*` run IDs if asked.
