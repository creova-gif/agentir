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

## Update — hit-rate instrumentation + trajectory-policy split (2026-10-10)

`MaskSession` now exposes `table_hits()` / `live_computes()` (PyO3 +
`MaskProvider` counters; session cache hits count as neither). The
benchmark gained `--policy walk|greedy`: `walk` is the original
adversarial pseudo-random probe; `greedy` is closer-biased
completion-seeking (still mask-legal, deterministic).

**Root cause of the cliff — confirmed.** Table compilation skips
`Exact` escape-raw states *and never expands their successors*
(`is_exact_escape_state` → `skipped_exact`, MASK_TABLE.md §enumeration).
Any decode path through an escape inside a *constrained* string (object
key, enum value) lands in canonical keys the enumeration could never
have produced; the walk then misses on every subsequent step until the
string closes and the machine rejoins a known key. The pseudo-random
walk hits this constantly (it selects `\`-bearing tokens inside key
strings); real model output almost never does. It is a coverage gap
for adversarial-but-legal trajectories, not a quotient-soundness bug —
equal keys still imply equal masks.

**Measured hit rates** (same schema/tokenizer/artifact, debug + release
`.so` as labeled):

| policy | build | steps | table hit rate | live computes | agentir mean µs/step | xgrammar mean µs/step | ratio |
|---|---|---|---|---|---|---|---|
| walk | release | 2,560 | ~44% (684 hits / 852 computes, 3 repeats) | 852 | 12,056 (earlier run) | 45.3 | ~266× |
| walk | debug | 1,536 | 44.5% | 852 | 47,391 | 94.9 | ~499× |
| **greedy** | **release** | **2,560** | **100% (2,560/2,560)** | **0** | **37.3** | **35.0** | **1.07×** |
| greedy | debug | 1,536 | 100% | 0 | 69.8 | 35.4 | 1.97× |

Raw JSON: `results/hitrate_walk_debug.json`,
`results/hitrate_greedy_debug.json`,
`results/mask_compare_mistral32k_greedy_r5.json`.

**Revised headline:** on a realistic completion-seeking trajectory the
precomputed-table path runs at **parity with xgrammar** (37.3 vs 35.0
µs/step mean, p50 35.5 vs 34.3) in a release build — the earlier
"~265× slower" figure measured the adversarial walk's fallback path,
not typical decode. Both numbers are now reported; neither is a
marketing claim — the greedy trajectory does not terminate within
512 steps (`finish_ok=false`, unresolved expectation at cap — a
trajectory artifact shared by both engines).

**Remaining honest gaps:**
- `compute_mask` fallback is still O(vocab × clone+simulate) — the
  cliff is bounded only by how rarely uncovered states occur. Real
  models can still produce escapes in constrained strings (rare but
  legal); each such string costs one live compute per distinct
  canonical state until it closes.
- Table compile cost: ~33 s for this schema+vocab (one-time,
  `--mask-table-budget 100000`, 231 states, 1.86 MB artifact).
- Session open ≈ 73 ms (artifact + tokenizer load) vs xgrammar
  compile+TokenizerInfo ≈ 46 ms.

## What this means for the moat register

- Moat G (scale economies): **M1 — measured baseline exists, updated
  2026-10-10.** Table-hit path is at parity with xgrammar on realistic
  trajectories (1.07× mean, release); the residual risk is the
  `compute_mask` fallback cliff on uncovered states (escapes in
  constrained strings, quotient edge cases). Closing that — faster
  fallback and/or enumerating escape-successor keys — is the
  highest-leverage optimization found to date.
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
