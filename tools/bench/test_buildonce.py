"""Tests for tools/bench/buildonce.py: the cache key, the cache hit (no build, no lock) and run.py's --bin."""
import os
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import buildonce  # noqa: E402


class BuildOnce(unittest.TestCase):
    def head(self):
        return subprocess.run(["git", "-C", buildonce.ROOT, "rev-parse", "HEAD"], capture_output=True, text=True).stdout.strip()

    def test_key_names_the_profile_and_is_stable(self):
        sha = self.head()
        if not sha:
            self.skipTest("no git checkout")
        k = buildonce.key_of(sha)
        self.assertTrue(k.endswith("-measured"))
        self.assertEqual(k, buildonce.key_of(sha))

    def test_a_published_binary_is_taken_without_building(self):
        sha = self.head()
        if not sha:
            self.skipTest("no git checkout")
        with tempfile.TemporaryDirectory() as cache:
            d = os.path.join(cache, buildonce.key_of(sha))
            os.makedirs(d)
            dest = os.path.join(d, "gx-bench")
            open(dest, "w").close()
            self.assertEqual(buildonce.ensure(sha, cache), dest)

    def test_prune_keeps_the_newest(self):
        with tempfile.TemporaryDirectory() as cache:
            os.makedirs(os.path.join(cache, "locks"))
            for i in range(6):
                d = os.path.join(cache, f"k{i}")
                os.makedirs(d)
                os.utime(d, (1000 + i, 1000 + i))
            buildonce.prune(cache, keep=2)
            self.assertEqual(sorted(os.listdir(cache)), ["k4", "k5", "locks"])

    def test_run_py_takes_a_binary_and_skips_the_build(self):
        text = open(os.path.join(HERE, "run.py")).read()
        self.assertIn('"--bin"', text)
        self.assertIn("a.no_build = os.path.abspath(a.bin), True", text)


if __name__ == "__main__":
    unittest.main()
