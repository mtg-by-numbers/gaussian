"""Tests for tools/static/hotspots.py: the HOT and WATCH thresholds, the registry mark, and the
counts of touching pull requests and conflicting main merges over a throwaway repository.

    python3 -m unittest tools/static/test_hotspots.py
"""
import os
import subprocess
import sys
import tempfile
import unittest
from collections import Counter
from contextlib import redirect_stdout
from io import StringIO

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import hotspots  # noqa: E402


def git(root, *args):
    return subprocess.run(["git", *args], cwd=root, capture_output=True, text=True, check=True).stdout.strip()


class Classify(unittest.TestCase):
    def test_thresholds(self):
        touched = Counter({"a.rs": 40, "b.rs": 39, "c.rs": 20, "d.rs": 19, "e.rs": 1})
        conf = Counter({"d.rs": 2, "e.rs": 3})
        got = [(lvl, f) for lvl, f, _, _ in hotspots.classify(touched, conf)]
        self.assertEqual(got, [("HOT", "a.rs"), ("HOT", "e.rs"), ("WATCH", "b.rs"), ("WATCH", "c.rs"), ("WATCH", "d.rs")])

    def test_nothing_below_watch(self):
        self.assertEqual(hotspots.classify(Counter({"a.rs": 19}), Counter({"a.rs": 1})), [])


class Registry(unittest.TestCase):
    def test_list_files(self):
        mods = "\n".join(f"mod m{i};" for i in range(15)) + "\npub use m1::x;\n" * 6
        self.assertTrue(hotspots.registry_like(mods))
        variants = "pub enum E {\n" + "".join(f"    V{i}(u8),\n" for i in range(30)) + "}\n"
        self.assertTrue(hotspots.registry_like(variants))

    def test_code_is_not(self):
        body = "fn f(x: u8) -> u8 {\n" + "".join(f"    let y{i} = x + {i};\n" for i in range(30)) + "    x\n}\n"
        self.assertFalse(hotspots.registry_like(body))
        self.assertFalse(hotspots.registry_like("mod a;\nmod b;\n"))  # too short to judge


class Report(unittest.TestCase):
    """main gets four squash commits `(#N)`; PR 2's branch merged main twice, once with a conflict."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        r = self.root = self.tmp.name
        git(r, "init", "-q", "-b", "main")
        git(r, "config", "user.email", "t@t")
        git(r, "config", "user.name", "t")
        os.makedirs(os.path.join(r, "crates/a/src"))
        self.write("crates/a/src/x.rs", "one\n")
        self.write("crates/a/src/y.rs", "y\n")
        self.commit("init")
        self.write("crates/a/src/x.rs", "main1\n")
        self.commit("first (#1)")
        base = git(r, "rev-parse", "HEAD")
        # PR 2's branch: edits x.rs; main moves x.rs (conflict) and y.rs (clean); the branch merges main twice.
        git(r, "checkout", "-q", "-b", "pr2")
        self.write("crates/a/src/x.rs", "branch\n")
        self.commit("pr2 work")
        git(r, "checkout", "-q", "main")
        self.write("crates/a/src/y.rs", "y2\n")
        self.commit("third (#3)")
        git(r, "checkout", "-q", "pr2")
        git(r, "merge", "-q", "--no-edit", "main")
        git(r, "checkout", "-q", "main")
        self.write("crates/a/src/x.rs", "main2\n")
        self.commit("fourth (#4)")
        git(r, "checkout", "-q", "pr2")
        subprocess.run(["git", "merge", "-q", "--no-edit", "main"], cwd=r, capture_output=True)
        self.write("crates/a/src/x.rs", "resolved\n")
        git(r, "commit", "-qam", "merge main")
        git(r, "update-ref", "refs/pull/2/head", "HEAD")
        git(r, "checkout", "-q", "main")
        self.write("crates/a/src/x.rs", "resolved\n")
        self.write("docs.md", "d\n")
        self.commit("second (#2)")
        self.assertTrue(base)

    def tearDown(self):
        self.tmp.cleanup()

    def write(self, path, text):
        with open(os.path.join(self.root, path), "w") as f:
            f.write(text)

    def commit(self, msg):
        git(self.root, "add", "-A")
        git(self.root, "commit", "-qm", msg)

    def test_counts(self):
        res = hotspots.report(self.root, "main", 14, hot=(3, 2), watch=(2, 1))
        self.assertEqual((res["prs"], res["branches"]), (4, 1))
        got = {f["path"]: (f["level"], f["prs"], f["conflicts"]) for f in res["files"]}
        self.assertEqual(got, {"crates/a/src/x.rs": ("HOT", 3, 1)})
        text = hotspots.render(res)
        self.assertIn("conflicts read from 1 of their branches", text)
        self.assertIn("1 hot (3+ PRs or 2+ conflicts", text)

    def test_no_branches_says_so(self):
        git(self.root, "update-ref", "-d", "refs/pull/2/head")
        res = hotspots.report(self.root, "main", 14, hot=(3, 2), watch=(2, 1))
        self.assertEqual(res["files"][0]["conflicts"], 0)
        self.assertIn("none found: run with --fetch", hotspots.render(res))

    def test_bad_ref_never_fails(self):
        out = StringIO()
        with redirect_stdout(out):
            self.assertEqual(hotspots.main(["--root", self.root, "--ref", "nope"]), 0)
        self.assertTrue(out.getvalue().startswith("hotspots: skipped (git show -s: fatal:"))


if __name__ == "__main__":
    unittest.main()
