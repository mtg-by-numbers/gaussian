#!/usr/bin/env python3
"""The roadmap's live state (tools/site/roadmap_live.py) on fake GitHub data. No network.

    python3 -m unittest tools/site/test_roadmap_live.py
"""
import json
import os
import sys
import tempfile
import unittest
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import roadmap  # noqa: E402
import roadmap_live as rl  # noqa: E402
import waves  # noqa: E402


def row(rid, state="planned", links=None, measure="typed"):
    r = {"id": rid, "name": rid, "start": "2026-12-01", "end": "2026-12-10", "state": state, "measure": measure}
    if links is not None:
        r["links"] = links
    return r


def data(*rows):
    return {"as_of": "2026-12-04T09:07", "hours_day": "2026-11-29", "end": "2026-12-31",
            "milestones": [], "sections": [{"name": "A", "rows": list(rows)}]}


def issue(state, labels=(), milestone=None):
    return {"state": state, "labels": list(labels), "milestone": milestone}


def pull(n, state="closed", merged=True, branch="", title=""):
    return {"number": n, "state": state, "merged": merged, "branch": branch, "title": title}


FACTS = {
    "issues": {"1": issue("closed"), "2": issue("closed"), "3": issue("open"),
               "4": issue("open", ["in-progress"]), "5": issue("closed", ["in-progress"]),
               "6": issue("closed", milestone=9), "7": issue("open", ["kind/story"], milestone=9)},
    "pulls": [pull(10, branch="agy-qx1"), pull(11, branch="agy-qx2"), pull(12, "open", False, "agy-qx3"),
              pull(13, merged=False, branch="agy-qx4"), pull(14, branch="other", title="SR2B: tree")],
}


def one(r, facts=FACTS):
    return rl.derive(data(r), facts)["sections"][0]["rows"][0]


class Derive(unittest.TestCase):
    def test_closed_issues_make_a_row_done_without_editing_its_state(self):
        r = one(row("X", "planned", {"issues": [1, 2]}))
        self.assertEqual(r["state"], "done")
        self.assertEqual(r["measure"], "2 of 2 closed; typed")

    def test_an_open_issue_keeps_the_written_state(self):
        self.assertEqual(one(row("X", "planned", {"issues": [1, 3]}))["state"], "planned")

    def test_an_open_in_progress_issue_is_in_work(self):
        self.assertEqual(one(row("X", "planned", {"issues": [3, 4]}))["state"], "active")

    def test_a_closed_in_progress_issue_alone_is_done(self):
        self.assertEqual(one(row("X", "planned", {"issues": [5]}))["state"], "done")

    def test_a_written_done_with_an_open_link_is_in_work(self):
        self.assertEqual(one(row("X", "done", {"issues": [3]}))["state"], "active")

    def test_a_pull_request_number_counts_as_merged(self):
        r = one(row("X", "planned", {"issues": [10]}))
        self.assertEqual((r["state"], r["measure"]), ("done", "1 merged; typed"))

    def test_an_open_pattern_pull_request_is_in_work(self):
        r = one(row("X", "planned", {"branch": "^agy-qx", "expect": 3}))
        self.assertEqual(r["state"], "active")
        self.assertEqual(r["measure"], "2 of 3 merged, 1 open; typed")

    def test_a_pattern_reaching_expect_is_done(self):
        r = one(row("X", "planned", {"branch": "^agy-qx[12]", "expect": 2}))
        self.assertEqual(r["state"], "done")

    def test_a_pattern_without_expect_is_never_done(self):
        r = one(row("X", "planned", {"branch": "^agy-qx[12]"}))
        self.assertEqual((r["state"], r["measure"]), ("active", "2 merged; typed"))

    def test_a_pattern_matching_nothing_keeps_the_written_state(self):
        r = one(row("X", "planned", {"branch": "^nothing-", "expect": 1}))
        self.assertEqual((r["state"], r["measure"]), ("planned", "0 of 1 merged; typed"))

    def test_a_title_pattern(self):
        self.assertEqual(one(row("X", "planned", {"title": "^SR2B", "expect": 1}))["state"], "done")

    def test_milestone_and_label_links(self):
        self.assertEqual(one(row("X", "planned", {"milestone": 9}))["measure"], "1 of 2 closed; typed")
        r = one(row("X", "active", {"label": "kind/story"}))
        self.assertEqual((r["state"], r["measure"]), ("active", "0 of 1 closed; typed"))

    def test_closed_milestone_issues_alone_do_not_start_a_row(self):
        self.assertEqual(one(row("X", "planned", {"milestone": 9}))["state"], "planned")

    def test_unlinked_rows_are_marked_unless_done(self):
        out = rl.derive(data(row("A", "planned"), row("B", "done")), FACTS)
        a, b = out["sections"][0]["rows"]
        self.assertTrue(a.get("_unlinked"))
        self.assertFalse(b.get("_unlinked"))
        self.assertEqual(a["state"], "planned")

    def test_no_facts_keeps_every_row_and_marks_none(self):
        d = data(row("A", "planned"), row("B", "planned", {"issues": [1]}))
        out = rl.derive(d, None, head="2026-12-04T14:00")
        self.assertEqual([r["state"] for r in out["sections"][0]["rows"]], ["planned", "planned"])
        self.assertFalse(any(r.get("_unlinked") for r in out["sections"][0]["rows"]))
        self.assertNotIn("_live", out)
        self.assertEqual(out["as_of"], "2026-12-04T14:00")
        self.assertEqual(d["as_of"], "2026-12-04T09:07", "the committed data is not changed")

    def test_as_of_is_the_head_commit(self):
        out = rl.derive(data(), None, head="2026-12-01T00:00")
        self.assertEqual((out["as_of"], out["_head"]), ("2026-12-01T00:00", True))

    def test_without_head_or_as_of_the_newest_done_end_is_drawn_as_written(self):
        d = data(row("A", "done"), row("B", "active"))
        d.pop("as_of")
        d["sections"][0]["rows"][0]["end"] = "2026-12-05T02:21"
        d["sections"][0]["rows"][1]["start"] = "2026-12-20"
        out = rl.derive(d, None)
        self.assertNotIn("as_of", out)
        self.assertEqual(roadmap.as_of(out), "2026-12-05T02:21")
        self.assertIn("as written · Dec 05 02:21", roadmap.svg(out))
        self.assertIn("As written in `roadmap.json`", roadmap.table(out))


