"""tools/ci/running.py: the running tests of one checkout, read from its processes."""
import os
import pathlib
import subprocess
import sys
import tempfile
import time
import hashlib
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools" / "ci"))
import running  # noqa: E402


class Running(unittest.TestCase):
    def test_only_this_checkouts_tests_are_listed(self):
        with tempfile.TemporaryDirectory() as checkout:
            base = "/x/%s/execroot" % hashlib.md5(os.path.realpath(checkout).encode()).hexdigest()
            ours = {"TEST_TARGET": "//crates/a:slow", "TEST_SRCDIR": base + "/s"}
            shard = {"TEST_TARGET": "//crates/a:many", "TEST_TMPDIR": base + "/t", "TEST_TOTAL_SHARDS": "3",
                     "TEST_SHARD_INDEX": "1"}
            theirs = {"TEST_TARGET": "//crates/b:other", "TEST_SRCDIR": "/x/0123/execroot/s"}
            procs = [subprocess.Popen(["sleep", "30"], env=dict(e, PATH=os.environ["PATH"]))
                     for e in (ours, shard, theirs)]
            try:
                for _ in range(100):  # until the children have their environment
                    found = running.running(checkout)
                    if len(found) == 2:
                        break
                    time.sleep(0.05)
                self.assertEqual(sorted(n for n, _ in found), ["//crates/a:many (shard 2)", "//crates/a:slow"])
                self.assertTrue(all(0 <= s < 30 for _, s in found), found)
            finally:
                for p in procs:
                    p.kill()
                    p.wait()

    def test_the_line_keeps_the_longest_running(self):
        tests = [("//p:t%d" % i, 100 - i) for i in range(10)]
        text = running.line(tests)
        self.assertTrue(text.startswith("//p:t0 100s, //p:t1 99s"))
        self.assertTrue(text.endswith("//p:t7 93s, and 2 more"))


if __name__ == "__main__":
    unittest.main()
