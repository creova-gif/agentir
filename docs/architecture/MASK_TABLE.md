# Mask-table compiler — design spec (Phase-1 continuation)

Status: **implemented** (`table.rs`, `canon.rs`; `agentir compile
--mask-table-budget N`). Mistral-32k vocab × tool_call schema →
**971 canonical states, 100% quotiented coverage**. Escaped-string
states quotient by *decoded prefix* (finite — bounded by candidate
lengths), so escape paths enumerate and hit like any other state.
`.air.mask_table` carries `fprint-bitmask-v3` entries (v1/v2 accepted
on load); misses fall back to live `compute_mask` — the table is an
optimization cache, never a correctness dependency.

## Goal

Compile-time: enumerate reachable decode states, compute each state's
allowed-token bitmask once, store `state_fingerprint → bitmask` in
`.air.mask_table`. Runtime: O(1) lookup; miss → fallback to live
`compute_mask` (table is an optimization cache, never a correctness
dependency — partial coverage is legal and reported).

## Why naive enumeration doesn't terminate

State = `(Machine, Lexer)`. `Machine` is finite (stack depth bounded by
schema; `ObjCtx.used` gives ≤2^n subsets per object — budget-capped).
`Lexer::State::Str { raw: Vec<u8>, .. }` buffers **unbounded** string
content → every distinct content prefix is a distinct fingerprint →
infinite reachable states for any string position.

## Quotient rules (derived — do not violate)

Two lexer string-pending states may share a table entry **only if
their allowed-token sets are identical**. Content matters through two
paths: (a) candidate-prefix pruning — at a candidate-bounded position
(object key, enum string) `pending_ok` requires the decoded prefix to
still extend ≥1 candidate, so a `Dead` state's mask is empty and a
`Prefix` state's mask only admits continuations of live candidates —
an unrecoverable wrong-key dead end becomes an immediate mask
restriction; and (b) tokens that close the string in one step (the
completed `Str(s)` hits enum/field-name membership in `machine.feed`).
Free `Node::String` positions admit any content.

