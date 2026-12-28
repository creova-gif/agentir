# AgentIR Schema Dialect (supported fragment)

Status: governs what `parse_schema` / `parse_schema_doc` accepts. Anything
outside this fragment produces an explicit error naming the JSON path;
callers may fall back to unconstrained decode *explicitly*, never
silently (plan §16). Real-schema coverage of this fragment is tracked in
`benchmarks/DIALECT_AUDIT.md`.

Claim scope (plan §17.7): "100% validity" means 100% on THIS fragment
under THIS contract — proven by independent output validation, not
generation count.

## Type system

| `type` | JSON produced | Supported constraints |
|--------|---------------|------------------------|
| `object` | `{...}` | `properties`, `required`, `minProperties`, `maxProperties`, `patternProperties`, `additionalProperties` (false/true/subschema) |
| `array` | `[...]` | `items` (single subschema = homogeneous elements; **array form = positional tuple** with `additionalItems` for the tail — absent means closed, matching the object convention; **absent `items` = unconstrained elements**, spec-exact "array of anything"), `minItems`, `maxItems`, `uniqueItems` (scalar elements) |
| `string` | `"..."` | `pattern` (Rust `regex` syntax — no look-around/backrefs), `minLength`, `maxLength` |
| `integer` | `123` | `minimum`, `maximum`, `exclusiveMinimum`, `exclusiveMaximum`, `multipleOf` |
| `number` | `1.5` | same as `integer` (integers are admitted where `number` is expected) |
| `boolean` | `true`/`false` | none |
| `null` | `null` | none |

`type` may also be an array of supported kinds (`["string","null"]` — the
nullable idiom) and lowers to a union; literal strings naming supported
kinds may mix with kind names.

### Objects & maps

- `additionalProperties` absent ⇒ **closed object** — an intentional
  deviation from stock JSON Schema (where absent means open). The
  dialect's invariant is "unlisted = unpermitted"; set
  `additionalProperties: true` (or a subschema) for an open map.
- `patternProperties` regexes must be **mutually disjoint** and may not
  match any named `properties` key — ambiguous value routing is rejected
  at compile time (product-DFA emptiness check).
- Value routing for a key: named property → first matching
  `patternProperties` regex → `additionalProperties` → reject.

### Constraints

- Constraint keywords apply only on compatible kinds; a constraint on a
  *wrong-typed* scalar node (e.g. `minLength` with `type: "integer"`) is
  a `MisplacedConstraint` error.
- **Typeless / type-array nodes route constraints to compatible kind
  arms.** `{"pattern": "..."}` with no `type` lowers to a union where the
  string arm is constrained and other kinds are unconstrained —
  spec-exact ("other kinds unconstrained"). `type: ["object","string"]`
  routes `properties`/`required` to the object arm and `minLength` to the
  string arm. A kind arm with no applicable constraint stays open.
- Constraints may co-declare with `enum` and filter its members (members
  violating a bound are dropped; an all-filtered enum is an error).
- Constraint and shape siblings **conjoin onto union nodes**
  (`oneOf`/`anyOf`) via the same bounded merge as `$ref` siblings — each
  arm intersects the sibling; unsatisfiable arms drop.
- `uniqueItems` dedupes scalar element values (numbers compare by value:
  `1` ≡ `1.0`).

## `enum`

`{"enum": [...]}` — non-empty array of literals: strings, integers,
numbers, booleans, or `null`. Rejects: empty array, objects/arrays as
members, non-array form. May co-declare a compatible `type` (redundant,
not a constraint), compatible constraint keywords (which filter
members), and union keywords (members are filtered per-arm through the
conjoin engine). Float members match by numeric value — `enum: [1.5]`
admits `1.50`.

`const` is supported as the degenerate single-member `enum`. `const` +
`enum` co-existing requires the const value to be a member.

## Unions

`oneOf` / `anyOf` — each alternative a subschema; lowers to a
nondeterministic union. `oneOf`'s exclusivity is unenforced (treated as
`anyOf`, a conformant superset). Shape/constraint/`enum` siblings on a
union node conjoin per-arm (see Constraints). `oneOf` + `anyOf` on the
same node still rejects — two independent union axes are unexpressible.

## `$ref`

Local JSON pointers only (`#/…`, RFC 6901 escapes), resolved against the
document root through a cycle-safe arena — recursive and mutually
recursive schemas are supported. Entry points:

- `parse_schema_doc` / `compile_schema_doc` — return a `SchemaDoc` whose
  `defs` arena backs every `Schema::Ref(id)`/`Node::Ref`.
- `parse_schema` keeps the strict single-node contract and rejects `$ref`.

