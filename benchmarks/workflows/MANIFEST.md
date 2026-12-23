# AW-IR workflow corpus — manifest

First benchmark dataset for moat-B (proprietary resources): committed
workflow documents with provenance, covering the supported schema
fragment and executor paths. **Synthetic, hand-authored — no PII, no
customer data** — except `metricgate-interpret.awir`, the first
*captured* workload: a real Sorvex Labs schema executed against a real
provider (see its row). A real design-partner corpus replaces/extends
this; provenance fields distinguish synthetic from captured workloads.

## Generation

```bash
python3 benchmarks/workflows/build_corpus.py   # regenerates *.awir deterministically
```

Each doc embeds its compiled `.air` artifact + `sha256` content hash
(`agentir.hash_artifact`). Regeneration is byte-deterministic given the
same agentir build.

## Contents

| doc | nodes | exercises | verified |
|---|---|---|---|
| `invoice-audit.awir` | llm_step → tool_call → terminate | nested object + array-of-object + enum + integer schema | `awir validate` + replay (63 tokens, mask-checked) |
| `kv-handoff.awir` | 2×llm_step → tool_call → terminate | shared `kv_prefix` across steps (PrefixCache hit path) | `awir validate` + multi-step replay (12+5 tokens, mask-checked; prefix miss→hit verified live) |
| `order-lookup.awir` | llm_step → tool_call → terminate | enum + integer fields; single-step replay conformance | `awir validate` + replay (20 tokens, mask-checked) |
| `../examples/support-triage.awir` | llm_step → tool_call → terminate | reference workflow (kept in examples) | `awir validate` + `--replay` e2e |
| `metricgate-interpret.awir` | llm_step → tool_call → terminate | **captured**: real Pydantic `MetricQuery` schema (nested anyOf unions), imported via `awir import`, tokenizer-bound | `awir validate` + live provider run (17 tokens, mask-verified, Ollama qwen3.5) + replay |
| `keelway-policy.awir` | llm_step → tool_call → terminate | **captured**: real Pydantic `EvidencePolicy` schema (required-key + string-array fields), keelway@708cfff9, imported via `awir import`, tokenizer-bound | `awir validate` + live provider run (42 tokens, mask-verified, Ollama qwen3.5) + replay |

Replays in `replays/` are compact JSON — see the fidelity note below.

## `evidence/` — dogfood records

| bundle | run | contents |
|---|---|---|
| `evidence/dogfood-metricgate-interpret-r1.{md,air,jsonl,explain.txt}` | `dogfood-metricgate-interpret-r1` (2026-12-16, user-zero Sorvex dogfood) | evidence note, standalone `.air` export, `awir export-evidence` JSONL trail, `explain` mask-envelope captures |
| `evidence/dogfood-keelway-policy-r1.{md,air,jsonl,explain.txt}` | `dogfood-keelway-policy-r1` (2026-12-23, second captured Sorvex workflow) | same bundle shape |

## `traces/` — real-model decode trajectories

`traces/` holds trajectories emitted by a **real model under live
decode-time constraint** (`benchmarks/decode_time.py --save-trace`),
not synthetic replays. Each `.txt` is the exact emitted document
substring — whitespace preserved — that `awir run --replay` re-encodes
and mask-checks token by token.

| trace | mode | tokens mask-checked |
|---|---|---|
| `qwen-greedy.txt` | baseline prompt + schema hint | 14 |
| `qwen-adversarial.txt` | `--adversarial` (no schema in prompt) | 24 — incl. `\n`/indent whitespace |
| `qwen-strict.txt` | `--strict` (vacuous-whitespace masked) | 14 |
| `qwen35-ollama-jsonschema.txt` | live Ollama `/v1` serving path | 26 |
| `metricgate-qwen35-metricquery.txt` | live Ollama `/v1` serving path, real MetricQuery schema | 17 — pretty-printed JSON |
| `keelway-policy-qwen35-evidencepolicy.txt` | live Ollama `/v1` serving path, real EvidencePolicy schema | 42 — pretty-printed JSON |

- Provenance (qwen-* traces): Qwen2.5-0.5B-Instruct, greedy, float32,
  M-series CPU, 2026-12-11 (`decode_time.py` docstring pins env).
- Provenance (`qwen35-ollama-jsonschema.txt`): qwen3.5:latest 9.7B nvfp4
  via Ollama 0.40.22 `/v1/chat/completions`, `response_format=json_schema`
  strict, `awir run --model qwen3.5:latest --endpoint
  http://localhost:11434/v1 --max-tokens 2048`, 2026-12-16 — the real
  OpenAI-compatible serving path end-to-end (HTTP → provider generate →
  re-encode → per-token mask check). Note the provider budget must cover
  the model's reasoning tokens; 64 starved it into empty `content`.
- Companion doc `person-card.awir`: `agentir awir import
  /tmp/person-schema.json --from json-schema --tokenizer
  qwen-tokenizer.json` (schema mirrors `decode_time.py:SCHEMA`).
- Provenance (`metricgate-qwen35-metricquery.txt` + `metricgate-interpret.awir`):
  qwen3.5:latest via Ollama `/v1/chat/completions`,
  `response_format=json_schema`, `awir run --model qwen3.5:latest
  --endpoint http://localhost:11434/v1 --max-tokens 4096`, 2026-12-18,
  run `dogfood-metricgate-interpret-r1`. Schema is MetricGate's real
  `MetricQuery` (`metricgate/src/metricgate/schema.py` @ f3beacd) — the
  E9 interpret-proposer contract, exported via `model_json_schema()`.
  First dogfood of a real Sorvex workflow; note the emitted document is
  pretty-printed and replays cleanly under Qwen vocab (same boundary as
  the adversarial trace).
- The adversarial trace is pretty-printed JSON — its `\n`+indent
  tokens decode to real whitespace and feed/replay cleanly, marking the
  boundary of the `▁`-decode limitation below (Qwen never emits a
  lone-decode-empty whitespace marker here).
- Regenerate: `python3 benchmarks/decode_time.py <model_dir>
  [--adversarial|--strict] --save-trace=benchmarks/workflows/traces/<name>.txt`.

## Verification commands

```bash
agentir awir validate benchmarks/workflows/<doc>.awir
agentir awir run benchmarks/workflows/<doc>.awir \
  --tokenizer <tokenizer.json> --replay benchmarks/workflows/replays/<doc>.json
```

## Fidelity note: standalone whitespace-marker tokens

Replays must be **compact JSON** (no insignificant whitespace) — and
this is a measured limitation, not a stylistic choice: Mistral BPE can
emit a standalone `▁` (space-marker) token whose *solo* `decode()`
yields `""`, so `HfVocab::text(id)` is `None` and the token is
permanently masked (`feed_ids` → `BackendFailure`). Insignificant
whitespace inside a *decodable* token (e.g. `"␣"`-prefixed pieces that
joint-decode to ` x`) feeds fine — the lexer skips it in `State::Clean`
and terminates `Num` on it.

Consequence: under decode-time constraint a model is steered to compact
JSON (always spec-valid); under client-side verify, a replay/provider
document containing a standalone space-marker token reads as a
violation/failure rather than a whitespace cosmetic. Recorded as a v0
limitation — candidate fix: treat `None`-text tokens whose joint decode
contributes only whitespace as no-ops (requires decode context, so it's
a feed-level fix, not a mask-level fix).
