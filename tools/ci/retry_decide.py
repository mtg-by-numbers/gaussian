#!/usr/bin/env python3
"""Whether to re-run a finished gate run's failed jobs (.github/workflows/retry.yml): once, and
only when no failed job gave a failure verdict of its own.

    python3 tools/ci/retry_decide.py CONCLUSION ATTEMPT EVENT LOG_FILE [--superseded] [--runs RUNS_FILE RUN_ID]

Prints one line, `rerun: <reason>` or `skip: <reason>`; the exit status is 0 either way.
Every gate job ends `gate: PASS`, `gate: FAIL <step>`, `gate: SKIP <reason>` or
`gate: TIMEOUT <what>` (tools/gate.sh); LOG_FILE is the failed jobs' log, many jobs' lines in one.
A failed run whose logs hold no `gate: FAIL` was killed, lost a runner or ran out of time (a job
with no verdict, or a TIMEOUT): it is re-run once, merge-queue and batch runs too (their status
stays pending meanwhile, tools/ci/verdict.py). A `gate: FAIL` anywhere is never re-run, nor is a
second attempt, nor a run a newer push to the branch cancelled (--superseded: re-running it would
cancel the newer run in turn), nor a merge group the queue cancelled or no longer
holds (--superseded: its gh-readonly-queue branch is gone). RUNS_FILE is `gh run list --json
databaseId,headSha,createdAt,conclusion` of the branch: whether one of them replaced RUN_ID is
`replaced`. The classification of a verdict is verdict.kind, shared with the
verdict job.
"""
import json
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from verdict import kind  # noqa: E402

VERDICT = re.compile(r"\bgate: (PASS|FAIL \S+.*?|SKIP \S.*?|TIMEOUT \S.*?)\s*$", re.M)


def replaced(runs, run_id):
    """Whether a run of `runs` took the place of `run_id`: a later one, but not a cancelled one of
    the same head commit. Two events of one second start two
    runs of one head, and one of them is cancelled at once: neither replaces the other (#7942)."""
    mine = next((r for r in runs if str(r["databaseId"]) == str(run_id)), None)
    if mine is None:
        # Older than every run of the list.
        return bool(runs)
    at = (mine["createdAt"], mine["databaseId"])
    for r in runs:
        gone = r["headSha"] == mine["headSha"] and r["conclusion"] == "cancelled"
        if r is not mine and not gone and (r["createdAt"], r["databaseId"]) > at:
            return True
    return False


def decide(conclusion, attempt, event, log, superseded=False):
    """("rerun" or "skip", reason)."""
    if conclusion not in ("failure", "cancelled"):
        return "skip", f"conclusion {conclusion}"
    if attempt != "1":
        return "skip", f"attempt {attempt}: a run is retried once"
    if superseded:
        return "skip", "a newer gate run on this branch replaced it"
    if event == "merge_group" and conclusion == "cancelled":
        # The queue cancels a group it discarded (a PR ahead failed or left); re-running it tests a
        # group nothing will merge (12-01: 24 of 100 group runs re-ran, 1 went green).
        return "skip", "the merge queue discarded this group"
    verdicts = VERDICT.findall(log)
    failed = [v for v in verdicts if kind(v) == "fail"]
    if failed:
        return "skip", f"gate: {failed[0]}"
    timed = [v for v in verdicts if kind(v) == "timeout"]
    if timed:
        return "rerun", f"gate: {timed[0]}"
    return "rerun", "no gate verdict: killed, runner lost or out of time"


def main(argv):
    rest = argv[4:]
    superseded = rest[:1] == ["--superseded"]
    rest = rest[superseded:]
    if len(argv) < 4 or not (rest == [] or (len(rest) == 3 and rest[0] == "--runs")):
        print(__doc__.split("\n\n")[1].strip(), file=sys.stderr)
        return 2
    conclusion, attempt, event, path = argv[:4]
    with open(path, encoding="utf-8", errors="replace") as f:
        log = f.read()
    if rest:
        with open(rest[1], encoding="utf-8") as f:
            superseded = superseded or replaced(json.load(f), rest[2])
    print("%s: %s" % decide(conclusion, attempt, event, log, superseded=superseded))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
