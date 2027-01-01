"""Tests for the gate's re-run decision (tools/ci/retry_decide.py) and for how a bazel-test step
whose failed tests all timed out is told apart from a failure (tools/static/test_times.py
--timed-out), on logs and build events written the way GitHub and Bazel write them.

    python3 -m unittest tools/ci/test_retry.py
"""
import json, os, subprocess, sys, tempfile, unittest

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
sys.path.insert(0, os.path.join(ROOT, "tools", "ci"))
from retry_decide import decide, main, replaced  # noqa: E402

# `gh run view --log-failed` lines: job, step, time, text.
PREFIX = "gate\tgate\t2026-11-29T10:00:%02d.0000000Z "
KILLED = [
    "== toolchain-pin [tier: hard]",
    "toolchain: python 3.12.16, node 24.22.3, bazelisk v1.30.0, valgrind 3.22.0 (min 3.22)",
    "== toolchain-pin: rc=0 1s",
    "== toolchain [tier: hard]",
    "##[error]The runner has received a shutdown signal. This can happen when the runner service is stopped, or a manually started runner is canceled.",
    "##[error]Process completed with exit code 143.",
]


def log(*lines):
    return "\n".join(PREFIX % i + line for i, line in enumerate(lines)) + "\n"


def timed_out(*results):
    """test_times.py --timed-out over build events holding these (label, status) test summaries."""
    with tempfile.NamedTemporaryFile("w", suffix=".json", dir=os.path.join(ROOT, ".spike"), delete=False) as f:
        f.write(json.dumps({"id": {"started": {}}, "started": {"uuid": "u"}}) + "\n")
        for label, status in results:
            summary = {"totalRunCount": 1} if status == "NO_STATUS" else {"overallStatus": status}
            f.write(json.dumps({"id": {"testSummary": {"label": label}}, "testSummary": summary}) + "\n")
    try:
        p = subprocess.run([sys.executable, os.path.join(ROOT, "tools", "static", "test_times.py"), "--timed-out", f.name],
                           capture_output=True, text=True, timeout=60)
    finally:
        os.remove(f.name)
    return p.returncode, p.stdout.strip()


