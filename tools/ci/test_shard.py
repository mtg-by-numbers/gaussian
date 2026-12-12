"""Tests for tools/ci/shard.py: gate groups split into disjoint jobs that cover the group.

    python3 -m unittest tools/ci/test_shard.py
"""
import contextlib
import io
import json
import os
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
import shard  # noqa: E402

FIXTURE = [("crates/a", 5), ("crates/b", 3), ("crates/c", 3), ("crates/d", 0), ("crates/e", 1), ("crates/f", 9), ("crates/g", 2)]


def crates_of(patterns):
    return [p[len("//"):-len("/...")] for p in patterns if p.startswith("//crates/")]


def run_main(argv):
    out, err = io.StringIO(), io.StringIO()
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
        try:
            rc = shard.main(argv)
        except SystemExit as e:
            rc = e.code
    return rc, out.getvalue()


class Spec(unittest.TestCase):
    def test_good(self):
        self.assertEqual(shard.parse_spec("1/1"), (1, 1))
        self.assertEqual(shard.parse_spec("3/4"), (3, 4))

    def test_bad(self):
        for s in ("0/2", "3/2", "x", "1/0", "1", "1/2/3", "-1/2", "a/b", ""):
            with self.assertRaises(ValueError, msg=s):
                shard.parse_spec(s)

    def test_bad_exit_code_is_2(self):
        for argv in (["test", "0/2"], ["test", "3/2"], ["test", "x"], ["bench", "0/2"], ["bench", "9/2"], ["bench", "x"]):
            self.assertEqual(run_main(argv)[0], 2, argv)


class Deal(unittest.TestCase):
    def test_heaviest_first_to_the_lightest_shard(self):
        s = shard.deal(FIXTURE, 3)
        # order: f9 a5 b3 c3 g2 e1 d0; loads 9,5,3 -> c to 3 (6) -> g to 3 (8)... lightest first, lowest number on ties:
        # f -> 1; a -> 2; b -> 3; c -> 3 (3 < 5); g -> 2 (5 < 6); e -> 3 (6 < 7); d -> 2 (7 = 7, lower number)
        self.assertEqual(s, [["crates/f"], ["crates/a", "crates/d", "crates/g"], ["crates/b", "crates/c", "crates/e"]])

    def test_one_heavy_crate_gets_a_shard_to_itself(self):
        s = shard.deal([("crates/big", 100), ("crates/x", 10), ("crates/y", 10), ("crates/z", 10)], 2)
        self.assertEqual(s, [["crates/big"], ["crates/x", "crates/y", "crates/z"]])

    def test_one_shard_prints_everything(self):
        self.assertEqual(shard.test_patterns(FIXTURE, 1, 1), ["//..."])

    def test_shard_one_excludes_the_others(self):
        out = shard.test_patterns(FIXTURE, 1, 2)
        self.assertEqual(out[0], "//...")
        self.assertTrue(all(p.startswith("-//crates/") for p in out[1:]))
        other = {p[1:] for p in out[1:]}
        self.assertEqual(other, {"//%s/..." % d for d in shard.deal(FIXTURE, 2)[1]})

    def test_disjoint_and_covering_fixture(self):
        for k in range(1, 7):
            self.check_cover(FIXTURE, k)

    def check_cover(self, weights, k):
        every = {d for d, _ in weights}
        seen = []
        for i in range(1, k + 1):
            out = shard.test_patterns(weights, i, k)
            if i == 1:
                self.assertEqual(out[0], "//...")
                excluded = {p[1:] for p in out[1:]}
                mine = every - {p[len("//"):-len("/...")] for p in excluded}
                seen += sorted(mine)
            else:
                seen += crates_of(out)
        self.assertEqual(sorted(seen), sorted(every), k)
        self.assertEqual(len(seen), len(set(seen)), k)

    def test_real_workspace(self):
        w = shard.crate_weights(ROOT)
        self.assertTrue(w)
        self.assertTrue(all(d.startswith("crates/") for d, _ in w))
        for k in range(1, 7):
            self.check_cover(w, k)

    def test_real_weights_count_test_files(self):
        w = dict(shard.crate_weights(ROOT))
        n = len([f for f in os.listdir(os.path.join(ROOT, "crates", "gx-front", "tests")) if f.endswith(".rs")])
        self.assertEqual(w["crates/gx-front"], n)
        costed = dict(shard.crate_weights(ROOT, {"gx-front": 40}))
        self.assertEqual(costed["crates/gx-front"], n + 40)

    def test_recorded_cost_names_real_crates_and_rows(self):
        cost = shard.load_cost()
        crates = {d[len("crates/"):] for d, _ in shard.crate_weights(ROOT)}
        self.assertTrue(cost["test"])
        for name, sec in cost["test"].items():
            self.assertIn(name, crates)
            self.assertGreaterEqual(sec, 0)
        sys.path.insert(0, os.path.join(ROOT, "tools", "bench"))
        import regress
        with open(regress.BASELINE) as fh:
            gated = regress.gate_config(json.load(fh), regress.load_gate_rows(regress.GATE_ROWS))[2]
        for row in cost["bench"]:
            self.assertIn(row, gated)

    def test_missing_cost_file_is_empty(self):
        self.assertEqual(shard.load_cost(os.path.join(HERE, "no-such-cost.json")), {"test": {}, "target": {}, "bench": {}})

    def test_empty_shard_prints_nothing(self):
        self.assertEqual(shard.test_patterns([("crates/a", 1)], 2, 3), [])


