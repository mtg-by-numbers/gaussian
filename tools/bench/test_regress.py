"""Tests for tools/bench/regress.py: the comparison against the baseline, on fixture JSON.

  python3 -m unittest tools/bench/test_regress.py

No test runs valgrind or cargo: `compare`, `verdict_lines` and `merge_refresh` are pure.
"""
import io
import json
import os
import sys
import tempfile
import unittest
import unittest.mock
from contextlib import redirect_stdout

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import issue  # noqa: E402
import paths  # noqa: E402
import regress as r  # noqa: E402


def base(mode="enforce", rows=("transition@4", "legal@4"), **extra):
    doc = {"schema": 1, "commit": "abc", "backend": "callgrind",
           "gate": {"mode": mode, "tolerance_pct": 2.0, "rows": list(rows)},
           "results": [{"bench": "transition", "seats": 4, "instructions": 1000.0},
                       {"bench": "legal", "seats": 4, "instructions": 200.0},
                       {"bench": "real_game", "seats": 8, "instructions": None}]}
    doc.update(extra)
    return doc


def now(t=1000.0, legal=200.0):
    return {"transition@4": {"instructions": t}, "legal@4": {"instructions": legal}}


def verdicts(doc, measured, **kw):
    return {v["row"]: v for v in r.compare(doc, measured, **kw)}


class Compare(unittest.TestCase):
    def test_pass_within_tolerance(self):
        v = verdicts(base(), now(t=1019.0))
        self.assertEqual(v["transition@4"]["verdict"], "ok")
        self.assertEqual(v["legal@4"]["verdict"], "equal")
        lines, rc = r.verdict_lines(list(v.values()), "enforce")
        self.assertEqual(rc, 0)
        self.assertIn("PASS", lines[-1])

    def test_fail_over_tolerance(self):
        v = verdicts(base(), now(t=1030.0))
        t = v["transition@4"]
        self.assertTrue(t["fails"])
        self.assertEqual(t["verdict"], "REGRESSED")
        self.assertIn("row transition@4 is +3.00% over baseline", t["message"])
        self.assertIn("either recover it or ask the owner to approve a new baseline", t["message"])
        lines, rc = r.verdict_lines(list(v.values()), "enforce")
        self.assertEqual(rc, 1)
        self.assertIn("FAIL on 1 row", lines[-1])

    def test_improvement_passes_without_baseline_edit(self):
        v = verdicts(base(), now(t=500.0, legal=100.0))
        self.assertEqual({x["verdict"] for x in v.values()}, {"better"})
        self.assertEqual(r.verdict_lines(list(v.values()), "enforce")[1], 0)

    def test_missing_row_fails(self):
        v = verdicts(base(), {"legal@4": {"instructions": 200.0}})
        self.assertEqual(v["transition@4"]["verdict"], "missing")
        self.assertTrue(v["transition@4"]["fails"])
        self.assertIn("did not list or measure it", v["transition@4"]["message"])

    def test_new_row_without_baseline_fails(self):
        for row in ("search_sim_d8_mark@4", "real_game@8"):
            doc = base(rows=("transition@4", row))
            v = verdicts(doc, dict(now(), **{row: {"instructions": 5.0}}))
            self.assertEqual(v[row]["verdict"], "no baseline")
            self.assertTrue(v[row]["fails"])
            self.assertIn(f"row {row} has no baseline count", v[row]["message"])
            self.assertEqual(r.verdict_lines(list(v.values()), "enforce")[1], 1)

    def test_tolerance_override_per_row(self):
        doc = base()
        doc["results"][0]["tolerance_pct"] = 5.0
        self.assertEqual(verdicts(doc, now(t=1040.0))["transition@4"]["verdict"], "ok")
        self.assertEqual(verdicts(doc, now(t=1060.0))["transition@4"]["verdict"], "REGRESSED")
        doc["results"][1]["tolerance_pct"] = 0.0
        self.assertEqual(verdicts(doc, now(legal=200.5))["legal@4"]["verdict"], "REGRESSED")

    def test_default_tolerance_from_gate(self):
        doc = base()
        doc["gate"]["tolerance_pct"] = 1.0
        self.assertTrue(verdicts(doc, now(t=1015.0))["transition@4"]["fails"])
        del doc["gate"]["tolerance_pct"]
        self.assertEqual(r.gate_config(doc)[1], r.DEFAULT_TOLERANCE_PCT)

    def test_not_run_fails_only_under_ci(self):
        m = dict(now(), **{"transition@4": {"skipped": "release absent"}})
        self.assertFalse(verdicts(base(), m)["transition@4"]["fails"])
        self.assertTrue(verdicts(base(), m, ci=True)["transition@4"]["fails"])

    def test_a_bench_error_fails_everywhere(self):
        m = dict(now(), **{"legal@4": {"error": "exit 101", "instructions": None}})
        v = verdicts(base(), m)["legal@4"]
        self.assertEqual((v["verdict"], v["fails"]), ("error", True))

    def test_report_mode_passes_and_says_what_would_fail(self):
        v = list(verdicts(base(mode="report"), now(t=2000.0)).values())
        lines, rc = r.verdict_lines(v, "report")
        self.assertEqual(rc, 0)
        self.assertIn("would FAIL on 1 row", lines[-1])
        self.assertIn("+100.00% over baseline", lines[0])

    def test_bad_mode_is_refused(self):
        with self.assertRaises(ValueError):
            r.gate_config(base(mode="off"))


