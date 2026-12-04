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
