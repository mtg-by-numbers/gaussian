"""Tests for the owner sign-off check (tools/ci/owner_ok.py): the decision on fixtures, the one
path list against the four places that name protected paths, and the script as a run.

    python3 -m unittest tools/ci/test_owner_ok.py
"""
import io
import json
import os
import re
import subprocess
import sys
import tempfile
import unittest
from contextlib import redirect_stdout

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
FIXTURES = os.path.join(HERE, "fixtures", "owner_ok")
sys.path.insert(0, HERE)
import owner_ok  # noqa: E402

REPO = "o/r"


class Hub:
    """`gh api` over a fixture file: its pull requests, its groups, and the paths that fail.

    A fixture is {"pulls": {N: {head, author, type, labels, files}}, "groups": {"BASE...HEAD":
    [N]}, "errors": ["path"]}. A read no fixture answers is an error too, so a check that reads
    something unexpected fails here instead of quietly passing.
    """

    def __init__(self, name, repo=REPO):
        with open(os.path.join(FIXTURES, name), encoding="utf-8") as fh:
            self.doc = json.load(fh)
        self.repo, self.asked = repo, []

    def __call__(self, path):
        self.asked.append(path)
        if path in self.doc.get("errors", []):
            raise owner_ok.ApiError("gh api %s: HTTP 502 Bad Gateway" % path)
        m = re.match(r"^repos/%s/pulls/(\d+)(/files\?per_page=100)?$" % re.escape(self.repo), path)
        if m:
            pull = self.doc.get("pulls", {}).get(m.group(1))
            if pull is None:
                raise owner_ok.ApiError("gh api %s: HTTP 404 Not Found" % path)
            if m.group(2):
                return [[{"filename": f} for f in pull["files"]]]
            return [{"number": int(m.group(1)), "head": {"ref": pull["head"]},
                     "user": {"login": pull["author"], "type": pull["type"]},
                     "labels": [{"name": n} for n in pull["labels"]]}]
        m = re.match(r"^repos/%s/compare/(.+)$" % re.escape(self.repo), path)
        if m and m.group(1) in self.doc.get("groups", {}):
            return [{"commits": [{"sha": "%039d1" % int(n), "commit": {"message": "a change (#%d)\n\nbody" % int(n)}}
                                 for n in self.doc["groups"][m.group(1)]]}]
        raise owner_ok.ApiError("gh api %s: no such read in the fixture" % path)


def call(argv, env, api):
    """(exit status, output) of main over any fake API."""
    buf = io.StringIO()
    with redirect_stdout(buf):
        rc = owner_ok.main(argv, env, api)
    return rc, buf.getvalue()


def run(name, *argv, env=None):
    """(exit status, output) of the check over one fixture, as the gate runs it."""
    buf = io.StringIO()
    with redirect_stdout(buf):
        rc = owner_ok.main(list(argv), env if env is not None else {"GITHUB_REPOSITORY": REPO}, Hub(name))
    return rc, buf.getvalue()


