"""Tests for the partner-b counts import: the edition-check tag, counts only, and the fuzz-partnerb-* family scope.

    python3 -I tools/xengine/fuzz/test_partner_b_import.py
"""
import json, sys, tempfile, unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))
# parity/ has its own summary.py: it goes last, so `import summary` is this directory's
sys.path.append(str(HERE.parent / "parity"))

import export  # noqa: E402
import fuzzdeck  # noqa: E402
import standing  # noqa: E402
import summary  # noqa: E402
from test_partner_b_export import start_lines  # noqa: E402


class TestPartnerBImport(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.t = Path(self.tmp.name)
        _, cards, ph, fh = fuzzdeck.synthetic_pool()
        self.meta = fuzzdeck.write_corpus(cards, ph, fh, self.t / "corpus", pairs=1, run_seed=3, games_per_pair=2)

    def export(self, fmt):
        out = self.t / fmt
        if fmt == "sister":
            export.export(self.t / "corpus", out)
        else:
            rows = start_lines(self.t / "corpus", [("p00", [1, 2])], self.meta["deck_size"])
            (self.t / "start.jsonl").write_text("".join(json.dumps(r) + "\n" for r in rows))
            export.export(self.t / "corpus", out, "partner-b", self.t / "start.jsonl")
        return out

    def counts(self, out, **kw):
        digests = {p: h for h, p in (l.split("\t") for l in (out / "DIGESTS.tsv").read_text().splitlines()) if p.endswith(".txt")}
        return {"schema": "fuzz/counts/1", "games": 4, "identical": 1, "excluded_by_reason": {"timeout": 1},
                "classes": {"c1": 2}, "pool_hash": self.meta["pool_hash"], "deck_digests": digests, **kw}

    def run_import(self, out, counts, into="private.json", expect=0):
        c = self.t / "counts.json"
        c.write_text(json.dumps(counts))
        self.assertEqual(summary.main(["import", "--counts", str(c), "--export", str(out), "--into", str(self.t / into)]), expect)
        return self.t / into

    def test_partner_b_classes_are_tagged_edition_check(self):
        out = self.export("partner-b")
        s = json.loads(self.run_import(out, self.counts(out)).read_text())
        self.assertEqual(s["edition_check"], {"c1": 2})
        self.assertEqual((s["games"], s["compared"], s["identical"], s["class_histogram"]), (4, 3, 1, {"c1": 2}))
        self.assertEqual(s["by_policy"], {"partner-b": {"games": 4, "identical": 1}})
        self.assertIn("edition-check c1 2", summary.headline(s))

    def test_a_second_import_adds_and_other_formats_are_untagged(self):
        out = self.export("partner-b")
        self.run_import(out, self.counts(out))
        s = json.loads(self.run_import(out, self.counts(out, classes={"c1": 1, "c2": 1})).read_text())
        self.assertEqual(s["edition_check"], {"c1": 3, "c2": 1})
        sister = self.export("sister")
        s = json.loads(self.run_import(sister, self.counts(sister), "other.json").read_text())
        self.assertNotIn("edition_check", s)
        self.assertNotIn("edition-check", summary.headline(s))

    def test_import_rejects_a_name_field_for_partner_b(self):
        out = self.export("partner-b")
        for bad in ({"name": "x"}, {"classes": {"two words": 1}}):
            self.run_import(out, self.counts(out, **bad), "never.json", expect=1)
        self.assertFalse((self.t / "never.json").exists())

    def test_family_scope_matches_the_partnerb_corpora_only(self):
        rows = [{"class": "k", "fields": "f", "corpus": "fuzz-partnerb-*"}, {"class": "k", "fields": "g", "corpus": "fuzz-sister-1"},
                {"class": "k", "fields": "h", "corpus": "fuzz-partnerb-7"}]
        self.assertEqual([r["fields"] for r in standing.for_corpus(rows, "fuzz-partnerb-7")], ["f", "h"])
        self.assertEqual([r["fields"] for r in standing.for_corpus(rows, "fuzz-partnerb-")], ["f"])
        self.assertEqual([r["fields"] for r in standing.for_corpus(rows, "fuzz-sister-1")], ["g"])
        self.assertEqual(standing.for_corpus(rows, "pairs15"), [])


if __name__ == "__main__":
    unittest.main()
