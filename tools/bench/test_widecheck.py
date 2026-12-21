"""Fixture tests for tools/bench/widecheck.py: the corpus, the run files, the comparison and its flags, the
per-deck table and its page, with no binary and no card data.

  python3 -I tools/bench/test_widecheck.py
"""

import io
import json
import os
import sys
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import widecheck as W  # noqa: E402


def g(key, instr, dec=1000, h="h", group="mirror", deck="001"):
    table, order, seed = key.split("/")
    return {"key": key, "table": table, "decks": [deck] * 4, "order": order, "seat0": "hbot", "group": group,
            "process": instr + 10, "instr": instr,
            "rows": [{"seed": int(seed.split("-")[0]), "decisions": dec, "turns": 40, "hash": h, "outcome": "ended"}]}


def data(*games, setup=None, errors=()):
    return {"games": list(games), "setup": setup or {"m001/0123/hbot": 100}, "errors": list(errors)}


class Corpus(unittest.TestCase):
    def test_pr_corpus_is_wide_and_fixed(self):
        items = W.corpus("pr")
        self.assertEqual(len(items), 12 * 16 + 6 * 4 * 4 + 12)
        self.assertEqual(len({i["key"] for i in items}), len(items))
        self.assertEqual(items, W.corpus("pr"))
        self.assertTrue(all(i["seeds"][0] == i["seeds"][1] for i in items))
        # every deck sits in two mixed pods
        for d in W.DECKS:
            self.assertEqual(sum(d in p for p in W.PODS), 2, d)
        setups = W.setup_items(items)
        self.assertEqual(len(setups), 12 + 6 * 4 + 12)
        self.assertTrue(all(s["cap"] == 0 for s in setups))

    def test_daily_blocks_cover_the_seeds(self):
        items = W.corpus("daily", 50)
        for d in W.DECKS:
            mine = [i["seeds"] for i in items if i["table"] == f"m{d}"]
            self.assertEqual(mine, [[1, 20], [21, 40], [41, 50]])

    def test_runfile(self):
        it = W.corpus("pr")[-1]
        text = W.runfile(it, "x.jsonl")
        self.assertIn('policy = "search"', text)
        self.assertIn("sims = 16", text)
        self.assertEqual(text.count("[[seat]]"), 4)
        self.assertIn("cap = 20000", text)
        self.assertIn("cap = 0", W.runfile(W.setup_items([it])[0], "x.jsonl"))
        self.assertEqual(W.runfile(W.corpus("pr")[0], "x.jsonl").count("[[seat]]"), 1)

    def test_committed_lists_are_ids_only(self):
        with tempfile.TemporaryDirectory() as d:
            digest = W.lists_dir(d)
            self.assertEqual(len(digest), 16)
            for deck in W.DECKS:
                with open(os.path.join(d, f"{deck}.ids.tsv")) as f:
                    for line in f:
                        count, oid, section = line.rstrip("\n").split("\t")
                        self.assertTrue(count.isdigit())
                        self.assertRegex(oid, r"^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$")
                        self.assertIn(section, ("commander", "deck", "main"))

    def test_perf_count(self):
        self.assertEqual(W.instructions("155003,,instructions:u,2704,100.00,,\n"), 155003)
        self.assertEqual(W.instructions("5,,cpu_core/instructions:u/,1,100,,\n7,,cpu_atom/instructions:u/,1,100,,\n"), 12)
        self.assertIsNone(W.instructions("<not counted>,,instructions:u"))


class Compare(unittest.TestCase):
    def test_quiet_on_equal_counts(self):
        base = data(g("m001/0123/1", 1000), g("m002/0123/1", 2000, deck="002"))
        lines, flags = W.compare(base, json.loads(json.dumps(base)))
        self.assertEqual(flags, [])
        self.assertIn("corpus +0.00%", lines[0])

    def test_total_deck_and_game_flags(self):
        base = data(*[g(f"m001/0123/{s}", 1000) for s in range(1, 5)], g("m002/0123/1", 4000, deck="002"))
        head = data(*[g(f"m001/0123/{s}", 1300 if s == 1 else 1000) for s in range(1, 5)], g("m002/0123/1", 4000, deck="002"))
        _, flags = W.compare(base, head)
        text = "\n".join(flags)
        self.assertIn("game m001/0123/1 +30.00%", text)
        self.assertIn("deck 001: +7.50%", "\n".join(W.compare(base, head)[0]))
        self.assertIn("corpus total +3.75%", text)
        self.assertNotIn("deck 001", text)  # +7.5% is under the deck line

    def test_changed_play_compares_per_decision(self):
        base = data(g("m001/0123/1", 1000, dec=1000, h="a"))
        head = data(g("m001/0123/1", 1300, dec=1300, h="b"))  # longer game, same cost per decision
        lines, flags = W.compare(base, head)
        self.assertEqual(flags, [])
        self.assertIn("1 with changed play", lines[0])
        head = data(g("m001/0123/1", 1400, dec=1000, h="b"))  # changed play +40% per decision: no game flag
        _, flags = W.compare(base, head)
        self.assertFalse(any(f.startswith("game") for f in flags))
        self.assertTrue(any(f.startswith("deck 001 +40.00%") for f in flags))

    def test_worst_games_name_the_replay(self):
        base = data(g("m001/0123/1", 1000), g("m001/0123/2", 1000))
        head = data(g("m001/0123/1", 1010), g("m001/0123/2", 1000))
        lines, _ = W.compare(base, head, "/x/play")
        worst = [x for x in lines if "replay m001/0123/1 --bin /x/play" in x]
        self.assertEqual(len(worst), 1)
        self.assertIn("+1.00% same play", worst[0])

    def test_errors_and_nothing_compared_flag(self):
        base = data(g("m001/0123/1", 1000))
        head = data(g("m001/0123/1", 1000), errors=[{"key": "p1/0123/1", "error": "panic"}])
        self.assertTrue(any(f.startswith("error p1/0123/1") for f in W.compare(base, head)[1]))
        self.assertEqual(W.compare(base, data())[1], ["nothing compared"])

    def test_report_only_never_fails(self):
        out = io.StringIO()
        with redirect_stdout(out):
            self.assertEqual(W.report(["x"], ["corpus total +9%"], blocking=False), 0)
            self.assertEqual(W.report(["x"], ["corpus total +9%"], blocking=True), 1)
            self.assertEqual(W.report(["x"], [], blocking=True), 0)
        self.assertIn("widecheck: FLAG corpus total +9%", out.getvalue())
        self.assertIn("widecheck: QUIET", out.getvalue())