GB = "crates/gx-bench"
GB_TARGETS = ["//crates/gx-bench:t%d" % n for n in range(9)]
SPLIT = {GB: GB_TARGETS}
SPLIT_FIXTURE = FIXTURE + [(GB, 90)]


def covered(weights, k, split, seconds=None, only=None):
    """(label or crate dir -> how many shards run it) over shards 1..k, shard 1's `//...` minus its exclusions."""
    items = [d for d, _ in shard.split_weights(weights, split, seconds)]
    runs = dict.fromkeys(items, 0)
    for i in range(1, k + 1):
        out = shard.test_patterns(weights, i, k, only, split, seconds)
        if i == 1 and (only is None or "//..." in only):
            self_out = {p[1:] for p in out[1:]}
            for d in items:
                if shard.pattern(d) not in self_out:
                    runs[d] += 1
        else:
            for d in items:
                runs[d] += out.count(shard.pattern(d))
    return runs


class SplitByTarget(unittest.TestCase):
    def test_every_target_runs_in_exactly_one_shard(self):
        for k in range(1, 9):
            runs = covered(SPLIT_FIXTURE, k, SPLIT)
            self.assertEqual(set(runs.values()), {1}, k)
            self.assertTrue(set(GB_TARGETS) <= set(runs) and GB not in runs, k)

    def test_the_crate_is_spread_over_shards(self):
        dealt = shard.deal(shard.split_weights(SPLIT_FIXTURE, SPLIT), 4)
        self.assertGreater(sum(1 for s in dealt if any(d in GB_TARGETS for d in s)), 1)

    def test_a_target_with_no_recorded_cost_still_runs(self):
        seconds = {t: 50 for t in GB_TARGETS[:-1]}  # the last one has no entry
        for k in range(1, 9):
            self.assertEqual(set(covered(SPLIT_FIXTURE, k, SPLIT, seconds).values()), {1}, k)
        weights = dict(shard.split_weights(SPLIT_FIXTURE, SPLIT, seconds))
        self.assertEqual(weights[GB_TARGETS[-1]], 10)  # an equal share of the crate's 90

    def test_a_recorded_cost_for_a_vanished_target_is_ignored(self):
        seconds = {"//crates/gx-bench:gone": 999}
        runs = covered(SPLIT_FIXTURE, 4, SPLIT, seconds)
        self.assertNotIn("//crates/gx-bench:gone", runs)
        self.assertEqual(set(runs.values()), {1})

    def test_only_keeps_the_targets_of_an_affected_crate(self):
        only = {"//crates/gx-bench/..."}
        for k in range(1, 6):
            self.assertEqual(set(covered(SPLIT_FIXTURE, k, SPLIT, None, only).values()) - {0}, {1}, k)
            runs = covered(SPLIT_FIXTURE, k, SPLIT, None, only)
            self.assertTrue(all(runs[t] == 1 for t in GB_TARGETS), k)
        out = [p for i in (1, 2, 3) for p in shard.test_patterns(SPLIT_FIXTURE, i, 3, {"//crates/a/..."}, SPLIT)]
        self.assertEqual(out, ["//crates/a/..."])

    def test_unsplit_crates_are_unchanged(self):
        for k in range(1, 7):
            self.assertEqual(shard.test_patterns(FIXTURE, 1, k, None, {}), shard.test_patterns(FIXTURE, 1, k))

    def test_a_heavy_target_is_not_dealt_with_the_whole_crate(self):
        seconds = {GB_TARGETS[0]: 500}
        shards = shard.deal(shard.split_weights(SPLIT_FIXTURE, SPLIT, seconds), 3)
        home = [s for s in shards if GB_TARGETS[0] in s][0]
        self.assertEqual([d for d in home if d.startswith("//")], [GB_TARGETS[0]])

    def test_the_query_failing_fails_the_job(self):
        with mock.patch.object(shard, "list_targets", side_effect=RuntimeError("no bazelisk")):
            self.assertEqual(run_main(["test", "1/2"])[0], 1)
        self.assertEqual(run_main(["test", "1/1"])[0], 0)

    def test_the_query_runs_only_for_the_crate_and_not_for_one_shard(self):
        with mock.patch.object(shard, "list_targets", return_value=GB_TARGETS) as q:
            run_main(["test", "1/1"])
            self.assertEqual(q.call_count, 0)
            rc, out = run_main(["test", "1/4"])
            q.assert_called_once_with(GB, ROOT)
        self.assertEqual(rc, 0)
        self.assertEqual(out.split()[0], "//...")

    def test_list_targets_reads_the_query_and_refuses_a_failure(self):
        ok = subprocess.CompletedProcess([], 0, "//crates/gx-bench:b\n//crates/gx-bench:a\nLoading\n", "")
        with mock.patch.object(subprocess, "run", return_value=ok):
            self.assertEqual(shard.list_targets(GB), ["//crates/gx-bench:a", "//crates/gx-bench:b"])
        bad = subprocess.CompletedProcess([], 7, "", "boom")
        with mock.patch.object(subprocess, "run", return_value=bad):
            with self.assertRaises(RuntimeError):
                shard.list_targets(GB)
        with mock.patch.object(subprocess, "run", side_effect=FileNotFoundError("x")):
            with self.assertRaises(RuntimeError):
                shard.list_targets(GB)


