"""Tests for AgentIRVllmProcessor — the vLLM V1 custom-processor path.

Runs on CPU with fake req_states/ctx/session stand-ins — no vllm, no
GPU, no real artifact needed. Covers: per-request enablement via
extra_args, slot-recycling hygiene, generated-token feed bookkeeping,
mask application, and completion unmasking.
"""

import os
import unittest
from unittest import mock

import torch

from agentir.vllm_logits import AgentIRVllmProcessor


class _FakeReqStates:
    """Persistent-batch view stand-in: all_token_ids, prompt_len,
    total_len as plain CPU tensors."""

    def __init__(self, rows, prompt_lens, total_lens):
        self.all_token_ids = torch.tensor(rows)
        self.prompt_len = torch.tensor(prompt_lens)
        self.total_len = torch.tensor(total_lens)
        self.vocab_size = 16
        self.max_num_reqs = len(rows)
        self.device = torch.device("cpu")


class _FakeCtx:
    def __init__(self, row_to_slot):
        self.expanded_idx_mapping = torch.tensor(row_to_slot)


class _Params:
    def __init__(self, extra_args=None):
        self.extra_args = extra_args


class _FakeSession:
    """Minimal MaskSession stand-in — allowed ids hand-picked so the
    mask itself is verifiable without a real artifact."""

    def __init__(self, allowed_ids, vocab=16, complete_after=None):
        self._allowed = set(allowed_ids)
        self._vocab = vocab
        self._complete_after = complete_after
        self.fed = []

    def vocab_size(self):
        return self._vocab

    def mask_words(self):
        words = bytearray((self._vocab + 7) // 8)
        for i in self._allowed:
            words[i // 8] |= 1 << (i % 8)
        return bytes(words)

    def feed_ids(self, ids):
        self.fed.extend(int(i) for i in ids)

    def is_complete(self):
        return self._complete_after is not None and len(self.fed) >= self._complete_after


class _Proc(AgentIRVllmProcessor):
    """Processor with a scripted session factory — add_request calls
    _make_session per admission, so each call gets a fresh stand-in."""

    def __init__(self, req_states, sessions):
        super().__init__(None, req_states)
        self._queue = list(sessions)
        self.made = 0

    def _make_session(self, air, tok):
        self.made += 1
        return self._queue[self.made - 1]


def _logits(rows=2, vocab=16):
    return torch.arange(rows * vocab, dtype=torch.float32).reshape(rows, vocab) % 7


class TestEnablement(unittest.TestCase):
    def test_request_without_air_is_unmasked(self):
        rs = _FakeReqStates([[1, 2, 3]], [2], [3])
        proc = _Proc(rs, [])
        self.assertFalse(proc.add_request(0, _Params({})))
        logits = _logits()
        out = proc.apply(logits.clone(), _FakeCtx([0, 0]))
        self.assertTrue(torch.equal(out, logits))

    def test_request_with_air_binds_session(self):
        rs = _FakeReqStates([[1, 2, 3]], [2], [3])
        session = _FakeSession({0, 1, 5})
        proc = _Proc(rs, [session])
        ok = proc.add_request(0, _Params({"agentir_air": "x.air", "agentir_tokenizer": "t.json"}))
        self.assertTrue(ok)
        # Feeding starts after the prompt — prompt ids never enter the session.
        self.assertEqual(proc._next_idx[0], 2)

    def test_recycled_slot_gets_fresh_session(self):
        rs = _FakeReqStates([[1]], [0], [1])
        s1, s2 = _FakeSession({0}), _FakeSession({1})
        proc = _Proc(rs, [s1, s2])
        proc.add_request(0, _Params({"agentir_air": "a.air", "agentir_tokenizer": "t"}))
        proc.add_request(0, _Params({"agentir_air": "b.air", "agentir_tokenizer": "t"}))
        self.assertIs(proc._sessions[0], s2)


class TestFeedAndMask(unittest.TestCase):
    def test_apply_feeds_generated_tokens_then_masks(self):
        # prompt_len=2; total_len=4 → tokens 7,9 are generated and fed.
        rs = _FakeReqStates([[10, 11, 7, 9]], [2], [4])
        session = _FakeSession({0, 1, 5})
        proc = _Proc(rs, [session])
        proc.add_request(0, _Params({"agentir_air": "x", "agentir_tokenizer": "t"}))
        logits = _logits(rows=1)
        proc.apply(logits, _FakeCtx([0]))
        self.assertEqual(session.fed, [7, 9])
        self.assertEqual(proc._next_idx[0], 4)
        # Allowed ids keep finite logits; everything else is finfo-min.
        for i in (0, 1, 5):
            self.assertNotEqual(logits[0, i].item(), torch.finfo(torch.float32).min)
        self.assertEqual(logits[0, 3].item(), torch.finfo(torch.float32).min)

    def test_second_apply_feeds_only_new_tokens(self):
        rs = _FakeReqStates([[10, 11, 7, 9, 3]], [2], [5])
        session = _FakeSession({0})
        proc = _Proc(rs, [session])
        proc.add_request(0, _Params({"agentir_air": "x", "agentir_tokenizer": "t"}))
        # Simulate: first step saw total_len=4.
        rs.total_len[0] = 4
        proc.apply(_logits(rows=1), _FakeCtx([0]))
        rs.total_len[0] = 5
        proc.apply(_logits(rows=1), _FakeCtx([0]))
        self.assertEqual(session.fed, [7, 9, 3])

    def test_completed_session_unmasks_row(self):
        # complete_after=2 → after feeding 7,9 the session is complete;
        # post-document tokens stay outside the mask's scope.
        rs = _FakeReqStates([[10, 11, 7, 9]], [2], [4])
        session = _FakeSession({0, 1, 5}, complete_after=2)
        proc = _Proc(rs, [session])
        proc.add_request(0, _Params({"agentir_air": "x", "agentir_tokenizer": "t"}))
        logits = _logits(rows=1)
        proc.apply(logits, _FakeCtx([0]))
        self.assertTrue(torch.equal(logits, _logits(rows=1)))

    def test_mixed_batch_masks_only_enabled_rows(self):
        rs = _FakeReqStates([[1, 2, 3], [4, 5, 6]], [2, 2], [3, 3])
        session = _FakeSession({0})
        proc = _Proc(rs, [session])
        proc.add_request(0, _Params({"agentir_air": "x", "agentir_tokenizer": "t"}))
        proc.add_request(1, _Params({}))
        logits = _logits(rows=2)
        proc.apply(logits, _FakeCtx([0, 1]))
        self.assertEqual(logits[0, 3].item(), torch.finfo(torch.float32).min)
        self.assertNotEqual(logits[1, 3].item(), torch.finfo(torch.float32).min)


class TestValidateParams(unittest.TestCase):
    def test_air_without_tokenizer_fails_at_admission(self):
        with mock.patch.dict(os.environ, {}, clear=True), self.assertRaises(ValueError):
            AgentIRVllmProcessor.validate_params(_Params({"agentir_air": "/tmp/x.air"}))

    def test_unreadable_air_fails_at_admission(self):
        with mock.patch.dict(os.environ, {}, clear=True), self.assertRaises(ValueError):
            AgentIRVllmProcessor.validate_params(
                _Params(
                    {
                        "agentir_air": "/nonexistent/x.air",
                        "agentir_tokenizer": "/nonexistent/t.json",
                    }
                )
            )

    def test_no_air_passes(self):
        with mock.patch.dict(os.environ, {}, clear=True):
            AgentIRVllmProcessor.validate_params(_Params({}))
            AgentIRVllmProcessor.validate_params(_Params(None))


if __name__ == "__main__":
    unittest.main()
