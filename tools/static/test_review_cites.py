"""Tests for tools/static/review_cites.py.

    python3 -m unittest tools/static/test_review_cites.py
"""
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(__file__))
import review_cites

# Built in two parts so this file never holds the pattern itself.
CITE = "REVIEW" + "-main-f7b03ba F4"
ROOT = os.path.join(os.path.dirname(__file__), "..", "..")


class Scan(unittest.TestCase):
    def test_hit_has_file_and_line(self):
        files = {"crates/a/src/x.rs": "ok\n// see (%s)\n" % CITE}
        self.assertEqual(
            review_cites.scan(files),
            [("crates/a/src/x.rs", 2, "// see (%s)" % CITE)],
        )

    def test_excluded_paths(self):
        text = CITE + "\n"
        files = {
            "docs/history/a.md": text,
            "docs/reports/b.md": text,
            "tools/static/review_cites.py": text,
            "tools/static/test_review_cites.py": text,
            "README.md": text,
            "crates/a/x.rs": "clean\n",
        }
        self.assertEqual(review_cites.scan(files), [])

    def test_judge_unknown_fails(self):
        hits = review_cites.scan({"tools/x.py": "# " + CITE})
        bad, stale = review_cites.judge(hits, {})
        self.assertEqual(len(bad), 1)
        self.assertEqual(stale, [])

    def test_judge_above_count_fails(self):
        hits = review_cites.scan({"tools/x.py": CITE + "\n" + CITE})
        bad, _ = review_cites.judge(hits, {"tools/x.py": 1})
        self.assertEqual(len(bad), 2)

    def test_judge_within_count_passes(self):
        hits = review_cites.scan({"tools/x.py": CITE})
        self.assertEqual(review_cites.judge(hits, {"tools/x.py": 1}), ([], []))

    def test_judge_stale(self):
        hits = review_cites.scan({"tools/x.py": "clean"})
        bad, stale = review_cites.judge(hits, {"tools/x.py": 1, "tools/y.py": 2})
        self.assertEqual((bad, stale), ([], ["tools/x.py", "tools/y.py"]))


class RealTree(unittest.TestCase):
    def test_tree_has_no_new_cite(self):
        bad, _ = review_cites.judge(
            review_cites.scan(review_cites.tracked(ROOT)), review_cites.KNOWN
        )
        self.assertEqual(bad, [], "cites of a review document outside KNOWN")


if __name__ == "__main__":
    unittest.main()
