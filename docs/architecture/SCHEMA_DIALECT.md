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
| `array` | `[...]` | `items` (single subschema — tuple form unsupported; **absent `items` = unconstrained elements**, spec-exact "array of anything"), `minItems`, `maxItems`, `uniqueItems` (scalar elements) |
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

- Constraint keywords apply only on compatible kinds; misplacement is a
  `MisplacedConstraint` error.
- Constraints may co-declare with `enum` and filter its members (members
  violating a bound are dropped; an all-filtered enum is an error).
- Constraint keywords are **not** supported on union nodes
  (`oneOf`/`anyOf`/type-arrays) — conjunction over alternatives is
  unexpressible and rejects honestly.
- `uniqueItems` dedupes scalar element values (numbers compare by value:
  `1` ≡ `1.0`).

## `enum`

`{"enum": [...]}` — non-empty array of literals: strings, integers,
numbers, booleans, or `null`. Rejects: empty array, objects/arrays as
members, non-array form. May co-declare a compatible `type` (redundant,
not a constraint) and compatible constraint keywords (which filter
members). Float members match by numeric value — `enum: [1.5]` admits
`1.50`.

## Unions

`oneOf` / `anyOf` — each alternative a subschema; lowers to a
nondeterministic union. `oneOf`'s exclusivity is unenforced (treated as
`anyOf`, a conformant superset). Unions are exclusive with
`enum`/`properties`/`items`/other union keywords and with constraint
keywords on the same node.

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

Rejected: external refs (`http://…`, `file://…`, other documents),
dangling pointers, pointers to non-schema targets, and pure-ref
cycles. Annotation siblings
(`title`, `description`, `default`, `examples`, `deprecated`, `format`,
`readOnly`, `writeOnly`, markdown annotations, `x-*`) and the
`$defs`/`definitions` containers co-exist freely.

## Keywords

**Interpreted:** `type`, `enum`, `oneOf`, `anyOf`, `properties`,
`required`, `items`, `additionalProperties`, `patternProperties`,
`minItems`, `maxItems`, `uniqueItems`, `minLength`, `maxLength`,
`pattern`, `minProperties`, `maxProperties`, `minimum`, `maximum`,
`exclusiveMinimum`, `exclusiveMaximum`, `multipleOf`, `$ref`, `$defs`,
`definitions`.

**Annotations (whitelisted, ignored by compilation):** `title`,
`description`, `default`, `$comment`, `$id`, `$schema`, `examples`,
`deprecated`, `format`, `readOnly`, `writeOnly`, `markdownDescription`,
`markdownEnumDescriptions`, `doNotSuggest`, `allowComments`, and any
`x-*` vendor key.

**Rejected (`UnsupportedKeyword`, path included):** `allOf`, `not`,
`if`/`then`/`else`, `dependent*`, `contains`, tuple `items`, external
`$ref`, and any other unlisted keyword.

## Bounds

- Nesting depth ≤ 16 (`DepthExceeded` beyond) — the compile-state
  budget, not depth, is the real resource cap.
- Compile budget: bounded FSM states/time — overflow →
  `CompileBudgetExceeded`, never a truncated mask. Recursive schemas have
  unbounded canonical state spaces; `compile_table` stays budget-bounded
  and table misses fall back to live mask computation.
- Input size/enum-count caps: enforced at the API boundary.

## Output contract

- Complete value or `IncompleteOutput` error (token-budget exhaustion,
  premature EOS) — rejected before tool execution.
- `DeadEnd` when a schema path admits no valid continuation.
