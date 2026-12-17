"""Tests for tools/xengine/parity/summary.py over literal `compare` docs.

    python3 -I tools/xengine/parity/test_summary.py
"""
import contextlib
import io
import json
import os
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
if HERE not in sys.path:
    sys.path.insert(0, HERE)
import summary  # noqa: E402

FIXED = {"schema": 1, "engines": ["gaussian", "gorge"], "pairs": {"x~y": {"games_compared": 99}},
         "all": {"games_compared": 20, "identical": 14, "games_excluded": 2}, "per_engine": {"gaussian": {}}}
HEUR = {"engines": ["gaussian", "gorge", "dirac"], "all": {"games_compared": 10, "identical": 4, "games_excluded": 0}}


class Summarize(unittest.TestCase):
    def test_counts_only_and_all_is_the_first_policy(self):
        got = summary.summarize([("canon-fixed", FIXED), ("canon-heuristic", HEUR)], "c" * 40, "2026-12-06T10:00:00Z")
        self.assertEqual(got, {
            "schema": 1, "date": "2026-12-06T10:00:00Z", "commit": "c" * 40,
            "engines": ["gaussian", "gorge", "dirac"],
            "policies": {"canon-fixed": {"compared": 20, "identical": 14, "excluded": 2},
                         "canon-heuristic": {"compared": 10, "identical": 4, "excluded": 0}},
            "all": {"games_compared": 20, "identical": 14, "games_excluded": 2}})

    def test_left_out_payable_is_its_own_count_when_present(self):
        doc = {"engines": ["gaussian"], "all": {"games_compared": 5, "identical": 1, "games_excluded": 0,
                                                 "left_out_payable_at_divergence": 2}}
        got = summary.summarize([("canon-fixed", doc), ("canon-heuristic", HEUR)], "c", "d")
        self.assertEqual(got["policies"]["canon-fixed"]["left_out_payable"], 2)
        self.assertEqual(got["all"], {"games_compared": 5, "identical": 1, "games_excluded": 0, "left_out_payable": 2})
        self.assertNotIn("left_out_payable", got["policies"]["canon-heuristic"])

    def test_policy_picks_the_all_block(self):
        got = summary.summarize([("canon-fixed", FIXED), ("canon-heuristic", HEUR)], "c", "d", "canon-heuristic")
        self.assertEqual(got["all"], {"games_compared": 10, "identical": 4, "games_excluded": 0})
        with self.assertRaises(ValueError):
            summary.summarize([("canon-fixed", FIXED)], "c", "d", "canon-random")

    def test_a_doc_without_counts_is_refused(self):
        for bad in ({}, {"all": {}}, {"all": {"games_compared": 3, "identical": 4, "games_excluded": 0}},
                    {"all": {"games_compared": "3", "identical": 1, "games_excluded": 0}}):
            with self.assertRaises(ValueError):
                summary.summarize([("p", bad)], "c", "d")
        with self.assertRaises(ValueError):
            summary.summarize([], "c", "d")
        with self.assertRaises(ValueError):
            summary.summarize([("p", FIXED), ("p", FIXED)], "c", "d")

    def test_policy_name_from_the_file_name(self):
        self.assertEqual(summary.policy_name("out/parity-fixed.json"), "canon-fixed")
        self.assertEqual(summary.policy_name("odd.json"), "odd")


class Cli(unittest.TestCase):
    def test_writes_the_file(self):
        with tempfile.TemporaryDirectory() as d:
            src, out = os.path.join(d, "parity-fixed.json"), os.path.join(d, "sub", "parity-latest.json")
            with open(src, "w") as f:
                json.dump(FIXED, f)
            with contextlib.redirect_stdout(io.StringIO()):
                rc = summary.main(["--parity", src, "--commit", "c" * 40, "--date", "2026-12-06", "--out", out])
            self.assertEqual(rc, 0)
            with open(out) as f:
                doc = json.load(f)
            self.assertEqual(list(doc["policies"]), ["canon-fixed"])
            self.assertNotIn("pairs", doc)
            self.assertNotIn("per_engine", doc)

    def test_a_missing_file_fails(self):
        with contextlib.redirect_stdout(io.StringIO()):
            rc = summary.main(["--parity", "/nonexistent/p.json", "--commit", "c", "--date", "d", "--out", "/nonexistent/o"])
        self.assertEqual(rc, 1)


if __name__ == "__main__":
    unittest.main()
