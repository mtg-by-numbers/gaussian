"""Tests for tools/static/defects.py: the three bad outcomes, the 72-hour bound, the verdict, and a
report over a throwaway repository.

    python3 -m unittest tools/static/test_defects.py
"""
import os
import subprocess
import sys
import tempfile
import unittest
from contextlib import redirect_stdout
from io import StringIO

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import defects  # noqa: E402

H = 3600


def row(pr, t, subject, body="", sha=None):
    return {"pr": pr, "sha": sha or f"{pr:040x}", "time": t, "subject": subject, "text": subject + "\n\n" + body}


class Outcomes(unittest.TestCase):
    def test_revert_by_subject_and_by_sha(self):
        rows = [row(1, 0, "a (#1)"), row(2, H, "b (#2)", sha="ab" * 20),
                row(3, 200 * H, 'Revert "a (#1)" (#3)'),
                row(4, 300 * H, "undo b (#4)", "This reverts commit abababab.")]
        bad = defects.outcomes(rows)
        self.assertEqual(bad[1], {"reverted": 3})
        self.assertEqual(bad[2], {"reverted": 4})
        self.assertNotIn(3, bad)  # its own number in the subject is not a revert of itself

    def test_broke_main_has_no_time_bound(self):
        rows = [row(1, 0, "a (#1)"), row(2, 500 * H, "gate fix (#2)", "main has been red since #1.")]
        self.assertEqual(defects.outcomes(rows), {1: {"red": 2}})

    def test_fix_within_72_hours_only(self):
        rows = [row(1, 0, "a (#1)"), row(2, 0, "b (#2)"),
                row(3, 72 * H, "core: fixes the pick #1 left out (#3)"),
                row(4, 73 * H, "core: fixes #2's count (#4)")]
        self.assertEqual(defects.outcomes(rows), {1: {"fix72": 3}})

    def test_part_of_and_unknown_numbers_are_not_fixes(self):
        rows = [row(1, 0, "a (#1)"), row(2, H, "fix the rest (#2)", "Fixes the last case, Part of #1; fixes #999.")]
        self.assertEqual(defects.outcomes(rows), {})


class Judge(unittest.TestCase):
    def g(self, prs, bad):
        return {"prs": prs, "bad": bad, "rate": bad / prs if prs else 0.0}

    def test_verdicts(self):
        self.assertEqual(defects.judge(self.g(20, 2), self.g(1000, 50)), ("BACK-TO-750", 2.0))
        self.assertEqual(defects.judge(self.g(40, 3), self.g(1000, 50)), ("HOLD", 1.5))
        self.assertEqual(defects.judge(self.g(19, 19), self.g(1000, 50)), ("TOO-FEW", None))
        self.assertEqual(defects.judge(self.g(40, 3), self.g(1000, 0)), ("TOO-FEW", None))

    def test_wilson(self):
        lo, hi = defects.wilson(5, 100)
        self.assertAlmostEqual(lo, 0.0215, places=3)
        self.assertAlmostEqual(hi, 0.1118, places=3)
        self.assertEqual(defects.wilson(0, 0), (0.0, 0.0))


class Report(unittest.TestCase):
    """Five squash commits on main; the window (3 days ending 72 h before the tip) holds the first three."""

    def git(self, *args, env=None):
        return subprocess.run(["git", *args], cwd=self.root, capture_output=True, text=True, check=True,
                              env=env).stdout.strip()

    def commit(self, subject, body, day, lines):
        path = os.path.join(self.root, "crates/a/src/x.rs")
        with open(path, "a") as f:
            f.write("".join(f"// {subject} {i}\n" for i in range(lines)))
        self.git("add", "-A")
        when = f"@{1_700_000_000 + day * 86400} +0000"
        env = dict(os.environ, GIT_AUTHOR_DATE=when, GIT_COMMITTER_DATE=when)
        self.git("commit", "-q", "-m", subject, "-m", body or "-", env=env)

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = self.tmp.name
        self.git("init", "-q", "-b", "main")
        self.git("config", "user.email", "t@t")
        self.git("config", "user.name", "t")
        os.makedirs(os.path.join(self.root, "crates/a/src"))
        self.commit("init", "", 0, 1)
        self.commit("big (#1)", "", 1, 800)
        self.commit("small (#2)", "", 2, 10)
        self.commit("small fix (#3)", "Fixes the count #1 left out.", 3, 5)
        self.commit("later (#4)", "", 4, 5)
        self.commit("tip (#5)", "", 6, 5)

    def tearDown(self):
        self.tmp.cleanup()

    def test_report(self):
        res = defects.report(self.root, "main", 3)
        self.assertEqual(res["prs"], 3)  # #1, #2 and #3: #4 and #5 are inside the last 72 h
        self.assertEqual((res["over"]["prs"], res["over"]["bad"]), (1, 1))
        self.assertEqual((res["base"]["prs"], res["base"]["bad"]), (2, 0))
        self.assertEqual(res["verdict"], "TOO-FEW")
        self.assertEqual(res["bad"], [{"pr": 1, "prod": 800, "fix72": 3}])
        out = defects.render(res)
        self.assertIn("bad #1 (800 production lines): fix72 by #3", out)
        self.assertIn("defects: TOO-FEW", out)
        self.assertIn("a lower bound", out)

    def test_pull_request_texts(self):
        """A squash message that cut the body: the PR's own text names the culprit."""
        res = defects.report(self.root, "main", 3, texts={2: "small\n\nRed since #1: the gate fails."})
        self.assertEqual(res["bad"], [{"pr": 1, "prod": 800, "fix72": 2, "red": 2}])  # the first fix is #2 now
        self.assertNotIn("a lower bound", defects.render(res))

    def test_fetched_texts_and_a_failed_fetch(self):
        asked = []
        res = defects.report(self.root, "main", 3, texts=lambda n: asked.append(n) or {2: "small\n\n#1 broke main"})
        self.assertEqual(asked, [506])  # the six commits since the window opened, and the margin
        self.assertEqual(res["bad"][0]["red"], 2)

        def fail(n):
            raise RuntimeError("no network")
        with redirect_stdout(StringIO()) as out:
            res = defects.report(self.root, "main", 3, texts=fail)
        self.assertIn("no PR texts (no network)", out.getvalue())
        self.assertIn("a lower bound", defects.render(res))

    def test_since_floor(self):
        res = defects.report(self.root, "main", 3, since=1_700_000_000 + 2 * 86400)
        self.assertEqual(res["prs"], 2)  # #2 and #3; #1 merged before the floor
        self.assertEqual(res["bad"], [])


if __name__ == "__main__":
    unittest.main()
