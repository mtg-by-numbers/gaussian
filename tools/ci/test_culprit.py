"""Tests for the merge-group culprit report (tools/ci/culprit.py), on a fake `gh`.

    python3 -m unittest tools/ci/test_culprit.py
"""
import json
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import culprit  # noqa: E402

LOG = """\
2026-12-01T07:10:00.22Z FAIL: //crates/gx-core:exec_turns (Exit 101) (see /x/test.log)
2026-12-01T07:10:00.22Z test skip_next_sets_the_seats_bit ... FAILED
2026-12-01T07:10:00.22Z test another_passes ... ok
2026-12-01T07:10:31.22Z FAIL: //crates/gx-scenario:dsl (Exit 101) (see /x/test.log)
2026-12-01T07:10:31.44Z test ext_word_names_are_unique ... FAILED
2026-12-01T07:10:32.44Z FAIL: //crates/gx-view:build (Exit 1) (see /x/test.log)
2026-12-01T07:17:55.46Z gate: total 155s
2026-12-01T07:17:55.46Z gate: FAIL bazel-test
"""
HEAD = "a" * 40
BRANCH = "gh-readonly-queue/main/pr-816-" + "b" * 40


def commit(sha, subject):
    return {"sha": sha, "commit": {"message": subject + "\n\nbody (#1)"}}


class Gh:
    """A fake `gh api`: GET answers from a table, writes recorded."""

    def __init__(self, run=None, ahead=(), statuses=None, issues=(), comments=(), log=LOG, jobs=None):
        self.run = {"event": "merge_group", "conclusion": "failure", "head_branch": BRANCH, "head_sha": HEAD,
                    "run_attempt": 1, "html_url": "https://example.test/runs/7", **(run or {})}
        self.commits = [commit(sha, "change (#%d)" % n) for n, sha in ahead] + [commit(HEAD, "delayed (#816)")]
        self.statuses = statuses or {}
        self.issues = list(issues)
        self.comments = list(comments)
        self.log = log
        self.jobs = jobs or [{"id": 5, "name": "test (1/1)", "conclusion": "failure"},
                             {"id": 6, "name": "verdict", "conclusion": "failure"},
                             {"id": 7, "name": "lint", "conclusion": "success"}]
        self.sent = []
        self.polls = 0

    def __call__(self, args, stdin=None):
        path = [a for a in args if a.startswith("repos/")][0].split("/", 3)[3]
        if "--method" in args:
            method, data = args[args.index("--method") + 1], json.loads(stdin)
            self.sent.append((method, path, data))
            if (method, path) == ("POST", "issues"):
                made = {"number": 1000 + len(self.issues), "body": data["body"]}
                self.issues.append(made)
                return 0, json.dumps(made)
            return 0, "{}"
        if path.startswith("actions/runs/7/jobs"):
            return 0, json.dumps({"jobs": self.jobs})
        if path == "actions/runs/7":
            return 0, json.dumps(self.run)
        if path.startswith("actions/jobs/"):
            return 0, self.log
        if path.startswith("compare/"):
            return 0, json.dumps({"commits": self.commits})
        if path.startswith("commits/"):
            self.polls += 1
            st = self.statuses.get(path.split("/")[1], [])
            st = st.pop(0) if st and isinstance(st[0], list) else st
            return 0, json.dumps([{"context": "gate", "state": s, "description": d} for s, d in st])
        if path.startswith("issues?"):  # two pages, back to back, as `gh api --paginate` prints them
            return 0, json.dumps(self.issues[:1]) + json.dumps(self.issues[1:])
        if path.startswith("issues/816/comments"):
            return 0, json.dumps(self.comments)
        return 1, ""

    def posts(self, path):
        return [d for m, p, d in self.sent if p == path and m == "POST"]


def run(gh, wait=0):
    return culprit.report(culprit.Hub("o/r", gh), "7", wait, sleep=lambda s: None)


