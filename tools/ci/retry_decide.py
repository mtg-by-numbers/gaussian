#!/usr/bin/env python3
"""Whether to re-run a finished gate run's failed jobs (.github/workflows/retry.yml): once, and
only when no failed job gave a failure verdict of its own.

    python3 tools/ci/retry_decide.py CONCLUSION ATTEMPT EVENT LOG_FILE [--superseded]

Prints one line, `rerun: <reason>` or `skip: <reason>`; the exit status is 0 either way.
Every gate job ends `gate: PASS`, `gate: FAIL <step>`, `gate: SKIP <reason>` or
`gate: TIMEOUT <what>` (tools/gate.sh); LOG_FILE is the failed jobs' log, many jobs' lines in one.
A failed run whose logs hold no `gate: FAIL` was killed, lost a runner or ran out of time (a job
with no verdict, or a TIMEOUT): it is re-run once, merge-queue and batch runs too (their status
stays pending meanwhile, tools/ci/verdict.py). A `gate: FAIL` anywhere is never re-run, nor is a
second attempt, nor a run a newer push to the branch cancelled (--superseded: re-running it would
cancel the newer run in turn), nor a merge group the queue cancelled or no longer
holds (--superseded: its gh-readonly-queue branch is gone). The classification of a verdict is verdict.kind, shared with the
verdict job.
"""
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from verdict import kind  # noqa: E402

VERDICT = re.compile(r"\bgate: (PASS|FAIL \S+.*?|SKIP \S.*?|TIMEOUT \S.*?)\s*$", re.M)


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
    if len(argv) not in (4, 5) or argv[4:] not in ([], ["--superseded"]):
        print(__doc__.split("\n\n")[1].strip(), file=sys.stderr)
        return 2
    conclusion, attempt, event, path = argv[:4]
    with open(path, encoding="utf-8", errors="replace") as f:
        log = f.read()
    print("%s: %s" % decide(conclusion, attempt, event, log, superseded=len(argv) == 5))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
