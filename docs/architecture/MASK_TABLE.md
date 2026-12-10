# Mask-table compiler — design spec (Phase-1 continuation)

Status: **implemented** (`table.rs`, `canon.rs`; `agentir compile
--mask-table-budget N`). First real-vocab run: Qwen2.5 151,665-token
vocab × 3-field schema → **199 canonical states, 100% quotiented
coverage, ~48s compile** (M-series laptop, release). 15,495
exact-escape successor edges excluded by design (runtime fallback).
`.air.mask_table` carries `fprint-bitmask-v1` entries; misses fall
back to live `compute_mask` — the table is an optimization cache,
never a correctness dependency.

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
their allowed-token sets are identical**. Content matters *only* through
tokens that close the string in one step (the completed `Str(s)` hits
enum/field-name membership in `machine.feed`). Non-closing continuations
are content-independent (`pending_ok` ignores content — conservative by
design).

Canonical string cursor, given the machine state determines the candidate
set (the `Allowed::Strings(..)`/`AnyString` entries `machine.allowed()`
returns at the pending position — computable identically at compile time
and runtime, no serialized trie needed):

| Cursor | Condition | Rationale |
|---|---|---|
| `Any` | allowed set contains `AnyString` | every content valid → all futures identical |
| `Prefix(raw)` | escape-free raw that is a prefix of ≥1 candidate | distinct prefixes have distinct masks (`"n"` vs `"na"`); bounded by candidate lengths |
| `Dead` | escape-free raw that is a prefix of NO candidate | all close-tokens dead; continuations identical → one state |
| `Exact(raw)` | raw contains `\` (escape-encoded) | decoded-prefix tracking deferred; escapes in identifiers are pathological — keep exact, budget-capped |

Key consequence: reachable canonical string states are bounded —
`Prefix` raws ⊆ candidate prefixes, everything else collapses to
`Any`/`Dead`/`Exact`. No trie serialization required; the canonical key
is a pure function of `(machine, lexer)` recomput-able at runtime.

`Pending::Int(text)`: **implemented as viability classes**
(`IntClass` in `canon.rs`), not literal text — literal keying made
integer states infinite (`"1"`,`"12"`,`"123"`…) and produced an 11.5M-state
frontier on the first enumeration attempt. Classes: `BareMinus` (`-`),
`Zero` (`0`/`-0`, leading-zero rule), `Any` (AnyInt admitted — value
irrelevant to the machine), `Cands(matching, exact)` (enum-int
candidates still prefix-matched + whether pending text already *is* a
candidate — needed because a closer completes the value and enum
membership is checked on flush). Two texts in one class have identical
allowed-token sets; tests cover prefix-vs-exact divergence.

`Esc` state (`None`/`Backslash`/`Unicode{n}`) is part of the key — it
gates which bytes are legal next.

## Lexer/canonical-key changes (as implemented)

- `Lexer::str_state()` exposes `(raw_bytes, StrEsc)` — no separate
  `str_raw` needed.
- **No trie was built.** `string_cursor` derives candidates directly
  from `machine.allowed()` per state (`Allowed::Strings` /
  `AnyString`); candidate sets are small (field names, enum members)
  so a linear `starts_with` scan beats trie construction cost.
- Escape-containing raw under a *constrained* string position →
  `Exact(raw)`; `canon::is_exact_escape_state` lets the enumerator
  skip enqueueing these successors entirely (`skipped_exact` counter,
  serialized into the artifact). Unconstrained (`AnyString`) positions
  collapse to `Any` before the escape check — escapes there are free.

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
        if is_exact_escape_state(m', l'): skipped_exact++; continue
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
  "encoding": "fprint-bitmask-v1",
  "vocab_size": 151665,
  "explored": 199, "frontier": 0,
  "skipped_exact": 15495, "budget_exceeded": false,
  "entries": [ {"fp": <u64>, "mask_hex": "<hex bytes>"}, ... ]
}
```

- `fp` = `canon::canonical_key(machine, lexer)`.
- Mask bytes = `Mask::as_bytes()` (little-endian u64 words), hex-encoded
  (spec allowed base64-or-hex; hex avoids a new dependency).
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
- Escape-raw `Exact` states can still explode on adversarial vocabs;
  budget cap + coverage reporting is the guard.
- **Confirmed coverage gap (2026-10-10, benchmarks/RESULTS.md):** skipping
  `Exact` states means their *successors* are never enumerated either —
  any runtime path through an escape inside a constrained string lands
  on canonical keys absent from the table and misses until the string
  closes. Adversarial-but-legal walks measured ~44–55% miss rate;
  realistic completion-seeking trajectories measured 100% hit rate
  (2,560/2,560 steps, zero live computes). Mitigations to evaluate:
  enumerate successors of Exact states under a bounded escape budget,
  or quotient Exact raws by decoded-prefix class instead of raw bytes.
- Multi-byte UTF-8 split across token boundary: cursor is byte-level so
  it's handled, but `HfVocab` per-token decode has the known v0
  limitation (documented in tokenizer.rs).
