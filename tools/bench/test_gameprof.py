"""Fixture tests for tools/bench/gameprof.py.

  python3 -I -m unittest tools/bench/test_gameprof.py

No test invokes valgrind, perf or cargo: every parser, differencer, estimator
and missing-tool skip is tested on synthetic fixtures.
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
import gameprof as gp  # noqa: E402


ANNOTATE_SELF_LO = """\
--------------------------------------------------------------------------------
Ir         file:function
--------------------------------------------------------------------------------
1,000  crates/gx-state/src/event/emit/regions.rs:gx_state::event::emit::control::emit_control::<NoJournal>
  500  crates/gx-state/src/event/emit/control.rs:gx_state::event::emit::control::emit_control::<NoJournal> [/bin/xengine]
  400  ./string/memset.S:__memset_avx2_unaligned_erms [/lib/libc.so.6]
"""

ANNOTATE_SELF_HI = """\
--------------------------------------------------------------------------------
Ir         file:function
--------------------------------------------------------------------------------
3,000  crates/gx-state/src/event/emit/regions.rs:gx_state::event::emit::control::emit_control::<NoJournal>
1,500  crates/gx-state/src/event/emit/control.rs:gx_state::event::emit::control::emit_control::<NoJournal> [/bin/xengine]
1,600  ./string/memset.S:__memset_avx2_unaligned_erms [/lib/libc.so.6]
"""

ANNOTATE_INC_LO = """\
--------------------------------------------------------------------------------
Ir         file:function
--------------------------------------------------------------------------------
10,000  ./csu/libc-start.c:__libc_start_main [/lib/libc.so.6]
10,000  /rustc/abc/std/src/sys/backtrace.rs:std::sys::backtrace::__rust_begin_short_backtrace::<fn() -> std::process::ExitCode, std::process::ExitCode> [/bin/xengine]
10,000  crates/gx-bench/examples/xengine.rs:<xengine::Table>::play [/bin/xengine]
 7,000  crates/gx-bench/examples/xengine.rs:<xengine::Table>::phase_engine [/bin/xengine]
 6,500  crates/gx-core/src/control/mod.rs:<xengine::Table>::phase_engine
 2,000  /abs/crates/gx-state/src/event/emit/control.rs:gx_state::event::emit::control::emit_control::<NoJournal>
 1,200  crates/gx-state/src/event/emit/control.rs:gx_state::event::emit::control::emit_control::<NoJournal> [/bin/xengine]
 1,500  crates/gx-bench/examples/xengine.rs:<xengine::Table>::phase_policy [/bin/xengine]
   700  crates/gx-bench/examples/xengine.rs:<xengine::Table>::phase_start [/bin/xengine]
   600  crates/gx-bench/examples/xengine.rs:<xengine::Table>::phase_reset [/bin/xengine]
"""

ANNOTATE_INC_HI = """\
--------------------------------------------------------------------------------
Ir         file:function
--------------------------------------------------------------------------------
30,000  ./csu/libc-start.c:__libc_start_main [/lib/libc.so.6]
30,000  /rustc/abc/std/src/sys/backtrace.rs:std::sys::backtrace::__rust_begin_short_backtrace::<fn() -> std::process::ExitCode, std::process::ExitCode> [/bin/xengine]
30,000  crates/gx-bench/examples/xengine.rs:<xengine::Table>::play [/bin/xengine]
21,000  crates/gx-bench/examples/xengine.rs:<xengine::Table>::phase_engine [/bin/xengine]
19,500  crates/gx-core/src/control/mod.rs:<xengine::Table>::phase_engine
 6,000  /abs/crates/gx-state/src/event/emit/control.rs:gx_state::event::emit::control::emit_control::<NoJournal>
 3,600  crates/gx-state/src/event/emit/control.rs:gx_state::event::emit::control::emit_control::<NoJournal> [/bin/xengine]
 4,500  crates/gx-bench/examples/xengine.rs:<xengine::Table>::phase_policy [/bin/xengine]
 2,100  crates/gx-bench/examples/xengine.rs:<xengine::Table>::phase_start [/bin/xengine]
 1,800  crates/gx-bench/examples/xengine.rs:<xengine::Table>::phase_reset [/bin/xengine]
