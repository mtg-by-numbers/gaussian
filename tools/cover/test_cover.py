"""Unit tests for tools/cover/cover.py (stdlib unittest, invented rows, no cargo, no card data).

  python3 -m unittest tools/cover/test_cover.py
"""

import contextlib
import io
import json
import os
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import cover  # noqa: E402

TAG = "faces-test-1"
TABLE = """oracle_id\tstage\tlayer\treasons
a\tcompiled\t-\t-
b\tnot_lowered\tfront\tR1;R2
c\tnot_lowered\tfront\tR1
d\tlowered\tengine\tengine:E1
e\tnot_lowered\tfront\tR2
"""


class Env(unittest.TestCase):
    def setUp(self):
        scratch = os.path.join(os.path.expanduser("~"), ".cache", "gaussian", "scratch")
        os.makedirs(scratch, exist_ok=True)
        self.tmp = tempfile.TemporaryDirectory(dir=scratch)
        self.addCleanup(self.tmp.cleanup)
        root = Path(self.tmp.name)
        self.cover, self.decks = root / "cover", root / "decks" / "precons"
        self.tree = root / "tree"
        (self.tree / "crates/gx-front/src").mkdir(parents=True)
        self.set_pin(TAG)
        self.decks.mkdir(parents=True)
        env = mock.patch.dict(os.environ, {"GX_COVER_DIR": str(self.cover), "GX_DECKS_DIR": str(root / "decks")})
        env.start()
        self.addCleanup(env.stop)
        mock.patch.object(cover, "ROOT", str(self.tree)).start()
        mock.patch("cover.git", return_value=None).start()
        self.addCleanup(mock.patch.stopall)
        # the default `tree` of load_table is bound at definition: pass the tree through the pin reader
        orig = cover.pin
        mock.patch.object(cover, "pin", lambda tree=None: orig(str(self.tree))).start()

    def set_pin(self, tag):
        (self.tree / "crates/gx-front/src/ogram.rs").write_text(f'pub const TAG: &str = "{tag}";\n')

    def table(self, name="aaaa-" + TAG, release=TAG, made="2026-12-11T10:00:00Z", text=TABLE):
        d = self.cover / name
        d.mkdir(parents=True)
        (d / "cards.tsv").write_text(text)
        (d / "meta.json").write_text(json.dumps({"sha": "a" * 40, "dirty": False, "release": release, "made_at": made}))

    def deck(self, stem, rows, txt=None):
        (self.decks / f"{stem}.ids.tsv").write_text("".join(f"{c}\t{i}\t{s}\n" for c, i, s in rows))
        if txt is not None:
            (self.decks / f"{stem}.txt").write_text(txt)

    def run_cmd(self, *argv):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = cover.main(list(argv))
        return code, out.getvalue()


class Errors(Env):
    def test_missing_table(self):
        code, out = self.run_cmd("status")
        self.assertEqual(code, 2)
        self.assertIn("NO_TABLE", out)
        self.assertIn("refresh", out)

    def test_wrong_release(self):
        self.table(release="faces-old")
        code, out = self.run_cmd("--json", "status")
        self.assertEqual(code, 2)
        ans = json.loads(out)
        self.assertEqual((ans["isError"], ans["code"]), (True, "RELEASE_MISMATCH"))
        self.assertIn("fetch.sh", ans["next"])

    def test_unknown_deck_and_card(self):
        self.table()
        self.assertIn("UNKNOWN_DECK", self.run_cmd("deck", "9")[1])
        self.assertIn("BAD_INPUT", self.run_cmd("deck", "x")[1])
        self.assertIn("UNKNOWN_CARD", self.run_cmd("card", "zz")[1])

    def test_newest_matching_table_wins(self):
        self.table("old", made="2026-12-01T00:00:00Z", text=TABLE.replace("e\tnot_lowered", "e\tcompiled"))
        self.table("new", made="2026-12-10T00:00:00Z")
        meta, cards, _ = cover.load_table()
        self.assertEqual(cards["e"][0], "not_lowered")


