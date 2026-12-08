"""Tests for tools/ci/lab.sh and for tools/ci/labkit/test_lab.py (the file the gate's lab hook runs on
the lab branch). lab.sh runs against a fake `gh` first on PATH and a throwaway bare repository under
.spike/ (its "remote"), so no write path reaches the real repository.

    python3 -m unittest tools/ci/test_lab.py
"""
import json
import os
import re
import shutil
import signal
import stat
import subprocess
import sys
import tempfile
import time
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
LAB = os.path.join(HERE, "lab.sh")
KIT = os.path.join(HERE, "labkit")
KIT_TEST = os.path.join(KIT, "test_lab.py")
BATCH = os.path.join(ROOT, "ops", "queue", "ruleset-batch.json")
SCRATCH = os.path.join(ROOT, ".spike", "lab-test")
WRITE = re.compile(r"^gh (label create|pr create|pr close|api -X)")
GIT_ENV = {"GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1", "GIT_TERMINAL_PROMPT": "0"}

FAKE_GH = r'''#!%(py)s
import json, os, sys
d = os.environ["FAKE"]
sp = os.path.join(d, "state.json")
S = json.load(open(sp))
a = sys.argv[1:]
j = " ".join(a)
with open(os.path.join(d, "calls"), "a") as f:
    f.write("gh " + j + "\n")


def save():
    json.dump(S, open(sp, "w"))


def opt(name):
    return a[a.index(name) + 1]


if a[:2] == ["label", "list"]:
    print("\n".join(S["labels"]))
elif a[:2] == ["label", "create"]:
    S["labels"].append(a[2])
    save()
elif a[:2] == ["pr", "create"]:
    if "fail_create_after" in S and len(S["prs"]) >= S["fail_create_after"]:
        sys.stderr.write("fake gh: pull request refused\n")
        sys.exit(1)
    S["next"] += 1
    n = str(S["next"])
    S["prs"][n] = {"state": "OPEN", "labels": [], "head": opt("--head"), "base": opt("--base"),
                   "title": opt("--title"), "body": opt("--body"), "draft": "--draft" in a,
                   "pr": "SUCCESS", "gate": "none"}
    save()
    print("https://github.com/owner/repo/pull/" + n)
elif a[:2] == ["pr", "close"]:
    S["prs"][a[2]]["state"] = "CLOSED"
    save()
elif a[:2] == ["pr", "view"]:
    p, field = S["prs"][a[2]], opt("--json")
    if field == "state":
        print(p["state"])
    elif field == "labels":
        print(",".join(p["labels"]))
    elif field == "statusCheckRollup":
        print(p["gate"] if '"gate"' in opt("--jq") else p["pr"])
elif a[:3] == ["api", "-X", "POST"] and a[3].endswith("/rulesets"):
    body = json.load(sys.stdin)
    S["rulesets"]["77"] = body
    save()
    print("77")
elif a[:2] == ["api", "repos/owner/repo/rulesets"]:
    want = opt("--jq").split('==\"')[1].split('\"')[0]
    print("\n".join(i for i, b in S["rulesets"].items() if b.get("name") == want))
elif a[:3] == ["api", "-X", "DELETE"]:
    S["rulesets"].pop(a[3].rsplit("/", 1)[1], None)
    save()
else:
    sys.exit(3)
'''

# A stand-in for tools/ci/queue.sh: `add N...` is logged, then by MODE the pull requests merge
# ("merge"), the call fails ("fail") or nothing happens ("hang": they stay open).
FAKE_QUEUE = r'''#!%(py)s
import json, os, sys
d = os.environ["FAKE"]
with open(os.path.join(d, "calls"), "a") as f:
    f.write("queue " + " ".join(sys.argv[1:]) + "\n")
mode = os.environ.get("QUEUE_MODE", "merge")
if mode == "fail":
    sys.exit(1)
if mode == "merge":
    sp = os.path.join(d, "state.json")
    S = json.load(open(sp))
    for n in sys.argv[2:]:
        S["prs"][n]["state"] = "MERGED"
    json.dump(S, open(sp, "w"))
'''


