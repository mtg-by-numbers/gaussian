#!/usr/bin/env python3
"""A protected path changes only with the owner's sign-off: the label `owner-ok`.

    GITHUB_EVENT_NAME=pull_request GITHUB_REPOSITORY=o/r GH_TOKEN=... python3 tools/ci/owner_ok.py
    GITHUB_EVENT_NAME=merge_group GITHUB_REPOSITORY=o/r GH_TOKEN=... python3 tools/ci/owner_ok.py --base SHA
    python3 tools/ci/owner_ok.py --pr 1517      # one pull request, by number, from anywhere
    python3 tools/ci/owner_ok.py --list         # the protected paths, one per line

`main` requires only two statuses, the pull request's `pr` and the merge queue's `gate`, so
nothing else stops a protected path from landing: `.mergify.yml` asks for `owner-ok` on
`queue-lab` only, and the ruleset does not ask at all. This is that check. It reads the pull
requests themselves, not the batch diff: on `pull_request` the event's own pull request, and on
`merge_group` every pull request in the group (its commits that the base does not hold yet, each
squashed one per entry, named by the `(#N)` of its subject). A pull request passes when it
changes no protected path, when it carries the label `owner-ok`, or when it is the pins bot's
own branch (`bot/pins`, authored by a bot) changing the derived pins and nothing else (the label
buys nothing there: a file that is not a derived pin fails whichever labels it carries). The
labels are read live, so adding the label and re-running the job passes. Nothing else is exempt.

PROTECTED is the one list. .github/CODEOWNERS and CONTRIBUTING.md section 4 item 3 name exactly its
entries, and test_owner_ok.py fails when either names one it lacks or lacks one it names. The other
places that name protected paths (the list tools/ci/queue.sh reads, CODEOWNERS plus .mergify.yml; the
queue condition in .mergify.yml; AGENTS.md's "Protected paths") may name fewer, never one it lacks.

The gate's own checks are protected (tools/ci/, tools/static/: tracker A3): the policy scripts that
judge a pull request (this one, benched.py, lanes.py, verdict.py, the ratchet and its baselines) must
not change unreviewed in the pull request they judge.

Each failure names every path that needs the sign-off, so the pull request says what to fix.

An API error does NOT fail the step: it warns with its reason and passes (`fail open`). This check is
part of the required `gate` status, shared by every pull request and every merge group, so a GitHub
error here would stall the whole queue for a reason no pull request caused; the same rule the lane
step beside it already follows (`tools/ci/lanes.py`: a failed read keeps the event's labels). A read
that cannot be made of is a WARN, loud in the log and re-runnable.

What does NOT pass is a run with nothing to check: no base for a merge group, or a group commit that
names no pull request. Those are misconfigurations, not weather, and passing them would switch the
check off in silence (ShapeError, below).

Only `gh api` is called, through one function, so the tests pass in a fake.
"""
import argparse
import json
import os
import re
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from pins import ours  # noqa: E402

LABEL = "owner-ok"
BOT_BRANCH = "bot/pins"  # the pins bot's branch, the one exemption, and only for the derived pins
ANY_REPO = "{owner}/{repo}"  # `gh api` fills it from the checkout, so --pr works anywhere
# The protected paths: a directory ends in `/`, anything else is one file. Kept in this order as
# AGENTS.md groups them (layouts, event kinds, IR, alloc, the gate, the bench).
PROTECTED = (
    "docs/hld/layouts/",
    "crates/gx-state/src/store.rs",
    "crates/gx-state/src/event.rs",
    "docs/glossary.md",
    "crates/gx-ir/src/",
    "alloc/signoffs.toml",
    ".github/",
    ".mergify.yml",
    "tools/gate.sh",
    "tools/ci/",
    "tools/static/",
    "crates/gx-bench/src/",
    "docs/hld/spec/bench-baseline.json",
    "tools/bench/regress.py",
    "tools/bench/run.py",
    "tools/bench/gate-rows.json",
)
PR_OF = re.compile(r"\(#(\d+)\)\s*$")
REF_PR = re.compile(r"^refs/pull/(\d+)/")


