"""Tests for tools/orch/prsize.py: what counts as a production line, and the verdict.

    python3 -m unittest tools/orch/test_prsize.py
"""
import os
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import prsize  # noqa: E402


def git(root, *args):
    return subprocess.run(["git", *args], cwd=root, capture_output=True, text=True, check=True).stdout.strip()


class Paths(unittest.TestCase):
    def test_production(self):
        for p in ("crates/a/src/lib.rs", "crates/a/src/x/y.rs", "crates/a/build.rs"):
            self.assertTrue(prsize.production(p), p)
        for p in ("crates/a/tests/t.rs", "crates/a/src/tests.rs", "crates/a/src/x_test.rs", "crates/a/benches/b.rs",
                  "crates/a/src/run/mutant/m.rs", "crates/a/examples/e.rs", "tools/x.rs", "crates/a/src/lib.py"):
            self.assertFalse(prsize.production(p), p)

    def test_docs_or_pins(self):
        for p in ("docs/x.md", "README.md", "tools/static/baseline/ratchet.txt", "Cargo.lock", "a/census.pins"):
            self.assertTrue(prsize.docs_or_pins(p), p)
        self.assertFalse(prsize.docs_or_pins("scenarios/a.scn"))

    def test_verdict(self):
        self.assertEqual(prsize.verdict(600, 2500)[0], "PASS")
        self.assertEqual(prsize.verdict(601, 10)[0], "WARN")
        self.assertIn("heavy review", prsize.verdict(10, 2501)[1])
        self.assertEqual(prsize.verdict(1001, 10)[0], "FAIL")
        self.assertEqual(prsize.verdict(1001, 10, cap=2000)[0], "WARN")


class Measure(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        r = self.root = self.tmp.name
        git(r, "init", "-q", "-b", "main")
        git(r, "config", "user.email", "t@t")
        git(r, "config", "user.name", "t")
        self.write("crates/a/src/t.rs", "".join(f"l{i}\n" for i in range(10)) + "#[cfg(test)]\nmod tests {\n"
                   + "".join(f"t{i}\n" for i in range(10)) + "}\n")
        self.base = self.commit()

    def tearDown(self):
        self.tmp.cleanup()

    def write(self, path, text):
        full = os.path.join(self.root, path)
        os.makedirs(os.path.dirname(full), exist_ok=True)
        with open(full, "w") as f:
            f.write(text)

    def commit(self):
        git(self.root, "add", "-A")
        git(self.root, "commit", "-qm", "c")
        return git(self.root, "rev-parse", "HEAD")

    def test_counts(self):
        path = os.path.join(self.root, "crates/a/src/t.rs")
        lines = open(path).read().split("\n")
        lines[2], lines[15] = "edited", "edited test"  # one production line, one inside the test module
        self.write("crates/a/src/t.rs", "\n".join(lines))
        self.write("crates/a/tests/big.rs", "x\n" * 50)
        self.write("crates/b/src/gen.rs", "// @generated\n" + "x\n" * 50)
        self.write("docs/d.md", "x\n" * 50)
        self.write("scenarios/s.scn", "x\n" * 7)
        head = self.commit()
        # t.rs: 2 changed lines (one -, one +) above the module; the module edit is a test line.
        self.assertEqual(prsize.measure(self.base, head, cwd=self.root), (2, 4 + 50 + 51 + 7))


if __name__ == "__main__":
    unittest.main()
