"""vLLM custom logits processor for AgentIR mask sessions (Model Runner V2).

The no-fork integration path: vLLM loads subclassed
``vllm.v1.worker.gpu.sample.logits_processor.LogitsProcessor`` classes
at engine init — ``LLM(logits_processors=[...])`` offline or
``vllm serve ... --logits-processors agentir.vllm_logits:AgentIRVllmProcessor``
online. Per-request artifacts are selected through
``SamplingParams.extra_args`` (offline) / ``vllm_xargs`` (server REST):

- ``agentir_air`` — path to a compiled ``.air`` artifact. Its presence
  enables the processor for that request; absent → the request is
  unmasked (fail-open — ``add_request`` returns False so the sampler
  can skip the pipeline entirely).
- ``agentir_tokenizer`` — path to the model's ``tokenizer.json``;
  falls back to the ``AGENTIR_TOKENIZER`` env var. ``AGENTIR_AIR``
  env provides a server-wide default artifact.

Each admitted request gets an independent ``MaskSession`` — per-slot
state keyed by the persistent-batch slot index (slots recycle through
a free list; ``add_request`` unconditionally resets its slot, which is
what keeps state from leaking between requests).

Scope notes (honest limits):
- ``ctx.expanded_idx_mapping`` maps logits rows to request slots;
  under speculative decoding a request owns one row per draft token.
  v0 masks every row of an enabled slot with the same pre-sampling
  mask — draft positions beyond the first are under-constrained. The
  FSM still verifies accepted tokens on the next feed, so conformance
  can't break; drafts just waste proposal bandwidth.
- The vLLM custom-processor API is documented as still-evolving; this
  targets the Model Runner V2 surface shipped in vllm-cpu 0.35.0
  (``add_request``/``apply(logits, ctx)``/``ctx.expanded_idx_mapping``,
  ``LogitsProcRequestState`` with ``UvaBackedTensor``/``StagedWriteTensor``
  buffers). Verified against the real classes in the vllm-cpu 0.35.0
  aarch64 wheel — the standalone CPU runner rejects custom processors
  outright (upstream gate, no Triton CPU backend on ARM), so engine
  verification needs x86 CPU or GPU.

With no ``vllm`` installed the class subclasses an empty stand-in, so
the feed/mask logic stays unit-testable on CPU.
"""

import os
from typing import Any

from ._mask_bias import mask_words_bool

try:  # vLLM is a soft dependency — import the real ABC when present.
    from vllm.v1.worker.gpu.sample.logits_processor import (  # noqa: F401
        LogitsContext,
    )
    from vllm.v1.worker.gpu.sample.logits_processor import (
        LogitsProcessor as _Base,
    )
except ImportError:  # exercised only without vllm

    class _Base:  # minimal stand-in; tests drive the duck-typed surface
        pass


def _host_scalar(buf: Any, idx: int) -> int:
    """Read element ``idx`` of a per-slot scalar buffer on the host.

    vLLM 0.35 wraps these: ``UvaBackedTensor`` (``prompt_len``,
    ``prefill_len``) exposes ``.np``; ``StagedWriteTensor``
    (``total_len``) exposes ``.gpu``; tests pass plain sequences.
    """
    for attr in ("np", "cpu", "gpu"):
        t = getattr(buf, attr, None)
        if t is not None and not callable(t):
            return int(t[idx])
    return int(buf[idx])


def _row_slice(buf: Any, slot: int, start: int, end: int) -> list[int]:
    """Read ``buf[slot, start:end]`` as a host list of token ids.

    ``all_token_ids`` is a ``StagedWriteTensor`` — its device view is
    ``.gpu``; tests pass plain tensors/lists.
    """
    t = getattr(buf, "gpu", None)
    if t is None or callable(t):
        t = buf
    row = t[slot][start:end]
    return row.tolist() if hasattr(row, "tolist") else [int(x) for x in row]


