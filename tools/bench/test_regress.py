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
                    rc = r.main(["--baseline", b, "--from", m, "--gate-rows", rows,
                                 "--reference", os.path.join(tmp, "no-reference.json")])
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
    def test_the_five_row_queue_list_is_gone(self):
        self.assertNotIn("queue", json.load(open(r.GATE_ROWS)))
        self.assertFalse(hasattr(r, "load_queue_rows"))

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


class Measure(unittest.TestCase):
    def test_the_five_row_queue_list_is_gone(self):
        self.assertNotIn("queue", json.load(open(r.GATE_ROWS)))
        self.assertFalse(hasattr(r, "load_queue_rows"))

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
            args = ["--baseline", b, "--from", m, "--gate-rows", "/nonexistent", "--reference", "/nonexistent"]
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


class RefreshGuard(unittest.TestCase):
    """`--refresh --from`: a regression is never written as the baseline."""

    def run_refresh(self, t, legal=200.0, force=False, gate_rows=None, within=False, reference=None,
                    old_extra=(), fresh_extra=()):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        d = tmp.name
        bp, fp = os.path.join(d, "baseline.json"), os.path.join(d, "fresh.json")
        old = base()
        old["results"] += list(old_extra)
        json.dump(old, open(bp, "w"))
        fresh = {"schema": 1, "commit": "def", "backend": "callgrind",
                 "results": [{"bench": "transition", "seats": 4, "instructions": t},
                             {"bench": "legal", "seats": 4, "instructions": legal}] + list(fresh_extra)}
        json.dump(fresh, open(fp, "w"))
        argv = ["--refresh", "--baseline", bp, "--from", fp, "--gate-rows", os.path.join(d, "none.json"),
                "--reference", os.path.join(d, "no-reference.json")]
        if reference is not None:
            json.dump(reference, open(os.path.join(d, "no-reference.json"), "w"))
        if force:
            argv.append("--force")
        self.held = os.path.join(d, "held.md")
        self.held_json = os.path.join(d, "held.json")
        if within:
            argv += ["--within-tolerance", "--held-out", self.held, "--held-json", self.held_json]
        out = io.StringIO()
        env = {"GITHUB_STEP_SUMMARY": os.path.join(d, "summary.md")}
        with unittest.mock.patch.dict(os.environ, env), \
                unittest.mock.patch.object(r.subprocess, "run", return_value=unittest.mock.Mock(returncode=0)), \
                redirect_stdout(out):
            rc = r.main(argv)
        self.doc = json.load(open(bp))
        written = self.doc["commit"]
        summary = open(env["GITHUB_STEP_SUMMARY"]).read() if os.path.exists(env["GITHUB_STEP_SUMMARY"]) else ""
        return rc, written, summary, out.getvalue()

    def test_regression_is_refused_and_summarised(self):
        rc, written, summary, out = self.run_refresh(1100.0)
        self.assertEqual(rc, 3)
        self.assertEqual(written, "abc")
        self.assertIn("REGRESSED", summary)
        self.assertIn("transition@4", summary)
        self.assertIn("REFUSED", out)

    def test_within_tolerance_and_better_are_written(self):
        rc, written, summary, _ = self.run_refresh(1010.0, legal=150.0)
        self.assertEqual((rc, written, summary), (0, "def", ""))

    def test_force_writes_a_regression(self):
        rc, written, _, _ = self.run_refresh(1100.0, force=True)
        self.assertEqual((rc, written), (0, "def"))

    def counts(self):
        return {r["bench"]: r["instructions"] for r in self.doc["results"]}

    def test_within_tolerance_holds_only_the_row_over_tolerance(self):
        rc, written, summary, out = self.run_refresh(1100.0, legal=150.0, within=True)
        self.assertEqual((rc, written), (4, "def"))
        self.assertEqual(self.counts(), {"transition": 1000.0, "legal": 150.0})  # held keeps the old pin
        text = open(self.held).read()
        self.assertIn("transition@4", text)
        self.assertNotIn("legal@4", text)
        self.assertIn("rows held", summary)
        self.assertIn("HELD", out)

    def test_within_tolerance_all_in_tolerance_is_green_and_writes_no_held_file(self):
        rc, written, summary, _ = self.run_refresh(1010.0, legal=150.0, within=True)
        self.assertEqual((rc, written, summary), (0, "def", ""))
        self.assertEqual(self.counts(), {"transition": 1010.0, "legal": 150.0})
        self.assertFalse(os.path.exists(self.held))

    def test_within_tolerance_never_publishes_a_regression_like_force(self):
        _, _, _, _ = self.run_refresh(1100.0, force=True)
        self.assertEqual(self.counts()["transition"], 1100.0)
        self.run_refresh(1100.0, within=True)
        self.assertEqual(self.counts()["transition"], 1000.0)

    def test_hold_rows_drops_a_missing_row_that_has_no_old_pin_and_keeps_one_that_has(self):
        old = base()
        fresh = {"results": [{"bench": "transition", "seats": 4, "instructions": 1100.0}]}
        vs = r.compare(old, {"transition@4": fresh["results"][0]}, ["transition@4", "legal@4"])
        doc = r.hold_rows(fresh, old, r.refusals(vs))
        self.assertEqual([(x["bench"], x["instructions"]) for x in doc["results"]], [("transition", 1000.0)])

    def test_refusals_ignore_a_row_with_no_baseline(self):
        vs = r.compare(base(), {"transition@4": {"instructions": 1000.0}, "legal@4": {"instructions": 200.0},
                                "new@4": {"instructions": 5.0}}, ["transition@4", "new@4"])
        self.assertEqual(r.refusals(vs), [])


