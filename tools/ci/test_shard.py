"""Tests for tools/ci/shard.py: gate groups split into disjoint jobs that cover the group.

    python3 -m unittest tools/ci/test_shard.py
"""
import contextlib
import io
import json
import os
import re
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
import shard  # noqa: E402

QUERY = shard.query_targets
# No test here starts Bazel: every split crate has the same two made-up targets.
shard.query_targets = lambda root, dirs: {d: [f"//{d}:one", f"//{d}:two"] for d in dirs}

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
        for label, sec in cost["targets"].items():
            self.assertIn(label.split(":")[0][len("//crates/"):], crates)
            self.assertGreaterEqual(sec, 0)
        self.assertTrue(cost["test"])
        for name, sec in cost["test"].items():
            self.assertIn(name, crates)
            self.assertGreaterEqual(sec, 0)
        sys.path.insert(0, os.path.join(ROOT, "tools", "bench"))
        import regress
        with open(regress.BASELINE) as fh:
            dealt = shard.all_rows(json.load(fh), regress.load_gate_rows(regress.GATE_ROWS))
        for row in cost["bench"]:
            self.assertIn(row, dealt)

    def test_missing_cost_file_is_empty(self):
        self.assertEqual(shard.load_cost(os.path.join(HERE, "no-such-cost.json")), {"test": {}, "targets": {}, "bench": {}})

    def test_empty_shard_prints_nothing(self):
        self.assertEqual(shard.test_patterns([("crates/a", 1)], 2, 3), [])


