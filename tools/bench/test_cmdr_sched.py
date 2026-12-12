"""Fixture tests for tools/bench/cmdr_sched.py: the comparison with an earlier run, the causes and the
no-lists refusal, with no binary.

  python3 -I tools/bench/test_cmdr_sched.py
"""

import io
import os
import sys
import tempfile
import unittest
from contextlib import redirect_stderr

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import cmdr_sched as S  # noqa: E402


def row(plays, ir, ok=True, at=None):
    return {"check": ok, "line": "x", "plays": plays, "decisions": 100, "instructions": ir, "error": None, "at": at}


def data(commit, **lists):
    return {"commit": commit, "lists": lists}


class Changes(unittest.TestCase):
    def test_cost_over_same_games_and_play_change(self):
        was = data("aaa", a=row({"1": [5, "h"]}, 1000), b=row({"1": [5, "h"]}, 1000), c=row({"1": [5, "h"]}, 1000))
        now = data("bbb", a=row({"1": [5, "h"]}, 1200), b=row({"1": [5, "z"]}, 5000), c=row({"1": [5, "h"]}, 1001),
                   d=row({}, 1))
        lines, moved = S.changes(was, now)
        self.assertEqual(moved, 1)
        text = "\n".join(lines)
        self.assertIn("a: 10 -> 12", text)
        self.assertIn("b: PLAY CHANGED at seeds 1, aaa..bbb", text)
        self.assertNotIn("c:", text)
        self.assertIn("d: new list", text)

    def test_cause_names_list_seed_decision_and_range(self):
        now = data("bbb", a=row({}, 1, ok=False, at={"seed": 2, "decision": 7, "slot": 3}), b=row({}, 1))
        (key, text), = S.causes(now, data("aaa"))
        self.assertIn("list a, seed 2, decision 7, commits aaa..bbb", text)
        self.assertEqual(key, S.causes(now, None)[0][0])

    def test_perf_count(self):
        self.assertEqual(S.instructions("155003,,instructions:u,2704,100.00,,\n"), 155003)
        self.assertIsNone(S.instructions("<not counted>,,instructions:u"))


class Refusal(unittest.TestCase):
    def test_no_lists_is_not_a_pass(self):
        err = io.StringIO()
        with tempfile.TemporaryDirectory() as d, redirect_stderr(err):
            self.assertEqual(S.main(["--out", d]), 2)
            self.assertEqual(S.main(["--lists", d, "--out", d]), 2)
        self.assertIn("Nothing was checked", err.getvalue())


if __name__ == "__main__":
    unittest.main()
