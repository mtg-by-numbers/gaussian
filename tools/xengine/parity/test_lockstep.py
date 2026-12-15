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
# projection, a seed listed in FAKE_EXCLUDE gets an `X unencodable fake stop` after its first sync point,
# and writes a lockstep log of one `match` per decision. FAKE_FAIL makes either one exit 3.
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
exclude = {int(s) for s in os.environ.get("FAKE_EXCLUDE", "").split()}
lines = open(flag("-script")).read().splitlines()[1:]
with open(flag("-trace"), "w") as f:
    f.write(head)
    for ln in lines:
        w = ln.split("\t")
        if w[0] == "S" and seeds[int(w[1])] in diverge:
            w[3] = "f" * 16
        f.write("\t".join(w) + "\n")
        if w[0] == "S" and seeds[int(w[1])] in exclude:
            f.write(f"X\t{w[1]}\t0\tunencodable\tfake stop\n")
n = sum(1 for ln in lines if ln.startswith("D"))
open(flag("-lslog"), "w").write(f"C\tmatch\t{n}\nC\telided\t7\n")
'''


def _write(path, text, mode=None):
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)
    if mode:
        os.chmod(path, mode)


class Run(unittest.TestCase):
    """A tiny corpus of two pairs, three games each, played by the fake drivers."""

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


class Lockstep(Run):
    def test_pairs_play_disjoint_seed_blocks(self):
        corpus = lockstep.load_corpus(self.corpus)
        self.assertEqual([lockstep.seeds(corpus, i) for i in (0, 1)], [[1, 2, 3], [4, 5, 6]])

    def test_identical_run_counts_every_game_and_decision(self):
        rc, out, _ = self.run_tool()
        self.assertEqual(rc, 0)
        self.assertEqual(out.splitlines()[0], "canon-fixed: 6 of 6 games identical (100.0%); compared 6; "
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

    def test_corpus_refuses_other_seat_counts_and_unknown_policies(self):
        for bad in ('seats = 3\ngames_per_pair = 1\n', 'seats = 2\ngames_per_pair = 0\n',
                    'seats = 2\ngames_per_pair = 1\npolicies = ["fixed"]\n'):
            _write(self.corpus, bad + '[[pair]]\nid = "p00"\ndecks = { "a" = "x", "b" = "y" }\n')
            with self.assertRaises(lockstep.CorpusError):
                lockstep.load_corpus(self.corpus)

    def test_the_committed_corpus_loads(self):
        corpus = lockstep.load_corpus(os.path.join(HERE, "corpus", "pairs15.toml"))
        self.assertEqual((len(corpus["pairs"]), corpus["games_per_pair"]), (15, 8))


    def test_the_committed_pod_corpus_loads(self):
        corpus = lockstep.load_corpus(os.path.join(HERE, "corpus", "pods4.toml"))
        self.assertEqual((corpus["seats"], len(corpus["pairs"]), corpus["games_per_pair"]), (4, 1, 120))
        self.assertEqual(len(corpus["pairs"][0]["decks"]), 4)

    def test_two_seat_commands_are_unchanged(self):
        self.assertEqual(lockstep.leader_cmd("gx", "d", 8, "canon-fixed")[1:3], ["--seats", "2"])
        self.assertEqual(lockstep.follower_cmd("g", "c", "d", 8, "canon-fixed")[3:5], ["-pair", "pair-common"])

    def test_four_seat_commands_seat_four_and_follow_as_the_pod_pair(self):
        self.assertEqual(lockstep.leader_cmd("gx", "d", 8, "canon-fixed", 4)[1:3], ["--seats", "4"])
        f = lockstep.follower_cmd("g", "c", "d", 8, "canon-fixed", 4)
        self.assertEqual(f[3:5], ["-pair", "fdc-common"])
        self.assertEqual(f[f.index("-start") + 1], "start.jsonl")


class Pods(Run):
    """The same fake drivers over a corpus of one four-deck pod."""

    def setUp(self):
        super().setUp()
        os.makedirs(os.path.join(self.decks, "q00"))
        digests = []
        for name in ("a.txt", "b.txt", "c.txt", "d.txt"):
            body = f"pod q00 {name}\n"
            _write(os.path.join(self.decks, "q00", name), body)
            digests.append(f'"{name}" = "{hashlib.sha256(body.encode()).hexdigest()}"')
        _write(self.corpus, 'name = "tiny4"\nseats = 4\ngames_per_pair = 3\npolicies = ["canon-fixed"]\n\n'
               f'[[pod]]\nid = "q00"\ndecks = {{ {", ".join(digests)} }}\n')

    def test_a_pod_plays_its_games_and_counts_them(self):
        rc, out, _ = self.run_tool()
        self.assertEqual(rc, 0)
        self.assertIn("canon-fixed: 3 of 3 games identical (100.0%)", out.splitlines()[0])
        self.assertTrue(os.path.isfile(os.path.join(self.out, "q00", "canon-fixed", "gaussian.trace")))

    def test_a_pod_needs_four_decks_and_a_pair_needs_two(self):
        _write(self.corpus, 'seats = 4\ngames_per_pair = 1\n[[pod]]\nid = "q"\ndecks = { "a" = "x", "b" = "y" }\n')
        with self.assertRaises(lockstep.CorpusError):
            lockstep.load_corpus(self.corpus)
        _write(self.corpus, 'seats = 4\ngames_per_pair = 1\n[[pair]]\nid = "q"\ndecks = { "a" = "x", "b" = "y" }\n')
        with self.assertRaises(lockstep.CorpusError):
            lockstep.load_corpus(self.corpus)

    def test_digest_prints_pod_tables_for_four_seats(self):
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            lockstep.main(["digest", "--decks", os.path.join(self.decks), "--seats", "4"])
        self.assertIn("[[pod]]\nid = \"q00\"", buf.getvalue())
        self.assertIn("[[pod]]\nid = \"p00\"", buf.getvalue())


# A known-classes table: the fake follower's one sub-class (start:projection_hash) and one that never occurs.
KNOWN = ("class\tfields\tissue\trule\towner\tnote\tcorpus\n"
         "start\tprojection_hash\t#1\t\tadapter\tthe fake's start projection\ttiny\n"
         "options\toptions_hash\t#2\t\tgorge\tnever in a fake run\ttiny\n")


class Standing(Run):
    """The standing run's known-class report, stale rows and drop alert (standing.py, X3 and X7)."""

    def setUp(self):
        super().setUp()
        self.known = os.path.join(self.tmp.name, "known.tsv")
        _write(self.known, KNOWN)
        self.pub = os.path.join(self.tmp.name, "parity-latest.json")

    def standing(self, previous=None, known=None, env=None):
        if previous is not None:
            _write(self.pub, json.dumps(previous))
        rc, out, _ = self.run_tool("--publish", self.pub, "--known", known or self.known, env=env)
        with open(self.pub, encoding="utf-8") as f:
            return rc, out, json.load(f)

    def test_a_known_row_never_changes_the_counts(self):
        empty = os.path.join(self.tmp.name, "empty.tsv")
        _write(empty, "")
        _, out_none, none = self.standing(known=empty, env={"FAKE_DIVERGE": "2 5"})
        _, out_known, known = self.standing(env={"FAKE_DIVERGE": "2 5"})
        self.assertIn("classes: 2 unexplained first differences, 0 known", out_none)
        self.assertIn("classes: 0 unexplained first differences, 2 known", out_known)
        for k in ("all", "policies"):
            self.assertEqual(none[k], known[k])
        self.assertEqual(known["all"], {"games_compared": 6, "identical": 4, "games_excluded": 0})

    def test_unexplained_sub_classes_print_before_stale_rows(self):
        only = os.path.join(self.tmp.name, "only.tsv")
        _write(only, KNOWN.splitlines(True)[0] + KNOWN.splitlines(True)[2])
        rc, out, got = self.standing(known=only, env={"FAKE_DIVERGE": "5"})
        lines = out.splitlines()
        self.assertEqual(rc, 0)
        self.assertEqual(lines[2:4], ["   unexplained start:projection_hash 1",
                                      "   stale, remove me: options options_hash (matched nothing for 1 of 3 runs)"])
        self.assertEqual(got["all"]["identical"], 5)

    def test_a_stale_row_counts_runs_and_fails_at_the_limit(self):
        rc, out, got = self.standing(env={"FAKE_DIVERGE": "5"})
        self.assertEqual((rc, got["stale_runs"], got["corpus"]), (0, {"options options_hash": 1}, "tiny"))
        self.assertNotIn("PARITY", out)
        rc, out, got = self.standing(env={"FAKE_DIVERGE": "5"})
        self.assertEqual((rc, got["stale_runs"]), (0, {"options options_hash": 2}))
        rc, out, got = self.standing(env={"FAKE_DIVERGE": "5"})
        self.assertEqual((rc, got["stale_runs"]), (lockstep.ALERT, {"options options_hash": 3}))
        self.assertIn("PARITY STALE options options_hash: matched nothing for 3 standing runs", out)
        self.assertEqual(got["all"], {"games_compared": 6, "identical": 5, "games_excluded": 0})

    def test_a_row_from_another_corpus_is_never_stale(self):
        other = os.path.join(self.tmp.name, "other.tsv")
        _write(other, KNOWN.replace("\ttiny\n", "\tresults-1204c\n"))
        prev = {"corpus": "tiny", "stale_runs": {"options options_hash": 2}}
        rc, out, got = self.standing(prev, known=other, env={"FAKE_DIVERGE": "5"})
        self.assertEqual((rc, got["stale_runs"]), (0, {}))
        self.assertIn("classes: 1 unexplained first differences, 0 known, 0 known rows stale", out)
        self.assertNotIn("PARITY", out)

    def test_a_row_that_matches_again_is_no_longer_stale(self):
        prev = {"corpus": "tiny", "stale_runs": {"start projection_hash": 2, "options options_hash": 1}}
        _, _, got = self.standing(prev, env={"FAKE_DIVERGE": "5"})
        self.assertEqual(got["stale_runs"], {"options options_hash": 2})

    def test_a_failed_driver_holds_the_stale_counts(self):
        prev = {"corpus": "tiny", "stale_runs": {"start projection_hash": 2, "options options_hash": 2}}
        rc, out, got = self.standing(prev, env={"FAKE_FAIL": "gorge"})
        self.assertEqual((rc, got["stale_runs"]), (0, prev["stale_runs"]))
        self.assertIn("(a driver failed: stale counts held)", out)
        self.assertEqual(got["all"], {"games_compared": 0, "identical": 0, "games_excluded": 6})

    def test_an_exclusion_row_names_the_cause_and_the_game_stays_out(self):
        # #3437: an excluded game is a sub-class by reason and X detail, known by a row and never
        # compared; with no row it is unexplained.
        rows = os.path.join(self.tmp.name, "excl.tsv")
        _write(rows, KNOWN + "unencodable\tfake*\t#3\t\tgorge\tthe fake's stop\ttiny\n")
        rc, out, got = self.standing(known=rows, env={"FAKE_EXCLUDE": "5"})
        self.assertEqual(rc, 0)
        self.assertIn("classes: 0 unexplained first differences, 1 known", out)
        self.assertEqual(got["all"], {"games_compared": 5, "identical": 5, "games_excluded": 1})
        _, out, _ = self.standing(env={"FAKE_EXCLUDE": "5"})
        self.assertIn("   unexplained unencodable:fake stop 1", out.splitlines())

    def test_a_drop_of_more_than_two_identical_games_alerts(self):
        prev = {"corpus": "tiny", "commit": "c0", "policies": {"canon-fixed": {"compared": 6, "identical": 6, "excluded": 0}}}
        rc, out, got = self.standing(prev, env={"FAKE_DIVERGE": "1 2"})
        self.assertEqual(rc, 0)
        self.assertNotIn("PARITY DROP", out)
        _write(self.pub, json.dumps(prev))
        rc, out, got = self.standing(env={"FAKE_DIVERGE": "1 2 3"})
        self.assertEqual(rc, lockstep.ALERT)
        self.assertIn("PARITY DROP canon-fixed: 6 -> 3 of 6 games identical (-3, limit 2) since c0", out)
        self.assertEqual(got["all"]["identical"], 3)  # the lower number is still published

    def test_another_corpus_is_never_a_drop(self):
        prev = {"corpus": "other", "policies": {"canon-fixed": {"compared": 6, "identical": 6, "excluded": 0}}}
        rc, out, _ = self.standing(prev, env={"FAKE_DIVERGE": "1 2 3 4"})
        self.assertEqual(rc, 0)
        self.assertNotIn("PARITY DROP", out)


if __name__ == "__main__":
    unittest.main()