def read(path):
    with open(path) as f:
        return f.read()


def git(*args, cwd=None):
    env = dict(os.environ, **GIT_ENV)
    return subprocess.run(["git", *args], cwd=cwd, env=env, capture_output=True, text=True, check=True).stdout


class Lab(unittest.TestCase):
    def setUp(self):
        os.makedirs(SCRATCH, exist_ok=True)
        self.tmp = tempfile.mkdtemp(prefix="t-", dir=SCRATCH)
        self.addCleanup(shutil.rmtree, self.tmp)
        bindir = os.path.join(self.tmp, "bin")
        os.makedirs(bindir)
        gh = os.path.join(bindir, "gh")
        with open(gh, "w") as f:
            f.write(FAKE_GH % {"py": sys.executable})
        os.chmod(gh, os.stat(gh).st_mode | stat.S_IXUSR)
        self.queue = os.path.join(bindir, "queue")
        with open(self.queue, "w") as f:
            f.write(FAKE_QUEUE % {"py": sys.executable})
        os.chmod(self.queue, os.stat(self.queue).st_mode | stat.S_IXUSR)
        # the throwaway remote: a bare repository seeded with main and one unrelated branch
        self.remote = os.path.join(self.tmp, "remote.git")
        seed = os.path.join(self.tmp, "seed")
        git("init", "-q", "--bare", "-b", "main", self.remote)
        git("init", "-q", "-b", "main", seed)
        os.makedirs(os.path.join(seed, ".github"))
        with open(os.path.join(seed, ".github", "CODEOWNERS"), "w") as f:
            f.write("/docs/glossary.md @team\n")
        with open(os.path.join(seed, "README"), "w") as f:
            f.write("seed\n")
        git("add", "-A", cwd=seed)
        git("-c", "user.name=t", "-c", "user.email=t@example.invalid", "commit", "-q", "-m", "seed", cwd=seed)
        git("push", "-q", self.remote, "main", "main:feature/unrelated", cwd=seed)
        self.labdir = os.path.join(self.tmp, "state")
        self.env = {k: os.environ[k] for k in ("PATH", "LANG", "LC_ALL") if k in os.environ}
        self.env.update(GIT_ENV)
        self.env.update(PATH=bindir + os.pathsep + os.environ["PATH"], HOME=self.tmp, FAKE=self.tmp,
                        GX_REPO="owner/repo", GX_LAB_REMOTE=self.remote, GX_LAB_DIR=self.labdir,
                        GX_LAB_STAMP="20260101000000", GX_LAB_QUEUE=self.queue, GX_LAB_POLL="1", GX_LAB_WAIT="60")
        self.state = {"labels": ["bug"], "prs": {}, "next": 100, "rulesets": {}}
        self.save()

    def save(self):
        with open(os.path.join(self.tmp, "state.json"), "w") as f:
            json.dump(self.state, f)

    def load(self):
        return json.loads(read(os.path.join(self.tmp, "state.json")))

    def lab(self, *args):
        return subprocess.run([LAB, *args], capture_output=True, text=True, env=self.env, timeout=120)

    def calls(self):
        p = os.path.join(self.tmp, "calls")
        return read(p).splitlines() if os.path.exists(p) else []

    def writes(self):
        return [c for c in self.calls() if WRITE.match(c)]

    def heads(self):
        out = git("ls-remote", "--heads", self.remote)
        return sorted(line.split("refs/heads/")[1] for line in out.splitlines())

    def files(self, branch):
        out = git("diff", "--name-only", "main", branch, cwd=self.remote)
        return out.split()

    def setup_lab(self):
        r = self.lab("setup", "--apply")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)

    def case(self, name):
        r = self.lab("case", name, "--apply")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        return r.stdout


