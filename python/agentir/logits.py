"""HF `LogitsProcessor` integration for AgentIR mask sessions.

Usage:

    import agentir
    from agentir.logits import AgentIRLogitsProcessor

    session = agentir.compile(schema_json, "tokenizer.json")
    processor = AgentIRLogitsProcessor(session, prompt_length=len(prompt_ids))
    out = model.generate(prompt_ids, logits_processor=[processor], ...)
    session.finish()  # IncompleteOutputError if generation stopped early

Contract notes (v0):

- **Batching.** Use `AgentIRLogitsProcessor` for a single sequence or
  `AgentIRBatchProcessor` for batch >1 — one independent
  `MaskSession` per row, each row's mask applied to its own logits.
  Rows may complete at different steps; completed rows are unmasked.
- `prompt_length` = number of leading `input_ids` that are prompt, not
  generated output. The processor feeds only tokens *after* the prompt
  into the session, once each, as `input_ids` grows.
- `is_complete()` → the processor stops masking (returns scores
  unchanged). Emit EOS via your generation config; `session.finish()`
  is the authoritative end-of-generation check.
- torch is imported lazily — the module itself imports without it.
"""

from __future__ import annotations

from collections.abc import Sequence
from typing import Any

from agentir._mask_bias import liveness_decision, resolve_prompt_length


class AgentIRLogitsProcessor:
    """HF-compatible logits processor applying an AgentIR `MaskSession`.

    Implements the `LogitsProcessor` protocol (`__call__(input_ids,
    scores) -> scores`) without subclassing, so it also works with
    libraries that duck-type the interface.
    """

    def __init__(
        self,
        session: Any,
        prompt_length: int | None = None,
        progress_bias: float = 0.0,
        strict_progress: bool = False,
    ) -> None:
        self.session = session
        # Absolute index into input_ids of the next *generated* token
        # not yet fed to the session.
        self._next_idx = resolve_prompt_length(prompt_length)
        # Optional anti-livelock nudges (liveness, not conformance):
        # `progress_bias` subtracts from allowed whitespace-only tokens
        # at `clean` between-lexeme states; `strict_progress` masks them
        # out entirely — sound because whitespace is never REQUIRED in
        # JSON (compact output is always conformant). Pending string/int
        # states are unaffected: whitespace there is content. Strict mode
        # guarantees every emitted token changes the decode state.
        self._progress_bias = float(progress_bias)
        self._strict_progress = bool(strict_progress)
        self._vacuous_ids: Any = None
        self._bit_shifts: Any = None

    def _feed_new_ids(self, input_ids: Any) -> None:
        """Feed generated tokens seen since the last call."""
        # HF passes (batch, seq); v0 supports batch=1.
        seq = input_ids[0] if getattr(input_ids, "dim", lambda: 1)() > 1 else input_ids
        n = len(seq)
        if n <= self._next_idx:
            return
        if new_ids := [int(t) for t in seq[self._next_idx :]]:
            self._next_idx = n
            # Feed one at a time and stop at document completion —
            # the processor unmasks after `is_complete()` by design,
            # so post-document tokens (EOS etc.) are outside the
            # mask's scope and must not error the session.
            for tid in new_ids:
                if self.session.is_complete():
                    break
                self.session.feed_ids([tid])

    def _allowed_bool_mask(self) -> Any:
        """Mask words → bool tensor, True = token allowed.

        Recomputed every call: the mask is state-dependent and the
        session mutates as tokens are fed. `mask_words()` is the
        memcpy-priced binding (vs `bitmask()`'s per-id loop) — ~1ms vs
        ~0.001ms at 151k vocab, and `frombuffer` avoids the per-byte
        Python list materialization (~6x faster end to end).
        """
        import torch

        vocab = self.session.vocab_size()
        raw = self.session.mask_words()
        if self._bit_shifts is None:
            self._bit_shifts = torch.arange(8, dtype=torch.uint8)
        byte_t = torch.frombuffer(bytearray(raw), dtype=torch.uint8)
        bits = ((byte_t.unsqueeze(-1) >> self._bit_shifts) & 1).bool()
        return bits.flatten()[:vocab]

    def _apply(self, scores: Any) -> Any:
        """Mask + optional liveness nudges onto one (vocab,) score row."""
        import torch

        allowed = self._allowed_bool_mask()
        # Models may pad the LM head beyond the tokenizer's real vocab
        # (Qwen2.5: 151,936 logits vs 151,665 token ids). Padding ids are
        # never valid output — extend the mask with False.
        target = scores.size(-1)
        if allowed.numel() < target:
            pad = torch.zeros(target - allowed.numel(), dtype=torch.bool)
            allowed = torch.cat([allowed, pad])
        allowed = allowed.to(device=scores.device)
        block_ids, bias_ids = liveness_decision(
            self.session, self._progress_bias, self._strict_progress
        )
        if block_ids or bias_ids:
            if self._vacuous_ids is None:
                self._vacuous_ids = torch.tensor(
                    block_ids or bias_ids, dtype=torch.long, device=scores.device
                )
            if block_ids:
                allowed = allowed.clone()
                allowed[self._vacuous_ids] = False
            else:
                # Bias before masking — disallowed ids get -inf anyway.
                scores = scores.clone()
                scores[..., self._vacuous_ids] -= self._progress_bias
        neg = torch.finfo(scores.dtype).min
        return scores.masked_fill(~allowed, neg)

    def __call__(self, input_ids: Any, scores: Any) -> Any:
        self._feed_new_ids(input_ids)
        if self.session.is_complete():
            return scores
        masked = self._apply(scores[-1])
        out = scores.clone()
        out[-1] = masked
        return out

    # Convenience for callers that drive the decode loop manually.
    def feed(self, new_ids: Sequence[int]) -> None:
        self.session.feed_ids([int(i) for i in new_ids])


class AgentIRBatchProcessor:
    """Batch >1 variant: one independent `MaskSession` per row.

    Each row carries its own decode cursor — the same generated-column
    window feeds every session, but each stops at its own
    `is_complete()`. Rows may complete at different steps; completed
    rows are returned unmasked so EOS/rag-vocab can flow.

    This is the same seam a serving-stack hook (vLLM/SGLang logits
    processor, `plugins/`) uses: request → session map, per-request
    masks applied to per-request logits.
    """

    def __init__(
        self,
        sessions: Sequence[Any],
        prompt_length: int | None = None,
        progress_bias: float = 0.0,
        strict_progress: bool = False,
    ) -> None:
        if not sessions:
            raise ValueError("AgentIRBatchProcessor needs >= 1 session")
        prompt_length = resolve_prompt_length(prompt_length)
        # Reuse the single-row machinery per session — one delegate per
        # row keeps the mask/vacuous-cache logic in exactly one place.
        self._rows = [
            AgentIRLogitsProcessor(
                s,
                prompt_length=prompt_length,
                progress_bias=progress_bias,
                strict_progress=strict_progress,
            )
            for s in sessions
        ]
        self.sessions = list(sessions)

    def __call__(self, input_ids: Any, scores: Any) -> Any:
        # input_ids: (batch, seq); scores: (batch, vocab). HF batches are
        # rectangular, so all rows share the generated-token window —
        # feed it per row via each delegate's own cursor.
        for row, proc in enumerate(self._rows):
            proc._feed_new_ids(input_ids[row : row + 1])
        out = scores.clone()
        for row, proc in enumerate(self._rows):
            if proc.session.is_complete():
                continue
            out[row] = proc._apply(scores[row])
        return out
