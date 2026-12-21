#!/usr/bin/env python3
"""Every workflow file must load as YAML, and every job must be capped at 10 minutes.

A workflow that does not parse fails on GitHub with no job and no log, and no
other gate step reads these files. With PyYAML present the files are parsed;
without it, a plain one-line value holding ": " is rejected, which is the
mistake that broke the report job once (a `run:` line with a colon in it).

Owner rule (11-30): no single test execution runs more than 10 minutes (one exception, EXCEPTIONS: the pins bench and drift jobs, 30; D-BENCH-DAILY-1221). So every
job of every workflow has `timeout-minutes`, a literal integer from 1 to 10. A job
that needs longer is split into jobs; a cap is never raised. Without PyYAML a small
indentation-based reader finds each job under the top-level `jobs:` key.

  python3 tools/static/workflows.py [FILE...]    # default: .github/workflows/*.yml
"""
import glob
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
PLAIN = re.compile(r"^\s*(?:- )?[A-Za-z_][\w-]*:\s+(?![|>'\"\[{&*!])(.*)$")
MAX_CAP = 10
# The one named exception to the 10-minute rule (owner 12-21, D-BENCH-DAILY-1221): the pins bench runs once a day,
# off the pull request path, and a failure stops the pipeline, so its build job and its shard jobs may run 30
# minutes. (workflow file, job) -> cap. Nothing else is raised.
EXCEPTIONS = {("pins.yml", "bench-build"): 30, ("pins.yml", "bench"): 30, ("pins.yml", "drift"): 30}  # the daily drift shards (#4348)
KEY = re.compile(r"^(\s*)([A-Za-z_][\w-]*):(?:\s+(.*?))?\s*$")
WHY = "every job is capped at 10 (split the job, never raise the cap)"


def cap_problem(path, job, value):
    """The problem with one job's cap (None when it is a literal 1..10, or 1..30 for a job in EXCEPTIONS)."""
    top = EXCEPTIONS.get((os.path.basename(path), job), MAX_CAP)
    if isinstance(value, str) and re.fullmatch(r"\d+", value.strip()):
        value = int(value)
    if isinstance(value, int) and not isinstance(value, bool) and 1 <= value <= top:
        return None
    what = "missing" if value is None else str(value)
    return f"{path}: job {job}: timeout-minutes is {what}; {WHY if top == MAX_CAP else f'this job is capped at {top} (D-BENCH-DAILY-1221)'}"


def caps_from_text(text):
    """(job name, raw cap or None) for each job under the top-level `jobs:` key, by indentation."""
    jobs, job_indent, key_indent, cur = [], None, None, None
    in_jobs = False
    for raw in text.splitlines():
        line = raw.split(" #")[0].rstrip() if not raw.lstrip().startswith("#") else ""
        if not line.strip():
            continue
        indent = len(line) - len(line.lstrip())
        m = KEY.match(line)
        if indent == 0:
            in_jobs = bool(m and m.group(2) == "jobs" and not m.group(3))
            job_indent = key_indent = cur = None
            continue
        if not in_jobs or not m:
            continue
        if job_indent is None:
            job_indent = indent
        if indent == job_indent:
            cur = [m.group(2), None]
            jobs.append(cur)
            key_indent = None
        elif cur is not None:
            if key_indent is None:
                key_indent = indent
            if indent == key_indent and m.group(2) == "timeout-minutes":
                cur[1] = (m.group(3) or "").strip().strip("'\"") if m.group(3) else ""
    return [(n, c) for n, c in jobs]


def cap_problems_text(path, text):
    """Cap problems from the plain-text reader."""
    out = []
    for name, cap in caps_from_text(text):
        p = cap_problem(path, name, cap if cap != "" else "(empty)")
        if p:
            out.append(p)
    return out


def cap_problems_doc(path, doc):
    """Cap problems from a parsed document."""
    jobs = doc.get("jobs") if isinstance(doc, dict) else None
    out = []
    for name, job in (jobs or {}).items():
        cap = job.get("timeout-minutes") if isinstance(job, dict) else None
        p = cap_problem(path, name, cap)
        if p:
            out.append(p)
    return out


def problems(path):
    """Problems in one workflow file, as strings."""
    try:
        import yaml
    except ImportError:
        yaml = None
    if yaml is not None:
        try:
            with open(path, encoding="utf-8") as fh:
                doc = yaml.safe_load(fh)
        except yaml.YAMLError as err:
            return [f"{path}: {str(err).splitlines()[0]}"]
        return cap_problems_doc(path, doc)
    out = []
    with open(path, encoding="utf-8") as fh:
        text = fh.read()
    for n, line in enumerate(text.splitlines(), 1):
        m = PLAIN.match(line)
        if m and ": " in m.group(1).split(" #")[0]:
            out.append(f"{path}:{n}: a plain value holds ': '; use a block (run: |) or quotes")
    return out + cap_problems_text(path, text)


def main(argv=None):
    """Checks the given workflows (default: all); exit 1 on a problem."""
    paths = (argv if argv is not None else sys.argv[1:]) or sorted(
        glob.glob(os.path.join(ROOT, ".github", "workflows", "*.yml")))
    found = []
    for path in paths:
        found += problems(path)
    for p in found:
        print(p)
    print(f"workflows: {len(found)} problems")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
