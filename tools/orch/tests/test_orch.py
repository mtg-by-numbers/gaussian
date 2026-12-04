"""Tests for tools/orch: argument parsing, the conflict helpers, the collision check, and the
train's skip-and-report logic with stubbed git, gh, prep and land. No network, no real git.

  python3 -m unittest tools/orch/tests/test_orch.py
"""
import contextlib
import hashlib
import io
import os
import shutil
import stat
import subprocess
import sys
import tempfile
import unittest
import unittest.mock

HERE = os.path.dirname(os.path.abspath(__file__))
ORCH = os.path.dirname(HERE)
FIX = os.path.join(HERE, "fixtures")
sys.path.insert(0, ORCH)
import collide  # noqa: E402
import conflicts  # noqa: E402
import test_preflight  # noqa: E402

SCRIPTS = ["prep.sh", "land.sh", "train.sh", "trainp.sh", "reap.sh", "pub-prep.sh", "run-low.sh", "preflight.sh"]
# Throwaway repositories and state live under the checkout's untracked .spike/, never in a shared temp dir.
SCRATCH = os.path.join(os.path.dirname(os.path.dirname(ORCH)), ".spike", "orch-test")


def read(path):
    with open(path) as f:
        return f.read()


def fixture(name):
    return read(os.path.join(FIX, name))


def quiet(fn, *args):
    with contextlib.redirect_stdout(io.StringIO()):
        return fn(*args)


ENV_ALLOW = ("PATH", "HOME", "LANG", "LC_ALL", "TMPDIR", "CARGO_HOME", "RUSTUP_HOME")


def write_exe(path, body):
    with open(path, "w") as f:
        f.write(body)
    os.chmod(path, os.stat(path).st_mode | stat.S_IXUSR)


class Sandbox(unittest.TestCase):
    """A temp root with worktrees, a state dir and a bin dir of stubs first on PATH."""

    def setUp(self):
        os.makedirs(SCRATCH, exist_ok=True)
        self.tmp = tempfile.mkdtemp(prefix="t-", dir=SCRATCH)
        self.addCleanup(shutil.rmtree, self.tmp)
        self.bin = os.path.join(self.tmp, "bin")
        self.state = os.path.join(self.tmp, "state")
        self.wts = os.path.join(self.tmp, "wt")
        for d in (self.bin, self.state, self.wts, os.path.join(self.state, "pr"), os.path.join(self.state, "bases")):
            os.makedirs(d, exist_ok=True)
        self.env = self.sandbox_env()

    def sandbox_env(self):
        """An allowlist, never the caller's environment: an ORCH_* name set outside must not reach a script."""
        env = {k: os.environ[k] for k in ENV_ALLOW if k in os.environ}
        env.update(PATH=self.bin + os.pathsep + os.environ["PATH"], ORCH_ROOT=self.tmp,
                   ORCH_WORKTREES=self.wts, ORCH_STATE=self.state, ORCH_GH_REPO="owner/repo", ORCH_POLL="0",
                   ORCH_TRIES="3", CALLS=os.path.join(self.tmp, "calls"))
        return env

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
                 ("train.sh", "bad name:msg"), ("trainp.sh",), ("trainp.sh", "nocolon"), ("reap.sh",), ("reap.sh", "--bogus"), ("pub-prep.sh", "--limit", "x"), ("pub-prep.sh", "--since"),
                 ("run-low.sh",), ("preflight.sh", "--bogus"), ("preflight.sh", "--base")]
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
        write_exe(os.path.join(self.tmp, "reap"), "#!/bin/sh\necho \"reap $*\" >> \"$CALLS\"\necho \"reap: removed 1 kept 0 freed 0 GB\"\n")
        self.env.update(ORCH_PREP=os.path.join(self.tmp, "prep"), ORCH_LAND=os.path.join(self.tmp, "land"),
                        ORCH_REAP=os.path.join(self.tmp, "reap"))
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

    def test_a_merged_item_is_reaped_and_a_failed_one_is_not(self):
        r = self.run_script("train.sh", "good1:a", "nomerge:b")
        self.assertIn("reap: removed 1 kept 0 freed 0 GB", r.stdout)
        reaps = [c for c in self.calls() if c.startswith("reap ")]
        self.assertEqual(reaps, ["reap good1"])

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


