import os
import re
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ledger_figure as lf  # noqa: E402

ROW = {"commit": "abcdef0123456789", "date": "2026-12-09T10:00:00Z",
       "ledger": {"ids": 100, "follows": 50, "partial": 10, "not-impl": 30, "n/a": 6, "deferred": 4}}
HEAD = "<svg><style>.k7{}</style><defs></defs>"


class LedgerFigure(unittest.TestCase):
    def test_the_bottom_bar_is_the_row_and_its_widths_add_to_the_bar(self):
        svg = lf.render(ROW, current=HEAD + "\nold\n</svg>\n")
        self.assertTrue(svg.startswith(HEAD))
        self.assertIn("with the engine, 100 ids, analytics row abcdef01", svg)
        self.assertIn("(2026-12-09), 50 follows", svg)
        widths = [float(w) for w in re.findall(r'y="142" width="([\d.]+)"', svg)]
        self.assertAlmostEqual(sum(widths), lf.WIDTH, places=0)
        self.assertIn(">50</text>", svg)

    def test_states_that_do_not_add_to_the_ids_are_refused(self):
        bad = {**ROW, "ledger": {**ROW["ledger"], "ids": 101}}
        with self.assertRaises(SystemExit):
            lf.render(bad, current=HEAD)

    def test_the_committed_figure_is_the_newest_row(self):
        self.assertEqual(lf.check(), 0)


if __name__ == "__main__":
    unittest.main()
