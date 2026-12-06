"""Tests for tools/static/headroom.py.

    python3 -m unittest tools/static/test_headroom.py
"""
import json
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(__file__))
import headroom

COUNTS = {"a.rs": 750, "b.rs": 700, "c.rs": 699, "d.rs": 847, "e.rs": 10, "f.rs": 720}


class Headroom(unittest.TestCase):
    def test_near_sorted_descending(self):
        self.assertEqual(
            headroom.near(COUNTS, 750, 50),
            [(847, "d.rs"), (750, "a.rs"), (720, "f.rs"), (700, "b.rs")],
        )

    def test_margin_boundary_is_inclusive(self):
        self.assertIn((700, "b.rs"), headroom.near(COUNTS, 750, 50))
        self.assertNotIn((699, "c.rs"), headroom.near(COUNTS, 750, 50))

    def test_ties_sort_by_path(self):
        self.assertEqual(headroom.near({"z.rs": 720, "y.rs": 720}, 750, 50)[0][1], "y.rs")

    def test_line_format(self):
        self.assertEqual(headroom.line(720, "f.rs", 750), "720 f.rs (30 left)")
        self.assertEqual(headroom.line(750, "a.rs", 750), "750 a.rs (0 left)")
        self.assertEqual(headroom.line(847, "d.rs", 750), "847 d.rs (97 over)")

    def test_report_text(self):
        out = headroom.report(COUNTS, 750, 50).splitlines()
        self.assertEqual(out[0], "847 d.rs (97 over)")
        self.assertEqual(
            out[-1],
            "headroom: 4 of 6 .rs files within 50 lines of the 750 cap (1 over, 1 at the cap)",
        )

    def test_options(self):
        out = headroom.report(COUNTS, 100, 95).splitlines()
        self.assertIn("10 e.rs (90 left)", out)

    def test_json(self):
        d = json.loads(headroom.report(COUNTS, 750, 50, as_json=True))
        self.assertEqual(d["cap"], 750)
        self.assertEqual(d["total"], 6)
        self.assertEqual(d["files"][0], {"path": "d.rs", "lines": 847, "room": -97})

    def test_empty(self):
        self.assertEqual(
            headroom.report({}, 750, 50),
            "headroom: 0 of 0 .rs files within 50 lines of the 750 cap (0 over, 0 at the cap)",
        )

    def test_default_cap_reads_preflight(self):
        self.assertEqual(headroom.default_cap(), 750)

    def test_always_exits_zero(self):
        self.assertEqual(headroom.main(["--cap", "1", "--margin", "0"]), 0)


if __name__ == "__main__":
    unittest.main()
