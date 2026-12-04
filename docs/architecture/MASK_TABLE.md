# Mask-table compiler — design spec (Phase-1 continuation)

Status: **design only, not implemented.** `.air` v1 ships `mask_table:
null`; runtime masks come from `MaskProvider`'s O(vocab) simulation.
This doc is the implementation contract for the precomputed-table path.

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

`Pending::Int(text)`: keep actual text (≤20 chars). Collapse is *not*
safe in general — pending `"0"`/`"-0"` rejects digit continuations
(leading-zero rule) while `"1"` accepts them → different masks.

`Esc` state (`None`/`Backslash`/`Unicode{n}`) is part of the key — it
gates which bytes are legal next.

## Required lexer changes

- `Lexer::str_raw(&self) -> Option<&[u8]>` — expose the `State::Str`
  buffer (crate-visible) so the enumerator can compute the cursor.
- Byte-level candidate trie (`trie.rs`): insert candidate strings as
  UTF-8 bytes; `node_for(prefix_bytes) -> NodeId | Dead`. Build per
  enumeration run, keyed by the candidate set implied by machine state.
- Escape-containing raw → `Exact(raw_hash)`; do NOT attempt decoded
  prefix tracking in v1 of the table compiler.

## Enumeration algorithm

```
worklist = [initial (Machine::new(ir), Lexer::new())]
seen = HashMap<canonical_key, state_id>
table = Vec<(state_id, Mask)>
budget = MAX_STATES (default 8192, SchemaError::CompileBudgetExceeded)

while let Some(state) = worklist.pop():
    mask = compute_mask(vocab, machine, lexer)          # existing O(vocab)
    table.push((key(state), mask))
    for id in mask.iter_allowed():
        (m', l') = clone(state); l'.feed(token_text(id)); m'.feed(lexemes)
        if viable:  # same checks as simulate()
            key' = canonical_key(m', l')
            if key' not in seen: seen.insert; worklist.push((m', l'))
```

Cost ≈ `states × vocab` for masks + `states × allowed_count` for
successor simulation. String-content states allow ~all vocab → successor
simulation dominates; dedup keeps each (machine,cursor) pair once.

## Artifact encoding (mask_table v2, air_version stays 1 until shipped)

```json
"mask_table": {
  "encoding": "fprint-bitmask-v1",
  "vocab_size": 151665,
  "entries": [ {"fp": <u64>, "mask_b64": "..."}, ... ]
}
```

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
- Multi-byte UTF-8 split across token boundary: cursor is byte-level so
  it's handled, but `HfVocab` per-token decode has the known v0
  limitation (documented in tokenizer.rs).