class Only(unittest.TestCase):
    def test_all_means_all(self):
        self.assertEqual(shard.test_patterns(FIXTURE, 2, 3, {"//..."}), shard.test_patterns(FIXTURE, 2, 3))
        self.assertEqual(shard.test_patterns(FIXTURE, 1, 3, {"//..."}), shard.test_patterns(FIXTURE, 1, 3))

    def test_keeps_only_listed_crates(self):
        only = {"//crates/a/...", "//crates/b/...", "//crates/c/..."}
        got = []
        for i in range(1, 4):
            out = shard.test_patterns(FIXTURE, i, 3, only)
            self.assertNotIn("//...", out)
            got += out
        self.assertEqual(sorted(got), sorted(only))

    def test_shard_left_with_nothing(self):
        only = {"//crates/a/..."}  # dealt to shard 2 of 3
        self.assertEqual(shard.test_patterns(FIXTURE, 1, 3, only), [])
        self.assertEqual(shard.test_patterns(FIXTURE, 2, 3, only), ["//crates/a/..."])
        self.assertEqual(shard.test_patterns(FIXTURE, 3, 3, only), [])

    def test_unknown_pattern_goes_to_shard_one(self):
        only = {"//tools/x/..."}
        self.assertEqual(shard.test_patterns(FIXTURE, 1, 2, only), ["//tools/x/..."])
        self.assertEqual(shard.test_patterns(FIXTURE, 2, 2, only), [])

    def test_cli_with_pattern_file(self):
        os.makedirs(os.path.join(ROOT, ".spike"), exist_ok=True)
        fd, p = tempfile.mkstemp(dir=os.path.join(ROOT, ".spike"), suffix=".txt")
        os.close(fd)
        self.addCleanup(os.remove, p)
        with open(p, "w") as fh:
            fh.write("//crates/gx-core/...\n\n")
        with mock.patch.object(shard, "list_targets", return_value=[]):
            outs = [run_main(["test", f"{i}/2", "--only", p]) for i in (1, 2)]
        self.assertEqual([rc for rc, _ in outs], [0, 0])
        lines = [ln for _, o in outs for ln in o.split()]
        self.assertEqual(lines, ["//crates/gx-core/..."])


