"""Unit tests for tools/bench/startup.py on pure fixtures.

  python3 -I -m unittest tools/bench/test_startup.py

No test invokes cargo, perf, or valgrind.
"""

import io
import json
import os
import sys
import tempfile
import unittest
import unittest.mock
from contextlib import redirect_stderr, redirect_stdout

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import startup as st  # noqa: E402


PERF_STAT_FIXTURE = """\
# started on Tue Dec  1 00:00:00 2026
38980123456,,instructions:u,4901234567,100.00,2.83,insn per cycle
13773895214,,cycles:u,4901234567,100.00,,
"""

PERF_SCRIPT_FIXTURE = """\
xengine 12345 [31] 100.001: 100000 cycles:u:
\t    55aa11 gx_front::json::parse::h0123456789abcdef+0x42 (/path/xengine)
\t           gx_front::lower::read_lowered_cache::hfedcba9876543210 (inlined)
\t    55aa22 gx_front::lower::cached::h1111222233334444+0x10 (/path/xengine)
\t    55aa33 gx_bench::real_cmdr::link::Pool::load::haaaabbbbccccdddd+0x8 (/path/xengine)

xengine 12345 [31] 100.002: 100000 cycles:u:
\t    55aa11 gx_front::json::parse::h0123456789abcdef+0x42 (/path/xengine)
\t           gx_front::lower::read_lowered_cache::hfedcba9876543210 (inlined)
\t    55aa22 gx_front::lower::cached::h1111222233334444+0x10 (/path/xengine)
\t    55aa33 gx_bench::real_cmdr::link::Pool::load::haaaabbbbccccdddd+0x8 (/path/xengine)

xengine 12345 [31] 100.003: 100000 cycles:u:
\t    55bb11 gx_front::lower::judge::h9999888877776666+0x5 (/path/xengine)
\t    55aa22 gx_front::lower::cached::h1111222233334444+0x20 (/path/xengine)
\t    55aa33 gx_bench::real_cmdr::link::Pool::load::haaaabbbbccccdddd+0x8 (/path/xengine)
"""

FOLDED_FIXTURE = """\
main;gx_bench::real_cmdr::link::Pool::load;gx_front::lower::cached;gx_front::lower::read_lowered_cache;std::fs::read 10
main;gx_bench::real_cmdr::link::Pool::load;gx_front::lower::cached;gx_front::lower::read_lowered_cache;gx_front::json::parse;gx_front::json::P::val 30
main;gx_bench::real_cmdr::link::Pool::load;gx_front::lower::cached;gx_front::lower::read_lowered_cache;gx_front::lower::judge;gx_front::lower::lower_face 20
main;gx_bench::real_cmdr::link::Pool::load;gx_front::lower::cached;<alloc::vec::Vec<gx_front::lower::Lowered> as core::clone::Clone>::clone 5
main;gx_bench::real_cmdr::link::Pool::load;gx_front::lower::verdicts;gx_front::lower::parse_verdicts 4
main;gx_bench::real_cmdr::link::Pool::load;gx_front::ogram::Release::legalities;gx_front::ogram::Release::source_index;gx_front::json::parse 12
main;gx_bench::real_cmdr::link::Pool::load;alloc::collections::btree::map::BTreeMap::insert 3
main;gx_bench::real_cmdr::names::Names::load;gx_front::ogram::Release::faces;gx_front::json::parse 11
main;gx_bench::real_cmdr::link::link;gx_bench::real_cmdr::link::assemble;gx_bench::real::RealBook::of 2
main;core::ptr::drop_in_place 3
"""

