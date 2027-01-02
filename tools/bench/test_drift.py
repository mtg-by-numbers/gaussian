"""Fixture tests for tools/bench/drift.py: per-merge records, the chain, the ledger, the retro and the page, on a
scratch git repository, with no binary and no card data.

  python3 -I tools/bench/test_drift.py
"""

import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import drift as D  # noqa: E402
import widecheck as W  # noqa: E402
from test_widecheck import data, g  # noqa: E402


class Repo:
    """A scratch repository with tools/ci (build_key reads tools/ci/benched.py), one commit per call."""

    def __init__(self, d):
        self.d = d
        self.git("init", "-q", "-b", "main")
        shutil.copytree(os.path.join(W.ROOT, "tools", "ci"), os.path.join(d, "tools", "ci"),
                        ignore=shutil.ignore_patterns("__pycache__"))
        self.root = self.commit("crates/gx-x/src/lib.rs", "0", "seed (#1)")

    def git(self, *a):
        return subprocess.run(["git", "-C", self.d, "-c", "user.name=t", "-c", "user.email=t@t", *a], check=True,
                              capture_output=True, text=True).stdout.strip()

    def commit(self, path, text, subject):
        full = os.path.join(self.d, path)
        os.makedirs(os.path.dirname(full), exist_ok=True)
        with open(full, "w") as f:
            f.write(text)
        self.git("add", "-A")
        self.git("commit", "-qm", subject)
        return self.git("rev-parse", "HEAD")


def run_of(cost, h="h", decks=("001", "002")):
    """A widecheck run: one same-play game per deck at `cost` (a number, or a dict per deck)."""
    games = []
    for d in decks:
        c = cost[d] if isinstance(cost, dict) else cost
        games.append(g(f"m{d}/0123/1", c, h=h, deck=d))
    return data(*games)


class Records(unittest.TestCase):
    def test_record_is_the_same_play_ratio(self):
        with tempfile.TemporaryDirectory() as d:
            r = Repo(d)
            a = r.commit("crates/gx-x/src/lib.rs", "1", "slower (#7)")
            rec = D.record(r.root, a, run_of(1000), run_of({"001": 1300, "002": 1000}), root=d)
        self.assertEqual((rec["status"], rec["pr"], rec["n_same"]), ("measured", 7, 2))
        self.assertAlmostEqual(rec["ratio"], 1.15)
        self.assertEqual(rec["worst"][0], ["m001/0123/1", 1.3])
        self.assertTrue(rec["gate_flagged"])  # deck 001 +30% is over the deck line
        with tempfile.TemporaryDirectory() as d:
            r = Repo(d)
            a = r.commit("crates/gx-x/src/lib.rs", "1", "re-deal (#8)")
            rec = D.record(r.root, a, run_of(1000), run_of(1000, h="other"), root=d)
        self.assertEqual((rec["status"], rec["ratio"], rec["why"]), ("unmeasured", None, "no game kept its play"))


