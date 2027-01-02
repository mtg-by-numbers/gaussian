"""tools/ci/passed.py and its use in gate.yml: a scheduled full run of a commit that already passed is skipped."""
import os
import pathlib
import sys
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools" / "ci"))
import passed  # noqa: E402


def job(name, conclusion="success"):
    return {"name": name, "conclusion": conclusion}


GOOD = [job("plan"), job("static"), job("lint"), job("test (1/2)"), job("test (2/2)"), job("bench (1/1)"), job("verdict")]
SKIPPED = [job("plan")] + [job(n, "skipped") for n in ("static", "lint", "test", "bench", "verdict")]


def run(n, jobs, conclusion="success", status="completed", event="schedule", sha="abc"):
    return {"id": n, "status": status, "conclusion": conclusion, "event": event, "head_sha": sha,
            "html_url": "u/%d" % n, "jobs": jobs}


def api_of(*runs):
    def api(path):
        if "/workflows/gate.yml/runs?" in path:
            return {"workflow_runs": list(runs)}
        n = int(path.split("/runs/")[1].split("/")[0])
        jobs = [r for r in runs if r["id"] == n][0]["jobs"]
        return {"total_count": len(jobs), "jobs": jobs}
    return api


class Passed(unittest.TestCase):
    def found(self, *runs):
        return passed.passed("o/r", "abc", "99", api_of(*runs))

    def test_a_complete_success_of_the_commit_counts(self):
        self.assertEqual(self.found(run(1, GOOD)), "u/1")
        self.assertEqual(self.found(run(1, GOOD, event="workflow_dispatch")), "u/1")

    def test_nothing_else_counts(self):
        self.assertIsNone(self.found())
        self.assertIsNone(self.found(run(1, GOOD, sha="other")))
        self.assertIsNone(self.found(run(1, GOOD, event="pull_request")))
        self.assertIsNone(self.found(run(99, GOOD)), "the run itself")
        self.assertIsNone(self.found(run(1, GOOD, status="in_progress")))
        for conclusion in ("failure", "cancelled", "timed_out"):
            self.assertIsNone(self.found(run(1, GOOD, conclusion=conclusion)), conclusion)
        for missing in ("static", "lint", "test", "verdict"):
            jobs = [j for j in GOOD if not j["name"].startswith(missing)]
            self.assertIsNone(self.found(run(1, jobs)), "partial: no " + missing)
        part = [job("lint", "skipped") if j["name"] == "lint" else j for j in GOOD]
        self.assertIsNone(self.found(run(1, part)), "partial: lint skipped")

    def test_the_newest_run_that_ran_anything_decides(self):
        red = [job("plan"), job("static", "failure")]
        self.assertIsNone(self.found(run(1, GOOD), run(2, red, conclusion="failure")))
        self.assertEqual(self.found(run(1, red, conclusion="failure"), run(2, GOOD)), "u/2")
        self.assertEqual(self.found(run(1, GOOD), run(2, SKIPPED)), "u/1", "a skipped run says nothing")
        self.assertEqual(self.found(run(1, GOOD), run(2, [], conclusion="cancelled")), "u/1", "replaced while pending")
        self.assertIsNone(self.found(run(2, SKIPPED)), "a skipped run is no success of its own")

    def test_a_failed_lookup_lets_the_run_go_ahead(self):
        def broken(path):
            raise OSError("no network")
        with tempfile.TemporaryDirectory() as d:
            out = os.path.join(d, "out")
            passed.main({"SHA": "abc", "REPO": "o/r", "GITHUB_OUTPUT": out}, broken)
            self.assertEqual(open(out).read(), "skip=0\n")
            os.remove(out)
            passed.main({"SHA": "abc", "REPO": "o/r", "GITHUB_OUTPUT": out}, api_of(run(1, GOOD)))
            self.assertEqual(open(out).read(), "skip=1\n")

    def test_gate_yml_asks_on_a_scheduled_run_only_and_skips_every_group(self):
        text = (ROOT / ".github" / "workflows" / "gate.yml").read_text(encoding="utf-8")
        self.assertIn("skip: ${{ steps.passed.outputs.skip }}", text)
        step = text[text.index("- name: passed already"):]
        step = step[:step.index("\n\n")]
        self.assertIn("if: github.event_name == 'schedule'\n", step)
        self.assertIn("continue-on-error: true", step)
        self.assertIn("run: python3 tools/ci/passed.py", step)
        for name in ("static", "lint", "test", "bench", "verdict"):
            block = text[text.index("\n  %s:\n" % name):]
            cond = [l for l in block.splitlines() if l.startswith("    if:")][0]
            self.assertIn("needs.plan.outputs.skip != '1'", cond, name)


if __name__ == "__main__":
    unittest.main()
