"""Tests for the auto-rebase script (tools/ci/autorebase.py), with a fake git and gh runner.

    python3 -m unittest tools/ci/test_autorebase.py
"""
import json, os, sys, unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import autorebase as ab  # noqa: E402


class Fake:
    """A runner whose git and gh answers come from per-test tables; every call is recorded."""

    def __init__(self, prs=(), behind=(), rebase=None, conflicts=(), comments=(), runs=(), jobs=(), push_rc=0):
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

    def git(self, *a):
        self.calls.append(("git",) + a)
        if a[0] == "switch":
            self.branch = a[-1].split("/", 1)[1]
            self.steps = list(self.rebase.get(self.branch, [0]))
        if a[0] == "merge-base":
            return (1 if a[-1].split("/", 1)[1] in self.behind else 0), ""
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
        if a[:2] == ("pr", "view"):
            return 0, json.dumps({"comments": [{"body": b} for b in self.comments]})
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


class Dequeue(unittest.TestCase):
    RUN = [{"databaseId": 99, "url": "https://x/runs/99"}]

    def test_labels_and_names_the_failing_jobs(self):
        f = Fake(runs=self.RUN, jobs=[{"name": "tests (3/6)", "conclusion": "failure"}, {"name": "lint", "conclusion": "success"}])
        ab.dequeue(f, 8)
        self.assertTrue(f.did("gh", "pr", "edit", "8", "-R", "o/r", "--add-label", "queue-ejected"))
        (c,) = f.did("gh", "pr", "comment")
        self.assertIn("<!-- autorebase:queue-ejected:99 -->", c[-1])
        self.assertIn("`tests (3/6)`", c[-1])
        self.assertNotIn("`lint`", c[-1])
        self.assertIn("--event", f.did("gh", "run", "list")[0])

    def test_one_comment_per_failed_run(self):
        f = Fake(runs=self.RUN, jobs=[], comments=["<!-- autorebase:queue-ejected:99 -->\nx"])
        ab.dequeue(f, 8)
        self.assertEqual(f.did("gh", "pr", "comment"), [])

    def test_no_failed_run_still_labels(self):
        f = Fake(runs=[])
        ab.dequeue(f, 8)
        self.assertTrue(f.did("gh", "pr", "edit", "8", "-R", "o/r", "--add-label", "queue-ejected"))
        self.assertEqual(len(f.did("gh", "pr", "comment")), 1)


if __name__ == "__main__":
    unittest.main()
