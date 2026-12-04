"""Tests for the auto-rebase script (tools/ci/autorebase.py), with a fake git and gh runner.

    python3 -m unittest tools/ci/test_autorebase.py
"""
import json, os, sys, unittest
from unittest import mock

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import autorebase as ab  # noqa: E402


class Fake:
    """A runner whose git and gh answers come from per-test tables; every call is recorded."""

    def __init__(self, prs=(), behind=(), rebase=None, conflicts=(), comments=(), runs=(), jobs=(), push_rc=0,
                 clean=(), state=None, arm_rc=0, enqueue_rc=0):
        self.repo = "o/r"
        self.calls = []
        self.prs = list(prs)
        self.behind = set(behind)          # branches not containing origin/main
        self.rebase = rebase or {}         # branch -> list of rc for `rebase` then each `--continue`
        self.conflicts = list(conflicts)   # successive answers to `diff --diff-filter=U`
        self.comments = list(comments)
        self.runs, self.jobs, self.push_rc = list(runs), list(jobs), push_rc
        self.branch = None
        self.steps = []
        self.clean = set(clean)            # behind branches that merge with main without a conflict
        self.state = state or {}           # number -> the pull request node of the STATE query
        self.arm_rc, self.enqueue_rc = arm_rc, enqueue_rc

    def git(self, *a):
        self.calls.append(("git",) + a)
        if a[0] == "switch":
            self.branch = a[-1].split("/", 1)[1]
            self.steps = list(self.rebase.get(self.branch, [0]))
        if a[0] == "merge-base":
            return (1 if a[-1].split("/", 1)[1] in self.behind else 0), ""
        if a[0] == "merge-tree":
            return (0 if a[-1].split("/", 1)[1] in self.clean else 1), ""
        if a[0] == "rev-parse":
            return 0, "abc123\n"
        if a[0] == "rebase" and "--abort" not in a:
            return (self.steps.pop(0) if self.steps else 0), ""
        if a[0] == "diff":
            return 0, "\n".join(self.conflicts.pop(0) if self.conflicts else []) + "\n"
        if a[0] == "push":
            return self.push_rc, ""
        return 0, ""

    def gh(self, *a):
        self.calls.append(("gh",) + a)
        if a[:2] == ("pr", "list"):
            return 0, json.dumps(self.prs)
        if a[:2] == ("pr", "view") and a[-1] != "comments":
            return 0, json.dumps(dict(self.prs[0], state="OPEN"))
        if a[:2] == ("pr", "view"):
            return 0, json.dumps({"comments": [{"body": b} for b in self.comments]})
        if a[:2] == ("api", "graphql") and a[3] == "query=" + ab.STATE:
            n = int(a[-1].split("=")[1])
            return 0, json.dumps({"data": {"repository": {"pullRequest": self.state.get(n)}}})
        if a[:2] == ("api", "graphql"):
            return (self.arm_rc if a[3] == "query=" + ab.ARM else self.enqueue_rc), ""
        if a[:2] == ("run", "list"):
            return 0, json.dumps(self.runs)
        if a[:2] == ("run", "view"):
            return 0, json.dumps({"jobs": self.jobs})
        return 0, ""

    def did(self, *prefix):
        return [c for c in self.calls if c[:len(prefix)] == prefix]


def pr(n, branch, labels=(), cross=False):
    return {"number": n, "headRefName": branch, "isCrossRepository": cross, "labels": [{"name": x} for x in labels]}


