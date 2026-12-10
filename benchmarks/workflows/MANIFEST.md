# AW-IR workflow corpus — manifest

First benchmark dataset for moat-B (proprietary resources): committed
workflow documents with provenance, covering the supported schema
fragment and executor paths. **Synthetic, hand-authored — no PII, no
customer data.** A real design-partner corpus replaces/extends this;
provenance fields distinguish synthetic from captured workloads.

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
| `kv-handoff.awir` | 2×llm_step → tool_call → terminate | shared `kv_prefix` across steps (PrefixCache hit path) | `awir validate`; prefix-hit path covered by `awexec` unit tests |
| `order-lookup.awir` | llm_step → tool_call → terminate | enum + integer fields; single-step replay conformance | `awir validate` + replay (20 tokens, mask-checked) |
| `../examples/support-triage.awir` | llm_step → tool_call → terminate | reference workflow (kept in examples) | `awir validate` + `--replay` e2e |

Replays in `replays/` are compact JSON — see the fidelity note below.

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
