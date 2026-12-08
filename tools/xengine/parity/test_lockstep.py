"""Tests for tools/xengine/parity/lockstep.py with two fake drivers (no engine runs).

    python3 -m unittest tools/xengine/parity/test_lockstep.py
"""
import contextlib
import hashlib
import io
import json
import os
import stat
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
if HERE not in sys.path:
    sys.path.insert(0, HERE)
import lockstep  # noqa: E402

# The fake leader writes one S, D and E record per game of its seed list; the fake follower copies the
# leader's script under its own header, except that a seed listed in FAKE_DIVERGE gets another
# projection, and writes a lockstep log of one `match` per decision. FAKE_FAIL makes either one exit 3.
FAKE = r'''#!/usr/bin/env python3
import os, sys
args = sys.argv[1:]
def flag(name):
    return args[args.index(name) + 1]
leader = "--trace" in args
me = "gaussian" if leader else "gorge"
if os.environ.get("FAKE_FAIL") == me:
    sys.exit(3)
seeds = [int(s) for s in open(flag("--seed-list" if leader else "-seed-list")).read().split()]
head = f"# engine={me} commit=c policy=canon-fixed view=masked start={'a' * 64} seats=2\n"
if leader:
    with open(flag("--trace"), "w") as f:
        f.write(head)
        for g, s in enumerate(seeds):
            f.write(f"S\t{g}\t0\t{s:016x}\nD\t{g}\t0\t0\t0\t{'0' * 16}\t2\t{'1' * 16}\t0\t{'0' * 15}1\n")
            f.write(f"E\t{g}\t0\t3\t1\t5\t4\n")
    sys.exit(0)
diverge = {int(s) for s in os.environ.get("FAKE_DIVERGE", "").split()}
lines = open(flag("-script")).read().splitlines()[1:]
with open(flag("-trace"), "w") as f:
    f.write(head)
    for ln in lines:
        w = ln.split("\t")
        if w[0] == "S" and seeds[int(w[1])] in diverge:
            w[3] = "f" * 16
        f.write("\t".join(w) + "\n")
n = sum(1 for ln in lines if ln.startswith("D"))
open(flag("-lslog"), "w").write(f"C\tmatch\t{n}\nC\telided\t7\n")
'''


def _write(path, text, mode=None):
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)
    if mode:
        os.chmod(path, mode)


class Lockstep(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        t = self.tmp.name
        self.fake = os.path.join(t, "fake.py")
        _write(self.fake, FAKE, stat.S_IRWXU)
        self.decks = os.path.join(t, "decks")
        tables = []
        for pair in ("p00", "p01"):
            os.makedirs(os.path.join(self.decks, pair))
            digests = []
            for name in ("a-X.txt", "b-Y.txt"):
                body = f"deck {pair} {name}\n"
                _write(os.path.join(self.decks, pair, name), body)
                digests.append(f'"{name}" = "{hashlib.sha256(body.encode()).hexdigest()}"')
            tables.append(f'[[pair]]\nid = "{pair}"\ndecks = {{ {", ".join(digests)} }}\n')
        self.corpus = os.path.join(t, "corpus.toml")
        _write(self.corpus, 'name = "tiny"\nseats = 2\ngames_per_pair = 3\npolicies = ["canon-fixed"]\n\n'
               + "\n".join(tables))
        self.out = os.path.join(t, "out")

    def run_tool(self, *extra, env=None):
        old = dict(os.environ)
        os.environ.update(env or {})
        try:
            buf, err = io.StringIO(), io.StringIO()
            with contextlib.redirect_stdout(buf), contextlib.redirect_stderr(err):
                rc = lockstep.main(["run", "--corpus", self.corpus, "--decks", self.decks, "--gx", self.fake,
                                    "--gorge", self.fake, "--cards", self.decks, "--out", self.out,
                                    "--commit", "abc", "--date", "2026-12-08T00:00:00Z", *extra])
        finally:
            os.environ.clear()
            os.environ.update(old)
        return rc, buf.getvalue(), err.getvalue()

    def doc(self):
        with open(os.path.join(self.out, "parity-canon-fixed.json"), encoding="utf-8") as f:
            return json.load(f)

    def test_pairs_play_disjoint_seed_blocks(self):
        corpus = lockstep.load_corpus(self.corpus)
        self.assertEqual([lockstep.seeds(corpus, i) for i in (0, 1)], [[1, 2, 3], [4, 5, 6]])

    def test_identical_run_counts_every_game_and_decision(self):
        rc, out, _ = self.run_tool()
        self.assertEqual(rc, 0)
        self.assertEqual(out.strip(), "canon-fixed: 6 of 6 games identical (100.0%); compared 6; "
                                      "decisions matched 6 of 6")
        with open(os.path.join(self.out, "summary.json"), encoding="utf-8") as f:
            got = json.load(f)
        self.assertEqual(got["all"], {"games_compared": 6, "identical": 6, "games_excluded": 0})
        self.assertEqual(got["engines"], ["gaussian", "gorge"])

    def test_a_divergence_names_its_pair_and_class(self):
        rc, out, _ = self.run_tool(env={"FAKE_DIVERGE": "5"})
        self.assertEqual(rc, 0)
        doc = self.doc()
        self.assertEqual(doc["all"]["identical"], 5)
        self.assertEqual(doc["all"]["class_histogram"], {"start": 1})
        self.assertEqual([(d["pair"], d["game"]) for d in doc["first_differences"]], [("p01", 1)])
        self.assertIn("5 of 6 games identical (83.3%)", out)

    def test_a_failed_driver_counts_its_games_against_the_headline(self):
        rc, out, _ = self.run_tool(env={"FAKE_FAIL": "gorge"})
        self.assertEqual(rc, 0)
        doc = self.doc()
        self.assertEqual(doc["all"]["games_excluded"], 6)
        self.assertEqual(doc["all"]["excluded_by_reason"], {"driver-failed": 6})
        self.assertEqual(doc["failed"], [{"pair": "p00", "why": "gorge 3"}, {"pair": "p01", "why": "gorge 3"}])
        self.assertIn("0 of 6 games identical (0.0%)", out)

    def test_a_changed_deck_stops_the_run_before_any_game(self):
        _write(os.path.join(self.decks, "p01", "b-Y.txt"), "another deck\n")
        rc, _, err = self.run_tool()
        self.assertEqual(rc, 2)
        self.assertIn("p01/b-Y.txt", err)
        self.assertFalse(os.path.exists(os.path.join(self.out, "p00")))

    def test_publish_writes_the_summary_twice(self):
        pub = os.path.join(self.tmp.name, "parity-latest.json")
        self.run_tool("--publish", pub)
        with open(pub, encoding="utf-8") as a, open(os.path.join(self.out, "summary.json"), encoding="utf-8") as b:
            self.assertEqual(a.read(), b.read())

    def test_corpus_refuses_four_seats_and_unknown_policies(self):
        for bad in ('seats = 4\ngames_per_pair = 1\n', 'seats = 2\ngames_per_pair = 0\n',
                    'seats = 2\ngames_per_pair = 1\npolicies = ["fixed"]\n'):
            _write(self.corpus, bad + '[[pair]]\nid = "p00"\ndecks = { "a" = "x", "b" = "y" }\n')
            with self.assertRaises(lockstep.CorpusError):
                lockstep.load_corpus(self.corpus)

    def test_the_committed_corpus_loads(self):
        corpus = lockstep.load_corpus(os.path.join(HERE, "corpus", "pairs15.toml"))
        self.assertEqual((len(corpus["pairs"]), corpus["games_per_pair"]), (15, 8))


if __name__ == "__main__":
    unittest.main()
