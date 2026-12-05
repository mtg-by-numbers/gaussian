"""Tests for the lane-claims check (tools/ci/lanes.py): the decision, the file, and the script in a git repository.

    python3 -m unittest tools/ci/test_lanes.py
"""
import os
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import lanes  # noqa: E402
import pins  # noqa: E402
import test_diffbase as tdb  # noqa: E402

TOML = """\
override = "lane-override"

[[lane]]
name = "cr"
branches = ["cr[0-9]*-*"]
paths = ["scenarios/**", "crates/gx-core/src/exec.rs"]

[[lane]]
name = "pipeline"
branches = ["ci-*"]
paths = [".github/**", "tools/gate.sh", "scenarios/README.md"]
"""
LANES = lanes.load(TOML)[1]


def bad(paths, head_ref, labels=()):
    return lanes.violations(LANES, paths, head_ref, list(labels))


class Violations(unittest.TestCase):
    def test_an_outsider_may_not_touch_a_claimed_path(self):
        self.assertEqual(bad(["scenarios/508/a.scn", "crates/gx-front/src/lower.rs"], "agy-fam9"),
                         [("scenarios/508/a.scn", ["cr"])])
        self.assertEqual(bad(["tools/gate.sh", ".github/workflows/gate.yml"], "agy-fam9"),
                         [(".github/workflows/gate.yml", ["pipeline"]), ("tools/gate.sh", ["pipeline"])])

    def test_unclaimed_paths_pass(self):
        self.assertEqual(bad(["crates/gx-core/src/exec_notes.rs", "docs/README.md"], "agy-fam9"), [])

    def test_a_lane_branch_may_touch_its_own_paths_only(self):
        self.assertEqual(bad(["scenarios/508/a.scn", "crates/gx-core/src/exec.rs"], "cr2-turns"), [])
        self.assertEqual(bad([".github/workflows/gate.yml"], "cr2-turns"), [(".github/workflows/gate.yml", ["pipeline"])])
        self.assertEqual(bad(["scenarios/508/a.scn"], "crate-tidy"), [("scenarios/508/a.scn", ["cr"])])

    def test_a_lane_label_admits_any_branch(self):
        self.assertEqual(bad(["scenarios/508/a.scn"], "agy-808", ["auto-rebase", "lane:cr"]), [])
        self.assertEqual(bad(["scenarios/508/a.scn"], "agy-808", ["lane:pipeline"]), [("scenarios/508/a.scn", ["cr"])])

    def test_a_path_two_lanes_claim_takes_either(self):
        self.assertEqual(bad(["scenarios/README.md"], "ci-x"), [])
        self.assertEqual(bad(["scenarios/README.md"], "cr3-x"), [])
        self.assertEqual(bad(["scenarios/README.md"], "w11-x"), [("scenarios/README.md", ["cr", "pipeline"])])


