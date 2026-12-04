"""run.py's ROWS names the rows gx-bench measures, so the pins workflow can deal them without building it."""
import os
import re
import subprocess
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import run  # noqa: E402


class Rows(unittest.TestCase):
    def test_rows_match_gx_bench_list(self):
        if not os.path.isfile(run.BIN):
            self.skipTest("gx-bench is not built")
        out = subprocess.run([run.BIN, "--list"], capture_output=True, text=True, check=True).stdout
        got = [(ln.split("\t")[0], int(ln.split("\t")[1])) for ln in out.splitlines() if ln]
        self.assertEqual(got, run.ROWS)

    def test_rows_name_every_suite_bench(self):
        src = open(os.path.join(run.ROOT, "crates", "gx-bench", "src", "suite.rs")).read()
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
