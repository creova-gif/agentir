# agent-ir — Execution Checklist

Aligned to `docs/product/MASTER_PLAN.md` §8 phase gates. Status as of
2026-12-13 (dialect campaign complete — commits through `2f6d998`).

## Phase 0 — Repo & foundation [DONE]

- [x] Dedicated repo + Cargo workspace (`crates/agentir-{core,cli,py}`)
- [x] CI: fmt / clippy `-D warnings` / test / audit / gitleaks
- [x] ADR-001 (workspace layout) + ADR-002 (AW-IR executor placement) +
      ADR-003 (execution evidence records) in `docs/adr/`
- [x] `cargo test` green on clean clone; git ops responsive

## Phase 1 — MDP core [DONE]

- [x] Schema→mask compiler — full supported fragment:
      objects/maps, arrays (homogeneous + positional tuples), strings
      (bounds + `pattern` DFA), integers/numbers (bounds), booleans,
      null, enums, `const`, unions (`oneOf`/`anyOf`/`type` arrays),
      `allOf`/`not` (bounded conjunction), `$ref` (local + external
      resolver), real-schema coverage 99.8–100% on schemastore
      package.json / github-workflow / tsconfig
      (`benchmarks/DIALECT_AUDIT.md`)
- [x] PyO3 `LogitsProcessor` (`crates/agentir-py`, `python/agentir`)
- [x] Mask-table compiler: canonical-state enumeration, budget-bounded,
      live-compute fallback
- [x] Benchmarks: `benchmarks/decode_time.py`, `mask_compare.py`,
      workflow corpus (`benchmarks/workflows/`); results committed to
      `benchmarks/RESULTS.md` + `results/`

## Phase 2 — AW-IR v0 [DONE]

- [x] Workflow artifact format (`awir.rs`) + executor (`awexec.rs`)
- [x] `.air` artifact format: IR + defs arena + optional tokenizer
      binding + mask table; version-gated wire format
- [x] CLI surface: `compile` / `validate` / `inspect` / `explain` /
      `doctor`; `--external uri=path` resolver plumbing

## Phase 3 — Benchmark & eval [IN PROGRESS]

- [x] Reproducible bench harness (one command per benchmark script)
- [x] Moat register live (`moat-register.yaml`, evidence-cited
      next_milestones)
- [x] Dialect coverage audit (`benchmarks/dialect_audit.py`,
      `DIALECT_AUDIT.md`)
- [x] Public leaderboard page with reproducible submissions —
      site/benchmarks.html rows cite committed `results/*.json` runs
- [x] Bench matrix: batch-size dimension — `batch_scale.py` B=1–32
      both session paths (`results/batch_scale_qwen151k_*_r1.json`;
      vocab-size covered: 32k Mistral + 151k Qwen; FSM-state counts
      recorded per artifact)

## Phase 4+ — evidence-gated (not ship-blocking)

- [ ] vLLM/SGLang serving-path integration (drop-in on one real runtime).
      Client contract e2e-verified twice: against a mock endpoint
      (`crates/agentir-cli/tests/awir_serving.rs`) AND a live provider —
      qwen3.5 via Ollama /v1 with strict json_schema, 26 tokens
      mask-verified (2026-12-16; trace committed at
      `benchmarks/workflows/traces/qwen35-ollama-jsonschema.txt`, CI
      replay-verifies). A real vLLM/SGLang deployment with the logits
      hook inside the runtime is still outstanding — needs a served
      model environment
- [x] `agentir-mcp` verified inside a real MCP client end-to-end.
      Two independent verifications: `scripts/mcp_e2e.py` via the
      official mcp SDK client stack (initialize→tools/list→tools/call
      over real stdio JSON-RPC, PASS 2026-12-16, wired into CI as the
      `mcp` job) AND `scripts/mcp_inspector.sh` via the official MCP
      Inspector CLI — the reference client implementation — driving
      all 4 tools incl. compile→inspect artifact roundtrip and the
      151k-vocab mask preview (PASS 2026-12-17). Remaining: packaged
      `agentir-mcp` entry-point + config UX inside a desktop client
      (Claude Desktop/Cursor) — install ergonomics, not protocol.
- [x] Mask "explain" debugger on >=3 schema cases — `explain --prefix`
      positions the cursor; per-token verdicts name the divergence
      (divergence lexeme, violated constraint, outstanding required keys,
      key-routing policy). Verified on closed-object/typed-array/map
      schemas (`crates/agentir-cli/tests/explain_debug.rs`)
- [ ] Design-partner evidence trail (Phase 6 gate)

## Documented dialect floor (won't fix — unexpressible)

- `dependencies`/`dependentRequired` — conditional required keys
- `uniqueItems` on composite elements — deep equality, unbounded state
- `not` outside a required-key conjunction — general negation
- `if`/`then`/`else`, `contains`, `type` object-form, non-array `required`

All reject loudly with a JSON path — never silently approximated.
