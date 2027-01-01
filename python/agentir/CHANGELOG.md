# Changelog

All notable changes to AgentIR. Format follows
[Keep a Changelog](https://keepachangelog.com/); versioning is semver
pre-1.0 (minor bumps may include breaking changes — check migration
notes).

## [Unreleased]

### Added

- `agentir doctor --fetch-tokenizer <model>` — downloads a
  tokenizer.json from Hugging Face (repo id or alias: `qwen2.5`,
  `mistral-7b`), writes it to `--tokenizer-out` (default
  `tokenizer.json`), then runs the vocab check — one command from
  install to a validated tokenizer
- `agentir audit` / `agentir run list` — the workspace audit trail and
  run ledger on the CLI (`--artifacts`, `--action`, `--since` filters);
  the console pages' promised CLI equivalents are now real
- Console: artifacts dir growth bounded (`ARTIFACTS_MAX_BYTES`, 2 GiB)
  with quota checks on compile/import; compiles publish via
  tmp+`os.replace` so failed compiles never leave partial .air files
- Marketing site: first real blog post (`/blog/air-artifact-format`,
  a field walkthrough of the .air v1 envelope); unwritten posts marked
  Draft instead of linking nowhere; `:focus-visible` ring on all
  links/buttons; canonical 2×2 logo mark on every page; contact form
  composes a real mailto; © 2026 footers
- Marketing site: `/compare` capability matrix (vs JSON mode, retry
  loops, runtime grammars) with measured xgrammar numbers;
  `/llms.txt` LLM-readable manifest; index announcement bar and
  measured-delta strip; security page "verifiable local facts" table
- `agentir-console` — local UI console (playground, mask debugger,
  artifacts, benchmarks/run detail, onboarding, settings, usage) backed
  by `python -m agentir.console`; packaged inside the wheel so it works
  from `pip install` (static assets under `agentir/{ui,site,examples}`,
  dev-checkout resolution preferred, `scripts/sync_console_assets.sh`
  + drift-guard test)
- `agentir.sglang_grammar` — SGLang grammar backend via
  `register_grammar_backend` (native `json_schema` path, no fork;
  contract-verified against sglang 1.0.1 types in
  `scripts/sglang_contract_check.py`)
- `agentir.vllm_logits` — vLLM custom LogitsProcessor (no fork;
  contract-verified against vLLM 0.35.0 types)
- `POST /api/check-tokenizer`, `/api/config`, `/api/run`, `/api/delete`,
  `/api/clear-runs` console endpoints; run records carry env manifest +
  stored detail payloads
- Console auth/org screens per Paper a290–a296 (signup, recover, verify,
  org-new, invite — honest previews; audit log functional; security page
  mixes real local facts with labeled hosted-phase previews)
- `GET /api/export` + `agentir export --artifacts DIR -o bundle.tar.gz` —
  workspace portability bundle (`*.air`, runs ledger, run details,
  `audit.jsonl`); settings page Export card + typed-confirmation (`CLEAR`)
  for destructive ops per Paper offboarding spec
- Settings hub pages per spec boards 1CA/1CB: Members & Roles
  (`ui/members.html`), API & Integrations (`ui/apikeys.html`), What's
  New (`ui/whatsnew.html`), Governance (`ui/governance.html`) — real
  local facts where they exist, honest hosted-phase previews elsewhere
- `GET /api/changelog` — the install's parsed `CHANGELOG.md` (shipped
  inside the wheel); powers the What's New page
- `POST /api/check-endpoint` — real HTTP health probe (status +
  latency) for integration endpoint config
- `audit.jsonl` — append-only local audit trail written on all mutating
  console ops (bounded 1,000 events); `GET /api/audit` + audit.html UI
- CLI design surface per Paper "CLI & Dev Experience" (1C8): ANSI
  semantics — green `✓` success, red `✗`/`[E_*]` errors, amber `!`/`→`
  actions, dim metadata; glyph semantics retained under `NO_COLOR=1`,
  `TERM=dumb`, and non-TTY streams (stdout/stderr detected separately so
  piped binary output stays clean); `agentir whoami` (honest local
  identity)

### Changed

- Release workflow: wheel build is now an OS matrix (manylinux
  x86_64/aarch64, macOS arm64/x86_64, Windows amd64 + sdist) via
  maturin-action; added opt-in publish jobs for PyPI (trusted
  publishing or `PYPI_API_TOKEN`) and crates.io (`CARGO_REGISTRY_TOKEN`,
  core before cli)
- Console: accessibility fixes (focus rings, aria-live, keyboard trace
  nav), cancelable decodes/traces, ⌘K palette, honest run badges
  (finished/partial vs artifact lifecycle), blocked-token cells in the
  mask lattice

- `agentir doctor` — environment checks (core health, optional
  tokenizer/artifact validation) with exit codes
- `agentir inspect` — artifact metadata, tokenizer fingerprint,
  mask-table coverage, and grammar IR tree
- `agentir explain` — mask debugger: start-state allow/block counts,
  per-token verdicts with named divergence reasons, `--prefix`
  positioning to any mid-document state
