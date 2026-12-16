"""Fixture tests for tools/bench/cmdr_pass.py: the parser, the differencing, the ranking and the
same-game test, with no valgrind and no binary.

  python3 -I tools/bench/test_cmdr_pass.py
"""

import os
import sys
import tempfile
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
    return {"row": row, "decisions": 10, "ir": ir, "plays": plays, "own": own, "calls": {}, "incl": {},
            "pulls": 8.1, "idle": 6.9}


class Parse(unittest.TestCase):
    def test_own_calls_and_inclusive(self):
        own, calls, incl = P.parse(OUT.splitlines())
        self.assertEqual(own, {"core::run": 12, "view::walk": 45})
        self.assertEqual(calls, {"view::walk": 4})
        # The call into itself adds nothing: the outer call paid for it.
        self.assertEqual(incl, {"view::walk": 60})

    def test_setup_is_taken_off(self):
        self.assertEqual(P.less({"a": 9, "b": 4, "c": 1}, {"a": 2, "b": 4, "c": 3}), {"a": 7})


PULLS = """fn=view::walk
1 90
cfn=gx_view::derive::pull
calls=3 5
2 30
fn=gx_view::derive::pull
3 6
cfn=gx_view::derive::refresh_closure
calls=1 5
4 20
"""


class Pulls(unittest.TestCase):
    def test_three_pulls_one_refreshing_are_two_idle(self):
        _, calls, _ = P.parse(PULLS.splitlines())
        self.assertEqual(P.pulls(calls, 1), {"pulls": 3, "idle": 2})
        self.assertEqual(P.pulls(calls, 2), {"pulls": 1.5, "idle": 1})

    def test_a_missing_function_is_named_and_never_a_zero(self):
        def count(_row, _seats, n, keep):
            with open(keep, "w", encoding="utf-8") as f:
                f.write(("", "fn=view::walk\n1 90\n")[n])
            return {"ir": (10, 100)[n]}, None, GAME.format("a" * 16) + "bench=x work=9\n"
        self.assertIn("gx_view::derive::pull is not in the profile", P.table(count, "cmdr_a")["error"])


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
        play = ("fn=view::walk\n1 90\ncfn=gx_view::derive::pull\ncalls=2 1\n1 0\n"
                "cfn=gx_view::derive::refresh_closure\ncalls=1 1\n1 0\n")
        self.assertEqual(self.measured((10, ""), (100, play))["ir"], 90)
        self.assertIn("setups differ", self.measured((900, cold), (90, play))["error"])
        self.assertIn("setups differ", self.measured((10, ""), (1000, cold + play))["error"])

    def test_front_end_refusal_lists_top_leftover_functions(self):
        cold = (
            "fn=gx_front::inflate::inflate\n1 500\n"
            "fn=gx_front::json::parse\n1 900\n"
            "fn=gx_front::lower::card\n1 200\n"
        )
        play = ("fn=view::walk\n1 90\ncfn=gx_view::derive::pull\ncalls=2 1\n1 0\n"
                "cfn=gx_view::derive::refresh_closure\ncalls=1 1\n1 0\n")
        err = self.measured((10, "fn=gx_front::json::parse\n1 100\n"), (1700, cold + play))["error"]
        self.assertIn("the front end's work did not cancel", err)
        self.assertIn("gx_front::json::parse (800)", err)
        self.assertIn("gx_front::inflate::inflate (500)", err)
        self.assertIn("gx_front::lower::card (200)", err)
        self.assertLess(err.index("gx_front::json::parse"), err.index("gx_front::inflate::inflate"))

    def test_bare_setup_refusal_lists_top_leftover_functions(self):
        cold = "fn=gx_front::sha256::block\n1 900\n"
        play = ("fn=view::walk\n1 90\ncfn=gx_view::derive::pull\ncalls=2 1\n1 0\n"
                "cfn=gx_view::derive::refresh_closure\ncalls=1 1\n1 0\n")
        err = self.measured((900, cold), (90, play))["error"]
        self.assertIn("setups differ", err)
        self.assertIn("gx_front::sha256::block (900)", err)


class IsolateCards(unittest.TestCase):
    def test_hardlinked_caches_survive_source_eviction_and_temp_files_are_skipped(self):
        with tempfile.TemporaryDirectory(dir=P.R.scratch()) as src:
            for name in ("SHA256SUMS", "manifest.json", "faces.jsonl.gz", "oracle-source.jsonl.gz", "schema-240.json"):
                with open(os.path.join(src, name), "w", encoding="utf-8") as f:
                    f.write(name)
            for name in ("lowered-abc.jsonl", "lowered-abc.idx", "verdicts-abc.tsv", "source-def-p3.jsonl"):
                with open(os.path.join(src, name), "w", encoding="utf-8") as f:
                    f.write("data:" + name)
            with open(os.path.join(src, "lowered-abc.jsonl.tmp-1-0"), "w", encoding="utf-8") as f:
                f.write("partial")
            with P._isolated_cards(src) as priv:
                self.assertIsNotNone(priv)
                self.assertTrue(os.path.islink(os.path.join(priv, "manifest.json")))
                self.assertTrue(os.path.islink(os.path.join(priv, "schema-240.json")))
                self.assertFalse(os.path.exists(os.path.join(priv, "lowered-abc.jsonl.tmp-1-0")))
                # Evict all derived caches from the shared source directory; the private copy stays intact.
                for name in ("lowered-abc.jsonl", "lowered-abc.idx", "verdicts-abc.tsv", "source-def-p3.jsonl"):
                    os.unlink(os.path.join(src, name))
                    with open(os.path.join(priv, name), encoding="utf-8") as f:
                        self.assertEqual(f.read(), "data:" + name)
            self.assertFalse(os.path.exists(priv))

    def test_absent_release_yields_none(self):
        with tempfile.TemporaryDirectory(dir=P.R.scratch()) as empty:
            with P._isolated_cards(empty) as priv:
                self.assertIsNone(priv)


class Line(unittest.TestCase):
    def test_the_table_line_prints_pulls_and_idle(self):
        text = P.report([unit("cmdr_a", 100, {"x": 1}, {})], 1)
        self.assertIn("pulls 8.1 (idle 6.9)", text)


class Check(unittest.TestCase):
    def test_a_missing_directory_is_named(self):
        with self.assertRaises(SystemExit) as e:
            P.main(["check", "--bin", "x", "--lists", "/nowhere/lists"])
        self.assertIn("/nowhere/lists", str(e.exception))

    def test_a_list_played_with_standins_says_so(self):
        a = GAME.format("a" * 16)
        line, ok = P.verdict("t", (0, a + "stand-ins: 2 0 2 2\n" + VIEWS, ""))
        self.assertTrue(ok)
        self.assertIn("played with stand-ins: 2, 0, 2, 2 a seat", line)
        self.assertNotIn("stand-ins", P.verdict("t", (0, a + VIEWS, ""))[0])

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