class Setup(Lab):
    def test_dry_run_writes_nothing(self):
        r = self.lab("setup")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("gh label create queue", r.stdout)
        self.assertIn("gh label create owner-ok", r.stdout)
        self.assertIn("push -q origin queue-lab", r.stdout)
        self.assertEqual(self.writes(), [])
        self.assertEqual(self.heads(), ["feature/unrelated", "main"])
        self.assertFalse(os.path.exists(self.labdir))

    def test_apply_makes_the_branch_with_one_commit_and_the_labels(self):
        self.setup_lab()
        self.assertEqual(self.load()["labels"], ["bug", "queue", "owner-ok"])
        self.assertIn("queue-lab", self.heads())
        self.assertEqual(git("rev-list", "--count", "main..queue-lab", cwd=self.remote).strip(), "1")
        self.assertEqual(sorted(self.files("queue-lab")),
                         ["tools/ci/lab/budget.txt", "tools/ci/lab/parts/.keep", "tools/ci/lab/test_lab.py"])
        self.assertEqual(git("show", "queue-lab:tools/ci/lab/test_lab.py", cwd=self.remote), read(KIT_TEST))
        self.assertEqual(git("show", "queue-lab:tools/ci/lab/budget.txt", cwd=self.remote).strip(), "100")
        self.assertTrue(os.path.isdir(os.path.join(self.labdir, "clone")))

    def test_a_present_label_is_not_created_again(self):
        self.state["labels"] = ["queue"]
        self.save()
        self.setup_lab()
        self.assertEqual([c for c in self.writes() if c.startswith("gh label")],
                         ["gh label create owner-ok --repo owner/repo --color 0e8a16 --description merge queue lab"])

    def test_refuses_when_the_branch_exists(self):
        self.setup_lab()
        before = self.heads()
        n = len(self.writes())
        for args in (("setup",), ("setup", "--apply")):
            r = self.lab(*args)
            self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
            self.assertIn("already exists", r.stderr)
        self.assertEqual((self.heads(), len(self.writes())), (before, n))


