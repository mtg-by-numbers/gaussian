"""Tests for tools/orch/preflight.sh on synthetic git repositories under .spike/.

  python3 -m unittest tools/orch/test_preflight.py
"""
import os
import shutil
import subprocess
import tempfile
import unittest

ORCH = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(ORCH))
PREFLIGHT = os.path.join(ORCH, "preflight.sh")
# Synthetic repos live inside the workspace under .spike/, never /tmp.
SCRATCH = os.path.join(ROOT, ".spike", "preflight-test")

GIT_ENV = {
    "GIT_AUTHOR_NAME": "test",
    "GIT_AUTHOR_EMAIL": "test@local",
    "GIT_COMMITTER_NAME": "test",
    "GIT_COMMITTER_EMAIL": "test@local",
    "GIT_CONFIG_NOSYSTEM": "1",
    "GIT_CONFIG_GLOBAL": "/dev/null",
}

ENV_ALLOW = ("PATH", "HOME", "LANG", "LC_ALL", "CARGO_HOME", "RUSTUP_HOME")

LANES_TOML = """\
override = "lane-override"

[[lane]]
name = "cr"
branches = ["cr-*"]
paths = ["crates/cr-only/**"]

[[lane]]
name = "pipeline"
branches = ["ci-*"]
paths = ["tools/ci/**"]
"""

CODEOWNERS = """\
# Protected paths
/crates/gx-ir/src/        @maintainers
/docs/hld/layouts/        @maintainers
/crates/gx-state/src/event.rs @maintainers
"""


