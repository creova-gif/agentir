# Dialect coverage audit — v0 vs real-world JSON Schemas (2026-12-12)

Every node in three real schemas classified against the v0 whitelist
(`crates/agentir-core/src/schema.rs`). Tool: `benchmarks/dialect_audit.py`
(committed; re-runnable). Schemas fetched from schemastore.org — provenance
URLs below; not committed (upstream licensing).

| schema | nodes | v0 | +relax | +unions | +literals | +constraints (2026-12-13) | top remaining blockers |
|---|---|---|---|---|---|---|---|
| `package.json` ([schemastore](https://json.schemastore.org/package.json)) | 332 | 44.5% | 48.2% | 54.5% | 58.4% | **59.6%** | `$ref` 91, `additionalProperties` 13, `patternProperties` 8, `pattern` 6 |
| `github-workflow` ([schemastore](https://json.schemastore.org/github-workflow.json)) | 483 | 19.5% | 35.2% | 44.7% | 56.1% | **60.5%** | `$ref` 146, `not` 9, `patternProperties` 7, `pattern` 5 |
| `tsconfig` ([schemastore](https://json.schemastore.org/tsconfig.json)) | 587 | 11.9% | 13.8% | 42.9% | 90.5% | **93.0%** | `pattern` 21, `$ref` 14, `additionalProperties` 3 |

The "v0 + relax" column measures the parser relaxations shipped the same
day as this audit: ignorable-annotation whitelist (`default`, `$comment`,
`format`, `markdownDescription`, `deprecated`, `readOnly`, `writeOnly`,
`examples`, `doNotSuggest`, `allowComments`, `$id`, `$schema`, plus any
`x-*` vendor key) and `enum`+`type` coexistence when every member's kind
matches the declared type — both in `schema.rs`.

The "v0 + unions" column adds `oneOf`/`anyOf` and `type:[scalar-kinds]`
union support (nondeterministic `Expect::Union` branch simulation in the
decode machine). tsconfig tripled — its option schemas are dense with
`oneOf` containers. `oneOf` is treated as `anyOf` (exclusivity cannot be
masked; a conformant superset).

The "literal leaves" column adds `type:boolean`/`null`/`number` leaf
nodes, `enum` literal members (bool/null/float), and literal members in
`type` arrays — the `["T","null"]` nullable idiom is now expressible.
tsconfig nearly doubles again to 90.5%: its option schemas are dense
with boolean leaves and literal unions. Node counts shift slightly
(332 vs 330 on package.json) because literal-capable nodes change which
subtrees the walker reaches as schema-position.

The "constraints" column adds the cardinality + bounds keyword family:
`minItems`/`maxItems`/`uniqueItems` (scalar elements — composite-element
uniqueness needs deep-equality the FSM can't track, rejected honestly),
`minLength`/`maxLength` (chars), `minProperties`/`maxProperties`,
`minimum`/`maximum`/`exclusiveMinimum`/`exclusiveMaximum` (numeric form;
draft-4 boolean exclusives rejected), `multipleOf`. Constraints apply to
compatible members inside `type` arrays (`["number","null"]` + `minimum`),
filter `enum` members at parse (enum ∩ bounds), and reject outright on
incompatible kinds or co-declared unions (conjunction is unexpressible).

Each node reports its first blocker only — sub-schema blockers under a
blocked parent still count independently (the audit walks into them).

## v1 dialect priority list (frequency-weighted across the three)

Cross-schema node counts (first-blocker attribution):

| construct | nodes | nature |
|---|---|---|
| ignorable annotations (`$comment`, `default`, `markdownDescription`, `markdownEnumDescriptions`, `$id`, misc vendor keys) | **~330** | parser whitelist — zero grammar cost |
| `$ref` | **188** | recursion — see finding below |
| ~~`type:null`~~ **SHIPPED** | ~~193~~ | leaf literal + nullable combinator |
| ~~`type:boolean`~~ **SHIPPED** | ~~136~~ | leaf literal |
| `not`/`allOf` | ~12 | combinators — remaining after unions shipped |
| `enum`+`type` coexist | **38** | parser relax (`type` redundant) |
| ~~`pattern`/`minLength`/bounds/`uniqueItems`~~ bounds+cardinality **SHIPPED** | ~~50~~ | `pattern` remains (~32) |
| ~~`type:[multi]` with unsupported kinds (`["string","null"]`)~~ **SHIPPED** | ~~35~~ | nullable idiom |
| ~~`type:number`~~ **SHIPPED** | ~~14~~ | leaf literal (float lexeme) |
| `additionalProperties: <schema>` + `patternProperties` | **~35** | map-of construct |

1. ~~Ignore annotations~~ **SHIPPED 2026-12-12** — whitelist covers the
   annotation families measured here plus `x-*` vendor keys.
2. ~~**Nullable + boolean + number leaves**~~ **SHIPPED 2026-12-12** —
   ~340 nodes: `Lexeme::Bool/Null/Float` in the incremental lexer
   (prefix-checked literals spanning tokens), `Node::Boolean/Null/Number`,
   `EnumValue::Bool/Null/Float`, `Allowed::Lits/AnyNum/Floats` mask
   candidates, float-shape cursor classes in the canonical fingerprint.
   Verified: real tsconfig boolean/null/number leaves compile; partial-
   literal tokens (`"tr"`) mask-admit only viable continuations.
3. ~~`enum` + `type` coexistence~~ **SHIPPED 2026-12-12** — member-kind
   check against the declared type, then parse as plain `enum`.
4. **`$ref` is NOT a preprocessing problem** — naive inlining exploded
   package.json 330 → 1.1M nodes (exports/fallback types are recursive;
   github-workflow 483 → 404k). Real schemas have grammar cycles; v1
   needs a fixpoint story (bounded unfold, or named-type recursion in
   the FSM) before `$ref` resolution is even meaningful.
5. ~~`oneOf`/`anyOf`~~ **SHIPPED 2026-12-12** — nondeterministic branch
   simulation in the decode machine (`Expect::Union`), wire format
   `{"kind":"union","alts":[...]}`. `type` arrays of supported scalar
   kinds lower to unions. `not`/`allOf` remain (~12 nodes).
6. **`additionalProperties: <schema>` + `patternProperties`** — map-of
   construct (dependency tables, config maps); unbounded-key object
   states. Now the #2 blocker class after `$ref` (with `pattern`, ~35
   nodes each across the three schemas).
7. **`pattern`** — regex-constrained strings; needs a regex→NFA sub-FSM
   (the largest single-keyword win remaining, ~32 nodes).

## Implications

- moat-G's "128k+ real-schema tables" reframes honestly: table compile
  at 151k vocab is already proven; the blocker for *real* schemas is
  dialect coverage, not vocab size. Items 1–3 are parser-level work
  (~500 nodes of coverage, lifting these files to ~50–70%) without any
  FSM change.
- Items 4–7 are the actual v1 grammar work — unions, literal leaves,
  and the constraint family shipped; cycles (`$ref`), maps
  (`additionalProperties`/`patternProperties`), and `pattern` (regex
  sub-FSM) are the remaining frontier — `pattern` is now the most
  tractable single-keyword win.
- Importer path benefits identically — real OpenAI `tools` specs hit
  the same constructs (nested `anyOf` in parameter objects, `$ref` in
  shared definitions).

## Reproduce

    python3 benchmarks/dialect_audit.py package.json github-workflow.json tsconfig.json

(schema files fetched 2026-12-12 from json.schemastore.org; the audit
counts every dict containing a schema-position keyword as a node.
Literal-leaf numbers measured the same day post-ship, commit pending.)