class Cases(Lab):
    def setUp(self):
        super().setUp()
        self.setup_lab()

    def recorded(self):
        return [line.split("\t") for line in read(os.path.join(self.labdir, "cases.tsv")).splitlines()]

    def test_dry_run_creates_nothing(self):
        n = len(self.writes())
        r = self.lab("case", "docs")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("gh pr create", r.stdout)
        self.assertIn("expect: one batch of 3", r.stdout)
        self.assertEqual(len(self.writes()), n)
        self.assertEqual(self.heads(), ["feature/unrelated", "main", "queue-lab"])
        self.assertFalse(os.path.exists(os.path.join(self.labdir, "cases.tsv")))

    def test_docs_is_three_notes_in_order(self):
        out = self.case("docs")
        self.assertIn("queue in this order: #101 #102 #103", out)
        self.assertIn("expect: one batch of 3; the test group says SKIP", out)
        prs = self.load()["prs"]
        self.assertEqual([prs[n]["title"] for n in ("101", "102", "103")], ["lab docs 1", "lab docs 2", "lab docs 3"])
        self.assertEqual({p["base"] for p in prs.values()}, {"queue-lab"})
        self.assertIn("synthetic", prs["101"]["body"])
        self.assertIn("never merges to main", prs["101"]["body"])
        self.assertEqual([r[:2] + r[3:] for r in self.recorded()],
                         [["docs", "101", "note"], ["docs", "102", "note"], ["docs", "103", "note"]])

    def test_each_pr_is_one_commit_on_the_lab_branch(self):
        self.case("docs")
        for n in (1, 2, 3):
            branch = "lab/docs-%d-20260101000000" % n
            self.assertIn(branch, self.heads())
            self.assertEqual(git("rev-list", "--count", "queue-lab.." + branch, cwd=self.remote).strip(), "1")
            diff = git("diff", "--name-only", "queue-lab", branch, cwd=self.remote).split()
            self.assertEqual(diff, ["tools/ci/lab/notes/docs_%d_20260101000000.md" % n])

    def head_files(self, name, n):
        branch = [r[2] for r in self.recorded() if r[0] == name][n]
        return git("diff", "--name-only", "queue-lab", branch, cwd=self.remote).split(), branch

    def test_one_and_handmerge_and_draft(self):
        self.assertIn("queue in this order: #101", self.case("one"))
        self.assertIn("#102", self.case("handmerge"))
        out = self.case("draft")
        self.assertIn("no gate job starts at all", out)
        prs = self.load()["prs"]
        self.assertEqual([prs[n]["draft"] for n in ("101", "102", "103")], [False, False, True])

    def test_crate_adds_one_test_file_with_the_install_line(self):
        self.case("crate")
        files, branch = self.head_files("crate", 0)
        self.assertEqual(files, ["crates/gx-log/tests/lab_crate_1_20260101000000.rs"])
        text = git("show", branch + ":" + files[0], cwd=self.remote)
        self.assertEqual(text.splitlines()[0], "gx_alloc::install!();")
        self.assertEqual(text.count("#[test]"), 1)

    def test_pair_is_two_parts_of_weight_60(self):
        out = self.case("pair")
        self.assertIn("#101 #102", out)
        for i in (0, 1):
            files, branch = self.head_files("pair", i)
            self.assertEqual(len(files), 1)
            self.assertTrue(files[0].startswith("tools/ci/lab/parts/pair_"))
            self.assertEqual(git("show", branch + ":" + files[0], cwd=self.remote), "weight=60\n")

    def test_textual_rewrites_the_one_line_differently(self):
        self.case("textual")
        lines = []
        for i in (0, 1):
            files, branch = self.head_files("textual", i)
            self.assertEqual(files, ["tools/ci/lab/budget.txt"])
            lines.append(git("show", branch + ":" + files[0], cwd=self.remote))
        self.assertNotEqual(lines[0], lines[1])
        self.assertTrue(all(len(x.splitlines()) == 1 and x.split()[0] == "100" for x in lines), lines)

    def test_culprit_is_fifth_of_eight(self):
        out = self.case("culprit")
        self.assertIn("queue in this order: #101 #102 #103 #104 #105 #106 #107 #108", out)
        rows = self.recorded()
        self.assertEqual(len(rows), 8)
        self.assertEqual([r[3] for r in rows], ["note"] * 4 + ["culprit"] + ["note"] * 3)
        files, branch = self.head_files("culprit", 4)
        self.assertEqual(git("show", branch + ":" + files[0], cwd=self.remote), "culprit=1\n")
        self.assertEqual(rows[4][1], "105")
        self.assertIn("at most 4 gate runs", out)

    def test_timeout_has_one_part_with_timeout_once(self):
        self.case("timeout")
        rows = self.recorded()
        self.assertEqual([r[3] for r in rows], ["note", "note", "timeout"])
        files, branch = self.head_files("timeout", 2)
        self.assertEqual(git("show", branch + ":" + files[0], cwd=self.remote), "timeout_once=1\n")

    def test_hotfix_is_on_a_hotfix_branch_and_queued_last(self):
        out = self.case("hotfix")
        self.assertIn("queue in this order: #101 #102 #103", out)
        rows = self.recorded()
        self.assertEqual([r[2] for r in rows],
                         ["lab/hotfix-1-20260101000000", "lab/hotfix-2-20260101000000", "hotfix/lab-20260101000000"])
        self.assertEqual(rows[2][3], "hotfix")
        self.assertIn("hotfix/lab-20260101000000", self.heads())
        self.assertEqual(self.load()["prs"]["103"]["head"], "hotfix/lab-20260101000000")

    def test_protected_adds_one_comment_line_to_codeowners(self):
        self.case("protected")
        files, branch = self.head_files("protected", 0)
        self.assertEqual(files, [".github/CODEOWNERS"])
        diff = git("diff", "queue-lab", branch, cwd=self.remote)
        added = [line for line in diff.splitlines() if line.startswith("+") and not line.startswith("+++")]
        self.assertEqual(len(added), 1)
        self.assertTrue(added[0].startswith("+# lab "))

    def test_an_unknown_case_is_a_usage_error(self):
        for args in (("case",), ("case", "nope"), ("case", "docs", "--bogus"), ("bogus",), ("ruleset", "--bogus")):
            self.assertEqual(self.lab(*args).returncode, 2, args)

    def test_case_needs_the_lab_branch(self):
        self.assertEqual(self.lab("teardown", "--apply").returncode, 0)
        r = self.lab("case", "one", "--apply")
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("run setup first", r.stderr)

    def test_list_reads_only(self):
        self.case("docs")
        self.state = self.load()
        self.state["prs"]["102"]["labels"] = ["queue"]
        self.state["prs"]["102"]["gate"] = "SUCCESS"
        self.save()
        n = len(self.writes())
        r = self.lab("list")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        rows = r.stdout.splitlines()
        self.assertEqual(len(rows), 3)
        self.assertIn("#101  docs (note)", rows[0])
        self.assertIn("labels: none  pr: SUCCESS  gate: none", rows[0])
        self.assertIn("labels: queue  pr: SUCCESS  gate: SUCCESS", rows[1])
        self.assertEqual(len(self.writes()), n)


