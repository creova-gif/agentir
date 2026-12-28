"""Regression tests for AgentIRMlxProcessor token-feed bookkeeping.

Covers the feed()/__call__ interleave contract: tokens pushed through
the manual feed() path must advance _next_idx so the processor path
never re-feeds them (double-feed -> mask misalignment).

Runs on stdlib unittest — no mlx/numpy needed (the mask path is not
exercised here; _feed_new_tokens and feed only touch the session).
"""

import unittest

from agentir._mask_bias import liveness_decision
from agentir.mlx_logits import AgentIRMlxProcessor


class _FakeTokens:
    """Minimal stand-in for the (seq,) token array mlx passes in."""

    def __init__(self, ids):
        self._ids = list(ids)
        self.shape = (len(self._ids),)

    def __getitem__(self, sl):
        return _FakeTokens(self._ids[sl])

    def tolist(self):
        return list(self._ids)


class _FakeSession:
    def __init__(self, complete_after=None):
        self.fed = []
        self._complete_after = complete_after

    def feed_ids(self, ids):
        self.fed.extend(int(i) for i in ids)

    def is_complete(self):
        return (
            self._complete_after is not None
            and len(self.fed) >= self._complete_after
        )


class TestFeedInterleave(unittest.TestCase):
    def test_feed_advances_next_idx(self):
        proc = AgentIRMlxProcessor(_FakeSession(), prompt_length=3)
        proc.feed([10, 11])
        self.assertEqual(proc._next_idx, 5)

    def test_feed_then_call_no_double_feed(self):
        session = _FakeSession()
        proc = AgentIRMlxProcessor(session, prompt_length=0)
        proc.feed([7, 8])
        # __call__'s _feed_new_tokens path sees a history that already
        # contains the manually-fed ids — only the suffix may be fed.
        proc._feed_new_tokens(_FakeTokens([7, 8, 9]))
        self.assertEqual(session.fed, [7, 8, 9])

    def test_old_behaviour_would_double_feed(self):
        # The bug: feed() left _next_idx stale, so _feed_new_tokens
        # re-fed [7, 8] — session would see [7, 8, 7, 8, 9].
        session = _FakeSession()
        proc = AgentIRMlxProcessor(session, prompt_length=0)
        proc.feed([7, 8])
        proc._feed_new_tokens(_FakeTokens([7, 8, 9]))
        self.assertNotEqual(session.fed, [7, 8, 7, 8, 9])

    def test_feed_stops_at_completion(self):
        session = _FakeSession(complete_after=1)
        proc = AgentIRMlxProcessor(session, prompt_length=0)
        proc.feed([1, 2, 3])
        self.assertEqual(session.fed, [1])
        # Index still advances past all fed ids (mirrors
        # _feed_new_tokens advancing to n before the loop).
        self.assertEqual(proc._next_idx, 3)

    def test_call_then_feed_sequence(self):
        session = _FakeSession()
        proc = AgentIRMlxProcessor(session, prompt_length=2)
        proc._feed_new_tokens(_FakeTokens([100, 101, 5]))
        proc.feed([6])
        proc._feed_new_tokens(_FakeTokens([100, 101, 5, 6, 7]))
        self.assertEqual(session.fed, [5, 6, 7])
        self.assertEqual(proc._next_idx, 5)


class _FakeTokens2D(_FakeTokens):
    @property
    def ndim(self):
        return 2


class _BiasSession(_FakeSession):
    def __init__(self, state_class="clean", vacuous=()):
        super().__init__()
        self._state_class = state_class
        self._vacuous = list(vacuous)

    def state_class(self):
        return self._state_class

    def vacuous_ids(self):
        return list(self._vacuous)


class TestNdimGuard(unittest.TestCase):
    def test_2d_tokens_raise(self):
        proc = AgentIRMlxProcessor(_FakeSession())
        with self.assertRaises(ValueError):
            proc(_FakeTokens2D([[1, 2, 3]]), object())


class TestLivenessDecision(unittest.TestCase):
    def test_non_clean_state_no_nudge(self):
        s = _BiasSession(state_class="pending_string", vacuous=[4, 5])
        self.assertEqual(liveness_decision(s, 1.0, True), ((), ()))

    def test_clean_no_vacuous_no_nudge(self):
        s = _BiasSession(state_class="clean", vacuous=[])
        self.assertEqual(liveness_decision(s, 1.0, True), ((), ()))

    def test_strict_progress_blocks(self):
        s = _BiasSession(vacuous=[4, 5])
        self.assertEqual(liveness_decision(s, strict_progress=True), ([4, 5], ()))

    def test_progress_bias_soft(self):
        s = _BiasSession(vacuous=[4, 5])
        self.assertEqual(liveness_decision(s, progress_bias=2.0), ((), [4, 5]))

    def test_strict_wins_over_bias(self):
        s = _BiasSession(vacuous=[4, 5])
        self.assertEqual(
            liveness_decision(s, progress_bias=2.0, strict_progress=True),
            ([4, 5], ()),
        )

    def test_no_knobs_no_nudge(self):
        s = _BiasSession(vacuous=[4, 5])
        self.assertEqual(liveness_decision(s), ((), ()))


if __name__ == "__main__":
    unittest.main()
