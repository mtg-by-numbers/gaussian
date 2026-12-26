"""Tests for tools/xengine/parity/parity.py over the hand-written traces in fixtures/.

    python3 -I -m unittest tools/xengine/parity/test_parity.py

fixtures/main: game 0 identical on all four engines; game 1 policy, sequence and options;
game 2 start and payment, with the third-party engine missing the game.
fixtures/extra: projection, terminal, and the excluded classes chance, stall, unencodable and
a refused deck.
fixtures/botview: game 0 identical everywhere; game 1 botview (perm.power); game 2 policy
with detail.repro; game 3 options.
fixtures/follow: one game, identical to k=5, where one side stops with `X 0 5 follow not-offered 0114`
and then writes a differing S: the pair is compared, not excluded, and its class is follow.
"""
import importlib
import importlib.util
import json
import os
import struct
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("parity", os.path.join(HERE, "parity.py"))
parity = importlib.util.module_from_spec(spec)
sys.modules["parity"] = parity
spec.loader.exec_module(parity)

ENGINES = ("gaussian", "gorge", "dirac", "third-party")


def load(sub):
    return {e: parity.parse_trace(os.path.join(HERE, "fixtures", sub, e + ".tsv")) for e in ENGINES}


def pair_row(doc, a, b):
    return doc["pairs"][f"{min(a, b)}~{max(a, b)}"]


def first(doc, a, b, cls):
    return pair_row(doc, a, b)["first_divergences"][cls][0]


