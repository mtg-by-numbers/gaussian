"""Tests for tools/orch: argument parsing, the conflict helpers, the collision check, and the
train's skip-and-report logic with stubbed git, gh, prep and land. No network, no real git.

  python3 -m unittest tools/orch/tests/test_orch.py
"""
import contextlib
import io
import os
import shutil
import stat
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
ORCH = os.path.dirname(HERE)
FIX = os.path.join(HERE, "fixtures")
sys.path.insert(0, ORCH)
import collide  # noqa: E402
import conflicts  # noqa: E402

SCRIPTS = ["prep.sh", "land.sh", "train.sh", "pub-prep.sh", "run-low.sh"]


def read(path):
    with open(path) as f:
        return f.read()


def fixture(name):
    return read(os.path.join(FIX, name))


def quiet(fn, *args):
    with contextlib.redirect_stdout(io.StringIO()):
        return fn(*args)


def write_exe(path, body):
    with open(path, "w") as f:
        f.write(body)
    os.chmod(path, os.stat(path).st_mode | stat.S_IXUSR)


class Sandbox(unittest.TestCase):
    """A temp root with worktrees, a state dir and a bin dir of stubs first on PATH."""

    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="orch-test-")
        self.addCleanup(shutil.rmtree, self.tmp)
        self.bin = os.path.join(self.tmp, "bin")
        self.state = os.path.join(self.tmp, "state")
        self.wts = os.path.join(self.tmp, "wt")
        for d in (self.bin, self.state, self.wts, os.path.join(self.state, "pr"), os.path.join(self.state, "bases")):
            os.makedirs(d, exist_ok=True)
        self.env = dict(os.environ, PATH=self.bin + os.pathsep + os.environ["PATH"], ORCH_ROOT=self.tmp,
                        ORCH_WORKTREES=self.wts, ORCH_STATE=self.state, ORCH_GH_REPO="owner/repo", ORCH_POLL="0",
                        ORCH_TRIES="3", CALLS=os.path.join(self.tmp, "calls"))
        for k in ("ORCH_BASE", "ORCH_REMOTE", "ORCH_RUN", "ORCH_SLICE", "ORCH_GIT_NAME", "ORCH_GIT_EMAIL"):
            self.env.pop(k, None)

    def run_script(self, name, *args, **env):
        return subprocess.run([os.path.join(ORCH, name), *args], capture_output=True, text=True,
                              env=dict(self.env, **env), timeout=60)

    def calls(self):
        p = self.env["CALLS"]
        return read(p).splitlines() if os.path.exists(p) else []


class Usage(Sandbox):
    def test_every_script_has_help(self):
        for s in SCRIPTS:
            r = self.run_script(s, "--help")
            self.assertEqual(r.returncode, 0, s)
            self.assertIn(f"tools/orch/{s}", r.stdout, s)
            self.assertNotIn("set -", r.stdout, s)
        for py in ("conflicts.py", "collide.py"):
            r = subprocess.run([sys.executable, os.path.join(ORCH, py), "--help"], capture_output=True, text=True)
            self.assertEqual(r.returncode, 0, py)

    def test_bad_arguments_exit_2(self):
        cases = [("prep.sh",), ("prep.sh", "--onto"), ("prep.sh", "--bogus", "x"), ("prep.sh", "a", "b", "c", "d"),
                 ("land.sh",), ("land.sh", "12"), ("land.sh", "x:wt"), ("train.sh",), ("train.sh", "nocolon"),
                 ("train.sh", "bad name:msg"), ("pub-prep.sh", "--limit", "x"), ("pub-prep.sh", "--since"),
                 ("run-low.sh",)]
        for c in cases:
            r = self.run_script(*c)
            self.assertEqual(r.returncode, 2, f"{c}: {r.stdout}{r.stderr}")

    def test_prep_refuses_a_missing_worktree(self):
        r = self.run_script("prep.sh", "nothere")
        self.assertEqual(r.returncode, 2)
        self.assertIn("no worktree", r.stderr)

    def test_pub_prep_needs_a_since_and_closes_rounds(self):
        r = self.run_script("pub-prep.sh")
        self.assertEqual(r.returncode, 2)
        self.assertIn("--since", r.stderr)
        pub = os.path.join(self.state, "pub")
        os.makedirs(pub, exist_ok=True)
        with open(os.path.join(pub, "next"), "w") as f:
            f.write("2026-01-01T00:00:00Z\n")
        r = self.run_script("pub-prep.sh", "--done")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertTrue(os.path.exists(os.path.join(pub, "last")))
        self.assertFalse(os.path.exists(os.path.join(pub, "next")))

    def test_run_low_passes_the_exit_status(self):
        self.assertEqual(self.run_script("run-low.sh", "true").returncode, 0)
        self.assertEqual(self.run_script("run-low.sh", "sh", "-c", "exit 3").returncode, 3)


