#!/usr/bin/env python3
"""Auto-rebase clean pull requests; label the conflicting and the ejected ones (.github/workflows/autorebase.yml).

  python3 tools/ci/autorebase.py push             # after a push to main: rebase every open `auto-rebase` PR that is behind
  python3 tools/ci/autorebase.py dequeue PR       # the merge queue removed PR: label it and say which job failed

push, per pull request labelled `auto-rebase` (same-repository branches only):
  - not behind main: nothing to do.
  - `git rebase origin/main` is clean: `git push --force-with-lease` the branch, drop `needs-rebase`.
  - it conflicts only in the derived pins (tools/ci/pins.py: the census floors, the bench baseline and
    the pages generated from it): main's side wins, and the rebase goes on. In a rebase `--ours` is the
    branch being rebased onto (main) and `--theirs` is the pull request's own commit, so `--ours` is main.
  - any other conflict: `git rebase --abort`, label `needs-rebase`, and one comment naming the files
    (found again by its marker, so a later push to main never posts a second).
dequeue: label `queue-ejected` and one comment (per failed run) naming the latest failed merge_group
run's failing jobs.

Only git and gh are called, through one runner, so the test (test_autorebase.py) swaps in a fake.
Environment: REPO (owner/name), GH_TOKEN. No third-party packages.
"""
import json
import os
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from pins import ours  # noqa: E402

LABEL = "auto-rebase"
CONFLICT = "needs-rebase"
EJECTED = "queue-ejected"
M_CONFLICT = "<!-- autorebase:needs-rebase -->"
M_EJECTED = "<!-- autorebase:queue-ejected:{run} -->"
GATE = "gate.yml"
MAX_STEPS = 200  # commits a rebase may stop on for pins before giving up


class Runner:
    """Runs git and gh. rc, stdout; never raises on a non-zero exit."""

    def __init__(self, repo):
        self.repo = repo

    def run(self, argv):
        p = subprocess.run(argv, capture_output=True, text=True, env={**os.environ, "GIT_EDITOR": "true"})
        return p.returncode, p.stdout

    def git(self, *a):
        return self.run(["git", "-c", "core.hooksPath=/dev/null", *a])

    def gh(self, *a):
        return self.run(["gh", *a])


def gh_json(r, *a):
    rc, out = r.gh(*a)
    return json.loads(out) if rc == 0 and out.strip() else None


def comments(r, pr):
    data = gh_json(r, "pr", "view", str(pr), "-R", r.repo, "--json", "comments")
    return [c.get("body", "") for c in (data or {}).get("comments", [])]


def comment_once(r, pr, marker, body):
    """Posts body (carrying marker) unless a comment with the marker exists. True when posted."""
    if any(marker in c for c in comments(r, pr)):
        return False
    r.gh("pr", "comment", str(pr), "-R", r.repo, "--body", f"{marker}\n{body}")
    return True


def label(r, pr, add=(), remove=()):
    for name in add:
        r.gh("pr", "edit", str(pr), "-R", r.repo, "--add-label", name)
    for name in remove:
        r.gh("pr", "edit", str(pr), "-R", r.repo, "--remove-label", name)


def conflicted(r):
    rc, out = r.git("diff", "--name-only", "--diff-filter=U")
    return sorted(p for p in out.split("\n") if p)


def resolve_pins(r):
    """Resolves the stopped rebase when every conflicted path is a derived pin, taking main's side.
    Returns None when resolved and continued to the end, or the non-pin conflicted paths ([] never)."""
    for _ in range(MAX_STEPS):
        files = conflicted(r)
        if not files:
            return None
        strays = [f for f in files if not ours(f)]
        if strays:
            return strays
        for f in files:
            # --ours is main here. A pin main deleted has no such side: the deletion wins.
            if r.git("checkout", "--ours", "--", f)[0] != 0:
                r.git("rm", "-q", "--", f)
            else:
                r.git("add", "--", f)
        rc, _ = r.git("rebase", "--continue")
        if rc == 0:
            return None
    return ["(rebase kept stopping after %d commits)" % MAX_STEPS]


