"""Tests for the pipeline-changes-land-alone step (tools/ci/solo.py), on a fake API.

    python3 -m unittest tools/ci/test_solo.py
"""
import contextlib
import io
import os
import sys
import unittest
from unittest import mock

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import retry_decide  # noqa: E402
import solo  # noqa: E402

CODE, FLOW, TOOL = ["crates/gx-core/src/act.rs"], ["docs/x.md", ".github/workflows/gate.yml"], ["tools/ci/shard.py"]


class Api:
    """`states` is one list of (number, files) per poll: the commits main lacks, oldest first.
    The last state repeats. A commit's sha is `c<number>`."""

    def __init__(self, *states):
        self.states, self.polls, self.files, self.asked = list(states), 0, {}, []
        for st in states:
            for n, files in st or []:
                self.files["c%d" % n] = files

    def __call__(self, path):
        self.asked.append(path)
        if "/compare/" in path:
            st = self.states[min(self.polls, len(self.states) - 1)]
            self.polls += 1
            if st is None:
                return None
            return [{"commits": [{"sha": "c%d" % n, "commit": {"message": "change (#%d)\n\nbody" % n}} for n, _ in st]}]
        sha = path.rsplit("/", 1)[1]
        files = self.files[sha]
        half = len(files) // 2  # two pages, as a commit with many files comes
        return [{"files": [{"filename": f} for f in files[:half]]}, {"files": [{"filename": f} for f in files[half:]]}]


class Clock:
    """A clock the fake sleep moves; each read of it costs `tick` seconds."""

    def __init__(self, tick=0):
        self.now, self.tick, self.naps = 1000.0, tick, 0

    def __call__(self):
        self.now += self.tick
        return self.now

    def sleep(self, s):
        self.naps += 1
        self.now += s


def decide(api, wait=0, attempt=1, tick=0):
    clock = Clock(tick)
    out = solo.decide(solo.Group("o/r", "main", "head", api), wait, attempt, clock.sleep, clock)
    return out + (clock.naps,)


class Paths(unittest.TestCase):
    def test_pipeline_paths(self):
        for p in (".github/workflows/gate.yml", ".github/dependabot.yml", "tools/ci/solo.py", "tools/ci/fixtures/x.sh", "tools/gate.sh"):
            self.assertTrue(solo.is_pipeline(p), p)
        for p in ("tools/gate.sh.md", "tools/static/workflows.py", "tools/cinema/x.py", "crates/gx-core/src/act.rs", "docs/.github/x"):
            self.assertFalse(solo.is_pipeline(p), p)


class Decide(unittest.TestCase):
    def test_a_lone_pipeline_change_passes_at_once(self):
        api = Api([(903, FLOW)])
        self.assertEqual(decide(api, wait=240)[0::2], ("ok", 0))
        self.assertEqual(len(api.asked), 1)  # one commit: its files are never read

    def test_an_ordinary_group_passes(self):
        self.assertEqual(decide(Api([(1, CODE), (2, CODE), (3, CODE)]), wait=240)[0::2], ("ok", 0))
        self.assertEqual(decide(Api([]))[0], "ok")

    def test_a_pipeline_change_behind_others_fails_without_a_wait(self):
        state, msg, _ = decide(Api([(1, CODE), (2, CODE), (903, FLOW)]), wait=0)
        self.assertEqual(state, "fail")
        self.assertEqual(msg, "solo: pipeline change #903 shares a merge group with #1, #2")

    def test_a_group_behind_a_pipeline_change_is_mixed_too(self):
        state, msg, _ = decide(Api([(903, TOOL), (4, CODE)]), wait=0, attempt=2)
        self.assertEqual((state, msg), ("fail", "solo: pipeline change #903 shares a merge group with #4"))

    def test_two_pipeline_changes_do_not_share_a_group(self):
        state, msg, _ = decide(Api([(903, FLOW), (905, TOOL)]), wait=0)
        self.assertEqual((state, msg), ("fail", "solo: pipeline change #903, #905 shares a merge group with another pipeline change"))

    def test_it_waits_for_the_pull_requests_ahead_to_merge(self):
        api = Api([(1, CODE), (2, CODE), (903, FLOW)], [(2, CODE), (903, FLOW)], [(903, FLOW)])
        self.assertEqual(decide(api, wait=240)[0::2], ("ok", 2))
        self.assertEqual(len([a for a in api.asked if "/commits/" in a]), 3)  # each commit's files read once

    def test_a_group_behind_waits_for_the_pipeline_change_to_merge(self):
        api = Api([(903, FLOW), (4, CODE)], [(903, FLOW), (4, CODE)], [(4, CODE)])
        self.assertEqual(decide(api, wait=240)[0::2], ("ok", 2))

    def test_still_mixed_is_a_retry_first_and_a_failure_after(self):
        api = Api([(1, CODE), (903, FLOW)])
        self.assertEqual(decide(api, wait=60, attempt=1)[0::2], ("retry", 3))
        self.assertEqual(decide(api, wait=60, attempt=2)[0::2], ("fail", 3))

    def test_slow_reads_count_against_the_wait(self):
        self.assertEqual(decide(Api([(1, CODE), (903, FLOW)]), wait=60, attempt=2, tick=15)[0::2], ("fail", 2))

    def test_an_unreadable_group_is_never_passed(self):
        self.assertEqual(decide(Api(None), wait=0)[0], "fail")
        api = Api([(1, CODE), (2, CODE)])
        self.assertEqual(decide(lambda path: None if path.endswith("/c2") else api(path), wait=0)[1],
                         "solo: pipeline change #2 shares a merge group with #1")


class Main(unittest.TestCase):
    ENV = {"GITHUB_REPOSITORY": "o/r", "HEAD_SHA": "head", "BASE_REF": "refs/heads/main", "RUN_URL": "u", "SOLO_WAIT": "0"}

    def run_main(self, api, **env):
        out = io.StringIO()
        with mock.patch.object(solo, "post") as post, contextlib.redirect_stdout(out):
            clock = Clock()
            rc = solo.main({**self.ENV, **env}, api, clock.sleep, clock)
        return rc, out.getvalue(), post

    def test_a_failure_posts_the_gate_status_and_the_verdict_line(self):
        rc, out, post = self.run_main(Api([(1, CODE), (903, FLOW)]))
        self.assertEqual(rc, 1)
        self.assertIn("gate: FAIL solo: pipeline change #903 shares a merge group with #1", out)
        post.assert_called_once_with(["gate"], "failure", "FAIL solo: pipeline change #903 shares a merge group with #1", "head", "o/r", "u")

    def test_a_lone_change_posts_nothing(self):
        rc, out, post = self.run_main(Api([(903, FLOW)]))
        self.assertEqual((rc, out), (0, "solo: ok, the group holds no pipeline change beside another pull request\n"))
        post.assert_not_called()

    def test_the_first_attempt_ends_as_a_timeout_for_retry(self):
        rc, out, post = self.run_main(Api([(1, CODE), (903, FLOW)]), SOLO_WAIT="40", GITHUB_RUN_ATTEMPT="1")
        self.assertEqual(rc, 1)
        self.assertIn("gate: TIMEOUT solo: pipeline change #903 shares a merge group with #1; waited 40s", out)
        self.assertNotIn("gate: FAIL", out)
        post.assert_not_called()
        self.assertEqual(retry_decide.decide("failure", "1", "merge_group", out)[0], "rerun")


if __name__ == "__main__":
    unittest.main()
