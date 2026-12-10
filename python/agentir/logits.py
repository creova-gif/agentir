"""HF `LogitsProcessor` integration for AgentIR mask sessions.

Usage:

    import agentir
    from agentir.logits import AgentIRLogitsProcessor

    session = agentir.compile(schema_json, "tokenizer.json")
    processor = AgentIRLogitsProcessor(session, prompt_length=len(prompt_ids))
    out = model.generate(prompt_ids, logits_processor=[processor], ...)
    session.finish()  # IncompleteOutputError if generation stopped early

Contract notes (v0):

- **Batch size 1.** All rows in a batch would share one decode cursor;
  batched constrained decoding is not supported yet.
- `prompt_length` = number of leading `input_ids` that are prompt, not
  generated output. The processor feeds only tokens *after* the prompt
  into the session, once each, as `input_ids` grows.
- `is_complete()` → the processor stops masking (returns scores
  unchanged). Emit EOS via your generation config; `session.finish()`
  is the authoritative end-of-generation check.
- torch is imported lazily — the module itself imports without it.
"""

from __future__ import annotations

from typing import Any, Sequence


class AgentIRLogitsProcessor:
    """HF-compatible logits processor applying an AgentIR `MaskSession`.

    Implements the `LogitsProcessor` protocol (`__call__(input_ids,
    scores) -> scores`) without subclassing, so it also works with
    libraries that duck-type the interface.
    """

    def __init__(self, session: Any, prompt_length: int = 0) -> None:
        self.session = session
        # Absolute index into input_ids of the next *generated* token
        # not yet fed to the session.
        self._next_idx = prompt_length

    def _feed_new_ids(self, input_ids: Any) -> None:
        """Feed generated tokens seen since the last call."""
        # HF passes (batch, seq); v0 supports batch=1.
        seq = input_ids[0] if getattr(input_ids, "dim", lambda: 1)() > 1 else input_ids
        n = len(seq)
        if n <= self._next_idx:
            return
        new_ids = [int(t) for t in seq[self._next_idx :]]
        self._next_idx = n
        if new_ids:
            self.session.feed_ids(new_ids)

    def _allowed_bool_mask(self) -> Any:
        """Bitmask bytes → bool tensor, True = token allowed.

        Recomputed every call: the mask is state-dependent and the
        session mutates as tokens are fed.
        """
        import torch

        vocab = self.session.vocab_size()
        raw = bytes(self.session.bitmask())
        byte_t = torch.tensor(list(raw), dtype=torch.uint8)
        bits = ((byte_t.unsqueeze(-1) >> torch.arange(8, dtype=torch.uint8)) & 1).bool()
        return bits.flatten()[:vocab]

    def __call__(self, input_ids: Any, scores: Any) -> Any:
        import torch

        self._feed_new_ids(input_ids)
        if self.session.is_complete():
            return scores
        allowed = self._allowed_bool_mask()
        # Models may pad the LM head beyond the tokenizer's real vocab
        # (Qwen2.5: 151,936 logits vs 151,665 token ids). Padding ids are
        # never valid output — extend the mask with False.
        target = scores.size(-1)
        if allowed.numel() < target:
            pad = torch.zeros(target - allowed.numel(), dtype=torch.bool)
            allowed = torch.cat([allowed, pad])
        allowed = allowed.to(device=scores.device)
        neg = torch.finfo(scores.dtype).min
        # (vocab,) broadcasts over (batch, vocab); v0 is batch=1 anyway.
        return scores.masked_fill(~allowed, neg)

    # Convenience for callers that drive the decode loop manually.
    def feed(self, new_ids: Sequence[int]) -> None:
        self.session.feed_ids([int(i) for i in new_ids])
