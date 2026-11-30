"""Tests for tools/static/workflows.py's cap rule, on both paths (parsed document, plain text).

    python3 -m unittest tools/static/test_workflows.py
"""
import os, sys, unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import workflows  # noqa: E402

try:
    import yaml
except ImportError:
    yaml = None


def wf(*jobs):
    return "name: t\non: push\njobs:\n" + "".join(jobs)


OK = "  a:\n    runs-on: x\n    timeout-minutes: 10\n    steps:\n      - run: y\n"
MISSING = "  b:\n    runs-on: x\n    steps:\n      - run: y\n"
SIXTY = "  c:\n    timeout-minutes: 60\n    steps:\n      - run: y\n"
EXPR = "  d:\n    timeout-minutes: ${{ vars.T }}\n    steps:\n      - run: y\n"
STEP_ONLY = ("  e:\n    runs-on: x\n    steps:\n      - run: y\n        timeout-minutes: 5\n"
             "      - name: z\n        timeout-minutes: 3\n        run: y\n")
COMMENT = "  f:\n    timeout-minutes: 5  # note\n    steps:\n      - run: y\n"


class Caps(unittest.TestCase):
    def check(self, text):
        out = [workflows.cap_problems_text("w.yml", text)]
        if yaml is not None:
            out.append(workflows.cap_problems_doc("w.yml", yaml.safe_load(text)))
        return out

    def same(self, text, want):
        for got in self.check(text):
            self.assertEqual(len(got), len(want), got)
            for g, w in zip(got, want):
                self.assertIn(w, g)

    def test_ten_passes(self):
        self.same(wf(OK), [])

    def test_missing(self):
        self.same(wf(MISSING), ["job b: timeout-minutes is missing; every job is capped at 10 (split the job, never raise the cap)"])

    def test_sixty(self):
        self.same(wf(SIXTY), ["job c: timeout-minutes is 60;"])

    def test_expression(self):
        self.same(wf(EXPR), ["job d: timeout-minutes is ${{ vars.T }};"])

    def test_two_jobs_one_bad(self):
        self.same(wf(OK, SIXTY), ["job c: timeout-minutes is 60;"])

    def test_step_timeout_is_not_the_job_cap(self):
        self.same(wf(STEP_ONLY), ["job e: timeout-minutes is missing;"])

    def test_comment_after_value(self):
        self.same(wf(COMMENT), [])

    def test_zero_fails(self):
        self.same(wf(OK.replace("10", "0")), ["job a: timeout-minutes is 0;"])


class Tree(unittest.TestCase):
    def test_repo_workflows_are_capped(self):
        self.assertEqual(workflows.main([]), 0)


if __name__ == "__main__":
    unittest.main()
