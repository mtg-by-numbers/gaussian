#!/usr/bin/env python3
"""The commit a pull request's diff is measured from: the merge commit's first parent.

On a pull request the gate checks out GitHub's merge commit of the head into the base branch as it
was when the merge commit was made. `github.event.pull_request.base.sha` is the base branch's tip
when the event fired, which can be newer; when main moves in between, `base..HEAD` shows main's
newer changes as if the pull request made them. The merge commit's first parent is the main this
change was merged into, so `first_parent..HEAD` is exactly the pull request's own files.

The checkout is shallow, which hides parents from rev-parse and log, so the parents are read from
the raw commit object and a missing first parent is fetched. When HEAD is not a merge commit, or
the parent cannot be had, the given base stands (a note says so).

Only on a pull request event (GITHUB_EVENT_NAME=pull_request) is HEAD that merge commit. Anywhere else,
such as the pre-push hook after merging main into a branch, a merge commit's first parent is the branch
itself, and diffing from it would count main's files as the change's own: there the given base stands.
"""
import os
import subprocess


def _git(args, cwd=None):
    return subprocess.run(["git", *args], capture_output=True, text=True, cwd=cwd)


def parents(rev="HEAD", cwd=None):
    out = _git(["cat-file", "-p", rev], cwd)
    if out.returncode != 0:
        return []
    found = []
    for line in out.stdout.splitlines():
        if not line:
            break  # the header ends at the first blank line
        if line.startswith("parent "):
            found.append(line.split()[1])
    return found


def diff_base(base, cwd=None):
    """(commit, note): the commit to diff from, and a line to print when it is not `base`."""
    if os.environ.get("GITHUB_EVENT_NAME") != "pull_request":
        return base, ""
    found = parents("HEAD", cwd)
    if len(found) < 2:
        return base, ""
    first = found[0]
    if first == base:
        return base, ""
    if _git(["cat-file", "-e", first + "^{commit}"], cwd).returncode != 0:
        if _git(["fetch", "-q", "--depth=1", "origin", first], cwd).returncode != 0:
            return base, "diffbase: cannot fetch the merge commit's first parent %s; diffing from %s" % (first, base)
    return first, "diffbase: diffing from the merge commit's first parent %s, not %s" % (first, base)
