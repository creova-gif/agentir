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

### mlx-lm `logits_processors` — shipped (`agentir.mlx_logits`)

```python
import agentir
from agentir.mlx_logits import AgentIRMlxProcessor
from mlx_lm import stream_generate
from mlx_lm.sample_utils import make_sampler

session = agentir.session_from_artifact("schema.air", "tokenizer.json")
processor = AgentIRMlxProcessor(session, prompt_length=len(prompt_ids))
for resp in stream_generate(model, tok, prompt_ids,
                            sampler=make_sampler(temp=0.0),
                            logits_processors=[processor]):
    ...
session.finish()
```

`AgentIRMlxProcessor` implements the mlx-lm processor contract
(`__call__(tokens, logits) -> logits`) — the same shape as HF, mx
arrays instead of torch. mlx and numpy are imported lazily inside
`__call__`; the module loads without them. The mask applies as an
additive bias (`0` / `-inf`), measured ~8x cheaper than `mx.where`
at 151k vocab, and the LM-head is padded with `-inf` when it exceeds
the tokenizer vocab. `strict_progress=True` additionally blocks
whitespace/vacuous tokens at `clean` states so a decode cannot stall
in optional whitespace forever.

Verified inside real serving-path generation
(`benchmarks/mlx_serve.py`, `stream_generate` — the decode path
`mlx_lm.server` wraps): conformant output, `finish` ok, 100% table
hits at `live_computes=0` on the person schema.

v0 constraint: **single sequence** — `stream_generate` is
single-request; per-request sessions map onto per-request sequences
the same way as the HF batch processor.

### vLLM custom logits processor — shipped (`agentir.vllm_logits`)

The no-fork path: vLLM V1 loads subclassed
`vllm.v1.worker.gpu.sample.logits_processor.LogitsProcessor` classes at
engine init — no patch, no fork:

```python
from vllm import LLM, SamplingParams

llm = LLM(
    model="Qwen/Qwen2.5-0.5B-Instruct",
    logits_processors=["agentir.vllm_logits:AgentIRVllmProcessor"],
)
sp = SamplingParams(
    temperature=0.0,
    max_tokens=256,
    extra_args={
        "agentir_air": "out.air",              # compiled .air artifact
        "agentir_tokenizer": "tokenizer.json", # or AGENTIR_TOKENIZER env
    },
)
llm.generate([prompt], sp)
```

Server mode:

```bash
AGENTIR_TOKENIZER=/abs/tokenizer.json \
vllm serve MODEL --logits-processors agentir.vllm_logits:AgentIRVllmProcessor

# per request:
curl .../v1/chat/completions -d '{
  "model": "MODEL", "messages": [...],
  "vllm_xargs": {"agentir_air": "/abs/out.air"}
}'
```

Contract: each admitted request carrying `agentir_air` (or the
`AGENTIR_AIR` env default) gets an independent `MaskSession` keyed by
persistent-batch slot; `add_request` resets its slot unconditionally —
slots recycle through a free list, so state can't leak between
requests. `agentir_tokenizer` resolves per request then falls back to
`AGENTIR_TOKENIZER`; requests with no artifact are left fully unmasked
(`add_request` → False lets the sampler skip the pipeline). Malformed
args fail at admission via `validate_params`, never in the sampler.
`ctx.expanded_idx_mapping` maps logits rows to slots each step;
generated ids are fed from `req_states.all_token_ids` between
`prompt_len` and `total_len` — prompt ids never enter the session.

Verification status (vllm-cpu 0.35.0, real wheel):

