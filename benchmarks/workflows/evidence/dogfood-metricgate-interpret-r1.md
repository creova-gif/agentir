# Dogfood evidence — metricgate-interpret r1 (user zero)

User-zero dogfood record per `docs/memos/agentir-wedge-demand-evidence.md`
("one real Sorvex agent workflow run end-to-end through AW-IR; capture the
.air artifact, provenance record, and `explain` output").

## Run

- **run_id:** `dogfood-metricgate-interpret-r1`
- **workflow:** `benchmarks/workflows/metricgate-interpret.awir`
  (`metricgate-interpret` v0.1.0, `doc_fingerprint` 253d348762287719)
- **source:** real Pydantic `MetricQuery` schema exported from
  `metricgate/src/metricgate/schema.py` (metricgate@f3beacd, `interpret.py`
  E9 NL→governed-DSL proposer surface); imported via `agentir awir import`,
  no PII
- **live execution:** qwen3.5:latest 9.7B nvfp4 via Ollama 0.40.22
  `POST /v1/chat/completions` (`response_format=json_schema` strict),
  2026-12-16 — real OpenAI-compatible serving path, HTTP → provider
  generate → per-token mask check
- **result:** status `conformant`, 17 tokens mask-verified
  (`llm_step gen` → `tool_call governed_metric` → `terminate done`)

## The three memo artifacts

| artifact | where |
|---|---|
| `.air` artifact | embedded in the awir doc (`schema_artifacts[0].artifact`,
  hash `a42a9576e42324a6`); standalone export:
  `dogfood-metricgate-interpret-r1.air` |
| provenance record | `meta.provenance` in the awir doc (cites
  metricgate@f3beacd + live provider env); audit-trail export:
  `dogfood-metricgate-interpret-r1.jsonl` (`agentir awir
  export-evidence` — one `agentir-exec/0.1` record, event-level
  `output_hash`es, generator endpoint pinned) |
| `explain` output | `dogfood-metricgate-interpret-r1.explain.txt` — mask
  envelope at document start (448/151665 tokens allowed) and at
  the mid-decode position after `"Monthly Recurring Revenue"`
  (462 allowed, position `expecting ',' or ']'`; the live model
  emitted `]` — inside the envelope) |

## Replay verification

```bash
agentir awir run benchmarks/workflows/metricgate-interpret.awir \
  --tokenizer <qwen-tokenizer.json sha256:c0382117…87539> \
  --replay benchmarks/workflows/traces/metricgate-qwen35-metricquery.txt
# gen → call → done, output conforms; re-encoded trajectory mask-checked
# (also exercised by the bench CI job on every run)
```

Tokenizer pinned by sha256 (`c0382117ea329cdf097041132f6d735924b697924d6f6fc3945713e96ce87539`,
Qwen2.5-0.5B-Instruct `tokenizer.json` from Hugging Face — the artifact's
vocab fingerprint `3a91ff35e669538e` binds to it).

## Commands used to produce this bundle

```bash
# .air export (from the embedded schema_artifacts entry)
python3 -c "import json; d=json.load(open('benchmarks/workflows/metricgate-interpret.awir')); \
  json.dump(d['schema_artifacts'][0]['artifact'], open('dogfood-metricgate-interpret-r1.air','w'))"

# explain captures
agentir explain dogfood-metricgate-interpret-r1.air --tokenizer /tmp/qwen-tokenizer.json
agentir explain dogfood-metricgate-interpret-r1.air --tokenizer /tmp/qwen-tokenizer.json \
  --prefix $'{\n  "metrics": [\n    "Monthly Recurring Revenue"'

# evidence export
agentir awir export-evidence --out dogfood-metricgate-interpret-r1.jsonl \
  benchmarks/workflows/metricgate-interpret.awir
```

## What this proves (and what it doesn't)

Proves: a real Sorvex workflow ran end-to-end — schema → compiled `.air` →
live provider decode under mask → conformant output → replayable,
explainable, exportable evidence trail. This is "user zero," not demand
evidence: no external builder, no WTP signal. The 20-conversation quota in
the same memo is what tests demand (kill criterion: <3 of 20 by
2027-01-08).
