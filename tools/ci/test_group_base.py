import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import group_base as gb  # noqa: E402


class GroupBase(unittest.TestCase):
    def test_merge_base_of_branch_and_head(self):
        seen = []

        def api(path):
            seen.append(path)
            return {"merge_base_commit": {"sha": "m" * 40}}

        got = gb.group_base("o/r", "refs/heads/main", "h" * 40, "p" * 40, api, lambda s: None)
        self.assertEqual(got, "m" * 40)
        self.assertEqual(seen, ["repos/o/r/compare/main...%s" % ("h" * 40)])

    def test_retries_then_answers(self):
        answers = [None, {}, {"merge_base_commit": {"sha": "m" * 40}}]
        got = gb.group_base("o/r", "refs/heads/main", "h", "p", lambda p: answers.pop(0), lambda s: None)
        self.assertEqual(got, "m" * 40)

    def test_no_answer_falls_back_to_parent(self):
        calls = []
        got = gb.group_base("o/r", "refs/heads/main", "h" * 40, "p" * 40,
                            lambda p: calls.append(p), lambda s: None)
        self.assertEqual(got, "p" * 40)
        self.assertEqual(len(calls), gb.TRIES)


if __name__ == "__main__":
    unittest.main()
