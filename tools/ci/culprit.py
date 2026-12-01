#!/usr/bin/env python3
"""A failed merge-group gate run becomes a named culprit, one issue per failing test and a comment
on the pull request (.github/workflows/culprit.yml). It only reads runs and writes issues and
comments: it never cancels, re-runs or removes anything.

    GITHUB_REPOSITORY=o/r GH_TOKEN=... python3 tools/ci/culprit.py RUN_ID [--dry-run] [--wait SECONDS]

The queue already bisects. Each entry's group is the group ahead of it plus one pull request (the
branch `gh-readonly-queue/<base>/pr-<N>-<parent sha>` is the parent group plus #N, squashed), and
GitHub removes an entry for `failed_checks` only once the entries ahead of it are settled. So the
first group that fails with every group ahead green names its own pull request, and nothing is
built again here. The script reads the `gate` status of each commit ahead in the group (waiting up
to --wait seconds, default 300, for the ones still running) and says which case holds:

  culprit   every group ahead passed (or none is ahead): #N broke it, alone or together with a
            pull request ahead of it. Comment on #N.
  behind    a group ahead failed too: the first failing one is the culprit, and its own run
            reports it. No comment on #N; the queue rebuilds it.
  suspect   a group ahead has no result (cancelled, timed out, still running): #N is named,
            unconfirmed.

The failing tests come from the failed jobs' logs: Bazel's `FAIL: //target` and the test binary's
`test NAME ... FAILED` lines give `//target::NAME`; a job that failed with no test line gives its
`gate: FAIL <step>`. A group the `plan` job itself refused is a queue rule, not a test: it gets a
comment on the pull request and no issue. Each distinct failing test gets one open issue, found
again by a marker in its body (labelled `ready`), which a later failure of the same test comments
on. A run that retry.yml is about to re-run (no `gate: FAIL`, first attempt) is left alone. Under
HEADGREEN a later group that passes merges the failing one with it: the issue then records a flake.

Only `gh api` is called, through one function, so the test (test_culprit.py) swaps in a fake.
"""
import json
import os
import re
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from retry_decide import VERDICT, decide as retry_decide  # noqa: E402
from verdict import kind  # noqa: E402

REF = re.compile(r"^gh-readonly-queue/(.+)/pr-(\d+)-([0-9a-f]{7,40})$")
TARGET = re.compile(r"\bFAIL: (//\S+) \(")
TEST = re.compile(r"\btest (\S+) \.\.\. FAILED\s*$")
PR_OF = re.compile(r"\(#(\d+)\)\s*$")
M_ISSUE = "<!-- queue-failure: %s -->"
M_RUN = "<!-- queue-failure-run: %s -->"
MAX_ISSUES = 6  # a cascade (one broken table fails a corpus) is not twenty issues
MAX_AHEAD = 20


def failing(job, log):
    """The failing test ids of one failed job, in log order, once each."""
    group = job.split(" ")[0]
    found, target = [], None
    for line in log.splitlines():
        m = TARGET.search(line)
        if m:
            target = m.group(1)
            found.append(target)
            continue
        m = TEST.search(line)
        if m:
            found.append("%s::%s" % (target or group, m.group(1)))
    # A target with a named test is covered by the test's id.
    ids = [f for f in found if "::" in f or not any(g.startswith(f + "::") for g in found)]
    if not ids:
        verdicts = VERDICT.findall(log)
        fail = [v for v in verdicts if kind(v) == "fail"]
        tmo = [v for v in verdicts if kind(v) == "timeout"]
        if fail:
            ids = ["%s step %s" % (group, fail[0].split()[1])]
        else:
            ids = ["%s %s" % (group, "timeout" if tmo else "no verdict")]
    out = []
    for i in ids:
        i = re.sub(r"[^\w/:.\- ]", "_", i)
        if i not in out:
            out.append(i)
    return out


def classify(ahead):
    """(case, first failing pull request ahead or None) from [(pr, gate state)] oldest first."""
    for pr, state in ahead:
        if state == "failure":
            return "behind", pr
    if all(state == "success" for _, state in ahead):
        return "culprit", None
    return "suspect", None


def issue_body(test, marker):
    return "\n".join([
        "`%s` failed in a merge group. The queue removes the pull request named below, so main is" % test,
        "not broken: the fix belongs on that pull request's branch (rebase on main, run the test, push,",
        "queue again). Close this issue when it lands. Each later failure of the same test is a comment here.",
        "",
        marker,
    ])


