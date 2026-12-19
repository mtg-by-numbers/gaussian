"""Tests for tools/static/expect_guard.py (fixture scenario diffs and bodies).

    python3 -m unittest tools/static/test_expect_guard.py
"""
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import expect_guard  # noqa: E402

OLD = """# why
scenario s
cites 118.12 107.14
source cr-rule 118.12

[setup]
turn p1 main

[expect]
life p1 40
# a comment
tapped @a

[actions]
p1 pass

[expect]
life p2 40
"""
NOTE = "Expectation changed: 118.12 the payment is optional so the old required fact was wrong"


def run(new, body):
    return expect_guard.violations([("scenarios/118/s.scn", OLD, new)], body)


class ExpectGuardTest(unittest.TestCase):
    def test_added_fact_passes(self):
        self.assertEqual(run(OLD + "life p3 40\n", ""), [])

    def test_reordered_or_comment_edit_passes(self):
        self.assertEqual(run(OLD.replace("# a comment", "# other").replace("life p1 40\n", "").replace("tapped @a", "tapped @a\nlife p1 40"), ""), [])

    def test_removed_fact_fails_without_note(self):
        self.assertEqual(run(OLD.replace("tapped @a\n", ""), "plain body"), ["scenarios/118/s.scn"])

    def test_replaced_fact_fails_without_note(self):
        self.assertEqual(run(OLD.replace("life p1 40", "life p1 35"), ""), ["scenarios/118/s.scn"])

    def test_replaced_fact_passes_with_note(self):
        self.assertEqual(run(OLD.replace("life p1 40", "life p1 35"), "intro\n" + NOTE + "\n"), [])

    def test_note_for_another_rule_fails(self):
        body = NOTE.replace("118.12", "701.34a")
        self.assertEqual(run(OLD.replace("life p1 40", "life p1 35"), body), ["scenarios/118/s.scn"])

    def test_note_without_reason_fails(self):
        self.assertEqual(run(OLD.replace("life p1 40", "life p1 35"), "Expectation changed: 118.12 fix"), ["scenarios/118/s.scn"])

    def test_removing_a_whole_section_fails(self):
        self.assertEqual(run(OLD.split("[actions]")[0], ""), ["scenarios/118/s.scn"])


if __name__ == "__main__":
    unittest.main()
