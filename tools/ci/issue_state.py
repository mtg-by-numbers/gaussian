#!/usr/bin/env python3
"""Keeps an issue's status label current from pull request and issue events
(.github/workflows/issues.yml).

    python3 tools/ci/issue_state.py EVENT_NAME EVENT_JSON [--dry-run]

EVENT_NAME is GitHub's event name (`pull_request` or `issues`), EVENT_JSON the path of the event
payload. GITHUB_REPOSITORY and GITHUB_TOKEN come from the environment. An issue carries exactly
one status label: ready, needs-spec, needs-owner, deferred or in-progress.

  - A pull request to main that is opened, reopened, edited or marked ready for review claims each
    issue its body closes (`Closes|Fixes|Resolves #N`): the issue becomes in-progress and loses
    its other status labels. An edit that drops a reference hands that issue back.
  - A pull request closed without merging hands its in-progress issues back to ready.
  - A merged pull request changes nothing: GitHub closes the issues itself through `Closes #N`,
    and a closed issue is never relabelled.
  - A new issue with no status label gets needs-spec, or needs-owner when it carries `question`
    (the same hygiene as the orchestrator's groom pass).

The decisions are pure functions over the event; `Api` is the thin GitHub layer.
"""
import json
import os
import re
import sys
import urllib.error
import urllib.parse
import urllib.request

STATUS = ("ready", "needs-spec", "needs-owner", "deferred", "in-progress")
CLAIM_ACTIONS = ("opened", "reopened", "edited", "ready_for_review")
KEYWORD = re.compile(
    r"\b(?:close[sd]?|fix(?:e[sd])?|resolve[sd]?)\b:?[ \t]+((?:[\w.-]+/[\w.-]+)?#\d+(?:[ \t]*(?:,|and)[ \t]*#\d+)*)",
    re.I,
)
COMMENT = re.compile(r"<!--.*?-->", re.S)
FENCE = re.compile(r"```.*?```", re.S)


def closing_refs(body):
    """Issue numbers a pull request body closes, in order, once each. Fenced code, HTML comments
    and references into another repository do not count."""
    text = FENCE.sub("", COMMENT.sub("", body or ""))
    found = []
    for m in KEYWORD.finditer(text):
        ref = m.group(1)
        if not ref.startswith("#"):  # owner/repo#N: another repository
            continue
        for n in re.findall(r"#(\d+)", ref):
            if int(n) not in found:
                found.append(int(n))
    return found


def label_names(issue):
    return [l["name"] if isinstance(l, dict) else l for l in issue.get("labels", [])]


def retarget(labels, status):
    """(to add, to remove) so the issue holds exactly `status` among the status labels."""
    have = [l for l in labels if l in STATUS]
    return ([] if status in have else [status]), [l for l in have if l != status]


def pr_plan(action, pr, changes=None):
    """[(issue number, wanted status or None, only-if-in-progress)] for a pull_request event."""
    if action in CLAIM_ACTIONS:
        if pr.get("base", {}).get("ref") != "main" or pr.get("state") == "closed":
            return []
        now = closing_refs(pr.get("body"))
        plan = [(n, "in-progress", False) for n in now]
        if action == "edited" and changes and "body" in changes:
            old = closing_refs((changes["body"] or {}).get("from"))
            plan += [(n, "ready", True) for n in old if n not in now]
        return plan
    if action == "closed":
        if pr.get("merged") or pr.get("base", {}).get("ref") != "main":
            return []
        return [(n, "ready", True) for n in closing_refs(pr.get("body"))]
    return []


def new_issue_status(issue):
    """The status label a freshly opened issue should get, or None when it already has one."""
    labels = label_names(issue)
    if any(l in STATUS for l in labels):
        return None
    return "needs-owner" if "question" in labels else "needs-spec"


def decide(event_name, event, get_issue):
    """[(issue number, labels to add, labels to remove)] for one event. `get_issue(n)` returns
    the issue as the REST API does (None when it does not exist)."""
    out = []
    if event_name == "issues":
        if event.get("action") != "opened":
            return []
        issue = event.get("issue", {})
        want = new_issue_status(issue)
        if want:
            out.append((issue["number"], [want], []))
        return out
    if event_name != "pull_request":
        return []
    own = event.get("pull_request", {}).get("number")
    for n, status, only_claimed in pr_plan(event.get("action"), event.get("pull_request", {}), event.get("changes")):
        if n == own:
            continue
        issue = get_issue(n)
        if not issue or issue.get("pull_request") or issue.get("state") != "open":
            continue
        labels = label_names(issue)
        if only_claimed and "in-progress" not in labels:
            continue
        add, remove = retarget(labels, status)
        if add or remove:
            out.append((n, add, remove))
    return out


class Api:
    """The GitHub REST calls the script needs."""

    def __init__(self, repo, token):
        self.base = f"https://api.github.com/repos/{repo}"
        self.token = token

    def call(self, method, path, data=None):
        req = urllib.request.Request(
            self.base + path,
            method=method,
            data=None if data is None else json.dumps(data).encode(),
            headers={
                "Authorization": f"Bearer {self.token}",
                "Accept": "application/vnd.github+json",
                "X-GitHub-Api-Version": "2022-11-28",
            },
        )
        try:
            with urllib.request.urlopen(req, timeout=30) as r:
                body = r.read()
        except urllib.error.HTTPError as e:
            if e.code == 404:
                return None
            raise
        return json.loads(body) if body else None

    def get_issue(self, n):
        return self.call("GET", f"/issues/{n}")

    def add_labels(self, n, labels):
        self.call("POST", f"/issues/{n}/labels", {"labels": labels})

    def remove_label(self, n, label):
        self.call("DELETE", f"/issues/{n}/labels/{urllib.parse.quote(label)}")


def apply(api, changes):
    for n, add, remove in changes:
        for l in remove:
            api.remove_label(n, l)
        if add:
            api.add_labels(n, add)


def main(argv):
    args = [a for a in argv if not a.startswith("--")]
    if len(args) != 2:
        print(__doc__)
        return 2
    with open(args[1]) as f:
        event = json.load(f)
    api = Api(os.environ["GITHUB_REPOSITORY"], os.environ["GITHUB_TOKEN"])
    changes = decide(args[0], event, api.get_issue)
    for n, add, remove in changes:
        print(f"issue #{n}: +{','.join(add) or '-'} -{','.join(remove) or '-'}")
    if not changes:
        print("issue state: nothing to change")
    if "--dry-run" not in argv:
        apply(api, changes)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