GIT_ENV = {"GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_SYSTEM": os.devnull, "GIT_CONFIG_NOSYSTEM": "1",
           "GIT_AUTHOR_NAME": "t", "GIT_AUTHOR_EMAIL": "t@example.invalid",
           "GIT_COMMITTER_NAME": "t", "GIT_COMMITTER_EMAIL": "t@example.invalid"}


class GitSandbox(Sandbox):
    """A bare origin, a clone of it as ORCH_ROOT, and worktrees under self.wts: all throwaway."""

    def setUp(self):
        super().setUp()
        self.env.update(GIT_ENV)
        self.origin = os.path.join(self.tmp, "origin.git")
        self.root = os.path.join(self.tmp, "root")
        self.env.update(ORCH_ROOT=self.root, CALLS=os.path.join(self.tmp, "calls"))
        self.git(self.tmp, "init", "-q", "--bare", "-b", "main", self.origin)
        self.git(self.tmp, "init", "-q", "-b", "main", self.root)
        self.git(self.root, "remote", "add", "origin", self.origin)
        with open(os.path.join(self.root, ".git", "info", "exclude"), "a") as f:
            f.write(".cards\n")  # as the real repository ignores its card data
        self.commit(self.root, "README", "hello\n")
        self.git(self.root, "push", "-q", "-u", "origin", "main")

    def git(self, cwd, *args):
        r = subprocess.run(["git", "-C", cwd, *args], capture_output=True, text=True, env=dict(os.environ, **GIT_ENV))
        self.assertEqual(r.returncode, 0, f"git {args}: {r.stderr}")
        return r.stdout.strip()

    def commit(self, cwd, name, text):
        with open(os.path.join(cwd, name), "w") as f:
            f.write(text)
        self.git(cwd, "add", name)
        self.git(cwd, "commit", "-q", "-m", f"add {name}")

    def worktree(self, name, base="origin/main", files=()):
        d = os.path.join(self.wts, name)
        self.git(self.root, "worktree", "add", "-q", "-b", name, d, base)
        for f in files:
            self.commit(d, f, f"{name}\n")
        return d

    def head(self, name):
        return self.git(os.path.join(self.wts, name), "rev-parse", "HEAD")


REAP_GH = """#!/bin/sh
echo "gh $*" >> "$CALLS"
case "$1 $2" in
  "pr list") cat "$MERGED";;
esac
"""


