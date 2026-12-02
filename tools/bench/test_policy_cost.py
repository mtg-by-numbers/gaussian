#!/usr/bin/env python3
"""Unit tests for tools/bench/policy_cost.py parsing, quiet-gate and arithmetic.

    python3 -I -m unittest tools/bench/test_policy_cost.py
"""

import os
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import policy_cost as PC  # noqa: E402


class ParsingTests(unittest.TestCase):
    def test_parse_callgrind_summary(self):
        text = (
            "# callgrind format\n"
            "version: 1\n"
            "events: Ir\n"
            "summary: 15422001\n"
            "totals: 15422001\n"
        )
        self.assertEqual(PC.parse_callgrind_summary(text), {"Ir": 15422001})

    def test_parse_callgrind_summary_missing_raises(self):
        with self.assertRaises(ValueError):
            PC.parse_callgrind_summary("events: Ir\n")

    def test_parse_callgrind_annotate_inclusive_takes_max(self):
        text = (
            "230,120,851  PROGRAM TOTALS\n"
            "121,939,417  ???:policy_cost::play_policy_game [/path/policy_cost]\n"
            "  1,200,000  /src/foo.rs:policy_cost::play_policy_game [/path/policy_cost]\n"
            "108,181,434  ???:policy_cost::play_replay_game [/path/policy_cost]\n"
            " 15,422,001  ???:policy_cost::policy_call [/path/policy_cost]\n"
        )
        syms = PC.parse_callgrind_annotate_inclusive(text)
        self.assertEqual(PC.find_symbol_ir(syms, "play_policy_game"), 121939417)
        self.assertEqual(PC.find_symbol_ir(syms, "play_replay_game"), 108181434)
        self.assertEqual(PC.find_symbol_ir(syms, "policy_call"), 15422001)

    def test_parse_perf_stat(self):
        stderr = (
            "520100400,,cycles:u,145210000,100.00,,\n"
            "1310200800,,instructions:u,145210000,100.00,2.52,insn per cycle\n"
            "<not supported>,,cache-misses,0,100.00,,\n"
        )
        ev = PC.parse_perf_stat(stderr)
        self.assertEqual(ev["cycles:u"], 520100400)
        self.assertEqual(ev["instructions:u"], 1310200800)
        self.assertIsNone(ev["cache-misses"])

    def test_parse_game_json_ignores_banner_lines(self):
        out = (
            "some diagnostic line\n"
            '{"policy":"fixed","seed":1,"turn_cap":300,"repeats":1,"decisions":1734,'
            '"turns":40,"winner":3,"stalled":false,"events":16972,'
            '"chain_hash":"378e056ac31a51ce","replay_match":true}\n'
        )
        g = PC.parse_game_json(out)
        self.assertEqual(g["policy"], "fixed")
        self.assertEqual(g["decisions"], 1734)
        self.assertTrue(g["replay_match"])

    def test_parse_repeat_pair(self):
        self.assertEqual(PC.parse_repeat_pair("2,12"), (2, 12))
        with self.assertRaises(ValueError):
            PC.parse_repeat_pair("5,5")
        with self.assertRaises(ValueError):
            PC.parse_repeat_pair("0,5")


