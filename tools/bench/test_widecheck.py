"""Fixture tests for tools/bench/widecheck.py: the corpus, the run files, the comparison and its flags, the
per-deck table and its page, with no binary and no card data.

  python3 -I tools/bench/test_widecheck.py
"""

import io
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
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
        lines, flags, adv = W.compare(base, json.loads(json.dumps(base)))
        self.assertEqual((flags, adv), ([], []))
        self.assertIn("corpus +0.00%", lines[0])

    def test_total_deck_and_game_flags(self):
        base = data(*[g(f"m001/0123/{s}", 1000) for s in range(1, 5)], g("m002/0123/1", 4000, deck="002"))
        head = data(*[g(f"m001/0123/{s}", 1300 if s == 1 else 1000) for s in range(1, 5)], g("m002/0123/1", 4000, deck="002"))
        lines, flags, adv = W.compare(base, head)
        text = "\n".join(flags)
        self.assertNotIn("game m001/0123/1", text)  # a single game is a pointer, never a flag
        self.assertIn("1 games rose over +25% with the same play (pointers, never a flag", "\n".join(adv))
        self.assertIn("m001/0123/1 +30.00%", "\n".join(adv))
        self.assertIn("deck 001: +7.50%", "\n".join(lines))
        self.assertIn("corpus total +3.75%", text)
        self.assertNotIn("deck 001", text)  # +7.5% is under the deck line

    def test_changed_play_is_advisory_never_a_flag(self):
        base = data(g("m001/0123/1", 1000, dec=1000, h="a"), g("m001/0123/2", 1000))
        head = data(g("m001/0123/1", 1400, dec=1000, h="b"), g("m001/0123/2", 1000))  # +40% per decision
        lines, flags, adv = W.compare(base, head)
        self.assertEqual(flags, [])
        self.assertIn("corpus +0.00% over the 1 games whose play is the same (1 changed play)", lines[0])
        self.assertTrue(any("play changed in 1 games: +40.00% per decision" in a for a in adv))
        lines, flags, adv = W.compare(data(g("m001/0123/1", 1000, h="a")), data(g("m001/0123/1", 5000, h="b")))
        self.assertEqual(flags, [])
        self.assertTrue(any("deck 001: play changed in all its 1 mirror games" in a for a in adv))

    def test_worst_games_name_the_replay(self):
        base = data(g("m001/0123/1", 1000), g("m001/0123/2", 1000))
        head = data(g("m001/0123/1", 1010), g("m001/0123/2", 1000))
        lines, _, _ = W.compare(base, head, "/x/play")
        worst = [x for x in lines if "replay m001/0123/1 --bin /x/play" in x]
        self.assertEqual(len(worst), 1)
        self.assertIn("+1.00% same play", worst[0])

    def test_nothing_compared_flags(self):
        self.assertIn("nothing compared", W.compare(data(g("m001/0123/1", 1000)), data())[1])

    def test_report_only_never_fails(self):
        out = io.StringIO()
        with redirect_stdout(out):
            self.assertEqual(W.report(["x"], ["corpus total +9%"], blocking=False), 0)
            self.assertEqual(W.report(["x"], ["corpus total +9%"], blocking=True), 1)
            self.assertEqual(W.report(["x"], [], blocking=True, advisory=["play changed"]), 0)
            W.report([], [f"game m001/0123/{i} now ends in deccap (base: ended)" for i in range(20)], blocking=False)
        text = out.getvalue()
        self.assertIn("widecheck: FLAG corpus total +9%", text)
        self.assertIn("widecheck: ADVISORY play changed", text)
        self.assertIn("widecheck: FLAG and 8 more like the last", text)
        self.assertIn("widecheck: QUIET", text)


class Gaps(unittest.TestCase):
    """Every game that cannot be compared is a flag, never a silent drop."""

    def test_head_only_and_base_only_games(self):
        base = data(g("m001/0123/1", 1000), g("m001/0123/2", 1000))
        head = data(g("m001/0123/1", 1000), g("m001/0123/3", 1000))
        flags = W.compare(base, head)[1]
        self.assertIn("game m001/0123/2 not compared: base ok, head absent", flags)
        self.assertIn("game m001/0123/3 not compared: base absent, head ok", flags)

    def test_base_error_and_head_error(self):
        base = data(g("m001/0123/1", 1000), errors=[{"key": "m001/0123/2", "error": "exit 101"}])
        head = data(g("m001/0123/1", 1000), g("m001/0123/2", 1000), errors=[{"key": "setup/p1/0123/hbot", "error": "x"}])
        flags = W.compare(base, head)[1]
        self.assertIn("error m001/0123/2 on base: exit 101", flags)
        self.assertIn("error setup/p1/0123/hbot on head: x", flags)

    def test_uncounted_and_unplayed(self):
        base = data(g("m001/0123/1", 1000), g("m001/0123/2", 1000))
        head = data(g("m001/0123/1", 1000), g("m001/0123/2", 1000))
        head["games"][1]["instr"] = None
        head["unplayed"] = ["m001/0123/3"]
        flags = W.compare(base, head)[1]
        self.assertIn("game m001/0123/2 not compared: base ok, head uncounted", flags)
        self.assertIn("1 games unplayed: not finished by the deadline (base 0, head 1)", flags)

    def test_head_game_newly_capped_or_broken(self):
        for outcome in ("deccap", "turncap", "stalled", "error", "panic"):
            base = data(g("m001/0123/1", 1000))
            head = data(g("m001/0123/1", 1000, h="x"))
            head["games"][0]["rows"][0]["outcome"] = outcome
            self.assertIn(f"game m001/0123/1 now ends in {outcome} (base: ended)", W.compare(base, head)[1])
        base = data(g("m001/0123/1", 1000, h="x"))
        base["games"][0]["rows"][0]["outcome"] = "deccap"
        self.assertEqual(W.compare(base, json.loads(json.dumps(base)))[1], [])


