"""Tests for tools/xengine/parity/parity.py over the hand-written traces in fixtures/.

    python3 -I -m unittest tools/xengine/parity/test_parity.py

fixtures/main: game 0 identical on all four engines; game 1 policy, sequence and options;
game 2 start and payment, with the third-party engine missing the game.
fixtures/extra: projection, terminal, and the excluded classes chance, stall, unencodable and
a refused deck.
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
        for sub in ("main", "extra"):
            doc = parity.compare(load(sub))
            for row in list(doc["pairs"].values()) + [doc["all"]]:
                seen.update(row["class_histogram"])
                skipped.update(row["excluded_by_reason"])
        self.assertEqual(seen, set(parity.CLASSES))
        self.assertEqual(skipped, {"chance", "stall", "unencodable", "refused", "missing"})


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
