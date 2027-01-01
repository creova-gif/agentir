# AgentIR

<img src="docs/design/assets/logo-mark.svg" width="48" align="right" alt="AgentIR mask-lattice mark"/>

**Grammar-constrained inference compiler for agent workflows.**

AgentIR compiles a JSON schema into a finite-state decode machine plus a
precomputed per-token allow/deny mask table, packaged as a portable `.air`
artifact. Inference runtimes apply the mask at every decode step, so the
model can only emit tokens that keep the output schema-valid — no retries,
no parse-and-repair loops, no wasted tokens.

A product of **Sorvex Labs**.

> **Status: alpha.** The core compiler, `.air` artifact format, Python
> bindings, HF `LogitsProcessor` integration, `doctor`, `bench`, and the
> dev-console playground work today and are tested against real
> tokenizers (Qwen2.5, Mistral). APIs will change until 1.0.

## Install

> **⚠ Do not run plain `pip install agentir`.** The PyPI name is
> currently held by an unrelated placeholder package
> ([PEP 541 claim in progress](https://github.com/pypi/support/issues/13793)).
> It installs successfully but contains no AgentIR code. Use the wheel
> index below until the name transfers.

### Python package

```bash
pip install agentir --index-url https://creova-gif.github.io/agentir/simple/
# Optional extras: [mcp] for the MCP server
pip install 'agentir[mcp]' --index-url https://creova-gif.github.io/agentir/simple/
```

Self-contained: `agentir-console` (local UI console) and `agentir-mcp`
(MCP server) both work from the wheel — no repo checkout required.

### CLI

```bash
cargo install agentir-cli        # from crates.io — puts `agentir` on PATH
```

Or grab a prebuilt binary (macOS/Linux/Windows, arm64 + x86_64) from
[GitHub Releases](https://github.com/creova-gif/agentir/releases/latest)
— sha256 checksums in `SHA256SUMS.txt`. The CLI is a static binary; no
Python needed.

### From source

```bash
git clone https://github.com/creova-gif/agentir && cd agentir
cargo install --path crates/agentir-cli --locked   # CLI
pip install maturin && python3 -m maturin build --release
pip install target/wheels/agentir-*.whl            # Python package
```

Runnable examples live in [`examples/`](examples/) — sample schemas and
a Python walkthrough (`python examples/quickstart.py examples/order.schema.json tokenizer.json`).
A `tokenizer.json` comes from the model repo on HuggingFace (e.g.
`Qwen/Qwen2.5-7B-Instruct` → `tokenizer.json`).

## Quickstart

### CLI

```bash
# `agentir` on PATH (cargo install agentir-cli, or a release binary);
# from a source build use ./target/release/agentir instead.

# Compile a schema into a .air artifact (optionally with a mask table).
# tokenizer.json comes from the model's HuggingFace repo (e.g. Qwen/Qwen2.5-7B-Instruct).
agentir compile examples/tool_call.schema.json \
    --tokenizer tokenizer.json \
    --mask-table-budget 2000 \
    -o out.air

# Inspect / explain an artifact; validate a schema against the dialect
agentir inspect out.air
agentir explain out.air --tokenizer tokenizer.json --token 42
agentir explain out.air --tokenizer tokenizer.json \
    --prefix '{"name":' --token 7            # per-position allow/block + reason
agentir validate examples/tool_call.schema.json \
    --external eslintrc.json=./eslintrc.json   # resolver for external $ref

# Environment + identity
agentir doctor    # health checks: core, tokenizer, artifacts dir
agentir doctor --fetch-tokenizer qwen2.5   # grab a tokenizer.json from HF, validated
agentir whoami    # honest local identity (CLI needs no account)

# Workspace data (parity with the local console)
agentir audit --since 30d --action artifact.compile
agentir run list --since 12h      # decode/trace run ledger
agentir export -o bundle.tar.gz   # artifacts + runs + audit
```

### AW-IR workflows

`.awir` documents compile a tool-call graph into schema-bearing
artifacts with a conformance-evidence trail:

```bash
agentir awir validate examples/support-triage.awir
agentir awir run examples/support-triage.awir \
    --tokenizer tokenizer.json \
    --endpoint http://localhost:8000/v1   # OpenAI-compatible serving
    # (local vLLM/SGLang: --api-key-env '' --response-format json_schema)
agentir awir export-evidence examples/support-triage.awir --out trail.jsonl
agentir awir import openai-tools.json --out flow.awir
agentir awir export flow.awir --to openai-tools --out tools.json
```

See [`docs/architecture/AW_IR.md`](docs/architecture/AW_IR.md) for the
workflow-document spec and evidence-trail format.

### Python

```bash
# Build the wheel (requires maturin + a Python 3.11+ interpreter)
python3 -m maturin build
pip install target/wheels/agentir-*.whl
```

```python
import agentir
from agentir.logits import AgentIRLogitsProcessor

session = agentir.compile(schema_json, "tokenizer.json")
processor = AgentIRLogitsProcessor(session, prompt_length=len(prompt_ids))
out = model.generate(prompt_ids, logits_processor=[processor], ...)
session.finish()  # raises IncompleteOutputError if generation stopped early
```

See [`docs/architecture/PYTHON_API.md`](docs/architecture/PYTHON_API.md) for
the full API surface and [`docs/architecture/ARTIFACT.md`](docs/architecture/ARTIFACT.md)
for the `.air` format.

### MCP server

AgentIR ships an MCP server so agents and MCP-enabled tools can compile,
validate, and inspect schemas directly:

```bash
pip install 'agentir[mcp]'   # once on PyPI; until then: maturin build --release && pip install 'target/wheels/agentir-*.whl[mcp]'
```

Client config (Claude Desktop, Cursor, etc.):

```json
{
  "mcpServers": {
    "agentir": {
      "command": "agentir-mcp"
    }
  }
}
```

Tools: `agentir_validate_schema`, `agentir_compile_schema`,
`agentir_inspect_artifact`, `agentir_mask_preview` — per-client config
files and verification status: [`docs/MCP.md`](docs/MCP.md); server:
[`python/agentir/mcp_server.py`](python/agentir/mcp_server.py).

### Dev console

A local playground serves the `ui/` console with a live JSON API
(validate / compile / constrained decode) backed by agentir-core:

```bash
agentir-console            # or: python3 -m agentir.console
# → http://127.0.0.1:8080/playground.html
```

Every number the playground shows is measured live — schema
validation, `.air` compilation, and deterministic constrained decode
(greedy or adversarial-walk policy) against a `tokenizer.json` you
supply. See [`python/agentir/console.py`](python/agentir/console.py).
Everything the console persists can leave with one command —
`agentir export --artifacts artifacts -o workspace.tar.gz` packs the
artifacts, run ledger and audit trail into a portable bundle.

## How it works

```
schema.json ──▶ IR ──▶ decode machine (lexeme-level FSM)
                          │
                tokenizer.json ──▶ vocab adapter
                          │
                canonical-state enumeration ──▶ mask table
                          │
                     out.air  ──▶  runtime applies bitmask per step
```

- **Dialect** — a supported subset of JSON Schema (`docs/architecture/SCHEMA_DIALECT.md`).
- **Mask table** — canonical FSM states are enumerated at compile time;
  each maps to a bitmask over the vocab (`docs/architecture/MASK_TABLE.md`).
  Table misses fall back to live mask computation — the table is a cache,
  never a correctness dependency.
- **Artifacts** — `.air` bundles the IR, optional tokenizer binding
  (fingerprint-checked), and optional mask table
  (`docs/architecture/ARTIFACT.md`).

## Repository layout

| Path | Contents |
|---|---|
| `crates/agentir-core` | Schema dialect, IR, decode machine, mask compiler, `.air` artifacts |
| `crates/agentir-cli` | `agentir` command-line tool |
| `crates/agentir-py` | PyO3 bindings (compiled module `agentir.agentir`) |
| `python/agentir` | Python package: re-exports + `AgentIRLogitsProcessor` |
| `docs/` | Product spec, architecture, research, evaluation evidence |

## Development

```bash
cargo test --workspace          # unit + integration tests
cargo clippy --workspace -- -D warnings
python3 -m maturin build       # wheel build (mixed Rust/Python layout)
```

Conventions and quality gates live in [`AGENTS.md`](AGENTS.md).
See also [`CONTRIBUTING.md`](CONTRIBUTING.md),
[`SECURITY.md`](SECURITY.md), and [`CHANGELOG.md`](CHANGELOG.md).

## Acknowledgments

AgentIR stands on prior work in grammar-constrained decoding and
structured generation — XGrammar, outlines, Lark-style context-free
grammars, and the JSON Schema / FSM literature. Runtime integration
builds on the vLLM and SGLang plugin surfaces.

## License

Apache-2.0 — see [LICENSE](LICENSE).
