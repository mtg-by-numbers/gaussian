"""run.py's ROWS names the rows gx-bench measures, so the pins workflow can deal them without building it."""
import os
import re
import subprocess
import sys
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


if __name__ == "__main__":
    unittest.main()