class Main(unittest.TestCase):
    def run_main(self, doc, measured, env_ci=False, gate_rows=None):
        with tempfile.TemporaryDirectory() as tmp:
            b, m = os.path.join(tmp, "b.json"), os.path.join(tmp, "m.json")
            json.dump(doc, open(b, "w"))
            json.dump({"results": [dict(bench=k.split("@")[0], seats=int(k.split("@")[1]), **v)
                                   for k, v in measured.items()]}, open(m, "w"))
            old = os.environ.get("CI")
            os.environ["CI"] = "true" if env_ci else "false"
            try:
                out = io.StringIO()
                with redirect_stdout(out):
                    rows = os.path.join(tmp, "gr.json")
                    if gate_rows is not None:
                        json.dump({"rows": gate_rows}, open(rows, "w"))
                    rc = r.main(["--baseline", b, "--from", m, "--gate-rows", rows])
            finally:
                if old is None:
                    del os.environ["CI"]
                else:
                    os.environ["CI"] = old
            return rc, out.getvalue()

    def test_enforce_fails_report_passes(self):
        rc, out = self.run_main(base(), now(t=1100.0))
        self.assertEqual(rc, 1)
        self.assertIn("transition@4", out)
        self.assertIn("REGRESSED", out)
        rc, out = self.run_main(base(mode="report"), now(t=1100.0))
        self.assertEqual(rc, 0)
        self.assertIn("report mode: would FAIL", out)

    def test_gate_rows_file_adds_rows_to_the_gate(self):
        doc = base(mode="enforce")
        measured = now()
        measured["fork@4"] = {"instructions": 500.0}
        doc["results"].append({"bench": "fork", "seats": 4, "instructions": 400.0})
        rc, out = self.run_main(doc, measured)
        self.assertEqual(rc, 0, "without the file fork@4 is not gated")
        self.assertNotIn("fork@4", out)
        rc, out = self.run_main(doc, measured, gate_rows=["fork@4"])
        self.assertEqual(rc, 1)
        self.assertIn("fork@4", out)
        self.assertIn("row fork@4 is +25.00% over baseline", out)

    def test_gate_rows_row_without_baseline_count_fails(self):
        rc, out = self.run_main(base(), now(), gate_rows=["blob@4"])
        self.assertEqual(rc, 1)
        self.assertIn("row blob@4 has no baseline count", out)

    def test_not_run_row_under_ci_fails_and_says_what_the_runner_needs(self):
        measured = now()
        measured["legal@4"] = {"skipped": "no oracle-grammar release"}
        rc, out = self.run_main(base(), measured, env_ci=True)
        self.assertEqual(rc, 1)
        self.assertIn("ERROR: rows did not run", out)
        self.assertIn(".cards/oracle-grammar", out)
        self.assertIn("tools/cards/fetch.sh", out)
        rc, out = self.run_main(base(), measured, env_ci=False)
        self.assertEqual(rc, 0)
        self.assertIn("WARNING: rows did not run", out)

    def test_the_committed_baseline_is_armed_and_a_regression_exits_non_zero(self):
        doc = r.load(r.BASELINE)
        self.assertEqual(doc["gate"]["mode"], "enforce")
        _, _, rows = r.gate_config(doc, r.load_gate_rows(r.GATE_ROWS))
        k = rows[0]
        b = next(x for x in doc["results"] if r.key(x) == k)
        measured = {k: {"instructions": b["instructions"] * 1.5}}
        v = r.compare(doc, measured, [k])
        self.assertEqual(r.verdict_lines(v, "enforce")[1], 1)

    def test_the_committed_baseline_is_well_formed(self):
        doc = r.load(r.BASELINE)
        mode, tol, rows = r.gate_config(doc, r.load_gate_rows(r.GATE_ROWS))
        self.assertIn(mode, r.MODES)
        self.assertGreater(tol, 0)
        have = {r.key(x) for x in doc["results"] if x.get("instructions") is not None}
        self.assertTrue(rows)
        self.assertEqual([k for k in rows if k not in have], [], "every gated row has a baseline count")


