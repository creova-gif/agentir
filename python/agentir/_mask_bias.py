"""Shared internals for the HF and MLX logits adapters.

Both ``agentir.logits`` and ``agentir.mlx_logits`` layer the same
liveness nudges on top of the session's token mask and the same
prompt-offset bookkeeping; this module is the single source of truth
for *which* token ids get hard-blocked vs soft-biased, so the two
adapters cannot drift apart. Each adapter converts the returned id
lists into backend-native tensor ops.
"""

from __future__ import annotations

import warnings
from collections.abc import Sequence
from typing import Any


def resolve_prompt_length(prompt_length: int | None, *, stacklevel: int = 2) -> int:
    """Unset ``prompt_length`` is the silent-misalignment footgun: every
    input token gets fed as generated output. Warn so the caller can't
    miss it; an explicit ``0`` (empty prompt) stays quiet.
    """
    if prompt_length is None:
        warnings.warn(
            "prompt_length unset — every input token is fed as generated "
            "output; pass prompt_length=len(prompt_ids) to skip the prompt",
            stacklevel=stacklevel + 1,
        )
        return 0
    return prompt_length


def mask_words_bool(session: Any, target_width: int, device: Any) -> Any:
    """Session `mask_words()` → torch bool tensor, True = token allowed.

    Shared by every mask application site (HF logits processor, vLLM
    processor). Recomputed per call: the mask is state-dependent and the
    session mutates as tokens are fed. `mask_words()` is the
    memcpy-priced binding (vs `bitmask()`'s per-id loop) — ~1ms vs
    ~0.001ms at 151k vocab, and `frombuffer` avoids the per-byte Python
    list materialization. Models may pad the LM head beyond the
    tokenizer's real vocab (Qwen2.5: 151,936 logits vs 151,665 ids) —
    padding ids are never valid output, so the mask extends with False.
    """
    import torch

    raw = session.mask_words()
    byte_t = torch.frombuffer(bytearray(raw), dtype=torch.uint8)
    bits = ((byte_t.unsqueeze(-1) >> torch.arange(8, dtype=torch.uint8)) & 1).bool()
    allowed = bits.flatten()[: session.vocab_size()]
    if allowed.numel() < target_width:
        pad = torch.zeros(target_width - allowed.numel(), dtype=torch.bool)
        allowed = torch.cat([allowed, pad])
    return allowed.to(device=device)


def liveness_decision(
    session: Any,
    progress_bias: float = 0.0,
    strict_progress: bool = False,
) -> tuple[Sequence[int], Sequence[int]]:
    """Return ``(block_ids, bias_ids)`` for the session's current state.

    Liveness nudges apply only at ``clean`` between-lexeme states:
    whitespace-only tokens are never *required* in JSON (compact output
    is always conformant), so blocking or biasing them is sound.
    Pending string/int states treat whitespace as content and are left
    untouched. ``strict_progress`` wins over ``progress_bias`` when both
    are set — hard mask, no soft nudge.

    - ``block_ids``: remove from the allowed set (hard mask).
    - ``bias_ids``: stay allowed; subtract ``progress_bias`` (soft).
    """
    if session.state_class() != "clean" or (not strict_progress
                                            and progress_bias <= 0.0):
        return (), ()  # nothing to do — skip the O(vocab) vacuous_ids scan
    vacuous = list(session.vacuous_ids())
    if not vacuous:
        return (), ()
    if strict_progress:
        return vacuous, ()
    if progress_bias > 0.0:
        return (), vacuous
    return (), ()