- `agentir awir` — Agent-Workflow IR (`agentir-awir/0.1`) command
  family: `validate`, `import` (LangGraph → AW-IR), `export`
  (AW-IR → JSON Schema), `run`, `compact`, `export-evidence`
  - `awir run` generation drivers: `--replay` conformance replay,
    `--model`+`--endpoint` OpenAI-compatible `/chat/completions`
    (structured-output `response_format=json_schema`, every emitted
    token mask-checked — generate-then-verify), first-allowed
    reference generator
  - execution evidence: `agentir-exec/0.1` records accumulate in
    `meta.executions` (`--evidence-out`, success AND violated/failed
    runs), generator provenance (provider model/endpoint/mode, replay
    source — never credentials), `--run-id` caller identity,
    tombstone compaction (`agentir-exec-compaction/0.1`)
- `agentir.mlx_logits.AgentIRMlxProcessor` — mlx-lm
  `logits_processors` adapter (same `processor(tokens, logits)`
  shape as HF, mx arrays): incremental `feed_ids` per step,
  prompt-length gate, optional strict-progress. Verified inside
  real serving-path generation via `benchmarks/mlx_serve.py`
  (`stream_generate` — the path `mlx_lm.server` exposes)
- MCP server (`agentir-mcp`, `pip install 'agentir[mcp]'`) with tools
  `agentir_validate_schema`, `agentir_compile_schema`,
  `agentir_inspect_artifact`, `agentir_mask_preview`
- `examples/` — dialect-valid sample schemas + Python walkthrough
- Marketing site (`site/`, deployed on Vercel) — homepage, product,
  how-it-works, benchmarks, docs, security, pricing

- Python packaging: `mcp` is an optional extra (`agentir[mcp]`), not a
  hard dependency
- Security: `serde_json`/`pyo3` and transitive deps upgraded to resolve
  5 RUSTSEC advisories (`cargo audit` clean; `paste` unmaintained
  warning remains — no fix exists upstream)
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

### Fixed

- Settings workspace nav now lists all hub sections on every page
- mask starvation inside `\uXXXX` escapes in bounded strings — a
  pending escape's decoded prefix is empty, so one-token lookahead
  admitted hex digits whose every completion could never reach a
  candidate char; the mask then went all-false one token late and the
  next feed died `lex: bad \u escape` (found via a real
  `AgentIRLogitsProcessor` decode-loop under torch). `pending_ok` now
  bounds the escape's reachable code-point interval against candidate
  next-chars: mid-`\u` digits are pruned to those still able to spell
  a key/enum, dead states expose an empty mask immediately, `\` entry
  requires some BMP completion, surrogate pairs pin the committed
  high half so only the matching low half completes the pair, and
  `pattern`-bounded strings/keys check the interval against the
  pattern DFA's viable code-point ranges (memoized per DFA state)
- canonical mask-key collision for pending escapes — `StrEsc::Unicode`
  keyed only the digit count `n`, so once admissibility depended on
  the buffered digits a mask computed for one `\u`-interval could be
  served to a different one (real decode-loop `lex: bad \u escape` on
  a stale-admitted token). The key now covers the buffered hex digits
  and any committed-but-unpaired high surrogate
- mask tables now carry `canon_key_version` (stamps the
  `canonical_key` formula that produced the stored keys); load
  **rejects** tables with a missing or mismatched version instead of
  silently missing every changed-key lookup — the stale-artifact
  failure that surfaced as unexplained `str-prefix` live computes.
  Error message tells the user to recompile. `mask_table: null`
  artifacts unaffected
- mask-table enumeration blowup from digit-keyed escape states —
  pending `\uXXXX` prefixes multiply ~16^n per string position, so
  full-vocab compiles ground toward the budget (~100k states).
  `compile_table` now stops the BFS at escape-adjacent states
  (pending `\`/`\uXXXX` or an unpaired high surrogate) — reachable
  only through literal backslash tokens and served at runtime by
  live compute under their exact canonical keys. Person-schema
  table at 151k vocab: 163 states in ~5 s (skipped count reported
  in `skipped_exact`)
- `agentir-py` links under `cargo build` on macOS again — pyo3 0.29
  requires extension crates to emit `-undefined dynamic_lookup` from
  their own build script (`pyo3_build_config::
  add_extension_module_link_args`); Linux was unaffected
- `moat-register.yaml` parses again — an unquoted `next_milestone`
  scalar contained `": "` sequences
- `awir compact` no longer skips `keep + 1` live records — the
  already-compact shortcut assumed one entry was a tombstone without
  checking; now `--keep 1` on two live records folds the oldest
- `HttpGen` names the reasoning-starvation failure — empty content +
  populated `reasoning` + `finish_reason=length` reports
  "raise --max-tokens or disable thinking" instead of a bare
  "provider returned empty content"
- `agentir-mcp` exits with a readable install hint when the `[mcp]`
  extra is absent instead of a raw ModuleNotFoundError
- `agentir-console` served 404s on every page when pip-installed —
  static assets were resolved relative to the repo root only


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
