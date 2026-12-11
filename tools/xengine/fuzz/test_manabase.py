"""Tests for tools/xengine/fuzz/manabase.py and F4 hooks in fuzzdeck.py.

    python3 -I tools/xengine/fuzz/test_manabase.py
"""
import ast, contextlib, io, json, sys, tempfile, tomllib, unittest
from fractions import Fraction
from pathlib import Path

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import fuzzdeck  # noqa: E402
import manabase  # noqa: E402


def _card(oid, name, mv=2, pips=(0, 0, 0, 0, 0), col=0, cid=0, prod=0,
          ty=fuzzdeck.TYPE_CREATURE, sup=0, hybrid=0, phyrexian=0, pw=2, tg=2):
    return {"oracle_id": oid, "name": name, "faces": 1, "layout": "normal", "mana_value": mv, "pips": pips,
            "pip_c": 0, "generic": max(0, mv - sum(pips) - hybrid - phyrexian), "snow": 0, "hybrid": hybrid,
            "phyrexian": phyrexian, "x": 0, "no_cost": ty == fuzzdeck.TYPE_LAND, "colours": col, "identity": cid,
            "produced": prod, "types": ty, "supertypes": sup, "power": pw, "toughness": tg, "keywords": 0,
            "timing": "sorcery", "legality": 5, "copy_limit": "row"}


def _basics():
    return {f"basic-{c}": _card(f"basic-{c}", f"Basic {c}", mv=0, prod=1 << i, ty=fuzzdeck.TYPE_LAND,
                                sup=fuzzdeck.SUPER_BASIC, pw=0, tg=0) for i, c in enumerate(fuzzdeck.COLOURS)}


