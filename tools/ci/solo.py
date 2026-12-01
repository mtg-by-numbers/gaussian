#!/usr/bin/env python3
"""A change to the pipeline lands alone: it never shares a merge group with another pull request
(the `plan` job of .github/workflows/gate.yml, merge_group runs only).

    GITHUB_REPOSITORY=o/r GH_TOKEN=... BASE_REF=refs/heads/main HEAD_SHA=... RUN_URL=... \\
    [SOLO_WAIT=180] GITHUB_RUN_ATTEMPT=1 python3 tools/ci/solo.py

A pipeline change is a commit that touches `.github/**`, `tools/ci/**` or `tools/gate.sh`. A merge
group is every queued pull request up to its own, squashed one commit each, so the group is read
as the commits of HEAD_SHA that the base branch does not hold yet. The group is mixed when it has
more than one such commit and one of them is a pipeline change: the gate would test other pull
requests with a pipeline that has not landed, or land the pipeline on a result that covers them.

  not mixed    exit 0 at once: an ordinary group, or a pipeline pull request on its own.
  mixed        wait: the pull requests ahead merge, the base branch moves, and the group is read
               again every 20 seconds for up to SOLO_WAIT seconds (default 180, at most 210;
               0 never waits).
               A group behind a pipeline change waits for it the same way.
  still mixed  first attempt: `gate: TIMEOUT solo ...`, exit 1, and retry.yml re-runs the job once
               (the `gate` status stays pending). Later attempts: the `gate` status is posted as a
               failure, `gate: FAIL solo ...`, exit 1: the queue removes the entry and rebuilds
               the ones behind it. Queue the pipeline pull request again when the queue is short.

Nothing here cancels or starts a run. Only `gh api` is called, through one function a test swaps.
"""
import json
import os
import re
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from verdict import post  # noqa: E402

# A prefix ending in `/` is a directory. Kept free of tools outside tools/ci: the plan job checks out only that.
PIPELINE = (".github/", "tools/ci/", "tools/gate.sh")
PR_OF = re.compile(r"\(#(\d+)\)\s*$")
EVERY = 20
WAIT, MAX_WAIT = 180, 210  # seconds; the plan job is capped at 5 minutes and must still post its status


def is_pipeline(path):
    return any(path.startswith(p) if p.endswith("/") else path == p for p in PIPELINE)


def gh_api(path):
    """The JSON documents `gh api --paginate` prints for `path` (one per page), or None on an error."""
    try:
        p = subprocess.run(["gh", "api", "--paginate", path], capture_output=True, text=True, timeout=30)
    except subprocess.TimeoutExpired:
        print("solo: gh api %s: no answer in 30s" % path, file=sys.stderr)
        return None
    if p.returncode != 0:
        print("solo: gh api %s: %s" % (path, p.stderr.strip()[-200:]), file=sys.stderr)
        return None
    docs, at, dec = [], 0, json.JSONDecoder()
    text = p.stdout.strip()
    while at < len(text):
        doc, at = dec.raw_decode(text, at)
        docs.append(doc)
        while at < len(text) and text[at].isspace():
            at += 1
    return docs


class Group:
    """Reads a merge group; a commit's files are fetched once."""

    def __init__(self, repo, base, head, api=gh_api):
        self.repo, self.base, self.head, self.api = repo, base, head, api
        self.touches = {}

    def commits(self):
        """[(label, sha)] of the head's commits the base lacks, oldest first; None when unreadable."""
        pages = self.api("repos/%s/compare/%s...%s" % (self.repo, self.base, self.head))
        if not pages:
            return None
        out = []
        for c in [c for page in pages for c in page.get("commits", [])]:
            m = PR_OF.search(c["commit"]["message"].splitlines()[0])
            out.append(("#" + m.group(1) if m else c["sha"][:9], c["sha"]))
        return out

    def pipeline(self, sha):
        if sha not in self.touches:
            pages = self.api("repos/%s/commits/%s" % (self.repo, sha))
            if pages is None:
                return True  # unreadable: treat as a pipeline change, never as a safe one
            self.touches[sha] = any(is_pipeline(f["filename"]) for page in pages for f in page.get("files", []))
        return self.touches[sha]

    def mixed(self):
        """(pipeline labels, other labels) when the group is mixed, else None."""
        commits = self.commits()
        if commits is None:
            return ["an unreadable group"], []
        if len(commits) < 2:
            return None
        pipe = [label for label, sha in commits if self.pipeline(sha)]
        return (pipe, [label for label, _ in commits if label not in pipe]) if pipe else None


def decide(group, wait, attempt, sleep=time.sleep, clock=time.monotonic):
    """("ok" | "retry" | "fail", message); polls while the group is mixed, until `wait` seconds have
    passed on the clock (the reads count too: the job's own cap is never reached)."""
    end = clock() + wait
    while True:
        mixed = group.mixed()
        if mixed is None:
            return "ok", "the group holds no pipeline change beside another pull request"
        left = end - clock()
        if left <= 0:
            break
        sleep(min(EVERY, left))
    pipe, others = mixed
    what = "solo: pipeline change %s shares a merge group with %s" % (", ".join(pipe), ", ".join(others) or "another pipeline change")
    return ("retry" if attempt <= 1 and wait > 0 else "fail"), what


def main(env=None, api=gh_api, sleep=time.sleep, clock=time.monotonic):
    env = os.environ if env is None else env
    try:
        wait = max(0, min(MAX_WAIT, int(env.get("SOLO_WAIT") or WAIT)))  # "0" is a set value: no wait
    except ValueError:
        wait = WAIT
    base = (env.get("BASE_REF") or "main").removeprefix("refs/heads/")
    group = Group(env["GITHUB_REPOSITORY"], base, env["HEAD_SHA"], api)
    state, msg = decide(group, wait, int(env.get("GITHUB_RUN_ATTEMPT") or 1), sleep, clock)
    if state == "ok":
        print("solo: ok, " + msg)
        return 0
    if state == "retry":
        print("gate: TIMEOUT %s; waited %ds, the job is re-run once" % (msg, wait))
        return 1
    print("::error title=pipeline changes land alone::%s. A change to .github/**, tools/ci/** or tools/gate.sh "
          "must be the only pull request in its merge group: queue it again when the queue is short." % msg)
    post(["gate"], "failure", ("FAIL " + msg)[:140], env["HEAD_SHA"], env["GITHUB_REPOSITORY"], env.get("RUN_URL", ""))
    print("gate: FAIL " + msg)
    return 1


if __name__ == "__main__":
    sys.exit(main())
