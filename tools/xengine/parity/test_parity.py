"""Tests for tools/xengine/parity/parity.py over the hand-written traces in fixtures/.

    python3 -I -m unittest tools/xengine/parity/test_parity.py

fixtures/main: game 0 identical on all four engines; game 1 policy, sequence and options;
game 2 start and payment, with the third-party engine missing the game.
fixtures/extra: projection, terminal, and the excluded classes chance, stall, unencodable and
a refused deck.
fixtures/botview: game 0 identical everywhere; game 1 botview (perm.power); game 2 policy
with detail.repro; game 3 options.
"""
import importlib.util
import json
import os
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
        for sub in ("main", "extra", "botview"):
            doc = parity.compare(load(sub))
            for row in list(doc["pairs"].values()) + [doc["all"]]:
                seen.update(row["class_histogram"])
                skipped.update(row["excluded_by_reason"])
        self.assertEqual(seen, set(parity.CLASSES))
        self.assertEqual(skipped, {"chance", "stall", "unencodable", "refused", "missing"})


V11 = (
    "0600060100040028000000000005005a00000400000000000000000028000000000005005a000004000000000000000000"
    "28000000000005005a00000400000000000000000028000000000005005a00000400000000000000000000000000000003"
    "00140000000000000000000000ffff960001010000000000000000ffff970001010000000000000000ffff000001000000"
    "000000030003000300020000ffff0500050002000100000200020002000100000000"
)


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


if __name__ == "__main__":
    unittest.main()