class Teardown(Lab):
    def test_closes_and_deletes_exactly_the_recorded(self):
        self.setup_lab()
        self.case("docs")
        self.case("hotfix")
        self.assertEqual(self.lab("ruleset", "--apply").returncode, 0)
        # a pull request the lab did not make stays open, and so does an already merged one
        self.state = self.load()
        self.state["prs"]["900"] = dict(self.state["prs"]["101"], title="not ours")
        self.state["prs"]["102"]["state"] = "MERGED"
        self.save()
        r = self.lab("teardown")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("nothing changed", r.stdout)
        self.assertEqual(self.load()["prs"]["101"]["state"], "OPEN")
        self.assertIn("lab/docs-1-20260101000000", self.heads())
        r = self.lab("teardown", "--apply")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        closes = [c for c in self.writes() if c.startswith("gh pr close")]
        self.assertEqual(closes, ["gh pr close %d --repo owner/repo" % n for n in (101, 103, 104, 105, 106)])
        prs = self.load()["prs"]
        self.assertEqual({n: p["state"] for n, p in prs.items()},
                         {"101": "CLOSED", "102": "MERGED", "103": "CLOSED", "104": "CLOSED", "105": "CLOSED",
                          "106": "CLOSED", "900": "OPEN"})
        self.assertEqual(self.heads(), ["feature/unrelated", "main"])
        self.assertEqual(self.load()["rulesets"], {})
        self.assertFalse(os.path.exists(self.labdir))

    def test_teardown_with_nothing_recorded_still_removes_the_lab_branch(self):
        self.setup_lab()
        r = self.lab("teardown", "--apply")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertEqual(self.heads(), ["feature/unrelated", "main"])


def default_signals():
    """Give the child the default action for the signals the test sends."""
    for sig in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP):
        signal.signal(sig, signal.SIG_DFL)


