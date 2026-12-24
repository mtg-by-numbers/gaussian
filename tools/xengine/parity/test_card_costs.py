"""Tests of card_costs.py: a printed cost read as partner B counts it, and which differences are listed.

    python3 -I tools/xengine/parity/test_card_costs.py
"""
import contextlib
import io
import os
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import card_costs as cc  # noqa: E402

CREATURE = "cf631c93-b7fb-4e4f-b405-3778c15b1117"  # game-labels.tsv, #6130
FACTS = f"""oracle_id\tname\tmana_value\tmana_cost
{CREATURE}\tThe Creature\t6\t{{4}}{{B}}{{B}}
id-land\tThe Land\t0\t
id-free\tThe Free One\t0\t{{0}}
id-odd\tThe Odd One\t5\t{{X}}{{2/W}}{{R/G}}{{U/P}}{{C}}
id-left\tNot Theirs\t1\t{{1}}
"""


def line(name, generic=0, symbols="0,0,0,0,0,0", *rest):
    return "\t".join(["cost", name, str(generic), symbols, *map(str, rest or (0,) * 6)]) + "\n"


SAME = line("The Land") + line("The Free One") + line("The Odd One", 0, "0,0,0,0,0,1", 1, 1, 1, 0, 1, 0)


class Costs(unittest.TestCase):
    def run_on(self, costs):
        with tempfile.TemporaryDirectory() as d:
            for n, t in (("facts", FACTS), ("costs", "some other text\n" + costs)):
                with open(f"{d}/{n}", "w") as fh:
                    fh.write(t)
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                rc = cc.main([d + "/facts", d + "/costs"])
            return rc, out.getvalue().splitlines()

    def test_each_kind_of_symbol_is_counted_apart(self):
        self.assertEqual(cc.ours("{X}{X}{10}{W}{C}{C}{S}"), (10, (1, 0, 0, 0, 0, 2), 0, 0, 0, 0, 2, 1))
        self.assertEqual(cc.ours("{2/B}{G/W}{G/W}{R/P}{R/G/P}"), (0, (0,) * 6, 2, 1, 1, 1, 0, 0))
        with self.assertRaises(ValueError):
            cc.ours("{Q}")

    def test_equal_costs_list_nothing(self):
        rc, out = self.run_on(SAME + line("The Creature", 4, "0,0,2,0,0,0"))
        self.assertEqual((rc, out), (0, ["# 0 of 4 cards compared differ, 0 of them new; 0 not compared (no such name)"]))

    def test_the_known_card_is_listed_with_its_issue(self):
        rc, out = self.run_on(SAME + line("The Creature", 3, "0,0,2,0,0,0"))
        self.assertEqual((rc, out[0]), (0, f"{CREATURE}\tgeneric=4 WUBRGC=0,0,2,0,0,0\tgeneric=3 WUBRGC=0,0,2,0,0,0\t#6130"))
        self.assertTrue(out[1].startswith("# 1 of 4 cards compared differ, 0 of them new"))

    def test_any_other_card_is_new_and_fails(self):
        rc, out = self.run_on(line("The Land", 1) + "cost\tThe Free One\t?\n")
        self.assertEqual((rc, out), (1, ["id-land\t0\tgeneric=1\tnew",
                                         "# 1 of 1 cards compared differ, 1 of them new; 1 not compared (no such name)"]))

    def test_the_driver_costs_the_card_a_deck_is_dealt(self):
        """A token can have a card's name and no cost, so the `cost` line reads a name as the deal does."""
        with open(os.path.join(HERE, "..", "third-party", "xengine.rs"), encoding="utf-8") as f:
            body = f.read().split("\nfn cost_line(", 1)[1].split("\n}\n", 1)[0]
        self.assertIn("decklist_card(table, name)", body)
        self.assertNotIn("c.name == name", body)

    def test_no_cost_line_is_no_pass(self):
        self.assertEqual(self.run_on("")[0], 1)


if __name__ == "__main__":
    unittest.main()
