#!/usr/bin/env python3
"""Tests for queue_stats.py, from the replies recorded in tools/ci/fixtures/queue/.

    python3 -m unittest tools/ci/test_queue_stats.py
"""

import contextlib
import io
import json
import sys
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import queue_stats as qs  # noqa: E402

FIX = HERE / "fixtures" / "queue"


def load(name):
    d = json.loads((FIX / f"{name}.json").read_text())
    d["pr_info"] = {int(k): v for k, v in d["pr_info"].items()}
    d["jobs"] = {int(k): v for k, v in d["jobs"].items()}
    return d


def batch_rows(name):
    d = load(name)
    rows = qs.batch_rows(d["runs"], d["jobs"], d["prs"], d["pr_info"])
    qs.fill_tree_equal(rows, d["trees"])
    return d, rows


def native_rows():
    d = load("native_real")
    rows = qs.native_rows(d["runs"], d["jobs"], d["pr_info"])
    qs.fill_tree_equal(rows, d["trees"])
    return d, rows


def measure(ms, name):
    return next(m for m in ms if m["measure"] == name)


class Parse(unittest.TestCase):
    def test_members_in_order_of_first_appearance(self):
        body = "Batch\n- #12 a\n- https://github.com/o/r/pull/7\n- #12 again\n- #30"
        self.assertEqual(qs.parse_members(body), [12, 7, 30])

    def test_members_ignore_anchors_and_empty(self):
        self.assertEqual(qs.parse_members("see issue-#5x or a/#9"), [])
        self.assertEqual(qs.parse_members(None), [])

    def test_native_member(self):
        self.assertEqual(qs.native_member("gh-readonly-queue/main/pr-733-c7e95cfafe"), 733)
        self.assertIsNone(qs.native_member("mergify/merge-queue/x"))

    def test_since(self):
        self.assertEqual(qs.parse_since("6h", 100000), 100000 - 6 * 3600)
        self.assertEqual(qs.parse_since("2026-12-01T00:00:00Z", 0), qs.parse_ts("2026-12-01T00:00:00Z"))

    def test_stats(self):
        self.assertEqual(qs.median([3, 1, 2]), 2)
        self.assertEqual(qs.median([1, 2, 3, 4]), 2.5)
        self.assertEqual(qs.percentile(list(range(1, 11)), 90), 9)
        self.assertIsNone(qs.median([]))


class Batches(unittest.TestCase):
    def test_green_of_four(self):
        _, rows = batch_rows("batch_green4")
        self.assertEqual(len(rows), 1)
        r = rows[0]
        self.assertEqual((r["id"], r["members"], r["outcome"]), ("g4a", [101, 102, 103, 104], "green"))
        self.assertEqual((r["merged"], r["left"], r["tree_equal"]), (4, [], "yes"))
        self.assertEqual(r["longest_job_s"], 240)
        self.assertEqual(r["runner_s"], 60 + 70 + 200 + 240 + 220)
        self.assertEqual(len(r["jobs"]), 5)
        self.assertEqual(r["wall_s"], 240)

    def test_red_of_eight_splits_and_ejects_one(self):
        _, rows = batch_rows("batch_red8")
        by = {r["id"]: r for r in rows}
        self.assertEqual([r["id"] for r in rows], ["r8", "r4a", "r4b", "r2a", "r2b", "r1a", "r1b"])
        self.assertEqual(by["r8"]["outcome"], "red")
        self.assertEqual(by["r8"]["left"], [])  # every member went on into a half
        self.assertEqual(by["r8"]["failing_job"], "test (2/2)")
        self.assertEqual(by["r1b"]["left"], [{"pr": 208, "job": "test (2/2)"}])
        self.assertEqual(sum(r["merged"] for r in rows), 7)
        self.assertEqual(sorted(n for r in rows for n in r["merged_prs"]), [201, 202, 203, 204, 205, 206, 207])
        self.assertEqual([r["outcome"] for r in rows], ["red", "green", "red", "green", "red", "green", "red"])
        self.assertTrue(all(r["tree_equal"] == "yes" for r in rows if r["outcome"] == "green"))

    def test_rerun_is_counted_and_not_a_split(self):
        _, rows = batch_rows("batch_rerun")
        self.assertEqual([j["attempt"] for j in rows[0]["jobs"]], [1, 1, 2, 1, 1])
        self.assertEqual(qs.split_after_rerun(rows), [])
        d = load("batch_rerun")
        ms, _ = qs.measures(rows, d["pr_info"], [], 0, 1, "batch")
        t = measure(ms, "timeouts")
        self.assertIn("1 jobs", t["value"])
        self.assertEqual(t["verdict"], "PASS")

    def test_rerun_then_split_fails(self):
        _, rows = batch_rows("batch_rerun")
        half = dict(rows[0], id="half", members=[301, 302], jobs=[])
        self.assertEqual(qs.split_after_rerun(rows + [half]), ["rr4"])
        ms, _ = qs.measures(rows + [half], {}, [], 0, 1, "batch")
        self.assertEqual(measure(ms, "timeouts")["verdict"], "FAIL")

    def test_tree_mismatch_is_no(self):
        d, rows = batch_rows("batch_green4")
        trees = dict(d["trees"])
        trees[rows[0]["head_sha"]] = "0" * 40
        qs.fill_tree_equal(rows, trees)
        self.assertEqual(rows[0]["tree_equal"], "no")
        ms, _ = qs.measures(rows, d["pr_info"], [], 0, 1, "batch")
        self.assertEqual(measure(ms, "tree equality")["verdict"], "FAIL")

    def test_trees_needed_names_head_and_merge_commit(self):
        d, rows = batch_rows("batch_green4")
        self.assertEqual(set(qs.trees_needed(rows)), set(d["trees"]))


