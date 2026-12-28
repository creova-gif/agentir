# Product Architecture — AgentIR

Top-level architecture summary. Detailed specs live in
`docs/architecture/` (ARTIFACT, AW_IR, MASK_TABLE, SCHEMA_DIALECT,
PYTHON_API, MOAT_ARCHITECTURE) and `docs/adr/0001–0003`.

## Shape

Monorepo, three Rust crates + Python package + static surfaces.
Deliberately no microservices, queues, or managed infra — the product is
a **compiler + local runtime**, not a hosted service.

```
schema (JSON Schema / Pydantic)
        │
        ▼
┌─────────────────┐   compile    ┌──────────────┐
│  agentir-core   │ ───────────► │  .air file   │
│  (Rust: FSM,    │              │  envelope +  │
│   IR, masks,    │              │  dialect +   │
│   artifacts)    │              │  mask_table  │
└─────────────────┘              └──────────────┘
        │                              │ hash/sha256 integrity
        ▼                              ▼
┌─────────────────┐            ┌──────────────┐
│  agentir-cli    │            │  agentir-py  │
│  agentir …      │            │  Python API  │
└─────────────────┘            │  + logits    │
                               │  processors  │
                               └──────────────┘
                                      │
                    ┌─────────────────┼──────────────────┐
                    ▼                 ▼                  ▼
              HF/MLX/vLLM        Local console       MCP server
              /SGLang decode     (loopback UI +      (agent tools)
              integration        ledgers)
```

## Boundaries & ownership

| Layer | Owns | Must not |
|---|---|---|
| `crates/agentir-core` | Compilation, FSM, mask tables, artifact format | Know about Python, HTTP, or UI |
| `crates/agentir-cli` | `agentir` binary: compile/inspect/explain/serve/run/audit/doctor | Contain business logic — thin over core |
| `crates/agentir-py` | PyO3 bindings → `agentir` Python module | Duplicate core logic |
| `python/agentir` | Python API, logits processors, console, MCP | Own format semantics — delegates to core |
| `ui/` + `python/agentir/ui` | Console static assets (two copies, synced by `scripts/sync_console_assets.sh`) | Contain product logic |
| `site/` | Marketing site (static, 15 pages) | Claim unshipped capabilities |

## Key decisions (recorded in `docs/adr/`)

- **0001 Workspace layout** — Rust core + Python bindings + static
  surfaces in one repo; single Cargo workspace.
- **0002 AW-IR executor placement** — executor lives in core; AW-IR
  artifacts compile whole agent runs, not just single schemas.
- **0003 Execution evidence records** — runs produce committed,
  replay-verifiable evidence records; CI re-verifies them.

## Data & contracts

- `.air` is the stable contract: `air_version`, `dialect`, `ir`,
  `mask_table` (per-tokenizer), `sha256` (integrity, not authenticity).
- Tokenizer fingerprint mismatch → `TokenizerMismatch` error — masks are
  never applied to a different tokenizer.
- No database. State = artifacts dir (bounded, atomic publish — commit
  `edf86cb`) + local ledgers. Console state is loopback-local.

## Security posture

- Console binds loopback only.
- No auth system needed (single-user local tool) — deliberate, not absent.
- Secret scan in CI; `cargo audit` clean (one accepted transitive advisory).
- Threat model: `docs/THREAT_MODEL.md`.

## Scalability & ops

- Compile is offline; serving is per-process mask lookup — scales with
  the host inference engine, not with AgentIR infra.
- Distribution: PyPI (pending name claim) / crates.io / GitHub Releases
  via `release.yml` + interim PEP 503 index (`build_wheel_index.sh`).
