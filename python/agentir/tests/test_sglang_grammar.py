"""AgentIR SGLang grammar backend — the BaseGrammarObject/Backend
surface driven on CPU with fakes (sglang itself is a soft dep; the
classes subclass stand-ins without it).

Verified against the real sglang 1.0.1 wheel: GRAMMAR_BACKEND_REGISTRY
consulted first in create_grammar_backend; init_func receives
(server_args, tokenizer, vocab_size, eos_token_ids); failed compiles
return InvalidGrammarObject carrying the error to the request.
"""

import os
import tempfile
import unittest
from typing import ClassVar
from unittest.mock import patch

import agentir
from agentir import sglang_grammar as sg


class _FakeBackendTokenizer:
    def to_str(self):
        return '{"fake":"tokenizer-json"}'


class _FakeHfTokenizer:
    backend_tokenizer: ClassVar = _FakeBackendTokenizer()


class _FakeSession:
    """Duck-typed MaskSession — tracks fed ids, answers a fixed mask."""

    instances: ClassVar[list] = []

    def __init__(self, air, tok):
        self.fed = []
        self.complete_after = None
        _FakeSession.instances.append(self)

    def feed_ids(self, ids):
        self.fed.extend(ids)

    def is_complete(self):
        return (
            self.complete_after is not None
            and len(self.fed) >= self.complete_after
        )

    def mask_words(self):
        return bytes([0b00000111])  # ids 0,1,2 allowed

    def vocab_size(self):
        return 8


def _grammar(tmpdir, eos=()):
    air = os.path.join(tmpdir, "g.air")
    with open(air, "wb") as f:
        f.write(b"{}")
    tok = os.path.join(tmpdir, "tokenizer.json")
    with open(tok, "w") as f:
        f.write("{}")
    return sg.AgentIRGrammar(air, tok, vocab_size=8, eos_token_ids=list(eos))


class TestGrammarObject(unittest.TestCase):
    def setUp(self):
        _FakeSession.instances.clear()
        self.tmp = tempfile.mkdtemp()
        # Sessions stay faked for the test's lifetime — copy()/rollback
        # rebuild sessions after the construction patch would exit.
        patcher = patch.object(sg, "session_from_artifact", _FakeSession)
        patcher.start()
        self.addCleanup(patcher.stop)

    def test_accept_tracks_and_completes(self):
        g = _grammar(self.tmp)
        g.accept_token(1)
        self.assertFalse(g.is_terminated())
        g._session.complete_after = 2
        g.accept_token(2)
        self.assertTrue(g.is_terminated())

    def test_accept_eos_terminates(self):
        g = _grammar(self.tmp, eos=[5])
        g.accept_token(5)
        self.assertTrue(g.is_terminated())

    def test_accept_after_terminated_noop(self):
        g = _grammar(self.tmp, eos=[5])
        g.accept_token(5)
        g.accept_token(1)
        self.assertEqual(g._session.fed, [5])

    def test_fill_vocab_mask_writes_row(self):
        import torch

        g = _grammar(self.tmp)
        mask = g.allocate_vocab_mask(8, 2, torch.device("cpu"))
        g.fill_vocab_mask(mask, 1)
        self.assertEqual(mask[1].tolist(), [True, True, True] + [False] * 5)
        self.assertTrue(mask[0].all())  # untouched row stays allowed

    def test_apply_vocab_mask_negates(self):
        import torch

        g = _grammar(self.tmp)
        mask = g.allocate_vocab_mask(8, 1, torch.device("cpu"))
        g.fill_vocab_mask(mask, 0)
        logits = torch.zeros(1, 8)
        sg.AgentIRGrammar.apply_vocab_mask(logits, mask)
        self.assertTrue(torch.isinf(logits[0, 5]) and logits[0, 5] < 0)
        self.assertEqual(logits[0, 0].item(), 0.0)

    def test_terminated_row_skips_fill(self):
        import torch

        g = _grammar(self.tmp, eos=[5])
        g.accept_token(5)
        mask = g.allocate_vocab_mask(8, 1, torch.device("cpu"))
        g.fill_vocab_mask(mask, 0)
        self.assertTrue(mask[0].all())

    def test_rollback_replays_prefix(self):
        g = _grammar(self.tmp)
        for t in (0, 1, 2):
            g.accept_token(t)
        g.rollback(2)
        # Fresh session fed only the surviving prefix.
        self.assertEqual(len(_FakeSession.instances), 2)
        self.assertEqual(_FakeSession.instances[-1].fed, [0])
        self.assertFalse(g.is_terminated())

    def test_copy_is_fresh_session_same_artifact(self):
        g = _grammar(self.tmp)
        g.accept_token(1)
        c = g.copy()
        self.assertIsNot(c._session, g._session)
        self.assertEqual(c._air_path, g._air_path)
        self.assertEqual(_FakeSession.instances[-1].fed, [])

    def test_memory_size_bytes(self):
        g = _grammar(self.tmp)
        self.assertEqual(g.memory_size_bytes(), 2)


class TestBackend(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp()

    def test_init_writes_tokenizer_json(self):
        b = sg.AgentIRGrammarBackend(
            server_args=None,
            tokenizer=_FakeHfTokenizer(),
            vocab_size=8,
            eos_token_ids=[5],
        )
        self.assertTrue(os.path.exists(b._tok_path))
        with open(b._tok_path) as f:
            self.assertEqual(f.read(), '{"fake":"tokenizer-json"}')

    def test_init_rejects_non_fast_tokenizer(self):
        with self.assertRaises(ValueError):
            sg.AgentIRGrammarBackend(
                server_args=None, tokenizer=object(), vocab_size=8,
                eos_token_ids=[],
            )

    def test_dispatch_json_compiles_and_returns_grammar(self):
        b = sg.AgentIRGrammarBackend(
            server_args=None, tokenizer=_FakeHfTokenizer(),
            vocab_size=8, eos_token_ids=[],
        )
        def fake_compile(s, p):
            with open(p, "wb") as f:
                f.write(b"{}")

        with patch.object(
            sg, "compile_artifact", fake_compile
        ), patch.object(sg, "session_from_artifact", _FakeSession):
            g = b.dispatch_json('{"type":"object"}')
        self.assertIsInstance(g, sg.AgentIRGrammar)

    def test_dispatch_json_failure_returns_invalid_grammar(self):
        b = sg.AgentIRGrammarBackend(
            server_args=None, tokenizer=_FakeHfTokenizer(),
            vocab_size=8, eos_token_ids=[],
        )

        def boom(s, p):
            raise agentir.SchemaError("bad schema")

        with patch.object(sg, "compile_artifact", boom):
            g = b.dispatch_json("junk")
        self.assertTrue(hasattr(g, "error_message"))
        self.assertIn("bad schema", g.error_message)


if __name__ == "__main__":
    unittest.main()
