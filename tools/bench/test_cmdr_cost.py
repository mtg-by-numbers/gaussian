"""Fixture tests for tools/bench/cmdr_cost.py: the dump reader, the numbering of the dumps, the figures,
the flags and the comparison of two runs, with no valgrind and no binary.

  python3 -I tools/bench/test_cmdr_cost.py
"""

import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import cmdr_cost as C  # noqa: E402

DUMP = """events: Ir
fn=(1) gx_bench::cmdr_set::trace::trace
10 5
cfn=(2) gx_bench::cmdr_set::trace::list::<0>
calls=3 20
11 60
cfn=(3) gx_bench::cmdr_set::trace::bot::<1>
calls=1 20
11 7
cfn=(4) gx_bench::cmdr_set::Asker>::view
calls=1 20
11 900
fn=(5) other
cfn=(2)
calls=1 20
12 4
cfn=(6) gx_bench::cmdr_set::trace::engine::<0>
calls=1 20
12 30
"""


def span(seed, turn, cost, decisions=10, seat=0, **more):
    e = [0] * 4
    e[seat] = cost
    return {"seed": seed, "turn": turn, "first": 10 * turn, "decisions": decisions, "single": 4, "permanents": 3,
            "tokens": 1, "stack": 0, "dump": turn + 2, "engine": e, "bot": [1, 0, 0, 0], **more}


def data(spans, plays, commit="aa"):
    figs = {k: C.figures(s) for k, s in spans.items()}
    flags = C.rank({k: f for k, f in figs.items() if k != "mix"})[2]
    return {"commit": commit, "seeds": "1", "replaced": {"b": 7}, "spans": spans, "figures": figs, "plays": plays,
            "dearest": {}, "commands": dict.fromkeys(flags, "CMD")}


class Dumps(unittest.TestCase):
    def test_a_dump_is_split_into_engine_and_policy(self):
        got = C.split(DUMP.splitlines(keepends=True))
        self.assertEqual(got, {("list", 0): 64, ("engine", 0): 30, ("bot", 1): 7})

    def test_each_game_ends_with_a_dump_of_its_own(self):
        self.assertEqual(C.dump_numbers([{"seed": s} for s in (1, 1, 1, 2, 2, 3)]), [2, 3, 4, 6, 7, 9])


class Figures(unittest.TestCase):
    def test_the_mulligans_are_no_turn(self):
        f = C.figures([span(1, 0, 50), span(1, 1, 100), span(1, 2, 300, seat=2)])
        self.assertEqual(f["turns_per_game"], 2)
        self.assertEqual(f["decisions_per_turn"], 15)
        self.assertEqual(f["engine_per_game"], 450)
        self.assertEqual((f["worst"]["turn"], f["worst_over_median_turn"]), (2, 1.5))
        self.assertEqual(f["by_seat"], [150 / 450, 0, 300 / 450, 0])

    def test_a_flag_names_the_factor_furthest_over_the_median(self):
        spans = {k: [span(1, 1, 100), span(1, 2, 100)] for k in "abcd"}
        spans["work"] = [span(1, 1, 100), span(1, 2, 500)]
        spans["long"] = [span(1, t, 100) for t in range(1, 6)]
        spans["many"] = [span(1, 1, 200, 20), span(1, 2, 200, 20)]
        flags = C.rank({k: C.figures(s) for k, s in spans.items()})[2]
        self.assertEqual(flags, {"work": "more work a decision", "long": "more turns", "many": "more decisions a turn"})

    def test_the_report_marks_the_mix_and_the_flagged(self):
        spans = {k: [span(1, 1, 100)] for k in ("a", "b", "c", "mix")}
        spans["dear"] = [span(1, 1, 900)]
        text = C.table(data(spans, {}))
        self.assertIn("| b | 7 |", text)
        self.assertIn("The mix by answering seat: 100%", text)
        self.assertIn("- dear: mostly more work a decision", text)
        self.assertIn("dump 3 of `CMD`", text)
        self.assertNotIn("- a:", text)


class Runs(unittest.TestCase):
    def test_only_equal_games_compare(self):
        old = data({"a": [span(1, 1, 100), span(2, 1, 900)], "gone": [span(1, 1, 1)]}, {"a": {"1": [1], "2": [1]}, "gone": {}})
        new = data({"a": [span(1, 1, 50), span(2, 1, 50)], "b": [span(1, 1, 1)]}, {"a": {"1": [1], "2": [2]}, "b": {}}, "bb")
        text = C.against(old, new)
        self.assertIn("a: 10 -> 5 (-50.00%), same games 1/2", text)
        self.assertIn("b: not in the earlier run", text)

    def test_a_missing_directory_is_an_error_that_says_so(self):
        with tempfile.TemporaryDirectory(dir=os.path.dirname(os.path.abspath(__file__))) as d:
            with self.assertRaisesRegex(SystemExit, "ask the orchestrator"):
                C.tables_of(os.path.join(d, "none"), [])
            with self.assertRaisesRegex(SystemExit, "holds no"):
                C.tables_of(d, [])
            with open(os.path.join(d, "replaced.tsv"), "w", encoding="utf-8") as f:
                f.write("001\t12\n")
            self.assertEqual(C.replaced(d), {"001": 12})


if __name__ == "__main__":
    unittest.main()
