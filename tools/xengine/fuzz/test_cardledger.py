"""Tests for tools/xengine/fuzz/cardledger.py (the soak's card ledger, #5173).

    python3 -I tools/xengine/fuzz/test_cardledger.py
"""
import contextlib, io, sys, tempfile, unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import cardledger  # noqa: E402

A, B, C, D, E = "a", "b", "c", "d", "e"
# A: land played. B: cast, ability 0 of 2 used. C: dealt, nothing used. D: cast, its one ability used. E: not in the ledger.
LEDGER = "\n".join([
    "D\ta\t0\t5", "D\tb\t2\t3", "D\tc\t1\t2", "D\td\t1\t4",
    "U\ta\tland\t5", "U\tb\tcast\t2", "U\tb\ta0\t1", "U\td\tcast\t1", "U\td\ta0\t1", "U\td\ta3\t1", "",
])


class TestCardLedger(unittest.TestCase):
    def test_states(self):
        states, report = cardledger.fold(LEDGER, [A, B, C, D, E])
        self.assertEqual(states, {A: "full", B: "partial", C: "dealt", D: "full", E: "never"})
        self.assertIn("every ability played in a clean game: 2 of 5", report)
        self.assertIn("past a card's ability count: 1", report)

    def test_blocks_add_up_and_the_pool_defaults_to_the_dealt(self):
        states, _ = cardledger.fold(LEDGER + "D\tb\t2\t1\nU\tb\ta1\t1\n")
        self.assertEqual(states[B], "full")
        self.assertEqual(sorted(states), [A, B, C, D])

    def test_bad_line_is_named(self):
        with self.assertRaisesRegex(ValueError, "ledger line 2"):
            cardledger.fold("D\ta\t0\t1\nU\ta\tland\n")

    def test_fold_writes_weights_and_reports(self):
        with tempfile.TemporaryDirectory() as d:
            p = Path(d)
            (p / "l.tsv").write_text(LEDGER)
            (p / "ids.txt").write_text("\n".join([A, B, C, D, E]) + "\n")
            with contextlib.redirect_stdout(io.StringIO()) as out:
                self.assertEqual(cardledger.main(["fold", "--ledger", str(p / "l.tsv"), "--pool", str(p / "ids.txt"), "--out", str(p / "o")]), 0)
            self.assertIn("2 of 5", out.getvalue())
            weights = dict(ln.split("\t") for ln in (p / "o" / "weights.tsv").read_text().splitlines())
            self.assertEqual(weights, {A: "1", B: "4", C: "6", D: "1", E: "8"})
            self.assertEqual((p / "o" / "report.txt").read_text(), out.getvalue())


if __name__ == "__main__":
    unittest.main()
