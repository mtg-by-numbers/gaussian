#!/usr/bin/env python3
"""Unit tests for tools/analytics/real_defs.py."""
import json
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import real_defs  # noqa: E402


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as fh:
        fh.write(text)


def scn(name, cites, def_line=""):
    return f"scenario {name}\ncites {cites}\nsource cr-rule 103.1\nseats 2\n{def_line}[setup]\nturn p1 main1\n[expect]\nlife p1 20\n"


class RealDefsTest(unittest.TestCase):
    def make_repo(self, tmp):
        write(os.path.join(tmp, "tools/spike/cr-ids.txt"), "# pin\n103.1\n115.1\n302.6\n701.17\n701.17a\n702.9\n702.9b\n702.19\n702.19b\n")
        write(os.path.join(tmp, "docs/rules/rules.md"), "\n".join([
            "| CR | Subject | Home | Mechanism |", "|---|---|---|---|",
            "| 103.1 | Starting player | `gx-core::control::game` | `frame` |",
            "| 302.6 | Creature summoning sickness | `gx-core::control::combat` | `check` |",
            "| 701.17-701.17a | Mill: library top to graveyard | `gx-state::event` | `event` |",
            "| 702.9-702.9b | Flying: an evasion ability | `gx-compile::keyword` | `compile` |",
            "| 702.19-702.19b | Trample: excess combat damage | `gx-compile::keyword` | `compile` |",
        ]) + "\n")
        write(os.path.join(tmp, "scenarios/103/start.scn"), scn("start", "103.1"))
        write(os.path.join(tmp, "scenarios/302/sick.scn"), scn("sick", "302.6", 'def "Bear" creature 2/2\n'))
        write(os.path.join(tmp, "scenarios/702/fly.scn"), scn("fly", "702.9 702.9b", 'def "Bird" creature 1/1 keywords flying\n'))
        write(os.path.join(tmp, "scenarios/702/trample-real.scn"), scn("trample-real", "702.19b", 'def "Beast" oracle 00000000-0000-0000-0000-000000000001\n'))
        write(os.path.join(tmp, "scenarios/701/mill.scn"), scn("mill", "701.17a", 'def "Spell" instant\n'))
        cards = [
            {"oracle_id": "id-1", "legalities": {"commander": "legal"}, "type_line": "Creature", "keywords": ["Flying", "Trample"], "oracle_text": "Flying, trample"},
            {"oracle_id": "id-2", "legalities": {"commander": "legal"}, "type_line": "Creature", "keywords": ["Flying"], "oracle_text": "Flying"},
            {"oracle_id": "id-3", "legalities": {"standard": "banned"}, "type_line": "Creature", "keywords": [], "oracle_text": "When this enters, mill two cards."},
            {"oracle_id": "id-4", "legalities": {"vintage": "restricted"}, "type_line": "Instant", "keywords": ["Mill"], "oracle_text": "Target player mills three cards."},
            {"oracle_id": "id-out", "legalities": {"commander": "not_legal"}, "type_line": "Creature", "keywords": ["Flying"], "oracle_text": "Flying"},
        ]
        src, comp = os.path.join(tmp, "oracle-source.jsonl"), os.path.join(tmp, "census.ids")
        write(src, "\n".join(json.dumps(c) for c in cards) + "\n")
        write(comp, "id-1\nid-2\n")
        return src, comp

    def test_scan_and_rank_orders_by_real_card_usage(self):
        with tempfile.TemporaryDirectory() as tmp:
            src, comp = self.make_repo(tmp)
            rep = real_defs.analyze_repo(tmp, oracle_source=src, census_ids=comp)
            self.assertEqual(rep["summary"], {
                "total_scenarios": 5, "oracle_scenarios": 1, "synthetic_def_scenarios": 3, "no_def_scenarios": 1,
                "cited_ids": 6, "oracle_ids": 1, "synthetic_only_ids": 5, "pool_cards": 4,
            })
            by_id = {r["cr"]: r for r in rep["ids"]}
            self.assertNotIn("702.19b", by_id)
            self.assertEqual((by_id["302.6"]["pool_cards"], by_id["302.6"]["compiled_cards"]), (3, 2))
            self.assertEqual((by_id["702.9b"]["pool_cards"], by_id["702.9b"]["compiled_cards"]), (2, 2))
            self.assertEqual((by_id["701.17a"]["pool_cards"], by_id["701.17a"]["reason"]), (1, "no compiled card in census"))
            self.assertEqual((by_id["103.1"]["pool_cards"], by_id["103.1"]["basis"]), (0, "game-rule"))
            self.assertEqual([f["family"] for f in rep["families"][:3]], ["302", "702.9", "701.17"])
            self.assertEqual(rep["families"][1]["representative"], "702.9b")
            md = real_defs.render_markdown(rep, commit="abc1234", top=5)
            self.assertIn("abc1234", md)
            self.assertIn("1 of 5 scenarios", md)
            self.assertIn("702.9b", md)

    def test_load_synthetic_tsv(self):
        got = real_defs.load_synthetic_tsv("cr\tsynthetic\tno_def\tscenarios\n702.9b\t2\t0\ta.scn,b.scn\n103.1\t1\t1\tc.scn\n")
        self.assertEqual(got["702.9b"], {"synthetic": 2, "no_def": 0, "scenarios": ["a.scn", "b.scn"]})
        self.assertEqual(got["103.1"], {"synthetic": 1, "no_def": 1, "scenarios": ["c.scn"]})


if __name__ == "__main__":
    unittest.main()