class Reap(GitSandbox):
    def setUp(self):
        super().setUp()
        write_exe(os.path.join(self.bin, "gh"), REAP_GH)
        self.merged = os.path.join(self.tmp, "merged")
        self.bazel = os.path.join(self.tmp, "bazel")
        os.makedirs(self.bazel)
        self.env.update(MERGED=self.merged, ORCH_BAZEL_ROOT=self.bazel, ORCH_KEEP="")
        self.procs = []
        open(self.merged, "w").close()

    def tearDown(self):
        for p in self.procs:
            p.kill()
            p.wait()

    def mark_merged(self, name, head=None):
        with open(self.merged, "a") as f:
            f.write(f"{name} {head or self.head(name)}\n")

    def exists(self, name):
        return os.path.isdir(os.path.join(self.wts, name))

    def has_branch(self, name):
        return bool(self.git(self.root, "branch", "--list", name))

    def assert_kept(self, name, reason, *args, **env):
        r = self.run_script("reap.sh", *args, name, **env)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn(f"reap: kept {name}: {reason}", r.stdout)
        self.assertTrue(self.exists(name))
        self.assertTrue(self.has_branch(name))
        self.assertTrue(r.stdout.strip().endswith("removed 0 kept 1 freed 0 GB"), r.stdout)

    def test_removes_a_merged_clean_worktree_and_its_bazel_base(self):
        d = self.worktree("m1", files=["m1.txt"])
        self.mark_merged("m1")
        os.makedirs(os.path.join(d, ".spike"))
        with open(os.path.join(d, ".spike", "log"), "w") as f:
            f.write("scratch\n")
        ob = os.path.join(self.bazel, hashlib.md5(d.encode()).hexdigest())
        os.makedirs(os.path.join(ob, "execroot"))
        with open(os.path.join(ob, "execroot", "ro"), "w") as f:
            f.write("x")
        os.chmod(os.path.join(ob, "execroot", "ro"), 0o444)
        os.chmod(os.path.join(ob, "execroot"), 0o555)
        r = self.run_script("reap.sh", "m1")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("reap: removed m1\n", r.stdout)
        self.assertRegex(r.stdout.strip().splitlines()[-1], r"^reap: removed 1 kept 0 freed -?\d+ GB$")
        self.assertFalse(self.exists("m1"))
        self.assertFalse(self.has_branch("m1"))
        self.assertFalse(os.path.exists(ob))

    def test_kept_when_no_merged_pull_request_has_this_branch(self):
        self.worktree("u1", files=["u1.txt"])
        self.assert_kept("u1", "no merged pull request with this head")

    def test_kept_when_the_merged_head_is_not_this_head(self):
        self.worktree("h1", files=["h1.txt"])
        self.mark_merged("h1")
        self.commit(os.path.join(self.wts, "h1"), "later.txt", "more\n")
        self.assert_kept("h1", "no merged pull request with this head")

    def test_kept_when_detached(self):
        d = self.worktree("d1", files=["d1.txt"])
        self.mark_merged("d1")
        self.git(d, "checkout", "-q", "--detach")
        self.assert_kept("d1", "detached head")

    def test_kept_with_a_tracked_change(self):
        d = self.worktree("c1", files=["c1.txt"])
        self.mark_merged("c1")
        with open(os.path.join(d, "c1.txt"), "a") as f:
            f.write("edit\n")
        self.assert_kept("c1", "uncommitted changes")

    def test_kept_with_an_untracked_file_outside_spike(self):
        d = self.worktree("c2", files=["c2.txt"])
        self.mark_merged("c2")
        with open(os.path.join(d, "stray.txt"), "w") as f:
            f.write("new\n")
        self.assert_kept("c2", "uncommitted changes")

    def test_kept_while_a_process_works_inside(self):
        d = self.worktree("p1", files=["p1.txt"])
        self.mark_merged("p1")
        proc = subprocess.Popen(["sleep", "60"], cwd=os.path.join(d, "."))
        self.procs.append(proc)
        self.assert_kept("p1", "a process is working in it")
        proc.kill()
        proc.wait()
        self.assertEqual(self.run_script("reap.sh", "p1").returncode, 0)
        self.assertFalse(self.exists("p1"))

    def test_kept_with_real_card_data_but_links_are_fine(self):
        d = self.worktree("k1", files=["k1.txt"])
        self.mark_merged("k1")
        os.makedirs(os.path.join(d, ".cards", "oracle-grammar"))
        with open(os.path.join(d, ".cards", "oracle-grammar", "manifest.json"), "w") as f:
            f.write("{}")
        self.assert_kept("k1", "holds real card data under .cards")
        shutil.rmtree(os.path.join(d, ".cards"))
        os.makedirs(os.path.join(d, ".cards"))
        os.symlink(self.tmp, os.path.join(d, ".cards", "oracle-grammar"))
        self.assertEqual(self.run_script("reap.sh", "k1").returncode, 0)
        self.assertFalse(self.exists("k1"))

    def test_never_the_orchestrators_own_worktree_nor_a_kept_name(self):
        own = self.worktree("orch", files=["o.txt"])
        self.worktree("pin", files=["pin.txt"])
        self.mark_merged("orch")
        self.mark_merged("pin")
        state = os.path.join(own, ".spike")
        r = self.run_script("reap.sh", "orch", "pin", ORCH_STATE=state, ORCH_KEEP="pin")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertTrue(self.exists("orch"))
        self.assertTrue(self.exists("pin"))
        self.assertTrue(r.stdout.strip().endswith("removed 0 kept 0 freed 0 GB"), r.stdout)

    def test_an_empty_or_unknown_name_is_skipped(self):
        r = self.run_script("reap.sh", "", "nosuch")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertTrue(r.stdout.strip().endswith("removed 0 kept 0 freed 0 GB"), r.stdout)

    def test_dry_removes_nothing(self):
        self.worktree("y1", files=["y1.txt"])
        self.mark_merged("y1")
        r = self.run_script("reap.sh", "--dry", "y1")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("reap: would remove y1", r.stdout)
        self.assertTrue(self.exists("y1"))
        self.assertTrue(self.has_branch("y1"))

    def test_sweep_removes_the_merged_and_stays_quiet_about_the_rest(self):
        self.worktree("s1", files=["s1.txt"])
        self.worktree("s2", files=["s2.txt"])
        self.mark_merged("s1")
        r = self.run_script("reap.sh", "--sweep")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertFalse(self.exists("s1"))
        self.assertTrue(self.exists("s2"))
        self.assertNotIn("kept s2", r.stdout)
        self.assertIn("removed 1 kept 1", r.stdout)

    def test_gh_failure_is_a_usage_error_and_removes_nothing(self):
        self.worktree("g1", files=["g1.txt"])
        write_exe(os.path.join(self.bin, "gh"), "#!/bin/sh\nexit 1\n")
        r = self.run_script("reap.sh", "g1")
        self.assertEqual(r.returncode, 2)
        self.assertTrue(self.exists("g1"))


