#!/usr/bin/env python3
"""One commit status from every job of a gate run (the `verdict` job of .github/workflows/gate.yml).

    NEEDS_JSON=... GITHUB_RUN_ATTEMPT=1 MODE=pr|full QUEUE_ENGINE=... SHA=... \\
    GITHUB_REPOSITORY=o/r RUN_URL=... python3 tools/ci/verdict.py [--post]

`needs` is the workflow's toJSON(needs): job id -> {"result", "outputs"}. `static` and `lint` set
the output `verdict`; `test` and `bench` are matrices whose shard I sets `vI` (I = 1..8), and the
`plan` job's outputs `test` and `bench` list the shards, so a shard that left no verdict is seen.
tools/gate.sh writes the verdict text: `PASS`, `FAIL <step>`, `SKIP <reason>` or `TIMEOUT <what>`.

Decision, in this order:
  a FAIL verdict                                   failure  `FAIL <job>: <step>` (first; the rest counted)
  a TIMEOUT verdict, or no verdict with the job    attempt 1: pending, re-run that job once;
    failed or cancelled (killed, runner lost)      attempt 2 or more: failure `TIMEOUT <job> twice`
  a skipped job with no SKIP verdict of its own,   failure  `not run: <job>` (a skipped job is never green)
    or a required group absent (`bench` in full mode)
  otherwise                                        success  `PASS <n> jobs` and any SKIP reasons

--post writes the commit statuses with `gh api` (EVENT is the workflow's event name): in pr mode `pr`,
and also `gate` unless QUEUE_ENGINE is `batch` (under the batch queue only a batch commit carries
`gate`); in full mode on a pull_request event (a queue batch branch) both `gate` and `pr`; in full
mode on a merge_group event `gate` only; on a schedule or workflow_dispatch event (full mode on main)
none: the run's own conclusion is the result, and main's commit carries no status a pull request reads.
Exit status 0 on success and pending, 1 on failure. Standard library only.
"""
import json
import os
import subprocess
import sys

GROUPS = ("static", "lint", "test", "bench")
MATRIX = ("test", "bench")
MAX_SHARDS = 8
MAIN_EVENTS = ("schedule", "workflow_dispatch")  # full mode on main: no status, the run is the result


def kind(verdict):
    """pass | skip | fail | timeout | none, for a verdict text (also a `gate: ...` log line's tail)."""
    v = (verdict or "").strip()
    if v == "PASS":
        return "pass"
    for word in ("SKIP", "FAIL", "TIMEOUT"):
        if v == word or v.startswith(word + " "):
            return word.lower()
    return "none"


def required(mode):
    return GROUPS if mode == "full" else GROUPS[:3]


def shard_count(needs, group):
    """How many shards `group` ran: the plan's list, else the highest vI present."""
    try:
        return len(json.loads(needs["plan"]["outputs"][group]))
    except (KeyError, TypeError, ValueError):
        pass
    outs = (needs.get(group) or {}).get("outputs") or {}
    return max([i for i in range(1, MAX_SHARDS + 1) if outs.get("v%d" % i)] or [1])


def job_verdicts(needs, group):
    """[(label, verdict text or None)] of a group's jobs."""
    outs = (needs.get(group) or {}).get("outputs") or {}
    if group in MATRIX:
        n = shard_count(needs, group)
        return [("%s %d/%d" % (group, i, n) if n > 1 else group, outs.get("v%d" % i) or None) for i in range(1, n + 1)]
    return [(group, outs.get("verdict") or None)]


def decide(needs, attempt, mode=None):
    """(state, description, rerun) for a run's `needs`; state is success, failure or pending."""
    attempt = int(attempt)
    mode = mode or ((needs.get("plan") or {}).get("outputs") or {}).get("mode") or "pr"
    fails, timeouts, notrun, skips, count = [], [], [], [], 0
    for group in GROUPS:
        job = needs.get(group)
        if job is None or job.get("result") == "skipped":
            if group in required(mode):
                notrun.append(group)
            continue
        result = job.get("result")
        for label, v in job_verdicts(needs, group):
            k = kind(v)
            count += 1
            if k == "fail":
                fails.append((label, v[len("FAIL"):].strip()))
            elif k == "timeout":
                timeouts.append((label, v[len("TIMEOUT"):].strip()))
            elif k == "none":
                if result in ("failure", "cancelled"):
                    timeouts.append((label, "no verdict (killed or runner lost)"))
                else:
                    notrun.append(label)
            elif k == "skip":
                skips.append("%s: %s" % (label, v[len("SKIP"):].strip()))
    if fails:
        label, step = fails[0]
        more = " (+%d more)" % (len(fails) - 1) if len(fails) > 1 else ""
        return "failure", "FAIL %s: %s%s" % (label, step, more), False
    if timeouts:
        label, what = timeouts[0]
        if attempt <= 1:
            return "pending", "re-running %s once: %s" % (label, what), True
        return "failure", "TIMEOUT %s twice" % label, False
    if notrun:
        return "failure", "not run: %s" % ", ".join(notrun), False
    text = "PASS %d jobs" % count
    if skips:
        text += "; SKIP " + "; ".join(skips)
    return "success", text, False


def post(contexts, state, description, sha, repo, url):
    ok = True
    for ctx in contexts:
        cmd = ["gh", "api", "repos/%s/statuses/%s" % (repo, sha), "-f", "state=" + state, "-f", "context=" + ctx,
               "-f", "description=" + description[:140], "-f", "target_url=" + url]
        p = subprocess.run(cmd, capture_output=True, text=True)
        if p.returncode != 0:
            print("verdict: could not post %s: %s" % (ctx, p.stderr.strip()[-200:]), file=sys.stderr)
            ok = False
    return ok


def contexts(mode, engine, event=""):
    """The status contexts to post. A queue batch branch (full mode on a pull_request event) carries
    both: the queue app also requires the pull request status on the batch commit. A scheduled or hand
    run on main posts none."""
    if event in MAIN_EVENTS:
        return []
    if mode == "full":
        return ["gate"] if event == "merge_group" else ["gate", "pr"]
    return ["pr"] if engine == "batch" else ["pr", "gate"]


def main(argv):
    env = os.environ
    needs = json.loads(env.get("NEEDS_JSON") or "{}")
    mode = env.get("MODE", "pr")
    state, desc, rerun = decide(needs, env.get("GITHUB_RUN_ATTEMPT", "1"), mode)
    print("verdict: %s: %s%s" % (state, desc, " (re-run)" if rerun else ""))
    if "--post" in argv:
        if not post(contexts(mode, env.get("QUEUE_ENGINE", ""), env.get("EVENT", "")), state, desc, env.get("SHA", ""),
                    env.get("GITHUB_REPOSITORY", ""), env.get("RUN_URL", "")):
            return 1
    return 1 if state == "failure" else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