class Answers(Env):
    def setUp(self):
        super().setUp()
        self.table()
        self.deck("001", [(1, "x1", "commander"), (1, "a", "deck"), (2, "b", "deck"), (1, "c", "deck"), (1, "d", "deck")])

    def test_a_card_with_two_reasons_shows_both(self):
        code, out = self.run_cmd("--json", "card", "b", "a")
        ans = json.loads(out)
        self.assertEqual(ans["cards"][0]["reasons"], ["R1", "R2"])
        self.assertEqual(ans["cards"][1]["stage"], "compiled")

    def test_deck_counts_and_unknown_ids(self):
        ans = json.loads(self.run_cmd("--json", "deck", "1")[1])
        self.assertEqual(ans["slots"], {"total": 6, "compiled": 1, "blocked": 4, "unknown": 1})
        self.assertEqual(ans["unknown_ids"], ["x1"])
        self.assertEqual(ans["commander"], [{"id": "x1", "stage": "unknown"}])
        r = {x["reason"]: x for x in ans["reasons"]}
        self.assertEqual((r["R1"]["cards"], r["R1"]["cards_alone"]), (2, 1))
        self.assertEqual(r["R2"]["cards_alone"], 0)

    def test_envelope_leads_the_text(self):
        out = self.run_cmd("deck", "1")[1]
        self.assertTrue(out.startswith("engine aaaaaaaaa"), out)
        self.assertIn(TAG, out.splitlines()[0])

    def test_by_card_has_no_names_unless_asked(self):
        self.deck("002", [(1, "b", "deck")], "Deck\n1 Invented Name\n")
        plain = self.run_cmd("deck", "2", "--by", "card")[1]
        self.assertNotIn("Invented", plain)
        asked = self.run_cmd("deck", "2", "--by", "card", "--names")[1]
        self.assertIn("Invented Name", asked)
        self.assertIn("not for pasting", asked)

    def test_names_that_do_not_line_up_are_refused(self):
        self.deck("003", [(1, "b", "deck")], "Deck\n1 One\n1 Two\n")
        out = self.run_cmd("deck", "3", "--by", "card", "--names")[1]
        self.assertNotIn("One", out)
        self.assertIn("names unavailable", out)

    def test_ranking_over_lists_and_layer(self):
        self.deck("002", [(1, "c", "deck"), (1, "e", "deck")])
        ans = json.loads(self.run_cmd("--json", "reasons", "--decks", "1,2")[1])
        r = {x["reason"]: x for x in ans["reasons"]}
        self.assertEqual(r["R1"]["decks"], 2)
        self.assertEqual(r["R1"]["decks_alone"], 0)  # list 2 also needs R2
        self.assertEqual(ans["reasons"][0]["reason"], "R1")  # most cards alone
        only = json.loads(self.run_cmd("--json", "reasons", "--decks", "1", "--layer", "engine")[1])
        self.assertEqual([x["reason"] for x in only["reasons"]], ["engine:E1"])

    def test_finish_order_names_the_list_one_reason_completes(self):
        self.deck("004", [(1, "c", "deck"), (1, "a", "deck")])
        ans = json.loads(self.run_cmd("--json", "reasons", "--decks", "1,4", "--order", "finish")[1])
        self.assertEqual(ans["reasons"][0]["reason"], "R1")
        self.assertEqual(ans["reasons"][0]["decks_alone"], 1)

    def test_pool_and_all(self):
        pool = json.loads(self.run_cmd("--json", "reasons", "--pool")[1])
        self.assertEqual({x["reason"]: x["cards"] for x in pool["reasons"]}["R2"], 2)
        every = json.loads(self.run_cmd("--json", "reasons")[1])
        self.assertEqual(every["scope"], "all lists")

    def test_status_totals(self):
        ans = json.loads(self.run_cmd("--json", "status")[1])
        self.assertEqual(ans["stages"], {"compiled": 1, "lowered": 1, "not_lowered": 3})
        self.assertEqual(ans["lists"], 1)


class Envelope(Env):
    def test_behind_counts_come_from_git(self):
        self.table()
        def fake(tree, *a):
            if a[0] == "cat-file":
                return ""
            return "4" if "--" in a else "24"

        with mock.patch("cover.git", fake):
            ans = json.loads(self.run_cmd("--json", "status")[1])
        self.assertEqual((ans["engine"]["behind_main"], ans["engine"]["behind_relevant"]), (24, 4))


if __name__ == "__main__":
    unittest.main()
