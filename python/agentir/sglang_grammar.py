"""SGLang grammar backend for AgentIR mask sessions.

The no-fork serving integration: SGLang's
``sglang.srt.constrained.base_grammar_backend`` exposes
``register_grammar_backend(name, init_func)`` — a third-party registry
consulted *before* the built-in xgrammar/outlines/llguidance dispatch.
``import agentir.sglang_grammar`` registers the backend and appends
``agentir`` to the CLI's ``--grammar-backend`` choices; launching a
server afterwards (`launch_server`, `python -m sglang.launch_server`
with the import preloaded via ``sitecustomize``/``PYTHONSTARTUP`` or a
wrapper script) selects AgentIR for the *native* ``json_schema``
request path — ``response_format={"type": "json_schema", ...}`` lands
in ``dispatch_json`` unchanged.

Unlike the vLLM logits-processor path, this is the schema-level seam:
each request's ``json_schema`` is compiled once to an ``.air`` artifact
(kept in SGLang's byte-bounded grammar LRU; in-flight requests get an
independent ``MaskSession`` via ``copy()``), and masks fill the
backend-owned ``vocab_mask`` — a bool tensor here since allocation,
fill, move, and apply are all backend methods.

Scope notes (honest limits):
- ``rollback`` rebuilds the session and re-feeds accepted tokens —
  spec-decode rollbacks are rare and bounded by draft length.
- ``try_accept_tokens`` declines to probe (session has no cheap clone);
  speculative verification falls back to per-token accepts.
- The ``vocab_mask`` bool format is backend-owned; schedulers that
  reach around the backend statics (e.g. ``set_token_filter``) assume
  the packed-bitmask convention and are v0 no-ops here.
- Verified API surface: sglang 1.0.1 aarch64 wheel —
  ``GRAMMAR_BACKEND_REGISTRY`` consulted first in
  ``create_grammar_backend``; ``init_func`` receives
  ``(server_args, tokenizer, vocab_size, eos_token_ids)``.

With no ``sglang`` installed the classes subclass empty stand-ins, so
dispatch/fill/accept stay unit-testable on CPU.
"""

from __future__ import annotations

import os
import tempfile
from collections.abc import Sequence
from typing import Any

from ._mask_bias import mask_words_bool
from .agentir import (
    ArtifactError,
    SchemaError,
    TokenizerError,
    compile_artifact,
    session_from_artifact,
)

try:  # sglang is a soft dependency — real ABCs when present.
    from sglang.srt.constrained.base_grammar_backend import (
        BaseGrammarBackend as _BackendBase,
    )
    from sglang.srt.constrained.base_grammar_backend import (
        BaseGrammarObject as _ObjectBase,
    )
    from sglang.srt.constrained.base_grammar_backend import (
        InvalidGrammarObject as _InvalidGrammar,
    )
except ImportError:  # exercised only without sglang

    class _ObjectBase:
        def __init__(self):
            self._finished = False
            self.current_token = None
            self.grammar_stats = None

        @property
        def finished(self):
            return self._finished

        @finished.setter
        def finished(self, v):
            self._finished = v

    class _BackendBase:
        def __init__(self, cache_limit_bytes=None):
            self.cache_limit_bytes = cache_limit_bytes

    class _InvalidGrammar(_ObjectBase):
        def __init__(self, error_message="invalid grammar"):
            super().__init__()
            self.error_message = error_message


def _write_tokenizer_json(tokenizer: Any, dir_path: str) -> str:
    """Extract an HF fast tokenizer's serialized tokenizer.json.

    SGLang passes the model's HF tokenizer object, not a path — AgentIR
    binds vocabularies from tokenizer.json, so serialize the fast
    backend once per backend init.
    """
    backend = getattr(tokenizer, "backend_tokenizer", None)
    if backend is None:
        backend = getattr(tokenizer, "_tokenizer", None)
    if backend is None:
        raise ValueError(
            "agentir grammar backend needs an HF fast tokenizer "
            "(backend_tokenizer) to serialize tokenizer.json; got "
            f"{type(tokenizer).__name__}"
        )
    path = os.path.join(dir_path, "tokenizer.json")
    with open(path, "w") as f:
        f.write(backend.to_str())
    return path


