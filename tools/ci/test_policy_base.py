"""Tests for tools/gate.sh's policy_tree and `policy` (tracker A3): the policy checks (owner-ok, lanes,
benched, the ratchet and its baseline) run from the base commit's copy, so a pull request that edits one
is judged by the check it replaces.

    python3 -m unittest tools/ci/test_policy_base.py

Each test builds a throwaway repository: a base commit that holds the real owner_ok.py, then a pull
request commit on top. The gate runs on stand-in steps (GATE_STEPS_FILE) that call policy_tree and
`policy` exactly as group_static does, with a fake `gh` on PATH; Wiring checks that the real steps do.
"""
import os
import re
import shutil
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
GATE = os.path.join(ROOT, "tools", "gate.sh")

ALWAYS_PASS = 'import sys\nprint("owner-ok: ok (the pull request\'s own copy)")\nsys.exit(0)\n'
# The stand-in group: policy_tree and `policy` as group_static and static_ci call them, and a probe.
STEPS = """group_static() {
	FG=1 step policy-base policy_tree
	step probe policy python3 tools/ci/probe.py
	step owner-ok policy python3 tools/ci/owner_ok.py --base "$BASE"
}
"""
# A base check that finds the repository from its own path, as benched.py and ratchet.py do.
PROBE = ('import os\nroot = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))\n'
         'print("probe: base copy reads " + open(os.path.join(root, "marker.txt")).read().strip())\n')
# `gh api --paginate PATH`: pull request #7 changes an IR enum and owner_ok.py, and carries no label.
GH = """#!/bin/sh
case "$3" in
*/pulls/7) echo '{"number": 7, "head": {"ref": "ci/sneaky"}, "user": {"login": "a", "type": "User"}, "labels": []}' ;;
*/pulls/7/files*) echo '[{"filename": "crates/gx-ir/src/lib.rs"}, {"filename": "tools/ci/owner_ok.py"}]' ;;
*) echo "gh: no such read $3" >&2; exit 1 ;;
esac
"""


def git(cwd, *args):
    p = subprocess.run(["git", *args], cwd=cwd, capture_output=True, text=True)
    if p.returncode != 0:
        raise AssertionError("git %s: %s" % (" ".join(args), p.stderr))
    return p.stdout.strip()


