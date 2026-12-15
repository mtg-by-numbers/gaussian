"""Fixture tests for tools/bench/cmdr_profile.py.

  python3 -m unittest tools/bench/test_cmdr_profile.py

No test runs pair, valgrind or perf: every number is fed as canned
`callgrind_annotate` output, canned `perf stat` CSV and canned pair rows, and
`--dry-run` is checked on its printed commands.
"""

import io
import json
import os
import sys
import tempfile
import unittest
from contextlib import redirect_stdout

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import cmdr_profile as C  # noqa: E402
import gameprof as G  # noqa: E402

SELF_LO = """\
--------------------------------------------------------------------------------
Ir         file:function
--------------------------------------------------------------------------------
60,000,000,000  crates/gx-front/src/json.rs:<gx_front::json::P>::string [/bin/pair]
 1,500,000  crates/gx-run/src/pair/game.rs:pair::game::play_one [/bin/pair]
   270,000,000  crates/gx-view/src/chars/base.rs:gx_view::derive::refresh_closure [/bin/pair]
    50,000,000  crates/gx-core/src/control/mod.rs:gx_core::control::emit_control [/bin/pair]
    20,000,000  crates/gx-state/src/event/emit/regions.rs:gx_state::event::emit::emit_control [/bin/pair]
"""

SELF_HI = """\
--------------------------------------------------------------------------------
Ir         file:function
--------------------------------------------------------------------------------
60,000,000,000  crates/gx-front/src/json.rs:<gx_front::json::P>::string [/bin/pair]
 4,000,000  crates/gx-run/src/pair/game.rs:pair::game::play_one [/bin/pair]
   400,000,000  crates/gx-view/src/chars/base.rs:gx_view::derive::refresh_closure [/bin/pair]
   250,000,000  crates/gx-core/src/control/mod.rs:gx_core::control::emit_control [/bin/pair]
   100,000,000  crates/gx-state/src/event/emit/regions.rs:gx_state::event::emit::emit_control [/bin/pair]
"""

INC_LO = """\
--------------------------------------------------------------------------------
Ir         file:function
--------------------------------------------------------------------------------
60,000,000,000  crates/gx-front/src/json.rs:<gx_front::json::P>::string [/bin/pair]
 270,000,000  crates/gx-view/src/chars/base.rs:gx_view::derive::refresh_closure [/bin/pair]
  50,000,000  crates/gx-core/src/control/mod.rs:gx_core::control::emit_control [/bin/pair]
"""

INC_HI = """\
--------------------------------------------------------------------------------
Ir         file:function
--------------------------------------------------------------------------------
60,000,000,000  crates/gx-front/src/json.rs:<gx_front::json::P>::string [/bin/pair]
 400,000,000  crates/gx-view/src/chars/base.rs:gx_view::derive::refresh_closure [/bin/pair]
 250,000,000  crates/gx-core/src/control/mod.rs:gx_core::control::emit_control [/bin/pair]
"""

PERF_LO = """\
60000000000,,instructions:u,1000000,100.00,,
20000000000,,cycles:u,1000000,100.00,,
"""
PERF_HI = """\
60800000000,,instructions:u,1000000,100.00,,
20300000000,,cycles:u,1000000,100.00,,
"""


def play(seeds, games, decisions, wall_ms, ended=None):
    return {"seeds": seeds, "games": games, "decisions": decisions, "wall_ms": wall_ms,
            "ended": games if ended is None else ended, "deccap": 0, "turncap": 0, "stalled": 0}


def callgrind(self_text, inc_text):
    return {"total": sum(C.parse_by_file(self_text).values()),
            "self": G.parse_callgrind_annotate(self_text, inclusive=False),
            "incl": G.parse_callgrind_annotate(inc_text, inclusive=True),
            "files": C.parse_by_file(self_text)}


def document(perf=True, cg=True, tmp=None):
    low = play((1, 4), 16, 8000, 5200)
    high = play((1, 64), 256, 128000, 5500, ended=252)
    doc = {"commit": "abc1234567", "build": "release profile (fat link-time optimisation, 1 codegen unit)",
           "machine": "x86_64 cpu family 26, model 68, stepping 0",
           "command": "python3 -I tools/bench/cmdr_profile.py --seeds 1-64",
           "seeds": 64, "native": {"low": low, "high": high}, "callgrind": None, "perf": None,
           "out": os.path.join(tmp or ".", "commander-games.md"),
           "img": os.path.join(tmp or ".", "img", "commander-games.svg")}
    rate = C.native_rates(low, high)
    if rate is not None:
        doc["native"]["decisions_per_s"] = rate
    if cg:
        cg_lo = play((1, 4), 16, 8000, 5200)
        cg_hi = play((1, 12), 48, 24000, 5300)
        got = C.callgrind_numbers(callgrind(SELF_LO, INC_LO), callgrind(SELF_HI, INC_HI),
                                  cg_lo, cg_hi, high)
        got["seeds"] = (4, 12)
        doc["callgrind"] = got
    if perf:
        e_lo, e_hi = G.parse_perf_stat(PERF_LO), G.parse_perf_stat(PERF_HI)
        doc["perf"] = C.perf_rates(e_lo, e_hi, high["decisions"] - low["decisions"]) or {"skipped": "none"}
    else:
        doc["perf"] = {"skipped": "hardware counter skipped: the PMU is not readable"}
    return doc