class Measures(unittest.TestCase):
    def test_batch_go_numbers(self):
        d, rows = batch_rows("batch_green4")
        jobs = [j for js in d["jobs"].values() for j in js]
        ms, use = qs.measures(rows, d["pr_info"], jobs, qs.parse_ts("2026-12-01T10:00:00Z"),
                              qs.parse_ts("2026-12-01T11:00:00Z"), "batch")
        self.assertEqual(measure(ms, "longest job")["verdict"], "PASS")
        self.assertEqual(measure(ms, "gate runs per merged pull request")["value"], "1 / 4 = 0.25")
        self.assertEqual(measure(ms, "gate runs per merged pull request")["verdict"], "PASS")
        self.assertEqual(measure(ms, "red batch rate")["value"], "0 / 1 = 0.00")
        q = measure(ms, "queue to merge")
        self.assertEqual(q["verdict"], "PASS")
        self.assertIn("median 9.", q["value"])
        # four pull requests waited when the batch formed
        p = measure(ms, "pull requests per batch")
        self.assertEqual(p["verdict"], "PASS")
        self.assertIn("mean 4.00", p["value"])
        self.assertEqual(set(use), {"runner-a", "runner-b", "runner-c"})
        self.assertAlmostEqual(sum(v["busy_s"] for v in use.values()), 790)

    def test_per_batch_is_na_without_waiting(self):
        _, rows = batch_rows("batch_green4")
        ms, _ = qs.measures(rows, {}, [], 0, 1, "batch")
        p = measure(ms, "pull requests per batch")
        self.assertIsNone(p["verdict"])
        self.assertIn("n/a", p["value"])
        self.assertIn("mean 4.00", p["value"])

    def test_longest_job_breach_names_run_and_job(self):
        _, rows = batch_rows("batch_green4")
        rows[0]["jobs"][3]["seconds"] = 650
        rows[0]["longest_job_s"] = 650
        ms, _ = qs.measures(rows, {}, [], 0, 1, "batch")
        m = measure(ms, "longest job")
        self.assertEqual(m["verdict"], "FAIL")
        self.assertIn("g4a", m["detail"])
        self.assertIn("test (2/2)", m["detail"])

    def test_runner_use_is_clipped_to_the_window(self):
        jobs = [{"runner_name": "runner-a", "started_at": "2026-12-01T09:59:00Z", "completed_at": "2026-12-01T10:01:00Z"},
                {"runner_name": None, "started_at": "2026-12-01T10:00:00Z", "completed_at": "2026-12-01T10:01:00Z"}]
        use = qs.runner_use(jobs, qs.parse_ts("2026-12-01T10:00:00Z"), qs.parse_ts("2026-12-01T10:10:00Z"))
        self.assertEqual(use["runner-a"]["busy_s"], 60)
        self.assertAlmostEqual(use["runner-a"]["share"], 0.1)

    def test_waiting_jobs(self):
        jobs = [{"status": "queued", "created_at": "2026-12-01T10:00:00Z", "name": "a"},
                {"status": "queued", "created_at": "2026-12-01T10:03:00Z", "name": "b"},
                {"status": "in_progress", "created_at": "2026-12-01T09:00:00Z", "name": "c"}]
        got = qs.waiting_jobs(jobs, qs.parse_ts("2026-12-01T10:04:00Z"))
        self.assertEqual([j["name"] for j in got], ["a"])


class Native(unittest.TestCase):
    def test_rows_one_per_merge_group_run(self):
        d, rows = native_rows()
        self.assertEqual(len(rows), 5)
        self.assertTrue(all(len(r["members"]) == 1 for r in rows))
        by = {r["id"]: r for r in rows}
        self.assertEqual(by["46480839514"]["outcome"], "red")
        self.assertEqual(by["46480975671"]["outcome"], "cancelled")
        self.assertEqual(by["46480839514"]["failing_job"], "gate")

    def test_merged_goes_to_the_last_green_run_before_the_merge(self):
        d, rows = native_rows()
        merged = {r["id"]: r["merged_prs"] for r in rows if r["merged"]}
        self.assertEqual(sum(len(v) for v in merged.values()), len({n for v in merged.values() for n in v}))
        for r in rows:
            if r["merged"]:
                self.assertEqual(r["tree_equal"], "yes")

    def test_native_gate_runs_per_merged(self):
        d, rows = native_rows()
        ms, _ = qs.measures(rows, d["pr_info"], [], 0, 1, "native")
        v = measure(ms, "gate runs per merged pull request")
        self.assertEqual(v["verdict"], "FAIL")
        self.assertTrue(v["value"].startswith("5 / "))

    def test_native_queue_to_merge_uses_added_events(self):
        d, _ = native_rows()
        got = qs.queue_to_merge(d["pr_info"], "native")
        self.assertTrue(got and all(x > 0 for x in got))


class Output(unittest.TestCase):
    def test_render_go_prints_verdicts_and_tsv_has_one_line_per_row(self):
        d, rows = batch_rows("batch_red8")
        ms, _ = qs.measures(rows, d["pr_info"], [], 0, 1, "batch")
        out = qs.render(rows, ms, True)
        self.assertIn("[PASS] longest job", out)
        self.assertIn("208:test (2/2)", out)
        self.assertEqual(len([ln for ln in out.splitlines() if ln.split("\t")[0] in {r["id"] for r in rows}]), len(rows))
        plain = qs.render(rows, ms, False)
        self.assertNotIn("[PASS]", plain)

    def test_cli_requires_since(self):
        with self.assertRaises(SystemExit), contextlib.redirect_stderr(io.StringIO()):
            qs.main([])


if __name__ == "__main__":
    unittest.main()
