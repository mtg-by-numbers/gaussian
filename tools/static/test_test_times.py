"""Tests for tools/static/test_times.py: durations from build events, the 60% limit, the waiver list,
and --strict (the pull request check) against the report (the merge group).

    python3 -m unittest tools/static/test_test_times.py
"""
import contextlib
import io
import json
import os
import shutil
import sys
import tempfile
import unittest
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
import test_times as tt  # noqa: E402

GAME = "//crates/gx-policy:game"


def result(label, secs, shard=1, attempt=1, local=False, remote=False, millis=True):
    body = {"status": "PASSED", "executionInfo": {"cachedRemotely": True} if remote else {"strategy": "linux-sandbox"}}
    if millis:
        body["testAttemptDurationMillis"] = str(int(secs * 1000))
    else:
        body["testAttemptDuration"] = f"{secs:.3f}s"
    if local:
        body["cachedLocally"] = True
    return {"id": {"testResult": {"label": label, "run": 1, "shard": shard, "attempt": attempt}}, "testResult": body}


def summary(label, status="PASSED"):
    return {"id": {"testSummary": {"label": label}}, "testSummary": {"overallStatus": status}}


class Scratch(unittest.TestCase):
    def setUp(self):
        d = os.path.join(ROOT, ".spike")
        os.makedirs(d, exist_ok=True)
        self.dir = tempfile.mkdtemp(prefix="test-times-", dir=d)
        self.addCleanup(shutil.rmtree, self.dir)

    def write(self, name, text):
        path = os.path.join(self.dir, name)
        with open(path, "w", encoding="utf-8") as f:
            f.write(text)
        return path

    def bep(self, *evs):
        return self.write("bep.json", "".join(json.dumps(e) + "\n" for e in evs))


class Durations(Scratch):
    def test_only_executed_attempts_count_and_the_longest_wins(self):
        path = self.bep(result("//a:x", 12.5), result("//a:x", 40, shard=2), result("//a:x", 30, attempt=2),
                        result("//a:cached", 0.02, local=True), result("//a:remote", 0.5, remote=True),
                        result("//a:new", 7.25, millis=False), summary("//a:x"))
        self.assertEqual(tt.durations(path), {"//a:x": 40.0, "//a:new": 7.25})


class Judge(unittest.TestCase):
    T = {GAME: "moderate", "//a:short": "short", "//a:long": "long"}

    def test_the_12_04_slowdown_fails(self):
        listed, slow = tt.judge({GAME: 261}, self.T, {})
        self.assertEqual([x[1] for x in listed], [GAME])
        ((secs, label, name, why),) = slow
        self.assertEqual((secs, label, name), (261, GAME, "moderate"))
        self.assertIn("87% of its timeout; the limit is 60%, 180s", why)

    def test_the_limit_is_sixty_percent_and_half_is_only_listed(self):
        listed, slow = tt.judge({GAME: 180, "//a:short": 36.5, "//a:long": 451}, self.T, {})
        self.assertEqual(sorted(x[1] for x in listed), sorted([GAME, "//a:long", "//a:short"]))
        self.assertEqual([x[1] for x in slow], ["//a:short"])
        self.assertEqual(tt.judge({GAME: 149}, self.T, {}), ([], []))

    def test_a_waiver_holds_up_to_its_ceiling_only(self):
        self.assertEqual(tt.judge({GAME: 232}, self.T, {GAME: 250})[1], [])
        ((_, _, _, why),) = tt.judge({GAME: 261}, self.T, {GAME: 250})[1]
        self.assertIn("over its waiver's 250s", why)

    def test_a_timed_out_or_unknown_test_is_left_to_the_timeout_path(self):
        self.assertEqual(tt.judge({GAME: 300, "//x:gone": 999}, self.T, {}, skip={GAME}), ([], []))


class Waivers(Scratch):
    def test_the_checked_in_list_parses_and_waives_the_game_test_below_the_12_04_slowdown(self):
        w = tt.waivers()
        self.assertIn(GAME, w)
        self.assertLess(w[GAME], 258, "the 12-04 slowdown (258-261s) must still fail")

    def test_a_malformed_line_is_an_error(self):
        path = self.write("w.txt", "# c\n\n//a:x 30 why #1\n")
        self.assertEqual(tt.waivers(path), {"//a:x": 30})
        with self.assertRaises(ValueError):
            tt.waivers(self.write("bad.txt", "//a:x thirty why\n"))
        with self.assertRaises(ValueError):
            tt.waivers(self.write("bad2.txt", "//a:x 30\n"))


class Strict(Scratch):
    def run_report(self, strict, *evs, waived=None, ci=True):
        path = self.bep(*evs)
        out = io.StringIO()
        with mock.patch.object(tt, "timeouts", lambda: {GAME: "moderate", "//a:fast": "short"}), \
                mock.patch.object(tt, "waivers", lambda: waived or {}), \
                mock.patch.dict(os.environ, {"CI": "true" if ci else "false"}), contextlib.redirect_stdout(out):
            rc = tt.report(path, strict=strict)
        return rc, out.getvalue()

    def test_strict_fails_and_names_the_test(self):
        rc, out = self.run_report(True, result(GAME, 261), result("//a:fast", 1), summary(GAME))
        self.assertEqual(rc, 1)
        self.assertIn(f"test-times: SLOW {GAME} 261s of 300s", out)
        self.assertIn("split it or speed it up; a slowdown from this PR is reverted, not split", out)
        self.assertIn("::error title=slow test::" + GAME, out)
        self.assertIn("[tier: hard]", out)

    def test_the_merge_group_only_reports(self):
        rc, out = self.run_report(False, result(GAME, 261))
        self.assertEqual(rc, 0)
        self.assertIn("::warning title=slow test::" + GAME, out)
        self.assertIn("[tier: report]", out)

    def test_a_cached_result_never_fails(self):
        rc, out = self.run_report(True, result(GAME, 261, local=True), result(GAME, 290, remote=True))
        self.assertEqual(rc, 0, out)

    def test_a_waived_test_under_its_ceiling_passes(self):
        self.assertEqual(self.run_report(True, result(GAME, 232), waived={GAME: 250})[0], 0)
        self.assertEqual(self.run_report(True, result(GAME, 261), waived={GAME: 250})[0], 1)

    def test_a_timed_out_test_is_not_also_slow(self):
        rc, out = self.run_report(True, result(GAME, 300), summary(GAME, "TIMEOUT"))
        self.assertEqual(rc, 0, out)
        self.assertIn(f"test-times: TIMEOUT {GAME}", out)

    def test_a_test_this_run_did_not_execute_is_never_judged(self):
        # A self-hosted runner keeps bazel-testlogs between jobs: a test.xml there from another job (203s,
        # or a 300s timeout) must not count. Only this run's testResult events do, and bazel-testlogs is
        # never read: bazel is called for the timeouts query alone.
        calls = []
        with mock.patch.object(tt, "bazel", lambda *a: calls.append(a) or ""):
            rc, out = self.run_report(True, summary(GAME), result("//a:fast", 1))
        self.assertEqual((rc, calls), (0, []), out)
        self.assertIn("0 of 1 executed tests", out)

    def test_unreadable_build_events_fail_only_strict(self):
        for strict, want in ((True, 1), (False, 0)):
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                self.assertEqual(tt.report(os.path.join(self.dir, "missing.json"), strict=strict), want)


if __name__ == "__main__":
    unittest.main()
