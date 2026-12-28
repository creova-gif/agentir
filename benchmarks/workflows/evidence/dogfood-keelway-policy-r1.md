# Dogfood evidence — keelway-policy r1 (second captured Sorvex workflow)

Second user-zero dogfood record (after `dogfood-metricgate-interpret-r1`),
per `docs/memos/agentir-wedge-demand-evidence.md`.

## Run

- **run_id:** `dogfood-keelway-policy-r1`
- **workflow:** `benchmarks/workflows/keelway-policy.awir`
  (`keelway-evidence-policy` v0.1.0)
- **source:** real Pydantic `EvidencePolicy` schema exported via
  `model_json_schema()` from
  `pkgs/keelway-evidence/keelway_evidence/bundle.py`
  (keelway@708cfff9 — the evidence-bundle policy surface of the
  keelway-verify wedge); imported via `agentir awir import`, no PII
- **live execution:** qwen3.5:latest 9.7B nvfp4 via Ollama `/v1`
  (`response_format=json_schema`), 2026-12-23 — real
  OpenAI-compatible serving path, HTTP → provider generate →
  per-token mask check
- **result:** status `conformant`, 42 tokens mask-verified
  (`llm_step gen` → `tool_call issue_evidence_bundle` →
  `terminate done`)

## The three memo artifacts

| artifact | where |
|---|---|
| `.air` artifact | embedded in the awir doc
  (`schema_artifacts[0].artifact`); standalone export:
  `dogfood-keelway-policy-r1.air` |
| provenance record | `meta.provenance` + `meta.executions` in the
  awir doc; audit-trail export:
  `dogfood-keelway-policy-r1.jsonl` (`agentir awir
  export-evidence`) |
| `explain` output | `dogfood-keelway-policy-r1.explain.txt` — mask
  envelope at document start (439/151665 allowed; required keys
  starred: `bundle_id*`, `org_id*`) and mid-decode at the
  `"org_id"` value position (823 allowed,
  `expecting value for key "org_id": string` — the live model
  emitted a string, inside the envelope) |

## Replay verification

```bash
agentir awir run benchmarks/workflows/keelway-policy.awir \
  --tokenizer <qwen-tokenizer.json sha256:c0382117…87539> \
  --replay benchmarks/workflows/traces/keelway-policy-qwen35-evidencepolicy.txt
# gen → call → done, output conforms; re-encoded trajectory mask-checked
```

## Reproduction

```bash
# schema (from keelway worktree, EvidencePolicy.model_json_schema())
PYTHONPATH=pkgs/keelway-evidence python -c \
  "from keelway_evidence.bundle import EvidencePolicy; \
   import json; json.dump(EvidencePolicy.model_json_schema(), open('/tmp/evidence-policy.json','w'))"

# import → validate → live run → evidence
agentir awir import /tmp/evidence-policy.json --from json-schema \
  --name keelway-evidence-policy --tool issue_evidence_bundle \
  --tokenizer /tmp/qwen-tokenizer.json \
  --prompt "<task text in the awir doc>" \
  --out benchmarks/workflows/keelway-policy.awir
agentir awir validate benchmarks/workflows/keelway-policy.awir
agentir awir run benchmarks/workflows/keelway-policy.awir \
  --tokenizer /tmp/qwen-tokenizer.json \
  --model qwen3.5:latest --endpoint http://localhost:11434/v1 \
  --max-tokens 2048 --run-id dogfood-keelway-policy-r1 \
  --evidence-out /tmp/evidenced.awir
agentir awir export-evidence --out <this>.jsonl benchmarks/workflows/keelway-policy.awir
```

## What this proves (and what it doesn't)

Proves: a second, independent Sorvex workflow runs the same loop —
schema → compiled `.air` → live provider decode under mask →
conformant output → replayable, explainable, exportable trail. Two
real captured workloads now (metricgate + keelway), same pipeline —
the corpus is no longer a one-off. Still "user zero," not demand
evidence: the memo's 20-conversation quota is the demand test.
