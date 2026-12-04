"""Tests for tools/ci/coverage_skip.py on a git fixture: code A (measured), code B, pins C."""
import os
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
import coverage_skip  # noqa: E402

PIN = "docs/hld/spec/coverage.json"


class Fixture(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.old = os.getcwd()
        os.chdir(self.tmp.name)
        self.addCleanup(self.tmp.cleanup)
        self.addCleanup(os.chdir, self.old)
        self.git("init", "-q")
        self.a = self.commit("crates/a.rs")
        self.b = self.commit("crates/b.rs")
        self.c = self.commit(PIN)

    def git(self, *args):
        return subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@t", *args],
                              check=True, capture_output=True, text=True).stdout.strip()

    def commit(self, path):
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "a") as f:
            f.write("x\n")
        self.git("add", path)
        self.git("commit", "-q", "-m", path)
        return self.git("rev-parse", "HEAD")

    def test_schedule_unmeasured_code_under_pins_measures(self):
        self.assertEqual(coverage_skip.decide("schedule", self.a), "measure")

    def test_schedule_measured_code_skips(self):
        self.assertEqual(coverage_skip.decide("schedule", self.b), "skip")

    def test_schedule_without_a_row_or_unknown_commit_measures(self):
        self.assertEqual(coverage_skip.decide("schedule", ""), "measure")
        self.assertEqual(coverage_skip.decide("schedule", "0" * 40), "measure")

    def test_dispatch_follows_schedule(self):
        self.assertEqual(coverage_skip.decide("workflow_dispatch", self.a), "measure")
        self.assertEqual(coverage_skip.decide("workflow_dispatch", self.b), "skip")

    def test_push_at_pins_head_skips(self):
        self.assertEqual(coverage_skip.decide("push", self.a), "skip")

    def test_push_at_code_head_measures(self):
        self.git("reset", "-q", "--hard", self.b)
        self.assertEqual(coverage_skip.decide("push", self.a), "measure")

    def test_last_commit_reads_the_last_row(self):
        with open("rows.json", "w") as f:
            f.write('{"rows":[{"commit":"aa"},{"commit":"bb"}]}')
        self.assertEqual(coverage_skip.last_commit("rows.json"), "bb")
        self.assertEqual(coverage_skip.last_commit("missing.json"), "")


if __name__ == "__main__":
    unittest.main()
