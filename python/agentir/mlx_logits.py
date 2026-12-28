"""MLX-LM `logits_processors` integration for AgentIR mask sessions.

Usage:

    import agentir
    from agentir.mlx_logits import AgentIRMlxProcessor
    from mlx_lm import stream_generate
    from mlx_lm.sample_utils import make_sampler

    session = agentir.compile(schema_json, "tokenizer.json")
    processor = AgentIRMlxProcessor(session, prompt_length=len(prompt_ids))
    for token, _ in stream_generate(
        model, tok, prompt_ids,
        sampler=make_sampler(temp=0.0),
        logits_processors=[processor],
    ):
        ...
    session.finish()  # IncompleteOutputError if generation stopped early

Contract notes (v0):

- ``stream_generate``/``generate_step`` is single-sequence — one
  processor wraps one ``MaskSession``. Per-request sessions map onto
  per-request sequences the same way as the HF batch processor.
- ``prompt_length`` = number of leading tokens that are prompt, not
  generated output. The processor feeds only tokens after the prompt
  into the session, once each, as the token history grows.
- ``is_complete()`` → the processor returns logits unchanged.
- mlx is imported lazily — the module itself imports without it.
"""

from __future__ import annotations

from collections.abc import Sequence
from typing import Any

from agentir._mask_bias import liveness_decision, resolve_prompt_length


class AgentIRMlxProcessor:
    """MLX-compatible logits processor applying an AgentIR `MaskSession`.

    Implements the mlx-lm `logits_processors` contract
    (`__call__(tokens, logits) -> logits`, `tokens` = full 1-D history,
    `logits` = (1, vocab) last-position scores).
    """

    def __init__(
        self,
        session: Any,
        prompt_length: int | None = None,
        progress_bias: float = 0.0,
        strict_progress: bool = False,
    ) -> None:
        self.session = session
        # Absolute index into the token history of the next *generated*
        # token not yet fed to the session.
        self._next_idx = resolve_prompt_length(prompt_length)
        # Same liveness knobs as the HF adapter — see
        # agentir._mask_bias.liveness_decision for the shared truth.
        self._progress_bias = float(progress_bias)
        self._strict_progress = bool(strict_progress)

    def _feed_new_tokens(self, tokens: Any) -> None:
        """Feed generated tokens seen since the last call."""
        n = tokens.shape[0]
        if n <= self._next_idx:
            return
        new_ids = [int(t) for t in tokens[self._next_idx :].tolist()]
        self._next_idx = n
        # Feed one at a time and stop at document completion — the
        # processor unmasks after `is_complete()` by design, so
        # post-document tokens (EOS etc.) stay outside the mask's scope.
        for tid in new_ids:
            if self.session.is_complete():
                break
            self.session.feed_ids([tid])

    def __call__(self, tokens: Any, logits: Any) -> Any:
        if getattr(tokens, "ndim", 1) != 1:
            raise ValueError(
                "tokens must be a 1-D history — single sequence only; "
                "batch>1 needs one processor+MaskSession per row"
            )
        import mlx.core as mx

        self._feed_new_tokens(tokens)
        if self.session.is_complete():
            return logits
        # mask_words() → additive bias (0 = allowed, -inf = blocked).
        # Additive masking is ~8x cheaper than mx.where on MLX
        # (measured 2026-12-17: 0.43ms vs 3.3ms per step at 151k vocab).
        # Models may pad the LM head beyond the tokenizer's real vocab
        # (Qwen2.5: 151,936 logits vs 151,665 ids) — pad -inf so padding
        # is never picked.
        import numpy as np

        vocab = self.session.vocab_size()
        raw = self.session.mask_words()
        bits = np.unpackbits(
            np.frombuffer(bytearray(raw), dtype=np.uint8), bitorder="little"
        )[:vocab].astype(bool)
        block_ids, bias_ids = liveness_decision(
            self.session, self._progress_bias, self._strict_progress
        )
        if block_ids:
            bits[block_ids] = False
        target = logits.shape[-1]
        if bits.shape[0] < target:
            bits = np.concatenate([bits, np.zeros(target - bits.shape[0], bool)])
        bias = np.where(bits, np.float32(0.0), np.float32(-np.inf))
        if bias_ids:
            bias[bias_ids] -= np.float32(self._progress_bias)
        return logits + mx.array(bias)[None, :]

    # Convenience for callers that drive the decode loop manually.
    def feed(self, new_ids: Sequence[int]) -> None:
        ids = [int(i) for i in new_ids]
        # Manually-fed tokens are generated tokens — advance _next_idx
        # past them so a later __call__ doesn't re-feed the same slice
        # (double-feed → mask misalignment).
        self._next_idx += len(ids)
        for tid in ids:
            if self.session.is_complete():
                break
            self.session.feed_ids([tid])