class Sync(unittest.TestCase):
    def test_only_changed_files_are_written_and_removed_ones_go(self):
        with tempfile.TemporaryDirectory() as d, tempfile.TemporaryDirectory() as src:
            r = Repo(d)
            a = r.commit("crates/gx-y/src/lib.rs", "y", "add y (#2)")
            D.sync(src, a, root=d)
            x = os.path.join(src, "crates", "gx-x", "src", "lib.rs")
            old = time.time() - 1000
            os.utime(x, (old, old))
            r.git("rm", "-q", "crates/gx-y/src/lib.rs")
            r.git("commit", "-qm", "drop y (#3)")
            b = r.commit("crates/gx-z/src/lib.rs", "z", "add z (#4)")
            D.sync(src, b, root=d)
            self.assertAlmostEqual(os.path.getmtime(x), old, delta=1)  # untouched: cargo keeps its build
            self.assertFalse(os.path.exists(os.path.join(src, "crates", "gx-y", "src", "lib.rs")))
            with open(os.path.join(src, "crates", "gx-z", "src", "lib.rs")) as f:
                self.assertEqual(f.read(), "z")

    def test_a_directory_that_moved_or_whose_run_was_killed_is_brought_to_the_commit(self):
        with tempfile.TemporaryDirectory() as d, tempfile.TemporaryDirectory() as box:
            r = Repo(d)
            a = r.commit("crates/gx-y/src/lib.rs", "y", "add y (#2)")
            r.git("rm", "-q", "crates/gx-y/src/lib.rs")
            r.git("commit", "-qm", "drop y (#3)")
            b = r.commit("crates/gx-z/src/lib.rs", "z", "add z (#4)")
            src, moved = os.path.join(box, "src"), os.path.join(box, "moved")
            lib = [os.path.join(moved, "crates", c, "src", "lib.rs") for c in ("gx-x", "gx-y", "gx-z")]
            D.sync(src, a, root=d)
            shutil.copytree(src, moved)  # every file has a new inode and change time
            old = os.path.getmtime(lib[0])
            D.sync(moved, b, root=d)
            self.assertEqual(os.path.getmtime(lib[0]), old)
            self.assertEqual([os.path.exists(f) for f in lib], [True, False, True])
            # Killed on the way back to `a`: one file is half written, one is there already, the index is locked.
            os.makedirs(os.path.dirname(lib[1]), exist_ok=True)
            for f, text in ((lib[0], "half"), (lib[1], "y"), (os.path.join(moved, ".gx-index.lock"), "")):
                with open(f, "w") as out:
                    out.write(text)
            D.sync(moved, a, root=d)
            self.assertEqual([os.path.exists(f) for f in lib], [True, True, False])
            with open(lib[0]) as f:
                self.assertNotEqual(f.read(), "half")


class Chain(unittest.TestCase):
    def test_each_build_plays_once_same_builds_are_free_and_a_rerun_resumes(self):
        with tempfile.TemporaryDirectory() as d, tempfile.TemporaryDirectory() as cache:
            r = Repo(d)
            c1 = r.commit("crates/gx-x/src/lib.rs", "1", "one (#11)")
            c2 = r.commit("docs/a.md", "doc", "docs only (#12)")
            c3 = r.commit("crates/gx-x/src/lib.rs", "3", "three (#13)")
            cost = {r.root: 1000, c1: 1100, c2: 1100, c3: 1100 * 0.95}
            built, played = [], []

            # A runner's folder can be a link to another disk; the lane list of older commits breaks under one.
            os.mkdir(os.path.join(cache, "disk"))
            os.symlink("disk", os.path.join(cache, "src"))

            def fake_build(src, sha, jobs, root=None):
                self.assertEqual(src, os.path.realpath(os.path.join(cache, "disk")))
                built.append(sha)
                path = os.path.join(cache, f"built-{sha}")
                with open(path, "w") as f:
                    f.write(sha)
                return path, 0.0

            def fake_run(binary, out, name, jobs=None, log=None, deadline=None):
                with open(binary) as f:
                    sha = f.read()
                played.append(sha)
                return run_of(cost[sha])
            real = (D.build_in, W.run)
            D.build_in, W.run = fake_build, fake_run
            try:
                records = os.path.join(cache, "r.jsonl")
                self.assertEqual(D.chain(r.root, c2, os.path.join(cache, "src"), records, cache, 1, root=d,
                                         log=lambda *_: None), 2)
                self.assertEqual(built, [r.root, c1])  # c2 changes no build input: not built
                self.assertEqual(D.chain(r.root, c3, os.path.join(cache, "src"), records, cache, 1, root=d,
                                         log=lambda *_: None), 1)
                # resumed: the base c2 has c1's build inputs, so its play comes from the box cache; only c3 is built
                self.assertEqual(built, [r.root, c1, c3])
                self.assertEqual(played, [r.root, c1, c1, c3])
                self.assertEqual(len(os.listdir(os.path.join(cache, "bin"))), 3)  # each build published once
            finally:
                D.build_in, W.run = real
            with open(records) as f:
                recs = [json.loads(line) for line in f]
        self.assertEqual([x["status"] for x in recs], ["measured", "same-build", "measured"])
        self.assertAlmostEqual(recs[0]["ratio"], 1.1)
        self.assertEqual(recs[1]["ratio"], 1.0)
        self.assertAlmostEqual(recs[2]["ratio"], 0.95)
        self.assertEqual(recs[2]["parent"], c2)