CALLGRIND_ANNOTATE_FIXTURE = """\
--------------------------------------------------------------------------------
Ir
--------------------------------------------------------------------------------
100,000 (100.0%)  PROGRAM TOTALS

--------------------------------------------------------------------------------
Ir               file:function
--------------------------------------------------------------------------------
 55,000  src/link.rs:gx_bench::real_cmdr::link::Pool::load::h1234567890abcdef [/bin/xengine]
 35,000  src/lower.rs:gx_front::lower::cached::h1234567890abcdef [/bin/xengine]
 32,000  src/json.rs:gx_front::json::parse::h1234567890abcdef [/bin/xengine]
 15,000  src/lower.rs:gx_front::lower::judge::h1234567890abcdef [/bin/xengine]
 12,000  src/ogram.rs:gx_front::ogram::Release::legalities::h1234567890abcdef [/bin/xengine]
  4,000  src/lower.rs:gx_front::lower::verdicts::h1234567890abcdef [/bin/xengine]
  3,000  src/lower.rs:<gx_front::lower::Lowered as core::clone::Clone>::clone [/bin/xengine]
  2,000  src/ogram.rs:gx_front::ogram::Release::open [/bin/xengine]
  5,000  src/fs.rs:std::fs::read [/bin/xengine]
 30,000  src/names.rs:gx_bench::real_cmdr::names::Names::load [/bin/xengine]
  2,500  src/link.rs:gx_bench::real_cmdr::link::link [/bin/xengine]
"""

RESULTS_TWO_ENGINE_FIXTURE = {
    "schema": "perf-compare/2",
    "floor": {
        "gaussian": {"wall_ns": 4_900_000_000, "maxrss_kb": 380_928},
        "dirac": {"wall_ns": 160_000_000, "maxrss_kb": 131_072},
    },
    "sweep": [
        {
            "engine": "gaussian",
            "cores": 1,
            "games_per_worker": 4000,
            "wall_s": 7.70,
            "aggregate_games_per_s": 4000 / 7.70,
            "per_core_games_per_s": 4000 / 7.70,
        },
        {
            "engine": "gaussian",
            "cores": 8,
            "games_per_worker": 4000,
            "wall_s": 8.10,
            "aggregate_games_per_s": 8 * 4000 / 8.10,
            "per_core_games_per_s": 4000 / 8.10,
        },
        {
            "engine": "dirac",
            "cores": 1,
            "games_per_worker": 5000,
            "wall_s": 2.46,
            "aggregate_games_per_s": 5000 / 2.46,
            "per_core_games_per_s": 5000 / 2.46,
        },
    ],
    "summary": {
        "gaussian": {"wall_ns_per_game": {"median": 700_000.0}},
        "dirac": {"wall_ns_per_game": {"median": 460_000.0}},
    },
}


class ParsingTests(unittest.TestCase):
    def test_parse_perf_stat_csv(self):
        parsed = st.parse_perf_stat_csv(PERF_STAT_FIXTURE)
        self.assertEqual(parsed["instructions"], 38_980_123_456)
        self.assertEqual(parsed["cycles"], 13_773_895_214)
        self.assertAlmostEqual(parsed["ipc"], 38_980_123_456 / 13_773_895_214, places=6)

    def test_parse_perf_stat_hybrid_sums_core_types(self):
        text = (
            "100,,cpu_core/instructions:u/,0,100.00,,\n"
            "40,,cpu_atom/instructions:u/,0,100.00,,\n"
            "50,,cpu_core/cycles:u/,0,100.00,,\n"
            "<not counted>,,cpu_atom/cycles:u/,0,0.00,,\n"
        )
        parsed = st.parse_perf_stat_csv(text)
        self.assertEqual(parsed["instructions"], 140)
        self.assertEqual(parsed["cycles"], 50)

    def test_parse_perf_stat_not_supported(self):
        text = "<not supported>,,instructions:u,0,100.00,,\n<not counted>,,cycles:u,0,100.00,,\n"
        parsed = st.parse_perf_stat_csv(text)
        self.assertIsNone(parsed["instructions"])
        self.assertIsNone(parsed["cycles"])
        self.assertIsNone(parsed["ipc"])

    def test_parse_gnu_time(self):
        parsed = st.parse_gnu_time("4.91 4.78 0.12 380540\n")
        self.assertEqual(parsed, {"wall_s": 4.91, "user_s": 4.78, "sys_s": 0.12, "maxrss_kb": 380540})

    def test_collapse_perf_script(self):
        counts = st.collapse_perf_script(PERF_SCRIPT_FIXTURE)
        self.assertEqual(sum(counts.values()), 3)
        k1 = (
            "gx_bench::real_cmdr::link::Pool::load;"
            "gx_front::lower::cached;"
            "gx_front::lower::read_lowered_cache;"
            "gx_front::json::parse"
        )
        k2 = "gx_bench::real_cmdr::link::Pool::load;gx_front::lower::cached;gx_front::lower::judge"
        self.assertEqual(counts[k1], 2)
        self.assertEqual(counts[k2], 1)

    def test_parse_callgrind_totals(self):
        cg_text = "version: 1\nevents: Ir D1mr\nsummary: 39123456789 42\n"
        totals = st.parse_callgrind_totals(cg_text)
        self.assertEqual(totals, {"Ir": 39_123_456_789, "D1mr": 42})