class Processes(unittest.TestCase):
    def test_timeout_is_an_error_and_past_the_deadline_is_unplayed(self):
        it = W.corpus("pr")[0]
        real = W.run_proc

        def slow(cmd, timeout=None, **kw):
            raise subprocess.TimeoutExpired(cmd, timeout)
        W.run_proc = slow
        try:
            with tempfile.TemporaryDirectory() as d:
                self.assertEqual(W.play_one("play", it, d, {})[4], f"timeout after {W.proc_limit(it)} s")
                self.assertEqual(W.play_one("play", it, d, {}, deadline=time.time() - 1)[4], "unplayed")
                self.assertEqual(W.play_one("play", it, d, {}, deadline=time.time() + 5)[4], "unplayed")  # cut
        finally:
            W.run_proc = real
        self.assertEqual(W.proc_limit(it), W.PROC_BASE + W.PROC_PER_GAME)

    def test_run_proc_kills_the_whole_group(self):
        with self.assertRaises(subprocess.TimeoutExpired):
            W.run_proc(["sh", "-c", "sleep 30 & sleep 30"], timeout=0.5)
        self.assertEqual(W.RUNNING, set())

    def test_warm_up_failure_plays_nothing(self):
        real = W.play_one
        W.play_one = lambda binary, it, work, env, deadline=None: (it, None, [], {}, "exit 3")
        try:
            with tempfile.TemporaryDirectory() as d, redirect_stdout(io.StringIO()):
                out = W.run("play", d, "pr", log=lambda *_: None)
        finally:
            W.play_one = real
        self.assertEqual(out["errors"], [{"key": "warm-up", "error": "exit 3"}])
        self.assertEqual(len(out["unplayed"]), len(W.corpus("pr")))
        self.assertIn("error warm-up on head: exit 3", W.compare(data(g("m001/0123/1", 1000)), out)[1])
        self.assertIn(f"{len(W.corpus('pr'))} games unplayed: the warm-up failed (base 0, head {len(W.corpus('pr'))})",
                      W.compare(data(g("m001/0123/1", 1000)), out)[1])

    def test_sweep_removes_only_old_scratch(self):
        with tempfile.TemporaryDirectory() as d:
            for n in ("widecheck-build-old", "widecheck-new", "bin"):
                os.makedirs(os.path.join(d, n))
            old = time.time() - 2 * W.STALE
            os.utime(os.path.join(d, "widecheck-build-old"), (old, old))
            os.utime(os.path.join(d, "bin"), (old, old))
            W.sweep(d)
            self.assertEqual(sorted(os.listdir(d)), ["bin", "widecheck-new"])