class Closes(Lab):
    """The lab closes the pull requests it opened when a case fails or a run ends (#799)."""

    def setUp(self):
        super().setUp()
        self.setup_lab()

    def assert_clean(self, closed):
        prs = self.load()["prs"]
        self.assertEqual({n: p["state"] for n, p in prs.items() if p["state"] == "OPEN"}, {})
        self.assertEqual(sorted(p for p in prs if prs[p]["state"] == "CLOSED"), closed)
        self.assertEqual(self.heads(), ["feature/unrelated", "main"])

    def test_a_case_that_fails_part_way_closes_what_it_opened(self):
        self.state = self.load()
        self.state["fail_create_after"] = 2
        self.save()
        r = self.lab("case", "docs", "--apply")
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        prs = self.load()["prs"]
        self.assertEqual({n: p["state"] for n, p in prs.items()}, {"101": "CLOSED", "102": "CLOSED"})
        self.assertEqual(self.heads(), ["feature/unrelated", "main", "queue-lab"])
        self.assertFalse(os.path.exists(os.path.join(self.labdir, "cases.tsv")))

    def test_a_failed_case_keeps_the_rows_of_an_earlier_case(self):
        self.case("one")
        self.state = self.load()
        self.state["fail_create_after"] = 2
        self.save()
        self.assertEqual(self.lab("case", "docs", "--apply").returncode, 1)
        rows = read(os.path.join(self.labdir, "cases.tsv")).splitlines()
        self.assertEqual([r.split("\t")[1] for r in rows], ["101"])
        self.assertEqual(self.load()["prs"]["101"]["state"], "OPEN")
        self.assertEqual(self.load()["prs"]["102"]["state"], "CLOSED")
        self.assertIn("lab/one-1-20260101000000", self.heads())

    def test_run_dry_run_changes_nothing(self):
        n = len(self.writes())
        r = self.lab("run", "docs")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("nothing changed", r.stdout)
        self.assertEqual((len(self.writes()), self.load()["prs"]), (n, {}))
        self.assertEqual(self.lab("run").returncode, 2)

    def test_run_queues_waits_and_tears_down(self):
        r = self.lab("run", "docs", "--apply")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("queue add 101 102 103", self.calls())
        self.assertEqual({p["state"] for p in self.load()["prs"].values()}, {"MERGED"})
        self.assertEqual(self.heads(), ["feature/unrelated", "main"])
        self.assertFalse(os.path.exists(self.labdir))

    def test_run_tears_down_when_queueing_fails(self):
        self.env["QUEUE_MODE"] = "fail"
        r = self.lab("run", "docs", "--apply")
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assert_clean(["101", "102", "103"])
        self.assertFalse(os.path.exists(self.labdir))

    def test_run_tears_down_when_the_wait_times_out(self):
        self.env.update(QUEUE_MODE="hang", GX_LAB_WAIT="2")
        r = self.lab("run", "one", "--apply")
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("still open", r.stderr)
        self.assert_clean(["101"])

    def test_run_tears_down_when_the_case_fails(self):
        self.state = self.load()
        self.state["fail_create_after"] = 1
        self.save()
        r = self.lab("run", "docs", "--apply")
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assert_clean(["101"])
        self.assertEqual([c for c in self.calls() if c.startswith("queue ")], [])

    def test_an_interrupted_run_closes_its_pull_requests(self):
        self.env.update(QUEUE_MODE="hang")
        for sig, code in ((signal.SIGTERM, 143), (signal.SIGINT, 130), (signal.SIGHUP, 129)):
            self.setUp()
            self.env.update(QUEUE_MODE="hang")
            # One pull request (case "one"), not the docs batch of three: the interrupt path is the same
            # and a loaded runner has a third of the git and gh work to do inside the timeout (#3286).
            # A runner or a backgrounded gate can start this test with SIGINT or SIGHUP ignored, and bash
            # cannot trap a signal that was ignored on entry, so the run would never end (#3225).
            p = subprocess.Popen([LAB, "run", "one", "--apply"], stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                 text=True, env=self.env, preexec_fn=default_signals)
            for _ in range(200):
                if any(c.startswith("queue add") for c in self.calls()):
                    break
                time.sleep(0.1)
            else:
                p.kill()
                self.fail("the run never queued: " + p.communicate()[1])
            self.assertEqual({q["state"] for q in self.load()["prs"].values()}, {"OPEN"})
            p.send_signal(sig)
            out, err = p.communicate(timeout=60)
            self.assertEqual(p.returncode, code, out + err)
            self.assert_clean(["101"])
            self.assertFalse(os.path.exists(self.labdir))


