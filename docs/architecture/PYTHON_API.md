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

### HF `LogitsProcessor` usage sketch

```python
class AgentIRProcessor(LogitsProcessor):
    def __init__(self, session):
        self.session = session
    def __call__(self, input_ids, scores):
        if self.session.is_complete():
            return scores  # caller emits EOS
        mask = torch.tensor(
            list(self.session.bitmask()), dtype=torch.uint8
        )
        # expand bits → bool mask over vocab, apply to scores
        ...
        return scores
    def feed(self, new_ids):
        self.session.feed_ids(list(new_ids))
```

(Concrete tensor plumbing lands with the Phase-4 playground/bench harness;
the bitmask format is the stable contract.)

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

- `pyproject.toml` at repo root; maturin backend; `module-name = "agentir"`.
- Wheel: `python3 -m maturin build` → `target/wheels/agentir-*.whl`
  (pure Rust extension, no Python sources in v0).
- `agentir-py` is cdylib-only + `extension-module`: `cargo build`/`test`
  never link libpython (anaconda @rpath issue avoided); symbols resolve at
  import inside the interpreter — standard wheel configuration.
- Platform matrix: currently macOS arm64 debug-verified. Release wheels
  for linux/x86_64+arm64 and macOS x86_64 are a Phase-3/4 CI task
  (`maturin build --release` + cibuildwheel or manual matrix).
- crates.io publication of `agentir-core` is optional; the product
  surface is the wheel.
