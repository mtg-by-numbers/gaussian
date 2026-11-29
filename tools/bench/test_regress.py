"""Tests for tools/bench/regress.py: the comparison against the baseline, on fixture JSON.

  python3 -m unittest tools/bench/test_regress.py

No test runs valgrind or cargo: `compare`, `verdict_lines` and `merge_refresh` are pure.
"""
import io
import json
import os
import sys
import tempfile
import unittest
from contextlib import redirect_stdout

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import regress as r  # noqa: E402


def base(mode="enforce", rows=("transition@4", "legal@4"), **extra):
    doc = {"schema": 1, "commit": "abc", "backend": "callgrind",
           "gate": {"mode": mode, "tolerance_pct": 2.0, "rows": list(rows)},
           "results": [{"bench": "transition", "seats": 4, "instructions": 1000.0},
                       {"bench": "legal", "seats": 4, "instructions": 200.0},
                       {"bench": "real_game", "seats": 8, "instructions": None}]}
    doc.update(extra)
    return doc


def now(t=1000.0, legal=200.0):
    return {"transition@4": {"instructions": t}, "legal@4": {"instructions": legal}}


def verdicts(doc, measured, **kw):
    return {v["row"]: v for v in r.compare(doc, measured, **kw)}


class Compare(unittest.TestCase):
    def test_pass_within_tolerance(self):
        v = verdicts(base(), now(t=1019.0))
        self.assertEqual(v["transition@4"]["verdict"], "ok")
        self.assertEqual(v["legal@4"]["verdict"], "equal")
        lines, rc = r.verdict_lines(list(v.values()), "enforce")
        self.assertEqual(rc, 0)
        self.assertIn("PASS", lines[-1])

    def test_fail_over_tolerance(self):
        v = verdicts(base(), now(t=1030.0))
        t = v["transition@4"]
        self.assertTrue(t["fails"])
        self.assertEqual(t["verdict"], "REGRESSED")
        self.assertIn("row transition@4 is +3.00% over baseline", t["message"])
        self.assertIn("either recover it or ask the owner to approve a new baseline", t["message"])
        lines, rc = r.verdict_lines(list(v.values()), "enforce")
        self.assertEqual(rc, 1)
        self.assertIn("FAIL on 1 row", lines[-1])

    def test_improvement_passes_without_baseline_edit(self):
        v = verdicts(base(), now(t=500.0, legal=100.0))
        self.assertEqual({x["verdict"] for x in v.values()}, {"better"})
        self.assertEqual(r.verdict_lines(list(v.values()), "enforce")[1], 0)

    def test_missing_row_fails(self):
        v = verdicts(base(), {"legal@4": {"instructions": 200.0}})
        self.assertEqual(v["transition@4"]["verdict"], "missing")
        self.assertTrue(v["transition@4"]["fails"])
        self.assertIn("did not list or measure it", v["transition@4"]["message"])

    def test_new_row_without_baseline_fails(self):
        for row in ("search_sim_d8_mark@4", "real_game@8"):
            doc = base(rows=("transition@4", row))
            v = verdicts(doc, dict(now(), **{row: {"instructions": 5.0}}))
            self.assertEqual(v[row]["verdict"], "no baseline")
            self.assertTrue(v[row]["fails"])
            self.assertIn(f"row {row} has no baseline count", v[row]["message"])
            self.assertEqual(r.verdict_lines(list(v.values()), "enforce")[1], 1)

    def test_tolerance_override_per_row(self):
        doc = base()
        doc["results"][0]["tolerance_pct"] = 5.0
        self.assertEqual(verdicts(doc, now(t=1040.0))["transition@4"]["verdict"], "ok")
        self.assertEqual(verdicts(doc, now(t=1060.0))["transition@4"]["verdict"], "REGRESSED")
        doc["results"][1]["tolerance_pct"] = 0.0
        self.assertEqual(verdicts(doc, now(legal=200.5))["legal@4"]["verdict"], "REGRESSED")

    def test_default_tolerance_from_gate(self):
        doc = base()
        doc["gate"]["tolerance_pct"] = 1.0
        self.assertTrue(verdicts(doc, now(t=1015.0))["transition@4"]["fails"])
        del doc["gate"]["tolerance_pct"]
        self.assertEqual(r.gate_config(doc)[1], r.DEFAULT_TOLERANCE_PCT)

    def test_not_run_fails_only_under_ci(self):
        m = dict(now(), **{"transition@4": {"skipped": "release absent"}})
        self.assertFalse(verdicts(base(), m)["transition@4"]["fails"])
        self.assertTrue(verdicts(base(), m, ci=True)["transition@4"]["fails"])

    def test_a_bench_error_fails_everywhere(self):
        m = dict(now(), **{"legal@4": {"error": "exit 101", "instructions": None}})
        v = verdicts(base(), m)["legal@4"]
        self.assertEqual((v["verdict"], v["fails"]), ("error", True))

    def test_report_mode_passes_and_says_what_would_fail(self):
        v = list(verdicts(base(mode="report"), now(t=2000.0)).values())
        lines, rc = r.verdict_lines(v, "report")
        self.assertEqual(rc, 0)
        self.assertIn("would FAIL on 1 row", lines[-1])
        self.assertIn("+100.00% over baseline", lines[0])

    def test_bad_mode_is_refused(self):
        with self.assertRaises(ValueError):
            r.gate_config(base(mode="off"))