class Daily(unittest.TestCase):
    def table(self):
        games = []
        for i, d in enumerate(W.DECKS):
            cost = 100_000 * (8 if d == "117" else 1 + i / 100)
            games.append(g(f"m{d}/0123/1-20", int(cost * 1000), dec=1000, deck=d))
        return W.deck_table({"games": games, "standins": {"117": 20}})

    def test_outlier_flag_and_driver(self):
        rows = self.table()
        self.assertTrue(rows["117"]["flag"])
        self.assertEqual(rows["117"]["driver"], "cost per decision")
        self.assertFalse(any(r["flag"] for d, r in rows.items() if d != "117"))
        self.assertAlmostEqual(statistics_median([r["per_decision_x"] for r in rows.values()]), 1.0)

    def test_page_and_history(self):
        rows = self.table()
        meta = {"commit": "abc", "date": "2026-12-21", "seeds": 20, "lists": "x"}
        with tempfile.TemporaryDirectory() as d:
            page, dat = os.path.join(d, "p.md"), os.path.join(d, "d.json")
            with open(page, "w") as f:
                f.write("# t\n<!-- deck-cost:begin (generated) -->\nold\n<!-- deck-cost:end -->\ntail\n")
            W.write_daily(rows, meta, dat, page)
            W.write_daily(rows, meta, dat, page)  # the same day replaces its run
            with open(page) as f:
                text = f.read()
            self.assertNotIn("old", text)
            self.assertIn("| 117 | 20 | 1 | 0 | 0 |", text)
            self.assertIn("yes: cost per decision", text)
            self.assertTrue(text.endswith("<!-- deck-cost:end -->\ntail\n"))
            with open(dat) as f:
                self.assertEqual(len(json.load(f)["runs"]), 1)


class Due(unittest.TestCase):
    def test_first_run_after_eight_each_day(self):
        import time
        with tempfile.TemporaryDirectory() as d:
            f = os.path.join(d, "deck-cost.json")
            at = lambda h, day=21: time.strptime(f"2026-12-{day} {h:02d}", "%Y-%m-%d %H")  # noqa: E731
            self.assertFalse(W.due(f, at(7)))
            self.assertTrue(W.due(f, at(8)))  # no file yet
            with open(f, "w") as fh:
                json.dump({"runs": [{"date": "2026-12-21"}]}, fh)
            self.assertFalse(W.due(f, at(16)))
            self.assertTrue(W.due(f, at(10, day=22)))
            self.assertFalse(W.due(f, at(0, day=22)))


class Split(unittest.TestCase):
    def test_capped_game_leaves_its_block(self):
        block = g("m001/0123/1-20", 5000)
        block["rows"] = [{"seed": 1, "decisions": 10, "turns": 2, "hash": "a", "outcome": "ended"},
                         {"seed": 2, "decisions": 20000, "turns": 90, "hash": "b", "outcome": "deccap"}]
        alone = {"seed": 2, "decisions": 20000, "turns": 90, "hash": "b", "outcome": "deccap"}
        real = W.play_one
        W.play_one = lambda binary, it, work, env: (it, 4100, [alone], {}, None)
        try:
            W.split_out("play", [block], {("m001", "0123", "hbot"): 100}, ".", {}, 1)
        finally:
            W.play_one = real
        self.assertEqual(block["instr"], 1000)
        self.assertEqual([r["seed"] for r in block["rows"]], [1])
        self.assertEqual(block["out"][0]["outcome"], "deccap")
        rows = W.deck_table({"games": [block]})
        self.assertEqual((rows["001"]["games"], rows["001"]["capped"], rows["001"]["broken"]), (1, 1, 0))

    def test_newly_broken_game_flags(self):
        base = data(g("m001/0123/1", 1000))
        head = data(g("m001/0123/1", 1000, h="x"))
        head["games"][0]["rows"][0]["outcome"] = "panic"
        self.assertTrue(any(f.startswith("broken m001/0123/1 now ends in panic") for f in W.compare(base, head)[1]))


class Refusal(unittest.TestCase):
    def test_no_binary_is_not_a_pass(self):
        err = io.StringIO()
        with redirect_stderr(err):
            self.assertEqual(W.main(["run", "--bin", "/nonexistent/play", "--out", tempfile.gettempdir()]), 2)
        self.assertIn("Nothing was measured", err.getvalue())


def statistics_median(xs):
    xs = sorted(xs)
    n = len(xs)
    return xs[n // 2] if n % 2 else (xs[n // 2 - 1] + xs[n // 2]) / 2


if __name__ == "__main__":
    unittest.main()