class Ruleset(Lab):
    def body(self, r):
        text = r.stdout
        start = text.index("{")
        end = text.rindex("}") + 1
        return json.loads(text[start:end])

    def test_the_body_names_the_lab_branch_and_keeps_the_rules(self):
        r = self.lab("ruleset")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        body, batch = self.body(r), json.loads(read(BATCH))
        self.assertEqual(body["name"], "queue-lab")
        self.assertEqual(body["conditions"]["ref_name"]["include"], ["refs/heads/queue-lab"])
        self.assertEqual(body["rules"], batch["rules"])
        self.assertEqual(body["bypass_actors"], batch["bypass_actors"])
        self.assertEqual({k: v for k, v in body.items() if k not in ("name", "conditions")},
                         {k: v for k, v in batch.items() if k not in ("name", "conditions")})
        self.assertIn("gh api -X POST repos/owner/repo/rulesets --input -", r.stdout)
        self.assertEqual(self.writes(), [])

    def test_a_different_lab_branch(self):
        self.env["GX_LAB_BRANCH"] = "other-lab"
        self.assertEqual(self.body(self.lab("ruleset"))["conditions"]["ref_name"]["include"], ["refs/heads/other-lab"])

    def test_apply_creates_and_records_and_delete_removes(self):
        r = self.lab("ruleset", "--apply")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertEqual(self.load()["rulesets"]["77"]["name"], "queue-lab")
        self.assertEqual(read(os.path.join(self.labdir, "ruleset-id")).strip(), "77")
        n = len(self.writes())
        r = self.lab("ruleset", "--delete")
        self.assertEqual((r.returncode, len(self.writes())), (0, n), r.stdout + r.stderr)
        self.assertIn("gh api -X DELETE repos/owner/repo/rulesets/77", r.stdout)
        r = self.lab("ruleset", "--delete", "--apply")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertEqual(self.load()["rulesets"], {})
        self.assertFalse(os.path.exists(os.path.join(self.labdir, "ruleset-id")))
        self.assertEqual(self.lab("ruleset", "--delete", "--apply").returncode, 1)

    def test_apply_twice_reports_the_existing_ruleset(self):
        self.assertEqual(self.lab("ruleset", "--apply").returncode, 0)
        os.remove(os.path.join(self.labdir, "ruleset-id"))
        n = len(self.writes())
        r = self.lab("ruleset", "--apply")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("ruleset: already exists, id 77", r.stdout)
        self.assertEqual(len(self.writes()), n)
        self.assertEqual(read(os.path.join(self.labdir, "ruleset-id")).strip(), "77")


class Usage(Lab):
    def test_help(self):
        r = self.lab("--help")
        self.assertEqual(r.returncode, 0)
        self.assertIn("tools/ci/lab.sh case NAME", r.stdout)
        self.assertNotIn("set -u", r.stdout)
        self.assertEqual(self.lab().returncode, 2)

    def test_shellcheck_when_present(self):
        sc = os.path.join(ROOT, ".bin", "shellcheck")
        if not os.path.exists(sc):
            self.skipTest("the pinned shellcheck is not installed here")
        r = subprocess.run([sc, LAB], capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stdout)


