#!/usr/bin/env python3
"""The base a merge-group run diffs against: where the group leaves the base branch.

    GITHUB_REPOSITORY=o/r GH_TOKEN=... BASE_REF=refs/heads/main HEAD_SHA=... MG_BASE=... \\
    python3 tools/ci/group_base.py        # prints one SHA

GitHub's `merge_group.base_sha` is the parent of the group's own commit: for an entry behind
others it is the commit of the entry ahead, so a diff from it holds this pull request alone. Every
step that reads "what changed" (the bench rows, the pins, the lane claims) then missed what the
entries ahead changed, and a regression ahead landed behind a pull request whose bench was skipped.
The base here is the merge base of the base branch and the group head (the compare API's
`merge_base_commit`): the diff covers the whole group.

When the API gives no answer after three tries it prints MG_BASE with a warning: the run goes on
with the old, narrower base, never with none.
"""
import json
import os
import subprocess
import sys
import time

TRIES = 3


def gh_api(path):
    """The JSON document `gh api` prints for `path`, or None on an error."""
    try:
        p = subprocess.run(["gh", "api", path], capture_output=True, text=True, timeout=30)
    except subprocess.TimeoutExpired:
        print("group_base: gh api %s: no answer in 30s" % path, file=sys.stderr)
        return None
    if p.returncode != 0:
        print("group_base: gh api %s: %s" % (path, p.stderr.strip()[-200:]), file=sys.stderr)
        return None
    try:
        return json.loads(p.stdout)
    except ValueError:
        return None


def group_base(repo, base_ref, head, fallback, api=gh_api, sleep=time.sleep):
    branch = base_ref[len("refs/heads/"):] if base_ref.startswith("refs/heads/") else base_ref
    for i in range(TRIES):
        doc = api("repos/%s/compare/%s...%s" % (repo, branch, head))
        sha = ((doc or {}).get("merge_base_commit") or {}).get("sha")
        if sha:
            return sha
        if i + 1 < TRIES:
            sleep(5)
    print("::warning title=group base::no merge base for %s...%s; diffing from %s (this entry only)"
          % (branch, head[:10], fallback[:10]))
    return fallback


def main(env=None, api=gh_api, sleep=time.sleep):
    e = os.environ if env is None else env
    print(group_base(e["GITHUB_REPOSITORY"], e["BASE_REF"], e["HEAD_SHA"], e["MG_BASE"], api, sleep))
    return 0


if __name__ == "__main__":
    sys.exit(main())