class MainFixtures(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.doc = parity.compare(load("main"))

    def test_identical_game_and_rates(self):
        row = pair_row(self.doc, "gaussian", "gorge")
        self.assertEqual((row["games_compared"], row["identical"]), (3, 1))
        self.assertAlmostEqual(row["identical_rate"], 1 / 3, places=5)
        allr = self.doc["all"]
        # the third-party trace lacks game 2, so only games 0 and 1 are in the all-engine set
        self.assertEqual((allr["games_compared"], allr["identical"]), (2, 1))
        self.assertEqual(allr["identical_rate"], 0.5)
        self.assertEqual(allr["excluded_by_reason"], {"missing": 1})

    def test_policy(self):
        self.assertEqual(first(self.doc, "gaussian", "gorge", "policy"),
                         {"game": 1, "k": 1, "class": "policy", "field": "chosen"})

    def test_sequence(self):
        self.assertEqual(first(self.doc, "gaussian", "dirac", "sequence"),
                         {"game": 1, "k": 1, "class": "sequence", "field": "kind"})

    def test_options_with_o_records(self):
        row = first(self.doc, "gaussian", "third-party", "options")
        self.assertEqual((row["game"], row["k"], row["field"]), (1, 1, "options_hash"))
        self.assertEqual(row["detail"], {"only_left": ["0000000000000031"],
                                         "only_right": ["0000000000000032"]})

    def test_start(self):
        row = first(self.doc, "gaussian", "gorge", "start")
        self.assertEqual((row["game"], row["k"], row["field"]), (2, 0, "projection_hash"))

    def test_payment_from_p_records(self):
        row = first(self.doc, "dirac", "gaussian", "payment")
        self.assertEqual((row["game"], row["k"], row["field"]), (2, 2, "battlefield.tapped"))

    def test_missing_engine_is_excluded(self):
        row = pair_row(self.doc, "gaussian", "third-party")
        self.assertEqual(row["games_compared"], 2)
        self.assertEqual(row["excluded_by_reason"], {"missing": 1})

    def test_depth(self):
        # game 0 identical (1.0), game 1 diverges at k=1 of 2 canonical decisions (0.5)
        row = pair_row(self.doc, "gaussian", "gorge")
        self.assertAlmostEqual(row["mean_agreement_depth"], (1.0 + 0.5 + 0.0) / 3, places=5)
        self.assertEqual(self.doc["all"]["mean_agreement_depth"], 0.75)

    def test_all_engine_histogram_takes_earliest_pair(self):
        # game 1: policy, sequence and options all diverge at k=1; ties go to the first pair key
        self.assertEqual(self.doc["all"]["class_histogram"], {"sequence": 1})

    def test_per_engine_decisions(self):
        st = self.doc["per_engine"]["gaussian"]
        self.assertEqual(st["canonical_per_game"], {"mean": 2.0, "min": 2, "max": 2})
        self.assertEqual(st["native_per_game"], {"mean": 3.0, "min": 3, "max": 3})
        self.assertEqual(st["elided_per_game"], {"mean": 1.0, "min": 1, "max": 1})
        self.assertEqual(self.doc["per_engine"]["third-party"]["games"], 2)


class ExtraFixtures(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.doc = parity.compare(load("extra"))

    def test_projection_with_field_names(self):
        row = first(self.doc, "gaussian", "gorge", "projection")
        self.assertEqual((row["game"], row["k"], row["field"]), (0, 2, "seat0.life"))

    def test_terminal(self):
        row = first(self.doc, "gaussian", "gorge", "terminal")
        self.assertEqual((row["game"], row["k"], row["field"]), (1, 2, "winner"))

    def test_excluded_classes(self):
        ex = lambda a, b: pair_row(self.doc, a, b)["excluded_by_reason"]
        self.assertEqual(ex("gaussian", "gorge"), {"chance": 1})
        self.assertEqual(ex("dirac", "gorge"), {"refused": 1})
        self.assertEqual(ex("gorge", "third-party"), {"stall": 1, "unencodable": 1})
        self.assertEqual(ex("gaussian", "third-party"), {"chance": 1, "unencodable": 1})
        self.assertEqual(ex("dirac", "third-party"), {"refused": 1, "unencodable": 1})
        self.assertEqual(pair_row(self.doc, "gorge", "third-party")["games_compared"], 1)

    def test_excluded_games_are_not_passes(self):
        row = pair_row(self.doc, "gaussian", "third-party")
        self.assertEqual((row["games_compared"], row["identical"]), (1, 1))
        self.assertEqual(self.doc["all"]["games_compared"], 1)
        self.assertEqual(self.doc["all"]["identical"], 0)

    def test_every_class_seen(self):
        seen, skipped = set(), set()
        for sub in ("main", "extra", "botview", "follow"):
            doc = parity.compare(load(sub))
            for row in list(doc["pairs"].values()) + [doc["all"]]:
                seen.update(row["class_histogram"])
                skipped.update(row["excluded_by_reason"])
        # `chars` needs the C and F side records; test_chars.py builds its games.
        self.assertEqual(seen, set(parity.CLASSES) - {"chars"})
        self.assertEqual(skipped, {"chance", "stall", "unencodable", "refused", "missing"})


V11 = (
    "0600060100040028000000000005005a00000400000000000000000028000000000005005a000004000000000000000000"
    "28000000000005005a00000400000000000000000028000000000005005a00000400000000000000000000000000000003"
    "00140000000000000000000000ffff960001010000000000000000ffff970001010000000000000000ffff000001000000"
    "000000030003000300020000ffff0500050002000100000200020002000100000000"
)


class ExceptionClassFixtures(unittest.TestCase):
    def test_panic_is_its_own_class_and_reason(self):
        rec = parity._exception(["2", "1", "panic", "panic at turn 3: boom"])
        self.assertEqual(rec, ("X", 2, 1, "panic", "panic at turn 3: boom"))
        self.assertIn("panic", parity.X_CLASSES)
        self.assertIn("panic", parity.EXCLUDE)
        self.assertEqual(parity._exclusion(([rec], []), None), (0, "panic", "panic at turn 3: boom"))


class BotviewFixtures(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.traces = load("botview")
        cls.doc = parity.compare(cls.traces)

    def test_game_zero_identical_everywhere(self):
        for i, a in enumerate(ENGINES):
            for b in ENGINES[i + 1:]:
                res = parity.compare_game(self.traces[a]["games"][0], self.traces[b]["games"][0])
                self.assertEqual(res, {"status": "identical", "depth": 1.0})
        self.assertEqual((self.doc["all"]["games_compared"], self.doc["all"]["identical"]), (4, 1))

    def test_botview_perm_power_stops_at_b(self):
        self.assertEqual(first(self.doc, "gaussian", "gorge", "botview"),
                         {"game": 1, "k": 1, "class": "botview", "field": "perm.power"})
        self.assertEqual(pair_row(self.doc, "gaussian", "gorge")["class_histogram"], {"botview": 1})
        res = parity.compare_game(self.traces["gaussian"]["games"][1], self.traces["gorge"]["games"][1])
        self.assertEqual(res["class"], "botview")
        self.assertEqual(res["field"], "perm.power")
        self.assertEqual(self.traces["gaussian"]["games"][1]["stream"][res["_idx"]][0], "B")

    def test_policy_with_repro(self):
        # Sorted pair key is dirac~gaussian (left=dirac chosen 2, right=gaussian chosen 1).
        row = first(self.doc, "gaussian", "dirac", "policy")
        self.assertEqual(row, {
            "game": 2,
            "k": 1,
            "class": "policy",
            "field": "chosen",
            "detail": {"repro": {
                "kind": 3,
                "purpose": "0000000000000000",
                "options": "8000140096000001,8000140097000001,8100140000000001",
                "view_hex": V11,
                "left_chosen": 2,
                "right_chosen": 1,
            }},
        })
        # Direct left=gaussian, right=dirac order gives left_chosen=1, right_chosen=2.
        direct = parity.compare_game(self.traces["gaussian"]["games"][2], self.traces["dirac"]["games"][2])
        self.assertEqual(direct["detail"]["repro"]["view_hex"], V11)
        self.assertEqual(direct["detail"]["repro"]["left_chosen"], 1)
        self.assertEqual(direct["detail"]["repro"]["right_chosen"], 2)

    def test_options_after_matching_botview(self):
        self.assertEqual(first(self.doc, "gaussian", "third-party", "options"),
                         {"game": 3, "k": 1, "class": "options", "field": "options_hash"})

    def test_botview_without_u_reports_view_hash(self):
        head = "# engine=a commit=c policy=canon-heuristic view=masked start=" + "0" * 64 + " seats=4\n"
        ta = parity.parse_trace("a.tsv", head + "B\t0\t0\t0000000000000001\nE\t0\t0\t1\t0\t0\t0\n")
        tb = parity.parse_trace("b.tsv", head + "B\t0\t0\t0000000000000002\nE\t0\t0\t1\t0\t0\t0\n")
        res = parity.compare_game(ta["games"][0], tb["games"][0])
        self.assertEqual((res["class"], res["field"]), ("botview", "view_hash"))

    def test_golden_botview_tsv_decodes_to_json(self):
        path = os.path.join(HERE, "golden", "botview.tsv")
        rows = 0
        with open(path, encoding="utf-8") as fh:
            for line in fh:
                line = line.rstrip("\r\n")
                if not line or line.startswith("#"):
                    continue
                name, view_json, view_hex, _view_hash = line.split("\t")
                rows += 1
                exp = json.loads(view_json)
                got = parity._decode_view(bytes.fromhex(view_hex))
                proj_exp = exp["projection"]
                proj_got = got["projection"]
                for k in ("turn", "step", "active", "priority"):
                    self.assertEqual(proj_got[k], proj_exp[k], f"{name}: projection.{k}")
                for i, s in enumerate(proj_exp["seats"]):
                    p = f"seat{i}."
                    for k in ("life", "lost", "poison", "hand", "library", "commander_tax"):
                        self.assertEqual(proj_got[p + k], s[k], f"{name}: {p}{k}")
                    self.assertEqual(proj_got[p + "commander_damage"], tuple(s["commander_damage"]),
                                     f"{name}: {p}commander_damage")
                self.assertNotIn(f"seat{len(proj_exp['seats'])}.life", proj_got, f"{name}: seat count")
                for zone in ("graveyard", "exile", "command", "stack"):
                    self.assertEqual(proj_got[zone], tuple(proj_exp[zone]), f"{name}: {zone}")
                bf_exp = [tuple(e[k] for k in parity.BF_FIELDS) for e in proj_exp["battlefield"]]
                self.assertEqual(proj_got["battlefield"], bf_exp, f"{name}: battlefield")
                self.assertEqual(got["version"], 1, f"{name}: version")
                self.assertEqual(got["seat"], exp["seat"], f"{name}: seat")
                self.assertEqual(got["mulligans"], exp["mulligans"], f"{name}: mulligans")
                self.assertEqual(got["hand"], [(c["ref"], c["mana_value"], c["types"]) for c in exp["hand"]],
                                 f"{name}: hand")
                self.assertEqual(got["castable"], [(c["ref"], c["mana_value"], c["types"]) for c in exp["castable"]],
                                 f"{name}: castable")
                perm_exp = [tuple(p[k] for k in parity.PERM_FIELDS) for p in exp["perm"]]
                self.assertEqual(got["perm"], perm_exp, f"{name}: perm")
                self.assertEqual(got["declared"], [(d["creature"], d["other"]) for d in exp["declared"]],
                                 f"{name}: declared")
        self.assertGreater(rows, 0)

    def test_unknown_version_and_view_fields(self):
        raw = bytes.fromhex(V11)
        _, ver_off = parity._decode_projection(raw)
        bad_ver = bytearray(raw)
        bad_ver[ver_off] = 2
        self.assertEqual(parity.view_fields(raw, bytes(bad_ver)), ["bytes"])
        self.assertEqual(parity.view_fields(bytes(bad_ver), raw), ["bytes"])
        self.assertEqual(parity.view_fields(raw, raw[:-1]), ["bytes"])
        self.assertEqual(parity.view_fields(raw, raw + b"\x00"), ["bytes"])
        # Mutate seat and mulligans
        mut = bytearray(raw)
        mut[ver_off + 1] = 1
        mut[ver_off + 2] = 2
        self.assertEqual(parity.view_fields(raw, bytes(mut)), ["mulligans", "seat"])
        # Mutate each perm column on perm[2] (starts at offset 170)
        for col, off in (("power", 170), ("toughness", 172), ("types", 174),
                         ("keywords", 175), ("status", 176), ("combat", 177)):
            m = bytearray(raw)
            m[off] ^= 1
            self.assertEqual(parity.view_fields(raw, bytes(m)), [f"perm.{col}"])
        # Differing perm count names "perm"
        rows = {}
        with open(os.path.join(HERE, "golden", "botview.tsv"), encoding="utf-8") as fh:
            for line in fh:
                if line.strip() and not line.startswith("#"):
                    name, _, vhex, _ = line.rstrip("\r\n").split("\t")
                    rows[name] = bytes.fromhex(vhex)
        diff = parity.view_fields(rows["perm-and-declared"], rows["two-declared-picks"])
        self.assertEqual(diff, ["declared", "seat"])
        diff_counts = parity.view_fields(rows["hand-only"], rows["castable-commander"])
        self.assertEqual(diff_counts, ["castable", "command", "hand"])
        diff_perm_count = parity.view_fields(rows["all-types-bits"], rows["negative-power"])
        self.assertIn("perm", diff_perm_count)
        self.assertNotIn("perm.power", diff_perm_count)


class Parsing(unittest.TestCase):
    HEAD = "# engine=gaussian commit=c policy=canon-fixed view=masked start=" + "0" * 64 + " seats=4\n"

    def test_bad_record_names_the_line(self):
        text = self.HEAD + "S\t0\t0\t0000000000000010\nS\t0\t1\tnothex\n"
        with self.assertRaises(parity.ParseError) as cm:
            parity.parse_trace("t.tsv", text)
        self.assertTrue(str(cm.exception).startswith("t.tsv:3:"), str(cm.exception))

    def test_bad_tag_and_field_count(self):
        for bad in ("Q\t0\t0", "S\t0\t0", "X\t0\t0\tbogus\tx", "E\t0\t0\t1"):
            with self.assertRaises(parity.ParseError) as cm:
                parity.parse_trace("t.tsv", self.HEAD + bad + "\n")
            self.assertIn("t.tsv:2:", str(cm.exception))

    def test_header_rules(self):
        with self.assertRaises(parity.ParseError) as cm:
            parity.parse_trace("t.tsv", "S\t0\t0\t0000000000000010\n")
        self.assertIn("t.tsv:1:", str(cm.exception))
        with self.assertRaises(parity.ParseError) as cm:
            parity.parse_trace("t.tsv", self.HEAD + self.HEAD)
        self.assertIn("t.tsv:2:", str(cm.exception))

    def test_cli_bad_trace_exits_2_with_line(self):
        with tempfile.TemporaryDirectory(dir=os.path.join(HERE, "fixtures")) as d:
            bad = os.path.join(d, "bad.tsv")
            with open(bad, "w") as fh:
                fh.write(self.HEAD + "D\t0\tx\n")
            out = os.path.join(d, "out.json")
            r = subprocess.run([sys.executable, "-I", os.path.join(HERE, "parity.py"), "compare",
                                "--trace", f"gaussian={bad}", "--out", out],
                               capture_output=True, text=True)
            self.assertEqual(r.returncode, 2)
            self.assertIn("bad.tsv:2:", r.stderr)
            self.assertFalse(os.path.exists(out))


class PerfAndReport(unittest.TestCase):
    def test_perf_join_and_report(self):
        perf = {"summary": {"gaussian": {"wall_ns_per_game": {"mean": 8000.0},
                                         "instructions_per_game": {"mean": 4000.0}},
                            "gorge": {"wall_ns_per_game": {"mean": 6000.0},
                                      "instructions_per_game": None}}}
        doc = parity.compare(load("main"), perf)
        g = doc["per_engine"]["gaussian"]
        self.assertEqual(g["us_per_canonical_decision"], 4.0)  # 8 us / 2 canonical
        self.assertAlmostEqual(g["us_per_native_decision"], 8 / 3, places=5)
        self.assertEqual(g["instructions_per_canonical_decision"], 2000.0)
        self.assertIsNone(doc["per_engine"]["gorge"]["instructions_per_canonical_decision"])
        self.assertIsNone(doc["per_engine"]["dirac"]["us_per_canonical_decision"])
        md = parity.report(doc)
        self.assertIn("**1/2** games identical (50.0%)", md)
        self.assertIn("| gaussian~gorge |", md)
        self.assertEqual(md, parity.report(json.loads(json.dumps(doc))))
        self.assertNotIn("left-out-payable", md)
        doc["per_engine"]["gorge"].update(left_out=12, left_out_payable=2)
        self.assertIn("- gorge left 12 plays out", parity.report(doc))

    def test_output_is_deterministic(self):
        a = json.dumps(parity.compare(load("extra")), sort_keys=True)
        b = json.dumps(parity.compare(load("extra")), sort_keys=True)
        self.assertEqual(a, b)

    def test_cli_round_trip(self):
        with tempfile.TemporaryDirectory(dir=os.path.join(HERE, "fixtures")) as d:
            out = os.path.join(d, "parity.json")
            args = [sys.executable, "-I", os.path.join(HERE, "parity.py")]
            traces = []
            for e in ENGINES:
                traces += ["--trace", f"{e}={os.path.join(HERE, 'fixtures', 'main', e + '.tsv')}"]
            r = subprocess.run(args + ["compare"] + traces + ["--out", out], capture_output=True, text=True)
            self.assertEqual(r.returncode, 0, r.stderr)
            r = subprocess.run(args + ["report", out], capture_output=True, text=True)
            self.assertEqual(r.returncode, 0, r.stderr)
            self.assertTrue(r.stdout.startswith("## Cross-engine parity"))


def _pack_proj(turn=1, life0=40, bf=()):
    head = struct.pack("<HBBB", turn, 0, 0, 0)
    seats = struct.pack("<H", 1) + struct.pack("<iBBHHBH", life0, 0, 0, 7, 92, 0, 0)
    zones = struct.pack("<HHH", 0, 0, 0)
    bf_bytes = struct.pack("<H", len(bf)) + b"".join(struct.pack("<HBBHHHHH", *e) for e in bf)
    stack = struct.pack("<H", 0)
    return head + seats + zones + bf_bytes + stack


def _pack_view(bf, perms):
    proj = _pack_proj(bf=bf)
    tail = struct.pack("<BBBHHH", 1, 0, 0, 0, 0, len(perms))
    tail += b"".join(struct.pack("<hhBBBH", *p) for p in perms)
    tail += struct.pack("<H", 0)
    return proj + tail


class RegressionTests(unittest.TestCase):
    HEAD = "# engine=a commit=c policy=canon-fixed view=masked start=" + "0" * 64 + " seats=4\n"

    def test_terminal_ignores_native_and_elided(self):
        ta = parity.parse_trace(
            "a.tsv",
            self.HEAD
            + "S\t0\t0\t0000000000000010\n"
            + "D\t0\t0\t0\t1\t0000000000000000\t2\t00000000000000aa\t0\t3000100000000001\n"
            + "E\t0\t0\t5\t1\t2\t1\n",
        )
        tb = parity.parse_trace(
            "b.tsv",
            self.HEAD.replace("engine=a", "engine=b")
            + "S\t0\t0\t0000000000000010\n"
            + "D\t0\t0\t0\t1\t0000000000000000\t2\t00000000000000aa\t0\t3000100000000001\n"
            + "E\t0\t0\t5\t1\t9\t8\n",
        )
        self.assertEqual(parity.compare_game(ta["games"][0], tb["games"][0]),
                         {"status": "identical", "depth": 1.0})
        # When winner differs alongside native/elided, report only canonical field(s).
        tc = parity.parse_trace(
            "c.tsv",
            self.HEAD.replace("engine=a", "engine=c")
            + "S\t0\t0\t0000000000000010\n"
            + "D\t0\t0\t0\t1\t0000000000000000\t2\t00000000000000aa\t0\t3000100000000001\n"
            + "E\t0\t1\t5\t1\t9\t8\n",
        )
        res = parity.compare_game(ta["games"][0], tc["games"][0])
        self.assertEqual((res["status"], res["class"], res["field"]), ("diverged", "terminal", "winner"))

    def test_game_over_sync_ignores_object_lists_only(self):
        def proj(lost1, life1, exile, bf):
            head = struct.pack("<HBBB", 9, 8, 0, 0)
            seats = struct.pack("<H", 2)
            seats += struct.pack("<iBBHHBH", 20, 0, 0, 7, 40, 0, 0)
            seats += struct.pack("<iBBHHBH", life1, lost1, 0, 0, 0, 0, 0)
            zones = struct.pack("<H", 0) + struct.pack("<H", len(exile)) + b"".join(
                struct.pack("<H", x) for x in exile) + struct.pack("<H", 0)
            bfb = struct.pack("<H", len(bf)) + b"".join(
                struct.pack("<HBBHHHHH", r, 0, 0, 0, 0, 0, 0, 0xFFFF) for r in bf)
            return (head + seats + zones + bfb + struct.pack("<H", 0)).hex()

        def trace(name, p, h):
            return parity.parse_trace(name, self.HEAD.replace("engine=a", "engine=" + name)
                                      + f"S\t0\t0\t{h}\nP\t0\t0\t{p}\nE\t0\t0\t9\t0\t0\t0\n")
        # The game is over (seat 1 lost): one engine keeps a card the leaver
        # exiled in exile, the other returned it (CR 800.4a). Not a difference.
        ta = trace("a", proj(1, -2, [0x12], [0x10]), "0000000000000010")
        tb = trace("b", proj(1, -2, [], [0x10, 0x12]), "0000000000000011")
        self.assertEqual(parity.compare_game(ta["games"][0], tb["games"][0])["status"], "identical")
        # Life differs too: still a projection difference.
        tc = trace("c", proj(1, -3, [], [0x10, 0x12]), "0000000000000012")
        res = parity.compare_game(ta["games"][0], tc["games"][0])
        self.assertEqual(res["status"], "diverged")
        # No seat lost: object lists are compared.
        td = trace("d", proj(0, 5, [0x12], [0x10]), "0000000000000013")
        te = trace("e", proj(0, 5, [], [0x10, 0x12]), "0000000000000014")
        res = parity.compare_game(td["games"][0], te["games"][0])
        self.assertEqual(res["status"], "diverged")

    def test_all_engines_earliest_divergence_beats_late_x(self):
        d0 = "D\t0\t0\t0\t1\t0000000000000000\t2\t00000000000000aa\t0\t3000100000000001\n"
        d1 = "D\t0\t1\t0\t1\t0000000000000000\t2\t00000000000000aa\t0\t3000100000000001\n"
        ta = parity.parse_trace(
            "a.tsv",
            self.HEAD + "S\t0\t0\t0000000000000010\n" + d0 + "S\t0\t1\t0000000000000011\n" + d1 + "E\t0\t0\t5\t2\t2\t0\n",
        )
        tb = parity.parse_trace(
            "b.tsv",
            self.HEAD.replace("engine=a", "engine=b")
            + "S\t0\t0\t0000000000000010\n" + d0 + "S\t0\t1\t0000000000000011\n" + d1 + "X\t0\t99\tstall\tturns\n",
        )
        tc = parity.parse_trace(
            "c.tsv",
            self.HEAD.replace("engine=a", "engine=c")
            + "S\t0\t0\t0000000000000099\n" + d0 + "S\t0\t1\t0000000000000011\n" + d1 + "E\t0\t0\t5\t2\t2\t0\n",
        )
        doc = parity.compare({"a": ta, "b": tb, "c": tc})
        self.assertEqual(doc["all"]["games_compared"], 1)
        self.assertEqual(doc["all"]["games_excluded"], 0)
        self.assertEqual(doc["all"]["class_histogram"], {"start": 1})
        self.assertEqual(doc["all"]["first_divergences"]["start"][0]["k"], 0)

    def test_all_engines_early_x_beats_later_divergence(self):
        d0 = "D\t0\t0\t0\t1\t0000000000000000\t2\t00000000000000aa\t0\t3000100000000001\n"
        ta = parity.parse_trace(
            "a.tsv",
            self.HEAD + "S\t0\t0\t0000000000000010\n" + d0 + "S\t0\t1\t0000000000000011\nE\t0\t0\t5\t1\t1\t0\n",
        )
        tb = parity.parse_trace(
            "b.tsv",
            self.HEAD.replace("engine=a", "engine=b") + "X\t0\t0\tstall\tcap\n",
        )
        tc = parity.parse_trace(
            "c.tsv",
            self.HEAD.replace("engine=a", "engine=c")
            + "S\t0\t0\t0000000000000010\n" + d0 + "S\t0\t1\t0000000000000099\nE\t0\t0\t5\t1\t1\t0\n",
        )
        doc = parity.compare({"a": ta, "b": tb, "c": tc})
        self.assertEqual(doc["all"]["games_compared"], 0)
        self.assertEqual(doc["all"]["excluded_by_reason"], {"stall": 1})
        # Same-index tie: X at index 2 beats divergence at index 2.
        tb_tie = parity.parse_trace(
            "b.tsv",
            self.HEAD.replace("engine=a", "engine=b")
            + "S\t0\t0\t0000000000000010\n" + d0 + "X\t0\t1\tstall\tcap\n",
        )
        doc_tie = parity.compare({"a": ta, "b": tb_tie, "c": tc})
        self.assertEqual(doc_tie["all"]["games_compared"], 0)
        self.assertEqual(doc_tie["all"]["excluded_by_reason"], {"stall": 1})

    def test_repeated_k_preserves_per_stream_index_p_o_u(self):
        p0 = _pack_proj(life0=40)
        p1a = _pack_proj(life0=39)
        p1b = _pack_proj(life0=38)
        p2 = _pack_proj(life0=35)
        ta = parity.parse_trace(
            "a.tsv",
            self.HEAD
            + f"S\t0\t0\t0000000000000010\nP\t0\t0\t{p0.hex()}\n"
            + f"S\t0\t0\t0000000000000011\nP\t0\t0\t{p1a.hex()}\n"
            + f"S\t0\t0\t0000000000000012\nP\t0\t0\t{p2.hex()}\n"
            + "E\t0\t0\t1\t0\t0\t0\n",
        )
        tb = parity.parse_trace(
            "b.tsv",
            self.HEAD.replace("engine=a", "engine=b")
            + f"S\t0\t0\t0000000000000010\nP\t0\t0\t{p0.hex()}\n"
            + f"S\t0\t0\t0000000000000099\nP\t0\t0\t{p1b.hex()}\n"
            + f"S\t0\t0\t0000000000000012\nP\t0\t0\t{p2.hex()}\n"
            + "E\t0\t0\t1\t0\t0\t0\n",
        )
        res = parity.compare_game(ta["games"][0], tb["games"][0])
        self.assertEqual((res["class"], res["field"]), ("projection", "seat0.life"))
        self.assertEqual(ta["games"][0]["P_at"][0], p0)
        self.assertEqual(ta["games"][0]["P_at"][1], p1a)
        self.assertEqual(ta["games"][0]["P_at"][2], p2)

        # Repeated k for B/U and D/O must also preserve earlier payloads.
        u0a = _pack_view([(20, 0, 0, 0, 0, 0, 0, 0xFFFF)], [(2, 2, 1, 0, 0, 0)])
        u0b = _pack_view([(20, 0, 0, 0, 0, 0, 0, 0xFFFF)], [(3, 2, 1, 0, 0, 0)])
        u1 = _pack_view([(20, 0, 0, 0, 0, 0, 0, 0xFFFF)], [(5, 5, 1, 0, 0, 0)])
        tba = parity.parse_trace(
            "ba.tsv",
            self.HEAD
            + f"B\t0\t0\t0000000000000001\nU\t0\t0\t{u0a.hex()}\n"
            + "D\t0\t0\t0\t1\t0000000000000000\t2\t00000000000000aa\t0\t0000000000000030\n"
            + "O\t0\t0\t0000000000000030,0000000000000031\n"
            + f"B\t0\t0\t0000000000000002\nU\t0\t0\t{u1.hex()}\n"
            + "D\t0\t0\t0\t1\t0000000000000000\t2\t00000000000000aa\t0\t0000000000000030\n"
            + "O\t0\t0\t0000000000000040,0000000000000041\n"
            + "E\t0\t0\t1\t2\t2\t0\n",
        )
        tbb = parity.parse_trace(
            "bb.tsv",
            self.HEAD.replace("engine=a", "engine=b")
            + f"B\t0\t0\t0000000000000099\nU\t0\t0\t{u0b.hex()}\n"
            + "D\t0\t0\t0\t1\t0000000000000000\t2\t00000000000000aa\t0\t0000000000000030\n"
            + "O\t0\t0\t0000000000000030,0000000000000032\n"
            + f"B\t0\t0\t0000000000000002\nU\t0\t0\t{u1.hex()}\n"
            + "D\t0\t0\t0\t1\t0000000000000000\t2\t00000000000000aa\t0\t0000000000000030\n"
            + "O\t0\t0\t0000000000000040,0000000000000041\n"
            + "E\t0\t0\t1\t2\t2\t0\n",
        )
        self.assertEqual(tba["games"][0]["U_at"][0], u0a)
        self.assertEqual(tba["games"][0]["U_at"][2], u1)
        self.assertEqual(tba["games"][0]["O_at"][1], ["0000000000000030", "0000000000000031"])
        self.assertEqual(tba["games"][0]["O_at"][3], ["0000000000000040", "0000000000000041"])
        bres = parity.compare_game(tba["games"][0], tbb["games"][0])
        self.assertEqual((bres["class"], bres["field"]), ("botview", "perm.power"))

        # Repeated k with B/U/O/D ordering: policy repro at first D uses first O/U, not second.
        tpa = parity.parse_trace(
            "pa.tsv",
            self.HEAD
            + f"B\t0\t0\t0000000000000001\nU\t0\t0\t{u0a.hex()}\n"
            + "O\t0\t0\t0000000000000030,0000000000000031\n"
            + "D\t0\t0\t0\t1\t0000000000000000\t2\t00000000000000aa\t0\t0000000000000030\n"
            + f"B\t0\t0\t0000000000000002\nU\t0\t0\t{u1.hex()}\n"
            + "O\t0\t0\t0000000000000040,0000000000000041\n"
            + "D\t0\t0\t0\t1\t0000000000000000\t2\t00000000000000aa\t0\t0000000000000040\n"
            + "E\t0\t0\t1\t2\t2\t0\n",
        )
        tpb = parity.parse_trace(
            "pb.tsv",
            self.HEAD.replace("engine=a", "engine=b")
            + f"B\t0\t0\t0000000000000001\nU\t0\t0\t{u0a.hex()}\n"
            + "O\t0\t0\t0000000000000030,0000000000000031\n"
            + "D\t0\t0\t0\t1\t0000000000000000\t2\t00000000000000aa\t1\t0000000000000031\n"
            + f"B\t0\t0\t0000000000000002\nU\t0\t0\t{u1.hex()}\n"
            + "O\t0\t0\t0000000000000040,0000000000000041\n"
            + "D\t0\t0\t0\t1\t0000000000000000\t2\t00000000000000aa\t0\t0000000000000040\n"
            + "E\t0\t0\t1\t2\t2\t0\n",
        )
        pres = parity.compare_game(tpa["games"][0], tpb["games"][0])
        self.assertEqual(pres["class"], "policy")
        self.assertEqual(pres["detail"]["repro"]["options"], "0000000000000030,0000000000000031")
        self.assertEqual(pres["detail"]["repro"]["view_hex"], u0a.hex())

        # Hand-constructed game dicts without *_at maps still fall back to k-keyed O/P/U.
        manual_a = {"stream": [("S", 0, 0, "0" * 16), ("S", 0, 1, "0" * 15 + "1")], "O": {}, "P": {1: p1a}, "U": {}}
        manual_b = {"stream": [("S", 0, 0, "0" * 16), ("S", 0, 1, "0" * 15 + "2")], "O": {}, "P": {1: p1b}, "U": {}}
        mres = parity.compare_game(manual_a, manual_b)
        self.assertEqual((mres["class"], mres["field"]), ("projection", "seat0.life"))

    def test_mid_stream_truncation_is_terminal_missing_end(self):
        short = parity.parse_trace("a.tsv", self.HEAD + "S\t0\t0\t0000000000000010\n")
        long_d = parity.parse_trace(
            "b.tsv",
            self.HEAD.replace("engine=a", "engine=b")
            + "S\t0\t0\t0000000000000010\n"
            + "D\t0\t0\t0\t1\t0000000000000000\t2\t00000000000000aa\t0\t3000100000000001\n",
        )
        long_s = parity.parse_trace(
            "c.tsv",
            self.HEAD.replace("engine=a", "engine=c")
            + "S\t0\t0\t0000000000000010\n"
            + "S\t0\t1\t0000000000000011\n",
        )
        for longer in (long_d, long_s):
            res = parity.compare_game(short["games"][0], longer["games"][0])
            self.assertEqual((res["status"], res["class"], res["field"]),
                             ("diverged", "terminal", "missing-end"))

    def test_view_fields_equal_length_battlefield_different_refs_no_perm_subfields(self):
        va = _pack_view([(20, 0, 0, 0, 0, 0, 0, 0xFFFF)], [(2, 2, 1, 0, 0, 0)])
        vb = _pack_view([(21, 0, 0, 0, 0, 0, 0, 0xFFFF)], [(5, 4, 2, 1, 1, 3)])
        diff = parity.view_fields(va, vb)
        self.assertIn("battlefield", diff)
        self.assertIn("perm", diff)
        self.assertFalse(any(f.startswith("perm.") for f in diff), diff)
        # Equal-length battlefields with different refs but identical PermFacts do not emit perm or perm.*.
        vc = _pack_view([(21, 0, 0, 0, 0, 0, 0, 0xFFFF)], [(2, 2, 1, 0, 0, 0)])
        diff_same_perm = parity.view_fields(va, vc)
        self.assertEqual(diff_same_perm, ["battlefield"])


class OrderAndTailTests(unittest.TestCase):
    """#1314 item 28: U before B, an early E, and trailing projection bytes."""

    HEAD = "# engine=a commit=c policy=canon-fixed view=masked start=" + "0" * 64 + " seats=4\n"
    D0 = "D\t0\t0\t0\t1\t0000000000000000\t2\t00000000000000aa\t0\t3000100000000001\n"
    D1 = "D\t0\t1\t0\t1\t0000000000000000\t2\t00000000000000aa\t0\t3000100000000001\n"
    D2 = "D\t0\t2\t0\t1\t0000000000000000\t2\t00000000000000aa\t0\t3000100000000001\n"

    def _pair(self, body_a, body_b):
        ta = parity.parse_trace("a.tsv", self.HEAD + body_a)
        tb = parity.parse_trace("b.tsv", self.HEAD.replace("engine=a", "engine=b") + body_b)
        return ta["games"][0], tb["games"][0]

    def test_u_before_b_names_the_differing_field(self):
        ua = _pack_view([(20, 0, 0, 0, 0, 0, 0, 0xFFFF)], [(2, 2, 1, 0, 0, 0)])
        ub = _pack_view([(20, 0, 0, 0, 0, 0, 0, 0xFFFF)], [(3, 2, 1, 0, 0, 0)])
        body = "S\t0\t0\t0000000000000010\n" + self.D0 + "U\t0\t1\t{u}\nB\t0\t1\t{h}\n" + self.D1 \
            + "E\t0\t0\t1\t2\t2\t0\n"
        ga, gb = self._pair(body.format(u=ua.hex(), h="0000000000000001"),
                            body.format(u=ub.hex(), h="0000000000000002"))
        res = parity.compare_game(ga, gb)
        self.assertEqual((res["class"], res["field"], res["_idx"]), ("botview", "perm.power", 2))
        # U, B, D: both the B (index 2) and the D (index 3) carry the payload, as for B, U, D.
        self.assertEqual((ga["U_at"].get(2), ga["U_at"].get(3)), (ua, ua))

    def test_asker_difference_before_botview_is_a_sequence_seat(self):
        """#1658: a B written before a D that names a different asker is not a view defect."""
        da = self.D1
        db = self.D1.replace("D\t0\t1\t0\t1", "D\t0\t1\t1\t1")
        pre = "S\t0\t0\t0000000000000010\n" + self.D0
        ga, gb = self._pair(pre + "B\t0\t1\t0000000000000001\n" + da + "E\t0\t0\t1\t2\t2\t0\n",
                            pre + "B\t0\t1\t0000000000000002\n" + db + "E\t0\t0\t1\t2\t2\t0\n")
        res = parity.compare_game(ga, gb)
        self.assertEqual((res["class"], res["field"], res["k"]), ("sequence", "seat", 1))

    def test_early_end_beside_a_record_is_terminal(self):
        common = "S\t0\t0\t0000000000000010\n" + self.D0 + "S\t0\t1\t0000000000000011\n" + self.D1 \
            + "S\t0\t2\t0000000000000012\n"
        ended = common + "E\t0\t0\t5\t2\t2\t0\n"
        goes_on = common + self.D2 + "E\t0\t0\t5\t3\t3\t0\n"
        for a, b in ((ended, goes_on), (goes_on, ended)):
            res = parity.compare_game(*self._pair(a, b))
            self.assertEqual((res["_idx"], res["class"], res["field"]), (5, "terminal", "early-end"))
        # Any other record mismatch is still sequence/record.
        res = parity.compare_game(*self._pair(common + self.D2, common + "S\t0\t3\t0000000000000013\n"))
        self.assertEqual((res["class"], res["field"]), ("sequence", "record"))

    def test_trailing_projection_bytes(self):
        p = _pack_proj(bf=[(20, 0, 0, 0, 0, 0, 0, 0xFFFF)])
        self.assertEqual(parity.projection_fields(p, p), [])
        self.assertEqual(parity.projection_fields(p, p + b"\x00\x00"), ["trailing"])
        self.assertEqual(parity.projection_fields(p + b"\x00\x00", p), ["trailing"])
        self.assertEqual(parity.projection_fields(p, p[:-1]), ["bytes"])

    def test_trailing_bytes_beside_tapped_is_projection_not_payment(self):
        p = _pack_proj(bf=[(20, 0, 0, 0, 0, 0, 0, 0xFFFF)])
        tapped = _pack_proj(bf=[(20, 0, 1, 0, 0, 0, 0, 0xFFFF)])
        body = "S\t0\t0\t0000000000000010\n" + self.D0 + "S\t0\t1\t{h}\nP\t0\t1\t{p}\nE\t0\t0\t1\t1\t1\t0\n"
        a = body.format(h="0000000000000011", p=p.hex())
        only_tapped = parity.compare_game(*self._pair(a, body.format(h="0000000000000012", p=tapped.hex())))
        self.assertEqual((only_tapped["class"], only_tapped["field"]), ("payment", "battlefield.tapped"))
        res = parity.compare_game(*self._pair(a, body.format(h="0000000000000012", p=(tapped + b"\x00\x00").hex())))
        self.assertEqual((res["class"], res["field"]), ("projection", "battlefield.tapped,trailing"))


class GlueProjectionRows(unittest.TestCase):
    """#6039: partner B's glue writes a `P` row at each sync point and no `S`: a game whose two traces both carry
    `P` rows keeps its status, and the rows name the differing projection fields from both sides."""

    HEAD = OrderAndTailTests.HEAD
    D0 = OrderAndTailTests.D0
    D1 = OrderAndTailTests.D1
    TAIL = "E\t0\t0\t1\t2\t2\t0\n"

    def _pair(self, body_a, body_b):
        ta = parity.parse_trace("a.tsv", self.HEAD + body_a)
        tb = parity.parse_trace("b.tsv", self.HEAD.replace("engine=a", "engine=b") + body_b)
        return ta["games"][0], tb["games"][0]

    def _body(self, proj):
        row = f"P\t0\t1\t{proj.hex()}\n" if proj is not None else ""
        return self.D0 + row + self.D1 + self.TAIL

    def test_rows_without_s_keep_the_status_and_name_the_fields(self):
        mine = _pack_proj(bf=[(20, 0, 0, 0, 0, 0, 0, 0xFFFF)])
        theirs = _pack_proj(life0=38, bf=[(20, 0, 1, 3, 0, 0, 0, 0xFFFF)])
        bare = parity.compare_game(*self._pair(self._body(None), self._body(None)))
        both = parity.compare_game(*self._pair(self._body(mine), self._body(theirs)))
        self.assertEqual(both, bare)
        self.assertEqual(bare["status"], "identical")
        ga, gb = self._pair(self._body(mine), self._body(theirs))
        self.assertEqual(ga["P"][1], mine)
        self.assertEqual(gb["P"][1], theirs)
        self.assertEqual(parity.projection_fields(ga["P"][1], gb["P"][1]),
                         ["battlefield.damage", "battlefield.tapped", "seat0.life"])
        self.assertEqual(parity.projection_fields(ga["P"][1], ga["P"][1]), [])

    def test_rows_on_one_side_alone_change_nothing(self):
        mine = _pack_proj(bf=[(20, 0, 0, 0, 0, 0, 0, 0xFFFF)])
        res = parity.compare_game(*self._pair(self._body(mine), self._body(None)))
        self.assertEqual(res["status"], "identical")



class PoolRows(unittest.TestCase):
    """#6039: a `Y` row (each seat's pool) is side data: it keeps the status and names the seats whose pools differ."""

    HEAD = GlueProjectionRows.HEAD
    TAIL = GlueProjectionRows.TAIL

    def _game(self, d1, pools):
        row = f"Y\t0\t1\t{pools}\n" if pools is not None else ""
        body = GlueProjectionRows.D0 + row + d1 + self.TAIL
        return parity.parse_trace("a.tsv", self.HEAD + body)["games"][0]

    def test_pool_rows_keep_the_status_and_name_the_seats(self):
        ga = self._game(GlueProjectionRows.D1, "000000\t010000")
        gb = self._game(GlueProjectionRows.D1, "000000\t010000,r000100")
        self.assertEqual(ga["Y"][1], ("000000", "010000"))
        self.assertEqual(parity._pool_fields(ga, gb, 1), ["seat1.pool"])
        self.assertEqual(parity._pool_fields(ga, ga, 1), [])
        bare = self._game(GlueProjectionRows.D1, None)
        self.assertEqual(parity._pool_fields(ga, bare, 1), [])
        self.assertEqual(parity.compare_game(ga, gb), parity.compare_game(bare, bare))

    def test_diverged_game_carries_the_pool_fields(self):
        other = GlueProjectionRows.D1.replace("\t0\t3000100000000001", "\t1\t3000100000000001")
        ga = self._game(GlueProjectionRows.D1, "000000\t000000")
        gb = self._game(other, "000100\t000000")
        res = parity.compare_game(ga, gb)
        self.assertEqual((res["status"], res["class"]), ("diverged", "policy"))
        self.assertEqual(res["detail"]["pool"], ["seat0.pool"])
        same = parity.compare_game(ga, self._game(other, "000000\t000000"))
        self.assertNotIn("pool", same.get("detail", {}))

    def test_malformed_pool_row_is_refused(self):
        for bad in ("0000", "zz0000", ""):
            with self.assertRaises(parity.ParseError):
                self._game(GlueProjectionRows.D1, bad)


class ZoneRows(unittest.TestCase):
    """#6122: an `L` row (each seat's hand and library) is side data: it keeps the status and names the zones that differ."""

    HEAD = GlueProjectionRows.HEAD
    TAIL = GlueProjectionRows.TAIL

    def _game(self, d1, zones):
        row = f"L\t0\t1\t{zones}\n" if zones is not None else ""
        body = GlueProjectionRows.D0 + row + d1 + self.TAIL
        return parity.parse_trace("a.tsv", self.HEAD + body)["games"][0]

    def test_zone_rows_keep_the_status_and_name_the_zones(self):
        ga = self._game(GlueProjectionRows.D1, "1,2;a,b\t;")
        gb = self._game(GlueProjectionRows.D1, "1,3;b,a\t;")
        self.assertEqual(ga["L"][1], (("1,2", "a,b"), ("", "")))
        self.assertEqual(parity._hidden_fields(ga, gb, 1), ["seat0.hand", "seat0.library"])
        self.assertEqual(parity._hidden_fields(ga, ga, 1), [])
        bare = self._game(GlueProjectionRows.D1, None)
        self.assertEqual(parity._hidden_fields(ga, bare, 1), [])
        self.assertEqual(parity.compare_game(ga, gb), parity.compare_game(bare, bare))

    def test_diverged_game_carries_the_hidden_fields(self):
        other = GlueProjectionRows.D1.replace("\t0\t3000100000000001", "\t1\t3000100000000001")
        ga = self._game(GlueProjectionRows.D1, "1;a,b\t;")
        gb = self._game(other, "1;b,a\t;")
        res = parity.compare_game(ga, gb)
        self.assertEqual((res["status"], res["class"]), ("diverged", "policy"))
        self.assertEqual(res["detail"]["hidden"], ["seat0.library"])

    def test_malformed_zone_row_is_refused(self):
        for bad in ("1,2", "g;", "1,,2;", ""):
            with self.assertRaises(parity.ParseError):
                self._game(GlueProjectionRows.D1, bad)


class I16BoundExclusion(unittest.TestCase):
    """#3015: a game whose power or toughness sits at the i16 bound is excluded, not a difference."""

    HEAD = OrderAndTailTests.HEAD
    D0 = OrderAndTailTests.D0

    def _game(self, power, toughness, life):
        u = _pack_view([(20, 0, 0, 0, 0, 0, 0, 0xFFFF)], [(power, toughness, 1, 0, 0, 0)])
        text = (self.HEAD + f"B\t0\t0\t0000000000000001\nU\t0\t0\t{u.hex()}\n" + self.D0
                + "S\t0\t1\t" + f"{life:016x}\n" + "E\t0\t0\t1\t2\t2\t0\n")
        return parity.parse_trace("t.tsv", text)["games"][0]

    def test_bound_is_excluded_and_ordinary_difference_is_not(self):
        ok_a, ok_b = self._game(5, 5, 1), self._game(5, 5, 2)
        res = parity.compare_game(ok_a, ok_b)
        self.assertEqual(res["status"], "diverged")
        for power, toughness in ((32767, 5), (5, 32767), (-32768, 5)):
            res = parity.compare_game(self._game(power, toughness, 1), ok_b)
            self.assertEqual((res["status"], res["reason"]), ("excluded", "i16-bound"))
        res = parity.compare_game(self._game(32766, 5, 1), ok_b)
        self.assertEqual(res["status"], "diverged")

    def _life_game(self, life):
        p = _pack_proj(life0=life)
        text = (self.HEAD + self.D0 + f"S\t0\t1\t{life & 0xFFFFFFFF:016x}\nP\t0\t1\t{p.hex()}\n"
                + "E\t0\t0\t1\t1\t1\t0\n")
        return parity.parse_trace("t.tsv", text)["games"][0]

    def test_both_lives_past_the_bound_are_excluded(self):
        """Owner A31 a: gaussian stops near -32768, the follower goes on; same seat on both sides."""
        res = parity.compare_game(self._life_game(-32749), self._life_game(-524270))
        self.assertEqual((res["status"], res["reason"]), ("excluded", "i16-bound"))
        # Only one side past the bound, or both above it: an ordinary difference.
        for a, b in ((-32749, 3), (-5, -7)):
            res = parity.compare_game(self._life_game(a), self._life_game(b))
            self.assertEqual(res["status"], "diverged")


class FollowAndPayFixtures(unittest.TestCase):
    HEAD = "# engine=a commit=c policy=canon-fixed view=masked start=" + "0" * 64 + " seats=4\n"
    D0 = "D\t0\t0\t0\t1\t0000000000000000\t2\t00000000000000aa\t0\t3000100000000001\n"

    @classmethod
    def setUpClass(cls):
        cls.doc = parity.compare(load("follow"))

    def test_follow_is_a_first_difference_not_an_exclusion(self):
        row = first(self.doc, "gaussian", "gorge", "follow")
        self.assertEqual(row, {"game": 0, "k": 5, "class": "follow", "field": "follow",
                               "detail": "b:not-offered 0114"})
        pair = pair_row(self.doc, "gaussian", "gorge")
        self.assertEqual((pair["games_compared"], pair["games_excluded"]), (1, 0))
        self.assertNotIn("follow", pair["excluded_by_reason"])
        self.assertEqual((self.doc["all"]["games_compared"], self.doc["all"]["games_excluded"]), (1, 0))
        # The follower is side b only when the pair's left side is the leader.
        self.assertEqual(first(self.doc, "dirac", "third-party", "follow")["detail"],
                         "b:not-offered 0114")

    def test_follow_header_parses_and_is_optional(self):
        plain = parity.parse_trace("a.tsv", self.HEAD + "S\t0\t0\t0000000000000010\n")
        self.assertNotIn("pay", plain["header"])
        for role in ("lead", "follow"):
            head = self.HEAD.replace("seats=4", f"seats=4 pay={role}")
            trace = parity.parse_trace("a.tsv", head + "S\t0\t0\t0000000000000010\n")
            self.assertEqual(trace["header"]["pay"], role)
        with self.assertRaises(parity.ParseError):
            parity.parse_trace("a.tsv", self.HEAD.replace("seats=4", "seats=4 pay=neither")
                               + "S\t0\t0\t0000000000000010\n")

    def test_g_records_are_side_data_and_counted(self):
        body = "S\t0\t0\t0000000000000010\n" + self.D0 + "E\t0\t0\t5\t1\t1\t0\n"
        given = "G\t0\t1\t1\t16\t17\n"
        plain = parity.parse_trace("a.tsv", self.HEAD + body)["games"][0]
        with_g = parity.parse_trace("a.tsv", self.HEAD + body.replace(self.D0, self.D0 + given + given))["games"][0]
        self.assertEqual(with_g["G"], [("G", 0, 1, 1, 16, 17)] * 2)
        self.assertEqual(with_g["stream"], plain["stream"])
        self.assertNotIn("silent", parity.compare_game(plain, plain))
        res = parity.compare_game(with_g, plain)
        self.assertEqual((res["status"], res["silent"]), ("identical", [2, 0]))
        with self.assertRaises(parity.ParseError):
            parity.parse_trace("a.tsv", self.HEAD + body + "G\t0\t1\t1\t16\n")

    def test_plays_left_out_are_counted_once_a_turn(self):
        body = "S\t0\t0\t0000000000000010\n" + self.D0 + "E\t0\t0\t5\t1\t1\t0\n"
        row = "N\t0\t{}\t{}\t1\t3\t16\t0\t{}\t{}\n"
        left = "".join(row.format(*r) for r in ((1, 4, 0, 0), (2, 4, 0, 1), (3, 4, 1, 0), (4, 6, 0, 0)))
        trace = parity.parse_trace("a.tsv", self.HEAD + left + body)
        with_n, plain = trace["games"][0], parity.parse_trace("a.tsv", self.HEAD + body)["games"][0]
        self.assertEqual(with_n["N"][1], ("N", 0, 2, 4, 1, 3, 16, 0, 0, 1))
        self.assertEqual(with_n["stream"], plain["stream"])
        self.assertNotIn("left_out", parity.compare_game(plain, plain))
        res = parity.compare_game(plain, with_n)
        self.assertEqual((res["status"], res["left_out"]), ("identical", [[0, 0], [3, 1]]))
        stats = parity.engine_stats(trace)
        self.assertEqual((stats["left_out"], stats["left_out_payable"]), (3, 1))
        for bad in ("N\t0\t1\t4\t1\t3\t16\t0\t0\n", "N\t0\t1\t4\t1\t3\t16\t0\t0\t2\n"):
            with self.assertRaises(parity.ParseError):
                parity.parse_trace("a.tsv", self.HEAD + body + bad)

    def test_a_play_taken_back_is_side_data(self):
        body = "S\t0\t0\t0000000000000010\n" + self.D0 + "E\t0\t0\t5\t1\t1\t0\n"
        row = "T\t0\t0\t1\t48\t16\t{}\tChooseModes=Modes([1]) PayCosts=Cancel\n"
        plain = parity.parse_trace("a.tsv", self.HEAD + body)["games"][0]
        for by in ("glue", "engine"):
            game = parity.parse_trace("a.tsv", self.HEAD + body + row.format(by))["games"][0]
            self.assertEqual(game["T"], [("T", 0, 0, 1, 48, 16, by, "ChooseModes=Modes([1]) PayCosts=Cancel")])
            self.assertEqual(game["stream"], plain["stream"])
            self.assertEqual(parity.compare_game(plain, game)["status"], "identical")
        with self.assertRaises(parity.ParseError):
            parity.parse_trace("a.tsv", self.HEAD + body + row.format("nobody"))

    def test_a_fault_worked_round_is_side_data_and_counted(self):
        body = "S\t0\t0\t0000000000000010\n" + self.D0 + "E\t0\t0\t5\t1\t1\t0\n"
        trace = parity.parse_trace("a.tsv", self.HEAD + body + "J\t0\t3\t6129\t1\t160\n" * 2)
        game, plain = trace["games"][0], parity.parse_trace("a.tsv", self.HEAD + body)["games"][0]
        self.assertEqual(game["J"], [("J", 0, 3, 6129, 1, 160)] * 2)
        skipped = parity.parse_trace("a.tsv", self.HEAD + body + "Z\t0\t3\t1\t160\ttop-take\n")
        self.assertEqual(skipped["games"][0]["Z"], [("Z", 0, 3, 1, 160, "top-take")])
        self.assertEqual(game["stream"], plain["stream"])
        self.assertNotIn("worked_round", parity.compare_game(plain, plain))
        res = parity.compare_game(plain, game)
        self.assertEqual((res["status"], res["worked_round"]), ("identical", {"6129": 2}))
        self.assertEqual(parity.engine_stats(trace)["worked_round_games"], {"6129": 1})
        for bad in ("J\t0\t3\t0\t1\t160\n", "J\t0\t3\t6129\t1\n"):
            with self.assertRaises(parity.ParseError):
                parity.parse_trace("a.tsv", self.HEAD + body + bad)

    def test_left_out_payable_at_the_divergence_is_its_own_count(self):
        body = "S\t0\t0\t0000000000000010\n" + self.D0 + "E\t0\t0\t5\t1\t1\t0\n"
        row = "N\t0\t{}\t4\t1\t3\t16\t0\t0\t{}\n"
        a = parity.parse_trace("a.tsv", self.HEAD + body)["games"][0]
        b = parity.parse_trace("a.tsv", self.HEAD + row.format(0, 1) + row.format(5, 1) + body)["games"][0]
        res = {"status": "diverged", "class": "options", "k": 0, "field": "x", "depth": 0.0}
        self.assertNotIn("left_out_at_k", parity._compare_left(dict(res), a, a))
        got = parity._compare_left(dict(res), a, b)
        self.assertEqual(got["left_out_at_k"], [[0, 0], [1, 1]])
        tally = parity.Tally()
        tally.add(0, got)
        self.assertEqual(tally.out()["left_out_payable_at_divergence"], 1)

    def test_r_records_are_side_data(self):
        r = "R\t0\t1\t1\t3\t2,0,1\n"
        body = "S\t0\t0\t0000000000000010\n" + self.D0 + "E\t0\t0\t5\t1\t1\t0\n"
        with_r = parity.parse_trace("a.tsv", self.HEAD + body.replace(self.D0, self.D0 + r + r))
        plain = parity.parse_trace("a.tsv", self.HEAD + body)
        game = with_r["games"][0]
        self.assertEqual(game["R"], [("R", 0, 1, 1, (2, 0, 1))] * 2)
        self.assertEqual(game["stream"], plain["games"][0]["stream"])
        empty = parity.parse_trace("a.tsv", self.HEAD + body + "R\t0\t2\t0\t0\t\n")
        self.assertEqual(empty["games"][0]["R"], [("R", 0, 2, 0, ())])
        refs = parity.parse_trace("a.tsv", self.HEAD + body + "R\t0\t2\t1\t3\t2,0,1\t30,31,29\n")
        self.assertEqual(refs["games"][0]["R"], [("R", 0, 2, 1, (2, 0, 1), (30, 31, 29))])
        bottom = parity.parse_trace("a.tsv", self.HEAD + body + "R\t0\t2\t1\t3\t2,0,1\t30,31,29\tb\n")
        self.assertEqual(bottom["games"][0]["R"], [("R", 0, 2, 1, (2, 0, 1), (30, 31, 29), "b")])
        discard = parity.parse_trace("a.tsv", self.HEAD + body + "R\t0\t2\t1\t2\t0,1\t31,29\tc\n")["games"][0]
        self.assertEqual(discard["R"], [("R", 0, 2, 1, (0, 1), (31, 29), "c")])
        self.assertEqual(parity.compare_game(discard, plain["games"][0])["status"], "identical")
        flip = parity.parse_trace(
            "a.tsv", self.HEAD + body + "R\t0\t2\t1\t1\t0\tf\nR\t0\t2\t0\t2\t1,0\tf\n",
        )["games"][0]
        self.assertEqual(flip["R"], [("R", 0, 2, 1, (0,), "f"), ("R", 0, 2, 0, (1, 0), "f")])
        self.assertEqual(parity.compare_game(flip, plain["games"][0])["status"], "identical")
        for bad in ("R\t0\t2\t1\t2\t0,1\t31\tc", "R\t0\t1\t1\t3\t2,0,1\t30,31", "R\t0\t1\t1\t3\t2,0,1\t30,31,30",
                    "R\t0\t1\t1\t3\t2,0,1\t30,31,29\tx",
                    "R\t0\t2\t1\t1\t2\tf", "R\t0\t2\t1\t0\t\tf", "R\t0\t2\t1\t2\t0\tf", "R\t0\t2\t1\t1\t0\tx",
                    "R\t0\t1\t1\t3\t2,0,0", "R\t0\t1\t1\t2\t0,1,2", "R\t0\t1\t1\t1\t1",
                    "R\t0\t1\t1\t3"):
            with self.assertRaises(parity.ParseError):
                parity.parse_trace("a.tsv", self.HEAD + body + bad + "\n")

    def test_m_records_are_side_data(self):
        m = ("M\t0\t1\t0\t3000000000140001\t0\t0114/010000,~life:2\t01/000100"
             "\t000000,r000100\n")
        body = "S\t0\t0\t0000000000000010\n" + self.D0 + "E\t0\t0\t5\t1\t1\t0\n"
        with_m = parity.parse_trace("a.tsv", self.HEAD + body.replace(self.D0, self.D0 + m))
        plain = parity.parse_trace("a.tsv", self.HEAD + body)
        game = with_m["games"][0]
        self.assertEqual(game["M"], {(1, 0): ("M", 0, 1, 0, "3000000000140001", 0,
                                              "0114/010000,~life:2", "01/000100",
                                              "000000,r000100", "")})
        # Not part of the pair stream, so the digest lines and the class are unchanged.
        self.assertEqual([r[0] for r in game["stream"]], ["S", "D", "E"])
        self.assertEqual([r for r in game["stream"] if r[0] in ("D", "S", "E")],
                         plain["games"][0]["stream"])
        self.assertEqual(parity.compare_game(game, plain["games"][0]),
                         {"status": "identical", "depth": 1.0})

    def test_the_first_payment_from_other_sources_is_named(self):
        def game(*pays):
            rows = "".join(f"M\t0\t{k}\t0\t{p:016x}\t{n}\t{s}\t{c}\t000000\n" for k, p, n, s, c in pays)
            return parity.parse_trace("a.tsv", self.HEAD + self.D0 + rows + "E\t0\t0\t5\t1\t1\t0\n")["games"][0]
        first = (1, 5, 0, "0011/010000,0012/010000", "01/010000")
        ours = game(first, (3, 0, 0, "0013/010000", "01/000000"), (4, 6, 0, "0014/000001,0015/000001", "02/000000"))
        # The same sources in another order, a payment of one side only, then one source fewer.
        theirs = game((1, 5, 0, "0012/000010,0011/010000", "01/010000"), (4, 6, 0, "0014/000001", "01/000000"))
        res = parity.compare_game(ours, theirs)
        self.assertEqual((res["status"], res["payment_at"]), ("identical", {
            "k": 4, "seat": 0, "purpose": "0000000000000006", "steps": ["0014/000001,0015/000001", "0014/000001"],
            "cost": ["02/000000", "01/000000"]}))
        self.assertNotIn("payment_at", parity.compare_game(ours, ours))
        self.assertNotIn("payment_at", parity.compare_game(ours, game()))
        unknown = game((1, 5, 0, "~unknown,0011/010000", "00/000000"))
        self.assertNotIn("payment_at", parity.compare_game(ours, unknown), "a record that says it is not whole")

    def test_the_offer_trailer_is_optional_and_additive(self):
        # XPAY5: a leader writes the sources its window offered as a tenth
        # field. An 8-field record (every trace before the field existed) and a
        # 9-field one both parse, and neither becomes pair-stream data.
        head = "M\t0\t1\t0\t3000000000140001\t0\t0114/010000\t01/000100\t000000"
        plain = parity.parse_trace("a.tsv", self.HEAD + head + "\n")
        self.assertEqual(plain["games"][0]["M"][(1, 0)][9], "", "no trailer, no set")
        for value, want in (("-", "-"), ("0114:U,0119:R", "0114:U,0119:R")):
            trace = parity.parse_trace("a.tsv", self.HEAD + head + f"\toffer={value}\n")
            self.assertEqual(trace["games"][0]["M"][(1, 0)][9], want)
            self.assertEqual([r[0] for r in trace["games"][0]["stream"]], [])
        for bad in ("offer=0114:u", "offer=0114:X", "offer=114:U", "offer=0114:U,",
                    "offer=", "extra=0114:U"):
            with self.assertRaises(parity.ParseError) as cm:
                parity.parse_trace("t.tsv", self.HEAD + head + f"\t{bad}\n")
            self.assertIn("t.tsv:2:", str(cm.exception))

    def test_an_unnamed_part_parses_as_unknown(self):
        m = ("M\t0\t1\t0\t3000000000140001\t0\t0114/010000,~unknown\t01/000100"
             "\t000000\n")
        body = "S\t0\t0\t0000000000000010\n" + m + self.D0 + "E\t0\t0\t5\t1\t1\t0\n"
        trace = parity.parse_trace("a.tsv", self.HEAD + body)
        self.assertEqual(trace["games"][0]["M"][(1, 0)][6], "0114/010000,~unknown")

    def test_malformed_m_names_the_line(self):
        for bad in ("M\t0\t1\t0\t3000000000140001\t0\t-\t00/000000",
                    "M\t0\t1\t0\t3000000000140001\t0\t~unknown:0\t00/000000\t000000",
                    "M\t0\t1\t0\t3000000000140001\t0\t0114/01000\t00/000000\t000000"):
            with self.assertRaises(parity.ParseError) as cm:
                parity.parse_trace("t.tsv", self.HEAD + bad + "\n")
            self.assertIn("t.tsv:2:", str(cm.exception))

    def test_payment_after_follow_is_suffixed(self):
        p = _pack_proj(bf=[(20, 0, 0, 0, 0, 0, 0, 0xFFFF)])
        tapped = _pack_proj(bf=[(20, 0, 1, 0, 0, 0, 0, 0xFFFF)])
        body = "S\t0\t0\t0000000000000010\n" + self.D0 + "S\t0\t1\t{h}\nP\t0\t1\t{p}\n" \
            + "E\t0\t0\t1\t1\t1\t0\n"
        lead = self.HEAD.replace("seats=4", "seats=4 pay=lead")
        follow = self.HEAD.replace("seats=4", "seats=4 pay=follow")
        ta = parity.parse_trace("a.tsv", follow + body.format(h="0000000000000011", p=p.hex()))
        tb = parity.parse_trace("b.tsv", lead + body.format(h="0000000000000012", p=tapped.hex()))
        doc = parity.compare({"a": ta, "b": tb})
        self.assertEqual(pair_row(doc, "a", "b")["class_histogram"], {"payment": 1})
        self.assertEqual(first(doc, "a", "b", "payment")["field"],
                         "battlefield.tapped after-follow")
        # Without a follower in the pair the field is unchanged.
        lead_b = parity.parse_trace("b.tsv", lead + body.format(h="0000000000000012", p=tapped.hex()))
        lead_a = parity.parse_trace("a.txt", lead + body.format(h="0000000000000011", p=p.hex()))
        doc_lead = parity.compare({"a": lead_a, "b": lead_b})
        self.assertEqual(first(doc_lead, "a", "b", "payment")["field"], "battlefield.tapped")


# The gate's parity step names this file and test_parity_run.py only; the parity directory's other
# test files ride along here, so a new one needs a line below and never a gate change.
SIBLINGS = ("test_card_costs", "test_chars", "test_classes", "test_game_labels", "test_lockstep", "test_summary")


def load_tests(loader, tests, pattern):
    if HERE not in sys.path:
        sys.path.insert(0, HERE)
    for name in SIBLINGS:
        tests.addTests(loader.loadTestsFromModule(importlib.import_module(name)))
    return tests


if __name__ == "__main__":
    unittest.main()