class Retry(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        os.makedirs(os.path.join(ROOT, ".spike"), exist_ok=True)

    def test_a_cancelled_twin_of_the_same_second_replaces_nothing(self):
        # 2026-12-28, #7940: one push and one label event started two runs in one second.
        ran = {"databaseId": 52367960976, "headSha": "48", "createdAt": "2026-12-28T19:23:42Z", "conclusion": "failure"}
        twin = {**ran, "databaseId": 52367960658, "conclusion": "cancelled"}
        for other in (twin, {**twin, "databaseId": 52367960999}, {**twin, "createdAt": "2026-12-28T19:23:43Z"}):
            self.assertFalse(replaced([other, ran], ran["databaseId"]), other)
            self.assertFalse(replaced([ran, other], str(ran["databaseId"])), other)

    def test_a_later_run_replaces_the_older_one_only(self):
        old = {"databaseId": 1, "headSha": "48", "createdAt": "2026-12-28T19:23:42Z", "conclusion": "failure"}
        late = "2026-12-28T19:30:00Z"
        for new in ({**old, "databaseId": 2, "createdAt": late, "conclusion": ""},
                    {**old, "databaseId": 2, "createdAt": late, "headSha": "49", "conclusion": "cancelled"}):
            self.assertTrue(replaced([new, old], 1), new)
            self.assertFalse(replaced([new, old], 2), new)
        self.assertTrue(replaced([old], 7), "older than all that are listed")
        self.assertFalse(replaced([], 7))

    def test_the_command_line_reads_the_runs(self):
        run = {"databaseId": 1, "headSha": "48", "createdAt": "2026-12-28T19:23:42Z", "conclusion": "failure"}
        newer = {**run, "databaseId": 2, "headSha": "49", "createdAt": "2026-12-28T19:30:00Z"}
        script = os.path.join(ROOT, "tools", "ci", "retry_decide.py")
        with tempfile.TemporaryDirectory(dir=os.path.join(ROOT, ".spike")) as d:
            logs, runs = os.path.join(d, "failed.log"), os.path.join(d, "runs.json")
            with open(logs, "w") as f:
                f.write(log("gate: TIMEOUT //crates/gx-a:slow"))
            for listed, attempt, want in (([run], "1", "rerun:"), ([newer, run], "1", "skip: a newer"), ([run], "2", "skip: attempt")):
                with open(runs, "w") as f:
                    json.dump(listed, f)
                p = subprocess.run([sys.executable, script, "failure", attempt, "pull_request", logs, "--runs", runs, "1"],
                                   capture_output=True, text=True, timeout=60)
                self.assertEqual(p.returncode, 0, p.stderr)
                self.assertTrue(p.stdout.startswith(want), p.stdout)
        self.assertEqual(main(["failure", "1", "pull_request", logs, "--runs"]), 2)

    def test_killed_without_a_verdict_is_rerun(self):
        # A runner restart SIGTERMed the job 30 s in: exit 143, no verdict line.
        verdict, why = decide("failure", "1", "pull_request", log(*KILLED))
        self.assertEqual(verdict, "rerun", why)

    def test_only_a_timed_out_test_is_a_timeout_and_rerun(self):
        rc, tests = timed_out(("//crates/gx-a:fast", "PASSED"), ("//crates/gx-a:slow", "TIMEOUT"))
        self.assertEqual((rc, tests), (0, "//crates/gx-a:slow"))
        verdict, why = decide("failure", "1", "pull_request", log("gate: total 900s", "gate: TIMEOUT " + tests))
        self.assertEqual((verdict, why), ("rerun", "gate: TIMEOUT //crates/gx-a:slow"))

    def test_a_timeout_with_an_assertion_failure_fails_and_is_skipped(self):
        rc, _ = timed_out(("//crates/gx-a:slow", "TIMEOUT"), ("//crates/gx-a:wrong", "FAILED"))
        self.assertEqual(rc, 1)
        verdict, _ = decide("failure", "1", "pull_request", log("== bazel-test: rc=3 400s", "gate: FAIL bazel-test"))
        self.assertEqual(verdict, "skip")

    def test_a_second_attempt_is_skipped(self):
        self.assertEqual(decide("failure", "2", "pull_request", log("gate: TIMEOUT //crates/gx-a:slow"))[0], "skip")
        self.assertEqual(decide("failure", "2", "pull_request", log(*KILLED))[0], "skip")

    def test_the_queue_is_rerun_like_a_pull_request(self):
        self.assertEqual(decide("failure", "1", "merge_group", log(*KILLED))[0], "rerun")
        self.assertEqual(decide("failure", "1", "merge_group", log("gate: FAIL clippy"))[0], "skip")

    def test_a_scheduled_or_hand_run_on_main_is_rerun_like_a_pull_request(self):
        for event in ("schedule", "workflow_dispatch"):
            self.assertEqual(decide("failure", "1", event, log(*KILLED))[0], "rerun")
            self.assertEqual(decide("cancelled", "1", event, log(*KILLED))[0], "rerun")
            self.assertEqual(decide("failure", "1", event, log("gate: FAIL bench-regress"))[0], "skip")
            self.assertEqual(decide("failure", "2", event, log(*KILLED))[0], "skip")

    def test_a_group_the_queue_discarded_is_not_rerun(self):
        self.assertEqual(decide("cancelled", "1", "merge_group", "")[0], "skip")
        self.assertEqual(decide("failure", "1", "merge_group", log(*KILLED), superseded=True)[0], "skip")

    def test_one_fail_among_timeouts_is_not_rerun(self):
        many = log("gate: TIMEOUT test 1/2 deadline (in step bazel-test)", "gate: FAIL ratchet",
                   "gate: TIMEOUT bench deadline (in step bench-regress)")
        verdict, why = decide("failure", "1", "merge_group", many)
        self.assertEqual((verdict, why), ("skip", "gate: FAIL ratchet"))

    def test_many_timeouts_and_no_fail_are_rerun(self):
        many = log("gate: TIMEOUT static deadline (in step web-client)", "gate: TIMEOUT //crates/gx-a:slow")
        self.assertEqual(decide("failure", "1", "merge_group", many)[0], "rerun")

    def test_a_job_without_a_verdict_among_passes_is_rerun(self):
        self.assertEqual(decide("failure", "1", "pull_request", log("gate: PASS", *KILLED))[0], "rerun")

    def test_a_superseded_run_is_skipped(self):
        self.assertEqual(decide("cancelled", "1", "pull_request", "", superseded=True)[0], "skip")
        self.assertEqual(decide("success", "1", "pull_request", log("gate: PASS"))[0], "skip")


if __name__ == "__main__":
    unittest.main()
