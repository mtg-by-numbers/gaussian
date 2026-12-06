"""Tests for the docs CR-id check in tools/spike/check.py (#2723).

  python3 -m unittest tools/spike/test_check_cr_docs.py
"""
import os
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import check  # noqa: E402


class DocCites(unittest.TestCase):
    def test_unknown_id_fails(self):
        bad = check.doc_cite_problems({"docs/hld/x.md": "a\nSee CR 999.9 here.\n"})
        self.assertEqual(bad, ["docs/hld/x.md:2: CR 999.9 is not an id at the pin"])

    def test_unknown_id_in_a_list_fails(self):
        bad = check.doc_cite_problems({"docs/rules/y.md": "CR 601.2a, 999.9 and 605.3b"})
        self.assertEqual(len(bad), 1)
        self.assertIn("CR 999.9", bad[0])

    def test_known_ids_pass(self):
        self.assertEqual(check.doc_cite_problems({"docs/hld/x.md": "CR 601.2a; 605.3b and CR 734.1"}), [])

    def test_the_tree_has_no_bad_cite(self):
        self.assertEqual(check.doc_cites(), [])


if __name__ == "__main__":
    unittest.main()
