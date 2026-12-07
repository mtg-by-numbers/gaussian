#!/usr/bin/env python3
"""The roadmap's named sources (tools/site/roadmap_sources.py) and the typed-count check (roadmap.py).

    python3 -m unittest tools/site/test_roadmap_sources.py
"""
import io
import json
import os
import sys
import tempfile
import unittest
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import roadmap  # noqa: E402
import roadmap_sources as rs  # noqa: E402

M1_OUT = """running 1 test
m1_progress: 001 cards=100 compiled=96 blocked=4
m1_progress: 002 cards=100 compiled=100 blocked=0
m1_progress: 004 cards=100 compiled=97 blocked=3
m1_progress: 005 cards=100 compiled=95 blocked=5
m1_progress: link refused: 10 cards blocked by 20 refusal kinds; most: Count::AnyNumber=1
.
test result: ok. 1 passed
"""


def row(rid, state="active", **kw):
    return {"id": rid, "name": rid, "start": "2026-12-01", "end": "2026-12-10", "state": state, **kw}


def data(*rows):
    return {"hours_day": "2026-11-29", "end": "2026-12-31", "milestones": [], "sections": [{"name": "A", "rows": list(rows)}]}


class M1(unittest.TestCase):
    def test_parse_sums_the_lists_and_takes_distinct_blocked_cards_from_the_link(self):
        doc = rs.m1_parse(M1_OUT, "abc123")
        self.assertEqual((doc["cards"], doc["compiled"], doc["blocked"], doc["decks"], doc["decks_clear"]),
                         (400, 388, 10, 4, 1))
        self.assertEqual(doc["lists"]["004"], {"cards": 100, "compiled": 97, "blocked": 3})
        self.assertEqual(doc["commit"], "abc123")

    def test_a_link_that_passes_blocks_nothing(self):
        out = "m1_progress: 001 cards=100 compiled=100 blocked=0\nm1_progress: link ok cards=100\n"
        self.assertEqual(rs.m1_parse(out, "")["blocked"], 0)

    def test_without_a_link_line_the_lists_blocked_counts_add(self):
        out = "\n".join(ln for ln in M1_OUT.splitlines() if "link" not in ln)
        self.assertEqual(rs.m1_parse(out, "")["blocked"], 12)

    def test_the_m1plus_lists_are_not_m1_lists(self):
        out = M1_OUT + "\nm1_progress: plus-001 cards=100 compiled=96 blocked=4\n"
        self.assertEqual(rs.m1_parse(out, ""), rs.m1_parse(M1_OUT, ""))

    def test_a_skip_writes_nothing(self):
        self.assertIsNone(rs.m1_parse("m1_progress: SKIP: card release absent\n", "abc"))
        with tempfile.TemporaryDirectory() as d, mock.patch("sys.stdin", io.StringIO("m1_progress: SKIP: x\n")), \
                mock.patch("sys.stdout"):
            self.assertEqual(rs.main(["m1", "--commit", "abc", "--out", os.path.join(d, "m1.json")]), 1)
            self.assertEqual(os.listdir(d), [])

    def test_cli_writes_the_file_the_values_read(self):
        with tempfile.TemporaryDirectory() as d, mock.patch("sys.stdin", io.StringIO(M1_OUT)), mock.patch("sys.stdout"):
            path = os.path.join(d, "m1.json")
            self.assertEqual(rs.main(["m1", "--commit", "abc", "--out", path]), 0)
            values, commit = rs.m1_values(path)
        self.assertEqual(commit, "abc")
        self.assertEqual((values["m1.compiled"], values["m1.blocked"], values["m1.002.compiled"]), (388, 10, 100))

    def test_no_file_no_values(self):
        self.assertEqual(rs.m1_values(None), ({}, None))
        self.assertEqual(rs.m1_values("/nonexistent/m1.json"), ({}, None))


class GitHub(unittest.TestCase):
    def test_label_and_milestone_counts(self):
        facts = {"issues": {"1": {"state": "open", "labels": ["bug"], "milestone": 4},
                            "2": {"state": "closed", "labels": ["bug", "kind/story"], "milestone": 4},
                            "3": {"state": "open", "labels": [], "milestone": None}}, "pulls": []}
        v = rs.github_values(facts)
        self.assertEqual((v["bugs.open"], v["bugs.closed"], v["bugs.total"]), (1, 1, 2))
        self.assertEqual((v["stories.open"], v["stories.total"]), (0, 1))
        self.assertEqual((v["milestone.4.open"], v["milestone.4.closed"]), (1, 1))
        self.assertEqual(rs.github_values(None), {})