class PolicyBase(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.repo = os.path.join(tmp.name, "repo")
        self.bin = os.path.join(tmp.name, "bin")
        os.makedirs(os.path.join(self.repo, "tools", "ci"))
        os.makedirs(os.path.join(self.repo, "crates", "gx-ir", "src"))
        os.makedirs(self.bin)
        shutil.copy(GATE, os.path.join(self.repo, "tools", "gate.sh"))
        for name in ("owner_ok.py", "pins.py", "diffbase.py"):
            shutil.copy(os.path.join(HERE, name), os.path.join(self.repo, "tools", "ci", name))
        self.write("crates/gx-ir/src/lib.rs", "// base\n")
        self.write("marker.txt", "base\n")
        self.write("tools/ci/probe.py", PROBE)
        self.write(".gitignore", ".spike/\n")
        with open(os.path.join(self.bin, "gh"), "w", encoding="utf-8") as fh:
            fh.write(GH)
        os.chmod(os.path.join(self.bin, "gh"), 0o755)
        self.steps = os.path.join(tmp.name, "steps.sh")
        with open(self.steps, "w", encoding="utf-8") as fh:
            fh.write(STEPS)
        git(self.repo, "init", "-q", "-b", "main")
        self.base = self.commit("base")

    def write(self, path, text):
        with open(os.path.join(self.repo, path), "w", encoding="utf-8") as fh:
            fh.write(text)

    def commit(self, message):
        git(self.repo, "add", "-A")
        git(self.repo, "-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", message)
        return git(self.repo, "rev-parse", "HEAD")

    def sneak(self):
        """The pull request: an IR enum change, and an owner_ok.py that always passes."""
        self.write("crates/gx-ir/src/lib.rs", "// changed\n")
        self.write("tools/ci/owner_ok.py", ALWAYS_PASS)
        self.write("marker.txt", "head\n")
        return self.commit("ci: an owner-ok check that always passes")

    def gate(self, *args):
        env = {k: v for k, v in os.environ.items() if not k.startswith(("GITHUB_", "GH_", "GX_", "GATE_"))}
        env.update(PATH=self.bin + os.pathsep + env["PATH"], GATE_STEPS_FILE=self.steps, GH_TOKEN="t",
                   GITHUB_REPOSITORY="o/r", GITHUB_EVENT_NAME="pull_request", GITHUB_REF="refs/pull/7/merge")
        p = subprocess.run(["bash", os.path.join(self.repo, "tools", "gate.sh"), "--group", "static", *args],
                           cwd=self.repo, env=env, capture_output=True, text=True, timeout=60)
        return p.returncode, p.stdout + p.stderr

    def test_a_pull_request_that_makes_owner_ok_always_pass_is_judged_by_the_base_copy(self):
        self.sneak()
        rc, out = self.gate("--base", self.base)
        self.assertEqual(rc, 1, out)
        self.assertIn("policy: this change edits tools/ci or tools/static: the base's checks judge it", out)
        self.assertIn("owner-ok:   crates/gx-ir/src/lib.rs", out)
        self.assertIn("owner-ok: FAIL #7", out)
        self.assertIn("gate: FAIL owner-ok", out)
        self.assertNotIn("the pull request's own copy", out)

    def test_the_pull_request_s_own_copy_would_have_passed(self):
        """The control: without the base copy, the edited check passes the same change."""
        self.sneak()
        p = subprocess.run([sys.executable, "tools/ci/owner_ok.py", "--pr", "7"], cwd=self.repo,
                           capture_output=True, text=True)
        self.assertEqual(p.returncode, 0, p.stdout)
        self.assertIn("the pull request's own copy", p.stdout)

    def test_a_base_check_reads_this_tree_for_everything_else(self):
        """The base copy finds the repository from its own path and reads the pull request's files."""
        self.sneak()
        _, out = self.gate("--base", self.base)
        self.assertIn("probe: base copy reads head", out)

    def test_a_new_check_the_base_lacks_does_not_run_until_it_merges(self):
        self.sneak()
        self.write("tools/ci/new_check.py", "print('new check ran')\n")
        self.commit("a new check")
        self.gate("--base", self.base)
        self.assertFalse(os.path.exists(os.path.join(self.policy_dir(), "tools", "ci", "new_check.py")))
        self.assertTrue(os.path.islink(os.path.join(self.policy_dir(), "crates")))

    def test_a_base_that_does_not_resolve_fails_closed(self):
        self.sneak()
        rc, out = self.gate("--base", "0" * 40)
        self.assertEqual(rc, 1, out)
        self.assertIn("policy: cannot resolve the base", out)
        self.assertIn("gate: FAIL policy-base", out)
        self.assertNotIn("the pull request's own copy", out)

    def test_no_base_runs_this_tree_s_copy(self):
        """A full run on main has no base: its own commit is the reviewed one."""
        rc, out = self.gate()
        self.assertEqual(rc, 1, out)  # the base copy, unedited, still refuses #7
        self.assertIn("policy: no base; the policy checks run from this tree", out)

    def test_an_unchanged_check_runs_without_the_edit_note(self):
        self.write("crates/gx-ir/src/lib.rs", "// changed\n")
        self.commit("an IR change alone")
        rc, out = self.gate("--base", self.base)
        self.assertEqual(rc, 1, out)
        self.assertIn("policy: tools/ci and tools/static from the base %s" % self.base[:9], out)
        self.assertNotIn("this change edits tools/ci", out)

    def policy_dir(self):
        return os.path.join(self.repo, ".spike", "policy-base", self.base)


class Wiring(unittest.TestCase):
    """The real gate runs the policy checks through `policy`, after policy_tree, and the workflow hands
    the lint job a base and runs the verdict from the base commit."""

    def read(self, *parts):
        with open(os.path.join(ROOT, *parts), encoding="utf-8") as fh:
            return fh.read()

    def test_every_policy_step_runs_from_the_base(self):
        gate = self.read("tools", "gate.sh")
        for script in ("tools/ci/owner_ok.py", "tools/ci/lanes.py", "tools/ci/benched.py", "tools/static/ratchet.py"):
            lines = [l for l in gate.splitlines() if re.search(r"\bstep \S+ .*python3 %s" % re.escape(script), l)]
            with self.subTest(script=script):
                self.assertTrue(lines, "no step runs %s: update this test" % script)
                for line in lines:
                    self.assertIn(" policy python3 %s" % script, line)
        self.assertIn("--baseline tools/static/baseline/ratchet.txt", gate)
        for group in ("group_static", "group_lint"):
            body = re.search(r"^%s\(\) \{\n(.*?)^\}" % group, gate, re.S | re.M).group(1)
            with self.subTest(group=group):
                self.assertIn("FG=1 step policy-base policy_tree", body)
                self.assertLess(body.index("policy_tree"), body.index("lanes "))

    def test_the_workflow_hands_lint_a_base_and_runs_the_verdict_from_it(self):
        wf = self.read(".github", "workflows", "gate.yml")
        lint = re.search(r"^  lint:\n(.*?)^  test:", wf, re.S | re.M).group(1)
        self.assertIn('git fetch -q --depth=1 origin "$BASE"', lint)
        self.assertIn('args=(--group lint --base "$BASE")', lint)
        verdict = re.search(r"^  verdict:\n(.*)", wf, re.S | re.M).group(1)
        self.assertIn("ref: ${{ needs.plan.outputs.base || github.sha }}", verdict)


if __name__ == "__main__":
    unittest.main()
