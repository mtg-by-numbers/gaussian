#!/usr/bin/env python3
"""Whether a full run of the gate on main already passed this exact commit, so that a scheduled run of it
can be skipped (.github/workflows/gate.yml, the plan job; docs/hld/23-merge-queue.md).

    SHA=... REPO=owner/name RUN_ID=... python3 tools/ci/passed.py

Writes `skip=1` to GITHUB_OUTPUT when the newest earlier full run that ran any group was a complete
success: its conclusion is success, every job of it succeeded, and static, lint, test and verdict are all
among them. A red, cancelled, timed-out or partial run never skips anything, a run that ran no group
(skipped by this check, or replaced while pending) says nothing either way, and a lookup that fails
writes `skip=0`: the run goes ahead. A hand run (workflow_dispatch) never asks.
"""
import json
import os
import subprocess
import sys

NOT_GROUPS = ("plan",)


def gh(path):
    return json.loads(subprocess.run(["gh", "api", path], check=True, capture_output=True,
                                     text=True, timeout=60).stdout)


def complete(run, jobs):
    """True when `run` ran every group and all of it succeeded."""
    names = [j["name"].split(" ")[0] for j in jobs]
    return (run["conclusion"] == "success"
            and all(j["conclusion"] == "success" for j in jobs)
            and {"static", "lint", "test", "verdict"} <= set(names))


def passed(repo, sha, run_id, api=gh):
    """The URL of the full run that already passed `sha`, or None."""
    base = "repos/%s/actions" % repo
    doc = api("%s/workflows/gate.yml/runs?head_sha=%s&branch=main&per_page=100" % (base, sha))
    for run in sorted(doc["workflow_runs"], key=lambda r: r["id"], reverse=True):
        if (str(run["id"]) == str(run_id) or run["status"] != "completed" or run["head_sha"] != sha
                or run["event"] not in ("schedule", "workflow_dispatch")):
            continue
        listed = api("%s/runs/%s/jobs?per_page=100" % (base, run["id"]))
        jobs = listed["jobs"]
        if listed["total_count"] > len(jobs):
            return None
        if all(j["name"] in NOT_GROUPS or j["conclusion"] == "skipped" for j in jobs):
            continue
        return run["html_url"] if complete(run, jobs) else None
    return None


def main(env=os.environ, api=gh):
    sha = env.get("SHA", "")
    try:
        url = passed(env["REPO"], sha, env.get("RUN_ID", ""), api)
    except Exception as err:  # any failed lookup: the run goes ahead
        print("gate: the lookup of earlier runs failed (%s): this run goes ahead" % err)
        url = None
    if url:
        text = "SKIPPED: %s already passed a full run: %s (a hand run, `gh workflow run gate --ref main`, runs it again)" % (sha, url)
        print("::notice title=gate skipped::" + text)
        if env.get("GITHUB_STEP_SUMMARY"):
            with open(env["GITHUB_STEP_SUMMARY"], "a") as fh:
                fh.write("gate: " + text + "\n")
    else:
        print("gate: no complete success of %s found: this run goes ahead" % (sha or "this commit"))
    if env.get("GITHUB_OUTPUT"):
        with open(env["GITHUB_OUTPUT"], "a") as fh:
            fh.write("skip=%d\n" % bool(url))
    return 0


if __name__ == "__main__":
    sys.exit(main())
