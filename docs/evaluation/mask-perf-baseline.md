# Evidence: mask-compute baseline (Phase-1 gate metric)

Run: 2026-12-04, commit `e71c19f`+working tree, macOS arm64 (Apple Silicon),
`cargo test --release -p agentir-core --test hf_smoke -- --ignored`.
Tokenizer: Qwen2.5 `tokenizer.json` (151,665 tokens, 7.0 MB file).
Machine: brute-force per-state simulation — clone machine+lexer, feed each
vocab token's decoded text, keep survivors. Fingerprint cache dedupes
repeated states only.

## Measured (release build, single run, warm)

| Stage | Mask compute |
|---|---|
| vocab load (`HfVocab::from_file`) | 141 ms |
| punctuation-only states (e.g. post-`{`, post-`,`) | 32–45 ms |
| string-content states (~147k allowed) | 33–56 ms |
| int-content states | 42–47 ms |

Per-step cost during real decode ≈ **30–55 ms** (every new token → new
state → cache miss → full vocab simulation). At a 40 tok/s decode budget
this is ~1.3–2.2 s of mask time per second of generation — **not viable**
as-is for production decode; acceptable for offline compile/validation
and the Phase-1 correctness milestone.

## Interpretation

- The cost is O(vocab × token-text-length × FSM-steps), dominated by
  `vocab.text(id)` decode + machine simulation per candidate.
- Debug build was ~10–50× slower (0.2–3 s/state observed earlier).
- Path to production (already in plan): per-tokenizer **precompiled mask
  tables** — enumerate reachable FSM states × vocab once at compile time,
  ship bitmask per state in `.air`. Compile cost moves offline; runtime
  becomes O(1) lookup. XGrammar-class overhead (<1 ms/step) requires this
  or an equivalent incremental construction (lazy DFA over lexemes +
  vocab trie walk).

## Gate status

Phase-1 correctness ✅ (validity proven on real vocab). Phase-1 perf
❌ — this baseline is the "before" number the mask-table work must beat.
Re-run command is in the test header; results are single-machine, not a
benchmark claim (per moat policy: labeled baseline, not M3-verified).

## Update — mask-table path landed (commit c04401d)

`agentir compile --mask-table-budget N` now enumerates canonical decode
states and embeds `fprint-bitmask-v1` entries in `.air.mask_table`;
`MaskProvider::mask()` serves hits in O(1) (HashMap lookup) instead of
the O(vocab) simulation above. Misses (exact-escape states, budget
exhaustion) still pay live compute — correctness unchanged.

Measured on this machine (release, Qwen2.5 151,665-token vocab,
3-field object schema): enumeration = **199 canonical states, ~48s
compile**, artifact +7.5 MB. Runtime lookup replaces the 30–55 ms/state
baseline with ~O(1); end-to-end decode-step latency is now bounded by
runtime integration overhead, not mask compute. Table-hit vs live-mask
equivalence is guaranteed by construction (entries are `compute_mask`
output; canonical-key equality ⇒ identical allowed sets, per
MASK_TABLE.md quotient contract + canon tests).

## Second-vocab validation (Mistral-7B-v0.1, 32,000 tokens)

Same 3-field schema → **identical 199 canonical states** (state space is
schema-determined, tokenizer-independent — quotient working as
designed), 100% quotiented coverage, ~5.6s compile, 1.6MB `.air`.
Table-backed `session_from_artifact` served masks through a full
generated document (`{"name":"alice","age":3,"role":"admin"}`) with
`finish()` clean. Llama-3 tokenizer remains blocked (HF gated, 401).