class Page(unittest.TestCase):
    def test_the_page_has_every_tile_and_fold(self):
        text = C.render(document())
        self.assertIn('<div class="stats cols5">', text)
        self.assertEqual(text.count('class="stat"'), 5)
        for tile in ("Decisions a second", "One decision", "One decision, cycles", "Games and seeds",
                     "Games that end"):
            self.assertIn(tile, text)
        self.assertIn("abc1234567", text)
        self.assertIn("| Phase | Instructions | Share |", text)
        self.assertIn("Full numbers: instruction phases, 3 rows", text)
        self.assertIn("Full numbers: top 15 symbols by self Ir per decision,", text)
        self.assertIn("Full numbers: top 15 symbols by inclusive Ir per decision,", text)
        self.assertIn("gx_view::derive::refresh_closure", text)
        # 400,000 decisions/s from (128000-8000)/(5.5-5.2)s
        self.assertIn("400,000", text)

    def test_the_stand_in_stamp_is_stated(self):
        doc = document()
        self.assertIn("Stand-ins: not recorded by this build.", C.render(doc))
        doc["native"]["high"]["standins"] = {"picker": 1, "per_deck": [3, 0, 1, 0],
                                           "commander": [False, False, True, False],
                                           "digest": "00a1b2c3d4e5f607"}
        text = C.render(doc)
        self.assertIn("Stand-ins (picker `1`): `3, 0, 1, 0` per deck, `1` commanders, "
                      "digest `00a1b2c3d4e5f607`.", text)

    def test_read_pair_keeps_the_stamp_and_the_decisions(self):
        with tempfile.TemporaryDirectory() as tmp:
            result = os.path.join(tmp, "result.json")
            stamp = {"picker": 2, "per_deck": [0, 0, 0, 0], "commander": [False] * 4,
                     "digest": "0000000000000000"}
            with open(result, "w", encoding="utf-8") as f:
                json.dump({"decisions": 7, "decks": {"source": "lists", "standins": stamp}}, f)
            summary = json.dumps({"games": 4, "ended": 3, "deccap": 1, "turncap": 0, "stalled": 1})
            got = C.read_pair(["pair", "--out", result], "noise\n" + summary + "\n", (1, 1), 250.0)
            self.assertEqual((got["standins"], got["decisions"], got["games"], got["ended"], got["wall_ms"]),
                             (stamp, 7, 4, 3, 250.0))

    def test_a_missing_input_is_not_measured(self):
        text = C.render(document(perf=False, cg=False))
        self.assertGreaterEqual(text.lower().count("not measured"), 3)
        self.assertNotIn("18,750", text)  # a cycles or symbol figure from the canned input
        self.assertIn("Not measured: this host could not take the Callgrind pair", text)
        self.assertIn("hardware counter skipped", text)

    def test_every_published_number_has_a_manifest_row(self):
        import manifest
        with tempfile.TemporaryDirectory() as tmp:
            doc = document(tmp=tmp)
            manifest.begin()
            text = C.render(doc)
            rows = manifest.rows(doc["out"], text)
            self.assertGreater(len(rows), 8)
            values = {r[2] for r in rows}
            self.assertIn("400,000", values)
            self.assertIn("25,625", values)
            got = manifest.entry(doc["out"], C.TOOL, text, {"commit": doc["commit"]})
            self.assertTrue(got["rows"])
            have = {manifest.vkey(r[2]) for r in rows}
            missing = []
            for _anchor, t, bearing, kind, _gen in manifest.units(text):
                if not bearing or kind == "header":
                    continue
                for tok, _unit, flags in manifest.tokens(t):
                    if "bytes" in flags or "count" in flags or ("about" in flags and "measured" not in flags):
                        continue
                    if manifest.vkey(tok) not in have:
                        missing.append(tok)
            self.assertEqual(missing, [])

    def test_the_dry_run_prints_the_commands_and_writes_nothing(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = os.path.join(tmp, "page.md")
            buf = io.StringIO()
            with redirect_stdout(buf):
                code = C.main(["--dry-run", "--lists", os.path.join(tmp, "m1"),
                               "--seeds", "1-64", "--callgrind-seeds", "4,12",
                               "--out", out, "--img", os.path.join(tmp, "img", "page.svg")])
            self.assertEqual(code, 0)
            printed = buf.getvalue()
            self.assertIn("valgrind --tool=callgrind", printed)
            self.assertIn("callgrind_annotate", printed)
            self.assertIn("--jobs 1", printed)
            self.assertIn("target/profiling/pair", printed)
            self.assertIn("perf stat", printed)
            self.assertFalse(os.path.exists(out))

    def test_seed_specs_are_checked(self):
        self.assertEqual(C.seed_range("1-64"), (1, 64))
        self.assertEqual(C.count_pair("4,12"), (4, 12))
        for bad in ("64-1", "one", ""):
            with self.assertRaises(ValueError):
                C.seed_range(bad)
        for bad in ("4", "12,4", "0,4"):
            with self.assertRaises(ValueError):
                C.count_pair(bad)


if __name__ == "__main__":
    unittest.main()