class Bench(unittest.TestCase):
    def rows(self):
        import regress
        with open(regress.BASELINE) as fh:
            return regress.gate_config(json.load(fh), regress.load_gate_rows(regress.GATE_ROWS))[2]

    def test_deal_rows(self):
        rows = list("abcdefg")
        self.assertEqual(shard.deal_rows(rows, 1, 3), ["a", "d", "g"])
        self.assertEqual(shard.deal_rows(rows, 2, 3), ["b", "e"])
        self.assertEqual(shard.deal_rows(rows, 3, 1), [])

    def test_rows_by_cost_keep_order_and_isolate_the_heavy_row(self):
        rows = ["a", "b", "heavy", "c"]
        self.assertEqual(shard.deal_rows_by_cost(rows, 1, 2, {"heavy": 50}), ["heavy"])
        self.assertEqual(shard.deal_rows_by_cost(rows, 2, 2, {"heavy": 50}), ["a", "b", "c"])
        self.assertEqual(shard.deal_rows_by_cost(rows, 1, 1, {}), rows)
        self.assertEqual(shard.deal_rows_by_cost(rows, 3, 3, {}), ["c"])

    def test_real_rows_disjoint_and_cover(self):
        sys.path.insert(0, os.path.join(ROOT, "tools", "bench"))
        rows = self.rows()
        self.assertTrue(rows)
        for b in range(1, 7):
            parts = [shard.bench_rows(j, b) for j in range(1, b + 1)]
            flat = [r for p in parts for r in p]
            self.assertEqual(sorted(flat), sorted(rows), b)
            self.assertEqual(len(flat), len(set(flat)), b)

    def test_cli_line_feeds_regress_rows(self):
        rc, out = run_main(["bench", "1/1"])
        self.assertEqual(rc, 0)
        self.assertEqual(out.strip().split(","), self.rows())

    def test_bench_all_rows_cover_the_baseline_once(self):
        sys.path.insert(0, os.path.join(ROOT, "tools", "bench"))
        import regress
        with open(regress.BASELINE) as fh:
            doc = json.load(fh)
        every = shard.all_rows(doc, regress.load_gate_rows(regress.GATE_ROWS))
        self.assertGreaterEqual(len(every), len(doc["results"]))
        self.assertEqual(len(every), len(set(every)))
        for k in self.rows():
            self.assertIn(k, every)
        for b in (1, 6, 8):
            flat = [r for j in range(1, b + 1) for r in shard.bench_all_rows(j, b)]
            self.assertEqual(sorted(flat), sorted(every), b)

    def test_all_rows_puts_unlisted_gated_rows_last(self):
        doc = {"results": [{"bench": "a", "seats": 4}, {"bench": "b", "seats": 4}],
               "gate": {"rows": ["b@4", "c@4"]}}
        self.assertEqual(shard.all_rows(doc, ["d@4", "a@4"])[:4], ["a@4", "b@4", "c@4", "d@4"])

    def test_all_rows_deals_a_measurable_row_the_baseline_lacks(self):
        import run
        doc = {"results": [{"bench": "transition", "seats": 4}]}
        every = shard.all_rows(doc)
        self.assertEqual(every[0], "transition@4")
        self.assertIn("real_cmdr_whole@4", every)
        self.assertEqual(len(every), len(set(every)))
        self.assertEqual(len(every), len(run.ROWS))
        flat = [r for j in range(1, 49) for r in shard.deal_rows(every, j, 48)]
        self.assertEqual(sorted(flat), sorted(every))

    def test_every_published_row_is_in_the_bench_all_union(self):
        import run
        import speed_sections as ss
        import regress
        with open(regress.BASELINE) as fh:
            every = set(shard.all_rows(json.load(fh), regress.load_gate_rows(regress.GATE_ROWS)))
        for name, seats in (ss.SIM, ss.WHOLE, ss.DECISION):
            self.assertIn(f"{name}@{seats}", every)
        for name in run.COUNTS:
            self.assertIn(f"{name}@4", every, name)

    def test_cli_subprocess(self):
        p = subprocess.run([sys.executable, os.path.join(HERE, "shard.py"), "test", "2/2"], capture_output=True, text=True)
        self.assertEqual(p.returncode, 0, p.stderr)
        self.assertTrue(all(ln.startswith("//crates/") for ln in p.stdout.split()))
        p = subprocess.run([sys.executable, os.path.join(HERE, "shard.py"), "test", "3/2"], capture_output=True, text=True)
        self.assertEqual(p.returncode, 2)


class BenchMatrix(unittest.TestCase):
    def test_default_is_48(self):
        for v in (None, "", "  ", "x", "4.5"):
            m = json.loads(shard.bench_matrix(v))
            self.assertEqual((len(m), m[0], m[-1]), (48, "1/48", "48/48"), v)

    def test_variable_sets_the_count_within_bounds(self):
        self.assertEqual(json.loads(shard.bench_matrix("3")), ["1/3", "2/3", "3/3"])
        self.assertEqual(len(json.loads(shard.bench_matrix("0"))), 1)
        self.assertEqual(len(json.loads(shard.bench_matrix("5000"))), shard.BENCH_SHARDS_MAX)

    def test_cli(self):
        p = subprocess.run([sys.executable, os.path.join(HERE, "shard.py"), "bench-matrix"], capture_output=True, text=True)
        self.assertEqual(p.returncode, 0, p.stderr)
        self.assertEqual(len(json.loads(p.stdout)), 48)
        p = subprocess.run([sys.executable, os.path.join(HERE, "shard.py"), "bench-matrix", "2"], capture_output=True, text=True)
        self.assertEqual(json.loads(p.stdout), ["1/2", "2/2"])


if __name__ == "__main__":
    unittest.main()