if __name__ == "__main__":
    unittest.main()


def reference(drift=3.0, **rows):
    rows = rows or {"transition@4": 1000.0, "legal@4": 200.0}
    return {"schema": 1, "commit": "ref", "drift_pct": drift, "rows": rows}


class Drift(unittest.TestCase):
    """The fixed reference catches a row that climbs in steps each within tolerance of its moving pin."""

    def test_a_row_within_tolerance_of_its_pin_but_over_the_reference_drifts(self):
        # the pin was re-pinned to 1019 (+1.9% over the reference 1000), then the row measures 1038:
        # +1.86% over the pin, within the 2% tolerance, +3.8% over the reference
        doc = base()
        doc["results"][0]["instructions"] = 1019.0
        v = verdicts(doc, now(t=1038.0), ref=reference())
        self.assertEqual(v["transition@4"]["verdict"], "DRIFTED")
        self.assertTrue(v["transition@4"]["fails"])
        self.assertIn("over the fixed reference (drift limit 3.0%)", v["transition@4"]["message"])
        self.assertEqual(v["legal@4"]["verdict"], "equal")

    def test_without_the_reference_the_same_creep_passes(self):
        doc = base()
        doc["results"][0]["instructions"] = 1019.0
        self.assertEqual(verdicts(doc, now(t=1038.0))["transition@4"]["verdict"], "ok")

    def test_within_the_drift_limit_passes_and_a_row_without_a_reference_is_skipped(self):
        v = verdicts(base(), now(t=1019.0), ref=reference())
        self.assertEqual(v["transition@4"]["verdict"], "ok")
        self.assertAlmostEqual(v["transition@4"]["ref_pct"], 1.9)
        v = verdicts(base(), now(), ref=reference(**{"legal@4": 10.0}))
        self.assertEqual(v["transition@4"]["verdict"], "equal")
        self.assertEqual(v["legal@4"]["verdict"], "DRIFTED")

    def test_a_cheaper_row_passes(self):
        v = verdicts(base(), now(t=500.0), ref=reference())
        self.assertEqual(v["transition@4"]["verdict"], "better")

    def test_main_fails_on_drift_and_a_bad_reference_is_refused(self):
        with tempfile.TemporaryDirectory() as tmp:
            b, m, rp = (os.path.join(tmp, n) for n in ("b.json", "m.json", "ref.json"))
            doc = base()
            doc["results"][0]["instructions"] = 1019.0
            json.dump(doc, open(b, "w"))
            json.dump({"results": [{"bench": "transition", "seats": 4, "instructions": 1038.0},
                                   {"bench": "legal", "seats": 4, "instructions": 200.0}]}, open(m, "w"))
            argv = ["--baseline", b, "--from", m, "--gate-rows", os.path.join(tmp, "none.json"), "--reference", rp]
            json.dump(reference(), open(rp, "w"))
            out = io.StringIO()
            with redirect_stdout(out):
                self.assertEqual(r.main(argv), 1)
            self.assertIn("DRIFTED", out.getvalue())
            json.dump({"rows": {"transition": 1.0}}, open(rp, "w"))
            with redirect_stdout(io.StringIO()):
                self.assertEqual(r.main(argv), 1)

    def test_set_reference_copies_the_gated_rows_of_the_baseline(self):
        doc = r.make_reference(base())
        self.assertEqual(doc["rows"], {"transition@4": 1000.0, "legal@4": 200.0})
        self.assertEqual(doc["drift_pct"], r.DEFAULT_DRIFT_PCT)
        with tempfile.TemporaryDirectory() as tmp:
            b, rp = os.path.join(tmp, "b.json"), os.path.join(tmp, "ref.json")
            json.dump(base(), open(b, "w"))
            with redirect_stdout(io.StringIO()):
                self.assertEqual(r.main(["--set-reference", "--baseline", b, "--reference", rp,
                                         "--gate-rows", os.path.join(tmp, "none.json")]), 0)
            self.assertEqual(r.load_reference(rp)["rows"], doc["rows"])

    def test_the_committed_reference_is_well_formed_and_covers_every_gated_row(self):
        ref = r.load_reference(r.REFERENCE)
        self.assertIsNotNone(ref, "docs/hld/spec/bench-drift-reference.json is missing")
        _, _, gated = r.gate_config(r.load(r.BASELINE), r.load_gate_rows(r.GATE_ROWS))
        self.assertEqual(sorted(ref["rows"]), sorted(gated))

    def test_the_reference_is_an_owner_review_path(self):
        owners = open(os.path.join(r.ROOT, ".github", "CODEOWNERS")).read()
        self.assertIn("/docs/hld/spec/bench-drift-reference.json", owners)