def occurrence(run, pr, case, first, ahead, tests):
    """The text of one failure: the issue comment and the pull request comment share it."""
    says = {
        "culprit": "Culprit: #%d. Every group ahead of it passed, so it fails alone or together with a pull request ahead." % pr,
        "behind": "The group of #%s ahead failed first: that one is the culprit, and #%d only rode behind it." % (first, pr),
        "suspect": "Suspect: #%d, unconfirmed: a group ahead of it has no test result (cancelled, timed out or still running)." % pr,
    }[case]
    lines = ["Merge group of #%d failed: %s (attempt %s, commit %s)." % (pr, run["html_url"], run.get("run_attempt", 1), run["head_sha"][:9]), "", says, ""]
    lines += ["Failing:"] + ["- `%s`" % t for t in tests] + [""]
    if ahead:
        lines += ["Ahead of it in the group: " + ", ".join("#%s (%s)" % (p, s) for p, s in ahead) + "."]
    else:
        lines += ["Nothing was ahead of it in the group: it fails on main plus itself."]
    return "\n".join(lines)


class Hub:
    """The GitHub calls, over one `gh(args, stdin)` -> (rc, stdout)."""

    def __init__(self, repo, gh=None, dry=False):
        self.repo, self.dry = repo, dry
        self.gh = gh or self._gh

    @staticmethod
    def _gh(args, stdin=None):
        p = subprocess.run(["gh", *args], input=stdin, capture_output=True, text=True)
        if p.returncode != 0:
            print("culprit: gh %s: %s" % (" ".join(args[:3]), p.stderr.strip()[-200:]), file=sys.stderr)
        return p.returncode, p.stdout

    def get(self, path, paginate=False):
        """One document; with `paginate` every page's items in one list (gh prints the pages back to back)."""
        rc, out = self.gh(["api", "repos/%s/%s" % (self.repo, path)] + (["--paginate"] if paginate else []))
        if rc != 0 or not out.strip():
            return None
        if not paginate:
            return json.loads(out)
        items, at, dec = [], 0, json.JSONDecoder()
        while at < len(out):
            page, at = dec.raw_decode(out, at)
            items += page
            at += len(out[at:]) - len(out[at:].lstrip())
        return items

    def text(self, path):
        rc, out = self.gh(["api", "repos/%s/%s" % (self.repo, path)])
        return out if rc == 0 else ""

    def send(self, method, path, data):
        if self.dry:
            print("culprit: dry run: %s %s" % (method, path))
            return {"number": 0}
        rc, out = self.gh(["api", "--method", method, "repos/%s/%s" % (self.repo, path), "--input", "-"], json.dumps(data))
        return json.loads(out) if rc == 0 and out.strip() else None

    def gate_state(self, sha):
        """The newest `gate` status of a commit: success, pending, failure (a `FAIL ...` verdict),
        timeout or not run (a failure status that names no failing step), or none."""
        for s in self.get("commits/%s/statuses?per_page=100" % sha) or []:
            if s.get("context") == "gate":
                state, desc = s.get("state", "none"), s.get("description") or ""
                if state in ("failure", "error"):
                    return "failure" if desc.startswith("FAIL") else "timeout" if desc.startswith("TIMEOUT") else "not run"
                return state
        return "none"

    def open_issues(self):
        return [i for i in self.get("issues?state=open&per_page=100", paginate=True) or [] if "pull_request" not in i]


def group_ahead(hub, base, head_sha, pr):
    """[(pull request, sha)] of the group's commits not on `base` yet, oldest first, without #pr's own."""
    cmp_ = hub.get("compare/%s...%s" % (base, head_sha)) or {}
    out = []
    for c in cmp_.get("commits", []):
        m = PR_OF.search(c["commit"]["message"].splitlines()[0])
        n = int(m.group(1)) if m else None
        if c["sha"] != head_sha and n != pr:
            out.append((n or c["sha"][:9], c["sha"]))
    return out[-MAX_AHEAD:]


def settle(hub, ahead, wait, sleep=time.sleep, every=30):
    """[(pull request, gate state)]; polls while a group ahead is pending, for at most `wait` seconds."""
    left = wait
    while True:
        states = [(n, hub.gate_state(sha)) for n, sha in ahead]
        if left <= 0 or classify(states)[0] != "suspect" or not any(s == "pending" for _, s in states):
            return states
        sleep(every)
        left -= every


