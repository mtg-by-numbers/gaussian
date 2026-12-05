"""A pins run leaves the bench charts as page.py --check expects (issue 2361).

  python3 -m unittest tools/bench/test_article_charts.py

The pins step runs `regress.py --refresh` and then `article_charts.py`; a chart that page.py would
delete (the "moved since the previous baseline" chart once no row moved) must not survive either.
"""
import os
import sys
import tempfile
import unittest
import unittest.mock

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import article_charts  # noqa: E402
import page  # noqa: E402


class StaleChart(unittest.TestCase):
    def test_article_charts_removes_a_chart_the_pages_no_longer_draw(self):
        with tempfile.TemporaryDirectory(dir=os.path.dirname(os.path.abspath(__file__))) as tmp:
            stale = os.path.join(tmp, "moved-since-the-previous-baseline.svg")
            foreign = os.path.join(tmp, "commander-games.svg")
            for p in (stale, foreign):
                open(p, "w").close()
            with unittest.mock.patch.object(page, "IMG", tmp), \
                    unittest.mock.patch.object(page, "build", return_value={}), \
                    unittest.mock.patch.object(page, "load", return_value={}), \
                    unittest.mock.patch.object(article_charts, "generate", return_value=({}, {})), \
                    unittest.mock.patch.object(article_charts, "design_drift", return_value=[]), \
                    unittest.mock.patch.object(article_charts.manifest, "update"), \
                    unittest.mock.patch.object(article_charts, "OUT", tmp), \
                    unittest.mock.patch.object(sys, "argv", ["article_charts.py"]):
                self.assertEqual(article_charts.main(), 0)
            self.assertFalse(os.path.exists(stale), "a chart page.py would delete is left in place")
            self.assertTrue(os.path.exists(foreign), "a chart another tool writes is kept")


if __name__ == "__main__":
    unittest.main()
