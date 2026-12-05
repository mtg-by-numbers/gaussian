#!/usr/bin/env python3
"""A pull request may not edit a path another lane has claimed (tools/ci/lanes.toml).

    python3 tools/ci/lanes.py --base REF [--head-ref BRANCH] [--labels a,b]

Lanes run in parallel and each owns files while it runs. The claims are data: lane name, path
globs, and the head-branch globs whose pull requests belong to the lane. A pull request passes when
every path it changes since REF is unclaimed, or claimed by a lane it belongs to (its head branch
matches, or it carries `lane:<name>`), or when it carries the override label. Otherwise each
claimed path is printed with its lane and the exit status is 1.

The claims are read from REF, not from the working tree: a pull request cannot admit itself, and
a base with no claims file passes. In CI (the gate's `static` group, pull requests only) the head
branch is GITHUB_HEAD_REF and the labels are read live with `gh api` (GH_TOKEN, GITHUB_REPOSITORY,
the number from GITHUB_REF), so a label added after a failure counts on a re-run of the job; the
labels of the event (GX_PR_LABELS, a JSON list) are added to them. Outside a pull request the
labels are unknown: the claimed paths are printed as a warning and the exit status is 0.
"""
import argparse
import fnmatch
import json
import os
import re
import subprocess
import sys
import tomllib

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from scope import glob_match  # noqa: E402
import diffbase  # noqa: E402

FILE = "tools/ci/lanes.toml"
NAME = re.compile(r"^[a-z][a-z0-9-]*$")


def load(text):
    """(override label, [lane]) from the file's text; raises ValueError on a malformed file."""
    doc = tomllib.loads(text)
    lanes = doc.get("lane", [])
    extra = set(doc) - {"override", "lane"}
    if extra or not isinstance(doc.get("override", ""), str):
        raise ValueError("unknown or malformed top-level keys: %s" % ", ".join(sorted(extra) or ["override"]))
    seen = set()
    for lane in lanes:
        name = lane.get("name", "")
        if not NAME.match(str(name)) or name in seen:
            raise ValueError("lane name %r is missing, malformed or repeated" % name)
        seen.add(name)
        if set(lane) - {"name", "branches", "paths"}:
            raise ValueError("lane %s: unknown keys" % name)
        for key in ("branches", "paths"):
            vals = lane.get(key, [])
            if not isinstance(vals, list) or not all(isinstance(v, str) and v for v in vals):
                raise ValueError("lane %s: %s is a list of globs" % (name, key))
        if not lane.get("paths"):
            raise ValueError("lane %s claims no path" % name)
    return doc.get("override", ""), lanes


def member(lane, head_ref, labels):
    return "lane:" + lane["name"] in labels or any(fnmatch.fnmatchcase(head_ref, b) for b in lane.get("branches", []))


def violations(lanes, paths, head_ref, labels):
    """[(path, [claiming lane names])] for the changed paths this pull request may not touch."""
    mine = {l["name"] for l in lanes if member(l, head_ref, labels)}
    out = []
    for path in sorted(paths):
        owners = [l["name"] for l in lanes if any(glob_match(g, path) for g in l["paths"])]
        if owners and not mine & set(owners):
            out.append((path, owners))
    return out


def git(*args):
    return subprocess.run(["git", *args], capture_output=True, text=True)


def live_labels(env):
    """The pull request's labels now, or None when this is no pull request run or the call fails."""
    m = re.match(r"^refs/pull/(\d+)/", env.get("GITHUB_REF", ""))
    if not m or not env.get("GITHUB_REPOSITORY"):
        return None
    try:
        p = subprocess.run(["gh", "api", "repos/%s/issues/%s/labels?per_page=100" % (env["GITHUB_REPOSITORY"], m.group(1)),
                            "--jq", ".[].name"], capture_output=True, text=True)
    except OSError:  # a runner without gh: the event's labels still count
        return None
    return p.stdout.split("\n") if p.returncode == 0 else None


def main(argv=None, env=None):
    env = os.environ if env is None else env
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--base", required=True, help="the commit the change builds on; the claims are read from it")
    ap.add_argument("--head-ref", help="the pull request's head branch (default GITHUB_HEAD_REF, else the current branch)")
    ap.add_argument("--labels", help="comma-separated labels (default: read from the pull request)")
    a = ap.parse_args(argv)
    shown = git("show", "%s:%s" % (a.base, FILE))
    if shown.returncode != 0:
        print("lanes: ok, %s has no %s" % (a.base, FILE))
        return 0
    try:
        override, lanes = load(shown.stdout)
    except ValueError as err:  # tomllib.TOMLDecodeError is a ValueError
        print("lanes: %s at %s does not load: %s" % (FILE, a.base, err))
        return 1
    since, note = diffbase.diff_base(a.base)
    if note:
        print(note)
    diff = git("diff", "--name-only", "--no-renames", since, "HEAD")
    if diff.returncode != 0:
        print("lanes: cannot read the diff since %s: %s" % (since, diff.stderr.strip()))
        return 1
    head_ref = a.head_ref or env.get("GITHUB_HEAD_REF") or git("rev-parse", "--abbrev-ref", "HEAD").stdout.strip()
    known = True
    if a.labels is not None:
        labels = [l for l in a.labels.split(",") if l]
    else:
        live = live_labels(env)
        event = json.loads(env.get("GX_PR_LABELS") or "null")
        known = live is not None or event is not None
        labels = sorted(set(live or []) | set(event or []))
    if override and override in labels:
        print("lanes: ok, the pull request carries %s" % override)
        return 0
    bad = violations(lanes, [p for p in diff.stdout.splitlines() if p], head_ref, labels)
    if not bad:
        print("lanes: ok, %s touches no path another lane claims" % head_ref)
        return 0
    for path, owners in bad:
        print("lanes: %s is claimed by %s" % (path, ", ".join("lane " + o for o in owners)))
    names = sorted({o for _, owners in bad for o in owners})
    how = "leave those paths to the lane, or label the pull request %s%s and re-run the failed job" % (
        " or ".join("lane:" + n for n in names), " (or %s)" % override if override else "")
    if not known:
        print("lanes: WARN %d claimed paths; no pull request here, so its labels are unknown. In CI: %s" % (len(bad), how))
        return 0
    print("lanes: FAIL %s (labels: %s) may not change %d claimed paths: %s" % (head_ref, ", ".join(labels) or "none", len(bad), how))
    return 1


if __name__ == "__main__":
    sys.exit(main())