class Push(unittest.TestCase):
    def test_a_branch_already_on_main_is_left_alone(self):
        f = Fake(prs=[pr(1, "a")])
        ab.push(f)
        self.assertEqual(f.did("git", "rebase"), [])
        self.assertEqual(f.did("git", "push"), [])

    def test_a_clean_rebase_is_force_pushed_with_lease_on_the_old_tip(self):
        f = Fake(prs=[pr(1, "a", ["auto-rebase", "needs-rebase"])], behind={"a"})
        ab.push(f)
        self.assertEqual(len(f.did("git", "rebase", "--empty=drop", "origin/main")), 1)
        (push,) = f.did("git", "push")
        self.assertIn("--force-with-lease=refs/heads/a:abc123", push)
        self.assertIn("HEAD:refs/heads/a", push)
        self.assertEqual(f.did("gh", "pr", "edit", "1", "-R", "o/r", "--remove-label", "needs-rebase")[0][-1], "needs-rebase")
        self.assertEqual(f.did("git", "rebase", "--abort"), [])

    def test_a_conflict_aborts_labels_and_comments_once(self):
        f = Fake(prs=[pr(2, "b")], behind={"b"}, rebase={"b": [1]},
                 conflicts=[["src/x.rs", "docs/bench/a.md"], ["src/x.rs", "docs/bench/a.md"]])
        ab.push(f)
        self.assertEqual(len(f.did("git", "rebase", "--abort")), 1)
        self.assertEqual(f.did("git", "push"), [])
        self.assertTrue(f.did("gh", "pr", "edit", "2", "-R", "o/r", "--add-label", "needs-rebase"))
        (c,) = f.did("gh", "pr", "comment")
        self.assertIn(ab.M_CONFLICT, c[-1])
        self.assertIn("`src/x.rs`", c[-1])
        self.assertNotIn("bench", c[-1])  # a pin is not what blocked it

    def test_the_conflict_comment_is_not_posted_twice(self):
        f = Fake(prs=[pr(2, "b", ["needs-rebase"])], behind={"b"}, rebase={"b": [1]},
                 conflicts=[["src/x.rs"], ["src/x.rs"]], comments=["hi", ab.M_CONFLICT + "\nold"])
        ab.push(f)
        self.assertEqual(f.did("gh", "pr", "comment"), [])

    def test_a_pin_only_conflict_takes_mains_side_and_continues(self):
        pins = ["crates/gx-compile/tests/census.counts", "docs/bench/x.md"]
        f = Fake(prs=[pr(3, "c")], behind={"c"}, rebase={"c": [1, 0]}, conflicts=[pins, pins])
        ab.push(f)
        for p in pins:
            self.assertTrue(f.did("git", "checkout", "--ours", "--", p), "main is --ours during a rebase")
            self.assertTrue(f.did("git", "add", "--", p))
        self.assertEqual(f.did("git", "checkout", "--theirs"), [])
        self.assertEqual(len(f.did("git", "rebase", "--continue")), 1)
        self.assertEqual(f.did("git", "rebase", "--abort"), [])
        self.assertEqual(len(f.did("git", "push")), 1)
        self.assertEqual(f.did("gh", "pr", "comment"), [])

    def test_pins_then_a_real_conflict_on_a_later_commit_aborts(self):
        f = Fake(prs=[pr(4, "d")], behind={"d"}, rebase={"d": [1, 1]},
                 conflicts=[["docs/hld/spec/bench-baseline.json"], ["docs/hld/spec/bench-baseline.json"], ["src/y.rs"], ["src/y.rs"]])
        ab.push(f)
        self.assertEqual(len(f.did("git", "rebase", "--abort")), 1)
        self.assertEqual(f.did("git", "push"), [])
        self.assertIn("`src/y.rs`", f.did("gh", "pr", "comment")[0][-1])

    def test_fork_and_queue_branches_are_skipped(self):
        f = Fake(prs=[pr(5, "e", cross=True), pr(6, "mergify/merge-queue/x")], behind={"e"})
        ab.push(f)
        self.assertEqual(f.did("git", "switch"), [])

    def test_a_lost_lease_pushes_nothing_more_and_does_not_fail(self):
        f = Fake(prs=[pr(7, "g", ["needs-rebase"])], behind={"g"}, push_rc=1)
        self.assertEqual(ab.push(f), 0)
        self.assertEqual(f.did("gh", "pr", "edit"), [])


def removed(reason, at="2026-01-01T10:00:00Z"):
    return {"__typename": "RemovedFromMergeQueueEvent", "reason": reason, "createdAt": at}


def forced(by):
    return {"__typename": "HeadRefForcePushedEvent", "actor": {"__typename": by}}


def auto_off(by):
    return {"__typename": "AutoMergeDisabledEvent", "actor": {"__typename": by}}


def state(*items, queued=False, auto=False, draft=False, head="2026-01-01T09:00:00Z"):
    return {"id": "PR_x", "isDraft": draft, "isInMergeQueue": queued, "autoMergeRequest": {"enabledAt": "t"} if auto else None,
            "commits": {"nodes": [{"commit": {"committedDate": head}}]}, "timelineItems": {"nodes": list(items)}}