OK, RED, TMO = [("success", "PASS 4 jobs")], [("failure", "FAIL test: bazel-test")], [("failure", "TIMEOUT static twice")]


class Failing(unittest.TestCase):
    def test_bazel_targets_and_tests(self):
        self.assertEqual(culprit.failing("test (1/2)", LOG), [
            "//crates/gx-core:exec_turns::skip_next_sets_the_seats_bit",
            "//crates/gx-scenario:dsl::ext_word_names_are_unique",
            "//crates/gx-view:build",
        ])

    def test_a_step_with_no_test_line(self):
        self.assertEqual(culprit.failing("lint", "x\ngate: FAIL clippy\n"), ["lint step clippy"])
        self.assertEqual(culprit.failing("bench (1/1)", "gate: TIMEOUT bench deadline (in step x)\n"), ["bench timeout"])
        self.assertEqual(culprit.failing("static", ""), ["static no verdict"])

    def test_a_cargo_test_outside_bazel_is_named_by_its_job(self):
        self.assertEqual(culprit.failing("lint", "test every_file_installs ... FAILED\ngate: FAIL install-check\n"),
                         ["lint::every_file_installs"])


class Classify(unittest.TestCase):
    def test_cases(self):
        self.assertEqual(culprit.classify([]), ("culprit", None))
        self.assertEqual(culprit.classify([(1, "success"), (2, "success")]), ("culprit", None))
        self.assertEqual(culprit.classify([(1, "success"), (2, "failure"), (3, "failure")]), ("behind", 2))
        self.assertEqual(culprit.classify([(1, "success"), (2, "pending")]), ("suspect", None))
        self.assertEqual(culprit.classify([(1, "timeout"), (2, "none")]), ("suspect", None))