PREP_CARGO = """#!/bin/sh
echo "cargo $*" >> "$CALLS"
[ -n "${CARGO_OUT:-}" ] && echo "$CARGO_OUT"
exit "${CARGO_RC:-0}"
"""


class PrepData(GitSandbox):
    """prep.sh runs only the card-data tests through Cargo, and a skip for absent data fails."""

    def setUp(self):
        super().setUp()
        write_exe(os.path.join(self.bin, "cargo"), PREP_CARGO)
        d = self.worktree("p1")
        os.makedirs(os.path.join(d, "crates", "foo", "tests", "nested"))
        os.makedirs(os.path.join(d, "crates", "bar", "tests"))
        for f, text in (("foo/tests/data.rs", "fn t() { default_dir(); }\n"), ("foo/tests/plain.rs", "fn t() {}\n"),
                        ("foo/tests/other.rs", "const X: &str = ABSENT;\n"),
                        ("foo/tests/skipper.rs", 'fn t() { println!("x: SKIP: no card release"); }\n'),
                        ("bar/tests/b.rs", "fn t() {}\n"),
                        ("foo/tests/nested/harness.rs", "fn t() { default_dir(); }\n")):
            with open(os.path.join(d, "crates", f), "w") as fh:
                fh.write(text)
        with open(os.path.join(d, "Cargo.toml"), "w") as fh:
            fh.write("[workspace]\n")
        self.git(d, "add", "-A")
        self.git(d, "commit", "-q", "-m", "crates")
        self.d = d
        self.env.update(ORCH_SETUP="none")

    def manifest(self, where):
        os.makedirs(where, exist_ok=True)
        with open(os.path.join(where, "manifest.json"), "w") as f:
            f.write("{}")

    def test_fails_early_without_the_manifest(self):
        # a card-data directory set in the caller's environment must not reach the script
        data = os.path.join(self.tmp, "caller-data")
        self.manifest(data)
        with unittest.mock.patch.dict(os.environ, {"ORCH_CARD_DATA": data}):
            self.env = dict(self.sandbox_env(), ORCH_SETUP="none")
        self.assertNotIn("ORCH_CARD_DATA", self.env)
        r = self.run_script("prep.sh", "--no-gate", "p1")
        self.assertEqual(r.returncode, 4, r.stdout + r.stderr)
        self.assertIn("CARD DATA MISSING", r.stdout)
        self.assertEqual(self.calls(), [])

    def test_runs_only_the_data_tests_per_crate(self):
        self.manifest(os.path.join(self.d, ".cards", "oracle-grammar"))
        r = self.run_script("prep.sh", "--no-gate", "p1")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertEqual(
            self.calls(),
            ["cargo test -q -p foo --test data --test nested --test other --test skipper -- --nocapture"],
        )
        self.assertIn("prep: OK p1", r.stdout)

    def test_release_absent_in_the_output_is_a_failure(self):
        self.manifest(os.path.join(self.d, ".cards", "oracle-grammar"))
        for msg in (
            "note: release absent, skipping",
            "term: SKIP: the card release is absent",
            "web_cmdr: SKIP: no card release in .cards/oracle-grammar",
        ):
            r = self.run_script("prep.sh", "--no-gate", "p1", CARGO_OUT=msg)
            self.assertEqual(r.returncode, 4, f"{msg}: {r.stdout}{r.stderr}")
            self.assertIn("DATA TEST SKIPPED foo", r.stdout)
            self.assertIn(msg, r.stdout)

    def test_unrelated_skip_and_caught_require_panic_do_not_fail_prep(self):
        self.manifest(os.path.join(self.d, ".cards", "oracle-grammar"))
        for msg in (
            "support: SKIP: GX_SUPPORT_OUT is unset",
            "GX_ORACLE_REQUIRE=1 and no release at /nonexistent: oracle-grammar release absent",
            "GX_ORACLE_REQUIRE is set to anything but empty or 0 and no release at /nonexistent: oracle-grammar release absent",
        ):
            r = self.run_script("prep.sh", "--no-gate", "p1", CARGO_OUT=msg)
            self.assertEqual(r.returncode, 0, f"{msg}: {r.stdout}{r.stderr}")

    def test_a_failing_data_test_is_a_failure(self):
        self.manifest(os.path.join(self.d, ".cards", "oracle-grammar"))
        r = self.run_script("prep.sh", "--no-gate", "p1", CARGO_RC="101", CARGO_OUT="thread 'x' panicked at y")
        self.assertEqual(r.returncode, 4)
        self.assertIn("DATA TEST FAIL foo", r.stdout)
        self.assertIn("panicked", r.stdout)

    def test_card_data_location_is_a_parameter(self):
        data = os.path.join(self.tmp, "carddata")
        self.manifest(data)
        r = self.run_script("prep.sh", "--no-gate", "p1", ORCH_CARD_DATA=data)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertEqual(os.path.realpath(os.path.join(self.d, ".cards", "oracle-grammar")), os.path.realpath(data))
        self.assertEqual(len(self.calls()), 1)

    def test_no_test_skips_the_check(self):
        r = self.run_script("prep.sh", "--no-gate", "--no-test", "p1")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertEqual(self.calls(), [])


