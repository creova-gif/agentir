# Changelog

All notable changes to AgentIR. Format follows
[Keep a Changelog](https://keepachangelog.com/); versioning is semver
pre-1.0 (minor bumps may include breaking changes — check migration
notes).

## [Unreleased]

### Added

- `agentir doctor` — environment checks (core health, optional
  tokenizer/artifact validation) with exit codes
- `agentir inspect` — artifact metadata, tokenizer fingerprint,
  mask-table coverage, and grammar IR tree
- `agentir explain` — start-state allow/block counts against a bound
  or supplied vocabulary
- MCP server (`agentir-mcp`, `pip install 'agentir[mcp]'`) with tools
  `agentir_validate_schema`, `agentir_compile_schema`,
  `agentir_inspect_artifact`, `agentir_mask_preview`
- `examples/` — dialect-valid sample schemas + Python walkthrough
- Marketing site (`site/`, deployed on Vercel) — homepage, product,
  how-it-works, benchmarks, docs, security, pricing

### Changed

- Python packaging: `mcp` is an optional extra (`agentir[mcp]`), not a
  hard dependency
- Schema dialect expanded — real-schema coverage (schemastore):
  package.json 100%, github-workflow 99.8%, tsconfig 99.8%
  (`benchmarks/DIALECT_AUDIT.md`):
  - unions: `oneOf`/`anyOf`/`type` arrays (nullable idiom)
  - literal leaves: `boolean`/`null`/`number` types, float/bool/null
    `enum` members
  - constraint family: `minItems`/`maxItems`/`uniqueItems`,
    `minLength`/`maxLength`, `minProperties`/`maxProperties`,
    `minimum`/`maximum`/`exclusive*`/`multipleOf` — bound-aware mask
    pruning
  - local `$ref` (`#/…`) via cycle-safe defs arena —
    `parse_schema_doc`/`compile_schema_doc`; recursive schemas decode
    with budget-bounded tables + live-compute fallback
  - `pattern` — regex-constrained strings via dense DFA (prefix-viable
    masking)
  - maps: `additionalProperties` `false`/`true`/subschema +
    `patternProperties` (disjointness enforced at parse)
  - conjunction: `$ref` siblings + `allOf` fold through a bounded
    `conjoin` engine (union distribution, enum filtering, leaf merges);
    union nodes carry shape/constraint/`enum` siblings per-arm;
    required-only `not` mutual-exclusion over closed objects
  - `const` (single-member enum); typeless/type-array constraint routing
    to compatible union arms; absent `items` = unconstrained elements
  - tuple `items` — positional element schemas via `Node::Tuple`
    (index-dispatched elements; `additionalItems` opens the tail,
    absent = closed)
  - external `$ref` via `parse_schema_doc_with` /
    `Artifact::compile_with` / `--external uri=path` on `validate` and
    `compile` — fetched documents intern into the same defs arena
- Marketing site completed — all footer nav pages (about, blog,
  contact, enterprise, privacy, terms); brand/ guidelines site
- Repo completeness: PR template with moat checklist,
  docs/strategy moat register + roadmap/evaluation/research registers

## [0.1.0] — 2025-12

Initial alpha:

- Schema dialect v0 (`agentir-schema/0.1`): object/array/string/
  integer/enum, `required`, `additionalProperties: false`, `$ref`
  resolution, unions
- Decode machine: lexeme-level FSM over the IR
- Mask compiler: per-tokenizer bitmask provider (HF `tokenizer.json`)
- Mask-table compiler: canonical-state enumeration → precomputed
  bitmask tables in `.air` artifacts (cache, never a correctness dep)
- `.air` artifact format v1: IR + optional tokenizer fingerprint
  binding + optional mask table
- PyO3 bindings: `compile`, `compile_artifact`, `session_from_artifact`,
  `MaskSession` (`bitmask`, `allowed_ids`, `feed_ids`, `feed_text`,
  `finish` → `IncompleteOutputError`)
- HF `LogitsProcessor` wrapper (`agentir.logits.AgentIRLogitsProcessor`)
- Verified on Qwen2.5 (151,665 tokens) and Mistral-7B (32,768 tokens)
  vocabularies; identical canonical-state space across vocabs
