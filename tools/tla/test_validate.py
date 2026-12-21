"""Tests of tools/tla/validate.py: the reader of TLC's lines, the property table,
the shards; and, when Java and the 1.8.0 tools jar are on this machine, TLC itself
on three traces written by hand: the engine's round of priority is accepted and
two wrong engines are refused at the guard that names their mistake."""
import argparse
import contextlib
import io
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


class NoJar(unittest.TestCase):
    """Trace validation never fetches its jar: without it the run ends with one line."""

    def test_an_empty_tools_folder_ends_the_run_with_the_line_and_fetches_nothing(self):
        if not shutil.which("java"):
            self.skipTest("java is not on this machine")
        with tempfile.TemporaryDirectory(prefix="gx-tla-nojar-") as tmp:
            old = os.environ.get("GX_TLA_TOOLS")
            os.environ["GX_TLA_TOOLS"] = tmp
            try:
                self.assertIsNone(tlc.trace_jar())
                with self.assertRaises(SystemExit) as stop:
                    validate.main(["--corpus", "none=" + tmp])
            finally:
                if old is None:
                    del os.environ["GX_TLA_TOOLS"]
                else:
                    os.environ["GX_TLA_TOOLS"] = old
            self.assertIn("no TLA+ tools jar with the Json module", str(stop.exception.code))
            self.assertIn("not fetched", str(stop.exception.code))
            self.assertEqual(os.listdir(tmp), [])

    def test_a_jar_of_another_build_is_not_taken(self):
        with tempfile.TemporaryDirectory(prefix="gx-tla-nojar-") as tmp:
            (Path(tmp) / tlc.TRACE_JAR).write_bytes(b"not the build")
            old = os.environ.get("GX_TLA_TOOLS")
            os.environ["GX_TLA_TOOLS"] = tmp
            try:
                self.assertIsNone(tlc.trace_jar())
            finally:
                if old is None:
                    del os.environ["GX_TLA_TOOLS"]
                else:
                    os.environ["GX_TLA_TOOLS"] = old


class BadInput(unittest.TestCase):
    """A corpus that checks nothing must not pass (TLC is needed: skipped without it)."""

    def run_on(self, files):
        if tools() is None:
            self.skipTest("java or the 1.8.0 tools jar is not on this machine: TLC was not run")
        with tempfile.TemporaryDirectory(prefix="gx-tla-bad-") as tmp:
            corpus = Path(tmp) / "corpus"
            corpus.mkdir()
            for name, raw in files.items():
                with open(corpus / (name + ".ndjson"), "w") as fh:
                    for d in raw:
                        fh.write(json.dumps(d) + "\n")
            old = os.environ.get("GX_TLA_META")
            os.environ["GX_TLA_META"] = str(Path(tmp) / "meta")
            out = io.StringIO()
            try:
                with contextlib.redirect_stdout(out):
                    code = validate.main(["--corpus", "bad=" + str(corpus), "--jobs", "1", "--heap", "1g"])
            finally:
                if old is None:
                    del os.environ["GX_TLA_META"]
                else:
                    os.environ["GX_TLA_META"] = old
            return code, out.getvalue()

    def test_a_whole_run_passes(self):
        code, out = self.run_on({"real": test_project.round_trace()})
        self.assertEqual(code, 0, out)
        self.assertIn("validate: PASS", out)

    def test_an_empty_folder_fails(self):
        code, out = self.run_on({})
        self.assertEqual(code, 1, out)
        self.assertIn("EMPTY CORPUS", out)

    def test_an_empty_file_and_a_header_alone_fail(self):
        for raw in ([], test_project.round_trace()[:1]):
            code, out = self.run_on({"empty": raw})
            self.assertEqual(code, 1, out)
            self.assertIn("EMPTY CORPUS", out)
            self.assertIn("BROKEN RUNS", out)

    def test_a_run_cut_before_its_end_line_fails(self):
        raw = test_project.round_trace()
        code, out = self.run_on({"cut": raw[: len(raw) // 2]})
        self.assertEqual(code, 1, out)
        self.assertIn("no end line", out)

    def test_rows_of_an_unknown_kind_fail(self):
        raw = test_project.round_trace()
        raw.insert(-1, {"t": "e", "i": 999, "k": "NoSuchKind"})
        code, out = self.run_on({"unknown": raw})
        self.assertEqual(code, 1, out)
        self.assertIn("UNKNOWN ROWS: 1", out)
        self.assertIn("UnknownRow", out)

    def test_lines_of_an_unknown_type_fail(self):
        raw = test_project.round_trace()
        raw.insert(-1, {"t": "zzz"})
        code, out = self.run_on({"unknown": raw})
        self.assertEqual(code, 1, out)
        self.assertIn("UNKNOWN ROWS: 1", out)


def tools():
    """The jar, when it is already on this machine (nothing is ever fetched)."""
    return tlc.trace_jar() if shutil.which("java") else None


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
