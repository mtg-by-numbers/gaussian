"""Workflow regression tests for .github/workflows/pins.yml and pages.yml (#1271)."""
import pathlib
import re
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
PINS_YML = ROOT / ".github" / "workflows" / "pins.yml"
PAGES_YML = ROOT / ".github" / "workflows" / "pages.yml"


def job_block(text, job_name):
    """Return the raw lines of top-level job `job_name` under `jobs:`."""
    lines = text.splitlines()
    in_jobs = False
    job_indent = None
    out = []
    capturing = False
    for line in lines:
        stripped = line.lstrip()
        if not stripped or stripped.startswith("#"):
            if capturing:
                out.append(line)
            continue
        indent = len(line) - len(stripped)
        if indent == 0:
            if capturing:
                break
            in_jobs = stripped == "jobs:"
            job_indent = None
            continue
        if not in_jobs:
            continue
        if job_indent is None:
            job_indent = indent
        if indent == job_indent:
            if capturing:
                break
            if re.match(rf"^{re.escape(job_name)}:\s*$", stripped):
                capturing = True
                out.append(line)
        elif capturing:
            out.append(line)
    if not out:
        raise AssertionError(f"job {job_name!r} not found")
    return "\n".join(out)


def step_run_block(job_text, step_name):
    """Return the dedented `run:` block of the named step inside `job_text`."""
    lines = job_text.splitlines()
    step_indent = None
    in_step = False
    run_indent = None
    body = []
    for line in lines:
        stripped = line.lstrip()
        indent = len(line) - len(stripped)
        if run_indent is not None:
            if not stripped:
                body.append("")
                continue
            if indent > run_indent:
                body.append(line[run_indent + 2 :] if len(line) >= run_indent + 2 else stripped)
                continue
            break
        if in_step:
            if stripped and not stripped.startswith("#") and indent <= step_indent:
                break
            if re.match(r"^run:\s*\|", stripped):
                run_indent = indent
                continue
        else:
            m = re.match(rf"^(\s*)-\s+name:\s+{re.escape(step_name)}\s*$", line)
            if m:
                step_indent = len(m.group(1))
                in_step = True
    if not body:
        raise AssertionError(f"run block for step {step_name!r} not found")
    return "\n".join(body)


class WorkflowRegressionTests(unittest.TestCase):
    def test_pins_coverage_skips_pins_only_head_on_schedule(self):
        job = job_block(PINS_YML.read_text(encoding="utf-8"), "coverage")
        run = step_run_block(job, "measure coverage")
        guard_lines = [line for line in run.splitlines() if re.match(r"^\s*if\b.*\$EVENT\b", line)]
        self.assertEqual(len(guard_lines), 1, f"expected one $EVENT guard line, got {guard_lines!r}")
        guard = guard_lines[0]
        self.assertRegex(guard, r"\bpush\b", f"guard must check push: {guard!r}")
        self.assertRegex(guard, r"\bschedule\b", f"guard must check schedule: {guard!r}")
        self.assertNotIn("workflow_dispatch", guard)

    def test_pages_job_skips_a_cancelled_run(self):
        job = job_block(PAGES_YML.read_text(encoding="utf-8"), "pages")
        lines = job.splitlines()
        job_indent = len(lines[0]) - len(lines[0].lstrip())
        conds = [
            line.strip()
            for line in lines
            if len(line) - len(line.lstrip()) == job_indent + 2 and line.strip().startswith("if:")
        ]
        self.assertEqual(len(conds), 1, f"expected one job-level if:, got {conds!r}")
        cond = conds[0]
        self.assertIn("!cancelled()", cond, f"pages must not deploy after a cancel: {cond!r}")
        self.assertIn("needs.measure.result == 'success'", cond, f"pages must still need measure: {cond!r}")

    def test_pages_coverage_runs_ever_with_the_ever_cache(self):
        job = job_block(PAGES_YML.read_text(encoding="utf-8"), "coverage")
        self.assertRegex(
            job,
            r"restore-keys:\s*(?:\|\s*\n\s*)?coverage-ever-",
            "pages coverage job must restore the coverage-ever- cache",
        )
        self.assertNotIn("cache/save", job, "pages coverage job must not save the ever cache")
        run = step_run_block(job, "measure coverage")
        measure_match = re.search(r"coverage\.py\s+measure\b", run)
        row_match = re.search(r"coverage\.py\s+row\b", run)
        ever_matches = list(re.finditer(r"coverage\.py\s+ever\b", run))
        self.assertIsNotNone(measure_match, "pages coverage step must run coverage.py measure")
        self.assertIsNotNone(row_match, "pages coverage step must run coverage.py row")
        self.assertTrue(ever_matches, "pages coverage step must run coverage.py ever")
        for m in ever_matches:
            self.assertGreater(m.start(), measure_match.start(), "ever must run after measure")
            self.assertLess(m.start(), row_match.start(), "ever must run before row")


if __name__ == "__main__":
    unittest.main()