"""

PERF_STAT_LO = """\
10000000,,instructions:u,1000000,100.00,,
4000000,,cycles:u,1000000,100.00,,
2000000,,branches:u,1000000,100.00,,
20000,,branch-misses:u,1000000,100.00,,
50000,,L1-dcache-load-misses,1000000,100.00,,
<not supported>,,L1-icache-load-misses,0,0.00,,
"""

PERF_STAT_HI = """\
25000000,,instructions:u,3000000,100.00,,
9000000,,cycles:u,3000000,100.00,,
5000000,,branches:u,3000000,100.00,,
50000,,branch-misses:u,3000000,100.00,,
140000,,L1-dcache-load-misses,3000000,100.00,,
<not supported>,,L1-icache-load-misses,0,0.00,,
"""

PERF_SCRIPT_SAMPLE = """\
xengine 1234 100.001: 100000 cycles:u:
\t7f01 gx_front::lower::cached+0x10 (/bin/xengine)
\t7f02 xengine::main+0x20 (/bin/xengine)

xengine 1234 100.002: 100000 cycles:u:
\t7f10 gx_core::control::run_step::<NoJournal>+0x18 (/bin/xengine)
\t7f11 <xengine::Table>::phase_engine+0x4 (/bin/xengine)
\t7f12 <xengine::Table>::play+0x80 (/bin/xengine)
\t7f13 xengine::main+0x40 (/bin/xengine)

