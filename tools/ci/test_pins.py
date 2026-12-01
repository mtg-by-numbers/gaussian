"""tools/ci/pins.py: a feature change may not edit a derived pin; a pins-only change may."""
import os
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pins  # noqa: E402

CENSUS = "crates/gx-compile/tests/census.ids"
BASELINE = "docs/hld/spec/bench-baseline.json"


class Problems(unittest.TestCase):
    def test_feature_without_pins_passes(self):
        self.assertEqual(pins.problems(["crates/gx-core/src/lib.rs"]), [])

    def test_feature_with_a_pin_fails(self):
        self.assertEqual(pins.problems(["crates/gx-core/src/lib.rs", CENSUS]), [CENSUS])

    def test_pins_only_change_passes(self):
        self.assertEqual(pins.problems([CENSUS, BASELINE, "docs/bench/README.md",
                                        "docs/hld/spec/bench-manifest.json"]), [])

    def test_generated_pages_alone_pass(self):
        self.assertEqual(pins.problems(["docs/bench/README.md", "crates/x.rs"]), [])

    def test_empty_change_passes(self):
        self.assertEqual(pins.problems([]), [])


class Cli(unittest.TestCase):
    def run_in(self, repo, *args):
        return subprocess.run([sys.executable, os.path.abspath(pins.__file__), *args],
                              cwd=repo, capture_output=True, text=True)

    def test_diff_against_base(self):
        with tempfile.TemporaryDirectory() as d:
            def git(*a):
                subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@t", *a], cwd=d,
                               check=True, capture_output=True)
            git("init", "-q", "-b", "main")
            os.makedirs(os.path.join(d, os.path.dirname(CENSUS)))
            for p in (CENSUS, "a.rs"):
                with open(os.path.join(d, p), "w") as f:
                    f.write("1\n")
            git("add", "-A")
            git("commit", "-qm", "base")
            for p in (CENSUS, "a.rs"):
                with open(os.path.join(d, p), "a") as f:
                    f.write("2\n")
            git("commit", "-qam", "feature")
            r = self.run_in(d, "--base", "HEAD~1")
            self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
            self.assertIn(CENSUS, r.stdout)
            r = self.run_in(d, "--base", "HEAD")
            self.assertEqual(r.returncode, 0, r.stdout + r.stderr)


if __name__ == "__main__":
    unittest.main()
