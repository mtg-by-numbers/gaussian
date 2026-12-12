#!/usr/bin/env python3
"""tools/eval/ladder.py: the table, the paired difference, the D25 branches, resume and failure.

  python3 -I tools/eval/test_ladder.py

The documents are made up. The end-to-end cases run a stand-in `pair` script under /usr/bin/time
and are skipped on a box without it.
"""
import io
import json
import os
import sys
import tempfile
import unittest
from contextlib import redirect_stdout, redirect_stderr

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import core_seconds as cs  # noqa: E402
import ladder as ld  # noqa: E402

FAKE_PAIR = '''
import json, os, sys, time
a = sys.argv[1:]
arg = lambda k: a[a.index(k) + 1]
open(os.path.join(os.path.dirname(arg("--out")), "order"), "a").write(
    arg("--candidate") + " " + arg("--seeds") + " " + " ".join(a) + "\\n")
if "HANG" in arg("--candidate") and arg("--seeds").startswith("3"):
    time.sleep(60)
if "FAIL" in arg("--candidate"):
    sys.exit(3)
open(arg("--out") + ".calls", "a").write("x")
n = 4
blocks = [0.25 + 0.05 * (i % 2) for i in range(n)]
doc = {"command": a, "candidate": arg("--candidate"), "field": arg("--field"), "games": n * 4,
       "capped": 4, "stalled": 0, "win_share": {"mean": 0.3, "lo": 0.2, "hi": 0.4, "null": 0.25},
       "blocks": {"win_share": blocks, "place": blocks}}
json.dump(doc, open(arg("--out"), "w"))
print("pair: x, seeds 1..4, %d games (4 capped, 0 stalled, 100 decisions) -> out" % (n * 4))
'''

CFG = {"cap": 10, "lists": "l", "decks": ["a", "b"], "standins": True, "game_seats": 4,
       "rungs": ["hbot", "search-tree-100"], "today": "search-tree-100"}


def mk(win=0.3, lo=0.2, hi=0.4, null=0.25, blocks=None, cpu=1.0, stalled=0, name="x"):
    blocks = [win] * 50 if blocks is None else blocks
    return {"candidate": name, "field": "f", "win_share": win, "lo": lo, "hi": hi, "null": null,
            "games": 200, "capped": 10, "stalled": stalled, "capped_share": 0.05,
            "cpu_per_game": cpu, "peak_rss_mb": 100.0, "blocks": blocks}


def ladder_cells(h2h, mine_hbot, today_hbot):
    return {("new", "search-tree-100"): h2h, ("new", "hbot"): mine_hbot,
            ("search-tree-100", "hbot"): today_hbot}


def d25(h2h, mine, today):
    cells = ladder_cells(h2h, mine, today)
    return ld.compare("new", cells, "search-tree-100", "search-tree-100")


class Paired(unittest.TestCase):
    def test_the_difference_matches_a_hand_worked_value(self):
        # d = .25, 0, .25, 0: mean .125, sd sqrt(4 * .125^2 / 3) = .144338, half 1.96 * sd / 2
        a = mk(blocks=[0.5, 0.25, 0.25, 0.0])
        b = mk(blocks=[0.25, 0.25, 0.0, 0.0])
        d = ld.paired(a, b)
        self.assertAlmostEqual(d["mean"], 0.125)
        self.assertAlmostEqual(d["lo"], 0.125 - 0.141451, places=5)
        self.assertAlmostEqual(d["hi"], 0.125 + 0.141451, places=5)

    def test_unequal_lengths_and_stalls_are_not_paired(self):
        self.assertIsNone(ld.paired(mk(blocks=[0.1, 0.2, 0.3]), mk(blocks=[0.1, 0.2])))
        self.assertIsNone(ld.paired(mk(stalled=1), mk()))
        self.assertIsNone(ld.paired(mk(), mk(stalled=2)))


