# Design-Partner Evaluation Guide — 15 minutes

The shortest honest path to evaluating AgentIR. Every step below was
verified end-to-end on 2026-12-30.

## 1. Install (1 min)

```bash
pip install agentir --index-url https://creova-gif.github.io/agentir/simple/
```

> ⚠ Do **not** run plain `pip install agentir` — the PyPI name is held
> by an unrelated placeholder (PEP 541 transfer in progress). Use the
> index URL above. CLI alternative: `cargo install agentir-cli`, or a
> prebuilt binary from GitHub Releases.

## 2. Get a tokenizer (2 min)

```bash
agentir doctor --fetch-tokenizer qwen2.5   # → tokenizer.json, validated
```

This fetches `Qwen/Qwen2.5-7B-Instruct`'s vocab (alias: `qwen2.5`,
`mistral-7b`, or any `org/repo` id; gated repos need a manual
download). Use the `tokenizer.json` from whichever model you
actually serve —
the artifact binds to that tokenizer's vocab, so evaluate against
your production model's file, not a stand-in.

## 3. Compile + inspect (2 min)

```bash
agentir compile your-schema.json --tokenizer tokenizer.json \
  --mask-table-budget 2000 -o out.air
agentir inspect out.air          # IR tree, vocab fingerprint, coverage
agentir explain out.air --tokenizer tokenizer.json \
  --prefix '{"name":' --token 7  # why a token is allowed/blocked, with reason
```

## 4. Constrained generation (5 min)

HF transformers:

```python
import agentir
from agentir.logits import AgentIRLogitsProcessor

session = agentir.compile(open("your-schema.json").read(), "tokenizer.json")
processor = AgentIRLogitsProcessor(session, prompt_length=len(prompt_ids))
out = model.generate(prompt_ids, logits_processor=[processor])
session.finish()   # raises IncompleteOutputError if generation stopped early
```

vLLM: `python examples/vllm_constrained.py --schema your-schema.json
--tokenizer tokenizer.json --air out.air` — loads via vLLM's
custom-logits-processor hook, no vLLM fork required.
MLX: `agentir.mlx_logits.AgentIRMlxProcessor`.
SGLang: `agentir.sglang_grammar`.

## 5. Agents (3 min)

MCP: `agentir-mcp` (stdio; `pip install 'agentir[mcp]'`) — tools:
`agentir_validate_schema`, `agentir_compile_schema`,
`agentir_inspect_artifact`, `agentir_mask_preview`.

Console: `agentir-console` → http://127.0.0.1:8080/playground.html —
validate, compile, and constrained-decode live against your tokenizer.

## What to evaluate

- **First-pass validity**: malformed JSON across N structured calls.
- **Overhead**: compile time vs saved retry/correction passes; decode
  latency delta vs unconstrained.
- **Explainability**: `agentir explain` per-token reasons vs a black-box
  constraint library.
- **Evidence**: `agentir audit` / `agentir export` — everything the
  workspace records is exportable and replay-verifiable.

Reference numbers and methodology: `docs/evaluation/`.
Report issues: https://github.com/creova-gif/agentir/issues