class ApiError(Exception):
    """The API did not answer (or answered something no check can be made of): the step warns and passes."""


class ShapeError(Exception):
    """The reads answered and there is no pull request in them to check: the step fails, with its reason."""


def entry(path):
    """The PROTECTED entry a path falls under, else None."""
    for p in PROTECTED:
        if path.startswith(p) if p.endswith("/") else path == p:
            return p
    return None


def hits(paths):
    """The paths of a change that are protected."""
    return [f for f in paths if entry(f)]


def gh_api(path):
    """The JSON documents `gh api --paginate` prints for `path`; raises ApiError with its reason."""
    try:
        p = subprocess.run(["gh", "api", "--paginate", path], capture_output=True, text=True, timeout=30)
    except (OSError, subprocess.TimeoutExpired) as err:
        raise ApiError("gh api %s: %s" % (path, err))
    if p.returncode != 0:
        raise ApiError("gh api %s: %s" % (path, p.stderr.strip()[-200:] or "no answer"))
    docs, at, dec = [], 0, json.JSONDecoder()
    text = p.stdout.strip()
    try:
        while at < len(text):
            doc, at = dec.raw_decode(text, at)
            docs.append(doc)
            while at < len(text) and text[at].isspace():
                at += 1
    except ValueError as err:  # a body that is not the JSON asked for
        raise ApiError("gh api %s: unreadable answer (%s)" % (path, err))
    return docs


def pull(repo, number, api=gh_api):
    """One pull request: its head branch, author, labels and files."""
    docs = api("repos/%s/pulls/%d" % (repo, number))
    doc = (docs or [None])[0]
    if not isinstance(doc, dict):
        raise ShapeError("no pull request #%d in the answer" % number)
    user = doc.get("user") or {}
    files = [f["filename"] for page in api("repos/%s/pulls/%d/files?per_page=100" % (repo, number)) or []
             for f in page]
    return {
        "number": number,
        "head": (doc.get("head") or {}).get("ref", ""),
        "author": user.get("login", ""),
        "bot": user.get("type") == "Bot",
        "labels": [l["name"] for l in doc.get("labels") or []],
        "files": files,
    }


def members(repo, base, head, api=gh_api):
    """The pull requests of a merge group, oldest first: its commits the base branch lacks."""
    docs = api("repos/%s/compare/%s...%s" % (repo, base, head))
    out = []
    for c in [c for page in docs or [] for c in page.get("commits", [])]:
        subject = (c.get("commit") or {}).get("message", "").splitlines()[0]
        m = PR_OF.search(subject)
        if not m:
            raise ShapeError("commit %s of the group names no pull request: %r"
                             % (c.get("sha", "?")[:9], subject[:80]))
        if int(m.group(1)) not in out:
            out.append(int(m.group(1)))
    if not out:
        raise ShapeError("the group %s...%s holds no commit that names a pull request" % (base[:9], head[:9]))
    return out


def verdict(p):
    """(kind, paths) for one pull request.

    ok        nothing protected changed
    label     it carries the owner's sign-off
    pins      the pins bot's branch, and every file a derived pin
    protected it changes these protected paths without the label
    bot       the pins bot's branch, and these files are not derived pins
    """
    if p["head"] == BOT_BRANCH and p["bot"]:
        off = [f for f in p["files"] if not ours(f)]
        return ("bot" if off else "pins"), off
    if LABEL in p["labels"]:
        return "label", []
    changed = hits(p["files"])
    return ("protected", changed) if changed else ("ok", [])