class AgentIRVllmProcessor(_Base):
    """Apply an AgentIR ``MaskSession`` per request slot at each
    sampler step.

    Enabled per request via ``extra_args["agentir_air"]`` (or the
    ``AGENTIR_AIR`` env default); requests without an artifact are
    left fully unmasked.
    """

    def __init__(self, vllm_config: Any = None, req_states: Any = None) -> None:
        # req_states is the persistent-batch view: all_token_ids,
        # prompt_len, total_len, prefill_len, device, max_num_reqs.
        self._req_states = req_states
        self._sessions: dict[int, Any] = {}
        self._next_idx: dict[int, int] = {}
        self._default_air = os.environ.get("AGENTIR_AIR")
        self._default_tok = os.environ.get("AGENTIR_TOKENIZER")

    # -- vLLM surface -------------------------------------------------

    @classmethod
    def validate_params(cls, sampling_params: Any) -> None:
        """Fail malformed per-request args at admission, not in the
        sampler. Called by vLLM when the request enters."""
        args = getattr(sampling_params, "extra_args", None) or {}
        air = args.get("agentir_air") or os.environ.get("AGENTIR_AIR")
        if air is None:
            return  # processor disabled for this request — nothing to check
        tok = args.get("agentir_tokenizer") or os.environ.get("AGENTIR_TOKENIZER")
        if tok is None:
            raise ValueError(
                "agentir: `agentir_air` is set but no tokenizer — pass "
                "`agentir_tokenizer` in extra_args or set AGENTIR_TOKENIZER"
            )
        for label, path in (("agentir_air", air), ("agentir_tokenizer", tok)):
            if not os.path.isfile(path):
                raise ValueError(f"agentir: {label} unreadable: {path}")

    def add_request(self, req_idx: int, sampling_params: Any) -> bool:
        """Bind a fresh MaskSession to this slot when the request
        carries an artifact; reset the slot unconditionally so recycled
        slots never leak the previous request's session."""
        args = getattr(sampling_params, "extra_args", None) or {}
        air = args.get("agentir_air") or self._default_air
        self._sessions.pop(req_idx, None)
        self._next_idx.pop(req_idx, None)
        if air is None:
            return False
        tok = args.get("agentir_tokenizer") or self._default_tok
        if tok is None:
            raise ValueError(
                "agentir: `agentir_air` set but no tokenizer — pass "
                "`agentir_tokenizer` or set AGENTIR_TOKENIZER"
            )
        self._sessions[req_idx] = self._make_session(air, tok)
        self._next_idx[req_idx] = self._prompt_len(req_idx)
        return True

    def apply(self, logits: Any, ctx: Any) -> Any:
        """Mask each enabled row against its session's current state.

        Rows map to request slots via ``ctx.expanded_idx_mapping`` —
        row order changes every step, slot identity does not.
        """
        import torch

        neg = torch.finfo(logits.dtype).min
        slots = ctx.expanded_idx_mapping
        slots = slots.tolist() if hasattr(slots, "tolist") else list(slots)
        for row, slot in enumerate(slots[: logits.shape[0]]):
            session = self._sessions.get(int(slot))
            if session is None or session.is_complete():
                continue
            self._feed_slot(int(slot), session)
            if session.is_complete():
                continue  # mask scope ends at document completion
            allowed = mask_words_bool(session, logits.shape[1], logits.device)
            logits[row].masked_fill_(~allowed, neg)
        return logits

    # -- internals ----------------------------------------------------

    def _make_session(self, air: str, tok: str) -> Any:
        """One MaskSession per request — artifact compiled once per
        admission. (Artifact-parse caching is a follow-up if admission
        cost shows up in profiles.)"""
        from .agentir import session_from_artifact

        return session_from_artifact(air, tok)

    def _prompt_len(self, req_idx: int) -> int:
        """Prompt length for this slot — generated-token feeding starts
        after it, so prompt ids never enter the session."""
        rs = self._req_states
        if rs is None:
            return 0
        prompt_len = getattr(rs, "prompt_len", None)
        if prompt_len is None:
            return 0
        return _host_scalar(prompt_len, req_idx)

    def _feed_slot(self, slot: int, session: Any) -> None:
        """Feed tokens generated since the last step to the session —
        the same bookkeeping contract as the HF/MLX processors."""
        rs = self._req_states
        if rs is None:
            return
        nxt = self._next_idx.get(slot, 0)
        total = _host_scalar(rs.total_len, slot)
        if total <= nxt:
            return
        new_ids = _row_slice(rs.all_token_ids, slot, nxt, total)
        self._next_idx[slot] = total
        for tid in new_ids:
            if session.is_complete():
                break
            session.feed_ids([int(tid)])


__all__ = ["AgentIRVllmProcessor"]
