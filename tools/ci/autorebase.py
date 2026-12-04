#!/usr/bin/env python3
"""Keep `auto-rebase` pull requests able to land: rebase only the ones main conflicts with, label the
stuck ones, and put an ejected one back in the merge queue (.github/workflows/autorebase.yml).

  python3 tools/ci/autorebase.py push             # after a push to main: every open `auto-rebase` PR
  python3 tools/ci/autorebase.py sync PR          # PR's branch moved, or the queue removed it: that PR alone
  python3 tools/ci/autorebase.py dequeue PR       # the merge queue removed PR: label it and say which job failed
  python3 tools/ci/autorebase.py event TITLE      # a relayed pull request event (autorebase-event.yml's run name)

push and sync, per pull request labelled `auto-rebase` (same-repository branches only):
  - in the merge queue: left alone. A push to a queued branch takes it out of the queue.
  - not behind main, or behind and merging cleanly: the branch is NOT pushed. The queue gates the merged
    result, so a clean branch needs no rebase, and a push restarts its checks: rebasing every branch on
    every push to main cancelled each run before it finished, and no pull request ever went green.
  - it conflicts only in the derived pins (tools/ci/pins.py: the census floors, the bench baseline and
    the pages generated from it): main's side wins, and the rebase goes on. In a rebase `--ours` is the
    branch being rebased onto (main) and `--theirs` is the pull request's own commit, so `--ours` is main.
    The rebased branch is pushed with `git push --force-with-lease`.
  - any other conflict: `git rebase --abort`, label `needs-rebase`, and one comment naming the files
    (found again by its marker, so a later push to main never posts a second).
  - a pull request that merges cleanly loses `needs-rebase`, and is re-armed (below).
re-arm: the queue clears auto-merge when it removes a pull request, so nothing puts it back. A pull
request that merges cleanly, is not a draft, is not queued and has no auto-merge gets auto-merge again
(or is queued at once when its checks are already green), and loses `queue-ejected`, when its last
removal was
  - for a conflict with main (`merge_conflict`, `invalid_merge_commit`): always, the conflict is gone;
  - for anything else (a failed gate, a person's dequeue): only once a person pushed to it afterwards.
    A pull request nobody fixed, or that a person holds out of the queue, stays out.
  - whatever the reason, a person who turned auto-merge off after the removal holds it out until
    they force-push it; a draft and a pull request labelled `needs-owner` are never re-armed.
A pull request the queue never removed is never armed here: a person queues it the first time.
dequeue: label `queue-ejected` and one comment naming why it left: the failing jobs of the pull
request's OWN merge-group run when that failed, else the queue's reason (a conflict with main, mostly).
A pull request that left the queue because it merged gets neither.
The latest failed run of the whole repository is never blamed: it is usually another pull request's.
hold: while the repository variable GX_QUEUE_HOLD is set (`tools/ci/queue.sh hold "why"`; the workflow
passes it in the environment), nothing is re-armed or queued, and dequeue labels and comments nothing:
the hold took the pull request out, and `queue.sh release` puts it back. Rebases go on as usual.

event: autorebase-event.yml runs on the pull request's `dequeued` and `synchronize` events and names its
run `autorebase-event <action> #<number>`; autorebase.yml gets that run name by workflow_run (GitHub's
default policy blocks pull_request_target on a public repository). `dequeued` is dequeue then sync,
`synchronize` is sync; any other name is ignored, so a run name edited on a branch can do no more.
Only git and gh are called, through one runner, so the test (test_autorebase.py) swaps in a fake.
Environment: REPO (owner/name), GH_TOKEN, GX_QUEUE_HOLD (the hold's reason, or unset). No third-party packages.
"""
import json
import os
import re
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from pins import ours  # noqa: E402

LABEL = "auto-rebase"
CONFLICT = "needs-rebase"
BY_CONFLICT = ("merge_conflict", "invalid_merge_commit")  # removal reasons a clean merge cures
STATE = """query($owner:String!,$name:String!,$n:Int!){repository(owner:$owner,name:$name){pullRequest(number:$n){
id isDraft isInMergeQueue autoMergeRequest{enabledAt} commits(last:1){nodes{commit{committedDate}}}
timelineItems(last:60,itemTypes:[REMOVED_FROM_MERGE_QUEUE_EVENT,HEAD_REF_FORCE_PUSHED_EVENT,AUTO_MERGE_DISABLED_EVENT]){nodes{
__typename ... on RemovedFromMergeQueueEvent{createdAt reason} ... on HeadRefForcePushedEvent{actor{__typename}}
... on AutoMergeDisabledEvent{actor{__typename}}}}}}}"""
ARM = "mutation($id:ID!){enablePullRequestAutoMerge(input:{pullRequestId:$id}){clientMutationId}}"
ENQUEUE = "mutation($id:ID!){enqueuePullRequest(input:{pullRequestId:$id}){clientMutationId}}"
EJECTED = "queue-ejected"
HOLD = "needs-owner"  # the owner has to sign off first: never re-armed
M_CONFLICT = "<!-- autorebase:needs-rebase -->"
M_EJECTED = "<!-- autorebase:queue-ejected:{run} -->"
GATE = "gate.yml"
MAX_STEPS = 200  # commits a rebase may stop on for pins before giving up
HOLD_VAR = "GX_QUEUE_HOLD"  # the repository variable `queue.sh hold` sets; its value is the reason


