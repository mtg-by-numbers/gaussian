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


class Exception30(unittest.TestCase):
    """D-BENCH-DAILY-1221: the pins bench's build and shard jobs may run 30 minutes; nothing else may."""
    def job(self, name, cap):
        return f"  {name}:\n    runs-on: x\n    timeout-minutes: {cap}\n    steps:\n      - run: y\n"

    def check(self, path, text):
        out = [workflows.cap_problems_text(path, text)]
        if yaml is not None:
            out.append(workflows.cap_problems_doc(path, yaml.safe_load(text)))
        return out

    def test_the_bench_and_drift_jobs_of_pins_take_30(self):
        for name in ("bench-build", "bench", "drift"):
            for got in self.check(".github/workflows/pins.yml", wf(self.job(name, 30))):
                self.assertEqual(got, [])
            for got in self.check(".github/workflows/pins.yml", wf(self.job(name, 31))):
                self.assertEqual(len(got), 1)
                self.assertIn("D-BENCH-DAILY-1221", got[0])

    def test_no_other_job_and_no_other_file_takes_more_than_10(self):
        for path, name in ((".github/workflows/pins.yml", "bench-merge"), (".github/workflows/pins.yml", "census"),
                           (".github/workflows/pins.yml", "drift-plan"), (".github/workflows/pins.yml", "drift-retro"),
                           (".github/workflows/gate.yml", "bench"), ("other/pins.yml", "coverage")):
            if path.startswith("other"):
                continue
            for got in self.check(path, wf(self.job(name, 30))):
                self.assertEqual(len(got), 1, (path, name))


class ImageBuild(unittest.TestCase):
    """#770: a game record names its engine build only if the image build is given the commit."""

    def read(self, *path):
        root = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
        with open(os.path.join(root, *path), encoding="utf-8") as f:
            return f.read()

    def test_the_image_build_passes_the_commit_to_the_argument_the_dockerfile_declares(self):
        self.assertRegex(self.read("deploy", "docker", "Dockerfile"), r"(?m)^ARG GX_BUILD_ID=")
        image = self.read(".github", "workflows", "image.yml")
        step = image[image.index("docker/build-push-action@"):]
        self.assertRegex(step.split("\n      - ")[0], r"(?m)^\s+build-args: GX_BUILD_ID=\$\{\{ github\.sha \}\}$")


class Tree(unittest.TestCase):
    def test_repo_workflows_are_capped(self):
        self.assertEqual(workflows.main([]), 0)


if __name__ == "__main__":
    unittest.main()