class Decision(unittest.TestCase):
    """The five answers the gate needs: an unlabelled non-protected diff and a labelled protected diff pass,
    the pins bot passes, a protected diff without the label fails, and an API error fails (closed)."""

    def test_a_labelled_pull_request_with_a_protected_path_passes(self):
        rc, out = run("labelled.json", "--pr", "1514")
        self.assertEqual(rc, 0, out)
        self.assertIn("owner-ok: #1514 (agy-m1l-18b-counted-reductions) carries owner-ok", out)
        self.assertIn("owner-ok: ok", out)

    def test_an_unlabelled_pull_request_fails_and_names_every_protected_path(self):
        rc, out = run("unlabelled.json", "--pr", "1517")
        self.assertEqual(rc, 1, out)
        self.assertIn("owner-ok:   .github/workflows/pages.yml", out)
        self.assertIn("owner-ok:   crates/gx-ir/src/effect.rs", out)
        self.assertIn("owner-ok:   crates/gx-ir/src/lib.rs", out)
        self.assertNotIn("exec/pay.rs", out)  # not protected: never named
        self.assertIn("which need the owner's sign-off and the label owner-ok", out)
        self.assertIn("owner-ok: FAIL #1517 needs the owner's sign-off and the label owner-ok", out)

    def test_the_label_added_after_a_failure_passes_the_re_run(self):
        self.assertEqual(run("unlabelled.json", "--pr", "1517")[0], 1)
        rc, out = run("relabelled.json", "--pr", "1517")
        self.assertEqual(rc, 0, out)
        self.assertIn("owner-ok: #1517 (agy-m1l-28-mandatory-payment) carries owner-ok", out)

    def test_a_merge_group_is_checked_pull_request_by_pull_request(self):
        rc, out = run("group-one-unlabelled.json", "--event", "merge_group", "--base", "b0a1", "--head", "h0a1")
        self.assertEqual(rc, 1, out)
        self.assertIn("owner-ok: the group b0a1...h0a1 holds #1514, #1517", out)
        self.assertIn("owner-ok: #1514 (agy-m1l-18b-counted-reductions) carries owner-ok", out)
        self.assertIn("owner-ok:   tools/gate.sh", out)
        self.assertIn("owner-ok: FAIL #1517 needs the owner's sign-off and the label owner-ok", out)

    def test_the_pins_bot_may_write_the_derived_pins(self):
        rc, out = run("pins-bot.json", "--pr", "1510")
        self.assertEqual(rc, 0, out)
        self.assertIn("owner-ok: #1510 (bot/pins) is the pins bot's branch (gaussian-pins[bot]) and changes the "
                      "derived pins only", out)

    def test_a_file_outside_the_derived_pins_on_the_pins_branch_fails(self):
        rc, out = run("pins-bot-extra.json", "--pr", "1510")
        self.assertEqual(rc, 1, out)
        self.assertIn("owner-ok:   crates/gx-ir/src/lib.rs", out)
        self.assertNotIn("census.counts", out)  # derived: not named
        self.assertIn("the owner's sign-off and the label owner-ok", out)

    def test_only_the_pins_branch_is_exempt(self):
        pull = {"number": 3, "head": "bot/other", "author": "gaussian-pins[bot]", "bot": True, "labels": [],
                "files": ["crates/gx-ir/src/lib.rs"]}
        self.assertEqual(owner_ok.verdict(pull), ("protected", ["crates/gx-ir/src/lib.rs"]))
        pull["head"] = "bot/pins"
        pull["labels"] = ["owner-ok"]
        self.assertEqual(owner_ok.verdict(pull), ("bot", ["crates/gx-ir/src/lib.rs"]))  # a non-pin file: still no

    def test_it_reads_a_group_once_and_each_pull_request_twice(self):
        """A compare for the group, then the metadata and the files of each pull request: the fewest reads
        that still catch a label added while the group waits."""
        hub = Hub("group-one-unlabelled.json")
        buf = io.StringIO()
        with redirect_stdout(buf):
            owner_ok.main(["--event", "merge_group", "--base", "b0a1", "--head", "h0a1"],
                          {"GITHUB_REPOSITORY": REPO}, hub)
        self.assertEqual(hub.asked, ["repos/o/r/compare/b0a1...h0a1", "repos/o/r/pulls/1514",
                                     "repos/o/r/pulls/1514/files?per_page=100", "repos/o/r/pulls/1517",
                                     "repos/o/r/pulls/1517/files?per_page=100"])

    def test_an_api_error_fails_closed_with_its_reason(self):
        """Fail closed (tracker A2): a GitHub error is a FAIL that names the reason, never a pass."""
        rc, out = run("api-error.json", "--event", "merge_group", "--base", "b0a1", "--head", "h0a1")
        self.assertEqual(rc, 1, out)
        self.assertIn("owner-ok: FAIL api error: gh api repos/o/r/pulls/1516/files?per_page=100: HTTP 502 Bad Gateway",
                      out)
        self.assertIn("gate: FAIL owner-ok (api error: gh api repos/o/r/pulls/1516/files?per_page=100: "
                      "HTTP 502 Bad Gateway)", out)
        self.assertNotIn("owner-ok: ok", out)
        self.assertNotIn("PASS", out)

    def test_an_api_error_on_a_pull_request_fails(self):
        def api(path):
            raise owner_ok.ApiError("gh api %s: HTTP 502 Bad Gateway" % path)

        rc, out = call(["--pr", "1517"], {"GITHUB_REPOSITORY": REPO}, api)
        self.assertEqual(rc, 1, out)
        self.assertIn("gate: FAIL owner-ok (api error: gh api repos/o/r/pulls/1517: HTTP 502 Bad Gateway)", out)

    def test_an_answer_that_is_not_json_fails(self):
        def api(path):
            raise owner_ok.ApiError("gh api %s: unreadable answer (Expecting value)" % path)

        rc, out = call(["--pr", "1517"], {"GITHUB_REPOSITORY": REPO}, api)
        self.assertEqual(rc, 1, out)
        self.assertIn("gate: FAIL owner-ok (api error: gh api repos/o/r/pulls/1517: unreadable answer", out)

    def test_an_answer_of_the_wrong_shape_fails_as_an_api_error(self):
        """JSON that parses but is not a pull request's files (a list of strings, a page with no filename)."""
        for files in ([["just-a-string"]], [[{"name": "no filename key"}]], [{"message": "rate limited"}]):
            def api(path, files=files):
                if path.endswith("/files?per_page=100"):
                    return files
                return [{"head": {"ref": "x"}, "user": {"login": "a", "type": "User"}, "labels": []}]

            with self.subTest(files=files):
                rc, out = call(["--pr", "1517"], {"GITHUB_REPOSITORY": REPO}, api)
                self.assertEqual(rc, 1, out)
                self.assertIn("gate: FAIL owner-ok (api error: pull request #1517: unreadable answer", out)

    def test_a_group_compare_of_the_wrong_shape_fails_as_an_api_error(self):
        rc, out = call(["--event", "merge_group", "--base", "b0a1", "--head", "h0a1"], {"GITHUB_REPOSITORY": REPO},
                       lambda path: ["not a page"])
        self.assertEqual(rc, 1, out)
        self.assertIn("gate: FAIL owner-ok (api error: compare b0a1...h0a1: unreadable answer", out)

    def test_a_missing_token_in_actions_fails_before_any_read(self):
        env = {"GITHUB_REPOSITORY": REPO, "GITHUB_ACTIONS": "true"}
        rc, out = call(["--pr", "1517"], env, lambda path: self.fail("no read without a token"))
        self.assertEqual(rc, 1, out)
        self.assertIn("gate: FAIL owner-ok (api error: no GH_TOKEN or GITHUB_TOKEN in the step's environment)", out)
        rc, out = run("labelled.json", "--pr", "1514", env={**env, "GH_TOKEN": "t"})
        self.assertEqual(rc, 0, out)

    def test_a_group_commit_that_names_no_pull_request_is_an_error(self):
        def api(path):
            return [{"commits": [{"sha": "a" * 40, "commit": {"message": "a hand commit with no number"}}]}]

        buf = io.StringIO()
        with redirect_stdout(buf):
            rc = owner_ok.main(["--event", "merge_group", "--base", "b0a1", "--head", "h0a1"],
                               {"GITHUB_REPOSITORY": REPO}, api)
        self.assertEqual(rc, 1)
        self.assertIn("names no pull request", buf.getvalue())

    def test_a_merge_group_without_a_base_fails(self):
        buf = io.StringIO()
        with redirect_stdout(buf):
            rc = owner_ok.main(["--event", "merge_group"], {"GITHUB_REPOSITORY": REPO},
                               lambda path: self.fail("no API call without a base"))
        self.assertEqual(rc, 1)
        self.assertIn("a merge group needs --base", buf.getvalue())

    def test_no_pull_request_here_is_a_skip_not_a_failure(self):
        buf = io.StringIO()
        with redirect_stdout(buf):
            rc = owner_ok.main([], {}, lambda path: self.fail("no API call outside a pull request"))
        self.assertEqual(rc, 0)
        self.assertIn("owner-ok: SKIP no pull request here", buf.getvalue())

    def test_the_event_names_the_pull_request(self):
        env = {"GITHUB_REPOSITORY": REPO, "GITHUB_EVENT_NAME": "pull_request", "GITHUB_REF": "refs/pull/1514/merge"}
        rc, out = run("labelled.json", env=env)
        self.assertEqual(rc, 0, out)
        self.assertIn("owner-ok: #1514 (agy-m1l-18b-counted-reductions) carries owner-ok", out)
        self.assertEqual(run("labelled.json", env={**env, "GITHUB_REF": "refs/heads/main"})[0], 1)