class Churn(unittest.TestCase):
    def test_a_branch_behind_main_that_merges_cleanly_is_not_pushed(self):
        f = Fake(prs=[pr(1, "a", ["auto-rebase", "needs-rebase"])], behind={"a"}, clean={"a"})
        ab.push(f)
        self.assertEqual(f.did("git", "rebase"), [])
        self.assertEqual(f.did("git", "push"), [], "a push restarts the checks of a branch that could land")
        self.assertTrue(f.did("gh", "pr", "edit", "1", "-R", "o/r", "--remove-label", "needs-rebase"))

    def test_a_queued_pull_request_is_never_pushed(self):
        f = Fake(prs=[pr(1, "a")], behind={"a"}, state={1: state(queued=True)})
        ab.push(f)
        self.assertEqual(f.did("git", "fetch", "-q", "origin", "+refs/heads/a:refs/remotes/origin/a"), [])
        self.assertEqual(f.did("git", "push"), [])


class Rearm(unittest.TestCase):
    def armed(self, st, labels=("auto-rebase", "queue-ejected"), **kw):
        f = Fake(prs=[pr(1, "a", labels)], state={1: st}, **kw)
        ab.push(f)
        return f, [c[4].split("{")[1].split("(")[0] for c in f.did("gh", "api", "graphql") if c[4].startswith("query=mutation")]

    def test_removed_for_a_conflict_and_clean_again_gets_auto_merge_and_loses_the_label(self):
        f, did = self.armed(state(removed("merge_conflict")))
        self.assertEqual(did, ["enablePullRequestAutoMerge"])
        self.assertTrue(f.did("gh", "pr", "edit", "1", "-R", "o/r", "--remove-label", "queue-ejected"))

    def test_already_green_is_queued_when_auto_merge_is_refused(self):
        f, did = self.armed(state(removed("invalid_merge_commit")), arm_rc=1)
        self.assertEqual(did, ["enablePullRequestAutoMerge", "enqueuePullRequest"])
        self.assertTrue(f.did("gh", "pr", "edit", "1", "-R", "o/r", "--remove-label", "queue-ejected"))

    def test_both_refused_keeps_the_label(self):
        f, did = self.armed(state(removed("merge_conflict")), arm_rc=1, enqueue_rc=1)
        self.assertEqual(f.did("gh", "pr", "edit"), [])

    def test_a_conflicting_branch_is_not_armed(self):
        f, did = self.armed(state(removed("merge_conflict")), behind={"a"}, rebase={"a": [1]}, conflicts=[["src/x.rs"]] * 2)
        self.assertEqual(did, [])

    def test_left_alone(self):
        for why, st in [
            ("never queued: a person queues it the first time", state()),
            ("auto-merge is on", state(removed("merge_conflict"), auto=True)),
            ("a draft", state(removed("merge_conflict"), draft=True)),
            ("a failed gate nobody fixed", state(removed("failed_checks"))),
            ("a person's dequeue is a hold", state(removed("manual"))),
            ("this job's own rebase is no fix", state(removed("failed_checks"), forced("Bot"), head="2026-01-01T11:00:00Z")),
            ("merged", state(removed("merged"))),
        ]:
            self.assertEqual(self.armed(st)[1], [], why)

    def test_a_persons_push_after_the_removal_lifts_the_hold(self):
        for st in [state(removed("manual"), forced("User")), state(removed("failed_checks"), forced("Bot"), forced("User")),
                   state(forced("User"), removed("failed_checks"), head="2026-01-01T10:30:00Z")]:
            self.assertEqual(self.armed(st)[1], ["enablePullRequestAutoMerge"])
        self.assertEqual(self.armed(state(forced("User"), removed("manual")))[1], [], "a push before the removal")

    def test_auto_merge_turned_off_by_a_person_after_the_removal_is_a_hold(self):
        self.assertEqual(self.armed(state(removed("merge_conflict"), auto_off("User")))[1], [])
        self.assertEqual(self.armed(state(removed("merge_conflict"), forced("User"), auto_off("User"), forced("Bot")))[1], [])
        for st in [state(removed("merge_conflict"), auto_off("User"), forced("User")),
                   state(auto_off("User"), removed("merge_conflict")), state(removed("merge_conflict"), auto_off("Bot"))]:
            self.assertEqual(self.armed(st)[1], ["enablePullRequestAutoMerge"])

    def test_needs_owner_is_never_rearmed(self):
        self.assertEqual(self.armed(state(removed("merge_conflict")), labels=("auto-rebase", "needs-owner"))[1], [])

    def test_sync_settles_the_one_pull_request(self):
        f = Fake(prs=[pr(1, "a", ["auto-rebase", "needs-rebase"])], state={1: state(removed("merge_conflict"))})
        ab.sync(f, 1)
        self.assertEqual(f.did("gh", "pr", "list"), [])
        self.assertTrue(f.did("gh", "pr", "edit", "1", "-R", "o/r", "--remove-label", "needs-rebase"))
        self.assertEqual(len([c for c in f.did("gh", "api", "graphql") if c[4] == "query=" + ab.ARM]), 1)

    def test_sync_ignores_a_pull_request_without_the_label(self):
        f = Fake(prs=[pr(1, "a")], state={1: state(removed("merge_conflict"))})
        ab.sync(f, 1)
        self.assertEqual(f.did("gh", "api"), [])


