# Dialect coverage audit — v0 vs real-world JSON Schemas (2026-12-13)

Every node in three real schemas classified against the v0 whitelist
(`crates/agentir-core/src/schema.rs`). Tool: `benchmarks/dialect_audit.py`
(committed; re-runnable). Schemas fetched from schemastore.org — provenance
URLs below; not committed (upstream licensing).

| schema | nodes | v0 | +relax | +unions | +literals | +constraints | +`$ref` (2026-12-13) | top remaining blockers |
|---|---|---|---|---|---|---|---|---|
| `package.json` ([schemastore](https://json.schemastore.org/package.json)) | 332 | 44.5% | 48.2% | 54.5% | 58.4% | 59.6% | **84.3%** | `additionalProperties` 13, `ref:external` 9, `patternProperties` 8, `pattern` 6 |
| `github-workflow` ([schemastore](https://json.schemastore.org/github-workflow.json)) | 483 | 19.5% | 35.2% | 44.7% | 56.1% | 60.5% | **82.2%** | `ref:sibling` 41, `not` 9, `patternProperties` 7, `additionalProperties` 6 |
| `tsconfig` ([schemastore](https://json.schemastore.org/tsconfig.json)) | 587 | 11.9% | 13.8% | 42.9% | 90.5% | 93.0% | **95.2%** | `pattern` 21, `additionalProperties` 3 |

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

The "`$ref`" column adds local-pointer resolution — `#/…` RFC-6901 refs
(including `#` self-references) intern into a cycle-safe arena instead of
inlining: `Schema::Ref(id)`/`Node::Ref(id)` carry arena indices, the decode
machine resolves them at the single `Expect::Value` consumption seam, and
defs bodies may themselves ref (mutual recursion works). Recursion makes
the canonical state space unbounded, so `compile_table` stays
budget-bounded — misses fall back to live `compute_mask` (verified: a
50-state table over a recursive schema decodes depth-6 nesting with early
hits + live-compute tails). Rejected honestly: external refs
(`http:`/`file:`/`./x.json`), dangling pointers, non-schema targets, and
`$ref` co-declared with validation-bearing siblings (conjunction — the
`ref:sibling` bucket; annotations like `description`/`title` may
co-exist). The strict single-node `parse_schema` still rejects `$ref`;
ref-bearing docs go through `parse_schema_doc`/`compile_schema_doc` →
`SchemaDoc { root, defs }`, and `.air` artifacts carry the arena as a
top-level `defs` array (v1 readers default it empty).

Each node reports its first blocker only — sub-schema blockers under a
blocked parent still count independently (the audit walks into them).

## v1 dialect priority list (frequency-weighted across the three)

Cross-schema node counts (first-blocker attribution):

| construct | nodes | nature |
|---|---|---|
| ignorable annotations (`$comment`, `default`, `markdownDescription`, `markdownEnumDescriptions`, `$id`, misc vendor keys) | **~330** | parser whitelist — zero grammar cost |
| ~~`$ref`~~ **SHIPPED** | ~~188~~ | arena indirection, not inlining — see finding below |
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
4. ~~**`$ref` is NOT a preprocessing problem**~~ **SHIPPED 2026-12-13** —
   the finding was right (naive inlining exploded package.json 330 →
   1.1M nodes; real schemas have grammar cycles) and shaped the design:
   no inlining at all. Local `#/…` pointers intern into a defs arena
   (cycle-safe — registration precedes body parsing), `Node::Ref` rides
   through `Expect::Value` and resolves at feed time against the arena,
   and `compile_table`'s BFS stays budget-bounded with live-compute
   fallback on miss. Non-local refs, dangling pointers, non-schema
   targets, and validation-bearing `$ref` siblings reject honestly.
   github-workflow leapt 60.5 → 82.2% — its schemas are `$ref`-dense —
   and package.json 59.6 → 84.3% despite `ref:external` still out
   (multi-document resolution is a v1 question).
5. ~~`oneOf`/`anyOf`~~ **SHIPPED 2026-12-12** — nondeterministic branch
   simulation in the decode machine (`Expect::Union`), wire format
   `{"kind":"union","alts":[...]}`. `type` arrays of supported scalar
   kinds lower to unions. `not`/`allOf` remain (~12 nodes).
6. **`pattern`** — regex-constrained strings; needs a regex→NFA sub-FSM.
   Largest single-keyword win remaining (~32 nodes across the three).
7. **`additionalProperties: <schema>` + `patternProperties`** — map-of
   construct (dependency tables, config maps); unbounded-key object
   states (~22 + ~15 nodes).
8. **`$ref` siblings (conjunction)** — `{"$ref":…, "oneOf":…}`/`"type"`
   compose the ref with a constraint; needs intersection semantics the
   mask can't express (~41 nodes, all in github-workflow). Adjacent:
   `ref:external` (multi-document resolution, ~9 nodes).

## Implications

- moat-G's "128k+ real-schema tables" reframes honestly: table compile
  at 151k vocab is already proven; dialect coverage was the ceiling and
  is now 82–95% across the three fixtures. The remaining frontier is
  `pattern` (regex sub-FSM), maps (`additionalProperties`/
  `patternProperties`), conjunction forms (`not`/`allOf`, `$ref`
  siblings), and multi-document `ref:external`.
- Importer path benefits identically — real OpenAI `tools` specs hit
  the same constructs (nested `anyOf` in parameter objects, `$ref` in
  shared definitions — now resolved).

## Reproduce

    python3 benchmarks/dialect_audit.py package.json github-workflow.json tsconfig.json

(schema files fetched 2026-12-12 from json.schemastore.org; the audit
counts every dict containing a schema-position keyword as a node.
Literal-leaf numbers measured the same day post-ship, commit pending.)
