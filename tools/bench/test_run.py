"""run.py's ROWS names the rows gx-bench measures, so the pins workflow can deal them without building it."""
import os
import re
import subprocess
import sys
import tomllib
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import run  # noqa: E402

SUITE = os.path.join(run.ROOT, "crates", "gx-bench", "src", "suite.rs")


class Rows(unittest.TestCase):
    def test_rows_match_gx_bench_list(self):
        if not os.path.isfile(run.BIN):
            self.skipTest("gx-bench is not built")
        # A runner keeps the binary of an earlier checkout, which lists that checkout's rows; the next test
        # compares the rows with the source itself.
        if os.path.getmtime(run.BIN) < os.path.getmtime(SUITE):
            self.skipTest("gx-bench is older than its suite")
        out = subprocess.run([run.BIN, "--list"], capture_output=True, text=True, check=True).stdout
        got = [(ln.split("\t")[0], int(ln.split("\t")[1])) for ln in out.splitlines() if ln]
        self.assertEqual(got, run.ROWS)

    def test_rows_name_every_suite_bench(self):
        with open(SUITE) as f:
            src = f.read()
        in_all = set(re.findall(r'name: "([a-z0-9_]+)"', src)) - {"scale_restore", "scale_pass"}
        names = {n for n, _ in run.ROWS}
        for n in names:
            self.assertIn(n, in_all)
        for n in run.COUNTS:
            self.assertIn(n, names)

    def test_rows_unique(self):
        self.assertEqual(len(run.ROWS), len(set(run.ROWS)))


class MeasuredProfile(unittest.TestCase):
    def cargo(self):
        with open(os.path.join(run.ROOT, "Cargo.toml"), "rb") as f:
            return tomllib.load(f)["profile"]

    def test_it_is_release_with_another_link_time_pass_and_nothing_else(self):
        # mutant_points checks this program for the shipped one: debug assertions must stay as in release.
        self.assertEqual(self.cargo()[run.PROFILE], {"inherits": "release", "lto": "thin", "codegen-units": 16})
        self.assertNotIn("debug-assertions", self.cargo()["release"])

    def test_every_build_and_path_names_it(self):
        self.assertEqual(run.BUILD[run.BUILD.index("--profile") + 1], run.PROFILE)
        self.assertNotIn("--release", run.BUILD)
        self.assertEqual(run.BIN, os.path.join(run.ROOT, "target", run.PROFILE, "gx-bench"))
        with open(os.path.join(run.ROOT, "tools", "gate.sh"), encoding="utf-8") as f:
            self.assertIn(f"--release-binary target/{run.PROFILE}/gx-bench", f.read())

    def test_the_build_text_says_how_it_was_built(self):
        self.assertEqual(run.build_profile(),
                         "measured profile (thin link-time optimisation, 16 codegen units)")
        self.assertEqual(run.build_profile("release"),
                         "release profile (fat link-time optimisation, 1 codegen unit)")

    def test_release_baselines_stay_on_the_history(self):
        for build in (run.build_profile(), run.build_profile("release")):
            self.assertTrue(run.optimised(build), build)
        self.assertFalse(run.optimised("cargo's default release settings"))
        self.assertFalse(run.optimised(None))


if __name__ == "__main__":
    unittest.main()
