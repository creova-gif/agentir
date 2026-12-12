# Dialect coverage audit — v0 vs real-world JSON Schemas (2026-12-12)

Every node in three real schemas classified against the v0 whitelist
(`crates/agentir-core/src/schema.rs`). Tool: `benchmarks/dialect_audit.py`
(committed; re-runnable). Schemas fetched from schemastore.org — provenance
URLs below; not committed (upstream licensing).

| schema | schema nodes | v0 (baseline) | v0 + relax (2026-12-12) | top remaining blockers |
|---|---|---|---|---|
| `package.json` ([schemastore](https://json.schemastore.org/package.json)) | 330 | 44.5% | **48.2%** | `$ref` 91, `oneOf` 19, `additionalProperties` 13, `boolean` 13 |
| `github-workflow` ([schemastore](https://json.schemastore.org/github-workflow.json)) | 483 | 19.5% | **35.2%** | `$ref` 84, `type:null` 26, `boolean` 13, `number` 12 |
| `tsconfig` ([schemastore](https://json.schemastore.org/tsconfig.json)) | 587 | 11.9% | **13.8%** | `type:null` 167, `boolean` 110, `anyOf` 29, `pattern` 21 |

The "v0 + relax" column measures the parser relaxations shipped the same
day as this audit: ignorable-annotation whitelist (`default`, `$comment`,
`format`, `markdownDescription`, `deprecated`, `readOnly`, `writeOnly`,
`examples`, `doNotSuggest`, `allowComments`, `$id`, `$schema`, plus any
`x-*` vendor key) and `enum`+`type` coexistence when every member's kind
matches the declared type — both in `schema.rs`. github-workflow nearly
doubled on annotations alone; tsconfig barely moves because its blockers
are `type:null`/`boolean` — real grammar work, not parser surface.

Each node reports its first blocker only — sub-schema blockers under a
blocked parent still count independently (the audit walks into them).

## v1 dialect priority list (frequency-weighted across the three)

Cross-schema node counts (first-blocker attribution):

| construct | nodes | nature |
|---|---|---|
| ignorable annotations (`$comment`, `default`, `markdownDescription`, `markdownEnumDescriptions`, `$id`, misc vendor keys) | **~330** | parser whitelist — zero grammar cost |
| `type:null` | **193** | leaf literal + nullable combinator |
| `$ref` | **188** | recursion — see finding below |
| `type:boolean` | **136** | leaf literal |
| `oneOf`/`anyOf`/`not`/`allOf` | **~70** | unions — largest grammar feature |
| `enum`+`type` coexist | **38** | parser relax (`type` redundant) |
| `pattern`/`minLength`/bounds/`uniqueItems` | **~50** | constraint keywords |
| `type:[multi]` (`["string","null"]`) | **~10** | nullable idiom |
| `type:number` | **14** | leaf literal (float lexeme) |
| `additionalProperties: <schema>` | **21** | map-of construct |

1. ~~Ignore annotations~~ **SHIPPED 2026-12-12** — whitelist covers the
   annotation families measured here plus `x-*` vendor keys.
2. **Nullable + boolean + number leaves** — ~340 nodes combined —
   small leaf-literal FSM additions plus a nullable combinator.
3. ~~`enum` + `type` coexistence~~ **SHIPPED 2026-12-12** — member-kind
   check against the declared type, then parse as plain `enum`.
4. **`$ref` is NOT a preprocessing problem** — naive inlining exploded
   package.json 330 → 1.1M nodes (exports/fallback types are recursive;
   github-workflow 483 → 404k). Real schemas have grammar cycles; v1
   needs a fixpoint story (bounded unfold, or named-type recursion in
   the FSM) before `$ref` resolution is even meaningful.
5. **`oneOf`/`anyOf`** — true union support; subsumes most nullable
   idioms too.
6. **`additionalProperties: <schema>`** — map-of construct
   (dependency tables, config maps); unbounded-key object states.

## Implications

- moat-G's "128k+ real-schema tables" reframes honestly: table compile
  at 151k vocab is already proven; the blocker for *real* schemas is
  dialect coverage, not vocab size. Items 1–3 are parser-level work
  (~500 nodes of coverage, lifting these files to ~50–70%) without any
  FSM change.
- Items 4–6 are the actual v1 grammar work (cycles, unions, maps).
- Importer path benefits identically — real OpenAI `tools` specs hit
  the same constructs (nested `anyOf` in parameter objects, `$ref` in
  shared definitions).

## Reproduce

    python3 benchmarks/dialect_audit.py package.json github-workflow.json tsconfig.json

(schema files fetched 2026-12-12 from json.schemastore.org; the audit
counts every dict containing a schema-position keyword as a node.)
