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
  "mask_table": null,
  "sha256": "<64-hex>"
}
```

| Field | Type | Meaning |
|---|---|---|
| `air_version` | u32 | Format version. Loader rejects anything ≠ 1 with `VersionSkew`. |
| `dialect` | string | Schema dialect the IR was compiled under. Must equal `agentir-schema/0.1` in v1. |
| `ir` | object | Grammar IR tree (below). |
| `tokenizer` | object \| null | Optional vocabulary binding. |
| `mask_table` | object \| null | Optional `fprint-bitmask-v{1,2,3}` table (see MASK_TABLE.md); `null` = live-compute masks. Tables must carry `canon_key_version` matching the build's canonical-key formula — stale-keyed tables are rejected at load. |
| `sha256` | string \| absent | SHA-256 of the canonical envelope with this field stripped. Present: verified at load, mismatch → `Corrupt`. Absent (pre-hash v1 artifacts): loads unchanged. Integrity, not authenticity — a forged hash over tampered content still verifies; it detects bit-rot and pipeline corruption, not adversarial rewriting. |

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

## mask_table — precomputed state→mask table (optional)

`mask_table` is `null` for artifacts compiled without
`--mask-table-budget`, otherwise a `fprint-bitmask-v1` table mapping
`canon::canonical_key` → allowed-token bitmask (encoding spec:
`MASK_TABLE.md`). The canonical-state quotient makes enumeration
finite; byte-exact escape states are excluded by design and served by
live compute at runtime. Table entries are an optimization cache —
misses always fall back to `compute_mask`, so a partial table is legal
and its coverage fields (`explored`/`frontier`/`skipped_exact`/
`budget_exceeded`) are serialized for honest reporting.

Until a table is present, `MaskProvider` computes masks at runtime
(O(vocab) per unique canonical state, cached) — see
`docs/evaluation/mask-perf-baseline.md` for current numbers.

## Versioning rules

- `air_version` bump = breaking envelope change; old loaders reject.
- `dialect` bump = schema-language change; artifacts record what they
  were compiled under so skew is detectable, not silent.
- Tokenizer-agnostic artifacts (`tokenizer: null`) are portable across
  vocabularies; bound artifacts are pinned.
