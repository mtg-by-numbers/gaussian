"""Repo map check (#2685): docs/agents/repo-map.md has one row per directory that holds tracked files,
at the top level and under tools/, and no row for a directory that holds none.

The directories come from `git ls-files`, not the disk, so untracked and ignored ones (.spike, .cards,
target, .bin, .worktrees) are never asked for. A row is a table line whose first cell is the directory
in backticks (`tools/ci`); its state cell starts with live, history or no caller, its area cell with area/.
Called from tools/spike/check.py (the gate's spike-check step).

  python3 tools/spike/repo_map.py        # print the failures, exit 1 on any
"""
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
MAP = "docs/agents/repo-map.md"
STATES = ("live", "history", "no caller")
ROW = re.compile(r"^\|\s*`([^`]+)`\s*\|(.*)\|\s*$")


def tracked_dirs(files):
    """The top-level directories and the tools/ subdirectories that hold a tracked file."""
    out = set()
    for f in files:
        parts = f.split("/")
        if len(parts) > 1:
            out.add(parts[0])
        if len(parts) > 2 and parts[0] == "tools":
            out.add("tools/" + parts[1])
    return out


def map_rows(text):
    """[(line, dir, cells)] for each table row whose first cell is a backticked directory."""
    out = []
    for n, line in enumerate(text.split("\n"), 1):
        m = ROW.match(line)
        if m:
            out.append((n, m.group(1), [c.strip() for c in m.group(2).split("|")]))
    return out


def problems(files, text):
    """The failure lines for a tracked file list and the map's text."""
    have, fails, seen = tracked_dirs(files), [], {}
    for n, d, cells in map_rows(text):
        if d in seen:
            fails.append(f"{MAP}:{n}: `{d}` already has a row at line {seen[d]}")
        seen[d] = n
        if d not in have:
            fails.append(f"{MAP}:{n}: row names `{d}`, which holds no tracked file")
        # cells: purpose, entry point, state, area
        if len(cells) != 4:
            fails.append(f"{MAP}:{n}: `{d}` needs 4 more cells: purpose, entry point, state, area")
        elif not cells[2].startswith(STATES):
            fails.append(f"{MAP}:{n}: `{d}` state must start with one of {', '.join(STATES)}: {cells[2]!r}")
        elif not cells[3].startswith("area/"):
            fails.append(f"{MAP}:{n}: `{d}` area must start with area/: {cells[3]!r}")
    for d in sorted(have - set(seen)):
        fails.append(f"{MAP}: `{d}` holds tracked files and has no row; add one")
    return fails


def check(root=ROOT):
    try:
        files = subprocess.run(["git", "-C", root, "ls-files"], check=True, capture_output=True, text=True).stdout.split("\n")
    except (OSError, subprocess.CalledProcessError):
        return [f"{MAP}: git ls-files failed, so the tracked directories cannot be read (run from a git checkout)"]
    try:
        with open(os.path.join(root, MAP), encoding="utf-8") as f:
            text = f.read()
    except OSError:
        return [f"{MAP} is missing"]
    return problems([f for f in files if f], text)


if __name__ == "__main__":
    bad = check()
    for b in bad:
        print("  " + b)
    sys.exit(1 if bad else 0)