class RefreshDrift(unittest.TestCase):
    """A refresh holds a row that drifted from the reference at the old pin, like one over tolerance."""
    run_refresh = RefreshGuard.run_refresh

    def test_drifted_row_is_held_and_the_others_written(self):
        # old pin 1000 within 2% of fresh 1015, but the reference is 980: +3.57% over it
        rc, _, _, out = self.run_refresh(1015.0, within=True, reference=reference(**{"transition@4": 980.0}))
        self.assertEqual(rc, 4)
        self.assertIn("fixed reference", out)
        self.assertIn("transition@4", open(self.held).read())
        self.assertEqual(self.doc["results"][0]["instructions"], 1000.0)

    def test_drifted_row_refuses_a_plain_refresh(self):
        rc, *_ = self.run_refresh(1015.0, reference=reference(**{"transition@4": 980.0}))
        self.assertEqual(rc, 3)


class WholeGame(unittest.TestCase):
    """A whole-game row whose game changed says so, with its cost per decision (D-BENCH-3X-1221 follow-up)."""

    def doc(self, instr, work=None, plays=None):
        row = {"bench": "real_cmdr_whole", "seats": 4, "instructions": instr}
        if work is not None:
            row["work_per_unit"] = work
        if plays is not None:
            row["plays"] = plays
        return row

    def test_same_game_says_nothing(self):
        self.assertIsNone(r.game_change(self.doc(100.0, 800, {"1": [800, "aa"]}), self.doc(130.0, 800, {"1": [800, "aa"]})))
        self.assertIsNone(r.game_change(self.doc(100.0), self.doc(130.0)))

    def test_a_longer_game_is_told_from_slower_code(self):
        # +30% a game, but 30% more decisions: the same cost per decision
        g = r.game_change(self.doc(100.0, 800), self.doc(130.0, 1040))
        self.assertEqual((g["work_base"], g["work_now"], g["per_decision_pct"]), (800, 1040, 0.0))
        # +30% a game over the same decisions: slower code
        self.assertIsNone(r.game_change(self.doc(100.0, 800), self.doc(130.0, 800)))

    def test_other_play_hashes_count_as_another_game(self):
        g = r.game_change(self.doc(100.0, 800, {"1": [800, "aa"]}), self.doc(110.0, 800, {"1": [800, "bb"]}))
        self.assertTrue(g["plays_changed"])
        self.assertEqual(g["per_decision_pct"], 10.0)

    def test_the_verdict_keeps_failing_and_names_the_change(self):
        old = base(rows=("real_cmdr_whole@4",))
        old["results"].append(self.doc(100.0, 800))
        v = r.compare(old, {"real_cmdr_whole@4": self.doc(130.0, 1040)})[0]
        self.assertEqual(v["verdict"], "REGRESSED")
        self.assertTrue(v["fails"])
        self.assertIn("the game changed", v["message"])
        self.assertIn("per decision +0.00%", v["message"])

    def test_a_changed_game_within_tolerance_is_a_note_not_a_failure(self):
        old = base(rows=("real_cmdr_whole@4",))
        old["results"].append(self.doc(100.0, 800))
        v = r.compare(old, {"real_cmdr_whole@4": self.doc(101.0, 790)})[0]
        self.assertFalse(v["fails"])
        self.assertTrue(v["message"].startswith("row real_cmdr_whole@4: the game changed"))

    def test_the_whole_game_and_commander_rows_are_gated(self):
        rows = r.load_gate_rows(r.GATE_ROWS)
        for k in ("real_cmdr_whole@4", "cmdr_mix@4", "cmdr_tokens@4", "search_tree_cmdr_s400@4",
                  "search_redeal_cmdr@4", "search_sim_cmdr_d48_fork@4"):
            self.assertIn(k, rows)


