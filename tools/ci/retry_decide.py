#!/usr/bin/env python3
"""Whether to re-run a finished gate run's failed jobs (.github/workflows/retry.yml): once, and
only when the gate gave no failure verdict of its own.

    python3 tools/ci/retry_decide.py CONCLUSION ATTEMPT EVENT LOG_FILE [--superseded]

Prints one line, `rerun: <reason>` or `skip: <reason>`; the exit status is 0 either way.
tools/gate.sh always ends `gate: PASS`, `gate: FAIL <step>` or `gate: TIMEOUT <steps or tests>`.
A failed run without a verdict was killed, lost its runner or ran out of time, and a TIMEOUT is
a test too slow for a loaded box: both are re-run once. `gate: FAIL` never is, nor a merge-queue
run (the queue re-forms its batches), nor a run a newer push to the branch cancelled
(--superseded: re-running it would cancel the newer run in turn).
"""
import re
import sys

VERDICT = re.compile(r"\bgate: (PASS|FAIL \S+|TIMEOUT \S.*?)\s*$", re.M)


def decide(conclusion, attempt, event, log, superseded=False):
    """("rerun" or "skip", reason)."""
    if conclusion not in ("failure", "cancelled"):
        return "skip", f"conclusion {conclusion}"
    if attempt != "1":
        return "skip", f"attempt {attempt}: a run is retried once"
    if event == "merge_group":
        return "skip", "merge_group: the queue re-forms its batches"
    if superseded:
        return "skip", "a newer gate run on this branch replaced it"
    verdicts = VERDICT.findall(log)
    if not verdicts:
        return "rerun", "no gate verdict: killed, runner lost or out of time"
    if verdicts[-1].startswith("TIMEOUT"):
        return "rerun", f"gate: {verdicts[-1]}"
    return "skip", f"gate: {verdicts[-1]}"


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
