"""Tests of tools/tla/validate.py: the reader of TLC's lines, the property table,
the shards; and, when Java and the 1.8.0 tools jar are on this machine, TLC itself
on three traces written by hand: the engine's round of priority is accepted and
two wrong engines are refused at the guard that names their mistake."""
import argparse
import json
import os
import re
import shutil
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import run as tlc  # noqa: E402
import test_project  # noqa: E402
import validate  # noqa: E402

OUTPUT = r"""TLC2 Version 2.20
Computing initial states...
"<<\"REJECT\", 3, 252, 185, \"Pop\", \"FramePop_Resolve\", {\"ObjectLeftStack\"}, <<\"Resolve\", \"run\", \"idle\", \"none\", 5>>>>"
"<<\"REJECT\", 7, 40, 31, \"Ask\", \"SetDecision\", {\"RightSeat\", \"Options\"}, <<\"Priority\", \"\", \"idle\", \"none\", 4>>>>"
"<<\"DONE\", 1200, 9, 2, 1100, 80>>"
Model checking completed. No error has been found.
"""

SPEC = """
G_X(i) ==
  CASE i = 1 -> <<"First", TRUE>>                                  \\* CR 117.3a, P-PRIO
    [] i = 2 -> <<"Second",                                        \\* P-TRIG
                  TRUE>>
    [] i = 3 -> <<"Third", TRUE>>
X == Holds(G_X, 3)

G_Y(i) ==
  CASE i = 1 -> <<"First", TRUE>>                                  \\* P-LEAVE
"""


class Read(unittest.TestCase):
    def test_refused_rows_and_the_end_line_are_read(self):
        rejects, done = validate.parse(OUTPUT)
        self.assertEqual(done, (1200, 9, 2, 1100, 80))
        self.assertEqual(rejects[0][:5], (3, 252, 185, "Pop", "FramePop_Resolve"))
        self.assertEqual(rejects[0][5], ["ObjectLeftStack"])
        self.assertEqual(rejects[1][5], ["Options", "RightSeat"])

    def test_an_output_without_the_end_line_has_none(self):
        self.assertIsNone(validate.parse("Error: something else\n")[1])


class Properties(unittest.TestCase):
    def test_a_conjuncts_property_is_its_comments(self):
        table = validate.properties(SPEC)
        self.assertEqual(table["First"], ["P-LEAVE", "P-PRIO"])
        self.assertEqual(table["Second"], ["P-TRIG"])
        self.assertEqual(table["Third"], ["P-WF"])

    def test_the_trace_specs_own_conjuncts_have_one(self):
        table = validate.properties(SPEC)
        self.assertEqual(table["AskedSeat"], ["P-REPL"])
        self.assertEqual(table["UnknownRow"], ["P-WF"])

    def test_every_name_trace_tla_can_refuse_with_is_in_the_table(self):
        control = (validate.SPEC / "Control.tla").read_text()
        trace = (validate.SPEC / "Trace.tla").read_text()
        table = validate.properties(control)
        for name in re.findall(r'\{"(\w+)"\}', trace):
            self.assertIn(name, table, name)


class Shards(unittest.TestCase):
    def test_runs_are_not_split_and_seat_counts_are_not_mixed(self):
        runs = [("a", 2, 60), ("b", 4, 10), ("c", 2, 60), ("d", 2, 30)]
        got = validate.shards(runs, 100)
        self.assertEqual([(seats, [r[0] for r in group]) for seats, group in got], [(2, ["a"]), (2, ["c", "d"]), (4, ["b"])])


def tools():
    """The jar, when it is already on this machine (a test fetches nothing)."""
    return tlc.trace_jar(fetch=False) if shutil.which("java") else None


class Checker(unittest.TestCase):
    """TLC on hand-written traces: skipped, and said so, without Java and the jars."""

    @classmethod
    def setUpClass(cls):
        found = tools()
        if found is None:
            raise unittest.SkipTest("java or the 1.8.0 tools jar is not on this machine: TLC was not run")
        cls.tmp = tempfile.mkdtemp(prefix="gx-tla-validate-")
        corpus = Path(cls.tmp) / "corpus"
        corpus.mkdir()
        traces = {
            "real": test_project.round_trace(),
            "early-pop": test_project.round_trace(early_pop=True),
            "wrong-seat": test_project.round_trace(wrong_seat=True),
            "replace": test_project.replace_trace(),
            "replace-lost": test_project.replace_trace(lost=True),
        }
        for name, raw in traces.items():
            with open(corpus / (name + ".ndjson"), "w") as fh:
                for d in raw:
                    fh.write(json.dumps(d) + "\n")
        args = argparse.Namespace(only=None, limit=0, jobs=2, shard=1000, resync=False, heap="1g", keep=None, keep_work=False)
        props = validate.properties((validate.SPEC / "Control.tla").read_text())
        cls.report = validate.validate("by-hand", corpus, args, found, Path(cls.tmp) / "meta", props)

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.tmp, ignore_errors=True)

    def refused(self, name):
        return [rej for path, rejs in self.report["rejected"].items() if Path(path).stem == name for rej in rejs]

    def test_every_line_was_read(self):
        self.assertEqual(self.report["unread"], [])
        self.assertEqual(self.report["runs"], 5)

    def test_the_engines_round_is_accepted(self):
        self.assertEqual(self.refused("real"), [])

    def test_a_priority_frame_popped_before_every_pass_is_refused(self):
        got = self.refused("early-pop")
        self.assertEqual(len(got), 1)
        self.assertEqual((got[0][1], got[0][0]), ("FramePop_Priority", [("P-PRIO", "AllPassed")]))

    def test_an_events_second_replacement_choice_is_accepted_when_it_carries_the_first(self):
        self.assertEqual(self.refused("replace"), [])

    def test_an_events_next_frame_that_starts_empty_is_refused(self):
        got = self.refused("replace-lost")
        self.assertEqual(len(got), 1)
        self.assertEqual((got[0][1], got[0][0]), ("FramePush_Replace", [("P-REPL", "AppliedCarried")]))

    def test_a_decision_for_a_seat_without_priority_is_refused(self):
        got = self.refused("wrong-seat")
        self.assertEqual(len(got), 1)
        self.assertEqual(got[0][1], "SetDecision")
        self.assertIn("RightSeat", [c for _, c in got[0][0]])


if __name__ == "__main__":
    unittest.main()