TRAINP_GH = """#!/bin/sh
echo "gh $*" >> "$CALLS"
head=""; prev=""
for a in "$@"; do [ "$prev" = "--head" ] && head=$a; prev=$a; done
case "$1 $2" in
  "pr list") exit 0;;
  "pr create") case "$head" in a1) n=31;; b1) n=32;; x1) n=33;; c1) n=34;; *) n=39;; esac
               echo "https://example.invalid/owner/repo/pull/$n";;
  "pr merge") exit 0;;
  "pr view") if [ -e "$STATE/open-$3" ]; then echo OPEN; else echo MERGED; fi;;
esac
"""

TRAINP_PREP = """#!/bin/sh
echo "prep $1 $2 $3" >> "$CALLS"
case " ${PREP_FAIL:-} " in *" $1:$2 "*) echo "prep: TEST FAIL in $1"; exit 4;; esac
exit 0
"""

# The fake land merges by moving main to the item's head, unless the test marked its pull request open.
TRAINP_LAND = """#!/bin/sh
echo "land $*" >> "$CALLS"
pr=${1%%:*}; name=${1#*:}
[ -e "$STATE/open-$pr" ] && exit 1
git -C "$ORCH_WORKTREES/$name" push -q -f origin HEAD:refs/heads/main
"""


