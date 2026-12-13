"""Tests for the rule-line reader in tools/spike/index.py (#4806).

  python3 -m unittest tools/spike/test_index_rule_line.py
"""
import os
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import index  # noqa: E402


class RuleLine(unittest.TestCase):
    def test_a_number_with_no_full_stop_is_read(self):
        self.assertEqual(index.rule_line("999.5 Made-up words."), ("999.5", "Made-up words."))

    def test_the_other_forms_still_read(self):
        self.assertEqual(index.rule_line("999.5. Made-up."), ("999.5", "Made-up."))
        self.assertEqual(index.rule_line("999.5a Made-up."), ("999.5a", "Made-up."))
        self.assertEqual(index.rule_line("999.5a. Made-up."), ("999.5a", "Made-up."))

    def test_other_lines_are_not_rules(self):
        for line in ("999. Heading", "Example: 999.5 x", "999.5", "", "1999.5 x"):
            self.assertIsNone(index.rule_line(line), line)

    def test_the_pinned_list_holds_the_line_the_reader_once_skipped(self):
        ids = [l.strip() for l in open(os.path.join(HERE, "cr-ids.txt")) if l.strip() and l[0] != "#"]
        self.assertIn("606.5", ids)
        self.assertEqual(len(ids), 3330)


if __name__ == "__main__":
    unittest.main()
