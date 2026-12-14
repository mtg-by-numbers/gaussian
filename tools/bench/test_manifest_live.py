"""A docs number may not borrow a value the pages build re-measures (#5363).

  python3 -m unittest tools/bench/test_manifest_live.py

The pages workflow rewrites docs/hld/spec/analytics.json before it builds the site, so a prose number
that matched only a committed analytics row passed the pull request check and failed the build.
"""
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import manifest  # noqa: E402

LINE = "Across all 117 lists, an earlier instruction moved the card.\n"


def doc(source):
    return {"pages": {"docs/other.md": {"rows": [["a", "117", source, "k", "k", "-", "-", "-", "-"]]}}}


class LiveSource(unittest.TestCase):
    def run_check(self, source):
        with tempfile.TemporaryDirectory() as tmp:
            d = os.path.join(tmp, "docs")
            os.mkdir(d)
            with open(os.path.join(d, "hand.md"), "w", encoding="utf-8") as f:
                f.write("# T\n\nBench: " + LINE)
            return [t for _, _, t in manifest.violations(doc(source), root=d)]

    def test_live_row_is_no_value_for_hand_prose(self):
        self.assertEqual(self.run_check("docs/hld/spec/analytics.json"), ["117"])

    def test_committed_row_still_is(self):
        self.assertEqual(self.run_check("docs/hld/spec/bench-baseline.json"), [])


if __name__ == "__main__":
    unittest.main()
