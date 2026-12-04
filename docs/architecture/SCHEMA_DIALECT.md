# AgentIR v0 Schema Dialect (supported fragment)

Status: v0 spec — governs what `compile_schema` accepts. Anything outside
this fragment produces an explicit error naming the JSON path; callers may
fall back to unconstrained decode *explicitly*, never silently (plan §16).

Claim scope (plan §17.7): "100% validity" means 100% on THIS fragment
under THIS contract — proven by independent output validation, not
generation count.

## Type system

| `type` | JSON produced | Constraints in v0 |
|--------|---------------|-------------------|
| `object` | `{...}` | `properties`, `required`, `additionalProperties: false` or absent |
| `array` | `[...]` | `items`: single subschema (tuple form unsupported) |
| `string` | `"..."` | none (pattern/length constraints unsupported) |
| `integer` | `123` | none (minimum/maximum unsupported) |

`number`, `boolean`, `null` types are **unsupported** in v0 — explicit
`UnsupportedType` error, not silent coercion.

## `enum`

`{"enum": [...]}` — mutually exclusive with `type`/`properties`/`items`.
Members: non-empty array of string or integer literals only. Rejects:
empty array, booleans, floats, objects, non-array form.

## Keywords

**Allowed:** `type`, `enum`, `properties`, `required`, `items`,
`additionalProperties` (false only), `description`, `title` (annotations,
ignored by compilation).

**Rejected (`UnsupportedKeyword`, path included):** `$ref`, `$defs`,
`anyOf`, `oneOf`, `allOf`, `not`, `pattern`, `minLength`, `maxLength`,
`minimum`, `maximum`, `multipleOf`, `format`, tuple `items`,
`additionalProperties: true|<schema>`.

## Bounds

- Nesting depth ≤ 8 (`DepthExceeded` beyond).
- Compile budget: bounded FSM states/time — overflow →
  `CompileBudgetExceeded`, never a truncated mask.
- Input size/enum-count caps: enforced at the API boundary (Phase-1
  hardening, eng review T3).

## Output contract

- Complete value or `IncompleteOutput` error (token-budget exhaustion,
  premature EOS) — rejected before tool execution.
- `DeadEnd` when a schema path admits no valid continuation.
