"""tools/ci/pins.py: a feature change may not edit a derived pin; a pins-only change may."""
import os
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pins  # noqa: E402
import test_diffbase as tdb  # noqa: E402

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

    def test_the_m1_floors_are_a_pin_but_not_a_census_floor(self):
        floors = "crates/gx-bench/tests/m1/m1.floors"
        self.assertEqual(pins.problems(["crates/gx-core/src/lib.rs", floors]), [floors])
        self.assertEqual(pins.problems([floors]), [])
        self.assertFalse(pins.census_moved([floors]))

    def test_the_parity_summary_is_a_pin_the_patch_may_carry(self):
        latest = "docs/hld/spec/parity-latest.json"
        self.assertEqual(pins.problems(["crates/gx-core/src/lib.rs", latest]), [latest])
        self.assertEqual(pins.problems([latest]), [])
        self.assertEqual(pins.strays([latest]), [])
        self.assertFalse(pins.census_moved([latest]))

    def test_empty_change_passes(self):
        self.assertEqual(pins.problems([]), [])


class CensusMoved(unittest.TestCase):
    """Only a census floor makes the bench due; the red-first row the same job appends does not."""
    PROVING = ["docs/hld/spec/strength.json", "docs/proving.md", "docs/img/proving-trend.svg"]

    def test_a_proving_row_alone_moved_no_count(self):
        self.assertFalse(pins.census_moved(self.PROVING))

    def test_a_count_or_an_id_moved_a_count(self):
        self.assertTrue(pins.census_moved(["crates/gx-compile/tests/census.counts"]))
        self.assertTrue(pins.census_moved(["crates/gx-compile/tests/census.ids"]))

    def test_the_rest_of_the_patch_moved_no_count(self):
        self.assertFalse(pins.census_moved([BASELINE, "docs/hld/spec/coverage.json",
                                            "docs/bench/README.md", "crates/x.rs"]))

    def test_nothing_at_all_moved_no_count(self):
        self.assertFalse(pins.census_moved([]))

    def test_census_reads_stdin(self):
        run = lambda text: subprocess.run([sys.executable, os.path.abspath(pins.__file__), "--census"],  # noqa: E731
                                          input=text, capture_output=True, text=True)
        self.assertEqual(run("\n".join(self.PROVING) + "\n").stdout.strip(), "0")
        self.assertEqual(run("docs/hld/spec/strength.json\n" + CENSUS + "\n").stdout.strip(), "1")


class CombinedPatch(unittest.TestCase):
    """The bot's one pull request: census, baseline and every page the bench tools write."""
    PATCH = [CENSUS, "crates/gx-compile/tests/census.counts", BASELINE,
             "docs/hld/spec/bench-manifest.json", "docs/bench/README.md", "docs/bench/methods.md",
             "docs/bench/img/transition.svg", "docs/blog/09-search-copy-undo-playout.md",
             "docs/hld/17-wire-protocol.md", "docs/blog/img/09-depth.svg"]

    def test_is_pins_only(self):
        self.assertEqual(pins.problems(self.PATCH), [])
        self.assertEqual(pins.strays(self.PATCH), [])

    def test_every_path_is_ours(self):
        self.assertTrue(all(pins.ours(p) for p in self.PATCH))

    def test_the_analytics_snapshot_is_ours(self):
        snap = ["docs/hld/spec/analytics.json", "docs/analytics.md", "docs/img/analytics-census.svg",
                "docs/roadmap.md", "docs/img/roadmap.svg"]
        self.assertEqual(pins.strays(snap), [])
        self.assertEqual(pins.problems(self.PATCH + snap), [])
        self.assertEqual(pins.problems(["crates/x.rs", "docs/hld/spec/analytics.json"]),
                         ["docs/hld/spec/analytics.json"])

    def test_the_proving_strength_files_are_ours(self):
        proving = ["docs/hld/spec/strength.json", "docs/proving.md", "docs/img/proving-trend.svg"]
        self.assertEqual(pins.strays(proving), [])
        self.assertEqual(pins.problems(self.PATCH + proving), [])
        self.assertEqual(pins.problems(["crates/x.rs", "docs/hld/spec/strength.json"]),
                         ["docs/hld/spec/strength.json"])

    def test_the_coverage_files_are_ours(self):
        cov = ["docs/hld/spec/coverage.json", "docs/coverage.md",
               "docs/img/coverage-by-crate.svg", "docs/img/coverage-trend.svg"]
        self.assertEqual(pins.strays(cov), [])
        self.assertEqual(pins.problems(cov), [])
        self.assertEqual(pins.problems(self.PATCH + cov), [])
        self.assertEqual(pins.problems(["crates/x.rs", "docs/hld/spec/coverage.json"]),
                         ["docs/hld/spec/coverage.json"])

    def test_a_stray_path_is_named(self):
        self.assertEqual(pins.strays(self.PATCH + ["tools/bench/run.py", ""]), ["tools/bench/run.py"])
        self.assertEqual(pins.problems(self.PATCH + ["tools/bench/run.py"]),
                         sorted(p for p in self.PATCH if pins.pinned(p)))

    def test_only_ours_reads_stdin(self):
        run = lambda text: subprocess.run([sys.executable, os.path.abspath(pins.__file__), "--only-ours"],  # noqa: E731
                                          input=text, capture_output=True, text=True)
        self.assertEqual(run("\n".join(self.PATCH) + "\n").returncode, 0)
        bad = run(BASELINE + "\ncrates/gx-core/src/lib.rs\n")
        self.assertEqual(bad.returncode, 1)
        self.assertIn("crates/gx-core/src/lib.rs", bad.stdout)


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


class StaleMerge(unittest.TestCase):
    def test_a_pin_main_gained_after_the_base_is_not_the_pull_requests(self):
        with tdb.scratch() as repo:
            tdb.git(repo, "init", "-q", "-b", "main")
            newer, _, _ = tdb.stale_merge(repo)
            r = subprocess.run([sys.executable, os.path.join(os.path.dirname(os.path.abspath(__file__)), "pins.py"),
                                "--base", newer], cwd=repo, capture_output=True, text=True,
                               env=dict(os.environ, GITHUB_EVENT_NAME="pull_request"))
            self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
            self.assertNotIn(tdb.PIN, r.stdout)

    def test_a_local_merge_of_main_is_diffed_from_the_given_base(self):
        # the pre-push hook after merging main into a branch: HEAD's first parent is the branch itself
        with tdb.scratch() as repo:
            tdb.git(repo, "init", "-q", "-b", "main")
            newer, _, _ = tdb.stale_merge(repo)
            env = {k: v for k, v in os.environ.items() if k != "GITHUB_EVENT_NAME"}
            r = subprocess.run([sys.executable, os.path.join(os.path.dirname(os.path.abspath(__file__)), "pins.py"),
                                "--base", newer], cwd=repo, capture_output=True, text=True, env=env)
            self.assertNotIn("diffbase:", r.stdout + r.stderr)


if __name__ == "__main__":
    unittest.main()