class Report(unittest.TestCase):
    def test_culprit_gets_an_issue_per_test_and_a_comment(self):
        gh = Gh(ahead=[(821, "c1"), (901, "c2")], statuses={"c1": OK, "c2": OK})
        lines = run(gh)
        self.assertIn("culprit: run 7, group of #816: culprit", lines)
        made = gh.posts("issues")
        self.assertEqual(len(made), 3)
        self.assertEqual(made[1]["labels"], ["ready"])
        self.assertIn("<!-- queue-failure: //crates/gx-scenario:dsl::ext_word_names_are_unique -->", made[1]["body"])
        (comment,) = gh.posts("issues/816/comments")
        self.assertIn("Culprit: #816", comment["body"])
        self.assertIn("#821 (success), #901 (success)", comment["body"])
        self.assertIn("#1001 `//crates/gx-scenario:dsl::ext_word_names_are_unique`", comment["body"])
        self.assertIn("https://example.test/runs/7", comment["body"])

    def test_a_known_test_is_a_comment_on_its_issue_not_a_new_one(self):
        marker = culprit.M_ISSUE % "//crates/gx-scenario:dsl::ext_word_names_are_unique"
        gh = Gh(issues=[{"number": 3, "body": "other"}, {"number": 40, "body": "x\n" + marker},
                        {"number": 41, "body": marker, "pull_request": {}}])
        lines = run(gh)
        self.assertEqual(len(gh.posts("issues")), 2)
        self.assertEqual(len(gh.posts("issues/40/comments")), 1)
        self.assertIn("culprit: `//crates/gx-scenario:dsl::ext_word_names_are_unique`: issue #40 (seen)", lines)

    def test_behind_a_failed_group_names_that_one_and_leaves_the_pull_request_alone(self):
        gh = Gh(ahead=[(821, "c1"), (901, "c2")], statuses={"c1": RED, "c2": RED})
        lines = run(gh)
        self.assertIn("culprit: run 7, group of #816: behind #821", lines)
        self.assertEqual(gh.posts("issues/816/comments"), [])
        self.assertIn("The group of #821 ahead failed first", gh.posts("issues/1000/comments")[0]["body"])

    def test_an_unsettled_group_ahead_makes_a_suspect(self):
        gh = Gh(ahead=[(821, "c1"), (901, "c2")], statuses={"c1": TMO, "c2": []})
        self.assertIn("culprit: run 7, group of #816: suspect", run(gh))
        self.assertIn("#821 (timeout), #901 (none)", gh.posts("issues/816/comments")[0]["body"])

    def test_waits_for_a_pending_group_ahead(self):
        gh = Gh(ahead=[(821, "c1")], statuses={"c1": [[("pending", "")], [("pending", "")], OK]})
        self.assertIn("culprit: run 7, group of #816: culprit", run(gh, wait=300))
        self.assertEqual(gh.polls, 3)
        gh = Gh(ahead=[(821, "c1")], statuses={"c1": [[("pending", "")]] * 50})
        self.assertIn("culprit: run 7, group of #816: suspect", run(gh, wait=60))
        self.assertEqual(gh.polls, 3)

    def test_a_run_that_will_be_re_run_is_left_alone(self):
        gh = Gh(log="lost the runner\n")
        self.assertIn("re-run once first", run(gh)[0])
        self.assertEqual(gh.sent, [])
        gh = Gh(log="gate: TIMEOUT test deadline (in step bazel-test)\n", run={"run_attempt": 2})
        self.assertIn("culprit: `test timeout`: issue #1000 (new)", run(gh))

    def test_not_a_failed_merge_group_run(self):
        for change in ({"event": "pull_request"}, {"conclusion": "cancelled"}, {"head_branch": "main"},
                       {"event": "schedule", "head_branch": "main"}, {"event": "workflow_dispatch", "head_branch": "main"}):
            gh = Gh(run=change)
            self.assertIn("nothing to do", run(gh)[0])
            self.assertEqual(gh.sent, [])

    def test_a_group_the_plan_job_refused_is_a_comment_and_no_issue(self):
        gh = Gh(jobs=[{"id": 4, "name": "plan", "conclusion": "failure"}], run={"run_attempt": 2},
                log="gate: FAIL solo: pipeline change #816 shares a merge group with #821\n")
        lines = run(gh)
        self.assertIn("refused by the plan job (FAIL solo: pipeline change #816 shares a merge group with #821)", lines[0])
        self.assertEqual(gh.posts("issues"), [])
        self.assertIn("`FAIL solo: pipeline change #816 shares a merge group with #821`", gh.posts("issues/816/comments")[0]["body"])

    def test_one_comment_per_run_on_the_pull_request(self):
        gh = Gh(comments=[{"body": "x " + culprit.M_RUN % "7"}])
        run(gh)
        self.assertEqual(gh.posts("issues/816/comments"), [])

    def test_a_cascade_files_at_most_six_issues(self):
        log = "FAIL: //crates/a:t (Exit 101)\n" + "".join("test t%d ... FAILED\n" % i for i in range(9)) + "gate: FAIL bazel-test\n"
        gh = Gh(log=log)
        lines = run(gh)
        self.assertEqual(len(gh.posts("issues")), culprit.MAX_ISSUES)
        self.assertIn("culprit: 3 more failing tests share the first issue's comment", lines)

    def test_two_reports_at_once_keep_the_older_issue(self):
        gh = Gh(log="FAIL: //crates/a:t (Exit 101)\ngate: FAIL bazel-test\n")
        real = gh.__call__

        def racing(args, stdin=None):
            out = real(args, stdin)
            if "--method" in args and args[-3].endswith("/issues") and len(gh.issues) == 1:
                gh.issues.insert(0, {"number": 990, "body": culprit.M_ISSUE % "//crates/a:t"})
            return out
        lines = culprit.report(culprit.Hub("o/r", racing), "7", 0)
        self.assertIn(("PATCH", "issues/1000", {"state": "closed", "state_reason": "not_planned"}), gh.sent)
        self.assertIn("culprit: `//crates/a:t`: issue #990 (seen)", lines)


if __name__ == "__main__":
    unittest.main()