class FoldingTests(unittest.TestCase):
    def test_fold_parts_inclusive_shares(self):
        res = st.fold_parts(FOLDED_FIXTURE)
        self.assertEqual(res["total_samples"], 100)
        self.assertEqual(res["matched_samples"], 97)
        self.assertEqual(res["unmatched_samples"], 3)
        by_key = {p["key"]: p for p in res["parts"]}
        self.assertEqual(by_key["file_read"]["samples"], 10)
        # JSON parse appears in read_lowered_cache (30) + legalities (12) + Names::load (11) = 53.
        self.assertEqual(by_key["json_parse"]["samples"], 53)
        self.assertAlmostEqual(by_key["json_parse"]["share"], 0.53)
        self.assertEqual(by_key["judge_lower"]["samples"], 20)
        self.assertEqual(by_key["memo_clone"]["samples"], 5)
        self.assertEqual(by_key["lower_verdicts"]["samples"], 4)
        self.assertEqual(by_key["legalities"]["samples"], 12)
        self.assertEqual(by_key["pool_maps"]["samples"], 3)
        self.assertEqual(by_key["names_load"]["samples"], 11)
        self.assertEqual(by_key["link"]["samples"], 2)

    def test_attribute_callgrind_parts(self):
        total, syms = st.parse_callgrind_annotate(CALLGRIND_ANNOTATE_FIXTURE)
        self.assertEqual(total, 100_000)
        attr = st.attribute_callgrind_parts(total, syms)
        by_key = {p["key"]: p for p in attr["parts"]}
        self.assertEqual(by_key["file_read"]["ir"], 5_000)
        self.assertEqual(by_key["json_parse"]["ir"], 32_000)
        self.assertEqual(by_key["judge_lower"]["ir"], 15_000)
        self.assertEqual(by_key["lower_verdicts"]["ir"], 4_000)
        self.assertEqual(by_key["legalities"]["ir"], 12_000)
        self.assertEqual(by_key["memo_clone"]["ir"], 3_000)
        self.assertEqual(by_key["names_load"]["ir"], 30_000)
        self.assertEqual(by_key["link"]["ir"], 2_500)
        # Pool::load (55k) - (cached 35k + verdicts 4k + legalities 12k + open/2 1k) = 3,000.
        self.assertEqual(by_key["pool_maps"]["ir"], 3_000)
        self.assertAlmostEqual(by_key["pool_maps"]["share"], 0.03)

    def test_callgrind_dedup_and_rust_angle_methods_and_cycles(self):
        text = (
            "100,000 (100.0%)  PROGRAM TOTALS\n"
            "160,000  src/json.rs:<gx_front::json::P>::value'2 [/bin/xengine]\n"
            " 45,000  src/json.rs:<gx_front::json::P>::value [/bin/xengine]\n"
            " 20,000  /abs/src/json.rs:<gx_front::json::P>::value\n"
            " 36,000  src/ogram.rs:<gx_front::ogram::Release>::source_index [/bin/xengine]\n"
            "  5,000  src/json.rs:<gx_front::ogram::Release>::source_index\n"
        )
        total, syms = st.parse_callgrind_annotate(text)
        self.assertEqual(total, 100_000)
        # Recursive cycle '2 must be ignored, duplicate file lines must take max (not sum).
        self.assertEqual(syms["gx_front::json::P::value"], 45_000)
        self.assertEqual(syms["gx_front::ogram::Release::source_index"], 36_000)
        attr = st.attribute_callgrind_parts(total, syms)
        by_key = {p["key"]: p for p in attr["parts"]}
        self.assertEqual(by_key["json_parse"]["ir"], 45_000)
        self.assertEqual(by_key["legalities"]["ir"], 36_000)

    def test_inlined_pool_load_closure_does_not_produce_zero_pool_maps(self):
        text = (
            "100,000 (100.0%)  PROGRAM TOTALS\n"
            " 40,000  ???:<gx_front::ogram::Release>::source_index [/bin/xengine]\n"
            "  2,000  ???:<BTreeMap>::retain<<gx_bench::real_cmdr::link::Pool>::load::{closure#5}> [/bin/xengine]\n"
        )
        total, syms = st.parse_callgrind_annotate(text)
        attr = st.attribute_callgrind_parts(total, syms)
        by_key = {p["key"]: p for p in attr["parts"]}
        self.assertIsNone(by_key["pool_maps"]["ir"])

    def test_render_flamegraph_svg_fallback(self):
        svg = st.render_flamegraph_svg(FOLDED_FIXTURE, title="test-fg")
        self.assertIn("<svg ", svg)
        self.assertIn("test-fg", svg)
        self.assertIn("gx_front::json::parse", svg)
        self.assertIn("</svg>", svg)