class AgentIRGrammar(_ObjectBase):
    """One decode session over a compiled ``.air`` artifact.

    SGLang caches the dispatched object and ``copy()``s it per
    in-flight request — decode state never crosses copies (a copy is a
    fresh session on the same artifact, matching xgrammar's
    GrammarMatcher-from-CompiledGrammar semantics).
    """

    def __init__(
        self,
        air_path: str,
        tokenizer_json_path: str,
        vocab_size: int,
        eos_token_ids: Sequence[int],
    ) -> None:
        super().__init__()
        self._air_path = air_path
        self._tok_path = tokenizer_json_path
        self._vocab_size = vocab_size
        self._eos = set(eos_token_ids)
        self._session = session_from_artifact(air_path, tokenizer_json_path)
        self._accepted: list[int] = []

    # -- grammar-object surface --------------------------------------

    def accept_token(self, token: int) -> None:
        if self.is_terminated():
            return
        self.current_token = token
        self._session.feed_ids([token])
        self._accepted.append(token)
        if self._session.is_complete() or token in self._eos:
            self.finished = True

    def rollback(self, k: int) -> None:
        if k < 0:
            raise ValueError(f"rollback count must be non-negative, got {k}")
        if k == 0:
            return
        keep = self._accepted[:-k] if k < len(self._accepted) else []
        self._accepted = list(keep)
        # No checkpointing in MaskSession — rebuild and replay (bounded
        # by draft length on the spec-decode path that calls this).
        self._session = session_from_artifact(self._air_path, self._tok_path)
        if keep:
            self._session.feed_ids(list(keep))
        self.finished = False

    def is_terminated(self) -> bool:
        return bool(self.finished)

    def allocate_vocab_mask(self, vocab_size: int, batch_size: int, device: Any) -> Any:
        import torch

        return torch.ones((batch_size, vocab_size), dtype=torch.bool, device=device)

    def fill_vocab_mask(self, vocab_mask: Any, idx: int) -> None:
        if self.is_terminated():
            return
        vocab_mask[idx] = mask_words_bool(
            self._session, self._vocab_size, vocab_mask.device
        )

    @staticmethod
    def reset_vocab_mask(vocab_mask: Any) -> None:
        vocab_mask.fill_(True)

    @staticmethod
    def move_vocab_mask(vocab_mask: Any, device: Any) -> Any:
        return vocab_mask.to(device, non_blocking=True)

    @staticmethod
    def apply_vocab_mask(logits: Any, vocab_mask: Any) -> None:
        logits.masked_fill_(~vocab_mask, float("-inf"))

    def copy(self) -> AgentIRGrammar:
        return AgentIRGrammar(
            self._air_path, self._tok_path, self._vocab_size, self._eos
        )

    def memory_size_bytes(self) -> int | None:
        try:
            return os.path.getsize(self._air_path)
        except OSError:
            return None


class AgentIRGrammarBackend(_BackendBase):
    """``--grammar-backend agentir`` — dispatch per-request
    ``json_schema`` through the AgentIR compile path.

    init_func signature per ``create_grammar_backend``:
    ``(server_args, tokenizer, vocab_size, eos_token_ids)``.
    """

    def __init__(
        self,
        server_args: Any,
        tokenizer: Any,
        vocab_size: int,
        eos_token_ids: list[int] | None = None,
        cache_limit_bytes: int | None = None,
    ) -> None:
        super().__init__(cache_limit_bytes=cache_limit_bytes)
        self._tmpdir = tempfile.mkdtemp(prefix="agentir-grammar-")
        self._tok_path = _write_tokenizer_json(tokenizer, self._tmpdir)
        self._vocab_size = vocab_size
        self._eos = list(eos_token_ids or [])
        self._counter = 0

    # -- dispatch -----------------------------------------------------

    def dispatch_json(self, key_string: str):
        self._counter += 1
        air = os.path.join(self._tmpdir, f"grammar-{self._counter}.air")
        try:
            compile_artifact(key_string, air)
        except (SchemaError, TokenizerError, ArtifactError, ValueError, OSError) as e:
            # Failed compiles ride SGLang's convention — the object
            # carries the error message back to the request.
            return _InvalidGrammar(f"agentir dispatch_json: {e}")
        return AgentIRGrammar(
            air, self._tok_path, self._vocab_size, self._eos
        )


def register(name: str = "agentir") -> None:
    """Register the backend + extend the CLI's ``--grammar-backend``
    choices. Idempotent — safe to call from ``sitecustomize`` or a
    wrapper script before ``launch_server``."""
    from sglang.srt.arg_groups.choices import GRAMMAR_BACKEND_CHOICES
    from sglang.srt.constrained.base_grammar_backend import (
        register_grammar_backend,
    )

    register_grammar_backend(
        name,
        lambda server_args, tokenizer, vocab_size, eos_token_ids: (
            AgentIRGrammarBackend(
                server_args, tokenizer, vocab_size, eos_token_ids
            )
        ),
    )
    if name not in GRAMMAR_BACKEND_CHOICES:
        GRAMMAR_BACKEND_CHOICES.append(name)


try:
    register()
except ImportError:
    pass  # no sglang — module still importable for tests
