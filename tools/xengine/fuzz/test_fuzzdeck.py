"""Tests for tools/xengine/fuzz/fuzzdeck.py.

    python3 -I tools/xengine/fuzz/test_fuzzdeck.py
"""
import ast, contextlib, hashlib, io, json, os, subprocess, sys, tempfile, tomllib, unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import fuzzdeck  # noqa: E402


class TestFuzzDeck(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tsv_text, cls.cards, cls.pool_hash, cls.facts_hash = fuzzdeck.synthetic_pool()

    def test_weights_deal_toward_the_unplayed_and_are_part_of_the_hash(self):
        with tempfile.TemporaryDirectory() as d:
            p = Path(d)
            (p / "facts.tsv").write_text(self.tsv_text, encoding="utf-8")
            spells = sorted(o for o, c in self.cards.items() if not fuzzdeck.is_land(c))
            (p / "w.tsv").write_text("".join(f"{o}\t{40 if i % 2 else 1}\n" for i, o in enumerate(spells)), encoding="utf-8")
            (p / "bad.tsv").write_text(f"{spells[0]}\t0\n", encoding="utf-8")
            plain = fuzzdeck.load_facts_and_pool(p / "facts.tsv")
            heavy = fuzzdeck.load_facts_and_pool(p / "facts.tsv", weights_path=p / "w.tsv")
            self.assertEqual(plain[1:], (self.pool_hash, self.facts_hash))
            self.assertNotEqual(heavy[2], plain[2])
            self.assertEqual(heavy[0][spells[1]]["weight"], 40)
            share = lambda cards, ph, fh: sum(n for i in range(12) for o, n in fuzzdeck.generate_deck(
                cards, ph, fh, profile="mixed", run_seed=3, index=i)["entries"] if o in spells[1::2])
            self.assertGreater(share(*heavy), share(*plain))
            with self.assertRaises(ValueError):
                fuzzdeck.load_weights(p / "bad.tsv")

    def _assert_deck_valid(self, deck, deck_size):
        errs = fuzzdeck.check_deck_legality(
            deck["entries"], self.cards, deck["colours"], deck_size, deck["creature_floor"], deck["curve_targets"])
        self.assertEqual(errs, [], f"legality errors: {errs}")
        self.assertEqual(sum(n for _, n in deck["entries"]), deck_size)
        for oid, n in deck["entries"]:
            card = self.cards[oid]
            if not fuzzdeck.is_basic_land(card):
                self.assertLessEqual(n, 4)
                if fuzzdeck.is_legendary(card):
                    self.assertLessEqual(n, 2)
            self.assertEqual(card["identity"] & ~deck["colours"], 0)
            if fuzzdeck.is_land(card) and card["produced"]:
                self.assertEqual(card["produced"] & ~deck["colours"], 0)
        self.assertGreaterEqual(sum(n for o, n in deck["entries"] if fuzzdeck.is_creature(self.cards[o])), deck["creature_floor"])
        for b in fuzzdeck.BUCKETS:
            self.assertLessEqual(abs(deck["curve"][b] - deck["curve_targets"][b]), 2)

    def test_deck_sizes_60_and_40_and_invalid_refused(self):
        for size in (60, 40):
            c_uses, u_uses = {}, {}
            for idx in range(8):
                deck = fuzzdeck.generate_deck(self.cards, self.pool_hash, self.facts_hash,
                                              profile="mixed", run_seed=1, index=idx, deck_size=size,
                                              colour_uses=c_uses, card_uses=u_uses)
                self._assert_deck_valid(deck, size)
                fuzzdeck.record_deck_usage(deck, c_uses, u_uses)
        for bad in (0, 39, 41, 59, 61, 100):
            with self.assertRaises(ValueError):
                fuzzdeck.generate_deck(self.cards, self.pool_hash, self.facts_hash, deck_size=bad)

    def test_archetype_profiles_legend_cap_and_diversity(self):
        for arch in fuzzdeck.ARCHETYPES:
            deck = fuzzdeck.generate_deck(self.cards, self.pool_hash, self.facts_hash, profile=arch, run_seed=7, index=0)
            self.assertEqual(deck["archetype"], arch)
            self._assert_deck_valid(deck, 60)
        c_uses, u_uses, seen_colours, saw_legend = {}, {}, set(), False
        for idx in range(16):
            deck = fuzzdeck.generate_deck(self.cards, self.pool_hash, self.facts_hash,
                                          profile="mixed", run_seed=3, index=idx, colour_uses=c_uses, card_uses=u_uses)
            self._assert_deck_valid(deck, 60)
            seen_colours.add(deck["colours"])
            saw_legend |= any(fuzzdeck.is_legendary(self.cards[o]) for o, _ in deck["entries"])
            fuzzdeck.record_deck_usage(deck, c_uses, u_uses)
        self.assertTrue(saw_legend)
        self.assertGreaterEqual(len(seen_colours), 4)

    def test_legality_pass_catches_violations(self):
        deck = fuzzdeck.generate_deck(self.cards, self.pool_hash, self.facts_hash, profile="midrange", run_seed=5, index=0)
        self.assertTrue(any("size" in e for e in fuzzdeck.check_deck_legality(deck["entries"], self.cards, deck["colours"], 40, 0)))
        entries = list(deck["entries"])
        nb_i = next(i for i, (o, _) in enumerate(entries) if not fuzzdeck.is_basic_land(self.cards[o]))
        oid, cnt = entries[nb_i]
        entries[nb_i] = (oid, 5)
        self.assertTrue(any("copy" in e for e in fuzzdeck.check_deck_legality(entries, self.cards, deck["colours"], 60 + 5 - cnt, 0)))
        off = next(o for o, c in self.cards.items() if not fuzzdeck.is_land(c) and (c["identity"] & ~deck["colours"]) != 0)
        bad = [(off, 1)] + deck["entries"][:-1]
        self.assertTrue(any("identity" in e for e in fuzzdeck.check_deck_legality(bad, self.cards, deck["colours"], sum(n for _, n in bad), 0)))
        self.assertTrue(any("creature" in e for e in fuzzdeck.check_deck_legality(deck["entries"], self.cards, deck["colours"], 60, 60)))

    def test_byte_identical_in_process_and_across_hashseed(self):
        d1, d2 = fuzzdeck.self_check_digests(), fuzzdeck.self_check_digests()
        self.assertEqual(d1, d2)
        for hseed in ("1", "424242", "987654321"):
            env = {**{k: v for k, v in os.environ.items() if k != "PYTHONHASHSEED"}, "PYTHONHASHSEED": hseed}
            proc = subprocess.run([sys.executable, "-I", str(HERE / "fuzzdeck.py"), "self-check", "--no-subprocess", "--dump-digests"],
                                  env=env, capture_output=True, text=True, check=True)
            self.assertEqual(json.loads(proc.stdout), d1)

    def test_self_check_cli_and_golden_pin(self):
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            self.assertEqual(fuzzdeck.main(["self-check"]), 0)
        self.assertIn("fuzzdeck self-check: OK", buf.getvalue())
        self.assertEqual(fuzzdeck.GOLDEN_VERSION, fuzzdeck.FUZZ_VERSION)

    def test_corpus_skeleton_output_60_and_40(self):
        with tempfile.TemporaryDirectory() as tmp:
            facts_path = Path(tmp) / "facts.tsv"
            facts_path.write_text(self.tsv_text, encoding="utf-8")
            for size in (60, 40):
                out_dir = Path(tmp) / f"corp-{size}"
                with contextlib.redirect_stdout(io.StringIO()):
                    rc = fuzzdeck.main(["corpus", "--facts", str(facts_path), "--out", str(out_dir),
                                        "--pairs", "3", "--seed", "2", "--profile", "mixed", "--deck-size", str(size)])
                self.assertEqual(rc, 0)
                doc = tomllib.loads((out_dir / "corpus.toml").read_text(encoding="utf-8"))
                self.assertEqual((doc["deck_size"], doc["fuzz_version"], doc["pool_hash"], doc["facts_hash"], len(doc["pair"])),
                                 (size, fuzzdeck.FUZZ_VERSION, self.pool_hash, self.facts_hash, 3))
                meta = json.loads((out_dir / "CORPUS.json").read_text(encoding="utf-8"))
                self.assertEqual(meta["deck_size"], size)
                blob = (out_dir / "corpus.toml").read_text(encoding="utf-8") + json.dumps(meta)
                for c in self.cards.values():
                    self.assertNotIn(c["name"], blob)
                for p in doc["pair"]:
                    for fname, want_sha in p["decks"].items():
                        txt_p = out_dir / "decks" / p["id"] / fname
                        ids_p = txt_p.with_name(f"{txt_p.stem}.ids.tsv")
                        raw = txt_p.read_bytes()
                        self.assertEqual(hashlib.sha256(raw).hexdigest(), want_sha)
                        tl, il = raw.decode("utf-8").splitlines(), ids_p.read_text(encoding="utf-8").splitlines()
                        self.assertEqual(len(tl), len(il))
                        total = 0
                        for tline, iline in zip(tl, il):
                            tc, tn = tline.split(" ", 1)
                            ic, ioid, isec = iline.split("\t")
                            self.assertEqual((tc, isec, self.cards[ioid]["name"]), (ic, "main", tn))
                            total += int(tc)
                        self.assertEqual(total, size)
            with contextlib.redirect_stderr(io.StringIO()):
                self.assertNotEqual(fuzzdeck.main(["corpus", "--facts", str(facts_path), "--out", str(Path(tmp) / "bad"), "--deck-size", "50"]), 0)

    def test_pool_filter_and_no_floats_in_module(self):
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp)
            (p / "facts.tsv").write_text(self.tsv_text, encoding="utf-8")
            wu = (1 << 0) | (1 << 1)
            keep = sorted(o for o, c in self.cards.items()
                          if (c["identity"] & ~wu) == 0 and (not fuzzdeck.is_land(c) or (c["produced"] & ~wu) == 0))
            (p / "pool").mkdir()
            (p / "pool" / "ids.txt").write_text("\n".join(keep) + "\n", encoding="utf-8")
            cards, ph, fh = fuzzdeck.load_facts_and_pool(p / "facts.tsv", p / "pool")
            self.assertEqual(set(cards), set(keep))
            deck = fuzzdeck.generate_deck(cards, ph, fh, profile="mixed", run_seed=4, index=0, deck_size=60)
            self.assertEqual(deck["colours"] & ~wu, 0)
        for node in ast.walk(ast.parse((HERE / "fuzzdeck.py").read_text(encoding="utf-8"))):
            if isinstance(node, ast.Constant):
                self.assertNotIsInstance(node.value, float, f"float literal at line {node.lineno}")
            elif isinstance(node, ast.Name):
                self.assertNotEqual(node.id, "float", f"float name at line {node.lineno}")


if __name__ == "__main__":
    unittest.main()