class ReconciliationTests(unittest.TestCase):
    def test_two_engine_floor_subtraction(self):
        rec = st.reconcile_results(RESULTS_TWO_ENGINE_FIXTURE, source="fixture.json")
        rows = {(r["engine"], r["cores"]): r for r in rec["rows"]}

        g1 = rows[("gaussian", 1)]
        self.assertAlmostEqual(g1["raw_agg_games_per_s"], 4000 / 7.70, places=4)
        # play_s = 7.70 - 4.90 = 2.80 s -> 4000 / 2.80 = 1428.5714 games/s, 700.0 us/game.
        self.assertAlmostEqual(g1["floor_sub_per_core_games_per_s"], 4000 / 2.80, places=4)
        self.assertAlmostEqual(g1["floor_sub_agg_games_per_s"], 4000 / 2.80, places=4)
        self.assertAlmostEqual(g1["floor_sub_us_per_game"], 700.0, places=4)
        self.assertAlmostEqual(g1["startup_share"], 4.90 / 7.70, places=6)
        self.assertAlmostEqual(g1["latency_us_per_game"], 700.0, places=4)

        g8 = rows[("gaussian", 8)]
        # play_s = 8.10 - 4.90 = 3.20 s -> 1250 /core, 10000 agg, 800 us/game.
        self.assertAlmostEqual(g8["floor_sub_per_core_games_per_s"], 1250.0, places=4)
        self.assertAlmostEqual(g8["floor_sub_agg_games_per_s"], 10_000.0, places=4)
        self.assertAlmostEqual(g8["floor_sub_us_per_game"], 800.0, places=4)
        self.assertAlmostEqual(g8["startup_share"], 4.90 / 8.10, places=6)

        d1 = rows[("dirac", 1)]
        # play_s = 2.46 - 0.16 = 2.30 s -> 5000 / 2.30 games/s, 460.0 us/game.
        self.assertAlmostEqual(d1["floor_sub_per_core_games_per_s"], 5000 / 2.30, places=4)
        self.assertAlmostEqual(d1["floor_sub_us_per_game"], 460.0, places=4)
        self.assertAlmostEqual(d1["startup_share"], 0.16 / 2.46, places=6)