class Rendering(unittest.TestCase):
    def test_table_marks_unlinked_rows_and_names_the_source(self):
        out = rl.derive(data(row("A"), row("B", "planned", {"issues": [1, 2]})), FACTS)
        t = roadmap.table(out)
        self.assertIn("| A | A | planned (not linked) |", t)
        self.assertIn("| A | B | done |", t)
        self.assertIn("read from GitHub", t)

    def test_offline_table_is_unchanged(self):
        d = data(row("A"), row("B", "planned", {"issues": [1]}))
        self.assertNotIn("not linked", roadmap.table(d))
        self.assertNotIn("not linked", roadmap.svg(d))


class Fetch(unittest.TestCase):
    def test_fetch_reads_issues_and_pulls(self):
        raw_issues = [{"number": 1, "state": "closed", "labels": [{"name": "bug"}], "milestone": {"number": 4}},
                      {"number": 2, "state": "open", "labels": [], "milestone": None, "pull_request": {}}]
        raw_pulls = [{"number": 2, "state": "open", "merged_at": None, "head": {"ref": "agy-x"}, "title": "T"},
                     {"number": 3, "state": "closed", "merged_at": "2026-12-01T00:00:00Z", "head": {"ref": "b"}, "title": "U"}]

        def fake_pages(path, tok, params, max_pages=20):
            return raw_pulls if path.endswith("/pulls") else raw_issues
        with mock.patch.object(waves, "pages", fake_pages), mock.patch.dict(waves._ITEMS, clear=True):
            f = rl.fetch("tok")
        self.assertEqual(f["issues"], {"1": {"state": "closed", "labels": ["bug"], "milestone": 4}})
        self.assertEqual(f["pulls"], [pull(2, "open", False, "agy-x", "T"), pull(3, "closed", True, "b", "U")])

    def test_waves_writes_the_facts_beside_its_output(self):
        with tempfile.TemporaryDirectory() as d:
            out = os.path.join(d, "waves.md")
            self.assertTrue(waves.live_facts(out, tok="", fetcher=lambda tok: FACTS))
            with open(os.path.join(d, rl.FACTS_NAME)) as f:
                self.assertEqual(json.load(f), FACTS)

    def test_waves_writes_nothing_on_a_failure(self):
        def boom(tok):
            raise OSError("offline")
        with tempfile.TemporaryDirectory() as d, mock.patch("sys.stderr"):
            self.assertFalse(waves.live_facts(os.path.join(d, "waves.md"), tok="", fetcher=boom))
            self.assertEqual(os.listdir(d), [])

    def test_build_facts_offline_and_from_the_waves_file(self):
        self.assertIsNone(rl.facts_for_build(offline=True))
        with tempfile.TemporaryDirectory() as d:
            wf = os.path.join(d, "waves.md")
            with mock.patch.dict(os.environ, {"WAVES_FILE": wf}):
                self.assertIsNone(rl.facts_for_build(offline=False), "no facts file: drawn as committed")
                with open(os.path.join(d, rl.FACTS_NAME), "w") as f:
                    json.dump(FACTS, f)
                self.assertEqual(rl.facts_for_build(offline=False), FACTS)


class Committed(unittest.TestCase):
    """The real docs/roadmap.json: its links are well formed and a closed issue flips its row."""

    def setUp(self):
        with open(roadmap.DATA) as f:
            self.data = json.load(f)
        self.rows = [r for s in self.data["sections"] for r in s["rows"]]

    def test_links_are_well_formed(self):
        keys = {"issues", "milestone", "label", "branch", "title", "expect"}
        for r in self.rows:
            links = r.get("links")
            if links is None:
                continue
            self.assertTrue(links and set(links) <= keys, r["id"])
            if "expect" in links:
                self.assertTrue("branch" in links or "title" in links, r["id"])
            for k in ("branch", "title"):
                if k in links:
                    __import__("re").compile(links[k])

    def test_no_count_is_typed_and_no_as_of(self):
        self.assertEqual(roadmap.problems(self.data), [])
        self.assertNotIn("as_of", self.data, "we are here is main's newest commit, never typed")

    def test_every_from_fills_on_a_full_set_of_sources(self):
        import roadmap_sources as rs
        for r in self.rows:
            for k in rs.keys(r.get("from")):
                self.assertIn(rs.source_of(k), ("ledger", "census", "bench", "m1", "github"), r["id"])

    def test_a_linked_row_flips_to_done_when_its_issues_close(self):
        r = next(r for r in self.rows if r.get("links", {}).keys() == {"issues"})
        facts = {"issues": {str(n): issue("closed") for n in r["links"]["issues"]}, "pulls": []}
        live = rl.derive(self.data, facts)
        got = next(x for s in live["sections"] for x in s["rows"] if x["id"] == r["id"])
        self.assertEqual(got["state"], "done")


if __name__ == "__main__":
    unittest.main()