class Paths(unittest.TestCase):
    def test_a_directory_entry_covers_what_is_under_it_and_a_file_entry_only_itself(self):
        self.assertEqual(owner_ok.entry(".github/workflows/gate.yml"), ".github/")
        self.assertEqual(owner_ok.entry("tools/gate.sh"), "tools/gate.sh")
        self.assertIsNone(owner_ok.entry("tools/gate.sh.bak"))
        self.assertIsNone(owner_ok.entry("crates/gx-ir/src"))  # the directory itself is not a file in it
        self.assertEqual(owner_ok.entry("crates/gx-ir/src/lib.rs"), "crates/gx-ir/src/")
        self.assertIsNone(owner_ok.entry("crates/gx-state/src/event/emit/mod.rs"))  # event.rs only
        self.assertEqual(owner_ok.entry("crates/gx-state/src/event.rs"), "crates/gx-state/src/event.rs")

    def test_the_list_prints_and_holds_no_duplicate(self):
        self.assertEqual(len(set(owner_ok.PROTECTED)), len(owner_ok.PROTECTED))
        buf = io.StringIO()
        with redirect_stdout(buf):
            self.assertEqual(owner_ok.main(["--list"], {}, lambda path: self.fail(path)), 0)
        self.assertEqual(buf.getvalue().split(), list(owner_ok.PROTECTED))

    def test_every_source_of_the_list_names_nothing_it_lacks(self):
        for source, named in ((".github/CODEOWNERS", codeowners()), (".mergify.yml", mergify()),
                              ("tools/ci/queue.sh", queue_sh()), ("AGENTS.md", agents_md())):
            for path in named:
                with self.subTest(source=source, path=path):
                    self.assertTrue(covers(path), "%s protects %s, which owner_ok.PROTECTED lacks" % (source, path))

    def test_codeowners_names_exactly_the_list(self):
        """CODEOWNERS and PROTECTED agree both ways: GitHub's review rule and the gate's check cover the same paths."""
        self.assertEqual(sorted(codeowners()), sorted(owner_ok.PROTECTED))

    def test_contributing_names_exactly_the_list(self):
        """CONTRIBUTING.md section 4 item 3, the list a contributor reads, names every entry and no other path."""
        named = contributing_md()
        for p in owner_ok.PROTECTED:
            with self.subTest(missing=p):
                self.assertIn(p, named, "CONTRIBUTING.md section 4 item 3 does not name %s" % p)
        for t in named:
            with self.subTest(extra=t):
                self.assertTrue(covers(t), "CONTRIBUTING.md protects %s, which owner_ok.PROTECTED lacks" % t)

    def test_the_gate_s_own_checks_are_protected(self):
        """Tracker A3: the policy checks and their baselines are protected, so a pull request cannot weaken the
        check that judges it without the owner's sign-off."""
        for path in ("tools/ci/owner_ok.py", "tools/ci/benched.py", "tools/ci/lanes.py", "tools/ci/verdict.py",
                     "tools/ci/lanes.toml", "tools/static/ratchet.py", "tools/static/baseline/ratchet.txt",
                     "tools/static/baseline/test-times-waivers.txt", "tools/gate.sh", ".github/workflows/gate.yml"):
            with self.subTest(path=path):
                self.assertIsNotNone(owner_ok.entry(path))
                self.assertTrue(os.path.exists(os.path.join(ROOT, path)), "%s moved: update this test" % path)