class Held(unittest.TestCase):
    """While GX_QUEUE_HOLD is set nothing is re-armed or queued; without it the same state is."""

    def mutations(self, f):
        return [c[4].split("{")[1].split("(")[0] for c in f.did("gh", "api", "graphql") if c[4].startswith("query=mutation")]

    def run_push(self, st, hold, **kw):
        f = Fake(prs=[pr(1, "a", ["auto-rebase", "queue-ejected", "needs-rebase"])], state={1: st}, **kw)
        env = {"GX_QUEUE_HOLD": hold} if hold is not None else {}
        with mock.patch.dict(os.environ, env):
            if hold is None:
                os.environ.pop("GX_QUEUE_HOLD", None)
            ab.push(f)
        return f

    def test_a_persons_push_does_not_rearm_a_held_pull_request(self):
        for st in (state(removed("manual"), forced("User")), state(removed("merge_conflict")),
                   state(removed("failed_checks"), head="2026-01-01T10:30:00Z")):
            f = self.run_push(st, "main is red")
            self.assertEqual(self.mutations(f), [])
            self.assertEqual(f.did("gh", "pr", "edit", "1", "-R", "o/r", "--remove-label", "queue-ejected"), [])
            self.assertTrue(f.did("gh", "pr", "edit", "1", "-R", "o/r", "--remove-label", "needs-rebase"), "the rest of the pass goes on")
            self.assertEqual(self.mutations(self.run_push(st, None)), ["enablePullRequestAutoMerge"])
            self.assertEqual(self.mutations(self.run_push(st, "  ")), ["enablePullRequestAutoMerge"], "blank is no hold")

    def test_a_green_pull_request_is_not_queued_at_once_while_held(self):
        f = self.run_push(state(removed("merge_conflict")), "gate decision", arm_rc=1)
        self.assertEqual(self.mutations(f), [])

    def test_a_held_branch_is_still_rebased(self):
        f = self.run_push(state(removed("manual"), forced("User")), "why", behind={"a"})
        self.assertEqual(len(f.did("git", "push")), 1)
        self.assertEqual(self.mutations(f), [])

    def test_sync_does_not_rearm_while_held(self):
        f = Fake(prs=[pr(1, "a", ["auto-rebase"])], state={1: state(removed("manual"), forced("User"))})
        with mock.patch.dict(os.environ, {"GX_QUEUE_HOLD": "why"}):
            ab.sync(f, 1)
        self.assertEqual(self.mutations(f), [])

    def test_a_removal_by_the_hold_is_not_labelled_ejected(self):
        f = Fake(runs=Dequeue.RUN, jobs=[{"name": "lint", "conclusion": "failure"}], state={8: state(removed("manual"))})
        with mock.patch.dict(os.environ, {"GX_QUEUE_HOLD": "why"}):
            self.assertEqual(ab.dequeue(f, 8), 0)
        self.assertEqual(f.did("gh", "pr", "edit"), [])
        self.assertEqual(f.did("gh", "pr", "comment"), [])


