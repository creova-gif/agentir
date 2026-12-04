# `.air` Artifact Format — v1 spec

Status: implemented (agentir-core `artifact.rs`). JSON envelope; no binary
framing yet — `AIR_MAGIC` is reserved for a future binary header.

## Envelope

```json
{
  "air_version": 1,
  "dialect": "agentir-schema/0.1",
  "ir": { ... },
  "tokenizer": null,
  "mask_table": null
}
```

| Field | Type | Meaning |
|---|---|---|
| `air_version` | u32 | Format version. Loader rejects anything ≠ 1 with `VersionSkew`. |
| `dialect` | string | Schema dialect the IR was compiled under. Must equal `agentir-schema/0.1` in v1. |
| `ir` | object | Grammar IR tree (below). |
| `tokenizer` | object \| null | Optional vocabulary binding. |
| `mask_table` | null | **Reserved.** Must be `null` in v1; presence is a load error. |

## IR node shapes

```
{"kind":"object","fields":[{"name":..,"required":bool,"ty":<node>}...]}
{"kind":"array","elem":<node>}
{"kind":"string"}
{"kind":"integer"}
{"kind":"enum","values":[{"type":"str","value":..}|{"type":"int","value":..}]}
```

Depth cap: 128 nesting levels on load (`InvalidStructure` beyond).

## Tokenizer binding

```json
{"kind":"hf-tokenizer-json","fingerprint":<u64>,"vocab_size":<usize>}
```

`fingerprint` = stable hash over `vocab.len()` + every token's decoded
text (`None`/special tokens contribute a sentinel). `Artifact::provider()`
recomputes the fingerprint of the serving vocab and raises
`TokenizerMismatch` on any difference — a bound artifact can never be
silently served by the wrong vocabulary.

## mask_table — why it's null in v1

The plan's end state is precomputed per-FSM-state bitmasks so runtime
mask lookup is O(1). Exact state enumeration is **not yet possible**:
the lexer buffers raw string bytes, so every distinct string-content
prefix is a distinct `(machine, lexer)` state — the reachable space is
infinite for any string position.

The fix is a prefix-trie quotient: string-pending states canonicalize to
(trie node of matched candidate prefix | AnyString | dead-prefix), which
is bounded by total candidate-string length. That compiler is Phase-1
continuation work; `mask_table` is the slot it will fill.

Until then, `MaskProvider` computes masks at runtime (O(vocab) per
unique state, fingerprint-cached) — see
`docs/evaluation/mask-perf-baseline.md` for current numbers.

## Versioning rules

- `air_version` bump = breaking envelope change; old loaders reject.
- `dialect` bump = schema-language change; artifacts record what they
  were compiled under so skew is detectable, not silent.
- Tokenizer-agnostic artifacts (`tokenizer: null`) are portable across
  vocabularies; bound artifacts are pinned.