class D25(unittest.TestCase):
    def blocks(self, mean, wiggle=0.01):
        return [mean + (wiggle if i % 2 else -wiggle) for i in range(50)]

    def test_pass(self):
        r = d25(mk(lo=0.3, hi=0.5), mk(blocks=self.blocks(0.30)), mk(blocks=self.blocks(0.30)))
        self.assertEqual(r["d25"], "pass")

    def test_fail_when_head_to_head_is_below_the_null(self):
        r = d25(mk(lo=0.1, hi=0.2), mk(blocks=self.blocks(0.3)), mk(blocks=self.blocks(0.3)))
        self.assertEqual(r["d25"], "fail")

    def test_fail_when_paired_upper_bound_is_below_zero(self):
        r = d25(mk(lo=0.3, hi=0.5), mk(blocks=self.blocks(0.1)), mk(blocks=self.blocks(0.3)))
        self.assertEqual(r["d25"], "fail")

    def test_not_separated(self):
        r = d25(mk(lo=0.2, hi=0.4), mk(blocks=self.blocks(0.3)), mk(blocks=self.blocks(0.3)))
        self.assertEqual(r["d25"], "not separated")

    def test_pass_needs_the_paired_lower_bound_above_the_floor(self):
        r = d25(mk(lo=0.3, hi=0.5), mk(blocks=self.blocks(0.27, 0.3)), mk(blocks=self.blocks(0.30, -0.3)))
        self.assertEqual(r["d25"], "not separated")

    def test_unpaired_cannot_pass(self):
        r = d25(mk(lo=0.3, hi=0.5), mk(blocks=[0.3] * 49 + [0.3, 0.3]), mk(blocks=[0.3] * 50))
        self.assertIsNone(r["paired"])
        self.assertEqual(r["d25"], "not separated")

    def test_unequal_cpu_is_said(self):
        r = d25(mk(lo=0.3, hi=0.5), mk(blocks=self.blocks(0.3), cpu=4.0),
                mk(blocks=self.blocks(0.3), cpu=1.0))
        self.assertEqual(r["cpu_ratio"], 4.0)
        self.assertEqual(r["d25"], "pass at unequal CPU")

    def test_too_few_blocks_gives_no_verdict(self):
        few = [0.3, 0.31] * 10
        r = d25(mk(lo=0.3, hi=0.5, blocks=few), mk(blocks=few), mk(blocks=few))
        self.assertIsNone(r["d25"])
        rep = {"cells": [], "worst": {}, "against_today": [r], "today": "t", "seeds": "1..20",
               "decks": [], "commit": "c", "blocks": 20}
        text = ld.render(rep)
        self.assertIn("too few blocks for a verdict", text)
        self.assertNotIn("D25:", text)


class Chunks(unittest.TestCase):
    def test_seed_ranges_split_inclusively(self):
        self.assertEqual(ld.chunks("1..10", 4), ["1..4", "5..8", "9..10"])
        self.assertEqual(ld.chunks("1..=3", 0), ["1..3"])

    def test_rungs_split_outside_brackets(self):
        self.assertEqual(ld.split_top("hbot,t[a=1,b=2],u"), ["hbot", "t[a=1,b=2]", "u"])

    def test_fixed_decks_and_record_flags(self):
        cfg = dict(CFG, lists="fixed")
        cmd = ld.pair_command("p", cfg, "a", "hbot", "1..2", "c", 1, "target/rec")
        for flag in ("--lists", "--decks", "--standins"):
            self.assertNotIn(flag, cmd)
        self.assertEqual(cmd[cmd.index("--record") + 1], "target/rec")
        self.assertIn("--lists", ld.pair_command("p", CFG, "a", "hbot", "1..2", "c", 1))
        self.assertNotIn("--record", ld.pair_command("p", CFG, "a", "hbot", "1..2", "c", 1))

    def test_merge_joins_blocks_and_weights_cpu_by_games(self):
        a = dict(mk(blocks=[0.5, 0.0], cpu=1.0), cpu_seconds=20.0, chunks=1)
        b = dict(mk(blocks=[0.25, 0.25], cpu=3.0), cpu_seconds=60.0, chunks=1)
        m = ld.merge([a, b])
        self.assertEqual(m["games"], 400)
        self.assertEqual(m["blocks"], [0.5, 0.0, 0.25, 0.25])
        self.assertAlmostEqual(m["win_share"], 0.25)
        self.assertAlmostEqual(m["cpu_per_game"], 0.2)
        self.assertEqual(m["chunks"], 2)


class Report(unittest.TestCase):
    def test_table_worst_rung_and_footer(self):
        cells = {("a", "hbot"): mk(win=0.40, lo=0.35, hi=0.45, name="a"),
                 ("a", "search-tree-100"): mk(win=0.20, lo=0.15, hi=0.25, name="a")}
        rep = ld.build(CFG, ["a"], cells, {"seeds": "1..50", "decks": ["a", "b"], "commit": "abc",
                                           "blocks": 50})
        self.assertEqual(rep["worst"]["a"][1], "search-tree-100")
        text = ld.render(rep)
        self.assertIn("| `a` | `hbot` | 0.4000 [0.3500, 0.4500] | 200 | 5.0% | 1.000 | 100.0 |", text)
        self.assertIn("`search-tree-100` (-0.0500)", text)
        self.assertIn("Seeds 1..50; decks ['a', 'b']; commit abc; 50 blocks.", text)