def held():
    """The reason the queue is held, or "" when it is not."""
    return os.environ.get(HOLD_VAR, "").strip()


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


def pr_state(r, n):
    """The pull request's queue state and its removals and pushes, oldest first. None when the query fails."""
    owner, _, name = r.repo.partition("/")
    data = gh_json(r, "api", "graphql", "-f", "query=" + STATE, "-F", f"owner={owner}", "-F", f"name={name}", "-F", f"n={n}")
    try:
        return data["data"]["repository"]["pullRequest"]
    except (KeyError, TypeError):
        return None


def wants_rearm(st):
    """True when the queue removed this pull request and nothing holds it out (the module text has the rule)."""
    if not st or st.get("isDraft") or st.get("isInMergeQueue") or st.get("autoMergeRequest"):
        return False
    items = (st.get("timelineItems") or {}).get("nodes") or []
    last = max((i for i, x in enumerate(items) if x.get("__typename") == "RemovedFromMergeQueueEvent"), default=None)
    if last is None or items[last].get("reason") == "merged":
        return False
    after = items[last + 1:]
    off = max((i for i, x in enumerate(after) if x.get("__typename") == "AutoMergeDisabledEvent"
               and (x.get("actor") or {}).get("__typename") == "User"), default=None)
    if off is not None:
        # A person turned auto-merge off after the removal: a hold, until they push again.
        return any(x.get("__typename") == "HeadRefForcePushedEvent" and (x.get("actor") or {}).get("__typename") == "User"
                   for x in after[off + 1:])
    if items[last].get("reason") in BY_CONFLICT:
        return True
    # A rebase this job pushed is no fix. A person's push after the removal counts: a force-push of
    # theirs, or a head commit made after it with no force-push by a bot since.
    pushers = [(x.get("actor") or {}).get("__typename") for x in after if x.get("__typename") == "HeadRefForcePushedEvent"]
    if pushers:
        return "User" in pushers
    head = [c["commit"]["committedDate"] for c in (st.get("commits") or {}).get("nodes") or []]
    return bool(head) and head[-1] > items[last].get("createdAt", "~")


def rearm(r, pr, st):
    """Gives a removed pull request auto-merge again, or queues it when it is already green. True when done."""
    if HOLD in [l["name"] for l in pr.get("labels", [])] or not wants_rearm(st):
        return False
    n = pr["number"]
    if held():
        print(f"autorebase: #{n} is not re-armed: the queue is held ({held()})")
        return False
    if r.gh("api", "graphql", "-f", "query=" + ARM, "-F", f"id={st['id']}")[0] != 0:
        # Auto-merge is refused when every check has passed: there is nothing to wait for, so queue it.
        if r.gh("api", "graphql", "-f", "query=" + ENQUEUE, "-F", f"id={st['id']}")[0] != 0:
            print(f"autorebase: #{n} could not be re-armed")
            return False
    if EJECTED in [l["name"] for l in pr.get("labels", [])]:
        label(r, n, remove=[EJECTED])
    return True


def settle(r, pr):
    """One pull request, start to finish: rebase when main conflicts with it, then clear the stale label
    and re-arm it when it merges cleanly. Returns rebase_one's word, with " rearmed" after it when re-armed."""
    st = pr_state(r, pr["number"])
    if st and st.get("isInMergeQueue"):
        return "queued"
    result = rebase_one(r, pr)
    if result not in ("current", "clean", "pushed"):
        return result
    if CONFLICT in [l["name"] for l in pr.get("labels", [])]:
        label(r, pr["number"], remove=[CONFLICT])
    return result + (" rearmed" if rearm(r, pr, st) else "")


def rebase_one(r, pr):
    """Rebases one pull request when main conflicts with it. Returns "current", "clean", "pushed",
    "conflict" or "skipped"."""
    n, branch = pr["number"], pr["headRefName"]
    if pr.get("isCrossRepository") or branch.startswith("mergify/"):
        return "skipped"
    r.git("fetch", "-q", "origin", f"+refs/heads/{branch}:refs/remotes/origin/{branch}")
    if r.git("merge-base", "--is-ancestor", "origin/main", f"origin/{branch}")[0] == 0:
        return "current"
    if r.git("merge-tree", "--write-tree", "origin/main", f"origin/{branch}")[0] == 0:
        return "clean"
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
    return "pushed"


