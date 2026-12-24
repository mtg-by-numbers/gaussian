"""Tests of game_labels.py: the two shapes, a ref's card after shuffles, the stops, and the printed lines.

    python3 -I tools/xengine/parity/test_game_labels.py
"""
import contextlib
import gzip
import io
import json
import os
import re
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import game_labels as gl  # noqa: E402

LAND, CREATURE = "2111588d-9af5-4a33-989e-b074d83f0463", "cf631c93-b7fb-4e4f-b405-3778c15b1117"
HEAD = "# engine={} commit=t policy=canon-fixed view=masked start=" + "0" * 63 + "1 seats=2 trace=2\n"
# Seat 0 holds cards 0..2 of its deck and its library is 3..5: refs 16..21, the land ref 20, the creature ref 21.
# Seat 1 holds the land (ref 144) and the creature (ref 145).
DECK = "3 Card A\n1 Card B\n1 The Land\n1 The Creature\n"
SEATS = [{"deck": "a.txt", "hand": [0, 1, 2], "library": [3, 4, 5]}, {"deck": "b.txt", "hand": [4, 5, 0], "library": [1, 2, 3]}]


def slurp(*path):
    with open(os.path.join(HERE, *path), encoding="utf-8") as fh:
        return fh.read()


ROWS = gl.table(slurp("game-labels.tsv"))
# `canon_map.rs`, KNOWN_FAULTS: (issue, hash of the card's name).
FAULTS = [(i, int(h.replace("_", ""), 16)) for i, h in
          re.findall(r"KnownFault \{ issue: (\d+), card: 0x([0-9a-f_]+)", slurp("..", "third-party", "canon_map.rs"))]
LINK = os.path.join(HERE, "..", "..", "..", ".cards", "oracle-grammar")
RELEASE = next((d for d in (os.environ.get("GX_ORACLE_DIR"), LINK)
                if d and os.path.exists(os.path.join(d, "oracle-source.jsonl.gz"))), None)


def fnv(name):
    h = 0xCBF29CE484222325
    for b in name.encode():
        h = (h ^ b) * 0x100000001B3 % 2**64
    return h


def code(act, ref=0):
    return act << 56 | ref << 40 | (1 + (ref >= 144) if act else 0)


def ask(k, seat, kind, *opts):
    """One decision with its options, the first chosen."""
    head = f"D\t0\t{k}\t{seat}\t{kind}\t{0:016x}\t{len(opts)}\t{gl.options_hash(opts):016x}\t0\t{opts[0]:016x}\n"
    return head + f"O\t0\t{k}\t{','.join(f'{c:016x}' for c in opts)}\n"


def cast(ref):
    return code(gl.CAST, ref)


def picks(*refs):
    return ask(1, 0, gl.CHOOSE, *(code(gl.PICK, r) for r in refs))


SAME = ask(0, 0, gl.PRIORITY, gl.PASS, cast(16))
OURS = ask(1, 0, gl.PRIORITY, gl.PASS, cast(17))


