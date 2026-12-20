"""Tests for the partner-b export format: ordered id lists, the start line file, seeds.

    python3 -I tools/xengine/fuzz/test_partner_b_export.py
"""
import json, sys, tempfile, unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import export  # noqa: E402
import fuzzdeck  # noqa: E402
import seed  # noqa: E402
import summary  # noqa: E402


def deck_ids(path):
    """Oracle ids of a deck's ids.tsv, each repeated by its count, in file order (the order an ordered deal deals)."""
    out = []
    for line in Path(path).read_text().splitlines():
        n, oid, _zone = line.split("\t")
        out += [oid] * int(n)
    return out


def start_lines(corpus, seeds_by_pair, size):
    """A synthetic ordered start file: hand = the first 7 deck indices, library the rest; each line carries the
    game seed `xengine` deals number n from, game_seed(NUMBERED, n) (#6238)."""
    rows, g = [], 0
    for pair, numbers in seeds_by_pair:
        names = sorted(p.name for p in (corpus / "decks" / pair).glob("*.txt"))
        for n in numbers:
            seats = [{"deck": names[(s + g) % 2], "commanders": [], "hand": list(range(7)), "library": list(range(7, size))} for s in range(2)]
            rows.append({"schema": 1, "game": g, "seed": seed.game_seed(seed.NUMBERED, n), "first": g % 2, "life": 20,
                         "seats": seats})
            g += 1
    return rows


class TestPartnerBExport(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.t = Path(self.tmp.name)
        _, cards, ph, fh = fuzzdeck.synthetic_pool()
        self.meta = fuzzdeck.write_corpus(cards, ph, fh, self.t / "corpus", pairs=2, run_seed=3, games_per_pair=2)
        self.size = self.meta["deck_size"]
        self.rows = start_lines(self.t / "corpus", [("p00", [1, 2]), ("p01", [3, 4])], self.size)
        self.start = self.t / "start.jsonl"
        self.write_start(self.rows)

    def write_start(self, rows):
        self.start.write_text("".join(json.dumps(r, separators=(",", ":")) + "\n" for r in rows))

    def run_export(self, out="export"):
        return export.export(self.t / "corpus", self.t / out, fmt="partner-b", start=self.start)

    def test_order_files_hold_ids_in_dealt_order(self):
        files = self.run_export()
        out = self.t / "export"
        for ids in sorted((self.t / "corpus" / "decks").glob("p*/*.ids.tsv")):
            order = out / "decks" / ids.parent.name / ids.name.replace(".ids.tsv", ".order.tsv")
            got = [l.split("\t") for l in order.read_text().splitlines()]
            self.assertEqual([int(i) for i, _ in got], list(range(self.size)))
            self.assertEqual([o for _, o in got], deck_ids(ids))
            self.assertIn(f"decks/{ids.parent.name}/{order.name}", files)
        self.assertEqual((out / "start.jsonl").read_bytes(), self.start.read_bytes())
        self.assertEqual(export.check(out), [])
        self.assertIn("start.jsonl", (out / "FILES.txt").read_text().split())
        self.assertIn("format\tpartner-b\n", (out / "RUN.tsv").read_text())
        self.assertEqual((out / "seeds.tsv").read_text().split(), ["p00", "1", "p00", "2", "p01", "3", "p01", "4"])

    def test_digests_cover_start_and_import_still_matches(self):
        self.run_export()
        out = self.t / "export"
        d = dict((p, h) for h, p in (l.split("\t") for l in (out / "DIGESTS.tsv").read_text().splitlines()))
        self.assertEqual(d["start.jsonl"], export.sha256(out / "start.jsonl"))
        txt = {p: h for p, h in d.items() if p.endswith(".txt")}
        counts = {"schema": "fuzz/counts/1", "games": 4, "identical": 4, "excluded_by_reason": {}, "classes": {},
                  "pool_hash": self.meta["pool_hash"], "deck_digests": txt}
        c = self.t / "counts.json"
        c.write_text(json.dumps(counts))
        self.assertEqual(summary.main(["import", "--counts", str(c), "--export", str(out), "--into", str(self.t / "p.json")]), 0)

    def test_refuses_a_start_file_that_does_not_fit(self):
        bad = json.loads(json.dumps(self.rows))
        bad[0]["seed"] = 99
        cases = {"seed": bad}
        raw = json.loads(json.dumps(self.rows))
        raw[0]["seed"] = 1
        cases["raw number"] = raw
        shuffled = json.loads(json.dumps(self.rows))
        shuffled[1]["seats"][0]["hand"] = [1, 0, 2, 3, 4, 5, 6]
        cases["not ordered"] = shuffled
        short = json.loads(json.dumps(self.rows))[:-1]
        cases["games"] = short
        unknown = json.loads(json.dumps(self.rows))
        unknown[0]["seats"][0]["deck"] = "nope.txt"
        cases["deck"] = unknown
        for what, rows in cases.items():
            self.write_start(rows)
            with self.assertRaises(ValueError, msg=what):
                self.run_export(f"bad-{what.replace(' ', '-')}")

    def test_partner_b_needs_a_start_file_and_sister_has_no_new_files(self):
        with self.assertRaises(ValueError):
            export.export(self.t / "corpus", self.t / "x", fmt="partner-b")
        files = export.export(self.t / "corpus", self.t / "y")
        self.assertFalse([f for f in files if f.endswith(".order.tsv") or f == "start.jsonl"])


if __name__ == "__main__":
    unittest.main()
