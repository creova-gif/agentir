<p align="center">
  <a href="https://github.com/creova-gif/agentir">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset=".github/assets/agentir-banner-dark.webp" />
      <img src=".github/assets/agentir-hero-light.webp" alt="AgentIR — constrained decoding, compiled" />
    </picture>
  </a>
</p>

<p align="center">
  <a href="docs/architecture/"><picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/buttons/docs-dark.svg" /><img src=".github/assets/buttons/docs-light.svg" height="40" alt="Docs" /></picture></a>
  <a href="examples/"><picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/buttons/site-dark.svg" /><img src=".github/assets/buttons/site-light.svg" height="40" alt="Examples" /></picture></a>
  <a href="https://github.com/creova-gif/agentir"><picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/buttons/star-dark.svg" /><img src=".github/assets/buttons/star-light.svg" height="40" alt="Star" /></picture></a>
</p>

## Meet AgentIR

AgentIR is a **grammar-constrained inference compiler for agent workflows**.
It compiles a JSON schema into a finite-state decode machine plus a
precomputed per-token allow/deny mask table, packaged as a portable `.air`
artifact. Runtimes apply the mask at every decode step, so the model can
only emit tokens that keep the output schema-valid — no retries, no
parse-and-repair loops, no wasted tokens.

A product of **Sorvex Labs**.

> **Status: alpha.** The core compiler, `.air` artifact format, Python
> bindings, HF `LogitsProcessor` integration, `doctor`, `bench`, and the
> dev-console playground work today and are tested against real tokenizers
> (Qwen2.5, Mistral). APIs will change until 1.0.

## Install

**Prerequisites:** Rust ≥1.80 (`rustup`), Python ≥3.10 with
[`maturin`](https://www.maturin.rs/) for the Python package. The CLI is a
static Rust binary — no Python needed.

```bash
# CLI only
git clone https://github.com/creova-gif/agentir && cd agentir
cargo install --path crates/agentir-cli --locked   # puts `agentir` on PATH

# Python package (builds the Rust extension via maturin)
pip install maturin
python3 -m maturin build --release
pip install target/wheels/agentir-*.whl
```

Runnable examples live in [`examples/`](examples/) — sample schemas and a
Python walkthrough (`python examples/quickstart.py examples/order.schema.json tokenizer.json`).

## Inside AgentIR

### Schema in, valid output out

`agentir compile` turns a JSON schema into a `.air` artifact: a lexeme-level
FSM plus an optional tokenizer-bound mask table. At decode time the runtime
applies a bitmask per step — the artifact is the whole contract between
your schema and the vocab.

<img src=".github/assets/agentir-architecture.webp" alt="The AgentIR pipeline: schema.json compiles to grammar rules, then a finite-state machine, then a token mask, shipped as a .air artifact" />

### Same prompt, same model — mask on vs off

The dev-console playground runs constrained and unconstrained decode side
by side, live, against a `tokenizer.json` you supply. Every number it shows
is measured, not mocked: schema validation, `.air` compilation, and
deterministic constrained decode.

<img src=".github/assets/agentir-playground.webp" alt="The AgentIR playground: constrained decode emits valid structured output while the unconstrained stream fails schema validation" />

### Debug every decode step

The Mask Debugger steps through the token stream, the FSM state, and the
candidate mask — which tokens were allowed, which were sampled, which were
blocked, and why.

<img src=".github/assets/agentir-mask-debugger.webp" alt="The Mask Debugger: token stream, finite-state machine position and per-step candidate mask with allowed, sampled and blocked tokens" />

### A real CLI, not a demo

```bash
./target/release/agentir compile examples/tool_call.schema.json \
    --tokenizer tokenizer.json \
    --mask-table-budget 2000 \
    -o out.air

./target/release/agentir explain out.air --tokenizer tokenizer.json --token 42
./target/release/agentir doctor    # health checks: core, tokenizer, artifacts dir
```

`agentir` also ships `agentir-console` (local UI playground),
`agentir-mcp` (MCP server for agent clients), `awir` workflow documents
with a conformance-evidence trail, and a portable workspace export —
`agentir export -o bundle.tar.gz`.

<img src=".github/assets/agentir-cli.webp" alt="The agentir CLI: compile, inspect, explain, validate and doctor commands for the .air artifact pipeline" />

---

<details>
<summary><strong>Full quickstart — CLI, AW-IR workflows, Python, MCP server, dev console</strong></summary>
<br>

### CLI

```bash
git clone https://github.com/creova-gif/agentir && cd agentir
cargo build --release

# Compile a schema into a .air artifact (optionally with a mask table).
# tokenizer.json comes from the model's HuggingFace repo (e.g. Qwen/Qwen2.5-7B-Instruct).
./target/release/agentir compile examples/tool_call.schema.json \
    --tokenizer tokenizer.json \
    --mask-table-budget 2000 \
    -o out.air

# Inspect / explain an artifact; validate a schema against the dialect
./target/release/agentir inspect out.air
./target/release/agentir explain out.air --tokenizer tokenizer.json --token 42
./target/release/agentir explain out.air --tokenizer tokenizer.json \
    --prefix '{"name":' --token 7            # per-position allow/block + reason
./target/release/agentir validate examples/tool_call.schema.json \
    --external eslintrc.json=./eslintrc.json   # resolver for external $ref

# Environment + identity
./target/release/agentir doctor    # health checks: core, tokenizer, artifacts dir
./target/release/agentir whoami    # honest local identity (CLI needs no account)

# Workspace data (parity with the local console)
./target/release/agentir audit --since 30d --action artifact.compile
./target/release/agentir run list --since 12h      # decode/trace run ledger
./target/release/agentir export -o bundle.tar.gz   # artifacts + runs + audit
```

### AW-IR workflows

`.awir` documents compile a tool-call graph into schema-bearing
artifacts with a conformance-evidence trail:

```bash
./target/release/agentir awir validate examples/support-triage.awir
./target/release/agentir awir run examples/support-triage.awir \
    --tokenizer tokenizer.json \
    --endpoint http://localhost:8000/v1   # OpenAI-compatible serving
    # (local vLLM/SGLang: --api-key-env '' --response-format json_schema)
./target/release/agentir awir export-evidence examples/support-triage.awir --out trail.jsonl
./target/release/agentir awir import openai-tools.json --out flow.awir
./target/release/agentir awir export flow.awir --to openai-tools --out tools.json
```

See [`docs/architecture/AW_IR.md`](docs/architecture/AW_IR.md) for the
workflow-document spec and evidence-trail format.

### Python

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
files and verification status: [`docs/MCP.md`](docs/MCP.md).

### Dev console

A local playground serves the `ui/` console with a live JSON API
(validate / compile / constrained decode) backed by agentir-core:

```bash
agentir-console            # or: python3 -m agentir.console
# → http://127.0.0.1:8080/playground.html
```

Everything the console persists can leave with one command —
`agentir export --artifacts artifacts -o workspace.tar.gz` packs the
artifacts, run ledger and audit trail into a portable bundle.

</details>

<details>
<summary><strong>How it works &amp; repository layout</strong></summary>
<br>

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

| Path | Contents |
|---|---|
| `crates/agentir-core` | Schema dialect, IR, decode machine, mask compiler, `.air` artifacts |
| `crates/agentir-cli` | `agentir` command-line tool |
| `crates/agentir-py` | PyO3 bindings (compiled module `agentir.agentir`) |
| `python/agentir` | Python package: re-exports + `AgentIRLogitsProcessor` |
| `docs/` | Product spec, architecture, research, evaluation evidence |

</details>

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