class Conflicts(unittest.TestCase):
    def test_keep_both_puts_main_first_and_drops_the_base(self):
        new, n = conflicts.resolve(fixture("rebase-conflict.txt"), "both")
        self.assertEqual((new, n), (fixture("keep-both.expected"), 2))

    def test_keep_main(self):
        new, n = conflicts.resolve(fixture("rebase-conflict.txt"), "main")
        self.assertEqual((new, n), (fixture("keep-main.expected"), 2))

    def test_merge_swaps_the_sides(self):
        new, _ = conflicts.resolve(fixture("rebase-conflict.txt"), "main", merge=True)
        self.assertIn("mod delta;", new)
        self.assertNotIn("mod beta;", new)

    def test_unbalanced_file_is_left_alone(self):
        with tempfile.TemporaryDirectory() as d:
            p = os.path.join(d, "u.txt")
            shutil.copy(os.path.join(FIX, "unbalanced.txt"), p)
            self.assertEqual(quiet(conflicts.main, ["both", p]), 1)
            self.assertEqual(read(p), fixture("unbalanced.txt"))

    def test_cli_writes_only_without_dry_run(self):
        with tempfile.TemporaryDirectory() as d:
            p = os.path.join(d, "c.txt")
            shutil.copy(os.path.join(FIX, "rebase-conflict.txt"), p)
            self.assertEqual(quiet(conflicts.main, ["main", "--dry-run", p]), 0)
            self.assertEqual(read(p), fixture("rebase-conflict.txt"))
            self.assertEqual(quiet(conflicts.main, ["main", p]), 0)
            self.assertEqual(read(p), fixture("keep-main.expected"))


class Collide(unittest.TestCase):
    def briefs(self, *names):
        return {n: fixture(n) for n in names}

    def test_owned_overlap_and_shared_listing(self):
        rows = collide.collisions(self.briefs("brief-a.md", "brief-b.md", "brief-c.md"))
        self.assertIn(("OWNED", "brief-a.md", "brief-b.md", "crates/gx-view/src/repl_index/build.rs"), rows)
        self.assertIn(("SHARED", "brief-b.md", "brief-a.md", "crates/gx-front/src/lower.rs"), rows)
        # "Keep out of" is not ownership: a's act.rs line does not collide with c owning it.
        self.assertFalse([r for r in rows if "brief-c.md" in r[1:3]])

    def test_braces_expand(self):
        self.assertEqual(collide.section(fixture("brief-c.md"), "Files you own"),
                         ["crates/gx-ir/src/change.rs", "crates/gx-ir/src/statics.rs", "crates/gx-core/src/act.rs"])

    def test_disjoint_briefs_pass(self):
        with tempfile.TemporaryDirectory() as d:
            for n in ("brief-a.md", "brief-c.md"):
                shutil.copy(os.path.join(FIX, n), d)
            self.assertEqual(quiet(collide.main, [os.path.join(d, "brief-a.md"), os.path.join(d, "brief-c.md")]), 0)


GIT_STUB = """#!/bin/sh
echo "git $*" >> "$CALLS"
case "$*" in
  *" push "*) case "$2" in */refused) exit 1;; esac; exit 0;;
  *" log -1 "*) echo "subject of $2"; exit 0;;
esac
exit 0
"""

GH_STUB = """#!/bin/sh
echo "gh $*" >> "$CALLS"
head=""; prev=""
for a in "$@"; do [ "$prev" = "--head" ] && head=$a; prev=$a; done
case "$1 $2" in
  "pr list") exit 0;;
  "pr create") case "$head" in good1) n=11;; good2) n=12;; nomerge) n=13;; *) n=19;; esac
               echo "https://example.invalid/owner/repo/pull/$n";;
  "pr merge") exit 0;;
  "pr view") case "$3" in 13) echo OPEN;; *) echo MERGED;; esac;;
esac
"""