class Cards(unittest.TestCase):
    def test_each_commit_plays_on_its_own_pinned_release(self):
        """A day can straddle a card-data pin move: a play built before it refuses the newer release."""
        with tempfile.TemporaryDirectory() as d, tempfile.TemporaryDirectory() as cache:
            r = Repo(d)
            ogram = "crates/gx-front/src/ogram.rs"
            a = r.commit(ogram, 'pub const TAG: &str = "rel-a";\n', "pin a (#5)")
            b = r.commit(ogram, 'pub const TAG: &str = "rel-b";\n', "pin b (#6)")
            for tag in ("rel-a", "rel-b"):
                os.makedirs(os.path.join(cache, tag))
                with open(os.path.join(cache, tag, "SHA256SUMS"), "w") as f:
                    f.write("x")
            seen = []
            real = (D.ORACLE_CACHE, W.run)
            D.ORACLE_CACHE, W.run = cache, lambda *a, **k: seen.append(os.environ.get("GX_ORACLE_DIR"))
            D._CARDS.clear()
            before = os.environ.get("GX_ORACLE_DIR")
            try:
                D.play_at("play", "out", a, 1, root=d)
                D.play_at("play", "out", b, 1, root=d)
                self.assertIsNone(D.card_data(r.root, root=d, fetch=False))  # no pin in that tree
            finally:
                D.ORACLE_CACHE, W.run = real
                D._CARDS.clear()
            self.assertEqual(seen, [os.path.join(cache, "rel-a"), os.path.join(cache, "rel-b")])
            self.assertEqual(os.environ.get("GX_ORACLE_DIR"), before)  # restored


