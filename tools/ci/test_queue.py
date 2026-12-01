"""Tests for tools/ci/queue.sh and the two ruleset bodies under ops/queue/, with a fake `gh` first on
PATH that keeps a small state (pull requests, labels, variables, the ruleset) and records every call.
No network, no real repository: every write path runs only against the fake.

    python3 -m unittest tools/ci/test_queue.py
"""
import json
import os
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
QUEUE = os.path.join(HERE, "queue.sh")
NATIVE = os.path.join(ROOT, "ops", "queue", "ruleset-native.json")
BATCH = os.path.join(ROOT, "ops", "queue", "ruleset-batch.json")
LIVE = os.path.join(ROOT, ".spike", "ruleset-live.json")
# Throwaway state lives under the checkout's untracked .spike/, never in a shared temp dir.
SCRATCH = os.path.join(ROOT, ".spike", "queue-test")
ENV_ALLOW = ("PATH", "LANG", "LC_ALL")
WRITE = re.compile(r"^gh (pr merge|variable set|variable delete|api -X|api graphql -f query=mutation)")
COMMAND = "@mergifyio queue"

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


def pr(n):
    return S["prs"][str(n)]


if a[:2] == ["pr", "list"]:
    if "--label" in a:
        print("\n".join(n for n, p in S["prs"].items() if opt("--label") in p["labels"] and p["state"] == "OPEN"))
    else:
        drafts = "isDraft" not in opt("--json")
        print("\n".join(n for n, p in sorted(S["prs"].items(), key=lambda kv: int(kv[0]))
                        if p["auto"] and p["state"] == "OPEN" and (drafts or not p["draft"])))
elif a[:2] == ["pr", "view"]:
    p, field = pr(a[2]), opt("--json")
    if field == "state,isDraft":
        print(p["state"] + " " + str(p["draft"]).lower())
    elif field == "statusCheckRollup":
        print(p["check"])
    elif field == "labels":
        print("\n".join(p["labels"]))
    elif field == "comments":
        mine = [c["body"] for c in p.get("comments", []) if c["login"] == S["user"]]
        print(mine[-1] if mine else "")
    elif field == "baseRefName":
        print(p["base"])
    elif field == "autoMergeRequest":
        print(str(p["auto"]).lower())
elif a[:3] == ["api", "-X", "POST"] and a[3].endswith("/labels"):
    p = pr(a[3].split("/")[-2])
    lab = a[a.index("-f") + 1].split("=", 1)[1]
    if lab not in p["labels"]:
        p["labels"].append(lab)
    S["clock"] += 1
    p["labeled"] = "2026-01-01T00:00:%%02dZ" %% S["clock"]
    save()
elif a[:3] == ["api", "-X", "DELETE"] and "/labels/" in a[3]:
    parts = a[3].split("/")
    p, lab = pr(parts[-3]), parts[-1]
    if lab not in p["labels"]:
        sys.exit(1)
    p["labels"].remove(lab)
    save()
elif a[:3] == ["api", "-X", "POST"] and a[3].endswith("/comments"):
    pr(a[3].split("/")[-2]).setdefault("comments", []).append({"login": S["user"], "body": a[a.index("-f") + 1].split("=", 1)[1]})
    save()
elif a[:2] == ["pr", "merge"]:
    pr(a[2])["auto"] = "--auto" in a
    save()
elif a[:2] == ["variable", "get"]:
    if a[2] not in S["vars"]:
        sys.exit(1)
    print(S["vars"][a[2]])
elif a[:2] == ["variable", "set"]:
    if not S.get("var_noop"):
        S["vars"][a[2]] = opt("--body")
        save()
elif a[:2] == ["variable", "delete"]:
    if a[2] not in S["vars"]:
        sys.exit(1)
    del S["vars"][a[2]]
    save()
elif a[:3] == ["api", "-X", "PUT"]:
    body = json.load(open(opt("--input")))
    types = [r["type"] for r in body["rules"]]
    S["mq"] = "merge_queue" in types
    S["update"] = "update" in types
    S["context"] = ",".join(c["context"] for r in body["rules"] if r["type"] == "required_status_checks"
                            for c in r["parameters"]["required_status_checks"])
    S["bypass"] = ", ".join("%%s %%s (%%s)" %% (b["actor_type"], b["actor_id"], b["bypass_mode"])
                            for b in body["bypass_actors"])
    save()