def covers(token):
    """Whether PROTECTED covers a path one of the four sources names (a bare filename by suffix)."""
    if owner_ok.entry(token):
        return True
    if "/" in token:  # a path, and no entry covers it
        return False
    return any(p.endswith("/" + token) for p in owner_ok.PROTECTED)  # AGENTS.md's wrapped prose


def read(*parts):
    with open(os.path.join(ROOT, *parts), encoding="utf-8") as fh:
        return fh.read()


def codeowners():
    """The paths .github/CODEOWNERS protects, without its leading /."""
    out = []
    for line in read(".github", "CODEOWNERS").splitlines():
        line = line.split("#")[0].strip()
        if line:
            out.append(line.split()[0].lstrip("/"))
    return out


def mergify():
    """The paths .mergify.yml's queue condition refuses without the label."""
    out = []
    for line in read(".mergify.yml").splitlines():
        m = re.match(r"^\s*-\s+-files~?=\^?(.*?)\$?\s*$", line)
        if m:
            out.append(m.group(1).replace("\\", ""))
    return out


def queue_sh():
    """The paths tools/ci/queue.sh's protected_patterns names: CODEOWNERS plus its own echoes."""
    m = re.search(r"^protected_patterns\(\) \{\n(.*?)^\}", read("tools", "ci", "queue.sh"), re.S | re.M)
    if not m:
        raise AssertionError("tools/ci/queue.sh has no protected_patterns function: update this test")
    body = m.group(1)
    if not re.search(r"\$GX_CODEOWNERS", body):
        raise AssertionError("tools/ci/queue.sh no longer reads CODEOWNERS: update this test with its own list")
    return codeowners() + re.findall(r'echo "([^"]+)"', body)