class Labels(unittest.TestCase):
    def lines(self, *games, flags=()):
        """The lines printed for games g0, g1, ..., each (gaussian's rows, partner B's rows) after one equal decision."""
        with tempfile.TemporaryDirectory() as d:
            os.mkdir(d + "/decks")
            for f in "ab":
                with open(f"{d}/decks/{f}.txt", "w") as fh:
                    fh.write(DECK)
            for i, (n, e) in enumerate((("gx", "gaussian"), ("tp", "third-party"))):
                with open(f"{d}/{n}.trace", "w") as fh:
                    fh.write(HEAD.format(e))
                    for g, rows in enumerate(games):
                        for line in (SAME + rows[i] + "E\t0\t0\t5\t2\t0\t0\n").splitlines():
                            tag, _, rest = line.split("\t", 2)
                            if (tag, i) == ("O", 1):
                                continue  # partner B's trace is not verbose
                            fh.write(f"{tag}\t{g}\t{rest}\n")
            with open(d + "/start.jsonl", "w") as fh:
                fh.writelines(json.dumps({"game": g, "seats": SEATS}) + "\n" for g in range(len(games)))
            with open(d + "/gids", "w") as fh:
                fh.writelines(f"g{g}\n" for g in range(len(games)))
            with gzip.open(d + "/oracle-source.jsonl.gz", "wt") as fh:
                for o, n in ((LAND, "The Land"), (CREATURE, "The Creature // Its Back"), ("x", "Card A")):
                    fh.write(json.dumps({"oracle_id": o, "name": n}) + "\n")
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                self.assertEqual(gl.main([d, "--cards", d, "--gids", d + "/gids", *flags]), 0)
            return out.getvalue().splitlines()

    def test_a_pick_of_two_of_the_land_is_6129(self):
        self.assertEqual(self.lines((OURS, picks(20, 144))), [f"g0\tdifferent\t#6129\t{LAND}"])
        self.assertEqual(self.lines((OURS, picks(20, 16))), [], "another card is among them")
        orders = ask(1, 0, gl.CHOOSE, code(0xB1, 20), code(0xB1, 144))
        self.assertEqual(self.lines((OURS, orders)), [], "a choice about the land that is no pick of it")
        order = ask(1, 0, 5, code(gl.PICK, 20), code(gl.PICK, 144))
        self.assertEqual(self.lines((OURS, order)), [], "an order, not a choice")
        mine = ask(1, 0, gl.CHOOSE, code(gl.PICK, 20), gl.PICK << 56 | 144 << 40 | 1)
        self.assertEqual(len(self.lines((OURS, mine))), 1, "written with the seat that controls both")

    def test_another_choice_of_ours_is_told_from_the_same_choice(self):
        self.assertEqual(len(self.lines((picks(16, 17, 18), picks(20, 144)))), 1)
        self.assertEqual(self.lines((picks(20, 144, 18), picks(20, 144))), [])

    def test_one_more_cast_of_the_creature_is_6130(self):
        def theirs(ref):
            return ask(1, 0, gl.PRIORITY, gl.PASS, cast(17), cast(ref))
        self.assertEqual(self.lines((OURS, theirs(21)), flags=["--json"]),
                         [json.dumps({"gid": "g0", "status": "different", "label": "#6130", "detail": CREATURE})])
        self.assertEqual(self.lines((OURS, theirs(18))), [], "another card")
        self.assertEqual(self.lines((ask(1, 0, gl.PRIORITY, gl.PASS, cast(17), cast(18)), theirs(21))), [], "ours has one more too")

    def test_a_priority_we_do_not_ask_offered_only_the_creature(self):
        ours = ask(1, 1, gl.PRIORITY, gl.PASS, cast(146))
        self.assertEqual(len(self.lines((ours, ask(1, 0, gl.PRIORITY, gl.PASS, cast(21))))), 1)
        self.assertEqual(self.lines((ours, ask(1, 0, gl.PRIORITY, gl.PASS, cast(21), cast(17)))), [])
        self.assertEqual(len(self.lines((picks(16, 17), ask(1, 0, gl.PRIORITY, gl.PASS, cast(21))))), 1, "ours is a choice")

    def test_a_shuffle_moves_the_cards_under_their_refs(self):
        # The library's refs 19, 20, 21 in the order 1, 2, 0: ref 19 is now the land, ref 20 the creature.
        shuffle = "R\t0\t0\t0\t3\t1,2,0\t19,20,21"
        self.assertEqual(len(self.lines((OURS, shuffle + "\n" + picks(19, 144)))), 1)
        self.assertEqual(self.lines((OURS, shuffle + "\n" + picks(20, 144))), [])
        self.assertEqual(len(self.lines((OURS, shuffle + "\tb\n" + picks(20, 144)))), 1, "no shuffle: put on the bottom")

    def test_stops_are_listed_with_their_text_and_counted_by_kind(self):
        def stop(why, n):
            return f"X\t0\t1\t{why}\tapply: Emit(Stale({n}))\n", ""
        self.assertEqual(self.lines(stop("stall", 7), stop("stall", 88), stop("unencodable", 9), ("", "")),
                         ["g0\tstopped\tstall\tgaussian k=1 apply: Emit(Stale(7))",
                          "g1\tstopped\tstall\tgaussian k=1 apply: Emit(Stale(88))",
                          "# 2 gaussian apply: Emit(Stale(N))"])

    def test_a_game_that_used_a_workaround_says_so(self):
        used = "J\t0\t1\t6129\t0\t20\n"
        self.assertEqual(self.lines((OURS, OURS + used + used), (OURS, picks(20, 16) + used), (OURS, OURS)),
                         ["g0\tused\t#6129\t2 equal", "g1\tused\t#6129\t1 different",
                          "# 2 games used the workaround of #6129, 1 of them equal"])
        self.assertEqual(self.lines((OURS, OURS + used), flags=["--json"]),
                         [json.dumps({"gid": "g0", "status": "used", "label": "#6129", "detail": "1 equal"})])

    def test_the_first_payment_from_other_sources_is_printed(self):
        def pay(steps, cost):
            return f"M\t0\t2\t0\t{5:016x}\t0\t{steps}\t{cost}\t000000\n"
        two, one = pay("0011/010000,0012/010000", "00/020000"), pay("0011/010000", "00/010000")
        self.assertEqual(self.lines((OURS + two, OURS + one), (OURS + two, OURS + two), (OURS, OURS + one)),
                         [f"g0\tpayment\t{5:016x}\tk=2 seat=0 0011/010000,0012/010000 00/020000 | 0011/010000 00/010000"])

    def test_the_hash_is_the_contracts(self):
        # `canon.rs`, options_hash: FNV-1a 64 of each code's little-endian bytes; the empty list is the offset basis.
        self.assertEqual(gl.options_hash([]), 0xCBF29CE484222325)
        self.assertEqual(gl.options_hash([ord("a")]), 0x6926124A7B1433C4)
        self.assertEqual(gl.options_hash([3, 2]), gl.options_hash([2, 3]))

    def test_the_tracked_table_reads(self):
        with open(os.path.join(HERE, "game-labels.tsv")) as fh:
            self.assertEqual(gl.table(fh.read()), [("6129", "pick", LAND), ("6130", "cast", CREATURE)])

    def test_every_fault_worked_round_is_a_row_of_the_table(self):
        self.assertEqual([i for i, _ in FAULTS], [i for i, _, _ in ROWS])

    @unittest.skipUnless(RELEASE, "no card data release (tools/cards/fetch.sh)")
    def test_the_faults_worked_round_are_not_in_our_card_data(self):
        """The card a workaround names is the one of its issue's row, and gaussian's data does not share the fault."""
        rows = {i: o for i, _, o in ROWS}
        with gzip.open(os.path.join(RELEASE, "oracle-source.jsonl.gz"), "rt", encoding="utf-8") as fh:
            cards = {c["oracle_id"]: c for c in map(json.loads, (l for l in fh if any(o in l for o in rows.values())))}
        for issue, key in FAULTS:
            card = cards[rows[issue]]
            self.assertEqual(fnv(card["name"]), key, f"#{issue}: {rows[issue]}")
            if issue == "6129":
                self.assertEqual(card["type_line"], "Land")
            else:
                self.assertEqual(card["mana_cost"], "{4}{B}{B}")
        self.assertIn("printed: Some((4, [0, 0, 2, 0, 0, 0]))", slurp("..", "third-party", "canon_map.rs"))


if __name__ == "__main__":
    unittest.main()