class Fill(unittest.TestCase):
    def test_format_and_missing(self):
        self.assertEqual(rs.fill("{m1.compiled:,} of {m1.cards:,}", {"m1.compiled": 1386, "m1.cards": 1400}),
                         "1,386 of 1,400")
        self.assertIsNone(rs.fill("{m1.compiled} of {m1.cards}", {"m1.compiled": 1}))
        self.assertEqual(rs.keys("{a.b} and {c.d:,.0f}"), ["a.b", "c.d"])
        self.assertEqual([rs.source_of(k) for k in ("bugs.open", "milestone.4.open", "bench.x_4", "m1.cards")],
                         ["github", "github", "bench", "m1"])

    def test_analytics_values_name_their_part(self):
        doc = {"rows": [{"commit": "c1", "ledger": {"follows": 5, "ids": 9, "sections": {}},
                         "census": {"cards": 30, "compiled": 7, "source": "run"},
                         "bench": {"baseline": "b1", "rows": {"transition/4": 1.5}}}]}
        v, commits = rs.analytics_values(doc)
        self.assertEqual(v, {"ledger.follows": 5, "ledger.ids": 9, "census.cards": 30, "census.compiled": 7,
                             "bench.transition_4": 1.5})
        self.assertEqual(commits, {"ledger and census counts": "c1", "bench counts": "b1"})


class Measures(unittest.TestCase):
    def test_offline_m1_rows_say_when_they_are_measured_and_live_rows_fill(self):
        d = data(row("A", **{"from": "{m1.compiled} of {m1.cards}; {m1.blocked} blocked", "measure": "lists"}),
                 row("B", **{"from": "{bugs.open} open"}))
        offline = roadmap.measures(json.loads(json.dumps(d)))
        a, b = offline["sections"][0]["rows"]
        self.assertEqual(a["measure"], "measured when the site builds; lists")
        self.assertEqual(b["measure"], "measured when the site builds")
        with tempfile.TemporaryDirectory() as tmp:
            path = os.path.join(tmp, "m1.json")
            with open(path, "w") as f:
                json.dump(rs.m1_parse(M1_OUT, "abcdef1234567"), f)
            facts = {"issues": {"1": {"state": "open", "labels": ["bug"], "milestone": None}}, "pulls": []}
            live = roadmap.measures(json.loads(json.dumps(d)), {"m1": path, "facts": facts})
        a, b = live["sections"][0]["rows"]
        self.assertEqual((a["measure"], b["measure"]), ("388 of 400; 10 blocked; lists", "1 open"))
        t = roadmap.table(live)
        self.assertIn("M1 lists at `abcdef1234`", t)
        self.assertIn("GitHub issues when the site was built", t)


class Problems(unittest.TestCase):
    def test_typed_counts_fail_unless_done_or_declared(self):
        d = data(row("A", measure="386 of 400 compile"), row("B", "done", measure="4 of 4"),
                 row("C", measure="26 to 48 of 200 excluded", measure_source="a hand run"),
                 row("D", measure="IR 44 and #2249 in; CR 701.19c"))
        bad = roadmap.problems(d)
        self.assertEqual(len(bad), 1)
        self.assertIn("row A: the count '386 of 400'", bad[0])

    def test_unknown_sources_bad_and_repeated_ids(self):
        d = data(row("A", **{"from": "{nope.x} things"}), row("a b"), row("A"))
        bad = "\n".join(roadmap.problems(d))
        self.assertIn("'nope.x', which no source has", bad)
        self.assertIn("id 'a b' is not upper case", bad)
        self.assertIn("row A: the id is used twice", bad)

    def test_a_declared_source_is_shown_beside_the_count(self):
        d = data(row("C", measure="3 of 9", measure_source="a hand run"))
        self.assertIn("3 of 9 (counted by hand: a hand run)", roadmap.table(d))


class TypedRatchet(unittest.TestCase):
    def test_issue_rule_commit_and_day_numbers_are_not_counts(self):
        text = "in (#2249, CR 702.19c, 707.4) at 605f78fbd on Dec 04: 31 mutant rows, 1,133 cards"
        self.assertEqual(roadmap.typed_numbers(text), ["1,133", "31"])

    def test_a_new_typed_number_fails_and_a_baselined_one_passes(self):
        d = data(row("A", measure="31 rows"), row("B", measure="7 rows and 9 decks"))
        self.assertEqual(roadmap.typed_problems(d, {"A": ["31"], "B": ["7", "9"]}), [])
        bad = "\n".join(roadmap.typed_problems(d, {"A": ["31"], "B": ["7"]}))
        self.assertIn("row B: the number '9' is typed", bad)

    def test_a_stale_baseline_line_fails(self):
        d = data(row("A", measure="no counts"), row("D", state="done", measure="5 of 9"))
        bad = "\n".join(roadmap.typed_problems(d, {"A": ["31"], "GONE": ["1"]}))
        self.assertIn("row A: baseline number '31' is no longer typed; stale", bad)
        self.assertIn("baseline row GONE: no such row", bad)
        self.assertNotIn("row D", bad)

    def test_a_declared_source_or_a_template_needs_no_baseline(self):
        d = data(row("A", measure="3 of 9", measure_source="a hand run"), row("T", **{"from": "{m1.compiled} of {m1.cards}"}))
        self.assertEqual(roadmap.typed_problems(d, {}), [])

    def test_the_committed_roadmap_holds_no_unbaselined_number(self):
        self.assertEqual(roadmap.typed_problems(json.load(open(roadmap.DATA))), [])


if __name__ == "__main__":
    unittest.main()
