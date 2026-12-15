"""Tests for the fuzz corpus export and the counts import.

    python3 -I tools/xengine/fuzz/test_export_import.py
"""
import copy, json, sys, tempfile, unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import export  # noqa: E402
import fuzzdeck  # noqa: E402
import summary  # noqa: E402


class TestExportImport(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        t = Path(self.tmp.name)
        _, cards, ph, fh = fuzzdeck.synthetic_pool()
        self.meta = fuzzdeck.write_corpus(cards, ph, fh, t / "corpus", pairs=2, run_seed=3, games_per_pair=2)
        self.out = t / "export"
        self.files = export.export(t / "corpus", self.out)

    def counts(self):
        digests = {p: h for h, p in (l.split("\t") for l in (self.out / "DIGESTS.tsv").read_text().splitlines()) if p.endswith(".txt")}
        return {"schema": "fuzz/counts/1", "games": 8, "identical": 5, "excluded_by_reason": {"timeout": 1},
                "classes": {"c1": 2}, "pool_hash": self.meta["pool_hash"], "deck_digests": digests}

    def run_import(self, counts, into="private.json", expect=0):
        c = Path(self.tmp.name) / "counts.json"
        c.write_text(json.dumps(counts))
        argv = ["import", "--counts", str(c), "--export", str(self.out), "--into", str(Path(self.tmp.name) / into)]
        self.assertEqual(summary.main(argv), expect)
        return Path(self.tmp.name) / into

    def test_export_lists_only_allowed_files(self):
        listed = (self.out / "FILES.txt").read_text().split()
        self.assertEqual(listed, sorted(self.files))
        self.assertTrue(all(export.allowed(f) for f in listed))
        self.assertEqual(sorted(str(p.relative_to(self.out)) for p in self.out.rglob("*") if p.is_file()), sorted(listed + ["FILES.txt"]))
        self.assertEqual(export.check(self.out), [])
        self.assertEqual((self.out / "seeds.tsv").read_text().split(), ["p00", "1", "p00", "2", "p01", "3", "p01", "4"])
        self.assertIn("seed\t3\n", (self.out / "RUN.tsv").read_text())

    def test_check_refuses_a_stray_file(self):
        (self.out / "extra.txt").write_text("x")
        with (self.out / "FILES.txt").open("a") as f:
            f.write("extra.txt\n")
        self.assertEqual(export.check(self.out), ["extra.txt"])

    def test_round_trip_merges_twice(self):
        p = self.run_import(self.counts())
        self.run_import(self.counts())
        s = json.loads(p.read_text())
        self.assertEqual((s["games"], s["compared"], s["identical"], s["excluded_by_reason"], s["class_histogram"]),
                         (16, 14, 10, {"timeout": 2}, {"c1": 4}))
        self.assertEqual(s["by_policy"], {"import": {"games": 8, "identical": 5}})

    def test_rejects_a_name_field(self):
        for bad in ({"name": "x"}, {"names": ["x"]}, {"card_name": "x"}):
            c = {**self.counts(), **bad}
            self.run_import(c, "never.json", expect=1)
        self.assertFalse((Path(self.tmp.name) / "never.json").exists())
        with self.assertRaises(ValueError):
            summary.read_counts({**self.counts(), "classes": {"some card name": 1}})
        with self.assertRaises(ValueError):
            summary.read_counts({**self.counts(), "classes": {"c1": "text"}})

    def test_rejects_other_pool_or_decks(self):
        c = self.counts()
        self.run_import({**c, "pool_hash": "0" * 64}, "n1.json", expect=1)
        d = copy.deepcopy(c)
        d["deck_digests"][sorted(d["deck_digests"])[0]] = "f" * 64
        self.run_import(d, "n2.json", expect=1)


if __name__ == "__main__":
    unittest.main()
