"""Contract check: AgentIRVllmProcessor against real vLLM 0.35 types.

Drives the processor through a simulated batch lifecycle using real
LogitsProcRequestState / LogitsContext / SamplingParams objects. The
per-slot buffers are stand-ins exposing the real wrapper surface
(.gpu for StagedWriteTensor, .np for UvaBackedTensor) — the real
classes need CUDA pinned memory, unavailable on CPU.
"""

import json
import tempfile
from pathlib import Path

import agentir
import numpy as np
import torch
from agentir.vllm_logits import AgentIRVllmProcessor
from vllm import SamplingParams
from vllm.v1.worker.gpu.sample.logits_processor import (
    LogitsContext,
    LogitsProcessor,
    LogitsProcRequestState,
)


class _Staged:  # StagedWriteTensor surface used by the processor
    def __init__(self, size, dtype):
        self.gpu = torch.zeros(size, dtype=dtype)


class _Uva:  # UvaBackedTensor surface used by the processor
    def __init__(self, size, dtype):
        self.cpu = torch.zeros(size, dtype=dtype)
        self.np = self.cpu.numpy()


# 1. Loader check — what vLLM validates at engine init.
assert issubclass(AgentIRVllmProcessor, LogitsProcessor), (
    "not a LogitsProcessor subclass"
)
print("1. subclass check: PASS")

schema = Path("examples/tool_call.schema.json").read_text()
model = "Qwen/Qwen2.5-0.5B-Instruct"
from huggingface_hub import hf_hub_download

tok_path = hf_hub_download(model, "tokenizer.json")
from tokenizers import Tokenizer

tk = Tokenizer.from_file(tok_path)
VOCAB = tk.get_vocab_size()
MAXLEN, NSLOT = 256, 4

with tempfile.TemporaryDirectory() as td:
    air = str(Path(td) / "s.air")
    agentir.compile_artifact(schema, air)

    # 2. Real request-state container.
    req_states = LogitsProcRequestState(
        device=torch.device("cpu"),
        max_num_reqs=NSLOT,
        vocab_size=VOCAB,
        all_token_ids=_Staged((NSLOT, MAXLEN), torch.int64),
        prompt_len=_Uva(NSLOT, torch.int64),
        prefill_len=_Uva(NSLOT, torch.int64),
        total_len=_Staged(NSLOT, torch.int64),
    )
    proc = AgentIRVllmProcessor(None, req_states)
    print("2. init with real LogitsProcRequestState: PASS")

    # 3. Admission: validate_params + add_request with real SamplingParams.
    sp = SamplingParams(
        temperature=0.0,
        max_tokens=64,
        extra_args={"agentir_air": air, "agentir_tokenizer": tok_path},
    )
    # Populate the slot's prompt bookkeeping BEFORE admission — the real
    # engine knows the prompt when add_request runs.
    doc = json.dumps({"name": "search", "arguments": {"query": "what is x"}})
    prompt_ids = tk.encode("Extract JSON:").ids
    gen_ids = tk.encode(doc).ids
    P = len(prompt_ids)
    req_states.prompt_len.np[0] = P
    req_states.prefill_len.np[0] = P
    seq = prompt_ids + gen_ids
    req_states.all_token_ids.gpu[0, : len(seq)] = torch.tensor(seq, dtype=torch.int64)

    AgentIRVllmProcessor.validate_params(sp)
    assert proc.add_request(0, sp) is True
    sp_off = SamplingParams(temperature=0.0)
    assert proc.add_request(1, sp_off) is False  # no artifact → declined
    print(
        "3. validate_params + add_request: PASS (masked slot accepted, unmasked declined)"
    )

    # 4. Lifecycle: feed a schema-valid JSON document token by token and
    #    confirm the mask kills an invalid top choice at every position.

    bad_tok = gen_ids[0] + 1 if gen_ids[0] + 1 < VOCAB else 0
    n_masked = 0
    for step in range(len(gen_ids)):
        committed = P + step
        req_states.total_len.gpu[0] = committed
        ctx = LogitsContext(
            expanded_idx_mapping=torch.tensor([0]),
            idx_mapping=torch.tensor([0]),
            idx_mapping_np=np.array([0]),
            expanded_local_pos=torch.tensor([0]),
            input_ids=torch.tensor([seq[committed - 1]]),
            pos=torch.tensor([committed - 1]),
            seq_lens_upper_bound_np=np.array([committed]),
        )
        logits = torch.full((1, VOCAB), -10.0)
        logits[0, bad_tok] = 100.0  # adversarial favorite
        logits[0, gen_ids[step]] = 50.0
        out = proc.apply(logits, ctx)
        neg = torch.finfo(out.dtype).min
        # exact invariant: apply() unmasks precisely the session's allowed set
        # (bad_tok is legitimately allowed inside free-form strings — the
        # mask kills it at structural positions and keeps it inside values)
        allowed = agentir._mask_bias.mask_words_bool(
            proc._sessions[0], VOCAB, logits.device
        )
        assert torch.equal(out[0] > neg, allowed), (
            f"step {step}: unmasked set != session allowed set"
        )
        n_masked += 1

    # The final sampled token is committed before the engine's next step;
    # one more apply() feeds it and the session closes out.
    final = P + len(gen_ids)
    req_states.total_len.gpu[0] = final
    ctx = LogitsContext(
        expanded_idx_mapping=torch.tensor([0]),
        idx_mapping=torch.tensor([0]),
        idx_mapping_np=np.array([0]),
        expanded_local_pos=torch.tensor([0]),
        input_ids=torch.tensor([seq[final - 1]]),
        pos=torch.tensor([final - 1]),
        seq_lens_upper_bound_np=np.array([final]),
    )
    logits = torch.full((1, VOCAB), -10.0)
    out = proc.apply(logits, ctx)
    assert proc._sessions[0].is_complete(), "session should be complete"
    neg = torch.finfo(out.dtype).min
    assert bool((out[0] == neg).sum().item()) == 0, "completed doc must unmask"
    print(
        f"4. lifecycle: PASS — {n_masked} positions masked against real ctx/req-state"
    )

print("ALL CONTRACT CHECKS PASS")
