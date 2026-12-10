# Benchmark results — mask-step latency vs XGrammar

Harness: `benchmarks/mask_compare.py`. Both engines run an identical
deterministic pseudo-random walk over the allowed-token set (same
schema, same Mistral-7B-v0.1 tokenizer.json, vocab 32,000, 512 steps ×
5 repeats = 2,560 timed steps per engine). Per-step time includes
Python binding + bitmask→numpy unpack overhead for **both** sides —
it is end-to-end cost as an integrator experiences it.

Schema: `examples/tool_call.schema.json` (enum name + nested arguments
object — the agent tool-call shape).

Environment: Apple Silicon (M-series), macOS, Python 3.11 (anaconda),
agentir built `maturin develop --release`, xgrammar 0.2.9 (prebuilt),
transformers 5.27, tokenizers 0.23.3, torch present.

## Headline numbers (release build)

| engine | path | mean µs/step | p50 µs/step | p95 µs/step | p99 µs/step |
|---|---|---|---|---|---|
| agentir | `.air` + mask table (231 states, 100% enum coverage) | 12,056 | 15,737 | 20,148 | 56,199 |
| agentir | live compile, no table | 11,847 | 15,588 | 19,529 | 59,445 |
| xgrammar | `compile_json_schema` + `GrammarMatcher` | 45.3 | 33.3 | 64.3 | 151.7 |

Init (one-time): agentir session open ≈ 55 ms; xgrammar
compile_json_schema ≈ 4–8 ms + TokenizerInfo ≈ 45–80 ms.

Raw JSON: `results/mask_compare_mistral32k_table_r1.json`,
`results/mask_compare_mistral32k_release_r3.json`.

## Reading the numbers honestly

1. **xgrammar is ~265× faster on mean in this workload.** Do not quote
   a win from this table — there isn't one yet.

2. **The gap is a tail-latency cliff, not uniform slowness.** Component
   probe (same trajectory, per-call timing): `mask_words()` p50 ≈
   **0.7 µs** on table hits; `feed_ids` p50 ≈ 0.4 µs. The mean is
   destroyed by `compute_mask` fallback: ~56% of walk steps exceeded
   1 ms (max ≈ 590 ms). Table hits are *faster* than xgrammar's
   ~2–5 µs native fill; misses are ~3 orders of magnitude worse.

3. **Probable root cause (unverified):** the runtime `canonical_key`
   produces keys the 231-state enumeration never enqueued — either the
   quotient merges states with equal masks but divergent futures
   (under-coverage), or pending-lexeme states reachable at runtime are
   absent from enumeration. `coverage()=100%` counts the enumerator's
   own frontier, not runtime-reachable keys. Needs a dedicated
   soundness investigation (MASK_TABLE.md residual risks).

4. **Trajectory caveat:** the pseudo-random walk deliberately visits
   rare FSM states (it never completes — `finish_ok=false` for both
   engines, `IncompleteOutput`/pending-lexeme at cap). Real generation
   concentrates in common states where table hit rate is higher. A
   replay-of-real-trajectories variant is future work.

5. Python/numpy unpack (~28 µs p50) is included in BOTH engines' step
   cost; engine-only delta is larger than the end-to-end numbers show.

## What this means for the moat register

- Moat G (scale economies): **M1 — measured baseline exists.** The
  table-hit path already beats xgrammar at median; closing the
  coverage/fallback gap is the highest-leverage optimization found to
  date. Secondary: `compute_mask` itself is O(vocab × simulate-with-
  clone) — a faster fallback bounds the cliff even where the table
  can't reach.
- Moat A: conformance/verification claims unaffected — this is a
  performance gap, not a correctness one.

## Reproduce

```bash
# agentir side (once):
python3.11 -m maturin develop --release
agentir compile examples/tool_call.schema.json -o /tmp/tc.air \
    --tokenizer /tmp/mistral-tokenizer.json --mask-table-budget 100000

# benchmark (anaconda python has xgrammar+transformers+torch):
/opt/anaconda3/bin/python3.11 benchmarks/mask_compare.py \
    --schema examples/tool_call.schema.json \
    --tokenizer /tmp/mistral-tokenizer.json \
    --artifact /tmp/tc.air --max-steps 512 --repeats 5 \
    --out benchmarks/results/<name>.json
```
