"""Tests for tools/static/diffbudget.py.

    python3 -m unittest tools/static/test_diffbudget.py
"""
import io
import json
import os
import subprocess
import sys
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import diffbudget  # noqa: E402


def git(cwd, *args):
    p = subprocess.run(["git", *args], cwd=cwd, capture_output=True, text=True)
    if p.returncode != 0:
        raise AssertionError(f"git {' '.join(args)}: {p.stderr}")
    return p.stdout.strip()


class DiffBudgetTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.repo = Path(tmp.name)
        git(self.repo, "init", "-q", "-b", "main")
        self.write("crates/a/src/lib.rs", "pub fn keep() -> i32 {\n    1\n}\n")
        self.base = self.commit("base")

    def write(self, rel, text):
        p = self.repo / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(text, encoding="utf-8")

    def commit(self, msg):
        git(self.repo, "add", "-A")
        git(self.repo, "-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", msg)
        return git(self.repo, "rev-parse", "HEAD")

    def run_cli(self, *args, base=None):
        buf = io.StringIO()
        with redirect_stdout(buf):
            rc = diffbudget.main(["--root", str(self.repo), "--base", base or self.base, *args])
        return rc, buf.getvalue()

    def test_excludes_deletions_tests_scenarios_docs_and_pins(self):
        self.write("crates/a/src/lib.rs", "pub fn added() -> i32 {\n    42\n}\n")
        self.write("crates/a/src/extra.rs", "pub fn one() -> i32 {\n    1\n}\n")
        for rel, body in (
            ("crates/a/tests/int.rs", "fn t() { assert_eq!(1, 1); }\n"),
            ("crates/a/src/foo_tests.rs", "fn t2() {}\n"),
            ("crates/a/src/sub/tests.rs", "fn t3() {}\n"),
            ("scenarios/cr100.scn", "[game]\npass\n"),
            ("docs/guide.md", "# guide\ntext\n"),
            ("README.md", "# readme\n"),
            ("docs/hld/spec/bench-baseline.json", '{"rows": []}\n'),
            ("tools/static/test_fake.py", "x = 1\n"),
        ):
            self.write(rel, body)
        self.commit("mixed")
        rc, out = self.run_cli()
        self.assertEqual(rc, 0, out)
        self.assertIn("diffbudget: 5 net-new logic lines", out)
        for kept in ("crates/a/src/lib.rs", "crates/a/src/extra.rs"):
            self.assertIn(kept, out)
        for skipped in ("int.rs", "foo_tests.rs", "cr100.scn", "guide.md"):
            self.assertNotIn(skipped, out)

    def test_excludes_cfg_test_module(self):
        self.write("crates/a/src/calc.rs", (
            "pub fn prod(x: i32) -> i32 {\n    // #[cfg(test)] in comment\n    x + 1\n}\n"
            "#[cfg(test)]\n#[allow(unused)]\nmod tests {\n"
            '    fn brace() { let _ = "}"; }\n    fn check() { assert_eq!(super::prod(1), 2); }\n}\n'
        ))
        self.commit("cfg test")
        rc, out = self.run_cli("--json")
        self.assertEqual(rc, 0, out)
        data = json.loads(out)
        self.assertEqual((data["total"], data["files"]), (4, [{"path": "crates/a/src/calc.rs", "lines": 4}]))

    def test_excludes_moved_blocks_and_renames(self):
        moved = (
            "pub fn helper(items: &[i32]) -> i32 {\n    let mut total = 0;\n"
            "    for &v in items {\n        if v > 0 {\n            total += v * 2;\n        }\n    }\n    total\n}\n"
        )
        self.write("crates/a/src/a.rs", "pub fn stay() {}\n" + moved)
        self.write("crates/a/src/old.rs", "pub fn s() -> i32 {\n    1\n}\npub fn t() -> i32 {\n    2\n}\n")
        base2 = self.commit("seed")
        self.write("crates/a/src/a.rs", "pub fn stay() {}\n")
        self.write("crates/a/src/b.rs", "pub mod inner {\n" + "".join("    " + l for l in moved.splitlines(True)) + "}\n")
        os.remove(self.repo / "crates/a/src/old.rs")
        self.write("crates/a/src/renamed.rs", "pub fn s() -> i32 {\n    1\n}\npub fn t() -> i32 {\n    2\n}\npub fn e() -> i32 { 3 }\n")
        self.commit("move and rename")
        rc, out = self.run_cli("--json", base=base2)
        self.assertEqual(rc, 0)
        data = json.loads(out)
        self.assertEqual(data["total"], 3, data)
        self.assertGreaterEqual(data["moved"], 9, data)

    def test_always_exits_zero_over_budget(self):
        self.write("crates/a/src/big.rs", "".join(f"pub const C{i}: u32 = {i};\n" for i in range(10)))
        self.commit("over budget")
        rc, out = self.run_cli("--budget", "5", "--json")
        self.assertEqual(rc, 0)
        data = json.loads(out)
        self.assertEqual((data["total"], data["budget"], data["over"]), (10, 5, True))


if __name__ == "__main__":
    unittest.main()
