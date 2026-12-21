"""Tests for tools/bench/due.py: when the pins workflow re-measures the bench.

  python3 -m unittest tools/bench/test_due.py
"""
import json
import os
import sys
import io
import types
import unittest
import unittest.mock

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import due  # noqa: E402

PREFS = ["Cargo.toml", "tools/bench/", "crates/gx-core/"]


STALE = 5.0
FRESH = 1.0
HIT = ["docs/x.md", "crates/gx-core/src/a.rs"]


class OnceADay(unittest.TestCase):
    """D-BENCH-DAILY-1221: only opsd's dispatch (a manual run) measures; a push or schedule run never does."""

    def test_push_and_schedule_never_measure(self):
        for event in ("push", "schedule"):
            ok, why = due.due(event, True, HIT, PREFS, STALE)
            self.assertFalse(ok)
            self.assertIn("D-BENCH-DAILY-1221", why)

    def test_manual_run_still_measures(self):
        self.assertTrue(due.due("workflow_dispatch", False, [], PREFS, FRESH)[0])

    def test_the_switch_is_off_in_the_tree(self):
        self.assertFalse(due.PUSH_BENCH)

    def test_main_on_push_asks_nobody(self):
        with unittest.mock.patch.object(due, "pending", side_effect=AssertionError("asked gh")), \
                unittest.mock.patch("sys.stdout", new_callable=io.StringIO) as out:
            self.assertEqual(due.main(["--event", "push"]), 0)
        self.assertTrue(out.getvalue().startswith("0 "))


class Due(unittest.TestCase):
    """The rule before 12-21 (PUSH_BENCH True), kept so the switch can go back."""

    def setUp(self):
        patcher = unittest.mock.patch.object(due, "PUSH_BENCH", True)
        patcher.start()
        self.addCleanup(patcher.stop)
    def test_stale_with_benchmarked_path_is_due_on_push(self):
        ok, why = due.due("push", False, HIT, PREFS, STALE)
        self.assertTrue(ok)
        self.assertIn("crates/gx-core/src/a.rs", why)

    def test_stale_with_benchmarked_path_is_due_on_schedule(self):
        self.assertTrue(due.due("schedule", False, HIT, PREFS, STALE)[0])

    def test_fresh_baseline_is_not_due_on_push(self):
        self.assertFalse(due.due("push", True, HIT, PREFS, FRESH)[0])
        self.assertFalse(due.due("push", False, None, PREFS, FRESH)[0])

    def test_age_boundary(self):
        self.assertTrue(due.due("push", False, HIT, PREFS, due.MIN_AGE_HOURS)[0])
        self.assertFalse(due.due("push", False, HIT, PREFS, due.MIN_AGE_HOURS - 0.01)[0])

    def test_stale_without_benchmarked_change_is_not_due(self):
        self.assertFalse(due.due("push", False, ["docs/x.md", "web/a.ts"], PREFS, STALE)[0])
        self.assertFalse(due.due("push", False, [], PREFS, STALE)[0])

    def test_manual_run_is_always_due(self):
        self.assertTrue(due.due("workflow_dispatch", False, [], PREFS, FRESH)[0])
        self.assertTrue(due.due("workflow_dispatch", False, [], PREFS, None)[0])

    def test_unreadable_diff_is_due_when_stale(self):
        self.assertTrue(due.due("push", False, None, PREFS, STALE)[0])
        self.assertTrue(due.due("push", False, None, PREFS, None)[0])

    def test_census_change_is_due_when_stale(self):
        self.assertTrue(due.due("push", True, [], PREFS, STALE)[0])

    def test_pending_remeasure_is_not_due(self):
        self.assertFalse(due.due("push", True, HIT, PREFS, STALE, True)[0])
        self.assertFalse(due.due("schedule", False, None, PREFS, None, True)[0])

    def test_manual_run_ignores_pending(self):
        self.assertTrue(due.due("workflow_dispatch", False, [], PREFS, FRESH, True)[0])


class Gh:
    def __init__(self, rc=0, out="[]", exc=None, err=""):
        self.rc, self.out, self.exc, self.err = rc, out, exc, err

    def __call__(self, cmd, **kw):
        if self.exc:
            raise self.exc
        return types.SimpleNamespace(returncode=self.rc, stdout=self.out, stderr=self.err)


class Pending(unittest.TestCase):
    def test_open_pr_touching_the_baseline_is_pending(self):
        out = json.dumps([{"files": [{"path": due.BASELINE_PATH}]}])
        self.assertTrue(due.pending("o/r", Gh(out=out)))

    def test_open_pr_without_the_baseline_is_not(self):
        out = json.dumps([{"files": [{"path": "docs/hld/spec/census.json"}]}])
        self.assertFalse(due.pending("o/r", Gh(out=out)))

    def test_no_open_pr_is_not_pending(self):
        self.assertFalse(due.pending("o/r", Gh()))

    def test_gh_failure_is_pending(self):
        self.assertTrue(due.pending("o/r", Gh(rc=1)))
        self.assertTrue(due.pending("o/r", Gh(out="not json")))
        self.assertTrue(due.pending("o/r", Gh(exc=OSError("no gh"))))

    def test_gh_failure_reason_reaches_the_log_line(self):
        why = due.pending("o/r", Gh(rc=4, err="HTTP 401: Bad credentials"))
        self.assertIn("HTTP 401", why)
        ok, line = due.due("push", True, HIT, PREFS, STALE, why, push_bench=True)
        self.assertFalse(ok)
        self.assertIn("HTTP 401", line)


if __name__ == "__main__":
    unittest.main()