class ByTarget(unittest.TestCase):
    W = [("crates/big", 100), ("crates/a", 10), ("crates/b", 10)]
    T = {"crates/big": ["//crates/big:fresh", "//crates/big:h1", "//crates/big:h2", "//crates/big:l"]}
    S = {"//crates/big:h1": 60, "//crates/big:h2": 50, "//crates/big:l": 5}

    def run_by(self, k, only=None):
        return [shard.test_patterns(self.W, i, k, only, self.T, self.S) for i in range(1, k + 1)]

    def ran(self, outs):
        """Every unit each shard runs; shard 1's `//...` is everything it does not take out."""
        every = [u if u.startswith("//") else "//%s/..." % u for u, _ in shard.units(self.W, self.T, self.S)]
        got = []
        for out in outs:
            if out[:1] == ["//..."]:
                got += [u for u in every if "-" + u not in out]
            else:
                got += out
        return sorted(got), sorted(every)

    def test_every_target_once_and_an_unrecorded_one_runs(self):
        for k in range(1, 8):
            got, every = self.ran(self.run_by(k))
            self.assertEqual(got, every, k)
        self.assertIn("//crates/big:fresh", self.ran(self.run_by(3))[0])

    def test_one_shard_is_everything(self):
        self.assertEqual(self.run_by(1), [["//..."]])
        self.assertEqual(shard.heavy_crates(self.W, 1), [])

    def test_only_the_heavy_crate_is_split(self):
        self.assertEqual(shard.heavy_crates(self.W, 3), ["crates/big"])

    def test_heavy_targets_are_apart(self):
        for out in self.run_by(3):
            self.assertFalse("//crates/big:h1" in out and "//crates/big:h2" in out)

    def test_unrecorded_weighs_the_median(self):
        w = dict(shard.units(self.W, self.T, self.S))
        self.assertEqual(w["//crates/big:fresh"], 51)
        self.assertEqual(dict(shard.units(self.W, self.T, {}))["//crates/big:h1"], shard.UNRECORDED + 1)

    def check_only(self, labels, k):
        """Which shard builds the split crate, after every label is run exactly once."""
        t = {"crates/big": labels}
        outs = [shard.test_patterns(self.W, i, k, {"//crates/big/...", "//tools/x/..."}, t, self.S) for i in range(1, k + 1)]
        self.assertIn("//tools/x/...", outs[0])
        got, hosts = [], []
        for n, out in enumerate(outs):
            if "//crates/big/..." in out:
                hosts.append(n)
                ran = [u for u in labels if "-" + u not in out]
                self.assertTrue(ran, "a shard that builds a crate has a test of it")
                got += ran
                minus = [x.startswith("-") for x in out]
                self.assertEqual(minus, sorted(minus), "minus lines last")
            else:
                got += [u for u in out if u in labels]
                self.assertFalse([u for u in out if u.startswith("-")])
        self.assertEqual(sorted(got), sorted(labels), k)
        self.assertEqual(shard.misrun(outs, labels), [], k)
        return hosts

    def test_a_target_run_by_no_shard_or_two_is_found(self):
        label = "//crates/big/sub:x"
        self.assertEqual(shard.misrun([["//crates/big/sub/..."], []], [label]), [])
        self.assertEqual(shard.misrun([["//crates/big/...", "-" + label], []], [label]), [(label, 0)])
        self.assertEqual(shard.misrun([["//..."], [label]], [label]), [(label, 2)])

    def test_the_script_is_red_when_a_target_is_in_no_shard(self):
        real = shard.test_patterns
        shard.test_patterns = lambda *a: []
        try:
            self.assertEqual(run_main(["test", "1/2"])[0], 1)
        finally:
            shard.test_patterns = real

    def test_only(self):
        for k in range(2, 8):
            self.assertEqual(len(self.check_only(self.T["crates/big"], k)), 1, k)

    def test_only_runs_a_package_below_a_split_crate(self):
        for k in range(2, 6):
            self.check_only(["//crates/big/sub:x", "//crates/big:h1", "//crates/big:h2"], k)

    def test_only_builds_a_split_crate_whose_tests_shard_one_does_not_hold(self):
        w = [("crates/a", 500), ("crates/big", 400)]
        t = {"crates/big": ["//crates/big:h1", "//crates/big:h2"]}
        s = {"//crates/big:h1": 200, "//crates/big:h2": 100}
        outs = [shard.test_patterns(w, i, 3, {"//crates/big/..."}, t, s) for i in (1, 2, 3)]
        self.assertEqual(outs, [[], ["//crates/big/...", "-//crates/big:h2"], ["//crates/big:h2"]])

    def test_query_leaves_manual_targets_out_and_a_failed_one_is_an_error(self):
        with tempfile.TemporaryDirectory() as root:
            os.mkdir(os.path.join(root, ".bin"))
            tool = os.path.join(root, ".bin", "bazelisk")
            with open(tool, "w") as fh:
                fh.write('#!/bin/sh\necho "$@" >asked\necho //crates/big:h1\necho //crates/big/sub:x\n')
            os.chmod(tool, 0o755)
            self.assertEqual(QUERY(root, ["crates/big"]), {"crates/big": ["//crates/big/sub:x", "//crates/big:h1"]})
            with open(os.path.join(root, "asked")) as fh:
                self.assertIn('except attr("tags", "manual", set(//crates/big/...))', fh.read())
            with open(tool, "w") as fh:
                fh.write("#!/bin/sh\nexit 7\n")
            with self.assertRaises(subprocess.CalledProcessError):
                QUERY(root, ["crates/big"])

    def test_record(self):
        with tempfile.TemporaryDirectory() as tmp:
            cost, bep, log = (os.path.join(tmp, n) for n in ("cost.json", "bep.json", "job.log"))
            with open(cost, "w") as fh:
                json.dump({"test": {"x": 9, "y": 7}, "targets": {"//crates/x:old": 4}, "bench": {}}, fh)
            label = {"testResult": {"label": "//crates/x:t"}}
            with open(bep, "w") as fh:
                fh.write(json.dumps({"id": label, "testResult": {"status": "PASSED", "testAttemptDurationMillis": "20400"}}))
            with open(log, "w") as fh:
                fh.write("Z [1 / 2] Testing //crates/x:t; 31s linux-sandbox\nZ [1 / 2] Testing //crates/x:u; 90s disk-cache\n")
            shard.record([bep, log], cost)
            doc = shard.load_cost(cost)
            self.assertEqual(doc["targets"], {"//crates/x:old": 4, "//crates/x:t": 31})
            self.assertEqual(doc["test"], {"x": 35, "y": 7})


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
        outs = [run_main(["test", f"{i}/2", "--only", p]) for i in (1, 2)]
        self.assertEqual([rc for rc, _ in outs], [0, 0])
        lines = [ln for _, o in outs for ln in o.split()]
        self.assertEqual(lines, ["//crates/gx-core/..."])


