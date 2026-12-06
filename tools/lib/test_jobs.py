import os
import re
import subprocess
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import jobs  # noqa: E402


def budget(**kw):
    env = {k: v for k, v in os.environ.items() if k not in ("GX_JOBS", "CARGO_BUILD_JOBS")}
    env.update(kw)
    return jobs.job_budget(env)


class JobBudget(unittest.TestCase):
    def test_default(self):
        self.assertEqual(budget(), "4")

    def test_cargo_build_jobs(self):
        self.assertEqual(budget(CARGO_BUILD_JOBS="6"), "6")

    def test_gx_jobs_wins(self):
        self.assertEqual(budget(GX_JOBS="2", CARGO_BUILD_JOBS="6"), "2")


class OneDefault(unittest.TestCase):
    def test_no_script_states_its_own_default(self):
        root = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
        out = subprocess.run(
            ["git", "grep", "-nE", r"CARGO_BUILD_JOBS(:-|\"?, *\")[0-9]|DEFAULT_BUILD_JOBS *=",
             "--", "tools", ":!tools/xengine/gorge-side", ":!tools/lib/test_jobs.py"],
            cwd=root, capture_output=True, text=True,
        ).stdout
        self.assertEqual(out, "")


if __name__ == "__main__":
    unittest.main()