def write_file(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as fh:
        fh.write(text)


def lines_text(n, prefix="fn f"):
    return "".join(f"// {prefix} line {i}\n" for i in range(1, n + 1))


class PreflightTests(unittest.TestCase):
    """End-to-end tests of tools/orch/preflight.sh on local synthetic git repos."""

    def setUp(self):
        os.makedirs(SCRATCH, exist_ok=True)
        self.tmp = tempfile.mkdtemp(prefix="pf-", dir=SCRATCH)
        self.addCleanup(shutil.rmtree, self.tmp)
        self.bare = os.path.join(self.tmp, "origin.git")
        self.seed = os.path.join(self.tmp, "seed")
        self.wt = os.path.join(self.tmp, "work")
        self.git(self.tmp, "init", "--bare", "-b", "main", self.bare)
        self.git(self.tmp, "clone", self.bare, self.seed)
        self._populate_base(self.seed)
        self.git(self.seed, "add", "-A")
        self.git(self.seed, "commit", "-q", "-m", "base")
        self.git(self.seed, "push", "-q", "-u", "origin", "main")
        self.git(self.tmp, "clone", self.bare, self.wt)
        self.git(self.wt, "checkout", "-q", "-b", "ci-lane")

    def _populate_base(self, repo):
        write_file(os.path.join(repo, ".gitignore"), ".spike/\ntarget/\n")
        write_file(os.path.join(repo, ".github", "CODEOWNERS"), CODEOWNERS)
        write_file(os.path.join(repo, "tools", "ci", "lanes.toml"), LANES_TOML)
        for name in ("lanes.py", "scope.py", "pins.py", "diffbase.py"):
            dst = os.path.join(repo, "tools", "ci", name)
            os.makedirs(os.path.dirname(dst), exist_ok=True)
            shutil.copy2(os.path.join(ROOT, "tools", "ci", name), dst)
        os.makedirs(os.path.join(repo, "tools", "bench"), exist_ok=True)
        shutil.copy2(os.path.join(ROOT, "tools", "bench", "paths.py"), os.path.join(repo, "tools", "bench", "paths.py"))
        os.makedirs(os.path.join(repo, "tools", "lib"), exist_ok=True)
        shutil.copy2(os.path.join(ROOT, "tools", "lib", "jobs.sh"), os.path.join(repo, "tools", "lib", "jobs.sh"))
        os.makedirs(os.path.join(repo, "tools", "orch"), exist_ok=True)
        for name in ("lib.sh", "preflight.sh", "prsize.py"):
            shutil.copy2(os.path.join(ORCH, name), os.path.join(repo, "tools", "orch", name))
        write_file(os.path.join(repo, "crates", "a", "src", "lib.rs"), "pub fn base() -> u32 { 1 }\n")
        write_file(os.path.join(repo, "crates", "a", "src", "big.rs"), lines_text(751, "big"))
        write_file(os.path.join(repo, "crates", "a", "src", "near.rs"), lines_text(715, "near"))
        write_file(os.path.join(repo, "crates", "gx-ir", "src", "op.rs"), "pub enum Op { Nop }\n")
        write_file(os.path.join(repo, "crates", "gx-compile", "tests", "census.counts"), "ok 1\n")
        write_file(os.path.join(repo, "crates", "gx-alloc", "tests", "install.rs"), "// the install check\n")
        write_file(os.path.join(repo, "crates", "gx-scenario", "tests", "ledger.rs"), "// ledger checks\n")

    def git(self, cwd, *args):
        env = dict(os.environ, **GIT_ENV)
        r = subprocess.run(["git", *args], cwd=cwd, env=env, capture_output=True, text=True)
        if r.returncode != 0:
            self.fail(f"git {' '.join(args)} failed ({r.returncode}): {r.stdout}{r.stderr}")
        return r.stdout

    def run_preflight(self, *args, **extra_env):
        env = {k: os.environ[k] for k in ENV_ALLOW if k in os.environ}
        env.update(GIT_ENV)
        env.update(extra_env)
        return subprocess.run(
            ["bash", os.path.join(self.wt, "tools", "orch", "preflight.sh"), *args],
            cwd=self.wt,
            env=env,
            capture_output=True,
            text=True,
            timeout=60,
        )

    def test_clean_branch_passes(self):
        write_file(os.path.join(self.wt, "crates", "a", "src", "extra.rs"), "pub fn ok() {}\n")
        r = self.run_preflight()
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("preflight: conflict   PASS", r.stdout)
        self.assertIn("preflight: cap        PASS", r.stdout)
        self.assertIn("preflight: lane       PASS", r.stdout)
        self.assertIn("preflight: protected  PASS", r.stdout)
        self.assertIn("preflight: PASS", r.stdout)

    def test_conflict_in_working_tree_fails_and_names_file(self):
        # Advance origin/main on crates/a/src/lib.rs.
        write_file(os.path.join(self.seed, "crates", "a", "src", "lib.rs"), "pub fn base() -> u32 { 2 }\n")
        self.git(self.seed, "add", "-A")
        self.git(self.seed, "commit", "-q", "-m", "main change")
        self.git(self.seed, "push", "-q", "origin", "main")
        # Edit the same line in the working tree without committing.
        write_file(os.path.join(self.wt, "crates", "a", "src", "lib.rs"), "pub fn base() -> u32 { 3 }\n")
        r = self.run_preflight()
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("preflight: conflict   FAIL", r.stdout)
        self.assertIn("crates/a/src/lib.rs", r.stdout)
        self.assertIn("preflight: FAIL (conflict)", r.stdout)
        # Real index and working tree remain untouched (no staged diff).
        self.assertEqual(self.git(self.wt, "diff", "--cached", "--name-only").strip(), "")

    def test_cap_grow_over_750_only_warns(self):
        # Grow an already-over-750 file uncommitted: a warning, never a failure (D-SIZE-1219).
        write_file(os.path.join(self.wt, "crates", "a", "src", "big.rs"), lines_text(755, "big"))
        r = self.run_preflight()
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("preflight: cap        WARN", r.stdout)
        self.assertIn("crates/a/src/big.rs (755 lines, was 751", r.stdout)

    def test_size_fails_over_1000_production_lines_only(self):
        # 1,001 lines in a tests/ file count nothing; 1,001 in src/ fail the size step.
        write_file(os.path.join(self.wt, "crates", "a", "tests", "t.rs"), lines_text(1001, "t"))
        r = self.run_preflight()
        self.assertIn("preflight: size       PASS", r.stdout)
        write_file(os.path.join(self.wt, "crates", "a", "src", "new.rs"), lines_text(1001, "new"))
        r = self.run_preflight()
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("preflight: size       FAIL", r.stdout)
        self.assertIn("1001 production .rs lines", r.stdout)

    def test_cap_warn_within_40_and_capped_list(self):
        cap_list = self.run_preflight("--capped")
        self.assertEqual(cap_list.returncode, 0, cap_list.stdout + cap_list.stderr)
        rows = dict(line.split() for line in cap_list.stdout.splitlines() if line.strip())
        self.assertEqual(rows, {"crates/a/src/big.rs": "751", "crates/a/src/near.rs": "715"})

        # Edit near.rs to 720 lines (within 40 of 750): WARN, exit 0.
        write_file(os.path.join(self.wt, "crates", "a", "src", "near.rs"), lines_text(720, "near"))
        # Also edit big.rs without growing it (751 -> 751): WARN, not FAIL.
        write_file(os.path.join(self.wt, "crates", "a", "src", "big.rs"), lines_text(751, "same"))
        r = self.run_preflight(GX_PR_CAP="5000")  # both files rewritten whole: 1,507 production lines
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("preflight: cap        WARN", r.stdout)
        self.assertIn("720 lines", r.stdout)

    def test_protected_path_fails_unless_override_set(self):
        write_file(os.path.join(self.wt, "crates", "gx-ir", "src", "op.rs"), "pub enum Op { Nop, Add }\n")
        r = self.run_preflight()
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("preflight: protected  FAIL", r.stdout)
        self.assertIn("crates/gx-ir/src/op.rs", r.stdout)

        # R52: the FAIL names the owner-ok path, never the override.
        self.assertIn("owner-ok label: send SIGN to the root", r.stdout)
        self.assertNotIn("set GX_PROTECTED_OK=<reason>", r.stdout)

        ok = self.run_preflight(GX_PROTECTED_OK="owner sign-off #42")
        self.assertEqual(ok.returncode, 0, ok.stdout + ok.stderr)
        self.assertIn("preflight: protected  WARN", ok.stdout)
        loud = "OVERRIDE GX_PROTECTED_OK=owner sign-off #42 set by this caller; seats and helpers never set it (R52)"
        self.assertEqual(ok.stdout.count(loud), 2, ok.stdout)
        self.assertIn("preflight: " + loud + "\n", ok.stdout)

    def test_branch_matching_no_lane_warns(self):
        self.git(self.wt, "checkout", "-q", "-b", "misc-work")
        r = self.run_preflight()
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("preflight: lane       WARN", r.stdout)
        self.assertIn("matches no lane glob", r.stdout)
        self.assertIn("misc-work", r.stdout)

    def test_uncommitted_pin_edit_fails(self):
        write_file(os.path.join(self.wt, "crates", "a", "src", "lib.rs"), "pub fn base() -> u32 { 9 }\n")
        write_file(os.path.join(self.wt, "crates", "gx-compile", "tests", "census.counts"), "ok 2\n")
        r = self.run_preflight()
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("preflight: pins       FAIL", r.stdout)
        self.assertIn("census.counts", r.stdout)

    def test_uncommitted_edit_under_another_lanes_claim_fails(self):
        write_file(os.path.join(self.wt, "crates", "cr-only", "src", "lib.rs"), "pub fn other() {}\n")
        r = self.run_preflight()
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("preflight: lane       FAIL", r.stdout)
        self.assertIn("crates/cr-only/src/lib.rs", r.stdout)
        self.assertIn("add label lane:cr", r.stdout)  # R60
        self.assertIn("preflight: FAIL (lane)", r.stdout)

    def test_unmatched_branch_with_claimed_path_fails_with_both_notes(self):
        self.git(self.wt, "checkout", "-q", "-b", "misc-work")
        write_file(os.path.join(self.wt, "crates", "cr-only", "src", "lib.rs"), "pub fn other() {}\n")
        r = self.run_preflight()
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("preflight: lane       FAIL", r.stdout)
        self.assertIn("branch 'misc-work' matches no lane glob; touches claimed paths: crates/cr-only/src/lib.rs (cr)", r.stdout)
        self.assertIn("preflight: FAIL (lane)", r.stdout)

    def add_workspace(self):
        """A real two-crate Cargo workspace: gx-ir's Body, and `user` which builds one."""
        files = {
            "Cargo.toml": '[workspace]\nmembers = ["crates/gx-ir", "crates/user"]\nresolver = "2"\n',
            "crates/gx-ir/Cargo.toml": '[package]\nname = "gx-ir"\nversion = "0.0.0"\nedition = "2021"\n',
            "crates/gx-ir/src/lib.rs": "pub struct Body {\n    pub a: u32,\n}\n",
            "crates/user/Cargo.toml": '[package]\nname = "user"\nversion = "0.0.0"\nedition = "2021"\n'
            '\n[dependencies]\ngx-ir = { path = "../gx-ir" }\n',
            "crates/user/src/lib.rs": "pub mod shared;\n\npub fn make() -> gx_ir::Body {\n    gx_ir::Body { a: 1 }\n}\n",
            "crates/user/src/shared.rs": "pub struct Cfg {\n    pub n: u32,\n}\n\npub fn cfg() -> Cfg {\n    Cfg { n: 1 }\n}\n",
        }
        for rel, text in files.items():
            write_file(os.path.join(self.seed, rel), text)
        self.git(self.seed, "add", "-A")
        self.git(self.seed, "commit", "-q", "-m", "workspace")
        self.git(self.seed, "push", "-q", "origin", "main")
        self.git(self.wt, "pull", "-q", "--ff-only", "origin", "main")

    def test_body_field_without_updating_user_fails_compile(self):
        self.add_workspace()
        write_file(
            os.path.join(self.wt, "crates", "gx-ir", "src", "lib.rs"),
            "pub struct Body {\n    pub a: u32,\n    pub b: u32,\n}\n",
        )
        r = self.run_preflight(GX_PROTECTED_OK="fixture")
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("preflight: compile    FAIL", r.stdout)
        self.assertIn("crates/gx-ir/src", r.stdout)
        self.assertIn("preflight: FAIL (compile)", r.stdout)

    def test_body_field_with_user_updated_passes_compile(self):
        self.add_workspace()
        write_file(
            os.path.join(self.wt, "crates", "gx-ir", "src", "lib.rs"),
            "pub struct Body {\n    pub a: u32,\n    pub b: u32,\n}\n",
        )
        write_file(
            os.path.join(self.wt, "crates", "user", "src", "lib.rs"),
            "pub mod shared;\n\npub fn make() -> gx_ir::Body {\n    gx_ir::Body { a: 1, b: 2 }\n}\n",
        )
        r = self.run_preflight(GX_PROTECTED_OK="fixture")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("preflight: compile    PASS", r.stdout)

    def test_pub_struct_field_outside_gx_ir_fails_compile(self):
        self.add_workspace()
        write_file(
            os.path.join(self.wt, "crates", "user", "src", "shared.rs"),
            "pub struct Cfg {\n    pub n: u32,\n    pub m: u32,\n}\n\npub fn cfg() -> Cfg {\n    Cfg { n: 1 }\n}\n",
        )
        r = self.run_preflight()
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("preflight: compile    FAIL", r.stdout)
        self.assertIn("adds field m to pub struct Cfg", r.stdout)

    def test_unrelated_diff_skips_workspace_check(self):
        self.add_workspace()
        write_file(
            os.path.join(self.wt, "crates", "user", "src", "shared.rs"),
            "pub struct Cfg {\n    pub n: u32,\n}\n\npub fn cfg() -> Cfg {\n    Cfg { n: 2 }\n}\n",
        )
        r = self.run_preflight()
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertNotIn("preflight: compile", r.stdout)

    # The gate's cheap static checks run before fmt: absent SKIP, exit 0 PASS, else FAIL with the first lines.
    def static_check(self, script, body):
        write_file(os.path.join(self.wt, "tools", "static", script), body)
        return self.run_preflight()

    def test_mutant_points_absent_skips(self):
        r = self.run_preflight()
        self.assertRegex(r.stdout, r"preflight: mutant-points +SKIP")

    def test_mutant_points_passes(self):
        r = self.static_check("mutant_points.py", "print('fine')\n")
        self.assertRegex(r.stdout, r"preflight: mutant-points +PASS")

    def test_mutant_points_failure_prints_first_three_lines(self):
        r = self.static_check("mutant_points.py", "import sys\nprint('one'); print('two'); print('three'); print('four')\nsys.exit(1)\n")
        self.assertRegex(r.stdout, r"preflight: mutant-points +FAIL.*one;two;three")
        self.assertNotIn("four", r.stdout)
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)

    def test_test_binaries_absent_skips(self):
        r = self.run_preflight()
        self.assertRegex(r.stdout, r"preflight: test-binaries +SKIP")

    def test_test_binaries_passes(self):
        r = self.static_check("test_binaries.py", "print('fine')\n")
        self.assertRegex(r.stdout, r"preflight: test-binaries +PASS")

    def test_test_binaries_failure_prints_first_three_lines(self):
        r = self.static_check("test_binaries.py", "import sys\nprint('one'); print('two'); print('three'); print('four')\nsys.exit(1)\n")
        self.assertRegex(r.stdout, r"preflight: test-binaries +FAIL.*one;two;three")
        self.assertNotIn("four", r.stdout)
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)

    # A new test or bench file must start with the allocator install; gx-alloc's test checks it.
    def run_with_cargo_stub(self, exit_code, out="error: missing install"):
        home = os.path.join(self.tmp, "home")  # preflight puts $HOME/.cargo/bin first on PATH
        stub = os.path.join(home, ".cargo", "bin")
        write_file(os.path.join(stub, "cargo"),
                   f"#!/bin/sh\necho \"$@\" >> '{self.tmp}/cargo.log'\nprintf '%s\\n' '{out}'\nexit {exit_code}\n")
        os.chmod(os.path.join(stub, "cargo"), 0o755)
        return self.run_preflight(HOME=home)

    def cargo_log(self):
        path = os.path.join(self.tmp, "cargo.log")
        return open(path).read() if os.path.exists(path) else ""

    def test_added_test_file_runs_install_check(self):
        write_file(os.path.join(self.wt, "crates", "a", "tests", "new.rs"), "fn t() {}\n")
        r = self.run_with_cargo_stub(0)
        self.assertRegex(r.stdout, r"preflight: install-check +PASS")
        self.assertIn("test -q -p gx-alloc --test tests install::", self.cargo_log())

    def test_added_bench_file_failure_is_reported(self):
        write_file(os.path.join(self.wt, "crates", "a", "benches", "b.rs"), "fn b() {}\n")
        r = self.run_with_cargo_stub(1)
        self.assertRegex(r.stdout, r"preflight: install-check +FAIL.*missing install")
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)

    def test_no_added_test_file_skips_install_check(self):
        write_file(os.path.join(self.wt, "crates", "a", "src", "extra.rs"), "pub fn ok() {}\n")
        r = self.run_with_cargo_stub(1)
        self.assertRegex(r.stdout, r"preflight: install-check +SKIP.*no added")
        self.assertNotIn("install::", self.cargo_log())

    def test_modified_test_file_skips_install_check(self):
        write_file(os.path.join(self.seed, "crates", "a", "tests", "old.rs"), "fn t() {}\n")
        self.git(self.seed, "add", "-A")
        self.git(self.seed, "commit", "-q", "-m", "old test")
        self.git(self.seed, "push", "-q", "origin", "main")
        self.git(self.wt, "pull", "-q", "--ff-only", "origin", "main")
        write_file(os.path.join(self.wt, "crates", "a", "tests", "old.rs"), "fn t() { let _ = 1; }\n")
        r = self.run_with_cargo_stub(1)
        self.assertRegex(r.stdout, r"preflight: install-check +SKIP")

    # #5723: editing docs/rules/ or scenarios/ runs the gx-scenario ledger and dry-run checks.
    def test_rules_change_runs_rules_map(self):
        write_file(os.path.join(self.wt, "docs", "rules", "100.md"), "| 100 | x | none | `definition` | none |\n")
        r = self.run_with_cargo_stub(0)
        self.assertRegex(r.stdout, r"preflight: rules-map +PASS")
        self.assertIn("test -q -p gx-scenario --test tests -- ledger corpus::every_scenario_dry_runs", self.cargo_log())

    def test_scenarios_change_failure_names_failing_test(self):
        write_file(os.path.join(self.wt, "scenarios", "100", "a.scn"), "# a\n")
        out = "failures:\n    ledger::variant_only::real_variant_only_list_is_clean_and_reads_na\n\ntest result: FAILED."
        r = self.run_with_cargo_stub(1, out=out)
        self.assertRegex(r.stdout, r"preflight: rules-map +FAIL.*ledger::variant_only::real_variant_only_list_is_clean_and_reads_na")
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)

    def test_unrelated_diff_skips_rules_map(self):
        write_file(os.path.join(self.wt, "crates", "a", "src", "extra.rs"), "pub fn ok() {}\n")
        r = self.run_with_cargo_stub(1)
        self.assertRegex(r.stdout, r"preflight: rules-map +SKIP")
        self.assertNotIn("gx-scenario", self.cargo_log())

    # The docs-site build check runs when docs/ or tools/site/ changes; no markdown package is a SKIP.
    # The CI runners have no markdown package: a test that needs the check to run brings a stub.
    def run_with_markdown(self):
        stub = os.path.join(self.tmp, "stub")
        write_file(os.path.join(stub, "markdown.py"), "")
        return self.run_preflight(PYTHONPATH=stub)

    def docs_site_change(self, build_body):
        write_file(os.path.join(self.wt, "tools", "site", "build.py"), build_body)
        write_file(os.path.join(self.wt, "docs", "page.md"), "# page\n")

    def test_docs_site_passes(self):
        self.docs_site_change("print('built')\n")
        r = self.run_with_markdown()
        self.assertRegex(r.stdout, r"preflight: docs-site +PASS")

    def test_docs_site_failure_prints_first_three_lines(self):
        self.docs_site_change("import sys\nprint('one'); print('two'); print('three'); print('four')\nsys.exit(1)\n")
        r = self.run_with_markdown()
        self.assertRegex(r.stdout, r"preflight: docs-site +FAIL.*one;two;three")
        self.assertNotIn("four", r.stdout)
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)

    def test_docs_site_skips_without_a_docs_change(self):
        write_file(os.path.join(self.wt, "tools", "site", "build.py"), "raise SystemExit(1)\n")
        self.git(self.wt, "add", "-A")
        self.git(self.wt, "commit", "-q", "-m", "site builder on the base only")
        self.git(self.wt, "push", "-q", "origin", "ci-lane:main")
        r = self.run_preflight()
        self.assertRegex(r.stdout, r"preflight: docs-site +SKIP.*no docs")

    def test_docs_site_skips_when_markdown_is_missing(self):
        self.docs_site_change("raise SystemExit(1)\n")
        shadow = os.path.join(self.tmp, "shadow")
        write_file(os.path.join(shadow, "markdown.py"), "raise ImportError('no markdown')\n")
        r = self.run_preflight(PYTHONPATH=shadow)
        self.assertRegex(r.stdout, r"preflight: docs-site +SKIP.*markdown")
        self.assertNotRegex(r.stdout, r"docs-site +FAIL")

    # R54: the generator tests run when a spec TOML, layout or tools/gen changes.
    def test_spec_toml_change_runs_gen_tests(self):
        write_file(os.path.join(self.wt, "tools", "gen", "test_gen.py"),
                   "import unittest\n\nclass T(unittest.TestCase):\n    def test_mask(self):\n"
                   "        self.fail('kind mask moved')\n")
        r = self.run_preflight()
        self.assertIn("preflight: gen-tests  FAIL", r.stdout)
        self.assertIn("test_mask", r.stdout)
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)

    def test_unrelated_diff_skips_gen_tests_and_registry(self):
        write_file(os.path.join(self.wt, "crates", "a", "src", "extra.rs"), "pub fn ok() {}\n")
        r = self.run_preflight()
        self.assertIn("preflight: gen-tests  SKIP", r.stdout)
        self.assertIn("preflight: registry   SKIP", r.stdout)
        self.assertNotIn("preflight: downstream", r.stdout)

    def add_registry_workspace(self):
        """A one-crate workspace: gx-core with a marks registry and its marks_registry test."""
        files = {
            "Cargo.toml": '[workspace]\nmembers = ["crates/gx-core"]\nresolver = "2"\n',
            "crates/gx-core/Cargo.toml": ('[package]\nname = "gx-core"\nversion = "0.0.0"\nedition = "2021"\n'
                                          'autotests = false\n\n[[test]]\nname = "tests"\npath = "tests/main.rs"\n'),
            "crates/gx-core/src/lib.rs": "pub mod marks;\n",
            "crates/gx-core/src/marks.rs": "pub const CLASSIFIED: bool = true;\n",
            "crates/gx-core/tests/main.rs": "mod marks_registry;\n",
            "crates/gx-core/tests/marks_registry.rs":
                "#[test]\nfn every_link_id_is_classified() {\n    assert!(gx_core::marks::CLASSIFIED);\n}\n",
        }
        for rel, text in files.items():
            write_file(os.path.join(self.seed, rel), text)
        self.git(self.seed, "add", "-A")
        self.git(self.seed, "commit", "-q", "-m", "registry")
        self.git(self.seed, "push", "-q", "origin", "main")
        self.git(self.wt, "pull", "-q", "--ff-only", "origin", "main")

    # R59: a link-id change runs marks_registry.
    def test_link_id_change_runs_marks_registry(self):
        self.add_registry_workspace()
        marks = os.path.join(self.wt, "crates", "gx-core", "src", "marks.rs")
        write_file(marks, "pub const CLASSIFIED: bool = false;\n")
        r = self.run_preflight()
        self.assertIn("preflight: registry   FAIL", r.stdout)
        self.assertIn("gx-core/marks_registry", r.stdout)
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        write_file(marks, "pub const CLASSIFIED: bool = true;\npub const NEW: u16 = 1;\n")
        ok = self.run_preflight()
        self.assertIn("preflight: registry   PASS", ok.stdout)

    # #4604: an event-kind change runs gx-bench's replay_kinds; a link-id change does not.
    def test_event_kind_change_runs_replay_kinds(self):
        self.add_registry_workspace()
        for rel, text in {
            "Cargo.toml": '[workspace]\nmembers = ["crates/gx-core", "crates/gx-bench"]\nresolver = "2"\n',
            "crates/gx-bench/Cargo.toml": ('[package]\nname = "gx-bench"\nversion = "0.0.0"\nedition = "2021"\n'
                                           'autotests = false\n\n[[test]]\nname = "tests"\npath = "tests/main.rs"\n'),
            "crates/gx-bench/src/lib.rs": "",
            "crates/gx-bench/tests/main.rs": "mod replay_kinds;\n",
            "crates/gx-bench/tests/replay_kinds.rs":
                "#[test]\nfn every_folded_kind_has_a_replay_test() {\n    panic!(\"no replay test\");\n}\n",
        }.items():
            write_file(os.path.join(self.seed, rel), text)
        self.git(self.seed, "add", "-A")
        self.git(self.seed, "commit", "-q", "-m", "replay kinds")
        self.git(self.seed, "push", "-q", "origin", "main")
        self.git(self.wt, "pull", "-q", "--ff-only", "origin", "main")
        write_file(os.path.join(self.wt, "crates", "gx-core", "src", "marks.rs"),
                   "pub const CLASSIFIED: bool = true;\npub const NEW: u16 = 1;\n")
        marks = self.run_preflight()
        self.assertIn("preflight: registry   PASS", marks.stdout)
        self.assertNotIn("replay_kinds", marks.stdout)
        write_file(os.path.join(self.wt, "crates", "gx-state", "src", "event.rs"), "// a new folded kind\n")
        r = self.run_preflight()
        self.assertIn("preflight: registry   FAIL", r.stdout)
        self.assertIn("gx-bench/replay_kinds", r.stdout)
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)

    # #4648: a layout change runs the layout-vs-lock test and gx-bench's stored state blobs.
    def test_layout_change_runs_freeze_test_and_stall_repro(self):
        write_file(os.path.join(self.wt, "tools", "spike", "test_freeze_check.py"),
                   "import unittest\n\nclass T(unittest.TestCase):\n    def test_lock(self):\n"
                   "        self.fail('layouts.lock is behind')\n")
        write_file(os.path.join(self.wt, "docs", "hld", "layouts", "11-patch.toml"), "# moved\n")
        r = self.run_preflight()
        self.assertRegex(r.stdout, r"preflight: gen-tests +FAIL.*test_lock.*freeze_check\.py --write")
        self.assertRegex(r.stdout, r"preflight: registry +SKIP")  # no gx-bench in the synthetic repo
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)

    def test_schema_change_runs_stall_repro(self):
        self.add_registry_workspace()
        for rel, text in {
            "Cargo.toml": '[workspace]\nmembers = ["crates/gx-core", "crates/gx-bench"]\nresolver = "2"\n',
            "crates/gx-bench/Cargo.toml": ('[package]\nname = "gx-bench"\nversion = "0.0.0"\nedition = "2021"\n'
                                           'autotests = false\n\n[[test]]\nname = "tests"\npath = "tests/main.rs"\n'),
            "crates/gx-bench/src/lib.rs": "",
            "crates/gx-bench/tests/main.rs": "mod stall_repro;\n",
            "crates/gx-bench/tests/stall_repro.rs": "#[test]\nfn blobs_read() {\n    panic!(\"old schema\");\n}\n",
            "tools/bench/stall_repro_migrate.py": "# --write\n",
        }.items():
            write_file(os.path.join(self.seed, rel), text)
        self.git(self.seed, "add", "-A")
        self.git(self.seed, "commit", "-q", "-m", "stall repro")
        self.git(self.seed, "push", "-q", "origin", "main")
        self.git(self.wt, "pull", "-q", "--ff-only", "origin", "main")
        write_file(os.path.join(self.wt, "crates", "gx-blob", "src", "schema.rs"), "// moved\n")
        r = self.run_preflight()
        self.assertRegex(r.stdout, r"preflight: registry +FAIL.*gx-bench/stall_repro.*stall_repro_migrate\.py --write")
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)

    # R62: an engine crate change names the crates downstream of it and the --pr test set.
    def test_engine_change_lists_downstream_crates(self):
        self.add_workspace()
        write_file(os.path.join(self.wt, "crates", "gx-ir", "src", "lib.rs"),
                   "pub struct Body {\n    pub a: u32,\n}\n\npub fn more() {}\n")
        r = self.run_preflight()
        self.assertIn("preflight: downstream WARN", r.stdout)
        self.assertIn("gx-ir touched; crates that depend on them: user;", r.stdout)
        self.assertIn("run tools/gate.sh --group test --pr", r.stdout)

    # #4707: gx-search is engine-adjacent: its dependents are named, and the warning says that
    # `cargo test --lib` does not run their integration tests.
    def test_search_change_lists_downstream_crates(self):
        files = {
            "Cargo.toml": '[workspace]\nmembers = ["crates/gx-search", "crates/gx-run"]\nresolver = "2"\n',
            "crates/gx-search/Cargo.toml": '[package]\nname = "gx-search"\nversion = "0.0.0"\nedition = "2021"\n',
            "crates/gx-search/src/lib.rs": "pub mod eval;\n",
            "crates/gx-search/src/eval.rs": "pub const DEFAULT: u32 = 1;\n",
            "crates/gx-run/Cargo.toml": '[package]\nname = "gx-run"\nversion = "0.0.0"\nedition = "2021"\n'
            '\n[dependencies]\ngx-search = { path = "../gx-search" }\n',
            "crates/gx-run/src/lib.rs": "pub fn d() -> u32 {\n    gx_search::eval::DEFAULT\n}\n",
        }
        for rel, text in files.items():
            write_file(os.path.join(self.seed, rel), text)
        self.git(self.seed, "add", "-A")
        self.git(self.seed, "commit", "-q", "-m", "workspace")
        self.git(self.seed, "push", "-q", "origin", "main")
        self.git(self.wt, "pull", "-q", "--ff-only", "origin", "main")
        write_file(os.path.join(self.wt, "crates", "gx-search", "src", "eval.rs"),
                   "pub const DEFAULT: u32 = 2;\n")
        r = self.run_preflight()
        self.assertIn("preflight: downstream WARN", r.stdout)
        self.assertIn("gx-search touched; crates that depend on them: gx-run;", r.stdout)
        self.assertIn("--lib does not run the integration tests", r.stdout)


if __name__ == "__main__":
    unittest.main()