class Main(unittest.TestCase):
    def run_main(self, doc, measured, env_ci=False):
        with tempfile.TemporaryDirectory() as tmp:
            b, m = os.path.join(tmp, "b.json"), os.path.join(tmp, "m.json")
            json.dump(doc, open(b, "w"))
            json.dump({"results": [dict(bench=k.split("@")[0], seats=int(k.split("@")[1]), **v)
                                   for k, v in measured.items()]}, open(m, "w"))
            old = os.environ.get("CI")
            os.environ["CI"] = "true" if env_ci else "false"
            try:
                out = io.StringIO()
                with redirect_stdout(out):
                    rc = r.main(["--baseline", b, "--from", m])
            finally:
                if old is None:
                    del os.environ["CI"]
                else:
                    os.environ["CI"] = old
            return rc, out.getvalue()

    def test_enforce_fails_report_passes(self):
        rc, out = self.run_main(base(), now(t=1100.0))
        self.assertEqual(rc, 1)
        self.assertIn("transition@4", out)
        self.assertIn("REGRESSED", out)
        rc, out = self.run_main(base(mode="report"), now(t=1100.0))
        self.assertEqual(rc, 0)
        self.assertIn("report mode: would FAIL", out)

    def test_the_committed_baseline_is_well_formed(self):
        doc = r.load(r.BASELINE)
        mode, tol, rows = r.gate_config(doc)
        self.assertIn(mode, r.MODES)
        self.assertGreater(tol, 0)
        have = {r.key(x) for x in doc["results"] if x.get("instructions") is not None}
        self.assertTrue(rows)
        self.assertEqual([k for k in rows if k not in have], [], "every gated row has a baseline count")


class Refresh(unittest.TestCase):
    def test_merge_keeps_carried_keys_and_tolerances(self):
        old = base(decisions_per_turn={"4": 32.9}, fallback={"backend": "perf"})
        old["results"][0]["tolerance_pct"] = 4.0
        fresh = {"schema": 1, "commit": "def", "backend": "callgrind",
                 "results": [{"bench": "transition", "seats": 4, "instructions": 900.0},
                             {"bench": "legal", "seats": 4, "instructions": 210.0}]}
        doc = r.merge_refresh(old, fresh)
        self.assertEqual(doc["commit"], "def")
        self.assertEqual(doc["decisions_per_turn"], {"4": 32.9})
        self.assertEqual(doc["gate"], old["gate"])
        self.assertEqual(doc["fallback"], {"backend": "perf"})
        self.assertEqual(doc["results"][0]["tolerance_pct"], 4.0)
        self.assertNotIn("tolerance_pct", doc["results"][1])
        self.assertEqual(doc["results"][0]["instructions"], 900.0)

    def test_fresh_fallback_wins(self):
        doc = r.merge_refresh(base(fallback={"backend": "old"}),
                              {"backend": "callgrind", "results": [], "fallback": {"backend": "new"}})
        self.assertEqual(doc["fallback"], {"backend": "new"})


if __name__ == "__main__":
    unittest.main()
