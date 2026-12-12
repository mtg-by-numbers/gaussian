"""Fixture tests for tools/bench/cmdr_pass.py: the parser, the differencing, the ranking and the
same-game test, with no valgrind and no binary.

  python3 -I tools/bench/test_cmdr_pass.py
"""

import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import cmdr_pass as P  # noqa: E402

OUT = """events: Ir
fn=(1) core::run::<gx_state::store::n4::Store>
10 5
cfn=(2) view::walk
calls=3 20
11 60
+1 7
fn=(2)
20 40
cfn=(2)
calls=1 20
* 15
+2 5
summary: 57
"""


def unit(row, ir, own, plays):
    return {"row": row, "decisions": 10, "ir": ir, "plays": plays, "own": own, "calls": {}, "incl": {}}


class Parse(unittest.TestCase):
    def test_own_calls_and_inclusive(self):
        own, calls, incl = P.parse(OUT.splitlines())
        self.assertEqual(own, {"core::run": 12, "view::walk": 45})
        self.assertEqual(calls, {"view::walk": 4})
        # The call into itself adds nothing: the outer call paid for it.
        self.assertEqual(incl, {"view::walk": 60})

    def test_setup_is_taken_off(self):
        self.assertEqual(P.less({"a": 9, "b": 4, "c": 1}, {"a": 2, "b": 4, "c": 3}), {"a": 7})


class Report(unittest.TestCase):
    def test_rank_is_by_mean_share_not_by_instructions(self):
        small = unit("cmdr_a", 100, {"x": 60, "y": 10}, {})
        large = unit("cmdr_b", 10000, {"x": 100, "y": 3000}, {})
        self.assertEqual([r[1] for r in P.rank([small, large], 5)], ["x", "y"])
        self.assertEqual([r[1] for r in P.rank([small, large], 5, "y")], ["y"])

    def test_another_game_does_not_compare(self):
        old = [unit("cmdr_a", 1000, {}, {"1": [5, "aa"], "2": [5, "bb"]})]
        new = [unit("cmdr_a", 900, {}, {"1": [5, "aa"], "2": [5, "cc"]})]
        text, same = P.compare(old, new)
        self.assertFalse(same)
        self.assertIn("same games 1/2", text)
        self.assertIn("PLAY CHANGED", text)
        text, same = P.compare(old, old)
        self.assertTrue(same)
        self.assertIn("(+0.00%), same games 2/2", text)


GAME = "game seed=1 decisions=9 turns=2 permanents=1 tokens=0 stack=1 stalls=0 play={}\n"
VIEWS = "views: 9 decisions, chars equal a rebuild from zero at each\n"


class Table(unittest.TestCase):
    def measured(self, small, large):
        """`table` over two fixture runs: instructions and the Callgrind lines of each."""
        def count(_row, _seats, n, keep):
            ir, text = (small, large)[n]
            with open(keep, "w", encoding="utf-8") as f:
                f.write(text)
            return {"ir": ir}, None, GAME.format("a" * 16) + "bench=x work=9\n"
        return P.table(count, "cmdr_a")

    def test_setups_that_differ_are_an_error_and_never_a_number(self):
        cold = "fn=gx_front::json::parse\n1 900\n"
        play = "fn=view::walk\n1 90\n"
        self.assertEqual(self.measured((10, ""), (100, play))["ir"], 90)
        self.assertIn("setups differ", self.measured((900, cold), (90, play))["error"])
        self.assertIn("setups differ", self.measured((10, ""), (1000, cold + play))["error"])


class Check(unittest.TestCase):
    def test_a_missing_directory_is_named(self):
        with self.assertRaises(SystemExit) as e:
            P.main(["check", "--bin", "x", "--lists", "/nowhere/lists"])
        self.assertIn("/nowhere/lists", str(e.exception))

    def test_a_failed_comparison_or_another_game_is_a_difference(self):
        a, b = GAME.format("a" * 16), GAME.format("b" * 16)
        self.assertTrue(P.verdict("t", (0, a + VIEWS, ""))[1])
        self.assertFalse(P.verdict("t", (1, "", "chars differ (seed, decision, slot) (1, 2, 3)"))[1])
        # A measuring run in place of a check compared nothing.
        self.assertFalse(P.verdict("t", (0, a, ""))[1])
        self.assertTrue(P.verdict("t", (0, a + VIEWS, ""), (0, a, ""))[1])
        line, ok = P.verdict("t", (0, a + VIEWS, ""), (0, b, ""))
        self.assertFalse(ok)
        self.assertIn("PLAY CHANGED", line)


if __name__ == "__main__":
    unittest.main()