class BuildKey(unittest.TestCase):
    def test_key_follows_every_build_input(self):
        def git(*a):
            subprocess.run(["git", "-C", d, "-c", "user.name=t", "-c", "user.email=t@t", *a], check=True,
                           capture_output=True)

        def put(path, text):
            os.makedirs(os.path.dirname(os.path.join(d, path)), exist_ok=True)
            with open(os.path.join(d, path), "w") as f:
                f.write(text)
            git("add", "-A")
            git("commit", "-qm", path)
            return subprocess.run(["git", "-C", d, "rev-parse", "HEAD"], capture_output=True, text=True).stdout.strip()

        with tempfile.TemporaryDirectory() as d:
            git("init", "-q")
            shutil.copytree(os.path.join(W.ROOT, "tools", "ci"), os.path.join(d, "tools", "ci"),
                            ignore=shutil.ignore_patterns("__pycache__"))
            put("crates/gx-x/src/lib.rs", "a")
            put("docs/hld/layouts/store.toml", "a")
            put("docs/hld/spec/rows.toml", "a")
            keys = [W.build_key(put("docs/hld/spec/notes.json", "a"), d)]
            keys.append(W.build_key(put("docs/hld/spec/notes.json", "b"), d))  # not an input
            keys.append(W.build_key(put("docs/hld/layouts/store.toml", "b"), d))
            keys.append(W.build_key(put("docs/hld/spec/rows.toml", "b"), d))
            keys.append(W.build_key(put("crates/gx-x/src/lib.rs", "b"), d))
            keys.append(W.build_key(put("tools/gen/gen.py", "b"), d))
            keys.append(W.build_key(put("README.md", "b"), d))  # not an input
        self.assertEqual(keys[0], keys[1])
        self.assertEqual(len(set(keys[1:6])), 5)
        self.assertEqual(keys[5], keys[6])
        self.assertIn("docs/hld/layouts/", W.build_inputs())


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

    def test_deck_with_no_ended_game_or_many_bad_games_is_flagged(self):
        games = [g(f"m{d}/0123/1-20", 100_000_000, deck=d) for d in W.DECKS]
        games[0]["rows"][0]["outcome"] = "deccap"  # 001: its only game capped
        games[1]["instr"] = None  # 002: its block uncounted
        games[2]["out"] = [{"seed": 5, "outcome": "error"}]  # 003: 1 of 2 games broken
        rows = W.deck_table({"games": games})
        self.assertEqual((rows["001"]["flag"], rows["001"]["driver"]), (True, "no game ended"))
        self.assertEqual((rows["002"]["flag"], rows["002"]["games"]), (True, 0))
        self.assertEqual(rows["003"]["driver"], "1 of 2 games capped or broken")
        self.assertFalse(rows["004"]["flag"])
        self.assertAlmostEqual(rows["004"]["per_game_x"], 1.0)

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
    def test_first_run_after_seven_each_day(self):
        import time
        with tempfile.TemporaryDirectory() as d:
            f = os.path.join(d, "deck-cost.json")
            at = lambda h, day=21: time.strptime(f"2026-12-{day} {h:02d}", "%Y-%m-%d %H")  # noqa: E731
            self.assertFalse(W.due(f, at(6)))
            self.assertTrue(W.due(f, at(7)))  # no file yet
            with open(f, "w") as fh:
                json.dump({"runs": [{"date": "2026-12-21"}]}, fh)
            self.assertFalse(W.due(f, at(16)))
            self.assertTrue(W.due(f, at(10, day=22)))
            self.assertFalse(W.due(f, at(0, day=22)))
            pending = os.path.join(d, "pending.json")
            with open(pending, "w") as fh:
                json.dump({"runs": [{"date": "2026-12-22"}]}, fh)
            self.assertFalse(W.due([f, pending], at(16, day=22)))  # made at 07:00, its pins pull request still open
            self.assertTrue(W.due([f, os.path.join(d, "absent.json")], at(9, day=22)))


class Split(unittest.TestCase):
    def test_capped_game_leaves_its_block(self):
        block = g("m001/0123/1-20", 5000)
        block["rows"] = [{"seed": 1, "decisions": 10, "turns": 2, "hash": "a", "outcome": "ended"},
                         {"seed": 2, "decisions": 20000, "turns": 90, "hash": "b", "outcome": "deccap"}]
        alone = {"seed": 2, "decisions": 20000, "turns": 90, "hash": "b", "outcome": "deccap"}
        real = W.play_one
        W.play_one = lambda binary, it, work, env, deadline=None: (it, 4100, [alone], {}, None)
        try:
            W.split_out("play", [block], {("m001", "0123", "hbot"): 100}, ".", {}, 1)
        finally:
            W.play_one = real
        self.assertEqual(block["instr"], 1000)
        self.assertEqual([r["seed"] for r in block["rows"]], [1])
        self.assertEqual(block["out"][0]["outcome"], "deccap")
        rows = W.deck_table({"games": [block]})
        self.assertEqual((rows["001"]["games"], rows["001"]["capped"], rows["001"]["broken"]), (1, 1, 0))


class Refusal(unittest.TestCase):
    def test_no_binary_is_not_a_pass(self):
        err = io.StringIO()
        real = W.shutil.which
        W.shutil.which = lambda name: "/usr/bin/" + name  # perf present: the binary is what is missing
        try:
            with redirect_stderr(err):
                self.assertEqual(W.main(["run", "--bin", "/nonexistent/play", "--out", tempfile.gettempdir()]), 2)
        finally:
            W.shutil.which = real
        self.assertIn("SKIP no play binary at /nonexistent/play", err.getvalue())
        self.assertIn("Nothing was measured", err.getvalue())


def statistics_median(xs):
    xs = sorted(xs)
    n = len(xs)
    return xs[n // 2] if n % 2 else (xs[n // 2 - 1] + xs[n // 2]) / 2


if __name__ == "__main__":
    unittest.main()