class TestManabase(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tsv_text, cls.cards, cls.pool_hash, cls.facts_hash = fuzzdeck.synthetic_pool()

    def test_exact_hypergeometric_source_table_60_and_40(self):
        exp = {60: {(1, 1): 12, (1, 2): 11, (1, 3): 10, (1, 4): 9, (2, 2): 20, (2, 3): 18, (2, 4): 16, (2, 5): 15, (3, 4): 23},
               40: {(1, 1): 8, (1, 2): 7, (1, 3): 6, (2, 3): 12, (2, 4): 11, (2, 5): 10, (3, 3): 16, (3, 4): 15}}
        for size, pairs in exp.items():
            tbl = manabase.source_table(size)
            for (pips, turn), want in pairs.items():
                self.assertEqual(tbl[(pips, turn)], want, f"N={size} pips={pips} turn={turn}")
                self.assertGreaterEqual(manabase.hypergeom_at_least(size, want, 6 + turn, pips), Fraction(4, 5))
                self.assertLess(manabase.hypergeom_at_least(size, want - 1, 6 + turn, pips), Fraction(4, 5))
        self.assertEqual(manabase.required_sources(0, 2, 60), 0)

    def test_hybrid_and_phyrexian_pip_rules(self):
        w, u, r = 1 << 0, 1 << 1, 1 << 3
        hyb = _card("hyb", "Hyb Two", mv=2, col=w | u, cid=w | u, hybrid=2)
        phy = _card("phy", "Phy One", mv=1, col=r, cid=r, phyrexian=1)
        phy_ord = _card("phy_ord", "Phy Plus R", mv=2, pips=(0, 0, 0, 1, 0), col=r, cid=r, phyrexian=1)
        self.assertEqual(manabase.spell_need(hyb, (18, 6, 0, 0, 0), 60), (18, 0, 0, 0, 0))
        self.assertEqual(manabase.spell_need(hyb, (6, 18, 0, 0, 0), 60), (0, 18, 0, 0, 0))
        self.assertEqual(manabase.spell_need(hyb, (14, 8, 0, 0, 0), 60), (18, 0, 0, 0, 0))
        self.assertEqual(manabase.spell_need(phy, (0, 0, 0, 0, 0), 60), (0, 0, 0, 0, 0))
        self.assertEqual(manabase.spell_need(phy_ord, (0, 0, 0, 10, 0), 60), (0, 0, 0, 10, 0))

    def test_land_count_curve_bias_producers_and_size(self):
        cards = {"lo": _card("lo", "Low", mv=1, pips=(1, 0, 0, 0, 0), col=1, cid=1),
                 "hi": _card("hi", "High", mv=5, pips=(2, 0, 0, 0, 0), col=1, cid=1),
                 "dork": _card("dork", "Dork", mv=1, pips=(0, 0, 0, 0, 1), col=16, cid=16, prod=16)}
        self.assertGreater(manabase.compute_land_count({"hi": 36}, cards, "midrange", 60),
                           manabase.compute_land_count({"lo": 36}, cards, "midrange", 60))
        self.assertGreater(manabase.compute_land_count({"lo": 20, "hi": 16}, cards, "control", 60),
                           manabase.compute_land_count({"lo": 20, "hi": 16}, cards, "aggro", 60))
        self.assertLess(manabase.compute_land_count({"hi": 30, "dork": 6}, cards, "ramp", 60),
                        manabase.compute_land_count({"hi": 36}, cards, "ramp", 60))
        l40 = manabase.compute_land_count({"lo": 12, "hi": 12}, cards, "midrange", 40)
        self.assertLess(l40, manabase.compute_land_count({"lo": 18, "hi": 18}, cards, "midrange", 60))
        self.assertTrue(14 <= l40 <= 19)

    def test_two_pip_sources_fixing_first_utility_cap_and_no_off_identity(self):
        w, u, b = 1 << 0, 1 << 1, 1 << 2
        cards = {**_basics(),
                 "dual-wu": _card("dual-wu", "WU Dual", mv=0, prod=w | u, ty=fuzzdeck.TYPE_LAND, pw=0, tg=0),
                 "tri-wub": _card("tri-wub", "WUB Tri", mv=0, prod=w | u | b, ty=fuzzdeck.TYPE_LAND, pw=0, tg=0),
                 "five-c": _card("five-c", "Five C", mv=0, prod=0x1F, ty=fuzzdeck.TYPE_LAND, pw=0, tg=0),
                 "util-a": _card("util-a", "Util A", mv=0, prod=0, ty=fuzzdeck.TYPE_LAND, pw=0, tg=0),
                 "util-b": _card("util-b", "Util B", mv=0, prod=0, ty=fuzzdeck.TYPE_LAND, pw=0, tg=0),
                 "w1": _card("w1", "W One", mv=3, pips=(1, 0, 0, 0, 0), col=w, cid=w),
                 "w2": _card("w2", "W Two", mv=2, pips=(2, 0, 0, 0, 0), col=w, cid=w),
                 "u1": _card("u1", "U One", mv=3, pips=(0, 1, 0, 0, 0), col=u, cid=u)}
        l1 = manabase.build_manabase(1, w | u, 24, {"w1": 18, "u1": 18}, cards, 60)
        l2 = manabase.build_manabase(1, w | u, 24, {"w2": 18, "u1": 18}, cards, 60)
        s1, s2 = manabase.count_sources(l1, cards), manabase.count_sources(l2, cards)
        self.assertEqual((sum(l1.values()), l1.get("dual-wu", 0)), (24, 4))
        self.assertGreater(s2[0], s1[0])
        self.assertGreaterEqual(s2[0], manabase.required_sources(2, 3, 60))
        self.assertNotIn("tri-wub", l1)
        self.assertNotIn("five-c", l1)
        self.assertLessEqual(l1.get("util-a", 0) + l1.get("util-b", 0), manabase.MAX_UTILITY_LANDS)

    def test_repair_swaps_splash_demotion_and_rejection_counter(self):
        w, u, b = 1 << 0, 1 << 1, 1 << 2
        # 1. Swap repair fixes a 2-colour double-pip clash within 12 swaps.
        c1 = {**_basics(), "w-dbl": _card("w-dbl", "W Dbl", mv=2, pips=(2, 0, 0, 0, 0), col=w, cid=w),
              **{f"w-{i}": _card(f"w-{i}", f"W {i}", mv=2, pips=(1, 0, 0, 0, 0), col=w, cid=w) for i in range(1, 6)},
              **{f"u-{i}": _card(f"u-{i}", f"U {i}", mv=2, pips=(0, 1, 0, 0, 0), col=u, cid=u) for i in range(1, 6)}}
        sp1 = {"w-dbl": 4, "w-1": 4, "w-2": 4, "w-3": 4, "u-1": 4, "u-2": 4, "u-3": 4, "u-4": 4, "u-5": 4}
        ok1, r1 = manabase.repair_deck(3, "midrange", w | u, sp1, c1, 60, {1: 0, 2: 36, 3: 0, 4: 0, 5: 0}, 12)
        self.assertTrue(ok1 and 0 < r1["swaps"] <= manabase.MAX_REPAIR_SWAPS and not r1["splash_demoted"])
        self.assertTrue(manabase.needs_met(r1["spells"], c1, r1["lands"], 60))
        # 2. 13 distinct splash spells exhaust 12 swaps -> splash demotion to 2 colours.
        c2 = {**_basics(),
              **{f"w-{i}": _card(f"w-{i}", f"W {i}", mv=3, pips=(1, 0, 0, 0, 0), col=w, cid=w) for i in range(1, 10)},
              **{f"u-{i}": _card(f"u-{i}", f"U {i}", mv=3, pips=(0, 1, 0, 0, 0), col=u, cid=u) for i in range(1, 10)},
              **{f"b-{i}": _card(f"b-{i}", f"B {i}", mv=3, pips=(0, 0, 2, 0, 0), col=b, cid=b) for i in range(1, 14)}}
        sp2 = {**{f"w-{i}": 4 for i in range(1, 4)}, "w-4": 2,
               **{f"u-{i}": 4 for i in range(1, 4)}, "u-4": 2, **{f"b-{i}": 1 for i in range(1, 14)}}
        st2 = manabase.new_stats()
        ok2, r2 = manabase.repair_deck(11, "midrange", w | u | b, sp2, c2, 60, {1: 0, 2: 0, 3: 41, 4: 0, 5: 0}, 12, stats=st2)
        self.assertTrue(ok2 and r2["splash_demoted"] and r2["colours"].bit_count() == 2)
        self.assertEqual((r2["swaps"], st2["splash_demotions"]), (manabase.MAX_REPAIR_SWAPS, 1))
        self.assertTrue(manabase.needs_met(r2["spells"], c2, r2["lands"], 60))
        # 3. Impossible triple-pip 1-drops -> rejected and counted.
        c3 = {**_basics(), **{f"www-{i}": _card(f"www-{i}", f"WWW {i}", mv=1, pips=(3, 0, 0, 0, 0), col=w, cid=w) for i in range(1, 11)}}
        st3 = manabase.new_stats()
        ok3, _ = manabase.repair_deck(1, "aggro", w, {f"www-{i}": 4 for i in range(1, 11)}, c3, 60, {1: 40, 2: 0, 3: 0, 4: 0, 5: 0}, 10, stats=st3)
        self.assertFalse(ok3)
        self.assertEqual(st3["rejected"], 1)

    def test_synthetic_mixed_needs_met_60_and_40_and_pinned_degenerate_share(self):
        pinned = {60: Fraction(0, 24), 40: Fraction(0, 24)}
        for size in (60, 40):
            c_uses, u_uses, stats = {}, {}, manabase.new_stats()
            for idx in range(24):
                d = fuzzdeck.generate_deck(self.cards, self.pool_hash, self.facts_hash, profile="mixed",
                                           run_seed=1, index=idx, deck_size=size, colour_uses=c_uses, card_uses=u_uses, stats=stats)
                self.assertEqual(fuzzdeck.check_deck_legality(d["entries"], self.cards, d["colours"], size, d["creature_floor"], d["curve_targets"]), [])
                for c in range(5):
                    self.assertLessEqual(d["needs"][c], d["sources"][c], f"size={size} idx={idx} c={c}")
                fuzzdeck.record_deck_usage(d, c_uses, u_uses)
            self.assertEqual(manabase.degenerate_share(stats), pinned[size], f"size={size} stats={stats}")

    def test_chaos_profile_decks_tsv_and_no_floats(self):
        with tempfile.TemporaryDirectory() as tmp:
            fp, mdir, cdir = Path(tmp) / "facts.tsv", Path(tmp) / "mixed", Path(tmp) / "chaos"
            fp.write_text(self.tsv_text, encoding="utf-8")
            with contextlib.redirect_stdout(io.StringIO()):
                for prof, out in (("mixed", mdir), ("chaos", cdir)):
                    self.assertEqual(fuzzdeck.main(["corpus", "--facts", str(fp), "--out", str(out),
                                                    "--pairs", "2", "--seed", "1", "--profile", prof, "--deck-size", "60"]), 0)
            m_name = tomllib.loads((mdir / "corpus.toml").read_text(encoding="utf-8"))["name"]
            c_name = tomllib.loads((cdir / "corpus.toml").read_text(encoding="utf-8"))["name"]
            self.assertTrue(m_name != c_name and "-chaos-" in c_name)
            for size in (60, 40):
                d = fuzzdeck.generate_deck(self.cards, self.pool_hash, self.facts_hash, profile="chaos", run_seed=5, index=0, deck_size=size)
                self.assertEqual(fuzzdeck.check_deck_legality(d["entries"], self.cards, fuzzdeck.WUBRG_MASK, size, 0), [])
            tsv = (mdir / "decks.tsv").read_text(encoding="utf-8")
            self.assertEqual(len(tsv.splitlines()), 5)
            self.assertTrue({"land_count", "src_w", "src_u", "src_b", "src_r", "src_g", "screw_est"}.issubset(tsv.splitlines()[0].split("\t")))
            self.assertTrue(all(c["name"] not in tsv for c in self.cards.values()))
            self.assertEqual(json.loads((cdir / "CORPUS.json").read_text(encoding="utf-8"))["profile"], "chaos")
        for node in ast.walk(ast.parse((HERE / "manabase.py").read_text(encoding="utf-8"))):
            self.assertFalse(isinstance(node, ast.Constant) and isinstance(node.value, float), f"float at {getattr(node, 'lineno', 0)}")
            self.assertFalse(isinstance(node, ast.Name) and node.id == "float", f"float name at {getattr(node, 'lineno', 0)}")


if __name__ == "__main__":
    unittest.main()