def contributing_md():
    """The path-like backticked tokens of CONTRIBUTING.md section 4 item 3 ("Protected paths")."""
    m = re.search(r"^3\. \*\*Protected paths\*\*(.*?)^4\. ", read("CONTRIBUTING.md"), re.S | re.M)
    if not m:
        raise AssertionError('CONTRIBUTING.md section 4 has no item 3 "Protected paths": update this test')
    return [t for t in re.findall(r"`([^`]+)`", m.group(1)) if "/" in t or t.startswith(".")]

def agents_md():
    """The paths AGENTS.md's "Protected paths" list names, from its bullet lines alone."""
    m = re.search(r"^## Protected paths.*?$(.*?)^## ", read("AGENTS.md"), re.S | re.M)
    if not m:
        raise AssertionError('AGENTS.md has no "Protected paths" section: update this test')
    out = []
    for line in m.group(1).splitlines():
        if line.startswith("- "):
            out += [t for t in re.findall(r"`([^`]+)`", line) if not t.startswith("@")]
    return out


class Script(unittest.TestCase):
    """The script as the gate runs it: a `gh` that fails, is missing or prints junk fails the step."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tmp = tmp.name

    def check(self, *args, body="exit 0", actions=False):
        gh = os.path.join(self.tmp, "gh")
        with open(gh, "w", encoding="utf-8") as fh:
            fh.write("#!/bin/sh\n%s\n" % body)
        os.chmod(gh, 0o755)
        env = {k: v for k, v in os.environ.items() if not k.startswith(("GITHUB_", "GH_", "GX_"))}
        env["PATH"] = self.tmp + os.pathsep + env["PATH"]
        env["GITHUB_REPOSITORY"] = REPO
        if actions:
            env["GITHUB_ACTIONS"] = "true"
        return subprocess.run([sys.executable, os.path.join(HERE, "owner_ok.py"), *args],
                              cwd=ROOT, env=env, capture_output=True, text=True)

    def test_a_failing_gh_fails_with_its_reason(self):
        p = self.check("--pr", "1517", body="echo 'gh: Not Found (HTTP 404)' >&2; exit 1")
        self.assertEqual(p.returncode, 1, p.stdout + p.stderr)
        self.assertIn("gate: FAIL owner-ok (api error: gh api repos/o/r/pulls/1517: gh: Not Found (HTTP 404))", p.stdout)

    def test_a_missing_gh_fails_with_its_reason(self):
        p = self.check("--pr", "1517", body='rm -f "$0"; exit 127')
        self.assertEqual(p.returncode, 1, p.stdout + p.stderr)
        self.assertIn("gate: FAIL owner-ok (api error: gh api", p.stdout)

    def test_a_gh_that_prints_junk_fails(self):
        p = self.check("--pr", "1517", body="echo '<html>502</html>'")
        self.assertEqual(p.returncode, 1, p.stdout + p.stderr)
        self.assertIn("gate: FAIL owner-ok (api error: gh api repos/o/r/pulls/1517: unreadable answer", p.stdout)

    def test_a_gh_without_a_login_fails(self):
        p = self.check("--pr", "1517", body="echo 'To get started with GitHub CLI, please run:  gh auth login' >&2; exit 4")
        self.assertEqual(p.returncode, 1, p.stdout + p.stderr)
        self.assertIn("gate: FAIL owner-ok (api error: gh api repos/o/r/pulls/1517: To get started", p.stdout)

    def test_actions_without_a_token_fails(self):
        p = self.check("--pr", "1517", body="echo 'should not be called' >&2; exit 1", actions=True)
        self.assertEqual(p.returncode, 1, p.stdout + p.stderr)
        self.assertIn("gate: FAIL owner-ok (api error: no GH_TOKEN or GITHUB_TOKEN", p.stdout)

    def test_no_event_and_no_pull_request_skips(self):
        p = self.check()
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("owner-ok: SKIP no pull request here", p.stdout)


if __name__ == "__main__":
    unittest.main()
