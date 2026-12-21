"""Tests for tools/ci/pins_open.sh, the pins workflow's `open` step. It runs against a fake `gh` first on
PATH and a throwaway bare repository under .spike/ (its "remote", through PINS_REMOTE), so no write
path reaches the real repository.

The case it exists for (12-04): a run measured an older main, a newer pins pull request merged
meanwhile, and the run's push left the bot's pull request conflicting with main.

    python3 -m unittest tools/ci/test_pins_open.py
"""
import json
import os
import shutil
import stat
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
OPEN = os.path.join(HERE, "pins_open.sh")
SCRATCH = os.path.join(ROOT, ".spike", "pins-open-test")
GIT_ENV = {"GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1", "GIT_TERMINAL_PROMPT": "0",
           "GIT_AUTHOR_NAME": "t", "GIT_AUTHOR_EMAIL": "t@example.invalid",
           "GIT_COMMITTER_NAME": "t", "GIT_COMMITTER_EMAIL": "t@example.invalid"}

FAKE_GH = r'''#!%(py)s
import json, os, sys
d = os.environ["FAKE"]
S = json.load(open(os.path.join(d, "state.json")))
a = sys.argv[1:]
with open(os.path.join(d, "calls"), "a") as f:
    f.write(json.dumps(a) + "\n")
if a[:2] == ["pr", "list"] and "merged" in a:
    print(S.get("merged_at") or "")
elif a[:2] == ["pr", "list"]:
    print(S.get("open") or "")
elif a[:2] == ["api", "graphql"]:
    print(S.get("queued") or "")
elif a[:2] == ["run", "list"]:
    print(S.get("gate") or "")
elif a[:2] == ["pr", "create"]:
    print("https://github.com/o/r/pull/77")
elif a[:2] in (["pr", "edit"], ["pr", "merge"]):
    pass
else:
    sys.exit(3)
'''

FLOORS = "".join(f"row{i} {i}\n" for i in range(1, 21))


def git(*args, cwd=None):
    env = dict(os.environ, **GIT_ENV)
    return subprocess.run(["git", *args], cwd=cwd, env=env, capture_output=True, text=True, check=True).stdout.strip()


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w") as f:
        f.write(text)