class HeldForOpsd(unittest.TestCase):
    """`--held-json`: the rows held, for opsd's culprit search; ungated rows over tolerance are listed, not held."""
    run_refresh = RefreshGuard.run_refresh

    def test_held_rows_are_written_as_json(self):
        rc, *_ = self.run_refresh(1100.0, within=True)
        self.assertEqual(rc, 4)
        doc = json.load(open(self.held_json))
        self.assertEqual((doc["baseline_commit"], doc["measured_commit"]), ("abc", "def"))
        self.assertEqual([(x["row"], x["base"], x["now"], x["verdict"]) for x in doc["rows"]],
                         [("transition@4", 1000.0, 1100.0, "REGRESSED")])

    def test_nothing_held_writes_no_json(self):
        rc, *_ = self.run_refresh(1010.0, within=True)
        self.assertEqual(rc, 0)
        self.assertFalse(os.path.exists(self.held_json))

    def test_an_ungated_row_over_tolerance_re_pins_and_is_listed(self):
        row = lambda n: {"bench": "real_cmdr_whole", "seats": 4, "instructions": n}  # noqa: E731
        rc, _, _, out = self.run_refresh(1010.0, within=True, old_extra=[row(100.0)], fresh_extra=[row(130.0)])
        self.assertEqual(rc, 0)
        counts = {x["bench"]: x["instructions"] for x in self.doc["results"]}
        self.assertEqual(counts["real_cmdr_whole"], 130.0)
        self.assertIn("Report-only rows over tolerance", open(self.held).read())
        self.assertIn("real_cmdr_whole@4", out)
        self.assertFalse(os.path.exists(self.held_json))
