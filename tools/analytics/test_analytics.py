"""Tests for tools/analytics/analytics.py: the readers, the history file and backfill.

  python3 -m unittest tools/analytics/test_analytics.py

Backfill is tested against the working tree through its `tree_of` seam (a GitTree reads
the same paths at a commit), so no test runs git or cargo.
"""
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import analytics as a  # noqa: E402

LEDGER = ("cr\tstatus\thome\tmechanism\tpass\tfail\tdry\tfour_seat\tcert\tscenarios\n"
          "100\tn/a\tnone\tdefinition\t0\t0\t0\t-\t-\t-\n"
          "119.3\tfollows\tgx-state\tfold\t1\t0\t0\t-\t-\tx.scn\n"
          "800.4\tnot-impl\tgx-core\tleave\t0\t0\t0\tneeded\t-\t-\n")


class Readers(unittest.TestCase):
    def test_ledger_counts_and_sections(self):
        led = a.ledger_from_tsv(LEDGER)
        self.assertEqual((led["ids"], led["follows"], led["n/a"], led["not-impl"]), (3, 1, 1, 1))
        self.assertEqual(led["four_seat_needed"], 1)
        self.assertEqual(led["sections"]["8"]["not-impl"], 1)
        self.assertIsNone(a.ledger_from_tsv("not a ledger\n"))

    def test_ledger_from_typed_roadmap(self):
        led = a.ledger_from_roadmap('{"measure": "103 of 3,329 rule ids"}')
        self.assertEqual((led["follows"], led["ids"], led["source"]), (103, 3329, "roadmap.json"))

    def test_census_and_run(self):
        c = a.census("cards\t10\nlowered\t4\ncompiled\t2\ntop\tAbility::Static\t5\n")
        self.assertEqual((c["cards"], c["lowered"], c["compiled"]), (10, 4, 2))
        run = a.census_run("census: sole Layout::saga\t3\ncensus: family filtered target\t2\nnoise\n")
        self.assertEqual(run["sole"], [["Layout::saga", 3]])
        self.assertEqual(run["families"], [["filtered target", 2]])
        # The floors file has no top rows: the run's printed ones fill them.
        c = a.census("cards\t10\nlowered\t4\ncompiled\t2\n",
                     a.census_run("census: top Ability::Static\t5\n"))
        self.assertEqual(c["top"], [["Ability::Static", 5]])
        # `top` is stored once, in census.top; an all-empty run is not stored
        self.assertNotIn("top", c.get("run", {}))
        self.assertNotIn("run", c)
        c = a.census("cards\t10\nlowered\t4\ncompiled\t2\n",
                     a.census_run("census: top K\t5\ncensus: sole Layout::saga\t3\n"))
        self.assertNotIn("top", c["run"])
        self.assertEqual(c["run"]["sole"], [["Layout::saga", 3]])

    def test_report_severity_with_a_note(self):
        m = a.report("| Field | Value |\n|---|---|\n| Filed | 2026-11-29 10:00 UTC |\n\n"
                      "| id | severity |\n|---|---|\n| F1 | blocker |\n| F2 | fix-soon (later on) |\n")
        self.assertEqual(m["filed"], "2026-11-29 10:00 UTC")
        self.assertEqual(m["counts"], {"blocker": 1, "fix-soon": 1})


class History(unittest.TestCase):
    def test_put_keys_by_commit(self):
        data = {"rows": []}
        a.put(data, {"commit": "b" * 40, "date": "2026-11-29T10:00", "pr": 2}, replace=False)
        a.put(data, {"commit": "a" * 40, "date": "2026-11-29T09:00", "pr": 1}, replace=False)
        a.put(data, {"commit": "a" * 40, "date": None, "pr": None, "x": 1}, replace=False)
        self.assertEqual([r["commit"][0] for r in data["rows"]], ["a", "b"])
        self.assertNotIn("x", data["rows"][0])
        a.put(data, {"commit": "a" * 40, "date": None, "pr": None, "x": 1}, replace=True)
        self.assertEqual((data["rows"][0]["x"], data["rows"][0]["pr"]), (1, 1))

    def test_no_run_keeps_the_run_and_the_top(self):
        floors = {"cards": 10, "lowered": 4, "compiled": 2}
        old = {"commit": "a" * 40, "date": None, "pr": None,
               "census": {**floors, "top": [["K", 5]], "run": {"sole": [["S", 1]]}}}
        data = {"rows": [old]}
        a.put(data, {"commit": "a" * 40, "date": None, "pr": None,
                     "census": {**floors, "top": []}}, replace=True)
        c = data["rows"][0]["census"]
        self.assertEqual((c["top"], c["run"]), ([["K", 5]], {"sole": [["S", 1]]}))

    def test_backfill_over_the_working_tree(self):
        with tempfile.TemporaryDirectory() as tmp:
            old = a.DATA
            a.DATA = os.path.join(tmp, "analytics.json")
            out = {}
            try:
                log = lambda rev: [("c" * 40, "2026-11-29T12:00:00+00:00", 7)]  # noqa: E731
                a.backfill(["--git-log"], tree_of=lambda sha: a.WorkTree(), log=log,
                           write=lambda d: out.setdefault("data", d))
            finally:
                a.DATA = old
        r = out["data"]["rows"][0]
        self.assertEqual((r["commit"], r["pr"]), ("c" * 40, 7))
        self.assertGreater(r["census"]["cards"], 0)
        self.assertGreater(r["scenarios"], 0)
        self.assertGreater(r["mutants"], 0)
        self.assertGreater(r["reviews"]["reports"], 0)
        self.assertIn("transition/4", r["bench"]["rows"])
        # the page renders from any history, and the dump round-trips
        self.assertIn("Merges per day", a.text(out["data"]))
        self.assertIn('"rows": [', a.dump(out["data"]))


class _Done:
    def __init__(self, code, out=""):
        self.returncode, self.stdout = code, out


class Snapshot(unittest.TestCase):
    """snapshot writes no row when the ledger run or the census failed or skipped."""

    def run_snapshot(self, ledger, census):
        calls = []

        def cargo(*args, env=None):
            calls.append(args[0])
            return ledger if args[0] == "run" else census

        saved = (a.cargo, a.load, a.finish)
        a.cargo = cargo
        a.load = a.finish = lambda *x: self.fail("a row was written")
        try:
            return a.snapshot(["--commit", "c" * 40]), calls
        finally:
            a.cargo, a.load, a.finish = saved

    def test_a_failed_census_writes_nothing(self):
        code, calls = self.run_snapshot(_Done(0), _Done(101, "census fell"))
        self.assertEqual((code, calls), (101, ["run", "test"]))

    def test_a_skipped_census_writes_nothing(self):
        code, _ = self.run_snapshot(_Done(0), _Done(0, "census: SKIP: absent"))
        self.assertNotEqual(code, 0)

    def test_a_failed_ledger_stops_before_the_census(self):
        code, calls = self.run_snapshot(_Done(3), _Done(0))
        self.assertEqual((code, calls), (3, ["run"]))


if __name__ == "__main__":
    unittest.main()
