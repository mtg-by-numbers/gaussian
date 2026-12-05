#!/usr/bin/env python3
"""The roadmap's live state (tools/site/roadmap_live.py) on fake GitHub data. No network.

    python3 -m unittest tools/site/test_roadmap_live.py
"""
import json
import os
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import roadmap  # noqa: E402
import roadmap_live as rl  # noqa: E402
import waves  # noqa: E402


def row(rid, state="planned", links=None, measure="typed", end="2026-12-10"):
    r = {"id": rid, "name": rid, "start": "2026-12-01", "end": end, "state": state, "measure": measure}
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


def merged(n, at, *said, state="closed"):
    return {"number": n, "state": state, "merged": True, "branch": "", "title": "", "merged_at": at,
            "roadmap": [list(x) for x in said]}


class Moves(unittest.TestCase):
    """Merged pull requests that name a row move it: no edit to docs/roadmap.json."""

    def test_body_lines_and_labels_are_read(self):
        body = "Fixes #3.\n\nRoadmap: m1-tail done\n- Roadmap: X-PAY in work: the probe reads every source\nroadmap: no state here\n"
        self.assertEqual(rl.directives(body, ["bug", "roadmap:S2", "roadmap:B1:done"]),
                         [["S2", None, None], ["B1", "done", None], ["M1-TAIL", "done", None],
                          ["X-PAY", "active", "the probe reads every source"]])
        self.assertEqual(rl.directives(None, []), [])

    def test_a_label_starts_a_planned_row_and_a_line_sets_its_state_and_text(self):
        facts = {"issues": {}, "pulls": [merged(20, "2026-12-05T10:00:00Z", ("A", None, None)),
                                          merged(21, "2026-12-05T11:00:00Z", ("B", "done", "all in"))]}
        out = rl.derive(data(row("A"), row("B", "active")), facts)
        a, b = out["sections"][0]["rows"]
        self.assertEqual((a["state"], a["measure"], a["_moved_by"]), ("active", "typed", [20]))
        self.assertEqual((b["state"], b["measure"]), ("done", "all in (#21)"))
        self.assertIn("Rows moved by merged pull requests that name them: #20, #21.", roadmap.table(out))

    def test_a_label_never_moves_a_done_row_back(self):
        facts = {"issues": {}, "pulls": [merged(20, "2026-12-05T10:00:00Z", ("A", None, None))]}
        self.assertEqual(one(row("A", "done"), facts)["state"], "done")

    def test_merge_order_wins_and_the_last_text_stays(self):
        facts = {"issues": {}, "pulls": [merged(31, "2026-12-05T12:00:00Z", ("A", "done", "second")),
                                          merged(30, "2026-12-05T11:00:00Z", ("A", "active", "first"))]}
        r = one(row("A"), facts)
        self.assertEqual((r["state"], r["measure"], r["_moved_by"]), ("done", "second (#31)", [30, 31]))

    def test_only_merges_after_the_rows_last_edit_count(self):
        facts = {"issues": {}, "pulls": [merged(20, "2026-12-05T10:00:00+00:00", ("A", "done", None)),
                                          merged(21, "2026-12-05T12:00:00Z", ("B", "done", None))]}
        edits = {"A": "2026-12-05T11:00:00", "B": "2026-12-05T11:00:00"}
        a, b = rl.derive(data(row("A"), row("B")), facts, edits=edits)["sections"][0]["rows"]
        self.assertEqual((a["state"], b["state"]), ("planned", "done"))

    def test_open_or_unmerged_pull_requests_and_unknown_rows_move_nothing(self):
        p = merged(20, "2026-12-05T10:00:00Z", ("A", "done", None), ("NOPE", "done", None))
        q = dict(merged(22, "2026-12-05T10:00:00Z", ("A", "done", None)), merged=False)
        with mock.patch("sys.stderr") as err:
            r = one(row("A"), {"issues": {}, "pulls": [dict(p, merged_at=None), q, p]})
        self.assertEqual(r["_moved_by"], [20])
        self.assertIn("NOPE", "".join(str(c) for c in err.write.call_args_list))

    def test_links_still_apply_after_a_move(self):
        facts = dict(FACTS, pulls=FACTS["pulls"] + [merged(40, "2026-12-05T10:00:00Z", ("A", "done", "said done"))])
        r = one(row("A", "planned", {"issues": [3]}), facts)
        self.assertEqual((r["state"], r["measure"]), ("active", "0 of 1 closed; said done (#40)"))