class PinsOpen(unittest.TestCase):
    def setUp(self):
        os.makedirs(SCRATCH, exist_ok=True)
        self.tmp = tempfile.mkdtemp(prefix="t-", dir=SCRATCH)
        self.addCleanup(shutil.rmtree, self.tmp)
        self.bin = os.path.join(self.tmp, "bin")
        os.makedirs(self.bin)
        gh = os.path.join(self.bin, "gh")
        write(gh, FAKE_GH % {"py": sys.executable})
        os.chmod(gh, os.stat(gh).st_mode | stat.S_IXUSR)
        self.fake = os.path.join(self.tmp, "fake")
        os.makedirs(self.fake)
        self.remote = os.path.join(self.tmp, "remote.git")
        self.seed = os.path.join(self.tmp, "seed")
        git("init", "-q", "--bare", "-b", "main", self.remote)
        git("init", "-q", "-b", "main", self.seed)
        write(os.path.join(self.seed, "docs", "floors.txt"), FLOORS)
        write(os.path.join(self.seed, "crates", "census.counts"), "cards 1\n")
        self.measured = self.commit("seed")
        # the run's checkout: main at the measured commit, depth 1 like actions/checkout
        self.run_dir = os.path.join(self.tmp, "run")
        git("clone", "-q", "--depth", "1", "file://" + self.remote, self.run_dir)

    def commit(self, msg):
        git("add", "-A", cwd=self.seed)
        git("commit", "-q", "-m", msg, cwd=self.seed)
        git("push", "-q", self.remote, "main", cwd=self.seed)
        return git("rev-parse", "HEAD", cwd=self.seed)

    def measure(self, old, new, name="pins.patch"):
        """The census job's patch: one line of docs/floors.txt raised, made on the measured commit."""
        path = os.path.join(self.run_dir, "docs", "floors.txt")
        write(path, FLOORS.replace(old, new))
        with open(os.path.join(self.run_dir, name), "w") as f:
            f.write(git("diff", "--binary", cwd=self.run_dir) + "\n")
        git("checkout", "-q", "--", "docs", cwd=self.run_dir)

    def open_bot_pins(self, bench="new baseline\n"):
        """An earlier run's pushed bot/pins: its own census row and a bench rewrite, on the measured commit."""
        git("checkout", "-q", "-b", "bot/pins", cwd=self.seed)
        write(os.path.join(self.seed, "docs", "hld", "spec", "bench-baseline.json"), bench)
        write(os.path.join(self.seed, "docs", "floors.txt"), FLOORS.replace("row9 9\n", "row9 10\n"))
        git("add", "-A", cwd=self.seed)
        git("commit", "-q", "-m", "earlier pins", cwd=self.seed)
        git("push", "-q", self.remote, "bot/pins", cwd=self.seed)
        git("checkout", "-q", "main", cwd=self.seed)

    def land_on_main(self, path, old, new):
        """Another pull request merges while the run measures."""
        full = os.path.join(self.seed, path)
        with open(full) as f:
            text = f.read()
        write(full, text.replace(old, new))
        return self.commit("newer main")

    def run_open(self, state=None, hold=""):
        with open(os.path.join(self.fake, "state.json"), "w") as f:
            json.dump(state or {}, f)
        env = dict(os.environ, **GIT_ENV, PATH=self.bin + os.pathsep + os.environ["PATH"], FAKE=self.fake,
                   REPO="o/r", GH_TOKEN="x", GITHUB_SHA=self.measured, HOLD=hold, PINS_REMOTE=self.remote)
        p = subprocess.run(["bash", OPEN], cwd=self.run_dir, env=env, capture_output=True, text=True)
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        return p.stdout

    def calls(self):
        path = os.path.join(self.fake, "calls")
        if not os.path.exists(path):
            return []
        with open(path) as f:
            return [json.loads(line) for line in f]

    def gh_verbs(self):
        return [" ".join(c[:2]) for c in self.calls()]

    def bot_pins(self):
        out = subprocess.run(["git", "rev-parse", "--verify", "-q", "refs/heads/bot/pins"], cwd=self.remote,
                             env=dict(os.environ, **GIT_ENV), capture_output=True, text=True)
        return out.stdout.strip() or None

    def test_main_moved_the_patch_goes_on_the_tip_and_merges_cleanly(self):
        self.measure("row3 3\n", "row3 4\n")
        tip = self.land_on_main("docs/floors.txt", "row18 18\n", "row18 19\n")  # a newer pins merge
        out = self.run_open()
        self.assertIn("main moved", out)
        head = self.bot_pins()
        self.assertIsNotNone(head, out)
        self.assertEqual(git("rev-parse", head + "^", cwd=self.remote), tip, "bot/pins is built on main's tip")
        floors = git("show", head + ":docs/floors.txt", cwd=self.remote)
        self.assertIn("row3 4", floors)
        self.assertIn("row18 19", floors, "the newer merge is kept")
        self.assertEqual(self.gh_verbs(), ["pr list", "pr create", "pr list"])

    def test_the_open_bench_change_is_kept_by_a_run_without_a_bench(self):
        self.open_bot_pins()
        self.measure("row3 3\n", "row3 4\n")
        out = self.run_open(state={"open": "12"})
        head = self.bot_pins()
        self.assertEqual(git("show", head + ":docs/hld/spec/bench-baseline.json", cwd=self.remote), "new baseline")
        floors = git("show", head + ":docs/floors.txt", cwd=self.remote)
        self.assertIn("row3 4", floors)
        self.assertNotIn("row9 10", floors, "docs/floors.txt is not a bench path: only this run's census change stays")
        self.assertIn("pins: re-pin the bench baseline and pages (carried) and the census floors",
                      git("log", "-1", "--format=%s", head, cwd=self.remote), out)

    def test_this_runs_own_bench_patch_wins_over_the_open_one(self):
        self.open_bot_pins()
        self.measure("row3 3\n", "row3 4\n")
        path = os.path.join(self.run_dir, "docs", "hld", "spec", "bench-baseline.json")
        write(path, "fresh baseline\n")
        git("add", "-N", "docs", cwd=self.run_dir)
        with open(os.path.join(self.run_dir, "bench.patch"), "w") as f:
            f.write(git("diff", "--binary", cwd=self.run_dir) + "\n")
        git("checkout", "-q", "--", "docs", cwd=self.run_dir)
        os.remove(path)
        git("reset", "-q", cwd=self.run_dir)
        self.run_open(state={"open": "12"})
        head = self.bot_pins()
        self.assertEqual(git("show", head + ":docs/hld/spec/bench-baseline.json", cwd=self.remote), "fresh baseline")

    def own_patch(self, name, files):
        """This run's patch `name`: `files` (path -> text) written on the measured commit."""
        for path, text in files.items():
            write(os.path.join(self.run_dir, path), text)
        git("add", "-N", "docs", cwd=self.run_dir)
        with open(os.path.join(self.run_dir, name), "w") as f:
            f.write(git("diff", "--binary", cwd=self.run_dir) + "\n")
        git("reset", "-q", cwd=self.run_dir)
        git("checkout", "-q", "--", ".", cwd=self.run_dir)
        for path in files:
            if os.path.exists(os.path.join(self.run_dir, path)):
                git("clean", "-qf", "--", path, cwd=self.run_dir)

    def pending(self, files):
        """An earlier run's pushed bot/pins holding `files` (path -> text), on the measured commit."""
        git("checkout", "-q", "-b", "bot/pins", cwd=self.seed)
        for path, text in files.items():
            write(os.path.join(self.seed, path), text)
        git("add", "-A", cwd=self.seed)
        git("commit", "-q", "-m", "earlier pins", cwd=self.seed)
        git("push", "-q", self.remote, "bot/pins", cwd=self.seed)
        git("checkout", "-q", "main", cwd=self.seed)

    def test_a_fresh_deck_table_wins_over_the_open_one_and_the_bench_is_carried(self):
        # 12-21 review: the bench carry named all of docs/bench, so it carried the open pull request's older
        # per-deck table and this run's fresh one then failed to apply over it
        self.pending({"docs/hld/spec/bench-baseline.json": "new baseline\n",
                      "docs/bench/deck-cost.json": "older table\n", "docs/bench/deck-cost.md": "older page\n"})
        self.own_patch("deck-cost.patch", {"docs/bench/deck-cost.json": "fresh table\n",
                                            "docs/bench/deck-cost.md": "fresh page\n"})
        out = self.run_open(state={"open": "12"})
        head = self.bot_pins()
        self.assertIsNotNone(head, out)
        self.assertNotIn("pins part skipped", out)
        self.assertEqual(git("show", head + ":docs/bench/deck-cost.json", cwd=self.remote), "fresh table")
        self.assertEqual(git("show", head + ":docs/bench/deck-cost.md", cwd=self.remote), "fresh page")
        self.assertEqual(git("show", head + ":docs/hld/spec/bench-baseline.json", cwd=self.remote), "new baseline")
        self.assertIn("the bench baseline and pages (carried) and the per-deck cost table",
                      git("log", "-1", "--format=%s", head, cwd=self.remote), out)

    def test_a_fresh_drift_ledger_wins_over_the_open_one_and_the_table_is_carried(self):
        # #4348: the drift ledger and page are their own part; the bench carry leaves docs/bench/deck-cost* out
        self.pending({"docs/bench/deck-cost.json": "older table\n", "docs/bench/deck-cost-merges.json": "older ledger\n",
                      "docs/bench/deck-cost-drift.md": "older drift\n"})
        self.own_patch("drift.patch", {"docs/bench/deck-cost-merges.json": "fresh ledger\n",
                                        "docs/bench/deck-cost-drift.md": "fresh drift\n"})
        out = self.run_open(state={"open": "12"})
        head = self.bot_pins()
        self.assertIsNotNone(head, out)
        self.assertNotIn("pins part skipped", out)
        self.assertEqual(git("show", head + ":docs/bench/deck-cost-merges.json", cwd=self.remote), "fresh ledger")
        self.assertEqual(git("show", head + ":docs/bench/deck-cost-drift.md", cwd=self.remote), "fresh drift")
        self.assertEqual(git("show", head + ":docs/bench/deck-cost.json", cwd=self.remote), "older table")
        self.assertIn("the per-deck cost table (carried) and the chained drift",
                      git("log", "-1", "--format=%s", head, cwd=self.remote), out)

    def test_a_dropped_carry_keeps_the_carries_before_it(self):
        # 12-21 review: a carry that did not apply reset the tree to main's tip, dropping every earlier carry
        write(os.path.join(self.seed, "docs", "hld", "spec", "coverage.json"), "cov 1\n")
        self.measured = self.commit("coverage row")
        shutil.rmtree(self.run_dir)  # the run measured the commit that has the row
        git("clone", "-q", "--depth", "1", "file://" + self.remote, self.run_dir)
        self.pending({"docs/hld/spec/bench-baseline.json": "new baseline\n",
                      "docs/hld/spec/coverage.json": "cov 2\n"})
        self.land_on_main("docs/hld/spec/coverage.json", "cov 1\n", "cov 3\n")  # the coverage carry conflicts
        self.own_patch("deck-cost.patch", {"docs/bench/deck-cost.json": "fresh table\n"})
        out = self.run_open(state={"open": "12"})
        self.assertIn("pins carry dropped", out)
        head = self.bot_pins()
        self.assertIsNotNone(head, out)
        self.assertEqual(git("show", head + ":docs/hld/spec/bench-baseline.json", cwd=self.remote), "new baseline")
        self.assertEqual(git("show", head + ":docs/hld/spec/coverage.json", cwd=self.remote), "cov 3")
        self.assertEqual(git("show", head + ":docs/bench/deck-cost.json", cwd=self.remote), "fresh table")
        subject = git("log", "-1", "--format=%s", head, cwd=self.remote)
        self.assertIn("the bench baseline and pages (carried)", subject)
        self.assertNotIn("coverage", subject)

    def test_a_lone_patch_that_conflicts_with_the_tip_is_not_pushed(self):
        self.measure("row3 3\n", "row3 4\n")
        self.land_on_main("docs/floors.txt", "row3 3\n", "row3 5\n")
        out = self.run_open()
        self.assertIn("pins part skipped", out)
        self.assertIsNone(self.bot_pins())
        self.assertEqual(self.gh_verbs(), ["pr list"])

    def test_a_conflicting_patch_is_skipped_and_the_next_one_is_pushed(self):
        self.measure("row3 3\n", "row3 4\n")  # pins.patch: conflicts with the tip
        self.land_on_main("docs/floors.txt", "row3 3\n", "row3 5\n")
        path = os.path.join(self.run_dir, "docs", "hld", "spec", "bench-baseline.json")
        write(path, "fresh baseline\n")
        git("add", "-N", "docs", cwd=self.run_dir)
        with open(os.path.join(self.run_dir, "bench.patch"), "w") as f:
            f.write(git("diff", "--binary", cwd=self.run_dir) + "\n")
        git("reset", "-q", cwd=self.run_dir)
        os.remove(path)
        out = self.run_open()
        self.assertIn("pins part skipped", out)
        head = self.bot_pins()
        self.assertIsNotNone(head, out)
        self.assertEqual(git("show", head + ":docs/hld/spec/bench-baseline.json", cwd=self.remote), "fresh baseline")
        floors = git("show", head + ":docs/floors.txt", cwd=self.remote)
        self.assertIn("row3 5", floors, "the skipped patch leaves the tip's text, no conflict markers")
        self.assertNotIn("<<<<", floors)
        self.assertIn("re-pin the bench baseline and pages", git("log", "-1", "--format=%s", head, cwd=self.remote))
        self.assertNotIn("census", git("log", "-1", "--format=%s", head, cwd=self.remote))

    def test_a_tip_that_already_holds_the_change_pushes_nothing(self):
        self.measure("row3 3\n", "row3 4\n")
        self.land_on_main("docs/floors.txt", "row3 3\n", "row3 4\n")
        out = self.run_open()
        self.assertIn("already holds", out)
        self.assertIsNone(self.bot_pins())

    def test_unchanged_main_pushes_on_the_measured_commit(self):
        self.measure("row3 3\n", "row3 4\n")
        out = self.run_open(state={"open": "12"})
        self.assertNotIn("main moved", out)
        self.assertEqual(git("rev-parse", self.bot_pins() + "^", cwd=self.remote), self.measured)
        self.assertEqual(self.gh_verbs(), ["pr list", "api graphql", "run list", "pr edit", "pr list"])

    def test_the_m1_floors_patch_is_applied(self):
        # Health recheck 12-19 (#6222): the m1-floors job uploads m1-floors.patch, which the apply loop
        # never named, so the floors file was measured on every run and never committed.
        self.measure("row3 3\n", "row3 4\n", name="m1-floors.patch")
        out = self.run_open(state={"open": "12"})
        self.assertIsNotNone(self.bot_pins(), out)
        floors = git("show", self.bot_pins() + ":docs/floors.txt", cwd=self.remote)
        self.assertIn("row3 4", floors)
        self.assertIn("the M1 floors", git("log", "-1", "--format=%B", self.bot_pins(), cwd=self.remote))

    def test_held_rows_are_listed_in_the_commit_and_the_pull_request_body(self):
        self.measure("row3 3\n", "row3 4\n")
        write(os.path.join(self.run_dir, "held.md"), "Held at the old pin, over tolerance and needing the owner:\n\n- row x@4 is +9.00% over baseline\n")
        self.run_open()
        msg = git("log", "-1", "--format=%B", self.bot_pins(), cwd=self.remote)
        self.assertIn("row x@4 is +9.00%", msg)
        self.assertFalse(os.path.exists(os.path.join(self.remote, "held.md")))
        create = [c for c in self.calls() if c[:2] == ["pr", "create"]][0]
        self.assertIn("row x@4 is +9.00%", create[create.index("--body") + 1])

    def test_no_held_rows_leave_the_body_unchanged(self):
        self.measure("row3 3\n", "row3 4\n")
        self.run_open()
        create = [c for c in self.calls() if c[:2] == ["pr", "create"]][0]
        self.assertNotIn("Held at", create[create.index("--body") + 1])

    def test_a_queued_pull_request_is_never_pushed_over(self):
        self.measure("row3 3\n", "row3 4\n")
        out = self.run_open(state={"open": "12", "queued": "QUEUED"})
        self.assertIn("in the merge queue", out)
        self.assertIsNone(self.bot_pins())

    def test_a_pull_request_whose_gate_run_is_in_progress_is_not_pushed_over(self):
        self.measure("row3 3\n", "row3 4\n")
        out = self.run_open(state={"open": "12", "gate": "in_progress"})
        self.assertIn("gate run is in_progress", out)
        self.assertIsNone(self.bot_pins())

    def test_a_completed_gate_run_is_pushed_over(self):
        self.measure("row3 3\n", "row3 4\n")
        self.run_open(state={"open": "12", "gate": "completed"})
        self.assertIsNotNone(self.bot_pins())

    def test_a_hold_pushes_and_opens_without_auto_merge(self):
        self.measure("row3 3\n", "row3 4\n")
        self.run_open(hold="red main")
        self.assertIsNotNone(self.bot_pins())
        self.assertEqual(self.gh_verbs(), ["pr list", "pr create"])

    def test_a_pins_merge_inside_the_hour_leaves_auto_merge_off(self):
        self.measure("row3 3\n", "row3 4\n")
        recent = subprocess.run(["date", "-u", "-d", "-10 min", "+%Y-%m-%dT%H:%M:%SZ"], capture_output=True,
                                text=True, check=True).stdout.strip()
        out = self.run_open(state={"merged_at": recent})
        self.assertIn("not put on auto-merge yet", out)
        self.assertIsNotNone(self.bot_pins())
        self.assertEqual(self.gh_verbs(), ["pr list", "pr create", "pr list"])

    def test_a_pins_merge_over_an_hour_ago_arms_auto_merge(self):
        self.measure("row3 3\n", "row3 4\n")
        old = subprocess.run(["date", "-u", "-d", "-61 min", "+%Y-%m-%dT%H:%M:%SZ"], capture_output=True,
                             text=True, check=True).stdout.strip()
        self.run_open(state={"merged_at": old})
        self.assertEqual(self.gh_verbs(), ["pr list", "pr create", "pr list"])


