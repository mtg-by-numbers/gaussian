"""tools/static/onesource.py on made-up trees: each count that rises fails; a fall and a move pass."""
import contextlib
import io
import os
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import onesource  # noqa: E402

F = "crates/gx-front/src/lower/"
L = F + "lanes/a.rs"
M = "crates/gx-compile/tests/member_check.rs"
C = "crates/gx-core/src/control/"
BODY = "fn same() {\n    one();\n    two();\n}\n"
TREE = {
    L: "fn a() {}\n",
    F + "mod.rs": "fn m() {}\n",
    M: "const DEFAULTS: [&str; 1] = [];\nfn same_meaning() {\n    a => 1,\n}\n",
    C + "pay.rs": "fn p() {}\n",
    "crates/gx-compile/src/lib.rs": "\n",
}
# count name -> the files a change rewrites to raise it
RAISES = {
    "lane files": {F + "lanes/b.rs": ""},
    "lines in lane files": {L: "fn a() {}\n\n"},
    "KINDS lists": {F + "mod.rs": "const NEW_KINDS: () = ();\n"},
    "exempt functions": {F + "mod.rs": "fn is_exempt() {}\n"},
    "consume(": {F + "mod.rs": "consume(x)\n"},
    "read_rewritten(": {F + "mod.rs": "read_rewritten(x)\n"},
    "Value::Obj( by hand": {F + "mod.rs": "Value::Obj(x)\n"},
    "thread_local!": {F + "mod.rs": "thread_local! {}\n"},
    "same function twice": {F + "mod.rs": BODY, F + "other.rs": BODY},
    "member check accept lists": {M: "const DEFAULTS: [&str; 2] = [];\nfn same_meaning() {\n    a => 1,\n}\n"},
    "pay: part kinds named in gx-core": {C + "pay.rs": "leg::MANA\n"},
    "pay: condition codes in payment files": {C + "pay.rs": "static_cond::ALWAYS\n"},
    'pay: "can it be paid" functions': {C + "pay.rs": "fn can_pay_it() {}\n"},
}


class Repo:
    def __init__(self, path):
        self.path = path
        self.git("init", "-q", "-b", "main")

    def git(self, *args):
        return subprocess.run(["git", "-C", self.path, "-c", "user.name=t", "-c", "user.email=t@t", *args],
                              check=True, capture_output=True, text=True).stdout.strip()

    def commit(self, changes):
        for name, text in changes.items():
            path = os.path.join(self.path, name)
            if text is None:
                os.remove(path)
                continue
            os.makedirs(os.path.dirname(path), exist_ok=True)
            with open(path, "w") as fh:
                fh.write(text)
        self.git("add", "-A")
        self.git("commit", "-q", "--allow-empty", "-m", "c")
        return self.git("rev-parse", "HEAD")


def run(tree, *args, env=None):
    out = io.StringIO()
    with contextlib.redirect_stdout(out):
        rc = onesource.main(["--tree", tree, *args], env=env or {})
    return rc, out.getvalue()


class OneSource(unittest.TestCase):
    @contextlib.contextmanager
    def repo(self, start=TREE):
        with tempfile.TemporaryDirectory() as d:
            repo = Repo(d)
            yield repo, repo.commit(start)

    def test_each_count_that_rises_fails_and_names_the_file(self):
        with self.repo() as (repo, base):
            names = set(onesource.count(repo.path, base)[0])
        self.assertEqual(set(RAISES), names, "a case for every count")
        for name, changes in RAISES.items():
            with self.subTest(name), self.repo() as (repo, base):
                repo.commit(changes)
                rc, out = run(repo.path, "--base", base)
                self.assertEqual(rc, 1, out)
                self.assertRegex(out, r"FAIL: `%s` rose, \d+ -> \d+" % onesource.re.escape(name))
                self.assertIn("    %s: " % sorted(changes)[0], out)
                self.assertIn("fold it into the one place", out)

    def test_a_fall_and_a_move_pass(self):
        start = dict(TREE, **{F + "mod.rs": "consume(a)\nconsume(b)\n"})
        with self.repo(start) as (repo, base):
            repo.commit({F + "mod.rs": "consume(a)\n"})
            self.assertEqual(run(repo.path, "--base", base)[0], 0)
            repo.commit({F + "mod.rs": None, F + "moved.rs": "consume(a)\nconsume(b)\n",
                         L: None, F + "lanes/z.rs": "fn a() {}\n"})
            rc, out = run(repo.path, "--base", base)
            self.assertEqual(rc, 0, out)

    def test_a_base_that_cannot_be_read_fails(self):
        with self.repo() as (repo, _):
            rc, out = run(repo.path, "--base", "0" * 40)
            self.assertEqual(rc, 1)
            self.assertIn("cannot be read, so nothing was compared", out)
            self.assertEqual(run(repo.path, env={"GATE_MODE": "pr"})[0], 1, "a pull request with no base")

    def test_without_a_base_the_counts_are_printed(self):
        with self.repo() as (repo, _):
            rc, out = run(repo.path, "--base", "")
            self.assertEqual(rc, 0)
            self.assertIn("nothing to compare", out)
            self.assertIn("lane files", out)

    def test_in_ci_the_base_is_the_merged_main_tip(self):
        """CI's checkout is the merge of the pull request into main with no history: what main gained since the
        pull request started is not the pull request's."""
        with self.repo() as (repo, start):
            repo.git("checkout", "-q", "-b", "pr")
            repo.commit({"x": "1"})
            repo.git("checkout", "-q", "main")
            repo.commit(RAISES["consume("])
            repo.git("merge", "-q", "--no-ff", "-m", "merge", "pr")
            with tempfile.TemporaryDirectory() as d:
                shallow = os.path.join(d, "c")
                subprocess.run(["git", "clone", "-q", "--depth=1", "file://" + repo.path, shallow], check=True)
                rc, out = run(shallow, "--base", start, env={"GITHUB_EVENT_NAME": "pull_request"})
                self.assertEqual(rc, 0, out)
                rc, out = run(shallow, "--base", start)
                self.assertEqual(rc, 1, "with no history and no merge to read, no pass")
                self.assertIn("cannot be read", out)


class History(unittest.TestCase):
    """The range the audit read: eight counts rose. Skips where the commits are absent (CI's checkout)."""

    def test_the_audited_range_fails_on_eight_counts(self):
        root = onesource.ROOT
        for rev in ("d6fea0dbd54", "e4d0247170"):
            if subprocess.run(["git", "-C", root, "cat-file", "-e", rev + "^{commit}"],
                              capture_output=True).returncode != 0:
                self.skipTest("no history")
        # Count by count, not through `merge_base`: a runner can hold both commits and not what lies between.
        before, after = (onesource.count(root, rev)[0] for rev in ("d6fea0dbd54", "e4d0247170"))
        self.assertEqual([(name, str(old), str(now)) for name, old, now, _ in onesource.rises(before, after)], [
            ("lines in lane files", "23966", "25773"), ("consume(", "62", "77"), ("read_rewritten(", "187", "203"),
            ("Value::Obj( by hand", "829", "899"), ("member check accept lists", "19", "26"),
            ("pay: part kinds named in gx-core", "710", "758"), ("pay: condition codes in payment files", "0", "2"),
            ('pay: "can it be paid" functions', "164", "171")])


if __name__ == "__main__":
    unittest.main()