class Trainp(GitSandbox):
    def setUp(self):
        super().setUp()
        write_exe(os.path.join(self.bin, "gh"), TRAINP_GH)
        for name, body in (("prep", TRAINP_PREP), ("land", TRAINP_LAND),
                           ("reap", "#!/bin/sh\necho \"reap $*\" >> \"$CALLS\"\n")):
            write_exe(os.path.join(self.tmp, name), body)
        self.env.update(ORCH_PREP=os.path.join(self.tmp, "prep"), ORCH_LAND=os.path.join(self.tmp, "land"),
                        ORCH_REAP=os.path.join(self.tmp, "reap"), STATE=self.state)
        self.worktree("a1", files=["a1.txt"])
        self.worktree("b1", base="a1", files=["b1.txt"])
        for n in ("a1", "b1", "x1", "c1"):
            with open(os.path.join(self.state, "pr", n + ".md"), "w") as f:
                f.write("body\n")

    def preps(self):
        return [c for c in self.calls() if c.startswith("prep ")]

    def test_a_tree_unchanged_on_main_pushes_the_next_item_without_a_second_prep(self):
        r = self.run_script("trainp.sh", "a1:first", "b1:second")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertEqual(self.preps(), ["prep a1 origin/main first", "prep b1 a1 second"])
        self.assertIn("train: b1 tested on a1, tree unchanged on main: gate result stands", r.stdout)
        self.assertIn("reap a1", self.calls())
        self.assertIn("reap b1", self.calls())
        self.assertEqual(r.stdout.strip().splitlines()[-1], "train: done; landed: a1 b1; failed: none")
        # b1 now sits directly on main, not on a1's own commit.
        self.assertEqual(self.git(self.root, "rev-parse", "origin/main"), self.head("b1"))

    def test_an_unmerged_previous_item_moves_the_next_off_it_and_preps_in_full(self):
        open(os.path.join(self.state, "open-31"), "w").close()
        a1 = self.head("a1")
        r = self.run_script("trainp.sh", "a1:first", "b1:second")
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertEqual(self.preps(), ["prep a1 origin/main first", "prep b1 a1 second", "prep b1 origin/main "])
        self.git(os.path.join(self.wts, "b1"), "merge-base", "--is-ancestor", "origin/main", "HEAD")
        anc = subprocess.run(["git", "-C", os.path.join(self.wts, "b1"), "merge-base", "--is-ancestor", a1, "HEAD"],
                             env=dict(os.environ, **GIT_ENV))
        self.assertNotEqual(anc.returncode, 0, "b1 still carries a1's commit")
        self.assertEqual(r.stdout.strip().splitlines()[-1], "train: done; landed: b1; failed: a1(merge)")
        self.assertNotIn("reap a1", self.calls())

    def test_a_failed_speculative_prep_falls_back_to_a_full_prep_on_main(self):
        r = self.run_script("trainp.sh", "a1:first", "b1:second", PREP_FAIL="b1:a1")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertEqual(self.preps(), ["prep a1 origin/main first", "prep b1 a1 second", "prep b1 origin/main "])
        self.assertNotIn("gate result stands", r.stdout)
        self.assertEqual(r.stdout.strip().splitlines()[-1], "train: done; landed: a1 b1; failed: none")

    def test_a_failed_item_is_reported_and_skipped_and_the_rest_continue(self):
        self.worktree("x1", base="a1", files=["x1.txt"])
        self.worktree("c1", files=["c1.txt"])
        r = self.run_script("trainp.sh", "a1:first", "x1:second", "nobody:third", "c1:fourth",
                            PREP_FAIL="x1:a1 x1:origin/main")
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("train: FAIL x1 (prep): prep: TEST FAIL in x1", r.stdout)
        self.assertIn("train: FAIL nobody (body)", r.stdout)
        self.assertEqual(r.stdout.strip().splitlines()[-1], "train: done; landed: a1 c1; failed: x1(prep) nobody(body)")
        self.assertFalse(any("gh pr create" in c and "--head x1" in c for c in self.calls()))
        self.assertIn("prep c1 origin/main fourth", self.calls())

    def test_stop_on_fail_stops_at_the_first_failure(self):
        self.worktree("x1", base="a1", files=["x1.txt"])
        self.worktree("c1", files=["c1.txt"])
        r = self.run_script("trainp.sh", "--stop-on-fail", "x1:second", "c1:third", PREP_FAIL="x1:origin/main")
        self.assertEqual(r.returncode, 1)
        self.assertEqual(r.stdout.strip().splitlines()[-1], "train: done; landed: none; failed: x1(prep)")
        self.assertFalse(any(c.startswith("prep c1") for c in self.calls()))


class Preflight(test_preflight.PreflightTests):
    """Run tools/orch/test_preflight.py inside the orch-tests gate step."""


if __name__ == "__main__":
    unittest.main()
