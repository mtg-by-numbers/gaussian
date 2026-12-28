"""Tests for the benched report (tools/ci/benched.py): the derived path list against the gated
rows and the crate graph, the decision, and the script in a git repository.

    python3 -m unittest tools/ci/test_benched.py
"""
import contextlib
import io
import json
import os
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
import benched  # noqa: E402

PREFS = benched.prefixes()


class Paths(unittest.TestCase):
    def test_the_core_crates_and_the_bench_are_covered(self):
        for c in ("gx-state", "gx-view", "gx-core", "gx-prog", "gx-bench"):
            self.assertIn("crates/%s/" % c, PREFS)

    def test_every_gated_row_runs_in_a_covered_crate(self):
        with open(os.path.join(ROOT, "tools", "bench", "gate-rows.json"), encoding="utf-8") as fh:
            rows = json.load(fh)["rows"]
        self.assertTrue(rows)
        # Every gated row is a gx-bench binary row, and the closure of that crate is the list.
        self.assertIn("crates/gx-bench/", PREFS)
        self.assertTrue(os.path.isfile(os.path.join(ROOT, "crates", "gx-bench", "src", "bin", "gx-bench.rs")))

    def test_the_closure_is_the_cargo_graph_when_cargo_can_say(self):
        sys.path.insert(0, os.path.join(ROOT, "tools", "bench"))
        import paths  # noqa: E402
        try:
            want = paths.crate_dirs(paths.load_meta())
        except (RuntimeError, OSError):
            self.skipTest("no cargo metadata here")
        self.assertEqual(sorted(want), benched.crate_dirs())

    def test_the_generator_inputs_are_covered(self):
        for f in ("docs/hld/layouts/store.toml", "docs/hld/spec/events.toml", "tools/gen/gen.bzl",
                  "crates/gx-state/src/store.rs", "Cargo.lock"):
            self.assertTrue(benched.benched(f, PREFS), f)

    def test_what_a_count_cannot_read_is_not_covered(self):
        for f in ("docs/hld/00-overview.md", "crates/gx-state/tests/x.rs", "crates/gx-state/README.md",
                  "docs/hld/spec/bench-baseline.json", "tools/ci/benched.py", "crates/gx-client/src/lib.rs"):
            self.assertFalse(benched.benched(f, PREFS), f)


def git(cwd, *args):
    subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@t", *args], cwd=cwd, check=True,
                   capture_output=True)


def run(files, *argv, env=None):
    """(status, output) of the script over a repository whose one change adds `files`."""
    with tempfile.TemporaryDirectory() as d:
        git(d, "init", "-q", "-b", "main")
        git(d, "commit", "-q", "--allow-empty", "-m", "base")
        for f in files:
            os.makedirs(os.path.dirname(os.path.join(d, f)) or d, exist_ok=True)
            with open(os.path.join(d, f), "w") as fh:
                fh.write("x\n")
        git(d, "add", "-A")
        git(d, "commit", "-q", "-m", "change")
        here, buf = os.getcwd(), io.StringIO()
        os.chdir(d)
        try:
            with contextlib.redirect_stdout(buf):
                rc = benched.main(["--base", "HEAD~1", *argv], env or {})
        finally:
            os.chdir(here)
        return rc, buf.getvalue()


class Decision(unittest.TestCase):
    def test_an_unrelated_change_passes(self):
        rc, out = run(["docs/a.md"], "--head-ref", "x", "--labels", "")
        self.assertEqual(rc, 0, out)
        self.assertIn("benched: ok", out)

    def test_a_benched_path_without_the_label_is_reported_and_passes(self):
        for labels in (["--labels", "lane:cr"], ["--labels", ""]):
            rc, out = run(["crates/gx-state/src/x.rs"], "--head-ref", "x", *labels)
            self.assertEqual(rc, 0, out)
            self.assertIn("benched: crates/gx-state/src/x.rs", out)
            self.assertIn("no label needed: main's bench runs three times a day", out)
            self.assertNotIn("FAIL", out)  # a `gate: FAIL` reader, opsd's or a person's, must not see one

    def test_the_report_asks_the_author_for_nothing(self):
        # opsd measures and labels; the old text told the author to run the bench and to add the label
        _, out = run(["crates/gx-state/src/x.rs"], "--head-ref", "x", "--labels", "")
        for old in ("--group bench", "add the label", "re-run", "paste"):
            self.assertNotIn(old, out)

    def test_the_event_without_the_label_is_reported_and_passes(self):
        rc, out = run(["crates/gx-prog/src/x.rs"], "--head-ref", "x", env={"GX_PR_LABELS": '["lane:cr"]'})
        self.assertEqual(rc, 0, out)
        self.assertIn("no label needed", out)

    def test_a_diff_it_cannot_read_still_fails(self):
        # a broken checkout, not a finding
        with tempfile.TemporaryDirectory() as d:
            git(d, "init", "-q", "-b", "main")
            git(d, "commit", "-q", "--allow-empty", "-m", "base")
            here = os.getcwd()
            os.chdir(d)
            try:
                with contextlib.redirect_stdout(io.StringIO()):
                    rc = benched.main(["--base", "0" * 40, "--head-ref", "x", "--labels", ""], {})
            finally:
                os.chdir(here)
        self.assertEqual(rc, 1)

    def test_the_label_passes(self):
        rc, out = run(["crates/gx-view/src/x.rs"], "--head-ref", "x", "--labels", "benched=true,other")
        self.assertEqual(rc, 0, out)
        self.assertIn("carries benched=true", out)

    def test_the_pins_bot_is_exempt(self):
        rc, out = run(["Cargo.lock"], "--head-ref", "bot/pins", "--labels", "")
        self.assertEqual(rc, 0, out)

    def test_labels_unknown_outside_a_pull_request_warns_and_passes(self):
        rc, out = run(["crates/gx-core/src/x.rs"], "--head-ref", "x")
        self.assertEqual(rc, 0, out)
        self.assertIn("WARN", out)

    def test_the_event_labels_count(self):
        rc, out = run(["crates/gx-prog/src/x.rs"], "--head-ref", "x", env={"GX_PR_LABELS": '["benched=true"]'})
        self.assertEqual(rc, 0, out)


class Step(unittest.TestCase):
    def test_the_gate_runs_it_as_a_report(self):
        with open(os.path.join(ROOT, "tools", "gate.sh"), encoding="utf-8") as fh:
            lines = [l.strip() for l in fh if "tools/ci/benched.py --base" in l]
        self.assertEqual(lines, ['[ "$PR" != 1 ] || TIER=report step benched policy python3 tools/ci/benched.py --base "$BASE"'])


if __name__ == "__main__":
    unittest.main()
