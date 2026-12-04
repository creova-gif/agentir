# Python API & FFI Error Mapping (v0)

Status: implemented (`agentir-py` crate → `agentir` wheel via maturin).
Satisfies eng-review items Q-2 (FFI error mapping) and A-3 (packaging route).

## Surface

```python
import agentir

session = agentir.compile(schema_json, "/path/to/tokenizer.json")
# session: MaskSession
```

`MaskSession` methods:

| Method | Returns | Notes |
|---|---|---|
| `vocab_size()` | `int` | token count the bitmask covers |
| `bitmask()` | `bytes` | bit `i` of byte `i//8` (LSB-first) = token `i` allowed; `ceil(vocab/8)` bytes |
| `allowed_ids()` | `list[int]` | convenience for small vocabs/tests |
| `is_complete()` | `bool` | doc complete → emit EOS, don't sample |
| `feed_ids(ids)` | `None` | advance cursor with sampled token ids (LogitsProcessor path) |
| `feed_text(text)` | `None` | advance cursor with raw generated text |
| `finish()` | `None`/raises | end-of-generation contract check (see below) |

### HF `LogitsProcessor` — shipped (`agentir.logits`)

```python
import agentir
from agentir.logits import AgentIRLogitsProcessor

session = agentir.compile(schema_json, "tokenizer.json")
processor = AgentIRLogitsProcessor(session, prompt_length=len(prompt_ids))
out = model.generate(prompt_ids, logits_processor=[processor], ...)
session.finish()  # IncompleteOutputError if generation stopped early
```

`AgentIRLogitsProcessor` implements the `LogitsProcessor` protocol
(`__call__(input_ids, scores) -> scores`) by duck-typing — no torch
import at module load; torch is required only when `__call__` runs.
It feeds newly generated token ids into the session automatically
(tracking `prompt_length`), applies the bitmask as `-inf` on disallowed
scores, and passes scores through unchanged once `is_complete()`.

v0 constraints: **batch size 1** (one decode cursor per session) and
`prompt_length` must equal the number of prompt tokens — generated ids
are fed exactly once as `input_ids` grows. `feed(new_ids)` is exposed
for manually-driven decode loops.

## Error mapping (Rust taxonomy → Python exceptions)

| Rust error | Python exception | When |
|---|---|---|
| `SchemaError` | `agentir.SchemaError` | compile(): dialect violation, unsupported keyword/type, depth/budget |
| `TokenizerError` | `agentir.TokenizerError` | tokenizer.json load failure, hash mismatch (artifact path, later) |
| `DecodeError::DeadEnd` | `agentir.DeadEndError` | `feed_*` produced text the schema rejects; also all-masked states surface here on next feed |
| `DecodeError::IncompleteOutput` | `agentir.IncompleteOutputError` | `finish()` when EOS/budget arrived mid-document or mid-lexeme |
| `DecodeError::BackendFailure` | `RuntimeError` | undecodable token id fed, mask-backend failure |

All AgentIR exceptions subclass `Exception` directly (not `ValueError`) so
callers can distinguish constraint failures from ordinary bad-input errors;
`str(exc)` carries the Rust `Display` text including schema path / reason.

## `IncompleteOutput` contract (plan §17.7)

- `is_complete()` is the cheap per-step check (emit EOS when true).
- `finish()` is the authoritative end check: `Ok` only for a complete
  document with no pending partial lexeme. Premature EOS or token-budget
  exhaustion → `IncompleteOutputError`. Partial output is never silently
  accepted; callers must not execute tools on incomplete results.

## Packaging route (A-3)

- `pyproject.toml` at repo root; maturin backend; mixed Rust/Python
  layout — `python-source = "python"`, native module `agentir.agentir`,
  package `agentir/` ships `__init__.py` + `logits.py`.
- Wheel: `/opt/anaconda3/bin/python3.11 -m maturin build
  --interpreter /opt/anaconda3/bin/python3.11` →
  `target/wheels/agentir-*.whl` (cp311 verified; torch is an optional
  runtime dep, not a wheel dep).
- `agentir-py` is cdylib-only + `extension-module`: `cargo build`/`test`
  never link libpython (anaconda @rpath issue avoided); symbols resolve at
  import inside the interpreter — standard wheel configuration.
- Platform matrix: currently macOS arm64 debug-verified. Release wheels
  for linux/x86_64+arm64 and macOS x86_64 are a Phase-3/4 CI task
  (`maturin build --release` + cibuildwheel or manual matrix).
- crates.io publication of `agentir-core` is optional; the product
  surface is the wheel.