class Measure(unittest.TestCase):
    def test_the_measured_program_runs_in_a_fixed_environment(self):
        self.assertEqual(sorted(r.run.MEASURE_ENV), ["PATH"])

    def setUp(self):
        self.saved = {k: os.environ.pop(k, None) for k in (r.run.WORKERS_ENV, r.run.TIMEOUT_ENV, r.run.SCRATCH_ENV)}

    def tearDown(self):
        for k, v in self.saved.items():
            os.environ.pop(k, None)
            if v is not None:
                os.environ[k] = v

    def test_workers_default_to_half_the_cores_at_most_eight(self):
        want = max(1, min(8, (os.cpu_count() or 2) // 2))
        self.assertEqual(r.run.workers(), want)
        self.assertEqual(r.run.workers(1), 1)
        os.environ[r.run.WORKERS_ENV] = "3"
        self.assertEqual(r.run.workers(), 3)
        self.assertEqual(r.run.workers(2), 2)
        os.environ[r.run.WORKERS_ENV] = "0"
        self.assertEqual(r.run.workers(), 1)

    def test_timeout_has_a_default_and_an_override(self):
        self.assertEqual(r.run.timeout(), r.run.DEFAULT_TIMEOUT)
        os.environ[r.run.TIMEOUT_ENV] = "90"
        self.assertEqual(r.run.timeout(), 90.0)

    def test_scratch_is_under_the_workspace_never_tmp(self):
        d = r.run.scratch()
        self.assertTrue(d.startswith(os.path.abspath(r.ROOT) + os.sep), d)
        self.assertFalse(d.startswith("/tmp"), d)

    def test_the_environment_record_names_no_cpu_vendor(self):
        env = r.run.environment("callgrind")
        for k in ("counter", "compiler", "libc", "cpu", "kernel"):
            self.assertIn(k, env)
        self.assertNotIn("model name", str(env.get("cpu")))


class GateRows(unittest.TestCase):
    def test_merge_keeps_baseline_order_and_dedupes(self):
        doc = base(rows=("transition@4", "legal@4"))
        _, _, rows = r.gate_config(doc, ["fork@4", "legal@4", "fork@4", "blob@4"])
        self.assertEqual(rows, ["transition@4", "legal@4", "fork@4", "blob@4"])

    def test_an_absent_file_adds_nothing(self):
        self.assertEqual(r.load_gate_rows("/nonexistent/gate-rows.json"), [])
        self.assertEqual(r.load_gate_rows(None), [])

    def test_a_bad_file_is_refused(self):
        with tempfile.TemporaryDirectory() as tmp:
            p = os.path.join(tmp, "g.json")
            json.dump({"rows": ["transition"]}, open(p, "w"))
            with self.assertRaises(ValueError):
                r.load_gate_rows(p)

    def test_the_committed_file_names_the_proposed_rows(self):
        rows = r.load_gate_rows(r.GATE_ROWS)
        for k in ("search_mark@4", "trigger_wipe@4", "replace_choice@4", "fork@4", "blob@4",
                  "transition@8", "legal@8", "search_mark@8", "derive_dirty1@8"):
            self.assertIn(k, rows)
        self.assertEqual(len(rows), len(set(rows)))

    def test_the_owner_review_paths_exist(self):
        owners = open(os.path.join(r.ROOT, ".github", "CODEOWNERS")).read().splitlines()
        paths = [ln.split()[0] for ln in owners if ln.startswith("/")]
        for need in ("/crates/gx-bench/src/", "/tools/bench/run.py", "/tools/bench/regress.py",
                     "/tools/bench/gate-rows.json"):
            self.assertIn(need, paths)
        for p in paths:
            self.assertTrue(os.path.exists(os.path.join(r.ROOT, p.lstrip("/"))), f"CODEOWNERS names {p}, which is absent")


QUEUE = ["legal@4", "real_game@4", "real_cmdr_game@4", "transition@4", "cast_resolve@4"]


class QueueRows(unittest.TestCase):
    def test_the_committed_queue_is_the_five_rows_and_all_gated(self):
        queue = r.load_queue_rows(r.GATE_ROWS)
        self.assertEqual(sorted(queue), sorted(QUEUE))
        _, _, gated = r.gate_config(r.load(r.BASELINE), r.load_gate_rows(r.GATE_ROWS))
        self.assertEqual(r.select_rows(gated, queue), [k for k in gated if k in QUEUE])
        self.assertGreater(len(gated), len(queue))

    def test_select_keeps_gated_order_and_refuses_an_ungated_row(self):
        self.assertEqual(r.select_rows(["a@4", "b@4", "c@4"], ["c@4", "a@4"]), ["a@4", "c@4"])
        with self.assertRaises(ValueError):
            r.select_rows(["a@4"], ["z@4"])

    def test_no_file_no_queue(self):
        self.assertEqual(r.load_queue_rows("/nonexistent/gate-rows.json"), [])

    def test_the_gate_measures_without_cache_simulation(self):
        self.assertTrue(r.run.CACHE_SIM)
        with unittest.mock.patch.object(r.run, "pin_binary"), unittest.mock.patch.object(r.run, "listing", return_value=[]):
            r.measure_rows([])
        self.assertFalse(r.run.CACHE_SIM)
        r.run.CACHE_SIM = True

    def test_report_mode_and_json_on_a_regression(self):
        with tempfile.TemporaryDirectory() as tmp:
            b, m, out = (os.path.join(tmp, n) for n in ("b.json", "m.json", "v.json"))
            json.dump(base(), open(b, "w"))
            json.dump({"results": [{"bench": "transition", "seats": 4, "instructions": 1300.0},
                                   {"bench": "legal", "seats": 4, "instructions": 200.0}]}, open(m, "w"))
            args = ["--baseline", b, "--from", m, "--gate-rows", "/nonexistent"]
            with redirect_stdout(io.StringIO()):
                self.assertEqual(r.main(args), 1)
                self.assertEqual(r.main(args + ["--report", "--json", out]), 0)
                self.assertEqual(r.main(args + ["--rows", "legal@4"]), 0)
                self.assertEqual(r.main(args + ["--rows", "nope@4"]), 1)
            self.assertEqual([v["row"] for v in json.load(open(out))["verdicts"] if v["fails"]], ["transition@4"])


def fixture_meta():
    """A cargo-metadata fixture: bench -> core -> util; `other` is outside the closure."""
    def pkg(n, source=None):
        return {"id": n, "name": n, "source": source, "manifest_path": f"/w/crates/{n}/Cargo.toml"}
    return {"packages": [pkg("gx-bench"), pkg("core"), pkg("util"), pkg("other"), pkg("serde", "registry+x")],
            "resolve": {"nodes": [{"id": "gx-bench", "deps": [{"pkg": "core"}, {"pkg": "serde"}]},
                                  {"id": "core", "deps": [{"pkg": "util"}]},
                                  {"id": "util", "deps": []}, {"id": "serde", "deps": []},
                                  {"id": "other", "deps": [{"pkg": "core"}]}]}}


class Skip(unittest.TestCase):
    def test_the_closure_follows_the_graph_and_leaves_out_dependents(self):
        self.assertEqual(paths.crate_dirs(fixture_meta(), "/w"),
                         ["crates/core/", "crates/gx-bench/", "crates/util/"])

    def test_a_docs_only_diff_skips(self):
        prefs = paths.prefixes(fixture_meta(), "/w")
        files = ["docs/hld/01-x.md", "web/app.js", "ops/run.sh", "README.md", ".github/workflows/report.yml",
                 "crates/other/src/lib.rs"]
        self.assertEqual(paths.skip_reason(files, prefs),
                         "bench-regress: SKIP (no benchmarked path changed: 6 files)")

    def test_a_dependency_or_bench_input_does_not_skip(self):
        prefs = paths.prefixes(fixture_meta(), "/w")
        for f in ("crates/core/src/lib.rs", "crates/util/src/a.rs", "crates/gx-bench/src/x.rs", "Cargo.lock",
                  "tools/bench/run.py", "tools/gate.sh", ".github/workflows/gate.yml", "alloc/signoffs.toml",
                  "docs/hld/spec/bench-baseline.json"):
            self.assertIsNone(paths.skip_reason(["docs/a.md", f], prefs), f)

    def test_an_unreadable_diff_measures(self):
        self.assertIsNone(paths.skip_reason(None, paths.prefixes(fixture_meta(), "/w")))

    def test_a_prefix_is_a_directory_not_a_name_start(self):
        self.assertEqual(paths.touched(["crates/core-docs/a.md", "crates/core/a.rs"], ["crates/core/"]),
                         ["crates/core/a.rs"])

    def test_the_committed_graph_covers_every_outside_include(self):
        meta = paths.load_meta()
        dirs = paths.crate_dirs(meta)
        for need in ("crates/gx-bench/", "crates/gx-core/", "crates/gx-state/"):
            self.assertIn(need, dirs)
        self.assertNotIn("crates/gx-server/", dirs)
        hit = paths.benchmarked(paths.prefixes(meta))
        for src, tgt in paths.escaping_includes(paths.ROOT, dirs):
            self.assertTrue(hit(tgt), f"{src} includes {tgt}, which the skip does not watch")
        self.assertTrue(paths.skip_reason(["docs/hld/01-store-identity-zones.md", "web/x"], paths.prefixes(meta)))
        self.assertIsNone(paths.skip_reason(["crates/gx-core/src/lib.rs"], paths.prefixes(meta)))


class Issue(unittest.TestCase):
    def doc(self, t=1300.0):
        return {"commit": "abc", "verdicts": r.compare(base(), now(t=t), rows=["transition@4", "legal@4"])}

    def test_a_clean_run_writes_nothing(self):
        with tempfile.TemporaryDirectory() as tmp:
            v = os.path.join(tmp, "v.json")
            json.dump(self.doc(t=1000.0), open(v, "w"))
            with redirect_stdout(io.StringIO()):
                self.assertEqual(issue.main([v, "--head", "f" * 40, "--out", os.path.join(tmp, "o")]), 0)
            self.assertFalse(os.path.exists(os.path.join(tmp, "o")))

    def test_the_issue_names_the_row_the_range_and_the_numbers(self):
        title, body = issue.render(self.doc(), "b" * 40, "a" * 40, "o/r")
        self.assertIn("transition@4", title)
        self.assertNotIn("legal@4", title)
        self.assertIn("aaaaaaaaaa..bbbbbbbbbb", body)
        self.assertIn("o/r/compare/" + "a" * 40 + "..." + "b" * 40, body)
        self.assertIn("1,000.0", body)
        self.assertIn("1,300.0", body)
        self.assertIn("+30.00%", body)

    def test_no_earlier_passing_run(self):
        _, body = issue.render(self.doc(), "b" * 40)
        self.assertIn("no earlier passing run", body)


class Refresh(unittest.TestCase):
    def test_merge_keeps_carried_keys_and_tolerances(self):
        old = base(decisions_per_turn={"4": 32.9}, fallback={"backend": "perf"})
        old["results"][0]["tolerance_pct"] = 4.0
        fresh = {"schema": 1, "commit": "def", "backend": "callgrind",
                 "results": [{"bench": "transition", "seats": 4, "instructions": 900.0},
                             {"bench": "legal", "seats": 4, "instructions": 210.0}]}
        doc = r.merge_refresh(old, fresh)
        self.assertEqual(doc["commit"], "def")
        self.assertEqual(doc["decisions_per_turn"], {"4": 32.9})
        self.assertEqual(doc["gate"], old["gate"])
        self.assertEqual(doc["fallback"], {"backend": "perf"})
        self.assertEqual(doc["results"][0]["tolerance_pct"], 4.0)
        self.assertNotIn("tolerance_pct", doc["results"][1])
        self.assertEqual(doc["results"][0]["instructions"], 900.0)

    def test_fresh_fallback_wins(self):
        doc = r.merge_refresh(base(fallback={"backend": "old"}),
                              {"backend": "callgrind", "results": [], "fallback": {"backend": "new"}})
        self.assertEqual(doc["fallback"], {"backend": "new"})


if __name__ == "__main__":
    unittest.main()
