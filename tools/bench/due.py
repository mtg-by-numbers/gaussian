#!/usr/bin/env python3
"""Is the pins workflow's bench re-measurement due? Prints 1 or 0 and why.

It is due on a manual run, and never on a push or schedule run while PUSH_BENCH is False: opsd dispatches
the pins workflow once a day at 07:00 UTC (gaussian-ops D-BENCH-DAILY-1221; three times a day under D-BENCH-3X-1221
before it), so the baseline is re-measured and re-pinned once a day, not after every merge. With PUSH_BENCH True (the rule before 12-21),
a push or schedule run is due when the published baseline is stale,
its commit at least MIN_AGE_HOURS older than HEAD (both git commit times, never the wall clock, so a
delayed or dropped schedule run changes nothing), and the census floors changed, or the diff from the
baseline's commit to HEAD touches a path the bench builds (tools/bench/paths.py), or cannot be read.
A baseline whose age cannot be read counts as stale. A push or schedule run is never due while the
bot's pull request (head branch bot/pins) that rewrites the baseline is open, nor when `gh` cannot
say: that re-measure is already pending, and measuring again would loop on the report pool. The bench runs on the report pool
(GX_REPORT_RUNS_ON), and the workflow runs one push run at a time, so merges never stack measurements.

  python3 tools/bench/due.py --event EVENT [--census-changed] [--baseline FILE] [--repo OWNER/NAME]
"""
import argparse
import json
import os
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import paths  # noqa: E402

BASELINE = os.path.join(paths.ROOT, "docs", "hld", "spec", "bench-baseline.json")
MIN_AGE_HOURS = 4
# D-BENCH-3X-1221, then D-BENCH-DAILY-1221 (owner 12-21, "go once a day, 30 min limit"): a push or schedule run
# never measures; True restores the age and path rule below.
PUSH_BENCH = False
PINS_BRANCH = "bot/pins"
BASELINE_PATH = "docs/hld/spec/bench-baseline.json"


def pending(repo, run=subprocess.run):
    """Why a re-measure is already pending, or "" when none is: the bot's open pull request rewrites
    the baseline, or `gh` cannot say (its error, so the pins log shows why the bench did not run)."""
    cmd = ["gh", "pr", "list", "-R", repo, "--head", PINS_BRANCH, "--state", "open", "--json", "files"]
    try:
        p = run(cmd, capture_output=True, text=True)
        if p.returncode != 0:
            err = " ".join((getattr(p, "stderr", "") or "").split())[:200]
            return f"gh cannot say (exit {p.returncode}: {err or 'no message'})"
        prs = json.loads(p.stdout or "[]")
        hit = any(f.get("path") == BASELINE_PATH for pr in prs for f in pr.get("files", []))
        return f"open {PINS_BRANCH} pull request rewrites the baseline" if hit else ""
    except (OSError, ValueError, AttributeError) as e:
        return f"gh cannot say ({type(e).__name__}: {e})"


def due(event, census_changed, files, prefs, age_hours=None, is_pending=False, push_bench=None):
    """(due, why). `files` is the changed files since the baseline's commit, None when unknown;
    `age_hours` is HEAD's commit time minus the baseline commit's, None when unknown (stale).
    `push_bench` overrides PUSH_BENCH (tests)."""
    push_bench = PUSH_BENCH if push_bench is None else push_bench
    if event == "workflow_dispatch":
        return True, "a manual run"
    if not push_bench:
        return False, (f"a {event or 'non-manual'} run never measures: the bench runs once a day at 07:00 UTC on "
                       "opsd's dispatch (D-BENCH-DAILY-1221)")
    if is_pending:
        why = is_pending if isinstance(is_pending, str) else f"open {PINS_BRANCH} pull request, or gh cannot say"
        return False, f"a re-measure is already pending ({why})"
    if age_hours is not None and age_hours < MIN_AGE_HOURS:
        return False, f"the baseline is {age_hours:.1f} h behind HEAD, under {MIN_AGE_HOURS} h"
    age = "of unknown age" if age_hours is None else f"{age_hours:.1f} h behind HEAD"
    if census_changed:
        return True, f"the census floors changed and the baseline is stale ({age})"
    if files is None:
        return True, f"the diff since the baseline cannot be read and the baseline is stale ({age})"
    hit = paths.touched(files, prefs)
    if hit:
        return True, f"{len(hit)} benchmarked paths changed, e.g. {hit[0]}; the baseline is stale ({age})"
    return False, f"no benchmarked path changed ({len(files)} files)"


def commit_time(ref, root=paths.ROOT):
    """Unix commit time of `ref`, or None when git cannot say."""
    p = subprocess.run(["git", "show", "-s", "--format=%ct", ref], cwd=root, capture_output=True, text=True)
    try:
        return int(p.stdout.strip()) if p.returncode == 0 else None
    except ValueError:
        return None


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--event", default="")
    ap.add_argument("--census-changed", action="store_true")
    ap.add_argument("--baseline", default=BASELINE)
    ap.add_argument("--repo", default=os.environ.get("REPO", ""))
    a = ap.parse_args(argv)
    files = prefs = age = None
    wait = a.event != "workflow_dispatch" and PUSH_BENCH and pending(a.repo)
    if a.event != "workflow_dispatch" and PUSH_BENCH and not wait:
        with open(a.baseline) as f:
            ref = json.load(f).get("commit")
        if ref:
            then, now = commit_time(ref), commit_time("HEAD")
            age = (now - then) / 3600 if then is not None and now is not None else None
        if age is None or age >= MIN_AGE_HOURS:
            files = paths.changed_files(ref) if ref else None
            try:
                prefs = paths.prefixes(paths.load_meta()) if files is not None else None
            except (RuntimeError, OSError, ValueError):
                files = None  # the cargo graph cannot be read: measure
    ok, why = due(a.event, a.census_changed, files, prefs, age, wait)
    print(f"{int(ok)} {why}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