BENCH_PLAN_LIMIT = 1500  # estimated wall seconds of a shard: 25 of the job's 30 minutes


class MainOnly(unittest.TestCase):
    def test_every_target_runs_once_for_any_count(self):
        for k in range(1, 9):
            got = [t for i in range(1, k + 1) for t in shard.main_only(i, k)]
            self.assertEqual(sorted(got), sorted(shard.MAIN_ONLY), k)

    def test_the_last_shards_come_first(self):
        self.assertEqual(shard.main_only(4, 4, ["a", "b", "c"]), ["a"])
        self.assertEqual(shard.main_only(1, 4, ["a", "b", "c"]), [])

    def test_only_the_run_on_main_names_them(self):
        rc, out = run_main(["test", "4/4"])
        self.assertEqual((rc, [t for t in shard.MAIN_ONLY if t in out]), (0, []))
        rc, out = run_main(["test", "4/4", "--main"])
        self.assertEqual((rc, out.splitlines()[-len(shard.main_only(4, 4)):]), (0, shard.main_only(4, 4)))
        with open(os.path.join(shard.ROOT, "tools", "gate.sh")) as fh:
            calls = [ln for ln in fh if "shard.py test" in ln]
        self.assertEqual(["--main" in ln for ln in calls], [False, False, True])

    def test_each_is_a_manual_shard_of_its_crate_with_a_test_to_run(self):
        # A letter no test function carries would run nothing and pass.
        by_file = {}
        for t in shard.MAIN_ONLY:
            crate, name = t[2:].split(":")
            stem, letter = name.rsplit("_", 1)
            by_file.setdefault((crate, stem), []).append(letter)
        for (crate, stem), ran in by_file.items():
            with open(os.path.join(shard.ROOT, crate, "BUILD.bazel")) as fh:
                build = fh.read()
            with open(os.path.join(shard.ROOT, crate, "tests", stem + ".rs")) as fh:
                tests = fh.read()
            letters = re.findall(r'"(\w+)"', re.search(r'"%s": \[([^]]*)\]' % stem, build).group(1))
            pr = re.search(r'pr_shards = \{[^}]*"%s": \[([^]]*)\]' % stem, build)
            pr = re.findall(r'"(\w+)"', pr.group(1)) if pr else []
            self.assertEqual(ran, [x for x in letters if x not in pr], stem)
            self.assertRegex(build, r'manual = \[[^]]*"%s"' % stem)
            for letter in ran:
                self.assertRegex(tests, r"_shard_%s\b" % letter, stem)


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
        cost = {"a": 1, "b": 1, "heavy": 50, "c": 1}
        self.assertEqual(shard.deal_rows_by_cost(rows, 1, 2, cost), ["heavy"])
        self.assertEqual(shard.deal_rows_by_cost(rows, 2, 2, cost), ["a", "b", "c"])
        self.assertEqual(shard.deal_rows_by_cost(rows, 1, 1, cost), rows)

    def test_a_row_without_a_recorded_cost_is_an_error(self):
        with self.assertRaises(shard.MissingCost) as cm:
            shard.deal_rows_by_cost(["a", "b", "c"], 1, 2, {"a": 1})
        self.assertIn("b, c", str(cm.exception))

    def test_every_dealt_row_has_a_recorded_cost(self):
        """The backstop: a row added to run.py ROWS, the baseline or the gate without a line in
        shard-cost.json fails here, not as a shard that ran out its 540 s (pins run 50764423712, shard 21)."""
        import regress
        with open(regress.BASELINE) as fh:
            doc = json.load(fh)
        gate = regress.load_gate_rows(regress.GATE_ROWS)
        cost = shard.load_cost()["bench"]
        every = shard.all_rows(doc, gate) + self.rows()
        self.assertEqual([r for r in every if r not in cost], [], "add these to shard-cost.json bench (see its about)")

    def test_no_bench_shard_plans_more_than_the_limit(self):
        """At the default count each bench-all shard's estimated wall (recorded seconds times BENCH_WALL_FACTOR, the
        parallel rows of a shard measured at 0.103) is at most BENCH_PLAN_LIMIT. The job has 30 minutes
        (D-BENCH-DAILY-1221), the inner deadline 26, and the plan leaves the rest as margin. A shard also holds
        no less than its heaviest row: the dealing is heaviest first to the lightest shard."""
        cost = shard.load_cost()["bench"]
        b = shard.bench_default_shards()
        planned = [shard.BENCH_WALL_FACTOR * sum(cost[r] for r in shard.bench_all_rows(j, b)) for j in range(1, b + 1)]
        self.assertLessEqual(max(planned), BENCH_PLAN_LIMIT, planned)

    def test_skipped_rows_are_not_dealt_and_no_shard_is_empty(self):
        """16 shards of 80 held only skipped @8 rows and paid a build for nothing. Now the rows the baseline marks
        `waiting` ride in shard 1 (free) and every shard has a measurable row."""
        import regress
        with open(regress.BASELINE) as fh:
            doc = json.load(fh)
        skipped = set(shard.skipped_rows(doc))
        self.assertTrue(skipped)
        b = shard.bench_default_shards()
        for j in range(1, b + 1):
            mine = shard.bench_all_rows(j, b)
            self.assertTrue([r for r in mine if r not in skipped], j)
            if j > 1:
                self.assertFalse(skipped & set(mine), j)
        self.assertTrue(skipped <= set(shard.bench_all_rows(1, b)))

    def test_default_shard_count_follows_the_recorded_cost(self):
        import regress
        with open(regress.BASELINE) as fh:
            rows, _ = shard.bench_all_plan(json.load(fh), regress.load_gate_rows(regress.GATE_ROWS))
        cost = shard.load_cost()["bench"]
        total = sum(cost[r] for r in rows)
        want = max(shard.BENCH_SHARDS_MIN, -(-int(total * shard.BENCH_WALL_FACTOR) // shard.BENCH_PLAN_WALL))
        self.assertEqual(shard.bench_default_shards(), want)

    def test_cli_missing_cost_exits_1(self):
        real = shard.load_cost
        shard.load_cost = lambda path=shard.COST: {"test": {}, "targets": {}, "bench": {}}
        try:
            rc, _ = run_main(["bench-all", "1/80"])
        finally:
            shard.load_cost = real
        self.assertEqual(rc, 1)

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

    def test_all_rows_measures_the_rows_kept_from_an_older_run_first(self):
        doc = {"results": [{"bench": "a", "seats": 4}, {"bench": "b", "seats": 4, "measured_at": "old"},
                           {"bench": "c", "seats": 4}, {"bench": "d", "seats": 4, "measured_at": "old"}]}
        self.assertEqual(shard.all_rows(doc)[:4], ["b@4", "d@4", "a@4", "c@4"])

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
    def test_default_follows_the_recorded_cost(self):
        n = shard.bench_default_shards()
        for v in (None, "", "  ", "x", "4.5"):
            m = json.loads(shard.bench_matrix(v))
            self.assertEqual((len(m), m[0], m[-1]), (n, f"1/{n}", f"{n}/{n}"), v)

    def test_variable_sets_the_count_within_bounds(self):
        self.assertEqual(json.loads(shard.bench_matrix("3")), ["1/3", "2/3", "3/3"])
        self.assertEqual(len(json.loads(shard.bench_matrix("0"))), 1)
        self.assertEqual(len(json.loads(shard.bench_matrix("5000"))), shard.BENCH_SHARDS_MAX)

    def test_cli(self):
        p = subprocess.run([sys.executable, os.path.join(HERE, "shard.py"), "bench-matrix"], capture_output=True, text=True)
        self.assertEqual(p.returncode, 0, p.stderr)
        self.assertEqual(len(json.loads(p.stdout)), shard.bench_default_shards())
        p = subprocess.run([sys.executable, os.path.join(HERE, "shard.py"), "bench-matrix", "2"], capture_output=True, text=True)
        self.assertEqual(json.loads(p.stdout), ["1/2", "2/2"])


if __name__ == "__main__":
    unittest.main()
