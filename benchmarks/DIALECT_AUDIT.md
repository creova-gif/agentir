# Dialect coverage audit — v0 vs real-world JSON Schemas (2026-12-13)

Every node in three real schemas classified against the v0 whitelist
(`crates/agentir-core/src/schema.rs`). Tool: `benchmarks/dialect_audit.py`
(committed; re-runnable). Schemas fetched from schemastore.org — provenance
URLs below; not committed (upstream licensing).

| schema | nodes | v0 | +relax | +unions | +literals | +constraints | +`$ref` | +`pattern` | +maps | +routing (2026-12-13) | +conjoin (2026-12-13) | top remaining blockers |
|---|---|---|---|---|---|---|---|---|---|---|---|
| `package.json` ([schemastore](https://json.schemastore.org/package.json)) | 332 | 44.5% | 48.2% | 54.5% | 58.4% | 59.6% | 84.3% | 85.5% | 91.9% | **94.9%** | **94.9%** | `ref:external` 9, `unknown` ~8 |
| `github-workflow` ([schemastore](https://json.schemastore.org/github-workflow.json)) | 483 | 19.5% | 35.2% | 44.7% | 56.1% | 60.5% | 82.2% | 83.2% | 85.9% | **86.7%** | **95.2%** | `not` 9, `type:nonstandard` 4, `allOf` 3, misc ~7 |
| `tsconfig` ([schemastore](https://json.schemastore.org/tsconfig.json)) | 587 | 11.9% | 13.8% | 42.9% | 90.5% | 93.0% | 95.2% | 95.9% | 96.4% | **99.3%** | **99.5%** | `items:tuple`, `uniqueItems:composite`, `unknown` (1 each) |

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
(`http:`/`file:`/`./x.json`), dangling pointers, and non-schema
targets. Validation-bearing siblings conjoin — see the last column;
annotations like `description`/`title` may co-exist. The strict single-node `parse_schema` still rejects `$ref`;
ref-bearing docs go through `parse_schema_doc`/`compile_schema_doc` →
`SchemaDoc { root, defs }`, and `.air` artifacts carry the arena as a
top-level `defs` array (v1 readers default it empty).

The "`pattern`" column adds regex-constrained strings. The keyword
compiles to a dense DFA via `regex-automata` (unanchored *contains*
semantics per JSON Schema — the source wraps as `(?s:.)*(?:pat)(?s:.)*`)
attached to `Node::String`. Three enforcement seams: schema compile
(malformed/unsupported regex syntax — lookarounds, backrefs — rejects
honestly), feed-time exact match on the completed string (the DFA's EOI
transition resolves `$`/`\Z`/`\b` — an early revision checked raw
match flags and missed anchor-suffixed patterns entirely), and mask-time
prefix viability (DFA state after the pending decoded prefix must reach
accept via byte transitions — precomputed `reach_accept` set, seeded
from states whose *EOI* transition is a match). `pattern` counts as a
string-family constraint: filters string `enum` members at parse,
applies to `"string"` members inside `type` arrays, and rejects on
non-string kinds and co-declared unions (conjunction unexpressible —
matching `cons:misplaced`/`cons+union` semantics). A standalone
`{"pattern": …}` node without `type`/`enum` still rejects (`type`
required in v0 — the 17 `cons:misplaced` in tsconfig). The canonical
fingerprint quotients the DFA state per pending string, so mask tables
stay correct under pattern pruning.

The "maps" column adds `additionalProperties` (`false`/`true`/subschema)
and `patternProperties` — open/map-of objects. `Node::Object` gains a
`map: {patterns: Vec<(PatternDfa, Node)>, additional: Option<Node>}`
slot; `additionalProperties: true` lowers to `Node::Any`, a new leaf
that admits any value including nested `{"a":{"b":1}}` (it opens an
unconstrained map object/array at feed). Key admission resolves named
field → first matching pattern DFA → `additional` → reject; the mask
gates *pending* key prefixes by pattern viability plus remaining named
candidates, and the canonical fingerprint quotients on a bounded tuple
(remaining field suffixes + per-pattern DFA states + additional-open)
so cache correctness holds where the raw key text is unbounded.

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
| ~~`pattern`/`minLength`/bounds/`uniqueItems`~~ **SHIPPED** | ~~50~~ | cardinality + numeric + regex |
| ~~`type:[multi]` with unsupported kinds (`["string","null"]`)~~ **SHIPPED** | ~~35~~ | nullable idiom |
| ~~`type:number`~~ **SHIPPED** | ~~14~~ | leaf literal (float lexeme) |
| ~~`additionalProperties: <schema>` + `patternProperties`~~ **SHIPPED** | ~~35~~ | map-of construct |
| ~~`pattern`~~ **SHIPPED** | ~~27~~ | regex→dense-DFA sub-FSM |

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
6. ~~**`pattern`**~~ **SHIPPED 2026-12-13** — regex-constrained strings
   via `regex-automata` dense DFA: exact match at feed (EOI-aware for
   `$`/`\Z`/`\b`), prefix viability at mask (reach-accept seeding via
   EOI transitions — the bug that ate the first revision), canonical
   fingerprint carries the DFA state quotient. `enum` member filtering
   and `type`-array application reuse the constraint-plumbing shipped
   the same day. Was the largest single-keyword win (~27 nodes).
7. ~~**`additionalProperties` + `patternProperties`**~~ **SHIPPED
   2026-12-13** — map-of constructs: `Object.map = {patterns,
   additional}`; `additionalProperties` accepts `false`/`true`/
   subschema (`true` lowers to `Node::Any`, which also opens
   unconstrained objects/arrays at feed). Key resolution: named field
   → first matching pattern DFA → `additional` → reject. Overlapping
   `patternProperties` rejected at parse (product-DFA emptiness —
   ambiguous value routing), as are named-field/pattern collisions.
   Canonical fingerprint carries a bounded quotient per pending key
   (remaining field-name suffixes + per-pattern DFA states +
   additional-open) — not the raw key text, which is unbounded under
   open maps. **Dialect deviation, intentional:** absent
   `additionalProperties` stays *closed* even alongside
   `patternProperties` (stock JSON Schema: omitted AP = open) —
   preserves the dialect's uniform "unlisted = unpermitted" invariant.
8. ~~**Constraint/shape routing (typeless + `type` arrays)**~~
   **SHIPPED 2026-12-13** — `{"pattern":…}` with no `type` (17 tsconfig
   nodes) and `{"type":["object","string"], properties:…}` (5 pkg
   nodes) now lower to unions where each interpreted keyword routes to
   its compatible kind arm: typeless nodes become an implicit 7-kind
   union (`{"pattern":p}` = `String{pattern} | 6 unconstrained kinds`),
   shape keywords (`properties`/`required`/`items`/maps) attach to the
   `object`/`array` arm. Unconstrained arms admit the whole kind (open
   object/array — different from the closed default on an explicitly
   declared `{type:object}`). Keywords finding no arm reject as
   misplaced; scalar `type` + shape keywords now reject instead of
   silently dropping (test-caught gap). Bonus fixes in the same pass:
   `enum` + `type:[kinds]` member-kind compat check; `MAX_DEPTH` 8→16
   (3 real ghwf nodes nest deeper legitimately; the compile budget is
   the actual DoS cap); `object`/`array` arms allowed in `type` arrays.
9. ~~**`$ref` siblings (conjunction)**~~ **SHIPPED 2026-12-13** — the
   bounded `conjoin(a, b)` engine in `schema.rs` merges a ref target
   with its validation-bearing siblings: `Any` absorbs, refs resolve
   through the defs arena (fuel-bounded, mid-cycle rejects), unions
   distribute with unsatisfiable arms dropped and duplicates collapsed
   (union∩union capped at 64 pairs), enums filter through
   `member_satisfies` (scalar literals only — composite targets
   reject), same-kind leaves merge constraints (bounds tighten —
   exclusive wins ties, `multipleOf` needs divisibility; pattern
   equality by source; lengths/items intersect), open objects absorb
   into typed objects, arrays merge elem + bounds. github-workflow
   leapt 86.7 → 95.2% — all 41 `ref:sibling` nodes cleared (20×
   `{$ref,oneOf}` union-distribute, 20× `{$ref,type,items}` array∩union,
   1× `{$ref,anyOf}`). Same commit: absent `items` now means
   `Schema::Any` elements (spec-exact "array of anything") — previously
   a parse error that blocked ghwf's `{"type":"array","minItems":1}`
   def. Still honest-Err: two *constrained* objects intersecting
   (shared-field conjunction needs deeper merging), distinct patterns
   on `String∩String`, cross-kind intersections.
10. **Remaining frontier** — `not` (9 ghwf, complement — genuinely
    unexpressible), `allOf` (3 ghwf — same conjunction engine, blocked
    only where arms are two constrained objects), `type:nonstandard`
    (4 ghwf — `type` declared as an object literal `{"const":…}`),
    `ref:external` (9 pkg — multi-doc resolution), `uniqueItems` on
    composite elements (1 tsconfig), `items` tuples (1 tsconfig),
    assorted vendor/`unknown` keys (~8 pkg, ~3 ghwf, 1 tsconfig).

## Implications

- moat-G's "128k+ real-schema tables" reframes honestly: table compile
  at 151k vocab is already proven; dialect coverage was the ceiling and
  is now 94.9–99.5% across the three fixtures. The remaining
  frontier is `not` (~9, complement — unexpressible by design),
  `allOf` (~3, needs deeper object∩object), `ref:external` (~9,
  multi-document), and singleton misc (`items:tuple`,
  `uniqueItems:composite`, nonstandard `type`, vendor keys).
- Importer path benefits identically — real OpenAI `tools` specs hit
  the same constructs (nested `anyOf` in parameter objects, `$ref` in
  shared definitions — now resolved).

## Reproduce

    python3 benchmarks/dialect_audit.py package.json github-workflow.json tsconfig.json

(schema files fetched 2026-12-12 from json.schemastore.org; the audit
counts every dict containing a schema-position keyword as a node.
Literal-leaf numbers measured the same day post-ship, commit pending.)