def file_issues(hub, tests, text, run_id):
    """One open issue per failing test; returns [(test, issue number, "new" or "seen")]."""
    done = []
    issues = hub.open_issues()
    for test in tests[:MAX_ISSUES]:
        marker = M_ISSUE % test
        have = sorted(i["number"] for i in issues if marker in (i.get("body") or ""))
        if have:
            n, what = have[0], "seen"
        else:
            made = hub.send("POST", "issues", {"title": "queue: %s fails in a merge group" % test, "body": issue_body(test, marker), "labels": ["ready"]})
            if not made:
                continue
            n, what = made["number"], "new"
            # Two failed groups can report one test at once: the lowest number keeps the issue.
            older = sorted(i["number"] for i in hub.open_issues() if marker in (i.get("body") or "") and i["number"] < n)
            if older and not hub.dry:
                hub.send("PATCH", "issues/%d" % n, {"state": "closed", "state_reason": "not_planned"})
                hub.send("POST", "issues/%d/comments" % n, {"body": "Duplicate of #%d." % older[0]})
                n, what = older[0], "seen"
        hub.send("POST", "issues/%d/comments" % n, {"body": text + "\n\n" + M_RUN % run_id})
        done.append((test, n, what))
    return done


def report(hub, run_id, wait=300, sleep=time.sleep):
    """Reports one run; returns the lines for the job summary."""
    run = hub.get("actions/runs/%s" % run_id) or {}
    m = REF.match(run.get("head_branch") or "")
    if run.get("event") != "merge_group" or run.get("conclusion") != "failure" or not m:
        return ["culprit: run %s is not a failed merge-group run: nothing to do" % run_id]
    base, pr = m.group(1), int(m.group(2))
    jobs = (hub.get("actions/runs/%s/jobs?per_page=100" % run_id) or {}).get("jobs", [])
    failed = [j for j in jobs if j.get("conclusion") == "failure" and j["name"] != "verdict"]
    logs = [(j["name"], hub.text("actions/jobs/%s/logs" % j["id"])) for j in failed]
    todo, why = retry_decide("failure", str(run.get("run_attempt", 1)), "merge_group", "\n".join(l for _, l in logs))
    if todo == "rerun":
        return ["culprit: run %s is re-run once first (%s): nothing to report yet" % (run_id, why)]
    tests = []
    for name, log in logs:
        tests += [t for t in failing(name, log) if t not in tests]
    if not tests:
        tests = ["gate no failed job"]
    if all(t.startswith("plan ") for t in tests):
        # The plan job refused the group (a queue rule, not a test): say so on the pull request, file nothing.
        why = [v for _, l in logs for v in VERDICT.findall(l) if kind(v) == "fail"] or tests
        mark = M_RUN % run_id
        if not any(mark in (c.get("body") or "") for c in hub.get("issues/%d/comments?per_page=100" % pr, paginate=True) or []):
            hub.send("POST", "issues/%d/comments" % pr, {"body": "Merge group of #%d was refused before any test ran: %s\n\n`%s`\n\n%s" % (pr, run["html_url"], why[0], mark)})
        return ["culprit: run %s, group of #%d: refused by the plan job (%s); commented on #%d" % (run_id, pr, why[0], pr)]
    ahead = settle(hub, group_ahead(hub, base, run["head_sha"], pr), wait, sleep)
    case, first = classify(ahead)
    text = occurrence(run, pr, case, first, ahead, tests)
    filed = file_issues(hub, tests, text, run_id)
    lines = ["culprit: run %s, group of #%d: %s%s" % (run_id, pr, case, " #%s" % first if first else "")]
    lines += ["culprit: `%s`: issue #%s (%s)" % f for f in filed]
    if len(tests) > MAX_ISSUES:
        lines.append("culprit: %d more failing tests share the first issue's comment" % (len(tests) - MAX_ISSUES))
    if case != "behind":
        mark = M_RUN % run_id
        seen = any(mark in (c.get("body") or "") for c in hub.get("issues/%d/comments?per_page=100" % pr, paginate=True) or [])
        if not seen:
            refs = "".join("\n- #%s `%s`" % (n, t) for t, n, _ in filed)
            hub.send("POST", "issues/%d/comments" % pr, {"body": text + ("\n\nIssues:" + refs if refs else "") + "\n\n" + mark})
            lines.append("culprit: commented on #%d" % pr)
    return lines


def main(argv):
    args = [a for a in argv if not a.startswith("--")]
    wait = 300
    if "--wait" in argv:
        wait = int(argv[argv.index("--wait") + 1])
        args.remove(str(wait))
    if len(args) != 1:
        print(__doc__.split("\n\n")[1].strip(), file=sys.stderr)
        return 2
    hub = Hub(os.environ["GITHUB_REPOSITORY"], dry="--dry-run" in argv)
    print("\n".join(report(hub, args[0], wait)))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
