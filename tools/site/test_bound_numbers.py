import datetime
import json
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bound_numbers as bn  # noqa: E402

VALS = {"ledger.ids": 3329, "ledger.not-impl": 2055, "census.cards": 31593, "row.commit": "56138f5e7072", "bench.transition_4": 6897.5}


class Bound(unittest.TestCase):
    def test_a_marker_is_filled_with_thousands_commas_or_its_format(self):
        text = "<!--num ledger.ids-->1<!--/num--> and <!--num bench.transition_4:.1f-->0<!--/num--> and <!--num row.commit-->x<!--/num-->"
        new, bad = bn.fill(text, VALS)
        self.assertEqual(bad, [])
        self.assertEqual(new, "<!--num ledger.ids-->3,329<!--/num--> and <!--num bench.transition_4:.1f-->6897.5<!--/num--> and <!--num row.commit-->56138f5e7072<!--/num-->")

    def test_a_key_with_a_hyphen_is_read(self):
        new, bad = bn.fill("<!--num ledger.not-impl-->0<!--/num-->", VALS)
        self.assertEqual((new, bad), ("<!--num ledger.not-impl-->2,055<!--/num-->", []))

    def test_an_unknown_key_and_an_unclosed_marker_are_problems(self):
        _, bad = bn.fill("<!--num ledger.nope-->1<!--/num--> <!--num ledger.ids-->3", VALS)
        self.assertEqual(len(bad), 2)
        self.assertIn("unknown source 'ledger.nope'", bad[0])

    def test_check_names_the_drift_and_write_clears_it(self):
        with tempfile.TemporaryDirectory() as d:
            os.makedirs(os.path.join(d, "docs"))
            page = os.path.join(d, "docs", "p.md")
            with open(page, "w") as f:
                f.write("The ledger has <!--num ledger.ids-->3,311<!--/num--> ids.\n")
            msgs = bn.problems(d, VALS)
            self.assertEqual(len(msgs), 1)
            self.assertIn("docs/p.md drifts from analytics.json (3,311 -> 3,329)", msgs[0])
            self.assertEqual(bn.write(d, VALS), ["docs/p.md"])
            self.assertEqual(bn.problems(d, VALS), [])
            self.assertEqual(open(page).read(), "The ledger has <!--num ledger.ids-->3,329<!--/num--> ids.\n")

    def test_the_committed_pages_match_the_newest_row(self):
        self.assertEqual(bn.problems(), [])

    def test_the_values_hold_the_newest_evidence_row(self):
        vals = bn.values()
        ev = json.load(open(bn.EVIDENCE))["rows"][-1]
        self.assertEqual(vals["row.commit"], ev["commit"][:12])
        self.assertEqual(vals["ledger.ids"], ev["ledger"]["ids"])
        self.assertEqual(vals["ledger.follows"], ev["ledger"]["proven"])
        self.assertEqual(vals["census.cards"], ev["census"]["cards"])
        self.assertIn("ledger.follows", vals)

    def test_a_row_over_three_days_old_fails_and_a_fresh_one_passes(self):
        today = datetime.date(2026, 12, 19)
        msgs = bn.age_problems({"date": "2026-12-01T10:00:00-07:00"}, today)
        self.assertEqual(len(msgs), 1)
        self.assertIn("18 days old", msgs[0])
        self.assertEqual(bn.age_problems({"date": "2026-12-16T10:00:00-07:00"}, today), [])
        self.assertEqual(len(bn.age_problems({"date": "2026-12-15"}, today)), 1)
        self.assertEqual(len(bn.age_problems({}, today)), 1)

    def test_the_committed_evidence_row_is_fresh_at_head(self):
        self.assertEqual(bn.age_problems(), [])


if __name__ == "__main__":
    unittest.main()
