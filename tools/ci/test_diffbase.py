"""tools/ci/diffbase.py: the diff base of a pull request is the merge commit's first parent."""
import os
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import diffbase  # noqa: E402

PIN = "crates/gx-compile/tests/census.counts"
LANE = "docs/rules/702-b-triggers.md"


def git(repo, *args):
    p = subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@example.test", "-c", "commit.gpgsign=false",
                        "-c", "core.hooksPath=/dev/null", *args], cwd=repo, check=True, capture_output=True, text=True)
    return p.stdout.strip()


def commit(repo, path, text):
    full = os.path.join(repo, path)
    os.makedirs(os.path.dirname(full), exist_ok=True)
    with open(full, "a", encoding="utf-8") as fh:
        fh.write(text)
    git(repo, "add", "-A")
    git(repo, "commit", "-q", "-m", "touch " + path)
    return git(repo, "rev-parse", "HEAD")


def scratch():
    """A temp dir under the checkout (not /tmp)."""
    root = os.path.abspath(os.path.join(HERE, "..", ".."))
    return tempfile.TemporaryDirectory(dir=root, prefix=".tmp-diffbase-")


def stale_merge(repo):
    """main moves past the base (a pin and a lane file); the PR's merge commit has the older main as its first
    parent. Returns (the stale base the event names, the new main, the head)."""
    commit(repo, "README", "base\n")
    base = git(repo, "rev-parse", "HEAD")
    git(repo, "checkout", "-q", "-b", "pr")
    commit(repo, "crates/x.rs", "pr\n")
    pr = git(repo, "rev-parse", "HEAD")
    git(repo, "checkout", "-q", "main")
    commit(repo, PIN, "1\n")
    newer = commit(repo, LANE, "1\n")
    # GitHub's merge commit: the PR merged into the main as it was (base), with the base as first parent.
    git(repo, "checkout", "-q", "-b", "merge", base)
    git(repo, "merge", "-q", "--no-ff", "-m", "merge", pr)
    return newer, base, git(repo, "rev-parse", "HEAD")


class DiffBase(unittest.TestCase):
    def setUp(self):
        self.tmp = scratch()
        self.repo = self.tmp.name
        git(self.repo, "init", "-q", "-b", "main")
        self.env = os.environ.get("GITHUB_EVENT_NAME")
        os.environ["GITHUB_EVENT_NAME"] = "pull_request"

    def tearDown(self):
        if self.env is None:
            os.environ.pop("GITHUB_EVENT_NAME", None)
        else:
            os.environ["GITHUB_EVENT_NAME"] = self.env
        self.tmp.cleanup()

    def test_outside_a_pull_request_event_a_merge_keeps_the_given_base(self):
        # the pre-push hook after `git merge origin/main`: the first parent is the branch, not main
        newer, _, _ = stale_merge(self.repo)
        os.environ.pop("GITHUB_EVENT_NAME", None)
        self.assertEqual(diffbase.diff_base(newer, cwd=self.repo), (newer, ""))

    def test_non_merge_head_keeps_the_given_base(self):
        base = commit(self.repo, "a", "1\n")
        commit(self.repo, "b", "1\n")
        self.assertEqual(diffbase.diff_base(base, cwd=self.repo), (base, ""))

    def test_stale_first_parent_wins(self):
        newer, base, _ = stale_merge(self.repo)
        got, note = diffbase.diff_base(newer, cwd=self.repo)
        self.assertEqual(got, base)
        self.assertIn("first parent", note)
        diff = git(self.repo, "diff", "--name-only", "--no-renames", got, "HEAD").splitlines()
        self.assertEqual(diff, ["crates/x.rs"])
        # the old behaviour: main's newer files show up as the pull request's own
        old = git(self.repo, "diff", "--name-only", "--no-renames", newer, "HEAD").splitlines()
        self.assertIn(PIN, old)

    def test_matching_base_is_silent(self):
        _, base, _ = stale_merge(self.repo)
        self.assertEqual(diffbase.diff_base(base, cwd=self.repo), (base, ""))

    def test_missing_parent_that_cannot_be_fetched_falls_back(self):
        newer, base, _ = stale_merge(self.repo)
        # a shallow clone of the merge commit lacks the first parent's object only if we drop it; emulate by a
        # clone with --depth=1 (no origin object for the parent reachable locally, origin gone afterwards).
        clone = os.path.join(self.repo, "clone")
        subprocess.run(["git", "clone", "-q", "--depth=1", "file://" + self.repo, clone, "--branch", "merge"],
                       check=True, capture_output=True)
        subprocess.run(["git", "-C", clone, "remote", "set-url", "origin", "/nonexistent"], check=True)
        got, note = diffbase.diff_base(newer, cwd=clone)
        self.assertEqual(got, newer)
        self.assertIn("cannot fetch", note)

    def test_shallow_clone_fetches_the_parent(self):
        newer, base, _ = stale_merge(self.repo)
        clone = os.path.join(self.repo, "clone")
        subprocess.run(["git", "clone", "-q", "--depth=1", "file://" + self.repo, clone, "--branch", "merge"],
                       check=True, capture_output=True)
        subprocess.run(["git", "-C", clone, "config", "uploadpack.allowAnySHA1InWant", "true"], cwd=self.repo, check=True)
        subprocess.run(["git", "-C", self.repo, "config", "uploadpack.allowAnySHA1InWant", "true"], check=True)
        got, note = diffbase.diff_base(newer, cwd=clone)
        self.assertEqual(got, base)
        diff = git(clone, "diff", "--name-only", "--no-renames", got, "HEAD").splitlines()
        self.assertEqual(diff, ["crates/x.rs"])


if __name__ == "__main__":
    unittest.main()