elif a[:2] == ["api", "graphql"]:
    q = opt("-f")
    arg = dict(x.split("=", 1) for x in a if x.startswith(("n=", "id=")))
    inq = sorted((p["queued"], n) for n, p in S["prs"].items() if p.get("queued"))
    if "entries(first" in q:
        print("\n".join("%%s\tqueue:%%d" %% (n, pos) for pos, n in inq))
    elif "isInMergeQueue" in q:
        p = pr(arg["n"])
        print(" ".join(["PR_" + arg["n"], p["state"], str(p["draft"]).lower(), str(bool(p.get("queued"))).lower(),
                        str(bool(p["auto"])).lower(), ",".join(p["labels"])]))
    elif q.startswith("query=mutation"):
        p = pr(arg["id"][3:])
        if "dequeuePullRequest" in q:
            p["queued"] = None
        elif "disablePullRequestAutoMerge" in q:
            p["auto"] = False
        elif "enablePullRequestAutoMerge" in q:
            if "mergeMethod" in q or p.get("green") or arg["id"] in S.get("refuse", []):
                sys.exit(1)
            p["auto"] = True
        elif "enqueuePullRequest" in q:
            if arg["id"] in S.get("refuse", []):
                sys.exit(1)
            p["queued"] = 1 + max([pos for pos, _ in inq] or [0])
        else:
            sys.exit(3)
        save()
    else:
        print(S["queue_count"])
elif a[:2] == ["api", "user"]:
    print(S["user"])
elif a[0] == "api" and len(a) > 1 and a[1].endswith("/labels") and "/issues/" in a[1]:
    print("\n".join(pr(a[1].split("/")[-2])["labels"]))
elif a[0] == "api":
    path = a[1].split("/", 3)[3]
    if path.startswith("actions/variables/"):
        if path.split("/")[2] not in S["vars"]:
            print('{"message":"Not Found"}')
            sys.exit(1)
        print(S["vars"][path.split("/")[2]])
    elif path == "rulesets":
        print("11\n28358698")
    elif path.startswith("rulesets/"):
        rid, jq = path.split("/")[1], opt("--jq")
        if "select(.target" in jq:
            if rid == "28358698":
                print(rid)
        elif "parameters" in jq:
            print(S["context"])
        elif "bypass_actors" in jq:
            print(S["bypass"])
        elif 'index("update")' in jq:
            print(str(S["update"]).lower())
        else:
            print(str(S["mq"]).lower())
    elif path == "contents/.mergify.yml":
        print(S["config"])
    elif path.endswith("/events"):
        print(pr(path.split("/")[1])["labeled"])
    elif path.endswith("/files"):
        print("\n".join(pr(path.split("/")[1])["files"]))
    else:
        sys.exit(3)
else:
    sys.exit(3)
