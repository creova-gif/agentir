# AgentIR — Fundraising Brief (pre-seed)

One page. Send with a live repo link once public.
As of 2026-12-27 — every number cites a run ID or repo path.

## Problem

Production agents fail on structured output. A tool call with a
schema violation isn't a syntax error to the agent — it's a burned
turn, a retry loop, a wrong action downstream. Post-hoc validation
catches the failure *after* the tokens are spent.

## What we built

AgentIR is an inference compiler: JSON Schema / Pydantic schemas compile
into `.air` artifacts — token-mask FSMs bound to a specific tokenizer
vocabulary — served inside the decode loop. Invalid tokens are
unreachable, not repaired. The wedge extends to **AW-IR**: a compilable
artifact for an entire multi-turn agent run (tool-call sequences,
branching, cross-turn KV-prefix graphs).

## Evidence (measured, not modeled)

- Mask overhead **29.3µs/step** walk-table path, **37.3µs** greedy
  compare — **0.89×–1.07× vs xgrammar** (parity, on committed run IDs
  `mistral32k_walk_table_v2`, `mask_compare_mistral32k_greedy_r5`)
- **0.53×** walk-table vs xgrammar on the 151k-vocab Qwen artifact
  (`qwen151k_walk_table_v2`)
- Tokenizer-fingerprint binding: version skew fails loudly at load,
  never silently mid-generation
- Rust workspace + PyO3 wheel + local console; 57 pytest + ~250 cargo
  tests; spec-driven docs (`docs/architecture/`)

## Why now

Structured generation moved from research nicety to production SLO —
agents issue typed tool calls every step. Incumbent grammars compute
masks at runtime per token; we move the enumeration to compile time and
ship it as a versioned, inspectable, cacheable artifact.

## Business model

Open-core (Apache-2.0 compiler) + hosted enterprise runtime —
VPC deploys, signed artifacts, SLA, workload-specific optimization.
Committed direction (spec targets $2k–$10k/mo enterprise); WTP being
validated with design partners now — we do not claim revenue evidence
we don't have.

## Moats (7-moat engineering mandate, `moat_register.yaml`)

Process power (compiler + canonical-state enumeration IP), proprietary
benchmarks with pinned env manifests, switching costs via artifact
provenance ledgers, counter-positioning vs runtime-grammar engines.

## Team / status

Solo technical founder; full product surface shipped pre-launch (CLI,
console, Python integrations, MCP server, site with honest evidence).
Pre-launch: repo opening, PyPI/crates publish, design-partner pilots.

## Ask

Pre-seed — target size and instrument TBD before sending. Use of funds:
runtime integrations (vLLM/SGLang hot path), pilot→production
conversions, first infra hire.

Contact: hello@agentir.dev · github.com/creova-gif/agentir