class Dequeue(unittest.TestCase):
    RUN = [{"databaseId": 99, "url": "https://x/runs/99", "headBranch": "gh-readonly-queue/main/pr-8-abc", "conclusion": "failure"}]
    OTHER = [{"databaseId": 77, "url": "https://x/runs/77", "headBranch": "gh-readonly-queue/main/pr-80-abc", "conclusion": "failure"}]

    def test_labels_and_names_the_failing_jobs_of_its_own_run(self):
        f = Fake(runs=self.OTHER + self.RUN, jobs=[{"name": "tests (3/6)", "conclusion": "failure"}, {"name": "lint", "conclusion": "success"}],
                 state={8: state(removed("failed_checks"))})
        ab.dequeue(f, 8)
        self.assertTrue(f.did("gh", "pr", "edit", "8", "-R", "o/r", "--add-label", "queue-ejected"))
        (c,) = f.did("gh", "pr", "comment")
        self.assertIn("<!-- autorebase:queue-ejected:99 -->", c[-1])
        self.assertIn("`tests (3/6)`", c[-1])
        self.assertNotIn("`lint`", c[-1])
        self.assertEqual(f.did("gh", "run", "view")[0][3], "99")

    def test_another_pull_requests_failed_run_is_not_blamed(self):
        f = Fake(runs=self.OTHER, jobs=[{"name": "lint", "conclusion": "failure"}], state={8: state(removed("failed_checks"))})
        ab.dequeue(f, 8)
        (c,) = f.did("gh", "pr", "comment")
        self.assertNotIn("lint", c[-1])
        self.assertEqual(f.did("gh", "run", "view"), [])

    def test_a_conflict_says_so_whatever_runs_failed(self):
        f = Fake(runs=self.RUN, jobs=[{"name": "lint", "conclusion": "failure"}], state={8: state(removed("merge_conflict"))})
        ab.dequeue(f, 8)
        (c,) = f.did("gh", "pr", "comment")
        self.assertIn("conflicts with main", c[-1])
        self.assertNotIn("lint", c[-1])

    def test_a_merged_pull_request_gets_no_label_and_no_comment(self):
        f = Fake(runs=self.RUN, state={8: state(removed("merge_conflict"), removed("merged"))})
        ab.dequeue(f, 8)
        self.assertEqual(f.did("gh", "pr", "edit"), [])
        self.assertEqual(f.did("gh", "pr", "comment"), [])

    def test_one_comment_per_failed_run(self):
        f = Fake(runs=self.RUN, jobs=[], comments=["<!-- autorebase:queue-ejected:99 -->\nx"], state={8: state(removed("failed_checks"))})
        ab.dequeue(f, 8)
        self.assertEqual(f.did("gh", "pr", "comment"), [])

    def test_no_run_and_no_state_still_labels(self):
        f = Fake(runs=[])
        ab.dequeue(f, 8)
        self.assertTrue(f.did("gh", "pr", "edit", "8", "-R", "o/r", "--add-label", "queue-ejected"))
        self.assertEqual(len(f.did("gh", "pr", "comment")), 1)


class Event(unittest.TestCase):
    """The relayed pull request events (autorebase-event.yml's run name, read by autorebase.yml)."""

    def run_event(self, title):
        f = Fake(prs=[pr(8, "a", ["auto-rebase"])], runs=Dequeue.RUN, jobs=[], state={8: state(removed("failed_checks"))})
        self.assertEqual(ab.event(f, title), 0)
        return f

    def test_dequeued_labels_then_settles(self):
        f = self.run_event("autorebase-event dequeued #8")
        self.assertTrue(f.did("gh", "pr", "edit", "8", "-R", "o/r", "--add-label", "queue-ejected"))
        self.assertTrue(f.did("git", "fetch"), "the sync pass ran after the label")

    def test_synchronize_only_settles(self):
        f = self.run_event("autorebase-event synchronize #8")
        self.assertEqual(f.did("gh", "pr", "edit", "8", "-R", "o/r", "--add-label", "queue-ejected"), [])
        self.assertTrue(f.did("git", "fetch"))

    def test_any_other_name_does_nothing(self):
        for title in ("autorebase-event opened #8", "autorebase-event dequeued #8; rm -rf /", "autorebase-event dequeued #0",
                      "autorebase-event synchronize #", "x autorebase-event dequeued #8", ""):
            self.assertEqual(self.run_event(title).calls, [], title)

    def test_main_takes_the_event_verb(self):
        with mock.patch.dict(os.environ, {"REPO": "o/r"}), mock.patch.object(ab, "Runner", lambda repo: Fake()):
            self.assertEqual(ab.main(["event", "autorebase-event opened #1"]), 0)
            self.assertEqual(ab.main(["event"]), 2)


if __name__ == "__main__":
    unittest.main()