'''

CODEOWNERS = """# comment
/docs/glossary.md   @team
/crates/gx-ir/src/  @team
/.github/           @team
"""


def read(path):
    with open(path) as f:
        return f.read()


def run_text(*cmd):
    return subprocess.run(cmd, capture_output=True, text=True).stdout


def pull(**kw):
    p = {"state": "OPEN", "draft": False, "check": "SUCCESS", "labels": [], "files": ["crates/x/src/a.rs"],
         "auto": False, "base": "main", "labeled": "2026-01-01T00:00:00Z"}
    p.update(kw)
    return p


class Sandbox(unittest.TestCase):
    def setUp(self):
        os.makedirs(SCRATCH, exist_ok=True)
        self.tmp = tempfile.mkdtemp(prefix="t-", dir=SCRATCH)
        self.addCleanup(shutil.rmtree, self.tmp)
        self.bin = os.path.join(self.tmp, "bin")
        os.makedirs(self.bin)
        gh = os.path.join(self.bin, "gh")
        with open(gh, "w") as f:
            f.write(FAKE_GH % {"py": sys.executable})
        os.chmod(gh, os.stat(gh).st_mode | stat.S_IXUSR)
        co = os.path.join(self.tmp, "CODEOWNERS")
        with open(co, "w") as f:
            f.write(CODEOWNERS)
        self.hold = os.path.join(self.tmp, "cfg", "queue-hold.tsv")
        self.env = {k: os.environ[k] for k in ENV_ALLOW if k in os.environ}
        self.env.update(PATH=self.bin + os.pathsep + os.environ["PATH"], HOME=self.tmp, FAKE=self.tmp,
                        GX_REPO="owner/repo", GX_QUEUE_STATE=self.hold, GX_CODEOWNERS=co, GX_RELEASE_GAP="0")
        self.state = {"prs": {}, "vars": {}, "mq": True, "queue_count": 0, "clock": 0,
                      "user": "me", "update": False, "context": "gate", "bypass": "",
                      "config": "queue_rules:\n  - name: default\npull_request_rules:\n  - name: q\n    base=main\n"}
        self.state["vars"] = {"QUEUE_ENGINE": "batch"}

    def put(self, prs, **extra):
        self.state["prs"] = {str(n): p for n, p in prs.items()}
        self.state.update(extra)
        self.save()

    def save(self):
        with open(os.path.join(self.tmp, "state.json"), "w") as f:
            json.dump(self.state, f)

    def load(self):
        return json.loads(read(os.path.join(self.tmp, "state.json")))

    def run_queue(self, *args):
        return subprocess.run([QUEUE, *args], capture_output=True, text=True, env=self.env, timeout=60)

    def calls(self):
        p = os.path.join(self.tmp, "calls")
        return read(p).splitlines() if os.path.exists(p) else []

    def writes(self):
        return [c for c in self.calls() if WRITE.match(c)]


class Add(Sandbox):
    def test_refusals_and_acceptances(self):
        self.put({
            1: pull(draft=True),
            2: pull(check="FAILURE"),
            3: pull(files=["crates/gx-ir/src/x.rs"]),
            4: pull(files=["crates/gx-ir/src/x.rs"], labels=["owner-ok"]),
            5: pull(),
            6: pull(files=[".mergify.yml"]),
            7: pull(files=["docs/glossary.md"]),
            8: pull(state="MERGED"),
        })
        r = self.run_queue("add", "1", "2", "3", "4", "5", "6", "7", "8")
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        out = r.stdout.splitlines()
        self.assertEqual(out[0], "refused #1: draft")
        self.assertEqual(out[1], "refused #2: check pr is FAILURE, not success")
        self.assertEqual(out[2], "refused #3: changes protected path crates/gx-ir/src/x.rs without the label owner-ok")
        self.assertEqual(out[3:5], ["queued #4", "queued #5"])
        self.assertIn("refused #6: changes protected path .mergify.yml", out[5])
        self.assertIn("refused #7: changes protected path docs/glossary.md", out[6])
        self.assertEqual(out[7], "refused #8: not open (MERGED)")
        self.assertEqual(self.writes(), [
            "gh api -X POST repos/owner/repo/issues/4/labels -f labels[]=queue",
            "gh api -X POST repos/owner/repo/issues/4/comments -f body=" + COMMAND,
            "gh api -X POST repos/owner/repo/issues/5/labels -f labels[]=queue",
            "gh api -X POST repos/owner/repo/issues/5/comments -f body=" + COMMAND])

    def test_add_labels_then_comments_and_a_second_add_does_nothing(self):
        self.put({1: pull()})
        r = self.run_queue("add", "1")
        self.assertEqual((r.returncode, r.stdout), (0, "queued #1\n"), r.stderr)
        p = self.load()["prs"]["1"]
        self.assertEqual(p["labels"], ["queue"])
        self.assertEqual(p["comments"], [{"login": "me", "body": COMMAND}])
        n = len(self.writes())
        r = self.run_queue("add", "1")
        self.assertEqual((r.returncode, r.stdout), (0, "queued #1 (already)\n"), r.stderr)
        self.assertEqual(len(self.writes()), n)

    def test_add_again_when_the_label_is_gone_or_the_comment_is_not_the_command(self):
        self.put({1: pull(comments=[{"login": "me", "body": COMMAND}]),
                  2: pull(labels=["queue"], comments=[{"login": "me", "body": COMMAND},
                                                      {"login": "me", "body": "thanks"}]),
                  3: pull(labels=["queue"], comments=[{"login": "me", "body": "x"},
                                                      {"login": "other", "body": COMMAND}])})
        r = self.run_queue("add", "1", "2", "3")
        self.assertEqual(r.stdout.splitlines(), ["queued #1", "queued #2", "queued #3"], r.stderr)
        self.assertEqual(len([c for c in self.writes() if "/comments" in c]), 3)

    def test_native_engine_refuses_the_default_branch_but_not_another_base(self):
        self.put({1: pull(), 2: pull(base="queue-lab")}, vars={})
        r = self.run_queue("add", "1", "2")
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertEqual(r.stdout.splitlines(),
                         ["refused #1: the batch queue is not live on main (QUEUE_ENGINE is native)", "queued #2"])
        self.state["vars"] = {"QUEUE_ENGINE": "native"}
        self.save()
        self.assertIn("refused #1: the batch queue is not live", self.run_queue("add", "1").stdout)

    def test_all_ready_exits_0_and_remove_unlabels(self):
        self.put({1: pull(), 2: pull(labels=["queue"])})
        r = self.run_queue("add", "1")
        self.assertEqual((r.returncode, r.stdout), (0, "queued #1\n"), r.stderr)
        r = self.run_queue("remove", "2")
        self.assertEqual((r.returncode, r.stdout), (0, "removed #2\n"), r.stderr)
        self.assertEqual(self.load()["prs"]["2"]["labels"], [])
        self.assertEqual(len([c for c in self.writes() if "/comments" in c]), 1)  # add's; remove posts none
        self.assertIn("the app takes the pull request out of\nthe queue when the label goes", run_text(QUEUE, "--help"))

    def test_a_missing_pr_check_is_a_refusal(self):
        self.put({1: pull(check="none")})
        r = self.run_queue("add", "1")
        self.assertEqual(r.returncode, 1)
        self.assertIn("refused #1: check pr is none, not success", r.stdout)

    def test_bad_arguments_exit_2(self):
        for args in (("add",), ("add", "x"), ("remove", "1x"), ("hold",), ("cutover", "--bogus"), ("bogus",), ()):
            self.assertEqual(self.run_queue(*args).returncode, 2, args)


class Hold(Sandbox):
    def labelled(self):
        s = self.load()
        return [n for n, p in s["prs"].items() if "queue" in p["labels"]]

    def test_hold_then_release_keeps_order_and_skips_a_merged_one(self):
        self.put({
            7: pull(labels=["queue"], labeled="2026-01-01T00:00:02Z"),
            8: pull(labels=["queue"], labeled="2026-01-01T00:00:01Z"),
            9: pull(labels=["queue"], labeled="2026-01-01T00:00:03Z"),
            10: pull(),
        })
        r = self.run_queue("hold", "main is red")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertEqual(self.labelled(), [])
        rows = read(self.hold).splitlines()
        self.assertEqual(rows[0], "reason\tmain is red")
        self.assertEqual([x.split("\t")[0] for x in rows[1:]], ["8", "7", "9"])
        self.state = self.load()
        self.state["prs"]["9"]["state"] = "MERGED"
        self.save()
        open(os.path.join(self.tmp, "calls"), "w").close()
        r = self.run_queue("release")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("skipped #9: MERGED", r.stdout)
        self.assertEqual([c for c in self.writes()],
                         ["gh api -X POST repos/owner/repo/issues/8/labels -f labels[]=queue",
                          "gh api -X POST repos/owner/repo/issues/8/comments -f body=" + COMMAND,
                          "gh api -X POST repos/owner/repo/issues/7/labels -f labels[]=queue",
                          "gh api -X POST repos/owner/repo/issues/7/comments -f body=" + COMMAND])
        self.assertFalse(os.path.exists(self.hold))
        s = self.load()["prs"]
        self.assertLess(s["8"]["labeled"], s["7"]["labeled"])

    def test_a_draft_is_skipped_on_release(self):
        self.put({1: pull(labels=["queue"])})
        self.assertEqual(self.run_queue("hold", "why").returncode, 0)
        self.state = self.load()
        self.state["prs"]["1"]["draft"] = True
        self.save()
        r = self.run_queue("release")
        self.assertIn("skipped #1: draft", r.stdout)
        self.assertEqual(self.labelled(), [])

    def test_hold_twice_refuses_and_changes_nothing(self):
        self.put({1: pull(labels=["queue"])})
        self.assertEqual(self.run_queue("hold", "first").returncode, 0)
        before = read(self.hold)
        n = len(self.writes())
        r = self.run_queue("hold", "second")
        self.assertEqual(r.returncode, 1)
        self.assertIn("a hold already exists", r.stderr)
        self.assertEqual(read(self.hold), before)
        self.assertEqual(len(self.writes()), n)

    def test_release_without_a_hold_refuses(self):
        self.put({})
        r = self.run_queue("release")
        self.assertEqual(r.returncode, 1)
        self.assertIn("no hold", r.stderr)

    def test_status_reads_only(self):
        self.put({1: pull(labels=["queue"], labeled="2026-01-01T00:00:05Z")}, mq=True)
        self.state["vars"] = {"GX_TEST_SHARDS": "2"}
        self.save()
        r = self.run_queue("status")
        self.assertEqual(r.returncode, 0, r.stderr)
        for want in ("engine: native", "merge_queue rule: true", "updates restricted: false, bypass: none", "#1  labelled 2026-01-01T00:00:05Z", "hold: none",
                     "GX_TEST_SHARDS: 2", "GX_BATCH_RUNS_ON: (unset)"):
            self.assertIn(want, r.stdout)
        self.assertEqual(self.writes(), [])


class NativeHold(Sandbox):
    """hold and release while QUEUE_ENGINE is unset: the native queue and auto-merge, not the label."""

    def setUp(self):
        super().setUp()
        self.put({
            3: pull(queued=2, auto=True, labels=["auto-rebase"]),
            4: pull(queued=1),                      # queued at once: in the queue with no auto-merge
            5: pull(auto=True),                     # armed, still waiting for its checks
            6: pull(auto=True, draft=True),         # a draft is not recorded
            7: pull(),                              # neither queued nor armed
            8: pull(queued=3, auto=True),
            2: pull(auto=True),
        }, vars={})

    def mutations(self):
        return [(m.group(1), m.group(2)) for m in
                (re.match(r"gh api graphql -f query=mutation\(\$id:ID!\)\{(\w+)\(input:\{\w+:\$id\}\).* -F id=PR_(\d+)$", c)
                 for c in self.calls()) if m]

    def do_hold(self, why="main is red"):
        r = self.run_queue("hold", why)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        open(os.path.join(self.tmp, "calls"), "w").close()
        self.state = self.load()
        return r

    def test_hold_sets_the_variable_records_the_order_dequeues_and_disarms(self):
        r = self.run_queue("hold", "main is red")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertEqual(read(self.hold).splitlines(), [
            "reason\tmain is red", "engine\tnative",
            "4\tqueue:1", "3\tqueue:2", "8\tqueue:3", "2\tauto", "5\tauto"])
        s = self.load()
        self.assertEqual(s["vars"], {"GX_QUEUE_HOLD": "main is red"})
        for n in ("2", "3", "4", "5", "8"):
            self.assertFalse(s["prs"][n].get("queued"), n)
            self.assertFalse(s["prs"][n]["auto"], n)
        self.assertTrue(s["prs"]["6"]["auto"], "a draft is left as it was")
        self.assertEqual(self.mutations(), [
            ("dequeuePullRequest", "4"), ("disablePullRequestAutoMerge", "4"),
            ("dequeuePullRequest", "3"), ("disablePullRequestAutoMerge", "3"),
            ("dequeuePullRequest", "8"), ("disablePullRequestAutoMerge", "8"),
            ("disablePullRequestAutoMerge", "2"), ("disablePullRequestAutoMerge", "5")])
        writes = self.writes()
        self.assertEqual(writes[0], "gh variable set GX_QUEUE_HOLD --body main is red --repo owner/repo",
                         "the variable is set before the first removal")
        self.assertFalse(any("/labels" in c for c in writes), "the native hold never touches the queue label")
        self.assertIn("held #4 (queue:1)", r.stdout)

    def test_release_rearms_in_the_recorded_order_and_skips_needs_owner_drafts_and_closed(self):
        self.do_hold()
        self.state["prs"]["3"]["labels"].append("needs-owner")
        self.state["prs"]["8"]["draft"] = True
        self.state["prs"]["2"]["state"] = "MERGED"
        self.save()
        r = self.run_queue("release")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertEqual(r.stdout.splitlines(), [
            "released #4", "skipped #3: labelled needs-owner", "skipped #8: draft", "skipped #2: MERGED",
            "released #5", "release: done (GX_QUEUE_HOLD unset)"])
        self.assertEqual(self.mutations(), [("enablePullRequestAutoMerge", "4"), ("enablePullRequestAutoMerge", "5")])
        self.assertFalse(any("mergeMethod" in c for c in self.calls()), "the queue sets the merge method")
        s = self.load()
        self.assertEqual(s["vars"], {})
        self.assertFalse(os.path.exists(self.hold))
        self.assertEqual([n for n, p in sorted(s["prs"].items()) if p["auto"]], ["4", "5", "6"])

    def test_release_queues_at_once_a_pull_request_whose_checks_are_all_green(self):
        self.do_hold()
        self.state["prs"]["4"]["green"] = True
        self.save()
        r = self.run_queue("release")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("released #4 (queued at once)", r.stdout)
        self.assertEqual(self.mutations()[:3], [("enablePullRequestAutoMerge", "4"), ("enqueuePullRequest", "4"),
                                                ("enablePullRequestAutoMerge", "3")])
        self.assertEqual(self.load()["prs"]["4"]["queued"], 1)

    def test_a_failed_rearm_keeps_the_hold_and_a_second_release_finishes_it(self):
        self.do_hold()
        self.state["refuse"] = ["PR_8"]
        self.save()
        r = self.run_queue("release")
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("failed to re-arm #8", r.stdout)
        self.assertTrue(os.path.exists(self.hold))
        self.assertEqual(self.load()["vars"], {"GX_QUEUE_HOLD": "main is red"})
        self.state = self.load()
        self.state["refuse"] = []
        self.save()
        open(os.path.join(self.tmp, "calls"), "w").close()
        r = self.run_queue("release")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("released #4 (already)", r.stdout)
        self.assertEqual(self.mutations(), [("enablePullRequestAutoMerge", "8")])
        self.assertEqual(self.load()["vars"], {})
        self.assertFalse(os.path.exists(self.hold))

    def test_hold_refuses_when_the_variable_is_set_or_a_hold_file_exists(self):
        self.state["vars"] = {"GX_QUEUE_HOLD": "held elsewhere"}
        self.save()
        r = self.run_queue("hold", "second")
        self.assertEqual(r.returncode, 1)
        self.assertIn("already held (GX_QUEUE_HOLD: held elsewhere)", r.stderr)
        self.assertEqual(self.writes(), [])
        self.assertFalse(os.path.exists(self.hold))
        self.state["vars"] = {}
        self.save()
        self.do_hold("first")
        r = self.run_queue("hold", "second")
        self.assertEqual(r.returncode, 1)
        self.assertIn("a hold already exists", r.stderr)
        self.assertEqual(self.writes(), [])

    def test_an_empty_queue_still_sets_and_unsets_the_variable(self):
        self.put({1: pull()}, vars={"QUEUE_ENGINE": "native"})
        self.assertEqual(self.run_queue("hold", "gate decision").returncode, 0)
        self.assertEqual(read(self.hold).splitlines(), ["reason\tgate decision", "engine\tnative"])
        self.assertEqual(self.load()["vars"]["GX_QUEUE_HOLD"], "gate decision")
        r = self.run_queue("status")
        for want in ("GX_QUEUE_HOLD: gate decision", "  reason: gate decision", "  engine: native"):
            self.assertIn(want, r.stdout)
        self.assertEqual(self.run_queue("release").returncode, 0)
        self.assertNotIn("GX_QUEUE_HOLD", self.load()["vars"])

    def test_the_batch_engine_hold_touches_neither_the_variable_nor_auto_merge(self):
        self.state["vars"] = {"QUEUE_ENGINE": "batch"}
        self.state["prs"]["7"]["labels"] = ["queue"]
        self.save()
        self.assertEqual(self.run_queue("hold", "why").returncode, 0)
        self.assertEqual(read(self.hold).splitlines()[1:], ["7\t2026-01-01T00:00:00Z"])
        s = self.load()
        self.assertEqual(s["vars"], {"QUEUE_ENGINE": "batch"})
        self.assertTrue(s["prs"]["3"]["auto"] and s["prs"]["3"]["queued"])
        self.assertEqual(self.mutations(), [])
        self.assertEqual(self.run_queue("release").returncode, 0)
        self.assertEqual(self.load()["prs"]["7"]["labels"], ["queue"])


class Switch(Sandbox):
    def setUp(self):
        super().setUp()
        self.put({
            20: pull(auto=True),
            21: pull(labels=["queue"], labeled="2026-01-01T00:00:01Z"),
            22: pull(labels=["queue"], labeled="2026-01-01T00:00:02Z"),
        }, mq=True, vars={"QUEUE_ENGINE": "native"})

    def test_cutover_without_apply_makes_no_write_call(self):
        r = self.run_queue("cutover")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertEqual(self.writes(), [])
        self.assertFalse(os.path.exists(self.hold))
        for want in ("step 1:", "tools/ci/queue.sh hold \"cutover\"", "gh variable set QUEUE_ENGINE --body batch",
                     "gh api -X PUT repos/owner/repo/rulesets/28358698 --input ops/queue/ruleset-batch.json",
                     "gh pr merge 20 --disable-auto", "tools/ci/queue.sh add 20", 
                     "tools/ci/queue.sh release", "check:"):
            self.assertIn(want, r.stdout)
        self.assertEqual(self.load(), self.state)

    def test_cutover_checks_the_update_rule_and_pr_context_and_rollback_the_reverse(self):
        out = self.run_queue("cutover").stdout
        self.assertIn('index("update")!=null\')" = true', out)
        self.assertIn('\')" = pr', out)
        out = self.run_queue("rollback").stdout
        self.assertIn('index("update")!=null\')" = false', out)
        self.assertIn('\')" = gate', out)

    def test_rollback_without_apply_makes_no_write_call(self):
        r = self.run_queue("rollback")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertEqual(self.writes(), [])
        self.assertIn("ops/queue/ruleset-native.json", r.stdout)
        self.assertIn("gh pr merge 21 --auto --squash", r.stdout)
        self.assertIn("gh pr merge 22 --auto --squash", r.stdout)

    def test_cutover_apply_stops_at_the_first_failed_check_and_prints_the_rest(self):
        self.state["var_noop"] = True
        self.save()
        r = self.run_queue("cutover", "--apply")
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("check after step 3 FAILED", r.stdout)
        tail = r.stdout.split("Remaining steps, not run:")[1]
        self.assertIn("ruleset-batch.json", tail)
        self.assertIn("tools/ci/queue.sh release", tail)
        self.assertNotIn("variable set", tail)
        self.assertFalse(any("api -X PUT" in c for c in self.calls()))
        self.assertTrue(os.path.exists(self.hold))  # the hold ran; nothing released it
        self.assertEqual(read(self.hold).splitlines()[1:], ["21\t2026-01-01T00:00:01Z", "22\t2026-01-01T00:00:02Z"],
                         "the cutover holds the labelled pull requests, though the engine is still native")
        self.assertNotIn("GX_QUEUE_HOLD", self.load()["vars"])

    def test_cutover_refuses_a_busy_native_queue(self):
        self.state["queue_count"] = 2
        self.save()
        r = self.run_queue("cutover", "--apply")
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("step 1 FAILED", r.stdout)
        self.assertEqual(self.writes(), [])

    def test_cutover_precondition_fails_when_the_configuration_names_another_base(self):
        self.state["config"] = "pull_request_rules:\n  - name: q\n    base=queue-lab  # not main\n"
        self.save()
        r = self.run_queue("cutover", "--apply")
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("step 1 FAILED", r.stdout)
        self.assertIn("must already name base main", r.stdout)
        self.assertEqual(self.writes(), [])

    def test_no_manual_step_in_either_plan(self):
        for verb in ("cutover", "rollback"):
            r = self.run_queue(verb)
            self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
            self.assertNotIn("manual", r.stdout.lower(), verb)
        r = self.run_queue("cutover", "--apply")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertNotIn("MANUAL", r.stdout)

    def test_cutover_refuses_an_existing_hold(self):
        os.makedirs(os.path.dirname(self.hold))
        with open(self.hold, "w") as f:
            f.write("reason\tearlier\n")
        r = self.run_queue("cutover", "--apply")
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("step 1 FAILED", r.stdout)
        self.assertEqual(self.writes(), [])

    def test_cutover_apply_completes(self):
        r = self.run_queue("cutover", "--apply")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        s = self.load()
        self.assertEqual(s["vars"]["QUEUE_ENGINE"], "batch")
        self.assertFalse(s["mq"])
        self.assertTrue(s["update"])
        self.assertEqual((s["context"], s["bypass"]), ("pr", "Integration 10562 (always)"))
        self.assertFalse(s["prs"]["20"]["auto"])
        for n in ("20", "21", "22"):
            self.assertIn("queue", s["prs"][n]["labels"], n)
        self.assertFalse(os.path.exists(self.hold))

    def test_rollback_apply_restores_auto_merge_on_the_labelled(self):
        self.state.update(mq=False, vars={"QUEUE_ENGINE": "batch"})
        self.save()
        r = self.run_queue("rollback", "--apply")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        s = self.load()
        self.assertEqual(s["vars"]["QUEUE_ENGINE"], "native")
        self.assertTrue(s["mq"])
        self.assertEqual((s["update"], s["context"], s["bypass"]), (False, "gate", ""))
        for n in ("21", "22"):
            self.assertTrue(s["prs"][n]["auto"], n)
            self.assertEqual(s["prs"][n]["labels"], [], n)
        self.assertEqual((s["prs"]["20"]["auto"], s["prs"]["20"]["labels"]), (True, []))  # not queued: untouched
        merges = [c for c in self.writes() if c.startswith("gh pr merge")]
        self.assertEqual(merges, ["gh pr merge 21 --auto --squash --repo owner/repo",
                                  "gh pr merge 22 --auto --squash --repo owner/repo"])
        self.assertFalse(os.path.exists(self.hold))  # dropped, nothing labelled again


class Usage(Sandbox):
    def test_help(self):
        r = self.run_queue("--help")
        self.assertEqual(r.returncode, 0)
        self.assertIn("tools/ci/queue.sh cutover", r.stdout)
        self.assertNotIn("set -u", r.stdout)

    def test_shellcheck_when_present(self):
        sc = os.path.join(ROOT, ".bin", "shellcheck")
        if not os.path.exists(sc):
            self.skipTest("the pinned shellcheck is not installed here")
        r = subprocess.run([sc, QUEUE], capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stdout)


def rules(body):
    return {r["type"]: r for r in body["rules"]}


class Rulesets(unittest.TestCase):
    def setUp(self):
        self.native = json.loads(read(NATIVE))
        self.batch = json.loads(read(BATCH))

    def test_same_conditions_and_the_required_contexts_differ_by_design(self):
        def context(body):
            return rules(body)["required_status_checks"]["parameters"]["required_status_checks"]

        self.assertEqual(self.native["conditions"], self.batch["conditions"])
        self.assertEqual(context(self.native), [{"context": "gate"}])
        self.assertEqual(context(self.batch), [{"context": "pr"}])
        self.assertEqual(rules(self.native)["required_status_checks"]["parameters"]["strict_required_status_checks_policy"],
                         rules(self.batch)["required_status_checks"]["parameters"]["strict_required_status_checks_policy"])

    def test_batch_restricts_updates_native_does_not(self):
        self.assertEqual(rules(self.batch)["update"], {"type": "update"})
        self.assertNotIn("update", rules(self.native))

    def test_merge_queue_in_exactly_one(self):
        self.assertIn("merge_queue", rules(self.native))
        self.assertNotIn("merge_queue", rules(self.batch))

    def test_only_writable_keys_and_no_comments(self):
        allowed = {"name", "target", "enforcement", "conditions", "rules", "bypass_actors"}
        for body in (self.native, self.batch):
            self.assertEqual(set(body), allowed)

    def test_bypass_is_the_queue_app_only_in_batch(self):
        self.assertEqual(self.native["bypass_actors"], [])
        self.assertEqual(self.batch["bypass_actors"],
                         [{"actor_id": 10562, "actor_type": "Integration", "bypass_mode": "always"}])

    def test_native_equals_the_live_ruleset_on_every_writable_field(self):
        if not os.path.exists(LIVE):
            self.skipTest("no saved copy of the live ruleset in this checkout")
        live = json.loads(read(LIVE))
        for k in ("name", "target", "enforcement", "conditions", "rules", "bypass_actors"):
            self.assertEqual(self.native[k], live[k], k)


if __name__ == "__main__":
    unittest.main()