def push(r):
    prs = gh_json(r, "pr", "list", "-R", r.repo, "--state", "open", "--label", LABEL, "--limit", "100",
                  "--json", "number,headRefName,isCrossRepository,labels") or []
    r.git("fetch", "-q", "origin", "main")
    tally = {}
    for pr in sorted(prs, key=lambda p: p["number"]):
        result = settle(r, pr)
        tally[result] = tally.get(result, 0) + 1
        print(f"autorebase: #{pr['number']} {pr['headRefName']}: {result}")
    print("autorebase: " + (", ".join(f"{k} {v}" for k, v in sorted(tally.items())) or "no pull request is labelled " + LABEL))
    return 0


def sync(r, n):
    pr = gh_json(r, "pr", "view", str(n), "-R", r.repo, "--json", "number,headRefName,isCrossRepository,labels,state")
    if not pr or pr.get("state") != "OPEN" or LABEL not in [l["name"] for l in pr.get("labels", [])]:
        print(f"autorebase: #{n} is not an open pull request labelled {LABEL}")
        return 0
    r.git("fetch", "-q", "origin", "main")
    print(f"autorebase: #{n} {pr['headRefName']}: {settle(r, pr)}")
    return 0


def dequeue(r, pr):
    """Labels the removed pull request and says why it left: its OWN merge-group run when that failed
    (the run on gh-readonly-queue/<base>/pr-<number>-<sha>), else the queue's reason. Another pull
    request's failed run is never blamed on this one. A removal during a hold is the hold's own."""
    if held():
        print(f"autorebase: #{pr} left the queue during a hold ({held()}); not labelled")
        return 0
    st = pr_state(r, pr) or {}
    reasons = [x.get("reason") for x in (st.get("timelineItems") or {}).get("nodes") or []
               if x.get("__typename") == "RemovedFromMergeQueueEvent"]
    reason = reasons[-1] if reasons else None
    if reason == "merged":
        print(f"autorebase: #{pr} left the queue merged; nothing to say")
        return 0
    label(r, pr, add=[EJECTED])
    runs = gh_json(r, "run", "list", "-R", r.repo, "--workflow", GATE, "--event", "merge_group", "--limit", "60",
                   "--json", "databaseId,url,headBranch,conclusion") or []
    own = [x for x in runs if f"/pr-{pr}-" in x.get("headBranch", "")]
    if reason in BY_CONFLICT or not own or own[0].get("conclusion") != "failure":
        why = "it conflicts with main; rebase it" if reason in BY_CONFLICT else f"the queue's reason is `{reason or 'not recorded'}`"
        comment_once(r, pr, M_EJECTED.format(run=reason or "none"),
                     f"The merge queue removed this pull request: {why}. No merge-group run of its own failed.")
        print(f"autorebase: #{pr} labelled {EJECTED}; reason {reason}, no failed run of its own")
        return 0
    run = own[0]
    view = gh_json(r, "run", "view", str(run["databaseId"]), "-R", r.repo, "--json", "jobs") or {}
    failed = [j["name"] for j in view.get("jobs", []) if j.get("conclusion") == "failure"]
    what = "\n".join(f"- `{n}`" for n in failed) or "- (no failed job is listed; open the run)"
    comment_once(r, pr, M_EJECTED.format(run=run["databaseId"]),
                 f"The merge queue removed this pull request. Its own merge-group run failed: {run['url']}; failing jobs:\n\n{what}\n\n"
                 "That group also holds the pull requests queued ahead of this one: check the job's log before changing this branch.")
    print(f"autorebase: #{pr} labelled {EJECTED}; run {run['databaseId']}: {', '.join(failed) or 'no failed job'}")
    return 0


EVENT = re.compile(r"autorebase-event (dequeued|synchronize) #([1-9][0-9]{0,8})")


def event(r, title):
    """A relayed pull request event, by the relay run's name: dequeued is dequeue then sync."""
    m = EVENT.fullmatch(title.strip())
    if not m:
        print(f"autorebase: not a relayed event: {title!r}")
        return 0
    action, n = m.group(1), int(m.group(2))
    if action == "dequeued":
        dequeue(r, n)
    return sync(r, n)


def main(argv=None):
    a = argv if argv is not None else sys.argv[1:]
    repo = os.environ.get("REPO", "")
    if not repo or not a or a[0] not in ("push", "sync", "dequeue", "event") or len(a) != (1 if a[0] == "push" else 2):
        print(__doc__)
        return 2
    r = Runner(repo)
    if a[0] == "push":
        return push(r)
    if a[0] == "event":
        return event(r, a[1])
    return (sync if a[0] == "sync" else dequeue)(r, int(a[1]))


if __name__ == "__main__":
    sys.exit(main())