**`$ref` siblings conjoin.** A sibling-bearing ref
(`{"$ref":…,"type":…}`) is the *intersection* of the target and the
sibling, merged by the bounded `conjoin` engine: `Any` absorbs, refs
resolve through the arena (fuel-bounded — mid-cycle targets reject),
unions distribute (unsatisfiable arms drop, duplicates collapse,
union∩union capped at 64 pairs), `enum` members filter through the
other side, and same-kind leaves merge constraints (tightest bounds,
exclusive wins ties, `multipleOf` by divisibility, identical patterns
only, open objects absorb into typed objects). Unmergeable
intersections — two constrained objects, distinct patterns, cross-kind
— reject honestly.

**External `$ref` (`doc.json`, `doc.json#/ptr`, URIs)** resolves
through the caller's resolver callback — `parse_schema_doc_with`,
`Artifact::compile_with`, or CLI `--external <uri=path>` (repeatable).
The fetched document parses into the same defs arena; nested pointers
into it (`doc.json#/$defs/x`) work identically to local refs. Without a
resolver, external refs reject with an actionable error. Relative-URI
base resolution beyond exact key match is out of scope — pass every URI
the schema uses.

Rejected: dangling pointers, pointers to non-schema targets, and
pure-ref cycles. Annotation siblings
(`title`, `description`, `default`, `examples`, `deprecated`, `format`,
`readOnly`, `writeOnly`, markdown annotations, vendor keys below, `x-*`)
and the `$defs`/`definitions` containers co-exist freely.

## Conjunction — `allOf` / `not` / `const`

- **`allOf: [arms]`** folds through the `conjoin` engine — the arms'
  intersection. Field-wise object merges, union distribution, enum
  filtering, and leaf merges work identically to `$ref` siblings;
  unmergeable arms reject honestly.
- **`not` — required-only mutual exclusion** is expressible:
  `{"not": {"type":"object","required":["a","b"]}}` conjoined onto a
  closed object lowers to the union of closed objects each missing one
  required key ("a absent OR b absent"). `not` in any other position or
  shape (outside a conjunction, non-required inner form) rejects —
  general negation is unexpressible as a state machine.
- **`const`** — see `enum`.

## Keywords

**Interpreted:** `type`, `enum`, `const`, `oneOf`, `anyOf`,
`allOf`, `not` (restricted), `properties`, `required`, `items`, `additionalItems`,
`additionalProperties`, `patternProperties`, `minItems`, `maxItems`,
`uniqueItems`, `minLength`, `maxLength`, `pattern`, `minProperties`,
`maxProperties`, `minimum`, `maximum`, `exclusiveMinimum`,
`exclusiveMaximum`, `multipleOf`, `$ref` (local + resolver-supplied
external), `$defs`, `definitions`.

**Annotations (whitelisted, ignored by compilation):** `title`,
`description`, `default`, `$comment`, `$id`, `$schema`, `examples`,
`deprecated`, `format`, `readOnly`, `writeOnly`, `markdownDescription`,
`markdownEnumDescriptions`, `doNotSuggest`, `allowComments`,
`deprecationMessage`, and vendor keys observed on schemastore
(`tsType`, `explainer`, `reference`, `refUrl`, `url`, `import`,
`directory`, `options`, `value`, `allowTrailingCommas`, `allowScripts`),
and any `x-*` vendor key.

**Rejected (`UnsupportedKeyword`, path included):** `if`/`then`/`else`,
`dependencies`/`dependent*` (conditional required — unexpressible),
`contains`, `type` object-form values, non-array `required`,
`uniqueItems` on composite elements, `not` outside a conjunction,
and any other unlisted keyword.

## Bounds

- Nesting depth ≤ 16 (`DepthExceeded` beyond) — the compile-state
  budget, not depth, is the real resource cap.
- Compile budget: bounded FSM states/time — overflow →
  `CompileBudgetExceeded`, never a truncated mask. Recursive schemas have
  unbounded canonical state spaces; `compile_table` stays budget-bounded
  and table misses fall back to live mask computation.
- Input caps (T3, all → `CompileBudgetExceeded{path, stat}` where `stat`
  carries the metric): schema document ≤ 1 MiB (`schema_bytes`),
  `enum` ≤ 1024 members (`enum_members`), `pattern`/`patternProperties`
  source ≤ 4 KiB (`pattern_bytes`). Regex ReDoS is structural — the
  engine compiles to a dense DFA (no backtracking) and regex-automata's
  own size limit fires on oversized automata.

## Output contract

- Complete value or `IncompleteOutput` error (token-budget exhaustion,
  premature EOS) — rejected before tool execution.
- `DeadEnd` when a schema path admits no valid continuation.
