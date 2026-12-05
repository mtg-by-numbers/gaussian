#!/usr/bin/env python3
"""Roadmap rows and GitHub milestones stay aligned (owner 12-05): every row names a milestone, and every open
milestone is named by a row or declared in `no_row` with a reason.

    python3 -m unittest tools/site/test_roadmap_milestones.py
"""
import json
import os
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import roadmap  # noqa: E402
import roadmap_live as rl  # noqa: E402


def row(rid, **kw):
    return {"id": rid, "name": rid, "start": "2026-12-01", "end": "2026-12-10", "state": "planned", **kw}


def data(*rows, **kw):
    return {"hours_day": "2026-11-29", "end": "2026-12-31", "milestones": [],
            "sections": [{"name": "A", "rows": list(rows)}], **kw}


def gh(**states):
    return {n: {"state": s, "title": f"T{n}"} for n, s in states.items()}


class Rows(unittest.TestCase):
    def test_a_row_with_no_milestone_fails(self):
        bad = roadmap.milestone_problems(data(row("A1", milestone=4), row("A2")))
        self.assertEqual(len(bad), 1)
        self.assertIn("A2", bad[0])

    def test_a_number_or_a_list_passes_and_junk_fails(self):
        self.assertEqual(roadmap.milestone_problems(data(row("A1", milestone=4), row("A2", milestone=[4, 5]))), [])
        for junk in (0, "4", [], [4, "x"], True, None):
            self.assertTrue(roadmap.milestone_problems(data(row("A1", milestone=junk))), junk)


class Live(unittest.TestCase):
    def test_an_open_milestone_no_row_names_fails(self):
        bad = roadmap.milestone_problems(data(row("A1", milestone=4)), gh(**{"4": "open", "5": "open"}))
        self.assertEqual(len(bad), 1)
        self.assertIn("milestone 5", bad[0])

    def test_a_closed_milestone_needs_no_row(self):
        self.assertEqual(roadmap.milestone_problems(data(row("A1", milestone=4)), gh(**{"4": "open", "1": "closed"})), [])

    def test_no_row_with_a_reason_is_allowed_and_without_one_is_not(self):
        ms = gh(**{"4": "open", "5": "open"})
        self.assertEqual(roadmap.milestone_problems(data(row("A1", milestone=4), no_row={"5": "parked"}), ms), [])
        self.assertTrue(roadmap.milestone_problems(data(row("A1", milestone=4), no_row={"5": " "}), ms))

    def test_a_row_naming_a_missing_milestone_fails(self):
        bad = roadmap.milestone_problems(data(row("A1", milestone=99)), gh(**{"4": "open"}))
        self.assertTrue(any("99" in b for b in bad))

    def test_the_site_build_fails_on_a_disagreement(self):
        import tempfile
        with tempfile.TemporaryDirectory() as d:
            p = os.path.join(d, "r.json")
            json.dump(data(row("A1", milestone=4)), open(p, "w"))
            facts = {"issues": {}, "pulls": [], "milestones": gh(**{"4": "open", "5": "open"})}
            old = rl.facts_for_build
            rl.facts_for_build = lambda offline: facts
            try:
                with self.assertRaises(SystemExit):
                    rl.build(data_path=p)
            finally:
                rl.facts_for_build = old


class Committed(unittest.TestCase):
    def test_every_committed_row_names_a_milestone(self):
        with open(roadmap.DATA, encoding="utf-8") as f:
            self.assertEqual(roadmap.milestone_problems(json.load(f)), [])


if __name__ == "__main__":
    unittest.main()
