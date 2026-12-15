"""Tests for the fuzz corpus's seeds, hand screen, judge loop and summary.

    python3 -I tools/xengine/fuzz/test_corpus.py
"""
import contextlib, io, json, sys, tempfile, tomllib, unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import fuzzdeck  # noqa: E402
import summary  # noqa: E402


class TestCorpus(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tsv, cls.cards, cls.ph, cls.fh = fuzzdeck.synthetic_pool()

    def write(self, out, size=60, **kw):
        return fuzzdeck.write_corpus(self.cards, self.ph, self.fh, out, pairs=3, run_seed=2, deck_size=size, games_per_pair=4, **kw)

    def test_toml_keys_and_deck_size_60_and_40(self):
        for size in (60, 40):
            with tempfile.TemporaryDirectory() as d:
                self.write(d, size)
                doc = tomllib.loads((Path(d) / "corpus.toml").read_text(encoding="utf-8"))
                for k in ("name", "family", "pool_hash", "fuzz_version", "profile", "seed", "deck_size"):
                    self.assertIn(k, doc)
                self.assertEqual((doc["deck_size"], doc["family"]), (size, "fuzz-sister"))
                self.assertEqual([p["seeds"] for p in doc["pair"]], [[1, 2, 3, 4], [5, 6, 7, 8], [9, 10, 11, 12]])

    def test_screened_seeds_pass_the_hand_check(self):
        with tempfile.TemporaryDirectory() as d:
            self.write(d, screen_hands=True)
            doc = tomllib.loads((Path(d) / "corpus.toml").read_text(encoding="utf-8"))
            for p in doc["pair"]:
                self.assertEqual(len(p["seeds"]), 4)
                self.assertEqual(p["seeds"], sorted(set(p["seeds"])))

    def test_judge_loop_stops_after_six_rounds(self):
        calls = []
        def write(rounds):
            calls.append(dict(rounds))
            return {"decks": [{"pair": "p0"}]}
        with self.assertRaises(ValueError):
            fuzzdeck.judge_loop(write, [lambda d: {"p0"}], "x")
        self.assertEqual(len(calls), 6)
        self.assertEqual(calls[-1], {"p0": 5})

    def test_judge_loop_regenerates_only_refused_pairs_and_ends_when_clean(self):
        seen = []
        def judge(d):
            seen.append(1)
            return {"p0"} if len(seen) < 3 else set()
        calls = []
        meta = fuzzdeck.judge_loop(lambda r: calls.append(dict(r)) or {"decks": [{"pair": "p0"}]}, [judge], "x")
        self.assertEqual(calls, [{}, {"p0": 1}, {"p0": 2}])
        self.assertEqual(meta, {"decks": [{"pair": "p0"}]})

    def test_round_changes_the_decks_of_that_pair_only(self):
        with tempfile.TemporaryDirectory() as a, tempfile.TemporaryDirectory() as b:
            ma, mb = self.write(a), self.write(b, rounds={"p00": 1})
            sha = lambda m, p: [d["txt_sha256"] for d in m["decks"] if d["pair"] == p]
            self.assertNotEqual(sha(ma, "p00"), sha(mb, "p00"))
            self.assertEqual(mb["judge_rounds"], {"p00": 1})

    def test_summary_sums_policies(self):
        doc = lambda pol, ident: {"policy": pol, "games": 10, "all": {"games_compared": 9, "identical": ident,
                                  "excluded_by_reason": {"x": 1}, "class_histogram": {"c": 9 - ident}}}
        s = summary.summarize([doc("canon-fixed", 7), doc("canon-random", 5)])
        self.assertEqual((s["games"], s["identical"], s["excluded_by_reason"], s["class_histogram"]), (20, 12, {"x": 2}, {"c": 6}))
        self.assertIn("20 games, 12 identical (60.0%)", summary.headline(s))


if __name__ == "__main__":
    unittest.main()
