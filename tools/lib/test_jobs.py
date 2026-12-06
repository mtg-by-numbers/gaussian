import os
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


if __name__ == "__main__":
    unittest.main()