class EveryUploadedPatchIsApplied(unittest.TestCase):
    """12-19 (#6222): pins.yml's m1-floors job wrote m1-floors.patch and pins_open.sh's loop did not name it, so
    the M1 floors never landed. Every patch file a pins.yml job writes must be one the apply loop reads."""

    def test_every_patch_the_workflow_writes_is_applied(self):
        import re
        with open(os.path.join(ROOT, ".github", "workflows", "pins.yml")) as f:
            written = set(re.findall(r">\s*([a-z0-9-]+\.patch)\b", f.read()))
        with open(OPEN) as f:
            loop = re.search(r"^\s*for f in ([^;]+); do", f.read(), re.M)
        self.assertIsNotNone(loop, "the apply loop `for f in ...; do` is gone")
        applied = set(loop.group(1).split())
        self.assertTrue(written, "no `> name.patch` in pins.yml")
        self.assertEqual(sorted(written - applied), [], "pins.yml writes these patches; add them to the apply loop")


class CarryCoversEveryPin(unittest.TestCase):
    """12-06 (#3106): pins.py listed the wire-protocol page and the analytics detail pages as generated, but
    the carry lines did not name them, so a run that carried an older bench re-pin left them stale and the
    pull request failed `bench-pages`. Every pinned or generated path must sit under some carry line."""

    def carried(self):
        import shlex
        with open(OPEN) as f:
            text = f.read().replace("\\\n", " ")
        paths = []
        for line in text.splitlines():
            if not line.strip().startswith("carry ") or ".patch" not in line:
                continue
            words = shlex.split(line.strip())
            paths += words[3:]
        return paths

    def test_every_pin_and_generated_path_is_carried(self):
        import fnmatch
        sys.path.insert(0, HERE)
        import pins
        carried = self.carried()
        self.assertTrue(carried)

        def covered(pattern):
            for c in carried:
                if c == pattern or fnmatch.fnmatch(pattern, c) or pattern.startswith(c.rstrip("/") + "/"):
                    return True
            return False

        missing = [p for p in pins.PINNED + pins.GENERATED if not covered(p)]
        self.assertEqual(missing, [], "add these to a carry line in pins_open.sh")


if __name__ == "__main__":
    unittest.main()