class Load(unittest.TestCase):
    def test_malformed_files_are_refused(self):
        for text in ('[[lane]]\nname = "Bad Name"\npaths = ["a"]\n', '[[lane]]\nname = "a"\n',
                     '[[lane]]\nname = "a"\npaths = ["x"]\n[[lane]]\nname = "a"\npaths = ["y"]\n',
                     '[[lane]]\nname = "a"\npaths = ["x"]\nowner = "someone"\n', 'lanes = 1\n', "not toml ["):
            with self.assertRaises(ValueError, msg=text):
                lanes.load(text)

    def test_the_tracked_file_loads_and_leaves_the_pins_writer_alone(self):
        with open(os.path.join(HERE, "lanes.toml"), encoding="utf-8") as fh:
            override, tracked = lanes.load(fh.read())
        self.assertEqual(override, "lane-override")
        self.assertTrue(tracked)
        pinned = list(pins.PINNED) + ["docs/hld/spec/bench-manifest.json", "docs/bench/README.md", "docs/blog/img/09-depth.svg"]
        self.assertEqual(lanes.violations(tracked, pinned, "bot/pins", []), [])

    def test_an_agent_lane_branch_belongs_to_the_rule_lane(self):
        with open(os.path.join(HERE, "lanes.toml"), encoding="utf-8") as fh:
            tracked = lanes.load(fh.read())[1]
        paths = ["scenarios/701/x.scn", "crates/gx-core/src/exec/faces.rs", "docs/rules/701-choices-and-faces.md"]
        self.assertEqual(lanes.violations(tracked, paths, "agy-866-enter", []), [])
        self.assertNotEqual(lanes.violations(tracked, ["tools/ci/lanes.toml"], "agy-866-enter", []), [])

    def test_tracked_cr_branch_globs(self):
        with open(os.path.join(HERE, "lanes.toml"), encoding="utf-8") as fh:
            tracked = lanes.load(fh.read())[1]
        for branch in ("cr-701", "w10-modal", "chunk/burn5-kick", "xe/e1-distinct-targets", "bug/2156-counter-quiet", "docs/sync-1205c"):
            with self.subTest(branch=branch):
                self.assertEqual(lanes.violations(tracked, ["scenarios/701/x.scn"], branch, []), [])
                self.assertEqual(lanes.violations(tracked, ["tools/gate.sh"], branch, []),
                                 [("tools/gate.sh", ["pipeline"])])
        for outsider in ("crate-tidy", "web-client"):
            with self.subTest(outsider=outsider):
                self.assertEqual(lanes.violations(tracked, ["scenarios/701/x.scn"], outsider, []),
                                 [("scenarios/701/x.scn", ["cr"])])

    def test_tracked_pipeline_branch_globs(self):
        with open(os.path.join(HERE, "lanes.toml"), encoding="utf-8") as fh:
            tracked = lanes.load(fh.read())[1]
        for branch in ("ci/queue-hold", "bot/pins", "bench-due-2h", "runner-fix", "lab-fixes", "queue-lab"):
            with self.subTest(branch=branch):
                self.assertEqual(lanes.violations(tracked, ["tools/bench/due.py", "tools/gate.sh"], branch, []), [])
                self.assertEqual(lanes.violations(tracked, ["scenarios/701/x.scn"], branch, []),
                                 [("scenarios/701/x.scn", ["cr"])])

    def test_tracked_pipeline_path_globs(self):
        with open(os.path.join(HERE, "lanes.toml"), encoding="utf-8") as fh:
            tracked = lanes.load(fh.read())[1]
        for path in ("tools/static/ratchet.py", "ops/runner/worker.sh"):
            with self.subTest(path=path):
                self.assertEqual(lanes.violations(tracked, [path], "ci/queue-hold", []), [])
                self.assertEqual(lanes.violations(tracked, [path], "cr-701", []), [(path, ["pipeline"])])

    def test_tracked_cr_path_globs(self):
        with open(os.path.join(HERE, "lanes.toml"), encoding="utf-8") as fh:
            tracked = lanes.load(fh.read())[1]
        cr_paths = (
            "crates/gx-core/src/act.rs",
            "crates/gx-core/src/act/entering.rs",
            "crates/gx-core/src/replace.rs",
            "crates/gx-core/src/replace/phase1.rs",
            "crates/gx-core/src/trigger.rs",
            "crates/gx-core/src/trigger/program.rs",
            "crates/gx-view/src/ce.rs",
            "crates/gx-view/src/ce/part.rs",
            "crates/gx-view/src/chars.rs",
            "crates/gx-view/src/repl_index.rs",
            "crates/gx-view/src/repl_index/stub.rs",
            "crates/gx-view/src/trig_index.rs",
            "crates/gx-view/src/trig_index/rebuild.rs",
        )
        for path in cr_paths:
            with self.subTest(path=path):
                self.assertEqual(lanes.violations(tracked, [path], "cr-701", []), [])
                self.assertEqual(lanes.violations(tracked, [path], "ci-x", []), [(path, ["cr"])])

    def test_front_and_compile_stay_unclaimed(self):
        with open(os.path.join(HERE, "lanes.toml"), encoding="utf-8") as fh:
            tracked = lanes.load(fh.read())[1]
        unclaimed = ["crates/gx-front/src/lower.rs", "crates/gx-compile/src/layout.rs"]
        self.assertEqual(lanes.violations(tracked, unclaimed, "other", []), [])
        self.assertEqual(lanes.violations(tracked, unclaimed + ["crates/gx-view/src/ce/part.rs"], "agy-fam13-objunion", []), [])


