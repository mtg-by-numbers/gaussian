import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import rule_status as rs  # noqa: E402

PAGE = """# Sample

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 115 | Group title | none | `definition` | none |
| 115.1 | A | `gx-core::a\\|b` | `frame` | partial: why |
| 115.2 | B | x | `check` | follows |
| 115.7a-115.7c | C | x | `check` | follows: scenario |
| 115.4 | D | x | `check` | n/a |

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`x`](u) | follows 4 of 5, partial 1, n/a 1 | note |

![CR 115: gorge coverage statuses (7 ids): follows 4, partial 1, n/a 1.](img/s.svg)
"""


class RuleStatus(unittest.TestCase):
    def test_counts_by_id_over_ranges_and_escaped_pipes(self):
        c = rs.status_counts(PAGE)
        self.assertEqual((c["follows"], c["partial"], c["n/a"], c["none"], c["total"]), (4, 1, 1, 1, 7))

    def test_a_matching_page_has_no_problems(self):
        self.assertEqual(rs.problems("/nowhere/p.md", PAGE), [])

    def test_a_drifted_row_and_figure_are_named(self):
        text = PAGE.replace("follows 4 of 5, partial 1", "follows 3 of 5, partial 1").replace("(7 ids)", "(9 ids)")
        msgs = rs.problems("/nowhere/p.md", text)
        self.assertEqual(len(msgs), 2)
        self.assertIn("says follows 3, the rule map has 4", msgs[0])
        self.assertIn("says 9 ids, the rule map has 7", msgs[1])

    def test_a_figure_title_that_differs_is_named(self):
        with tempfile.TemporaryDirectory() as d:
            os.makedirs(os.path.join(d, "img"))
            with open(os.path.join(d, "img", "s.svg"), "w") as f:
                f.write("<svg><title>CR 115: gorge coverage statuses (5 ids)</title></svg>")
            msgs = rs.problems(os.path.join(d, "p.md"), PAGE.replace("(7 ids)", "(7 ids)"))
            self.assertEqual(msgs, ["img/s.svg: title says 5 ids, the rule map has 7"])

    def test_the_committed_rules_pages_match_their_maps(self):
        self.assertEqual(rs.check(), [])


if __name__ == "__main__":
    unittest.main()
