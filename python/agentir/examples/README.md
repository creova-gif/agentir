# Examples

Runnable examples for AgentIR. See the
[README quickstart](../README.md#quickstart) for install instructions.

## Files

| File | What it shows |
|---|---|
| `order.schema.json` | Minimal object schema: required fields, types, `additionalProperties: false` |
| `tool_call.schema.json` | Nested schema: enum-constrained `name`, object `arguments` with bounds — the agent-tool-call shape |
| `quickstart.py` | Python walkthrough: `compile` → `bitmask`/`allowed_ids` → `feed_ids` → `finish`, plus `.air` round-trip |
| `mlx_constrained.py` | Constrained generation on a real runtime: `AgentIRMlxProcessor` through mlx-lm `stream_generate` (Apple Silicon; `pip install mlx-lm`) |

## CLI

```bash
# Compile a schema into a .air artifact
agentir compile examples/order.schema.json -o order.air

# With a tokenizer bound + precomputed mask table
agentir compile examples/tool_call.schema.json \
    --tokenizer /path/to/tokenizer.json \
    --mask-table-budget 2000 \
    -o tool_call.air
```

## Python

```bash
python3 -m maturin build          # or: pip install agentir
pip install target/wheels/agentir-*.whl
python examples/quickstart.py examples/order.schema.json /path/to/tokenizer.json
```

`quickstart.py` needs a HuggingFace `tokenizer.json` — any public model's
(e.g. Qwen2.5, Mistral) works for a smoke test; mask contents are
schema-determined, so any vocab demonstrates the pipeline.