def report(pulls):
    """(passed, lines): one line per pull request, and the failure that names every path."""
    lines, bad = [], []
    for p in pulls:
        kind, paths = verdict(p)
        who = "#%d (%s)" % (p["number"], p["head"] or "a deleted branch")
        if kind == "ok":
            lines.append("owner-ok: %s changes no protected path" % who)
        elif kind == "label":
            lines.append("owner-ok: %s carries %s" % (who, LABEL))
        elif kind == "pins":
            lines.append("owner-ok: %s is the pins bot's branch (%s) and changes the derived pins only"
                         % (who, p["author"]))
        elif kind == "protected":
            bad.append(p["number"])
            lines.append("owner-ok: %s changes %d protected %s, which need%s the owner's sign-off and the label %s:"
                         % (who, len(paths), "path" if len(paths) == 1 else "paths",
                            "s" if len(paths) == 1 else "", LABEL))
            lines += ["owner-ok:   " + f for f in paths]
        else:
            bad.append(p["number"])
            lines.append("owner-ok: %s is the pins bot's branch (%s), where only the derived pins may change "
                         "(tools/ci/pins.py); %s also need%s the owner's sign-off and the label %s:"
                         % (who, p["author"], "this file" if len(paths) == 1 else "these files",
                            "s" if len(paths) == 1 else "", LABEL))
            lines += ["owner-ok:   " + f for f in paths]
    if bad:
        lines.append("owner-ok: FAIL %s need%s the owner's sign-off and the label %s: the owner adds it, then "
                     "this job is re-run." % (", ".join("#%d" % n for n in bad),
                                              "s" if len(bad) == 1 else "", LABEL))
    else:
        lines.append("owner-ok: ok, no protected path landed without %s" % LABEL)
    return not bad, lines


def pr_number(env):
    """The pull request of this run, from --pr or the run's ref."""
    m = REF_PR.match(env.get("GITHUB_REF", ""))
    if not m:
        raise ShapeError("not a pull request run (GITHUB_REF is %r): pass --pr N" % env.get("GITHUB_REF", ""))
    return int(m.group(1))


def head_sha():
    p = subprocess.run(["git", "rev-parse", "HEAD"], capture_output=True, text=True)
    if p.returncode != 0:
        raise ApiError("cannot read HEAD: %s" % (p.stderr.strip()[-200:] or "git failed"))
    return p.stdout.strip()


def main(argv=None, env=None, api=gh_api):
    env = os.environ if env is None else env
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--base", default="", help="the commit the group or the pull request builds on")
    ap.add_argument("--pr", type=int, help="the pull request to check (default: the event's own)")
    ap.add_argument("--event", help="pull_request or merge_group (default: GITHUB_EVENT_NAME)")
    ap.add_argument("--head", help="the merge group's head commit (default: HEAD)")
    ap.add_argument("--list", action="store_true", help="print the protected paths and exit")
    a = ap.parse_args(argv)
    if a.list:
        print("\n".join(PROTECTED))
        return 0
    event = a.event or env.get("GITHUB_EVENT_NAME", "")
    repo = env.get("GITHUB_REPOSITORY") or ANY_REPO
    group = event == "merge_group" and not a.pr
    if not group and not (a.pr or event == "pull_request"):
        print("owner-ok: SKIP no pull request here (set GITHUB_EVENT_NAME or --pr N)")
        return 0
    try:
        if group:
            if not a.base:
                raise ShapeError("a merge group needs --base: the commit the group builds on")
            numbers = members(repo, a.base, a.head or head_sha(), api)
            print("owner-ok: the group %s...%s holds %s" % (
                a.base[:9], (a.head or "HEAD")[:9], ", ".join("#%d" % n for n in numbers)))
        else:
            numbers = [a.pr or pr_number(env)]
        pulls = [pull(repo, n, api) for n in numbers]
    except ApiError as err:
        # Fail open: this step is part of the required `gate` status, so a GitHub error would hold every
        # pull request and every merge group for something none of them did. Warn with the reason instead.
        print("::warning title=owner-ok::%s" % err)
        print("owner-ok: WARN %s" % err)
        print("owner-ok: PASS with a warning: a GitHub error never fails the gate; re-run it to check")
        return 0
    except ShapeError as err:
        print("::error title=owner-ok::%s" % err)
        print("owner-ok: FAIL %s" % err)
        return 1
    passed, lines = report(pulls)
    if passed:
        print("\n".join(lines))
        return 0
    print("\n".join(lines[:-1]))
    print("::error title=owner-ok::%s" % lines[-1].removeprefix("owner-ok: FAIL "))
    print(lines[-1])
    return 1


if __name__ == "__main__":
    sys.exit(main())
