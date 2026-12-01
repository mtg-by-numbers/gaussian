"""Tests for the issue lifecycle script (tools/ci/issue_state.py), on fake events and a fake API.

    python3 -m unittest tools/ci/test_issue_state.py
"""
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from issue_state import Api, apply, closing_refs, decide, new_issue_status, retarget  # noqa: E402


def issue(n, *labels, state="open", **extra):
    return {"number": n, "state": state, "labels": [{"name": l} for l in labels], **extra}


def pr(body, base="main", merged=False, number=900, state="open"):
    return {"number": number, "body": body, "base": {"ref": base}, "merged": merged, "state": state}


class Fake:
    def __init__(self, *issues):
        self.issues = {i["number"]: i for i in issues}
        self.calls = []

    def get(self, n):
        return self.issues.get(n)

    def add_labels(self, n, labels):
        self.calls.append(("add", n, labels))

    def remove_label(self, n, label):
        self.calls.append(("remove", n, label))


def run(event_name, event, *issues):
    fake = Fake(*issues)
    return decide(event_name, event, fake.get)


class Refs(unittest.TestCase):
    def test_keywords(self):
        self.assertEqual(closing_refs("Closes #12\nfixes #3, resolved: #4"), [12, 3, 4])

    def test_lists_and_dupes(self):
        self.assertEqual(closing_refs("Closes #1, #2 and #3. Fixes #1"), [1, 2, 3])

    def test_not_references(self):
        self.assertEqual(closing_refs("See #5. Related to #6. Closes other/repo#7"), [])
        self.assertEqual(closing_refs("```\nCloses #8\n```\n<!-- Fixes #9 -->"), [])
        self.assertEqual(closing_refs(None), [])

    def test_word_boundary(self):
        self.assertEqual(closing_refs("prefixes #4, disclosed #5"), [])


class Retarget(unittest.TestCase):
    def test_exactly_one(self):
        self.assertEqual(retarget(["ready", "needs-spec", "bug"], "in-progress"), (["in-progress"], ["ready", "needs-spec"]))

    def test_already_there(self):
        self.assertEqual(retarget(["in-progress", "bug"], "in-progress"), ([], []))

    def test_extra_status_removed(self):
        self.assertEqual(retarget(["in-progress", "deferred"], "in-progress"), ([], ["deferred"]))


class PullRequests(unittest.TestCase):
    def test_open_claims(self):
        for action in ("opened", "reopened", "edited", "ready_for_review"):
            got = run("pull_request", {"action": action, "pull_request": pr("Closes #5")}, issue(5, "ready", "needs-owner"))
            self.assertEqual(got, [(5, ["in-progress"], ["ready", "needs-owner"])], action)

    def test_other_base_ignored(self):
        self.assertEqual(run("pull_request", {"action": "opened", "pull_request": pr("Closes #5", base="queue-lab")}, issue(5, "ready")), [])

    def test_already_claimed_is_quiet(self):
        self.assertEqual(run("pull_request", {"action": "edited", "pull_request": pr("Closes #5")}, issue(5, "in-progress")), [])

    def test_closed_issue_and_pr_refs_skipped(self):
        got = run(
            "pull_request",
            {"action": "opened", "pull_request": pr("Closes #5, #6, #7")},
            issue(5, "ready", state="closed"),
            issue(6, "ready", pull_request={"url": "x"}),
        )
        self.assertEqual(got, [])

    def test_edit_dropping_a_ref_hands_it_back(self):
        event = {"action": "edited", "pull_request": pr("Closes #5"), "changes": {"body": {"from": "Closes #5 and fixes #6"}}}
        got = run("pull_request", event, issue(5, "in-progress"), issue(6, "in-progress"))
        self.assertEqual(got, [(6, ["ready"], ["in-progress"])])

    def test_closed_unmerged_back_to_ready(self):
        got = run("pull_request", {"action": "closed", "pull_request": pr("Fixes #5", merged=False, state="closed")}, issue(5, "in-progress"))
        self.assertEqual(got, [(5, ["ready"], ["in-progress"])])

    def test_closed_unmerged_leaves_other_statuses(self):
        got = run("pull_request", {"action": "closed", "pull_request": pr("Fixes #5", state="closed")}, issue(5, "needs-owner"))
        self.assertEqual(got, [])

    def test_merged_changes_nothing(self):
        got = run("pull_request", {"action": "closed", "pull_request": pr("Closes #5", merged=True, state="closed")}, issue(5, "in-progress"))
        self.assertEqual(got, [])

    def test_other_actions(self):
        self.assertEqual(run("pull_request", {"action": "synchronize", "pull_request": pr("Closes #5")}, issue(5, "ready")), [])


class Issues(unittest.TestCase):
    def test_new_without_status(self):
        self.assertEqual(run("issues", {"action": "opened", "issue": issue(1, "bug")}), [(1, ["needs-spec"], [])])

    def test_question_needs_owner(self):
        self.assertEqual(run("issues", {"action": "opened", "issue": issue(1, "question")}), [(1, ["needs-owner"], [])])

    def test_has_status(self):
        self.assertIsNone(new_issue_status(issue(1, "ready")))
        self.assertEqual(run("issues", {"action": "opened", "issue": issue(1, "ready", "question")}), [])

    def test_other_issue_actions(self):
        self.assertEqual(run("issues", {"action": "labeled", "issue": issue(1)}), [])

    def test_unknown_event(self):
        self.assertEqual(run("push", {}), [])


class Applying(unittest.TestCase):
    def test_removes_then_adds(self):
        fake = Fake()
        apply(fake, [(5, ["in-progress"], ["ready", "deferred"])])
        self.assertEqual(fake.calls, [("remove", 5, "ready"), ("remove", 5, "deferred"), ("add", 5, ["in-progress"])])

    def test_api_urls(self):
        seen = []

        class Rec(Api):
            def call(self, method, path, data=None):
                seen.append((method, path, data))

        api = Rec("o/r", "t")
        api.remove_label(5, "needs spec")
        api.add_labels(5, ["ready"])
        self.assertEqual(seen, [("DELETE", "/issues/5/labels/needs%20spec", None), ("POST", "/issues/5/labels", {"labels": ["ready"]})])


if __name__ == "__main__":
    unittest.main()
