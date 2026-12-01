"""Tests for tools/bench/due.py: when the pins workflow re-measures the bench.

  python3 -m unittest tools/bench/test_due.py
"""
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import due  # noqa: E402

PREFS = ["Cargo.toml", "tools/bench/", "crates/gx-core/"]


class Due(unittest.TestCase):
    def test_census_change_is_due(self):
        self.assertTrue(due.due("schedule", True, [], PREFS)[0])

    def test_schedule_and_manual_runs_are_due(self):
        self.assertTrue(due.due("workflow_dispatch", False, [], PREFS)[0])
        self.assertTrue(due.due("schedule", True, [], PREFS)[0])
        self.assertFalse(due.due("schedule", False, [], PREFS)[0])

    def test_unreadable_diff_is_due(self):
        self.assertTrue(due.due("schedule", False, None, PREFS)[0])

    def test_bench_path_is_due(self):
        ok, why = due.due("schedule", False, ["docs/x.md", "crates/gx-core/src/a.rs"], PREFS)
        self.assertTrue(ok)
        self.assertIn("crates/gx-core/src/a.rs", why)

    def test_other_paths_are_not(self):
        self.assertFalse(due.due("schedule", False, ["docs/x.md", "web/a.ts"], PREFS)[0])
        self.assertFalse(due.due("schedule", False, [], PREFS)[0])


if __name__ == "__main__":
    unittest.main()


class QueueFriendly(unittest.TestCase):
    def test_a_push_never_measures(self):
        self.assertFalse(due.due("push", True, ["crates/gx-core/src/a.rs"], PREFS)[0])

    def test_schedule_off_the_bench_hour_does_not_measure(self):
        self.assertFalse(due.due("schedule", True, None, PREFS, hour=due.BENCH_HOUR + 2)[0])
        self.assertFalse(due.due("schedule", True, None, PREFS, hour=due.BENCH_HOUR + 1)[0])

    def test_schedule_measures_every_four_hours(self):
        for h in (2, 6, 10, 14, 18, 22):
            self.assertTrue(due.due("schedule", True, None, PREFS, hour=h)[0], h)

    def test_manual_run_always_measures(self):
        self.assertTrue(due.due("workflow_dispatch", False, [], PREFS, hour=3)[0])