def rebase_one(r, pr):
    """Rebases one pull request. Returns "current", "pushed", "conflict" or "skipped"."""
    n, branch = pr["number"], pr["headRefName"]
    if pr.get("isCrossRepository") or branch.startswith("mergify/"):
        return "skipped"
    r.git("fetch", "-q", "origin", f"+refs/heads/{branch}:refs/remotes/origin/{branch}")
    if r.git("merge-base", "--is-ancestor", "origin/main", f"origin/{branch}")[0] == 0:
        return "current"
    rc, tip = r.git("rev-parse", f"origin/{branch}")
    tip = tip.strip()
    r.git("switch", "-q", "--detach", f"origin/{branch}")
    rc, _ = r.git("rebase", "--empty=drop", "origin/main")
    files = []
    if rc != 0:
        files = conflicted(r)
        strays = resolve_pins(r)
        if strays is not None:
            r.git("rebase", "--abort")
            names = sorted(set(f for f in files if not ours(f)) | set(strays))
            listing = "\n".join(f"- `{f}`" for f in names)
            label(r, n, add=[CONFLICT])
            comment_once(r, n, M_CONFLICT,
                         "Rebasing onto main conflicts in:\n\n" + listing +
                         "\n\nThe branch is untouched. Rebase by hand; this label is removed when a later push to main rebases it cleanly.")
            return "conflict"
    rc, _ = r.git("push", "-q", f"--force-with-lease=refs/heads/{branch}:{tip}", "origin", f"HEAD:refs/heads/{branch}")
    if rc != 0:
        return "skipped"  # the branch moved under us; the next push to main tries again
    if CONFLICT in [l["name"] for l in pr.get("labels", [])]:
        label(r, n, remove=[CONFLICT])
    return "pushed"


def push(r):
    prs = gh_json(r, "pr", "list", "-R", r.repo, "--state", "open", "--label", LABEL, "--limit", "100",
                  "--json", "number,headRefName,isCrossRepository,labels") or []
    r.git("fetch", "-q", "origin", "main")
    tally = {}
    for pr in sorted(prs, key=lambda p: p["number"]):
        result = rebase_one(r, pr)
        tally[result] = tally.get(result, 0) + 1
        print(f"autorebase: #{pr['number']} {pr['headRefName']}: {result}")
    print("autorebase: " + (", ".join(f"{k} {v}" for k, v in sorted(tally.items())) or "no pull request is labelled " + LABEL))
    return 0


def dequeue(r, pr):
    runs = gh_json(r, "run", "list", "-R", r.repo, "--workflow", GATE, "--event", "merge_group",
                   "--status", "failure", "--limit", "1", "--json", "databaseId,url") or []
    label(r, pr, add=[EJECTED])
    if not runs:
        comment_once(r, pr, M_EJECTED.format(run="none"),
                     "The merge queue removed this pull request. No failed merge-group run was found; look at the queue's own status.")
        print(f"autorebase: #{pr} labelled {EJECTED}; no failed merge_group run")
        return 0
    run = runs[0]
    view = gh_json(r, "run", "view", str(run["databaseId"]), "-R", r.repo, "--json", "jobs") or {}
    failed = [j["name"] for j in view.get("jobs", []) if j.get("conclusion") == "failure"]
    what = "\n".join(f"- `{n}`" for n in failed) or "- (no failed job is listed; open the run)"
    comment_once(r, pr, M_EJECTED.format(run=run["databaseId"]),
                 f"The merge queue removed this pull request. The latest failed merge-group run is {run['url']}; failing jobs:\n\n{what}\n\n"
                 "The group may have failed for another pull request in it: check the job's log before changing this branch.")
    print(f"autorebase: #{pr} labelled {EJECTED}; run {run['databaseId']}: {', '.join(failed) or 'no failed job'}")
    return 0


def main(argv=None):
    a = argv if argv is not None else sys.argv[1:]
    repo = os.environ.get("REPO", "")
    if not repo or not a or (a[0] == "dequeue" and len(a) != 2) or a[0] not in ("push", "dequeue"):
        print(__doc__)
        return 2
    r = Runner(repo)
    return push(r) if a[0] == "push" else dequeue(r, int(a[1]))


if __name__ == "__main__":
    sys.exit(main())
