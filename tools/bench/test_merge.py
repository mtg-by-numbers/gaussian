"""Tests for tools/bench/merge.py: shard outputs of run.py become one document.

  python3 -m unittest tools/bench/test_merge.py
"""
import json
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import merge  # noqa: E402


def shard(rows, commit="abc", date="2026-12-01 01:00 UTC", top=None, **kw):
    doc = {"schema": 1, "commit": commit, "backend": "callgrind", "date": date, "top": top or {},
           "sizes": {"4": {"store": 1}}, "binary_sha256": "x",
           "results": [{"bench": b, "seats": s, "instructions": i} for b, s, i in rows]}
    doc.update(kw)
    return doc


class Merge(unittest.TestCase):
    def test_union_in_expected_order(self):
        a = shard([("legal", 4, 2.0), ("blob", 8, 4.0)], top={"legal@4": ["f"]})
        b = shard([("transition", 4, 1.0)], date="2026-12-01 01:09 UTC", top={"blob@8": ["g"]})
        doc = merge.merge([a, b], ["transition@4", "legal@4", "blob@8"])
        self.assertEqual([merge.key(r) for r in doc["results"]], ["transition@4", "legal@4", "blob@8"])
        self.assertEqual(doc["top"], {"legal@4": ["f"], "blob@8": ["g"]})
        self.assertEqual(doc["date"], "2026-12-01 01:09 UTC")
        self.assertEqual(doc["sizes"], a["sizes"])

    def test_rows_outside_expect_follow(self):
        doc = merge.merge([shard([("new", 4, 1.0), ("legal", 4, 2.0)])], ["legal@4"])
        self.assertEqual([merge.key(r) for r in doc["results"]], ["legal@4", "new@4"])

    def test_a_missing_row_is_refused(self):
        with self.assertRaisesRegex(ValueError, "no shard measured blob@4"):
            merge.merge([shard([("legal", 4, 2.0)])], ["legal@4", "blob@4"])

    def test_a_repeated_row_is_refused(self):
        with self.assertRaisesRegex(ValueError, "measured twice"):
            merge.merge([shard([("legal", 4, 2.0)]), shard([("legal", 4, 2.0)])])

    def test_mixed_commits_or_backends_are_refused(self):
        with self.assertRaisesRegex(ValueError, "commit"):
            merge.merge([shard([("a", 4, 1.0)]), shard([("b", 4, 1.0)], commit="def")])
        with self.assertRaisesRegex(ValueError, "backend"):
            merge.merge([shard([("a", 4, 1.0)]), shard([("b", 4, 1.0)], backend="perf")])

    def test_no_shards_is_refused(self):
        with self.assertRaises(ValueError):
            merge.merge([])

    def test_keep_missing_keeps_the_old_line_marked_with_its_commit(self):
        old = shard([("legal", 4, 2.0), ("blob", 4, 3.0), ("lex", 4, 5.0)], commit="old")
        old["results"][2]["measured_at"] = "older"
        new = shard([("legal", 4, 2.5)], commit="new")
        doc, missing = merge.merge_keep([new], old)
        self.assertEqual(missing, ["blob@4", "lex@4"])
        self.assertEqual([merge.key(r) for r in doc["results"]], ["legal@4", "blob@4", "lex@4"])
        by = {merge.key(r): r for r in doc["results"]}
        self.assertEqual(by["legal@4"]["instructions"], 2.5)
        self.assertNotIn("measured_at", by["legal@4"])
        self.assertEqual((by["blob@4"]["instructions"], by["blob@4"]["measured_at"]), (3.0, "old"))
        self.assertEqual(by["lex@4"]["measured_at"], "older")
        self.assertEqual(doc["commit"], "new")
        note = merge.missing_note(doc, missing)
        self.assertIn("- blob@4, kept from old", note)
        self.assertIn("- lex@4, kept from older", note)

    def test_keep_missing_with_every_row_measured_is_the_plain_merge(self):
        old = shard([("legal", 4, 2.0)])
        doc, missing = merge.merge_keep([shard([("legal", 4, 2.1)])], old)
        self.assertEqual(missing, [])
        self.assertEqual(doc["results"][0]["instructions"], 2.1)

    def test_keep_missing_with_no_new_part_still_fails(self):
        old = shard([("legal", 4, 2.0)])
        with self.assertRaisesRegex(ValueError, "no new part"):
            merge.merge_keep([], old)
        with self.assertRaisesRegex(ValueError, "no new part"):
            merge.merge_keep([shard([])], old)

    def test_cli_names_the_missing_rows_on_the_last_line(self):
        with tempfile.TemporaryDirectory() as t:
            paths = {}
            for n, d in (("old", shard([("legal", 4, 2.0), ("blob", 4, 3.0)], commit="old")),
                         ("s1", shard([("legal", 4, 2.0)], commit="new"))):
                paths[n] = os.path.join(t, n + ".json")
                with open(paths[n], "w") as f:
                    json.dump(d, f)
            out, note = os.path.join(t, "o.json"), os.path.join(t, "m.md")
            import contextlib
            import io
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                rc = merge.main([out, paths["s1"], "--expect", paths["old"], "--keep-missing", "--missing-out", note])
            self.assertEqual(rc, 0)
            self.assertEqual(buf.getvalue().splitlines()[-1],
                             "bench-merge: MISSING 1 rows kept from older runs: blob@4")
            self.assertIn("blob@4", open(note).read())
            with open(paths["s1"], "w") as f:
                json.dump(shard([], commit="new"), f)
            with contextlib.redirect_stdout(io.StringIO()):
                rc = merge.main([out, paths["s1"], "--expect", paths["old"], "--keep-missing"])
            self.assertEqual(rc, 1)

    def test_same_counts_ignores_commit_and_date(self):
        a = shard([("legal", 4, 2.0)])
        self.assertTrue(merge.same_counts(a, shard([("legal", 4, 2.0)], commit="def", date="later")))
        self.assertFalse(merge.same_counts(a, shard([("legal", 4, 2.5)])))
        self.assertFalse(merge.same_counts(a, shard([("legal", 4, 2.0), ("blob", 4, 1.0)])))

    def test_cli_same_exit_code(self):
        with tempfile.TemporaryDirectory() as d:
            paths = []
            for n, i in enumerate((2.0, 2.0, 3.0)):
                p = os.path.join(d, f"{n}.json")
                with open(p, "w") as f:
                    json.dump(shard([("legal", 4, i)]), f)
                paths.append(p)
            self.assertEqual(merge.main(["--same", paths[0], paths[1]]), 0)
            self.assertEqual(merge.main(["--same", paths[0], paths[2]]), 1)

    def test_cli_writes_the_merged_run(self):
        with tempfile.TemporaryDirectory() as d:
            paths = []
            for n, rows in enumerate([[("legal", 4, 2.0)], [("blob", 4, 3.0)]]):
                p = os.path.join(d, f"s{n}.json")
                json.dump(shard(rows), open(p, "w"))
                paths.append(p)
            base = os.path.join(d, "base.json")
            json.dump(shard([("blob", 4, 1.0), ("legal", 4, 1.0)]), open(base, "w"))
            out = os.path.join(d, "merged.json")
            self.assertEqual(merge.main([out, *paths, "--expect", base]), 0)
            self.assertEqual([merge.key(r) for r in json.load(open(out))["results"]], ["blob@4", "legal@4"])
            self.assertEqual(merge.main([out, paths[0], "--expect", base]), 1)


class NoCacheSim(unittest.TestCase):
    """The bot's shards run `run.py --no-cache-sim`: rows carry no d1_misses/ll_misses; the page prints '-'."""

    def test_rows_without_miss_columns_merge_and_render(self):
        import copy
        import page  # noqa: E402
        a = shard([("legal", 4, 2.0)])
        b = shard([("transition", 4, 1.0)])
        doc = merge.merge([a, b], ["transition@4", "legal@4"])
        for r in doc["results"]:
            self.assertNotIn("d1_misses", r)
        with open(page.BASELINE) as fh:
            base = copy.deepcopy(json.load(fh))
        for r in base["results"]:
            r.pop("d1_misses", None)
            r.pop("ll_misses", None)
        out = "\n".join(page.results_sections(base))
        row = next(ln for ln in out.splitlines() if ln.startswith("| `transition`"))
        self.assertTrue(row.rstrip().endswith("| - | - | %s |" % row.rsplit("|", 2)[1].strip()), row)


if __name__ == "__main__":
    unittest.main()