PREP_STUB = """#!/bin/sh
echo "prep $*" >> "$CALLS"
for a in "$@"; do last=$a; done
case " $* " in *" bad "*) echo "prep: TEST FAIL in bad"; exit 4;; esac
exit 0
"""


class Train(Sandbox):
    def setUp(self):
        super().setUp()
        write_exe(os.path.join(self.bin, "git"), GIT_STUB)
        write_exe(os.path.join(self.bin, "gh"), GH_STUB)
        write_exe(os.path.join(self.tmp, "prep"), PREP_STUB)
        write_exe(os.path.join(self.tmp, "land"), "#!/bin/sh\necho \"land $*\" >> \"$CALLS\"\nexit 0\n")
        self.env.update(ORCH_PREP=os.path.join(self.tmp, "prep"), ORCH_LAND=os.path.join(self.tmp, "land"))
        for n in ("good1", "bad", "good2", "nomerge", "nobody", "refused"):
            os.makedirs(os.path.join(self.wts, n))
            if n != "nobody":
                with open(os.path.join(self.state, "pr", n + ".md"), "w") as f:
                    f.write("body\n")
        with open(os.path.join(self.state, "bases", "good2"), "w") as f:
            f.write("abc1234\n")

    def test_failed_items_are_skipped_and_reported(self):
        r = self.run_script("train.sh", "good1:first", "bad:second", "nobody:x", "good2:", "refused:y", "nomerge:third")
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        last = r.stdout.strip().splitlines()[-1]
        self.assertEqual(last, "train: done; landed: good1 good2; failed: bad(prep) nobody(body) refused(push) nomerge(merge)")
        self.assertIn("train: FAIL bad (prep): prep: TEST FAIL in bad", r.stdout)
        calls = self.calls()
        self.assertIn("prep --onto abc1234 good2 origin/main ", calls)
        self.assertFalse(os.path.exists(os.path.join(self.state, "bases", "good2")))
        self.assertIn("prep good1 origin/main first", calls)
        self.assertTrue(any(c.startswith("gh pr merge 11 --repo owner/repo --auto --squash") for c in calls))
        self.assertFalse(any("gh pr create" in c and "--head bad" in c for c in calls))
        self.assertTrue(os.path.exists(os.path.join(self.state, "logs", "prep-bad.log")))

    def test_stop_on_fail_stops(self):
        r = self.run_script("train.sh", "--stop-on-fail", "good1:a", "bad:b", "good2:c")
        self.assertEqual(r.returncode, 1)
        self.assertEqual(r.stdout.strip().splitlines()[-1], "train: done; landed: good1; failed: bad(prep)")
        self.assertFalse(any("good2" in c for c in self.calls() if c.startswith("prep")))

    def test_all_landed_exits_0(self):
        r = self.run_script("train.sh", "good1:a")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertTrue(r.stdout.strip().endswith("failed: none"))


LAND_GH = """#!/bin/sh
echo "gh $*" >> "$CALLS"
case "$1 $2" in
  "pr view") case "$3" in 21) echo "MERGED CLEAN aaa";; 22) echo "OPEN CLEAN bbb";; 23) echo "OPEN DIRTY ccc";; esac;;
  "api repos/owner/repo/commits/bbb/check-runs") echo failure;;
  "api repos/owner/repo/commits/ccc/check-runs") echo pending;;
esac
"""


class Land(Sandbox):
    def setUp(self):
        super().setUp()
        write_exe(os.path.join(self.bin, "gh"), LAND_GH)
        write_exe(os.path.join(self.bin, "git"), GIT_STUB)

    def test_merged_pull_request_lands(self):
        r = self.run_script("land.sh", "21:wt1")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("land: merged #21", r.stdout)

    def test_failed_check_stops(self):
        r = self.run_script("land.sh", "21:wt1", "22:wt2")
        self.assertEqual(r.returncode, 1)
        self.assertIn("FAIL #22: gate failure at bbb", r.stdout)

    def test_dirty_stops_for_a_person(self):
        r = self.run_script("land.sh", "23:wt3")
        self.assertEqual(r.returncode, 1)
        self.assertIn("DIRTY", r.stdout)


if __name__ == "__main__":
    unittest.main()