Pruning also looks INSIDE a pending escape — the decoded prefix cuts
the trailing partial `\uXXXX`, so the interval its remaining hex
digits can still decode to is checked against candidates' next chars
(`admits_string_prefix_cp`): hex digits whose every completion is
unreachable are masked at their own step rather than starving one
token later. `pattern`-bounded strings/keys run the same interval
against the pattern DFA's per-state viable code point ranges; a
complete-but-unpaired high surrogate pins the pair so only the
matching low half (its interval clamped to `0xDC00..=0xDFFF` and
mapped onto the committed high's supplementary row) can complete it.

Canonical string cursor, given the machine state determines the candidate
set (the `Allowed::Strings(..)`/`AnyString` entries `machine.allowed()`
returns at the pending position — computable identically at compile time
and runtime, no serialized trie needed):

| Cursor | Condition | Rationale |
|---|---|---|
| `Any` | allowed set contains `AnyString` | every content valid → all futures identical |
| `Prefix(dec)` | decoded prefix of ≥1 candidate | distinct decoded prefixes have distinct masks; bounded by candidate lengths |
| `Dead` | decoded prefix of NO candidate | all close-tokens dead; continuations identical → one state |

The decoded prefix (escapes resolved, trailing *incomplete* escape
excluded — its `StrEsc` position is keyed separately: pending `\u`
states key the buffered hex DIGITS, not just depth, since the digits
bound the decodable interval that admissibility is computed against;
a complete-but-unpaired high surrogate in the tail is keyed too — it
pins the pair's low-half admissibility) is what the
machine actually checks at the closing quote: two raws that decode to
the same bytes have identical futures and merge (`"na"` ≡ `"n\u0061"`).
Escapes therefore cost nothing extra — the earlier byte-exact `Exact`
class was an unbounded family and was removed; `skipped_exact` remains
in the artifact format (always 0) for compatibility. Unpaired
surrogates mid-pair decode to a deterministic placeholder triple —
such prefixes can never match a candidate, but stay finite.

Key consequence: reachable canonical string states are bounded —
`Prefix` dec ⊆ candidate prefixes, everything else collapses to
`Any`/`Dead`. No trie serialization required; the canonical key is a
pure function of `(machine, lexer)` recomput-able at runtime.

`Pending::Int(text)`: **implemented as viability classes**
(`IntClass` in `canon.rs`), not literal text — literal keying made
integer states infinite (`"1"`,`"12"`,`"123"`…) and produced an 11.5M-state
frontier on the first enumeration attempt. Classes: `BareMinus` (`-`),
`Zero` (`0`/`-0` under AnyInt, leading-zero rule), `Any` (AnyInt
admitted — value irrelevant to the machine), `Cands(suffixes)` —
the sorted suffix each enum-int candidate still needs (`""` = exact).
Suffix-space keying is **transition-closed**: the earlier
`(matching-set, is-exact)` class merged `"1"` and `"12"` on
{123,124} even though their successor masks diverge — suffix sets
distinguish them and stay finite (bounded by candidate count ×
digit length).

`Esc` state (`None`/`Backslash`/`Unicode{n}`) is part of the key — it
gates which bytes are legal next.

## Lexer/canonical-key changes (as implemented)

- `Lexer::str_state()` exposes `(raw_bytes, StrEsc)`;
  `Lexer::decoded_str_prefix()` returns the escape-resolved content
  minus the trailing partial escape — the `Prefix`/`Dead` key input.
- **No trie was built.** `string_cursor` derives candidates directly
  from `machine.allowed()` per state (`Allowed::Strings` /
  `AnyString`); candidate sets are small (field names, enum members)
  so a linear `starts_with` scan beats trie construction cost.
- Escaped-raw states enumerate normally: the decoded-prefix quotient
  keeps them finite — **except escape-adjacent states** (pending
  `\`/`\uXXXX`, or an unpaired high surrogate). Their digit-keyed
  multiplicity (~16^n per string position) would dominate the
  enumerable family, so the BFS stops at them and the runtime serves
  them via live compute under their exact canonical keys; skipped
  successors are counted in `skipped_exact`.

## Enumeration algorithm (as implemented in `table.rs`)

```
worklist = [(Machine::new(ir), Lexer::new())]
seen = HashSet<canonical_key>
budget = --mask-table-budget (CLI), entries capped at `budget`

while let Some((m, lx)) = worklist.pop_front():
    if entries.len() >= budget: budget_exceeded = true; break
    mask = compute_mask(vocab, m, lx)          # O(vocab) simulation
    for id in mask.iter_allowed():             # allowed-only, not full vocab
        (m', l') = advance(m, lx, token_text(id))   # viability-checked clone
        if escape_adjacent(l'): skipped_exact += 1; continue  # live-computed at runtime
        key' = canonical_key(m', l')
        if key' not in seen: seen.insert; worklist.push((m', l'))
    entries.push((key, mask))
```

`frontier` = states discovered but unexpanded at budget/termination;
`coverage()` = explored/(explored+frontier) — honest partial-coverage
reporting, serialized into the artifact.

## Artifact encoding (`mask_table`, air_version 1)

```json
"mask_table": {
  "encoding": "fprint-bitmask-v3",
  "canon_key_version": 2,
  "vocab_size": 32000,
  "explored": 971, "frontier": 0,
  "skipped_exact": 0, "budget_exceeded": false,
  "codec": "zlib", "mask_len": <bytes per mask>, "count": <pool size>,
  "masks_b64": "<base64(zlib(concat mask bytes))>",
  "entries": [ {"fp": <u64>, "m": <mask pool index>}, ... ]
}
```

- `fp` = `canon::canonical_key(machine, lexer)`; `m` indexes the
  deduplicated mask pool (stored inside `masks_b64`, `mask_len`-byte
  chunks). Masks repeat heavily across canonical states (measured 971
  entries → 38 unique on the tool_call schema) — dedup + zlib cut the
  section ~390x at 151k vocab (36.9MB naive → 93,982-byte artifact,
  measured on a 718-state Qwen2.5 table). `table_index` applies the
  same dedup in memory via shared `Arc<Mask>`.
- `canon_key_version` stamps the canonical-key formula that produced
  the `fp` keys (`canon::CANON_KEY_VERSION`; bumped whenever the
  hashed inputs change). **Load rejects missing or mismatched
  values** — a table keyed by a stale formula would silently miss
  every changed-key lookup, so the failure is made loud with a
  recompile hint. Artifacts without a table (`"mask_table": null`)
  are unaffected — no keys are stored.
- `fprint-bitmask-v2` (hex `masks` pool) and `fprint-bitmask-v1`
  (inline `mask_hex` per entry) are still accepted on load, subject
  to the same `canon_key_version` check.
- Coverage fields are serialized so partial tables stay honestly
  labeled inside the artifact.

- `fp` = the canonical key hash (machine.fingerprint ⊕ lexer-canonical
  fingerprint — extend `Lexer::fingerprint` or add
  `Lexer::canonical_fingerprint(cursor_context)`).
- Mask bytes = the existing `Mask` bitset, base64 or hex.
- `Artifact::from_repr` must accept the populated table in the version
  that ships it; v1 loader keeps rejecting non-null until then.

## Runtime integration

`MaskProvider` gains `table: Option<HashMap<u64, Mask>>` loaded from the
artifact. `mask()` checks table by `state_key()` first; miss →
`compute_mask` + insert into session cache (not the artifact).

**Correctness invariant:** table entries must be *exact* — a wrong entry
under-allows (false rejects) or over-allows beyond the conservative
contract. The quotient rules above are the contract; tests must cover:
field-name prefix states (`"n"` vs `"na"` vs `"x"` → distinct masks),
AnyString collapse, Dead collapse, escape-raw Exact states, Int `"0"`
vs `"1"` divergence, enum string prefixes.

## Known residual risks

- `ObjCtx.used` subsets: 2^n per object — a 20-optional-field schema
  blows the budget alone. Mitigation if hit: symmetry reduction
  (used-set only matters through *remaining* names — canonicalize
  ObjCtx by (remaining-name-set, satisfied-set) rather than full used
  set; requires Machine fingerprint change — defer until a schema
  demands it).
- **Resolved (2026-12-10):** the escape-raw coverage gap — raw-keyed
  `Exact` states were an unbounded family excluded from enumeration,
  so any runtime path through an escaped char in a constrained string
  missed until the string closed (~44–55% miss under adversarial
  walk). The decoded-prefix quotient made those states finite;
  walk-policy hit rate is now 100% (1,536/1,536, zero live computes).
- `compute_mask` fallback cost remains O(vocab) per uncovered state —
  Arc-shared IR children + borrow-based admissibility + rayon
  parallel scan (≥4,096-token vocabs) measured p50 52µs / p95 252µs
  on a 32k vocab (RESULTS.md 2026-12-10); scaling at 128k+ vocabs is
  the residual engineering item.
- Multi-byte UTF-8 split across token boundary: cursor is byte-level so
  it's handled, but `HfVocab` per-token decode has the known v0
  limitation (documented in tokenizer.rs).
