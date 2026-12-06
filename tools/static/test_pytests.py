"""Tests for tools/static/pytests.py: which test files it leaves to itself."""
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pytests  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
FILES = ["tools/a/test_x.py", "tools/a/test_y.py", "tools/b/test_x.py", "ops/test_z.py"]


class Named(unittest.TestCase):
    def test_literal_path(self):
        got = pytests.named("step s python3 -m unittest tools/a/test_x.py ops/test_z.py", FILES)
        self.assertEqual(got, {"tools/a/test_x.py", "ops/test_z.py"})

    def test_same_basename_is_not_confused(self):
        self.assertEqual(pytests.named("unittest tools/b/test_x.py", FILES), {"tools/b/test_x.py"})

    def test_glob(self):
        self.assertEqual(pytests.named("unittest tools/a/test_*.py", FILES), {"tools/a/test_x.py", "tools/a/test_y.py"})

    def test_nothing_named(self):
        self.assertEqual(pytests.named("step none true", FILES), set())


class Repo(unittest.TestCase):
    def test_fixtures_are_skipped(self):
        self.assertFalse([f for f in pytests.tracked(ROOT) if "/fixtures/" in f])

    def test_listed_files_are_not_rerun(self):
        # gate.sh names this file, so the discovery step must leave it alone.
        self.assertNotIn("tools/static/test_pytests.py", pytests.unlisted(ROOT))

    def test_covered_elsewhere_exists(self):
        for f in pytests.COVERED_ELSEWHERE:
            self.assertTrue(os.path.exists(os.path.join(ROOT, f)), f)


if __name__ == "__main__":
    unittest.main()
