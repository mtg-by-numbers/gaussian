#!/usr/bin/env python3
"""Warn when a branch adds an id that another open pull request adds too (#4589).

  id_clash.py --base SHA --head SHA [--self BRANCH] [--fixture DIR]

The hand-numbered id spaces below each have a registry test, but two branches that
each add `pub const X: u16 = 17;` merge as two lines with one value. This reads the
constants the branch adds to the registry files and those the other open pull
requests add, and prints `WARN id clash: <space> <id> also in #N` for a shared value.
Never a failure: exit 0 always, silent without a network or `gh`.

Budget: one `gh pr list` call, then one `gh pr diff` for each pull request whose file
list names a registry file. `--fixture DIR` reads `list.json` and `<N>.diff` instead of
`gh` (the tests use recorded diffs).
"""
import argparse
import json
import os
import re
import subprocess
import sys

# file -> id space
SPACES = {
    "crates/gx-prog/src/spell/tally.rs": "turn-tally",
    "crates/gx-prog/src/filter/atom.rs": "atom-kind",
    "crates/gx-prog/src/filter/needs.rs": "needs-bit",
    "crates/gx-prog/src/enter.rs": "counted-kind",
    "crates/gx-state/src/event/emit/act_kind.rs": "act-kind",
    "crates/gx-core/src/marks.rs": "link-id",
}
CONST = re.compile(r"^\+\s*pub const [A-Z][A-Z0-9_]*: u(?:8|16|32) = ([^;]+);")
SHIFT = re.compile(r"^(\d+)\s*<<\s*(\d+)$")


def value(expr):
    """The integer an id constant spells (decimal, hex, `a << b`), else None."""
    expr = expr.strip().replace("_", "")
    m = SHIFT.match(expr)
    if m:
        return int(m.group(1)) << int(m.group(2))
    try:
        return int(expr, 0)
    except ValueError:
        return None


def added_ids(diff):
    """{(space, id)} the unified diff adds to the registry files."""
    out, space = set(), None
    for line in diff.splitlines():
        if line.startswith("+++ "):
            space = SPACES.get(line[6:] if line.startswith("+++ b/") else None)
        elif space:
            m = CONST.match(line)
            v = value(m.group(1)) if m else None
            if v is not None:
                out.add((space, v))
    return out


def run(cmd):
    try:
        r = subprocess.run(cmd, capture_output=True, text=True, timeout=60)
    except (OSError, subprocess.SubprocessError):
        return None
    return r.stdout if r.returncode == 0 else None


def others(fixture, me):
    """[(number, diff)] of the other open pull requests that touch a registry file."""
    if fixture:
        raw = open(os.path.join(fixture, "list.json")).read()
    else:
        raw = run(["gh", "pr", "list", "--state", "open", "--limit", "50",
                   "--json", "number,headRefName,files"])
    try:
        prs = json.loads(raw or "")
    except ValueError:
        return
    for pr in prs:
        if pr.get("headRefName") == me:
            continue
        if not any(f.get("path") in SPACES for f in pr.get("files", [])):
            continue
        if fixture:
            p = os.path.join(fixture, f"{pr['number']}.diff")
            diff = open(p).read() if os.path.exists(p) else None
        else:
            diff = run(["gh", "pr", "diff", str(pr["number"])])
        if diff:
            yield pr["number"], diff


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--base", required=True)
    ap.add_argument("--head", required=True)
    ap.add_argument("--self", dest="me", default="")
    ap.add_argument("--fixture")
    a = ap.parse_args()
    mine_diff = run(["git", "diff", "-U0", "--no-renames", a.base, a.head, "--", *SPACES])
    mine = added_ids(mine_diff or "")
    if not mine:
        return 0
    seen = set()
    for n, diff in others(a.fixture, a.me):
        for space, v in sorted(mine & added_ids(diff)):
            if (space, v, n) not in seen:
                seen.add((space, v, n))
                print(f"WARN id clash: {space} {v} also in #{n}")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception:  # advisory: never fail the preflight
        sys.exit(0)
