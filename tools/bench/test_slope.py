"""Tests for tools/bench/slope.py: the scaling-slope gate on fixture JSON.

  python3 -m unittest tools/bench/test_slope.py

No test runs valgrind or cargo: `slope_of`, `compare`, `verdict_lines` and
`merge_refresh` are pure.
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
import slope as s  # noqa: E402


def config(mode="enforce", rows=None):
    if rows is None:
        rows = [
            {"op": "legal", "axis": "perms", "from": 5, "to": 40, "baseline": 0.0, "ceiling": 2.0},
            {"op": "turn", "axis": "perms", "from": 5, "to": 40, "baseline": 19.0, "ceiling": 23.8},
        ]
    return {"schema": 1, "mode": mode, "rows": rows}


def pt_row(op, axis, lo, hi, y_lo, y_hi):
    return {"op": op, "axis": axis, "from": lo, "to": hi, "y_lo": y_lo, "y_hi": y_hi}


def measured_map(*items):
    return {s.key(x): x for x in items}


class Compare(unittest.TestCase):
    def test_a_slope_over_its_ceiling_fails(self):
        cfg = config(mode="enforce")
        # perms goes from 5*4=20 to 40*4=160 (dx=140): +5600 Ir -> slope 40.0 > 23.8
        m = measured_map(
            pt_row("legal", "perms", 5, 40, 4000.0, 4000.0),
            pt_row("turn", "perms", 5, 40, 10000.0, 15600.0),
        )
        vs = {v["row"]: v for v in s.compare(cfg, m)}
        t = vs["turn@perms"]
        self.assertTrue(t["fails"])
        self.assertEqual(t["verdict"], "REGRESSED")
        self.assertAlmostEqual(t["slope"], 40.0, places=3)
        self.assertIn("ceiling", t["message"])
        lines, rc = s.verdict_lines(list(vs.values()), "enforce")
        self.assertEqual(rc, 1)
        self.assertIn("FAIL on 1 row", lines[-1])

    def test_a_slope_under_its_ceiling_passes_without_an_edit(self):
        cfg = config(mode="enforce")
        # turn@perms improved from 19.0 to 10.0 (+1400 over dx=140); legal stayed flat at 0.0
        m = measured_map(
            pt_row("legal", "perms", 5, 40, 4000.0, 4000.0),
            pt_row("turn", "perms", 5, 40, 10000.0, 11400.0),
        )
        vs = {v["row"]: v for v in s.compare(cfg, m)}
        self.assertEqual(vs["legal@perms"]["verdict"], "equal")
        self.assertEqual(vs["turn@perms"]["verdict"], "better")
        self.assertFalse(vs["turn@perms"]["fails"])
        lines, rc = s.verdict_lines(list(vs.values()), "enforce")
        self.assertEqual(rc, 0)
        self.assertIn("PASS", lines[-1])

    def test_a_flat_op_gaining_one_loop_fails(self):
        cfg = config(
            mode="enforce",
            rows=[{"op": "legal", "axis": "perms", "from": 5, "to": 40, "baseline": 0.0, "ceiling": 2.0}],
        )
        # Flat: same Ir at 5 and 40 permanents per seat
        flat = measured_map(pt_row("legal", "perms", 5, 40, 4069.0, 4069.0))
        v_flat = s.compare(cfg, flat)
        self.assertEqual(v_flat[0]["slope"], 0.0)
        self.assertEqual(s.verdict_lines(v_flat, "enforce")[1], 0)

        # Linear: +10 Ir per permanent (dx = 140 -> +1400 Ir) from a single slot loop
        linear = measured_map(pt_row("legal", "perms", 5, 40, 4069.0, 5469.0))
        v_lin = s.compare(cfg, linear)
        self.assertAlmostEqual(v_lin[0]["slope"], 10.0, places=3)
        self.assertTrue(v_lin[0]["fails"])
        self.assertEqual(v_lin[0]["verdict"], "REGRESSED")
        self.assertEqual(s.verdict_lines(v_lin, "enforce")[1], 1)

    def test_report_mode_prints_and_passes(self):
        cfg = config(mode="report")
        m = measured_map(
            pt_row("legal", "perms", 5, 40, 4000.0, 6800.0),
            pt_row("turn", "perms", 5, 40, 10000.0, 15600.0),
        )
        vs = s.compare(cfg, m)
        lines, rc = s.verdict_lines(vs, "report")
        self.assertEqual(rc, 0)
        self.assertIn("report mode: would FAIL on 2 row(s)", lines[-1])
        self.assertIn("legal@perms", "\n".join(lines))

    def test_a_missing_row_is_a_failure_not_a_skip(self):
        cfg = config(mode="enforce")
        m = measured_map(pt_row("legal", "perms", 5, 40, 4000.0, 4000.0))
        vs = {v["row"]: v for v in s.compare(cfg, m)}
        self.assertEqual(vs["turn@perms"]["verdict"], "missing")
        self.assertTrue(vs["turn@perms"]["fails"])
        self.assertIn("was not measured", vs["turn@perms"]["message"])
        self.assertEqual(s.verdict_lines(list(vs.values()), "enforce")[1], 1)

    def test_error_row_fails(self):
        cfg = config(mode="enforce")
        m = measured_map(
            pt_row("legal", "perms", 5, 40, 4000.0, 4000.0),
            {"op": "turn", "axis": "perms", "error": "timed out"},
        )
        vs = {v["row"]: v for v in s.compare(cfg, m)}
        self.assertEqual((vs["turn@perms"]["verdict"], vs["turn@perms"]["fails"]), ("error", True))

    def test_missing_ceiling_fails(self):
        cfg = config(mode="enforce", rows=[{"op": "legal", "axis": "perms", "from": 5, "to": 40}])
        m = measured_map(pt_row("legal", "perms", 5, 40, 4000.0, 4000.0))
        vs = s.compare(cfg, m)
        self.assertEqual((vs[0]["verdict"], vs[0]["fails"]), ("no ceiling", True))

    def test_bad_mode_is_refused(self):
        with self.assertRaises(ValueError):
            s.gate_config(config(mode="off"))

    def test_non_perms_axis_uses_direct_unit_delta(self):
        # effects: 0 -> 64 (dx = 64, not scaled by seats)
        slope = s.slope_of("effects", 0, 64, 10000.0, 16400.0)
        self.assertAlmostEqual(slope, 100.0, places=3)
        # perms: 5 -> 40 at 4 seats (dx = 140)
        slope_p = s.slope_of("perms", 5, 40, 10000.0, 11400.0)
        self.assertAlmostEqual(slope_p, 10.0, places=3)


class Main(unittest.TestCase):
    def run_main(self, cfg, measured_rows, extra_args=(), env_ci=False):
        with tempfile.TemporaryDirectory() as tmp:
            cp, mp = os.path.join(tmp, "slopes.json"), os.path.join(tmp, "m.json")
            with open(cp, "w") as f:
                json.dump(cfg, f)
            with open(mp, "w") as f:
                json.dump({"measurements": measured_rows}, f)
            old = os.environ.get("CI")
            os.environ["CI"] = "true" if env_ci else "false"
            try:
                out = io.StringIO()
                with redirect_stdout(out):
                    rc = s.main(["--slopes", cp, "--from", mp] + list(extra_args))
            finally:
                if old is None:
                    del os.environ["CI"]
                else:
                    os.environ["CI"] = old
            return rc, out.getvalue()

    def test_no_valgrind_skips_locally_and_fails_in_ci(self):
        with tempfile.TemporaryDirectory() as tmp:
            cp = os.path.join(tmp, "slopes.json")
            with open(cp, "w") as f:
                json.dump(config(), f)
            with unittest.mock.patch.object(s.shutil, "which", return_value=None):
                out = io.StringIO()
                with unittest.mock.patch.dict(os.environ, {"CI": "false"}), redirect_stdout(out):
                    rc = s.main(["--slopes", cp])
                self.assertEqual(rc, 0)
                self.assertIn("SKIPPED: valgrind is not on PATH", out.getvalue())

                out = io.StringIO()
                with unittest.mock.patch.dict(os.environ, {"CI": "true"}), redirect_stdout(out):
                    rc = s.main(["--slopes", cp])
                self.assertEqual(rc, 1)
                self.assertIn("FAIL: valgrind is missing", out.getvalue())

    def test_report_flag_and_json_output(self):
        with tempfile.TemporaryDirectory() as tmp:
            out_json = os.path.join(tmp, "verdicts.json")
            m = [
                pt_row("legal", "perms", 5, 40, 4000.0, 6800.0),
                pt_row("turn", "perms", 5, 40, 10000.0, 11400.0),
            ]
            rc, out = self.run_main(config(mode="enforce"), m)
            self.assertEqual(rc, 1)
            self.assertIn("REGRESSED", out)

            rc, out = self.run_main(config(mode="enforce"), m, ["--report", "--json", out_json])
            self.assertEqual(rc, 0)
            self.assertIn("report mode: would FAIL", out)
            with open(out_json) as f:
                saved = json.load(f)
            self.assertEqual([v["row"] for v in saved["verdicts"] if v["fails"]], ["legal@perms"])

    def test_pairs_filter_and_unknown_pair_fails(self):
        m = [
            pt_row("legal", "perms", 5, 40, 4000.0, 6800.0),
            pt_row("turn", "perms", 5, 40, 10000.0, 11400.0),
        ]
        rc, _ = self.run_main(config(mode="enforce"), m, ["--pairs", "turn@perms"])
        self.assertEqual(rc, 0)
        rc, out = self.run_main(config(mode="enforce"), m, ["--pairs", "nope@perms"])
        self.assertEqual(rc, 1)
        self.assertIn("not gated pairs", out)

    def test_committed_gate_slopes_is_well_formed(self):
        doc = s.load(s.GATE_SLOPES)
        mode, rows = s.gate_config(doc)
        self.assertIn(mode, s.MODES)
        self.assertTrue(rows)
        keys = [s.key(r) for r in rows]
        self.assertEqual(len(keys), len(set(keys)), "duplicate gated pairs")
        for r in rows:
            self.assertIn(r["op"], s.scale.OPS["gaussian"])
            self.assertIn(r["axis"], list(s.scale.AXES) + list(s.scale.GATED_AXES))
            self.assertIsNotNone(r.get("ceiling"))
            self.assertLess(r["from"], r["to"])
            if r["op"] == "pass":
                self.assertIn("known, recover", r.get("note", ""))


class RefreshGuard(unittest.TestCase):
    def run_refresh(self, legal_hi, turn_hi, force=False):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        cp = os.path.join(tmp.name, "slopes.json")
        mp = os.path.join(tmp.name, "m.json")
        with open(cp, "w") as f:
            json.dump(config(mode="enforce"), f)
        with open(mp, "w") as f:
            json.dump({"measurements": [
                pt_row("legal", "perms", 5, 40, 4000.0, legal_hi),
                pt_row("turn", "perms", 5, 40, 10000.0, turn_hi),
            ]}, f)
        argv = ["--refresh", "--slopes", cp, "--from", mp]
        if force:
            argv.append("--force")
        out = io.StringIO()
        with redirect_stdout(out):
            rc = s.main(argv)
        with open(cp) as f:
            written = json.load(f)
        return rc, written, out.getvalue()

    def test_regression_is_refused_without_force(self):
        rc, written, out = self.run_refresh(legal_hi=5400.0, turn_hi=11400.0)
        self.assertEqual(rc, 3)
        self.assertEqual(written["rows"][0]["baseline"], 0.0)
        self.assertIn("REFUSED", out)

    def test_within_ceiling_updates_baselines(self):
        rc, written, _ = self.run_refresh(legal_hi=4000.0, turn_hi=11400.0)
        self.assertEqual(rc, 0)
        self.assertEqual(written["rows"][1]["baseline"], 10.0)

    def test_force_writes_even_on_regression(self):
        rc, written, _ = self.run_refresh(legal_hi=5400.0, turn_hi=11400.0, force=True)
        self.assertEqual(rc, 0)
        self.assertEqual(written["rows"][0]["baseline"], 10.0)


if __name__ == "__main__":
    unittest.main()