@unittest.skipUnless(os.access(cs.TIME, os.X_OK), "no /usr/bin/time on this box")
class EndToEnd(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.fake = os.path.join(self.tmp.name, "pair.py")
        with open(self.fake, "w") as fh:
            fh.write(FAKE_PAIR)
        self.cfg = os.path.join(self.tmp.name, "l.toml")
        with open(self.cfg, "w") as fh:
            fh.write('cap = 10\nlists = "l"\nstandins = true\n[[rung]]\nname = "hbot"\n'
                     '[[rung]]\nname = "t[a=1;b=2]"\ntoday = true\n')
        self.out = os.path.join(self.tmp.name, "out")

    def run_ladder(self, *arms, extra=()):
        cmd = [sys.executable, "-I", self.fake]
        # the binary is a script: wrap through a shell-free launcher script
        launcher = os.path.join(self.tmp.name, "pair")
        with open(launcher, "w") as fh:
            fh.write("#!%s -I\nimport sys\nsys.argv[0] = %r\nexec(open(%r).read())\n"
                     % (sys.executable, self.fake, self.fake))
        os.chmod(launcher, 0o755)
        argv = ["--bin", launcher, "--seeds", "1..4", "--jobs", "1", "--commit", "c",
                "--out", self.out, "--config", self.cfg]
        for a in arms:
            argv += ["--arm", a]
        argv += list(extra)
        o, e = io.StringIO(), io.StringIO()
        with redirect_stdout(o), redirect_stderr(e):
            code = ld.main(argv)
        return code, o.getvalue(), e.getvalue()

    def test_a_run_writes_the_report_and_a_second_run_reuses_it(self):
        code, text, _ = self.run_ladder("a[x=1]", "t[a=1;b=2]")
        self.assertEqual(code, 0)
        self.assertIn("`a[x=1]`", text)
        self.assertIn("too few blocks for a verdict", text)
        with open(os.path.join(self.out, "ladder.json")) as fh:
            self.assertEqual(len(json.load(fh)["cells"]), 4)
        calls = [n for n in os.listdir(self.out) if n.endswith(".calls")]
        self.assertEqual(len(calls), 4)
        code, text2, _ = self.run_ladder("a[x=1]", "t[a=1;b=2]")
        self.assertEqual(code, 0)
        self.assertEqual(text, text2)
        for n in calls:
            with open(os.path.join(self.out, n)) as fh:
                self.assertEqual(fh.read(), "x")

    def test_chunks_interleave_arms_and_rungs_choose(self):
        code, _, _ = self.run_ladder("a", "b", extra=["--chunk", "2", "--rungs", "hbot",
                                                      "--fixed-decks", "--record", "target/r"])
        self.assertEqual(code, 0)
        with open(os.path.join(self.out, "order")) as fh:
            lines = [ln.split() for ln in fh]
        self.assertEqual([ln[:2] for ln in lines],
                         [["a", "1..2"], ["b", "1..2"], ["a", "3..4"], ["b", "3..4"]])
        self.assertIn("--record", lines[0])
        self.assertNotIn("--lists", lines[0])
        with open(os.path.join(self.out, "ladder.json")) as fh:
            rep = json.load(fh)
        self.assertEqual([(c["arm"], c["rung"], c["games"], c["chunks"]) for c in rep["cells"]],
                         [("a", "hbot", 32, 2), ("b", "hbot", 32, 2)])

    def test_a_timed_out_chunk_is_reported_and_the_rest_resumes(self):
        extra = ["--chunk", "2", "--rungs", "hbot", "--timeout", "2"]
        code, text, err = self.run_ladder("HANG", "a", extra=extra)
        self.assertEqual(code, 1)
        self.assertIn("timed out", err)
        self.assertIn("- `HANG` against `hbot`, seeds 3..4", text)
        with open(os.path.join(self.out, "ladder.json")) as fh:
            rep = json.load(fh)
        self.assertEqual(rep["timed_out"], [["HANG", "hbot", "3..4"]])
        cell = [c for c in rep["cells"] if c["arm"] == "HANG"][0]
        self.assertEqual((cell["games"], cell["chunks"]), (16, 1))
        with open(os.path.join(self.out, "order")) as fh:
            before = len(fh.readlines())
        self.run_ladder("HANG", "a", extra=extra)
        with open(os.path.join(self.out, "order")) as fh:
            self.assertEqual(len(fh.readlines()) - before, 1)  # only the hung chunk starts again

    def test_a_failing_pair_stops_the_run(self):
        code, text, err = self.run_ladder("FAIL")
        self.assertEqual(code, 1)
        self.assertEqual(text, "")
        self.assertIn("pair failed (exit 3)", err)


if __name__ == "__main__":
    unittest.main()