xengine 1234 100.003: 100000 cycles:u:
\t7f20 __memset_avx2_unaligned_erms+0x2 (/lib/libc.so.6)
\t7f21 <xengine::Table>::phase_policy+0xc (/bin/xengine)
\t7f22 <xengine::Table>::play+0x70 (/bin/xengine)
\t7f23 xengine::main+0x40 (/bin/xengine)
"""


class DifferencingAndPhases(unittest.TestCase):
    def test_self_sums_inlined_files_and_differences(self):
        lo = gp.parse_callgrind_annotate(ANNOTATE_SELF_LO, inclusive=False)
        hi = gp.parse_callgrind_annotate(ANNOTATE_SELF_HI, inclusive=False)
        self.assertEqual(lo["gx_state::event::emit::control::emit_control::<NoJournal>"], 1500)
        self.assertEqual(hi["gx_state::event::emit::control::emit_control::<NoJournal>"], 4500)
        diff = gp.diff_symbols(lo, hi, dn=20)
        self.assertAlmostEqual(diff["gx_state::event::emit::control::emit_control"], 150.0)
        self.assertAlmostEqual(diff["__memset_avx2_unaligned_erms"], 60.0)

    def test_inclusive_avoids_double_counting_inlined_entries(self):
        lo = gp.parse_callgrind_annotate(ANNOTATE_INC_LO, inclusive=True)
        hi = gp.parse_callgrind_annotate(ANNOTATE_INC_HI, inclusive=True)
        # Must NOT add the 6,500 / 19,500 fi= sub-entry to 7,000 / 21,000, and
        # must keep the higher /abs/path inclusive total (2,000 / 6,000) for emit_control.
        self.assertEqual(lo["<xengine::Table>::phase_engine"], 7000)
        self.assertEqual(hi["<xengine::Table>::phase_engine"], 21000)
        self.assertEqual(lo["gx_state::event::emit::control::emit_control::<NoJournal>"], 2000)
        self.assertEqual(hi["gx_state::event::emit::control::emit_control::<NoJournal>"], 6000)

        pt = gp.phase_table(lo, hi, 10000, 30000, dn=20)
        self.assertAlmostEqual(pt["play_ir"], 1000.0)
        self.assertAlmostEqual(pt["phases"]["phase_engine"]["ir"], 700.0)
        self.assertAlmostEqual(pt["phases"]["phase_engine"]["pct"], 70.0)
        self.assertAlmostEqual(pt["phases"]["phase_policy"]["ir"], 150.0)
        self.assertAlmostEqual(pt["phases"]["phase_start"]["ir"], 70.0)
        self.assertAlmostEqual(pt["phases"]["phase_reset"]["ir"], 60.0)
        self.assertAlmostEqual(pt["phases"]["other_play"]["ir"], 20.0)
        self.assertAlmostEqual(pt["phases"]["other_play"]["pct"], 2.0)

        top = gp.top_table(gp.diff_symbols(lo, hi, dn=20), pt["play_ir"], limit=10, exclude_crt=True)
        syms = [r["symbol"] for r in top]
        self.assertNotIn("__libc_start_main", syms)
        self.assertFalse(any("__rust_begin_short_backtrace" in s for s in syms))
        self.assertIn("Table::play", syms)


class HistogramAndEstimate(unittest.TestCase):
    def test_histogram_parsing_differencing_and_single_option_estimate(self):
        lo_out = (
            "some log line\n"
            + json.dumps({
                "engine": "gaussian", "games": 10, "turns": 100, "decisions": 1000,
                "kinds": {
                    "Priority": {
                        "1": {"idx0": 400, "other": 0},
                        "2-4": {"idx0": 300, "other": 100},
                        "5+": {"idx0": 100, "other": 50},
                    },
                    "Choose:Target": {
                        "1": {"idx0": 50, "other": 0},
                        "2-4": {"idx0": 0, "other": 0},
                        "5+": {"idx0": 0, "other": 0},
                    },
                },
            })
        )
        hi_out = json.dumps({
            "engine": "gaussian", "games": 30, "turns": 360, "decisions": 3000,
            "kinds": {
                "Priority": {
                    "1": {"idx0": 1200, "other": 0},
                    "2-4": {"idx0": 900, "other": 300},
                    "5+": {"idx0": 300, "other": 150},
                },
                "Choose:Target": {
                    "1": {"idx0": 150, "other": 0},
                    "2-4": {"idx0": 0, "other": 0},
                    "5+": {"idx0": 0, "other": 0},
                },
            },
        })
        lo_st = gp.parse_xengine_json(lo_out)
        hi_st = gp.parse_xengine_json(hi_out)
        hist = gp.diff_histogram(lo_st, hi_st)

        self.assertEqual(hist["games"], 20)
        self.assertAlmostEqual(hist["turns_per_game"], 13.0)
        self.assertAlmostEqual(hist["decisions_per_game"], 100.0)
        # Single option: (800 + 100) / 2000 = 45.0%
        self.assertEqual(hist["single_opt_total"], 900)
        self.assertAlmostEqual(hist["single_opt_per_game"], 45.0)
        self.assertAlmostEqual(hist["single_opt_share_pct"], 45.0)
        # idx0: (800 + 600 + 200 + 100) / 2000 = 85.0%
        self.assertAlmostEqual(hist["idx0_share_pct"], 85.0)

        phases = {
            "play_ir": 1000.0,
            "phases": {
                "phase_policy": {"ir": 200.0, "pct": 20.0},
                "phase_engine": {"ir": 700.0, "pct": 70.0},
            },
        }
        est = gp.single_option_estimate(phases, hist)
        self.assertAlmostEqual(est["est_single_policy_ir"], 90.0)
        self.assertAlmostEqual(est["est_single_policy_pct_of_play"], 9.0)
        self.assertAlmostEqual(est["est_single_total_ir"], 405.0)
        self.assertAlmostEqual(est["est_single_total_pct_of_play"], 40.5)


class PerfParsingAndFlamegraph(unittest.TestCase):
    def test_perf_stat_hybrid_sums_core_types(self):
        text = (
            "100,,cpu_core/instructions:u/,0,100.00,,\n"
            "40,,cpu_atom/instructions:u/,0,100.00,,\n"
            "<not counted>,,cpu_atom/cycles:u/,0,0.00,,\n"
            "50,,cpu_core/cycles:u/,0,100.00,,\n"
        )
        got = gp.parse_perf_stat(text)
        self.assertEqual(got["instructions:u"], 140)
        self.assertEqual(got["cycles:u"], 50)

    def test_perf_stat_missing_event_not_fatal(self):
        lo = gp.parse_perf_stat(PERF_STAT_LO)
        hi = gp.parse_perf_stat(PERF_STAT_HI)
        self.assertIsNone(lo["L1-icache-load-misses"])
        diff = gp.diff_perf_stat(lo, hi, dn=10, decisions_per_game=100.0)
        self.assertIn("L1-icache-load-misses", diff["missing"])
        self.assertIsNone(diff["per_game"]["L1-icache-load-misses"])
        self.assertAlmostEqual(diff["per_game"]["instructions:u"], 1_500_000.0)
        self.assertAlmostEqual(diff["per_game"]["cycles:u"], 500_000.0)
        self.assertAlmostEqual(diff["derived"]["ipc"], 3.0)
        self.assertAlmostEqual(diff["derived"]["branch_miss_pct"], 1.0)
        self.assertAlmostEqual(diff["derived"]["instructions_per_decision"], 15_000.0)

    def test_perf_script_filters_play_loop_and_writes_svg(self):
        parsed = gp.parse_perf_script(PERF_SCRIPT_SAMPLE)
        self.assertEqual(parsed["total_samples"], 3)
        self.assertEqual(parsed["play_samples"], 2)
        frames = {r["frame"]: r["samples"] for r in parsed["top_inclusive"]}
        self.assertEqual(frames["Table::play"], 2)
        self.assertEqual(frames["Table::phase_engine"], 1)
        self.assertEqual(frames["Table::phase_policy"], 1)
        self.assertNotIn("gx_front::lower::cached", frames)

        # Empty DWARF callchain falls back to leaf symbol from `perf script -G`.
        empty_script = (
            "xengine 1234 100.001: 100000 cycles:u:\n\n"
            "xengine 1234 100.002: 100000 cycles:u:\n\n"
        )
        leaves = (
            "  100.001: gx_front::lower::cached+0x10 (/bin/xengine)\n"
            "  100.002: gx_core::control::run_step::<NoJournal>+0x18 (/bin/xengine)\n"
        )
        fb = gp.parse_perf_script(empty_script, leaf_text=leaves)
        self.assertEqual(fb["play_samples"], 1)
        self.assertEqual(fb["top_inclusive"][0]["frame"], "gx_core::control::run_step")

        with tempfile.TemporaryDirectory(dir=gp.R.scratch()) as tmp:
            svg = os.path.join(tmp, "play.svg")
            self.assertTrue(gp.write_flamegraph_svg(parsed["folded"], svg))
            with open(svg, encoding="utf-8") as f:
                text = f.read()
            self.assertIn("<svg", text)
            self.assertIn("Table::play", text)
            self.assertIn("Table::phase_engine", text)


class MissingToolSkips(unittest.TestCase):
    def test_skips_when_valgrind_and_perf_missing(self):
        with tempfile.TemporaryDirectory(dir=gp.R.scratch()) as tmp:
            out_json = os.path.join(tmp, "out.json")
            buf = io.StringIO()
            with unittest.mock.patch("shutil.which", return_value=None):
                with redirect_stdout(buf):
                    rc = gp.main(["--decks", tmp, "--json", out_json])
            self.assertEqual(rc, 0)
            with open(out_json, encoding="utf-8") as f:
                doc = json.load(f)
            self.assertIn("skipped", doc["xengine_callgrind"])
            self.assertIn("skipped", doc["real_cmdr_game"])
            self.assertIn("skipped", doc["perf_stat"])
            self.assertIn("skipped", doc["perf_record"])
            md = buf.getvalue()
            self.assertIn("Skipped: valgrind", md)
            self.assertIn("Skipped: perf", md)

    def test_skips_perf_only_when_valgrind_present_and_perf_missing(self):
        def fake_which(name):
            return None if name == "perf" else f"/usr/bin/{name}"

        with unittest.mock.patch("shutil.which", side_effect=fake_which):
            ps = gp.run_perf_stat_section("bin", "decks", 10, None, 0, 60)
            pr = gp.run_perf_record_section("bin", "decks", 30, 0, 60)
            self.assertEqual(ps["skipped"], "perf not found")
            self.assertEqual(pr["skipped"], "perf not found")


if __name__ == "__main__":
    unittest.main()