class Ledger(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp()
        self.addCleanup(shutil.rmtree, self.tmp)
        self.r = Repo(self.tmp)
        r = self.r
        self.c = [r.commit("crates/gx-x/src/lib.rs", "1", "costly rule (#21)"),
                  r.commit("docs/a.md", "x", "docs (#22)"),
                  r.commit("crates/gx-x/src/lib.rs", "2", "missed run (#23)"),
                  r.commit("crates/gx-x/src/lib.rs", "3", "speed (#24)"),
                  r.commit("crates/gx-x/src/lib.rs", "4", "re-deal (#25)"),
                  r.commit("crates/gx-x/src/lib.rs", "5", "small (#26)")]
        c = self.c

        def rec(i, ratio, parent=None, **kw):
            base = dict(D.free_record(parent or (c[i - 1] if i else r.root), c[i], self.tmp), status="measured",
                        ratio=ratio, n_same=300, n_changed=0, decks={"087": ratio}, worst=[["m087/0123/1", ratio]])
            base.update(kw)
            return base
        self.records = [rec(0, 1.02), rec(3, 0.99), rec(4, 1.008, n_same=40, n_changed=260), rec(5, 1.003),
                        rec(2, 1.5, parent=r.root)]  # #23's record names the wrong parent: not used
        self.prs = {21: {"labels": ["accepted-cost"], "body": "Fixes it.\nAccepted cost: 702.19c\n"}}

    def test_extend_marks_free_unmeasured_and_accepted(self):
        led = D.load(None)
        added = D.extend(led, self.c[-1], self.records, self.prs, root=self.tmp, start=self.r.root)
        self.assertEqual([m["status"] for m in added],
                         ["measured", "same-build", "unmeasured", "measured", "measured", "measured"])
        self.assertEqual(added[0]["accepted"], "702.19c")
        self.assertEqual(added[2]["why"], "its record was measured against another parent")
        self.assertAlmostEqual(D.product(added), 1.02 * 0.99 * 1.008 * 1.003)
        self.assertEqual(D.extend(led, self.c[-1], self.records, self.prs, root=self.tmp, start=self.r.root), [])  # nothing new

    def test_retro_why_lines_and_markdown(self):
        led = D.load(None)
        D.extend(led, self.c[-1], self.records, self.prs, root=self.tmp, start=self.r.root)
        r = D.retro(led, None, "2026-12-22", None)
        self.assertAlmostEqual(r["drift_since_last_retro"], 1.02 * 0.99 * 1.008 * 1.003 - 1)
        self.assertEqual((r["merges"], r["measured"], r["same_build"], len(r["unmeasured"])), (6, 4, 1, 1))
        self.assertEqual([m["pr"] for m in r["top"]], [21, 25, 26])
        why = {m["pr"]: m["why"] for m in r["over"]}
        self.assertEqual(why[21], "accepted rule cost (702.19c)")
        self.assertTrue(why[23].startswith("not measured"))
        self.assertTrue(why[25].startswith("play changed: 260 of 300 games re-dealt"))
        self.assertNotIn(26, why)  # +0.3%: under the retro's +0.5% line
        self.assertEqual(r["accepted"], [{"sha": self.c[0], "pr": 21, "ratio": 1.02, "rule": "702.19c"}])
        md = D.retro_md(r)
        for want in ("# Drift retro, 2026-12-22", "## Top contributors", "## Why the pull request check let these "
                     "through", "## Accepted rule costs", "prints `replay m087/0123/1 --bin PLAY [--callgrind]`",
                     "#24 | -1.000%", "- 1 merge of unknown cost, not measured (each under Not measured): 1 "):
            self.assertIn(want, md)
        self.assertNotIn("#23 n/a", md)  # one summary line, not a line per merge

    def test_under_the_threshold_and_flagged(self):
        m = dict(D.free_record("a" * 40, "b" * 40, self.tmp), status="measured", ratio=1.012, n_same=300,
                 decks={"087": 1.06}, accepted=None)
        self.assertEqual(D.why_through(m), "under the threshold: corpus +1.20% (flags over +2%), worst deck 087 "
                                           "+6.00% (flags over +10%)")
        self.assertEqual(D.why_through(dict(m, gate_flagged=True)), "the check flagged it (report-only) and it merged")

    def test_last_retro_and_reference_windows(self):
        led = D.load(None)
        D.extend(led, self.c[2], self.records, self.prs, root=self.tmp, start=self.r.root)
        led["last_retro"] = {"commit": self.c[2], "date": "2026-12-21"}
        D.extend(led, self.c[-1], self.records, self.prs, root=self.tmp, start=self.r.root)
        r = D.retro(led, self.c[0], "2026-12-22", None)
        self.assertAlmostEqual(r["drift_since_last_retro"], 0.99 * 1.008 * 1.003 - 1)
        self.assertAlmostEqual(r["drift_since_reference"], 0.99 * 1.008 * 1.003 - 1)  # the reference's own cost is before
        r = D.retro(led, None, "2026-12-22", None)
        self.assertAlmostEqual(r["drift_since_reference"], 1.02 * 0.99 * 1.008 * 1.003 - 1)

    def test_main_writes_ledger_retro_and_page_and_folds_old_merges(self):
        page = os.path.join(self.tmp, "p.md")
        with open(page, "w") as f:
            f.write("# t\n<!-- deck-cost-drift:begin (generated) -->\nold\n<!-- deck-cost-drift:end -->\ntail\n")
        recs = os.path.join(self.tmp, "recs")
        os.makedirs(recs)
        for i, x in enumerate(self.records):
            with open(os.path.join(recs, f"{i}.json"), "w") as f:
                json.dump(x, f)
        prs = os.path.join(self.tmp, "prs.json")
        with open(prs, "w") as f:
            json.dump({str(k): v for k, v in self.prs.items()}, f)
        ref = os.path.join(self.tmp, "ref.json")
        with open(ref, "w") as f:
            json.dump({"commit": self.r.root}, f)
        led, out = os.path.join(self.tmp, "led.json"), os.path.join(self.tmp, "retro")
        argv = ["ledger", "--data", led, "--to", self.c[-1], "--records", recs, "--prs", prs, "--retro", out,
                "--page", page, "--date", "2026-12-22", "--reference", ref, "--root", self.tmp, "--start", self.r.root]
        import contextlib
        import io
        with contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(D.main(argv), 0)
        with open(led) as f:
            text = f.read()
        self.assertEqual(text.count("\n"), 6 + 3)  # one line a merge
        doc = json.loads(text)
        self.assertEqual(doc["last_retro"], {"commit": self.c[-1], "date": "2026-12-22"})
        with open(os.path.join(out, "retro.json")) as f:
            self.assertEqual(json.load(f)["reference"], self.r.root)
        with open(page) as f:
            text = f.read()
        self.assertIn("the chained drift since the reference", text)
        self.assertIn("| #21 | +2.000% | 702.19c |", text)
        self.assertTrue(text.endswith("<!-- deck-cost-drift:end -->\ntail\n"))
        D.fold(doc, "2027-06-01")
        self.assertEqual(doc["merges"], [])
        self.assertAlmostEqual(doc["before"], 1.02 * 0.99 * 1.008 * 1.003, places=6)


class Plan(unittest.TestCase):
    """The day's plan: merges that change play dealt in order into contiguous shards; the overflow is carried."""

    setUp = Ledger.setUp

    def test_deals_in_order_and_carries_the_overflow(self):
        c, root = self.c, self.r.root
        p = D.plan(D.load(None), c[-1], per_shard=2, max_shards=2, root=self.tmp, start=root)
        # builds at c0, c2, c3, c4, c5 (c1 changes no build input); capacity 4: c5 is carried
        self.assertEqual((p["from"], p["to"], p["merges"], p["builds"], p["capacity"]), (root, c[4], 5, 4, 4))
        self.assertEqual((p["carried"], p["carried_builds"]), ([c[5]], 1))
        self.assertEqual([(s["from"], s["to"], s["merges"], s["builds"]) for s in p["shards"]],
                         [(root, c[2], 3, 2), (c[2], c[4], 2, 2)])
        self.assertEqual(p["matrix"]["include"], [{"shard": 1, "from": root, "to": c[2]},
                                                  {"shard": 2, "from": c[2], "to": c[4]}])
        self.assertIn("OVER CAPACITY: 1 merges (1 that change play)", D.plan_text(p))
        p = D.plan(D.load(None), c[-1], per_shard=3, max_shards=4, root=self.tmp, start=root)
        self.assertEqual((p["to"], p["carried"], [s["builds"] for s in p["shards"]]), (c[5], [], [2, 3]))
        p = D.plan(D.load(None), c[1], per_shard=3, max_shards=4, root=self.tmp, start=c[0])
        self.assertEqual((p["to"], p["builds"], p["shards"], p["matrix"]["include"]), (c[1], 0, [], []))  # docs only

    def test_shards_then_ledger_stop_before_the_carried_and_the_next_day_starts_there(self):
        c, root = self.c, self.r.root
        cost = {root: 1000, c[0]: 1020, c[1]: 1020, c[2]: 1030, c[3]: 1000, c[4]: 1010, c[5]: 1100}
        real = (D.build_in, W.run)
        cache = os.path.join(self.tmp, "cache")

        def fake_build(src, sha, jobs, root=None):
            path = os.path.join(self.tmp, f"b-{sha}")
            with open(path, "w") as f:
                f.write(sha)
            return path, 0.0

        def fake_run(binary, out, name, jobs=None, log=None, deadline=None):
            with open(binary) as f:
                return run_of(cost[f.read()])
        D.build_in, W.run = fake_build, fake_run
        out = os.path.join(self.tmp, "plan")
        led = os.path.join(self.tmp, "led.json")
        import contextlib
        import io
        try:
            with contextlib.redirect_stdout(io.StringIO()) as said:
                D.main(["plan", "--data", led, "--to", c[-1], "--out", out, "--per-shard", "2", "--max-shards", "2",
                        "--start", root, "--reference", os.path.join(self.tmp, "none.json"), "--root", self.tmp])
            self.assertIn("OVER CAPACITY", said.getvalue())
            with open(os.path.join(out, "plan.json")) as f:
                p = json.load(f)
            recs = os.path.join(self.tmp, "recs")
            os.makedirs(recs)
            for s in p["shards"]:  # each shard in its own source directory, as on its own runner
                D.chain(s["from"], s["to"], os.path.join(self.tmp, f"src{s['shard']}"),
                        os.path.join(recs, f"{s['shard']}.jsonl"), cache, 1, root=self.tmp, log=lambda *_: None)
            with contextlib.redirect_stdout(io.StringIO()) as said:
                D.main(["ledger", "--data", os.path.join(out, "ledger.json"), "--plan", os.path.join(out, "plan.json"),
                        "--records", recs, "--retro", os.path.join(self.tmp, "retro"), "--date", "2026-12-22",
                        "--root", self.tmp, "--reference", os.path.join(self.tmp, "none.json")])
            self.assertIn("1 carried to the next run", said.getvalue())
            doc = D.load(os.path.join(out, "ledger.json"))
            self.assertEqual([m["sha"] for m in doc["merges"]], c[:5])
            self.assertEqual([m["status"] for m in doc["merges"]], ["measured", "same-build", "measured", "measured",
                                                                    "measured"])
            self.assertAlmostEqual(D.product(doc["merges"]), 1.01)
            with open(os.path.join(self.tmp, "retro", "retro.md")) as f:
                md = f.read()
            self.assertIn("## Carried to the next run (over the day's capacity)", md)
            self.assertIn(f"`{c[5][:10]}`", md)
            nxt = D.plan(doc, c[-1], per_shard=2, max_shards=2, root=self.tmp)
            self.assertEqual((nxt["from"], nxt["shards"][0]["from"], nxt["to"], nxt["carried"]), (c[4], c[4], c[5], []))
        finally:
            D.build_in, W.run = real

    def test_the_pending_ledger_is_used_only_when_newer_and_on_the_line(self):
        c = self.c
        main_led, pend = os.path.join(self.tmp, "main.json"), os.path.join(self.tmp, "pend.json")
        a = D.load(None)
        D.extend(a, c[1], self.records, root=self.tmp, start=self.r.root)
        D.save(a, main_led)
        b = D.load(None)
        D.extend(b, c[3], self.records, root=self.tmp, start=self.r.root)
        D.save(b, pend)
        led, which = D.choose(main_led, pend, c[-1], root=self.tmp)
        self.assertEqual((which, led["merges"][-1]["sha"]), ("pending", c[3]))
        self.assertEqual(D.choose(main_led, pend, c[2], root=self.tmp)[1], "main")  # its last is past HEAD
        self.assertEqual(D.choose(pend, main_led, c[-1], root=self.tmp)[1], "main")  # older than main's
        self.assertEqual(D.choose(main_led, os.path.join(self.tmp, "absent.json"), c[-1], root=self.tmp)[1], "main")


if __name__ == "__main__":
    unittest.main()