class Script(unittest.TestCase):
    """The script in a repository: the claims come from the base commit."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.git("init", "-q", "-b", "main")
        self.write("tools/ci/lanes.toml", TOML)
        self.write("scenarios/a.scn", "one\n")
        self.git("add", "-A")
        self.git("commit", "-q", "-m", "base")
        self.git("checkout", "-q", "-b", "agy-fam9")

    def tearDown(self):
        self.tmp.cleanup()

    def git(self, *args):
        subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@example.test", "-c", "core.hooksPath=/dev/null", *args],
                       cwd=self.tmp.name, check=True, capture_output=True)

    def write(self, path, text):
        full = os.path.join(self.tmp.name, path)
        os.makedirs(os.path.dirname(full), exist_ok=True)
        with open(full, "w", encoding="utf-8") as fh:
            fh.write(text)

    def change(self, path, text="two\n"):
        self.write(path, text)
        self.git("add", "-A")
        self.git("commit", "-q", "-m", "change")

    def run_script(self, *args, **env):
        base = {k: v for k, v in os.environ.items() if not k.startswith(("GITHUB_", "GX_", "GH_"))}
        return subprocess.run([sys.executable, os.path.join(HERE, "lanes.py"), "--base", "main", *args],
                              cwd=self.tmp.name, env={**base, **env}, capture_output=True, text=True)

    def test_a_claimed_path_fails_with_the_event_labels(self):
        self.change("scenarios/a.scn")
        p = self.run_script(GX_PR_LABELS='["auto-rebase"]', GITHUB_HEAD_REF="agy-fam9")
        self.assertEqual(p.returncode, 1, p.stdout)
        self.assertIn("lanes: scenarios/a.scn is claimed by lane cr", p.stdout)
        self.assertIn("label the pull request lane:cr (or lane-override)", p.stdout)

    def test_the_override_label_and_the_lane_label_pass(self):
        self.change("scenarios/a.scn")
        self.assertEqual(self.run_script(GX_PR_LABELS='["lane-override"]').returncode, 0)
        self.assertEqual(self.run_script("--labels", "lane:cr").returncode, 0)
        self.assertEqual(self.run_script("--labels", "", "--head-ref", "cr2-turns").returncode, 0)

    def test_live_labels_count_and_a_failed_read_falls_back_to_the_event_labels(self):
        self.change("scenarios/a.scn")
        for body, event, rc in (("echo lane:cr", "[]", 0), ("echo auto-rebase", "[]", 1), ("exit 1", '["lane:cr"]', 0), ("exit 1", "[]", 1)):
            self.write("bin/gh", "#!/bin/sh\n%s\n" % body)
            os.chmod(os.path.join(self.tmp.name, "bin/gh"), 0o755)
            env = dict(GITHUB_REF="refs/pull/7/merge", GITHUB_REPOSITORY="o/r", GX_PR_LABELS=event,
                       PATH=os.path.join(self.tmp.name, "bin") + os.pathsep + os.environ["PATH"])
            self.assertEqual(self.run_script(**env).returncode, rc, (body, event))

    def test_without_a_pull_request_it_warns(self):
        self.change("scenarios/a.scn")
        p = self.run_script()
        self.assertEqual(p.returncode, 0)
        self.assertIn("lanes: WARN 1 claimed paths", p.stdout)

    def test_a_pull_request_cannot_admit_itself(self):
        self.change("tools/ci/lanes.toml", "")
        self.change("scenarios/a.scn")
        p = self.run_script("--labels", "")
        self.assertEqual(p.returncode, 1, p.stdout)
        self.assertIn("scenarios/a.scn is claimed by lane cr", p.stdout)

    def test_a_base_with_no_claims_passes(self):
        self.git("checkout", "-q", "main")
        self.git("rm", "-q", "tools/ci/lanes.toml")
        self.git("commit", "-q", "-m", "no claims")
        self.git("checkout", "-q", "-b", "other")
        self.change("scenarios/a.scn")
        p = self.run_script("--labels", "")
        self.assertEqual(p.returncode, 0)
        self.assertIn("has no tools/ci/lanes.toml", p.stdout)


class StaleMerge(unittest.TestCase):
    def test_a_lane_file_main_gained_after_the_base_is_not_the_pull_requests(self):
        with tdb.scratch() as repo:
            tdb.git(repo, "init", "-q", "-b", "main")
            newer, _, _ = tdb.stale_merge(repo)
            toml = '[[lane]]\nname = "cr"\nbranches = ["cr[0-9]*-*"]\npaths = ["docs/rules/**"]\n'
            # the claims are read from the base the event names, which is the newer main
            tdb.git(repo, "checkout", "-q", "main")
            tdb.commit(repo, "tools/ci/lanes.toml", toml)
            newer = tdb.git(repo, "rev-parse", "HEAD")
            tdb.git(repo, "checkout", "-q", "merge")
            r = subprocess.run([sys.executable, os.path.join(HERE, "lanes.py"), "--base", newer, "--head-ref", "other",
                                "--labels", ""], cwd=repo, capture_output=True, text=True,
                               env=dict(os.environ, GITHUB_EVENT_NAME="pull_request"))
            self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
            self.assertNotIn("claimed", r.stdout)


if __name__ == "__main__":
    unittest.main()