class CacheDiffTests(unittest.TestCase):
    def test_detects_new_lowered_and_verdicts(self):
        before = {"lowered-old.jsonl": {"size": 100, "mtime_ns": 1}}
        after = {
            "lowered-old.jsonl": {"size": 100, "mtime_ns": 1},
            "lowered-new.jsonl": {"size": 200, "mtime_ns": 2},
            "verdicts-new.tsv": {"size": 50, "mtime_ns": 2},
        }
        w_low, w_ver = st.diff_cache_snapshots(before, after)
        self.assertEqual(w_low, ["lowered-new.jsonl"])
        self.assertEqual(w_ver, ["verdicts-new.tsv"])

    def test_no_diff_on_warm_hit(self):
        snap = {"lowered-abc.jsonl": {"size": 100, "mtime_ns": 10}}
        w_low, w_ver = st.diff_cache_snapshots(snap, dict(snap))
        self.assertEqual((w_low, w_ver), ([], []))


class MissingToolsSkipTests(unittest.TestCase):
    def _run_main_with_missing(self, missing_tools):
        with tempfile.TemporaryDirectory(dir=st.scratch_dir()) as tmp:
            decks = os.path.join(tmp, "decks")
            os.makedirs(decks)
            res_path = os.path.join(tmp, "results.json")
            json_out = os.path.join(tmp, "out.json")
            with open(res_path, "w", encoding="utf-8") as f:
                json.dump(RESULTS_TWO_ENGINE_FIXTURE, f)

            fake_builds = {
                "xengine_release": {"name": "release", "profile": "release", "path": "/bin/true", "sha256": "a" * 64},
                "xengine_profile": {"name": "release+line-tables-only", "profile": "release+dbg", "path": "/bin/true", "sha256": "b" * 64},
                "gx_bench_release": {"name": "release", "profile": "release", "path": "/bin/true", "sha256": "c" * 64},
            }
            fake_run = {
                "wall_s": 4.90, "user_s": 4.80, "sys_s": 0.10, "maxrss_kb": 380_000,
                "instructions": None, "cycles": None, "ipc": None,
            }

            def fake_tool_path(name):
                if name in missing_tools:
                    return None
                return f"/usr/bin/{name}"

            out_buf, err_buf = io.StringIO(), io.StringIO()
            with (
                unittest.mock.patch.object(st, "tool_path", side_effect=fake_tool_path),
                unittest.mock.patch.object(st, "build_binaries", return_value=fake_builds),
                unittest.mock.patch.object(st, "wait_for_quiet", return_value={"ok": True, "load1": 0.1, "nproc": 32, "ratio": 0.003, "waited_s": 0.0}),
                unittest.mock.patch.object(st, "run_xengine_once", return_value=fake_run),
                unittest.mock.patch.object(st, "run_perf_record_split", return_value={"skipped": False, "total_samples": 10, "matched_samples": 10, "parts": [], "flamegraph_svg": "x.svg"}),
                unittest.mock.patch.object(st, "run_callgrind_startup", wraps=st.run_callgrind_startup),
                unittest.mock.patch.object(st, "run_callgrind_real_cmdr", wraps=st.run_callgrind_real_cmdr),
                redirect_stdout(out_buf),
                redirect_stderr(err_buf),
            ):
                rc = st.main([
                    "--decks", decks,
                    "--results", res_path,
                    "--json", json_out,
                    "--scratch", tmp,
                    "--lock", os.path.join(tmp, "quiet.lock"),
                    "--repeats", "2",
                    "--no-build",
                ])
            with open(json_out, encoding="utf-8") as f:
                data = json.load(f)
            return rc, out_buf.getvalue(), err_buf.getvalue(), data

    def test_missing_perf_and_valgrind_prints_loud_skip_and_exits_zero(self):
        rc, stdout, stderr, data = self._run_main_with_missing({"perf", "valgrind", "callgrind_annotate"})
        self.assertEqual(rc, 0)
        self.assertIn("SKIP", stderr)
        self.assertIn("perf", stderr)
        self.assertIn("valgrind", stderr)
        self.assertIn("SKIP", stdout)
        self.assertTrue(data["perf_record"]["skipped"])
        self.assertTrue(data["callgrind_startup"]["skipped"])
        self.assertTrue(data["real_cmdr_setup"]["skipped"])

    def test_missing_perf_only_skips_perf_and_exits_zero(self):
        with unittest.mock.patch.object(st, "run_callgrind_startup", return_value={"skipped": False, "timed_out": False, "wall_s": 1.0, "total_ir": 100, "parts": []}), \
             unittest.mock.patch.object(st, "run_callgrind_real_cmdr", return_value={"skipped": False, "timed_out": False, "wall_s": 1.0, "total_ir": 100}):
            rc, stdout, stderr, data = self._run_main_with_missing({"perf"})
        self.assertEqual(rc, 0)
        self.assertIn("SKIP", stderr)
        self.assertIn("perf", stderr)
        self.assertTrue(data["perf_record"]["skipped"])
        self.assertFalse(data["callgrind_startup"]["skipped"])

    def test_missing_valgrind_only_skips_callgrind_and_exits_zero(self):
        with unittest.mock.patch.object(st, "probe_perf", return_value=("/usr/bin/perf", None)):
            rc, stdout, stderr, data = self._run_main_with_missing({"valgrind", "callgrind_annotate"})
        self.assertEqual(rc, 0)
        self.assertIn("SKIP", stderr)
        self.assertIn("valgrind", stderr)
        self.assertTrue(data["callgrind_startup"]["skipped"])
        self.assertTrue(data["real_cmdr_setup"]["skipped"])
        self.assertFalse(data["perf_record"]["skipped"])

    def test_loaded_box_skips_timed_steps_but_keeps_instructions_and_rss(self):
        with tempfile.TemporaryDirectory(dir=st.scratch_dir()) as tmp:
            decks = os.path.join(tmp, "decks")
            os.makedirs(decks)
            json_out = os.path.join(tmp, "out.json")
            fake_builds = {
                "xengine_release": {"name": "release", "profile": "release", "path": "/bin/true", "sha256": "a" * 64},
                "xengine_profile": {"name": "release+line-tables-only", "profile": "release+dbg", "path": "/bin/true", "sha256": "b" * 64},
                "gx_bench_release": {"name": "release", "profile": "release", "path": "/bin/true", "sha256": "c" * 64},
            }
            fake_run = {
                "wall_s": None, "user_s": None, "sys_s": None, "maxrss_kb": 381_000,
                "instructions": 37_700_000_000, "cycles": None, "ipc": None,
            }
            out_buf, err_buf = io.StringIO(), io.StringIO()
            with (
                unittest.mock.patch.object(st, "probe_perf", return_value=("/usr/bin/perf", None)),
                unittest.mock.patch.object(st, "build_binaries", return_value=fake_builds),
                unittest.mock.patch.object(st, "wait_for_quiet", return_value={"ok": False, "load1": 12.0, "nproc": 32, "ratio": 0.375, "waited_s": 600.0}),
                unittest.mock.patch.object(st, "run_xengine_once", return_value=fake_run) as mock_run,
                redirect_stdout(out_buf),
                redirect_stderr(err_buf),
            ):
                rc = st.main([
                    "--decks", decks,
                    "--json", json_out,
                    "--scratch", tmp,
                    "--lock", os.path.join(tmp, "quiet.lock"),
                    "--repeats", "3",
                    "--no-build",
                    "--skip-callgrind",
                ])
            self.assertEqual(rc, 0)
            self.assertIn("SKIP timed steps", err_buf.getvalue())
            self.assertTrue(all(call.kwargs.get("instructions_only") is True for call in mock_run.call_args_list))
            with open(json_out, encoding="utf-8") as f:
                data = json.load(f)
            self.assertTrue(data["perf_record"]["skipped"])
            self.assertIsNotNone(data["floor"]["timed_skipped"])
            self.assertEqual(data["floor"]["summary"]["instructions"]["median"], 37_700_000_000)
            self.assertEqual(data["floor"]["summary"]["maxrss_kb"]["median"], 381_000)
            self.assertIsNone(data["floor"]["summary"]["wall_s"])


if __name__ == "__main__":
    unittest.main()