class ArithmeticTests(unittest.TestCase):
    def test_median_odd_and_even(self):
        self.assertEqual(PC.median([30, 10, 20]), 20)
        self.assertEqual(PC.median([10, 20, 30, 40]), 25.0)
        self.assertIsNone(PC.median([]))

    def test_diff_perf_runs(self):
        lo = {"cycles:u": 100_000_000, "instructions:u": 250_000_000}
        hi = {"cycles:u": 200_000_000, "instructions:u": 500_000_000}
        res = PC.diff_perf_runs(lo, hi, dn=10, decisions=2000)
        self.assertEqual(res["cycles_per_game"], 10_000_000.0)
        self.assertEqual(res["instructions_per_game"], 25_000_000.0)
        self.assertEqual(res["cycles_per_decision"], 5000.0)
        self.assertEqual(res["instructions_per_decision"], 12500.0)
        self.assertEqual(res["ipc"], 2.5)

    def test_compute_and_aggregate_with_perf(self):
        rows = []
        for seed, dec, pol_ir, w_ir, wo_ir, cyc_pol, cyc_rep in [
            (1, 2000, 12_000_000, 100_000_000, 90_000_000, 40_000_000, 36_000_000),
            (2, 2500, 17_500_000, 125_000_000, 110_000_000, 55_000_000, 48_000_000),
            (3, 1800, 9_000_000, 90_000_000, 82_000_000, 36_000_000, 32_400_000),
        ]:
            game = {
                "policy": "heuristic",
                "seed": seed,
                "turn_cap": 300,
                "decisions": dec,
                "turns": 50,
                "winner": 0,
                "stalled": False,
                "events": 20000,
                "chain_hash": "0123456789abcdef",
                "replay_match": True,
            }
            p_pol = {"cycles_per_game": float(cyc_pol), "cycles_per_decision": round(cyc_pol / dec, 2)}
            p_rep = {"cycles_per_game": float(cyc_rep), "cycles_per_decision": round(cyc_rep / dec, 2)}
            rows.append(PC.compute_seed_metrics(game, pol_ir, w_ir, wo_ir, p_pol, p_rep))

        agg = PC.aggregate_policy("heuristic", rows)
        self.assertEqual(agg["decisions_per_game"], 2000.0)
        self.assertEqual(agg["ir_per_decision"], 6000.0)
        self.assertEqual(agg["ir_per_game_with_policy"], 100_000_000.0)
        self.assertEqual(agg["ir_per_game_without_policy"], 90_000_000.0)
        self.assertEqual(agg["delta_ir_per_game"], 10_000_000.0)
        self.assertEqual(agg["delta_ir_per_decision"], 5000.0)
        self.assertEqual(agg["cycles_per_decision"], 20000.0)
        self.assertEqual(agg["delta_cycles_per_decision"], 2000.0)

    def test_compute_and_aggregate_busy(self):
        game = {
            "policy": "random",
            "seed": 1,
            "turn_cap": 300,
            "decisions": 5000,
            "turns": 100,
            "winner": 2,
            "stalled": False,
            "events": 50000,
            "chain_hash": "fedcba9876543210",
            "replay_match": True,
        }
        row = PC.compute_seed_metrics(game, 4_000_000, 180_000_000, 179_000_000)
        self.assertEqual(row["cycles_per_decision"], "busy")
        self.assertEqual(row["delta_cycles_per_decision"], "busy")
        agg = PC.aggregate_policy("random", [row])
        self.assertEqual(agg["cycles_per_decision"], "busy")
        self.assertEqual(agg["delta_cycles_per_decision"], "busy")

    def test_replay_mismatch_rejected(self):
        game = {
            "policy": "fixed",
            "seed": 1,
            "turn_cap": 300,
            "decisions": 100,
            "turns": 10,
            "winner": 0,
            "stalled": False,
            "events": 1000,
            "chain_hash": "0000000000000000",
            "replay_match": False,
        }
        with self.assertRaises(ValueError):
            PC.compute_seed_metrics(game, 1000, 5000, 4000)


class QuietGateTests(unittest.TestCase):
    def test_quiet_immediately(self):
        now = [0.0]
        ok, load1, waited, rem = PC.wait_for_quiet(
            300.0,
            nproc=32,
            load_fn=lambda: 1.6,
            sleep_fn=lambda s: now.__setitem__(0, now[0] + s),
            clock_fn=lambda: now[0],
        )
        self.assertTrue(ok)
        self.assertEqual(load1, 1.6)
        self.assertEqual(waited, 0.0)
        self.assertEqual(rem, 300.0)

    def test_waits_until_quiet(self):
        now = [0.0]
        loads = iter([6.4, 4.0, 2.5])
        ok, load1, waited, rem = PC.wait_for_quiet(
            30.0,
            poll_s=5.0,
            nproc=32,
            load_fn=lambda: next(loads),
            sleep_fn=lambda s: now.__setitem__(0, now[0] + s),
            clock_fn=lambda: now[0],
        )
        self.assertTrue(ok)
        self.assertEqual(load1, 2.5)
        self.assertEqual(waited, 10.0)
        self.assertEqual(rem, 20.0)

    def test_times_out_busy(self):
        now = [0.0]
        ok, load1, waited, rem = PC.wait_for_quiet(
            12.0,
            poll_s=5.0,
            nproc=32,
            load_fn=lambda: 8.0,
            sleep_fn=lambda s: now.__setitem__(0, now[0] + s),
            clock_fn=lambda: now[0],
        )
        self.assertFalse(ok)
        self.assertEqual(load1, 8.0)
        self.assertEqual(waited, 12.0)
        self.assertEqual(rem, 0.0)


if __name__ == "__main__":
    unittest.main()