class Edits(unittest.TestCase):
    """row_edits: each row's last change from the git history of docs/roadmap.json."""

    def git(self, d, *args, when=None):
        env = dict(os.environ, GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@example.invalid", GIT_COMMITTER_NAME="t",
                   GIT_COMMITTER_EMAIL="t@example.invalid", GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1")
        if when:
            env.update(GIT_AUTHOR_DATE=when, GIT_COMMITTER_DATE=when)
        subprocess.run(["git", "-C", d, *args], check=True, capture_output=True, env=env)

    def commit(self, d, rows, when):
        os.makedirs(os.path.join(d, "docs"), exist_ok=True)
        with open(os.path.join(d, "docs", "roadmap.json"), "w") as f:
            json.dump({"sections": [{"name": "S", "rows": rows}]}, f, ensure_ascii=False)
        self.git(d, "add", "docs/roadmap.json")
        self.git(d, "commit", "-q", "-m", "c", when=when)

    def test_each_rows_last_change(self):
        with tempfile.TemporaryDirectory() as d:
            self.git(d, "init", "-q")
            self.commit(d, [row("A"), row("B")], "2026-12-01T00:00:00+00:00")
            self.commit(d, [row("A", "active"), row("B", end="2026-12-20")], "2026-12-02T00:00:00+00:00")
            self.commit(d, [row("A", "active"), row("B", end="2026-12-20"), row("C", measure="« new »")],
                        "2026-12-03T01:00:00+01:00")
            self.assertEqual(rl.row_edits(d), {"A": "2026-12-02T00:00:00", "B": "2026-12-01T00:00:00",
                                               "C": "2026-12-03T00:00:00"})

    def test_no_history_reads_as_none(self):
        with tempfile.TemporaryDirectory() as d:
            self.assertIsNone(rl.row_edits(d))

    def test_the_committed_history_names_every_row(self):
        edits = rl.row_edits()
        if edits is None:
            self.skipTest("shallow or no git history")
        with open(roadmap.DATA) as f:
            ids = {r["id"] for s in json.load(f)["sections"] for r in s["rows"]}
        self.assertLessEqual(ids, set(edits) | {None})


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
        raw_pulls = [{"number": 2, "state": "open", "merged_at": None, "head": {"ref": "agy-x"}, "title": "T",
                      "body": "Roadmap: S2 done", "labels": [{"name": "roadmap:S2"}]},
                     {"number": 3, "state": "closed", "merged_at": "2026-12-01T00:00:00Z", "head": {"ref": "b"}, "title": "U"},
                     {"number": 4, "state": "closed", "merged_at": "2026-12-02T00:00:00Z", "head": {"ref": "c"}, "title": "V",
                      "body": "x\nRoadmap: S2 done: tree in\n", "labels": [{"name": "roadmap:B1"}]}]

        def fake_pages(path, tok, params, max_pages=20):
            if path.endswith("/milestones"):
                return [{"number": 4, "state": "open", "title": "Four"}]
            return raw_pulls if path.endswith("/pulls") else raw_issues
        with mock.patch.object(waves, "pages", fake_pages), mock.patch.dict(waves._ITEMS, clear=True):
            f = rl.fetch("tok")
        self.assertEqual(f["milestones"], {"4": {"state": "open", "title": "Four"}})
        self.assertEqual(f["issues"], {"1": {"state": "closed", "labels": ["bug"], "milestone": 4}})
        self.assertEqual(f["pulls"], [pull(2, "open", False, "agy-x", "T"), pull(3, "closed", True, "b", "U"),
                                      dict(pull(4, "closed", True, "c", "V"), merged_at="2026-12-02T00:00:00Z",
                                           roadmap=[["B1", None, None], ["S2", "done", "tree in"]])],
                         "an open pull request's lines are not kept: it moves nothing until it merges")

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