- **Contract-verified against the real vLLM types** — inside the Docker
  CI replica with vllm-cpu 0.35.0 installed, the processor subclasses
  the real `LogitsProcessor` ABC (passes the engine's loader check),
  initializes against a real `LogitsProcRequestState`, accepts/declines
  via real `SamplingParams.extra_args`, and masks all 17 positions of a
  conformant decode exactly equal to the session's allowed set before
  unmasking at completion (`scripts/vllm_contract_check.py`).
- **Full engine run blocked by an upstream platform gate** — on
  aarch64, vLLM's standalone CPU model runner (no Triton CPU backend)
  rejects *all* custom logits processors at `VllmConfig` validation:
  "The CPU model runner without Triton does not yet support: custom
  logits processors". Not an AgentIR defect — custom LPs need x86 CPU
  (triton-cpu) or GPU. `scripts/vllm_cpu_e2e.py` runs the real decode
  where a supported box exists.
- Buffer access: `req_states` fields are vLLM buffer wrappers —
  `prompt_len`/`prefill_len` are `UvaBackedTensor` (host read `.np`),
  `all_token_ids`/`total_len` are `StagedWriteTensor` (device view
  `.gpu`). The processor reads through those, plus plain
  tensors/sequences in tests (10 unit tests: enablement, slot
  recycling, feed bookkeeping, masking, completion unmask).
- Speculative-decoding caveat: a request owning several draft rows
  gets the same pre-sampling mask on each — under-constrains later
  draft positions (drafts may be rejected by the FSM anyway);
  correctness is unaffected.

### SGLang grammar backend — shipped (`agentir.sglang_grammar`)

The no-fork serving integration — and the stronger of the two: it
plugs the *native* `json_schema` request path, so
`response_format={"type": "json_schema", ...}` constrains through
AgentIR with no client change.

**Loading:** `import agentir.sglang_grammar` registers the backend and
appends `agentir` to `--grammar-backend` choices
(`GRAMMAR_BACKEND_REGISTRY` is consulted *before* the built-in
xgrammar/outlines/llguidance dispatch). Import via `sitecustomize`,
`PYTHONSTARTUP`, or a launcher wrapper before `launch_server`, then
serve with `--grammar-backend agentir`.

**Contract (verified sglang 1.0.1, `scripts/sglang_contract_check.py`):**
- `init_func(server_args, tokenizer, vocab_size, eos_token_ids)` →
  `AgentIRGrammarBackend`. The HF fast tokenizer's `backend_tokenizer`
  is serialized once to tokenizer.json (AgentIR binds vocabularies by
  file).
- `dispatch_json(schema)` compiles the per-request schema to an
  `.air` artifact → `AgentIRGrammar` wrapping a fresh `MaskSession`.
  Compile failures return `InvalidGrammarObject` (error reaches the
  request, never a crash).
- The grammar object is the per-request decode session:
  `accept_token`→`feed_ids`, `is_terminated`→`is_complete`/EOS,
  `copy()`→fresh session (SGLang's grammar LRU caches compiled
  objects; decode state never crosses copies).
- `vocab_mask` is a backend-owned **bool tensor** (`allocate`/`fill`/
  `move`/`reset`/`apply` are all ours — True = allowed);
  `apply_vocab_mask` is `masked_fill_(-inf)`.
- `rollback(k)` rebuilds + replays accepted tokens (no session
  checkpoints; bounded by draft length on spec-decode paths).
- `try_accept_tokens` declines to probe (no cheap session clone) —
  spec-decode verification falls back to per-token accepts.
- `set_token_filter`/packed-bitmask interop paths are v0 no-ops —
  schedulers that reach around backend statics assume xgrammar's
  packed format.

Verified: real `BaseGrammarObject`/`BaseGrammarBackend` subclass
checks, real Qwen tokenizer → `dispatch_json` → 11-step conformant
decode, `copy()` independence, `InvalidGrammarObject` path, registry
priority + CLI choice extension — 13 CPU unit tests +
`scripts/sglang_contract_check.py` (runs in agentir-ci). Engine e2e
needs GPU-capable sglang.

## Error mapping (Rust taxonomy → Python exceptions)

| Rust error | Python exception | When |
|---|---|---|
| `SchemaError` | `agentir.SchemaError` | compile(): dialect violation, unsupported keyword/type, depth/budget |
| `TokenizerError` | `agentir.TokenizerError` | tokenizer.json load failure, hash mismatch (artifact path, later) |
| `DecodeError::DeadEnd` | `agentir.DeadEndError` | `feed_*` produced text the schema rejects; also all-masked states surface here on next feed |
| `DecodeError::IncompleteOutput` | `agentir.IncompleteOutputError` | `finish()` when EOS/budget arrived mid-document or mid-lexeme |
| `DecodeError::BackendFailure` | `RuntimeError` | undecodable token id fed, mask-backend failure |
| `ArtifactError` | `agentir.ArtifactError` | `session_from_artifact` loading `.air` (`Artifact::load`): `Corrupt{offset,reason}`, `VersionSkew{found,supported}`, `InvalidStructure`; `compile_artifact` on serialize failure |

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
  package `agentir/` ships `__init__.py`, `logits.py`, `mlx_logits.py`,
  `vllm_logits.py`, `_mask_bias.py`, `console.py`, `mcp_server.py`,
  `tests/` (in-tree test package).
- Wheel: `/opt/anaconda3/bin/python3.11 -m maturin build
  --interpreter /opt/anaconda3/bin/python3.11` →
  `target/wheels/agentir-*.whl` (cp311 verified; torch is an optional
  runtime dep, not a wheel dep). `pip install` from the wheel verified
  locally (macOS arm64) and in Docker (`agentir-ci`, manylinux aarch64
  — the vLLM contract check ran against an installed wheel).
- `agentir-py` is cdylib-only + `extension-module`: `cargo build`/`test`
  never link libpython (anaconda @rpath issue avoided); symbols resolve at
  import inside the interpreter — standard wheel configuration.
- Platform matrix: macOS arm64 and linux aarch64 (Docker `agentir-ci`)
  wheel-verified. Release wheels for linux/x86_64 and macOS x86_64 are a
  Phase-3/4 CI task (`maturin build --release` + cibuildwheel or manual
  matrix).
- crates.io publication of `agentir-core` is optional; the product
  surface is the wheel.