class KitTest(unittest.TestCase):
    """tools/ci/labkit/test_lab.py against temporary part directories."""

    def setUp(self):
        os.makedirs(SCRATCH, exist_ok=True)
        self.tmp = tempfile.mkdtemp(prefix="k-", dir=SCRATCH)
        self.addCleanup(shutil.rmtree, self.tmp)
        self.parts = os.path.join(self.tmp, "parts")
        os.makedirs(self.parts)
        self.budget = os.path.join(self.tmp, "budget.txt")
        with open(self.budget, "w") as f:
            f.write("100\n")

    def part(self, name, text):
        with open(os.path.join(self.parts, name + ".txt"), "w") as f:
            f.write(text)

    def run_kit(self, *tests, **env):
        e = {k: os.environ[k] for k in ("PATH", "LANG", "LC_ALL") if k in os.environ}
        e.update(GX_LAB_PARTS=self.parts, GX_LAB_BUDGET=self.budget)
        e.update(env)
        return subprocess.run([sys.executable, KIT_TEST, *tests], capture_output=True, text=True, env=e, timeout=60)

    def test_no_parts_passes_in_both_modes(self):
        for mode in ("pr", "full"):
            r = self.run_kit(GATE_MODE=mode)
            self.assertEqual(r.returncode, 0, r.stderr)

    def test_the_shipped_budget_is_100(self):
        self.assertEqual(read(os.path.join(KIT, "budget.txt")).split()[0], "100")

    def test_the_default_directory_has_no_parts_on_main(self):
        e = {k: os.environ[k] for k in ("PATH", "LANG", "LC_ALL") if k in os.environ}
        e["GATE_MODE"] = "full"
        r = subprocess.run([sys.executable, KIT_TEST], capture_output=True, text=True, env=e, timeout=60)
        self.assertEqual(r.returncode, 0, r.stderr)

    def test_budget_sums_the_weights(self):
        self.part("a", "weight=60\n")
        self.part("b", "weight=40\n")
        self.assertEqual(self.run_kit().returncode, 0)
        self.part("c", "weight=1\n")
        r = self.run_kit()
        self.assertEqual(r.returncode, 1)
        self.assertIn("test_budget", r.stderr)

    def test_budget_reads_the_number_in_the_file(self):
        with open(self.budget, "w") as f:
            f.write("150 lab textual\n")
        self.part("a", "weight=60\n")
        self.part("b", "weight=60\n")
        self.assertEqual(self.run_kit().returncode, 0)

    def test_the_pair_is_red_in_every_mode(self):
        self.part("a", "weight=60\n")
        self.part("b", "weight=60\n")
        for mode in ("pr", "full"):
            self.assertEqual(self.run_kit(GATE_MODE=mode).returncode, 1, mode)

    def test_a_culprit_passes_in_pr_mode_and_fails_in_full(self):
        self.part("a", "culprit=1\n")
        self.assertEqual(self.run_kit(GATE_MODE="pr").returncode, 0)
        self.assertEqual(self.run_kit().returncode, 0)
        r = self.run_kit(GATE_MODE="full")
        self.assertEqual(r.returncode, 1)
        self.assertIn("test_no_culprit", r.stderr)

    def test_timeout_once_exits_124_on_the_first_attempt_only(self):
        self.part("a", "timeout_once=1\n")
        self.assertEqual(self.run_kit("Lab.test_timeout_once", GATE_MODE="full", GITHUB_RUN_ATTEMPT="1").returncode, 124)
        self.assertEqual(self.run_kit(GATE_MODE="full", GITHUB_RUN_ATTEMPT="1").returncode, 124)
        for attempt in ("2", "3"):
            self.assertEqual(self.run_kit(GATE_MODE="full", GITHUB_RUN_ATTEMPT=attempt).returncode, 0, attempt)
        self.assertEqual(self.run_kit(GATE_MODE="pr", GITHUB_RUN_ATTEMPT="1").returncode, 0)
        self.assertEqual(self.run_kit(GITHUB_RUN_ATTEMPT="1").returncode, 0)

    def test_no_timeout_part_means_no_exit(self):
        self.part("a", "weight=1\n")
        self.assertEqual(self.run_kit(GATE_MODE="full", GITHUB_RUN_ATTEMPT="1").returncode, 0)


if __name__ == "__main__":
    unittest.main()
