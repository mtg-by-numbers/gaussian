#!/usr/bin/env python3
"""The cause line of an event-stream re-pin, generated from the patch (#2741).

The pins workflow's `stream` job re-measures crates/gx-bench/tests/stream_hash.pins; a feature
pull request never edits it. This prints, for the bot's commit and pull request body, which drives
moved (their old and new rows field) and the commits that landed on main since the file last changed,
so a reader can find the change that moved the stream.

  python3 tools/ci/stream_cause.py stream.patch --tip SHA
"""
import argparse
import subprocess
import sys

PINS = "crates/gx-bench/tests/stream_hash.pins"
LIMIT = 15


def rows(patch):
    """{drive: (old, new)} of the pin lines a unified diff changes; a side is (rows, hash) or None."""
    old, new = {}, {}
    for line in patch.splitlines():
        if line[:1] not in "+-" or line[:3] in ("+++", "---"):
            continue
        f = line[1:].split("\t")
        if len(f) != 3 or not (f[1].isdigit() and f[2].isdigit()):
            continue
        (old if line[0] == "-" else new)[f[0]] = (int(f[1]), int(f[2]))
    return {d: (old.get(d), new.get(d)) for d in sorted(set(old) | set(new)) if old.get(d) != new.get(d)}


def moved(drive, old, new):
    if old is None or new is None:
        return f"{drive} {'added' if old is None else 'removed'}"
    what = f"rows {old[0]} -> {new[0]}" if old[0] != new[0] else "same rows"
    return f"{drive} ({what}, hash {old[1]} -> {new[1]})"


def commits(tip):
    """Subjects of the non-pins commits to crates since the pins file last changed, newest first."""
    def git(*a):
        r = subprocess.run(["git", *a], capture_output=True, text=True)
        return r.stdout.strip() if r.returncode == 0 else ""
    last = git("log", "-1", "--format=%H", tip, "--", PINS)
    if not last:
        return []
    subj = git("log", "--format=%s", f"{last}..{tip}", "--", "crates").splitlines()
    return [s for s in subj if not s.startswith("pins:")]


def cause(patch, tip):
    moves = rows(patch)
    if not moves:
        return ""
    out = ["The event stream moved: " + "; ".join(moved(d, *v) for d, v in moves.items()) + "."]
    subj = commits(tip) if tip else []
    if subj:
        out.append(f"Commits to crates since the pins last changed ({len(subj)}), newest first:")
        out += [f"- {s}" for s in subj[:LIMIT]]
        if len(subj) > LIMIT:
            out.append(f"- and {len(subj) - LIMIT} more")
    return "\n".join(out)


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("patch")
    ap.add_argument("--tip", default="")
    a = ap.parse_args(argv)
    with open(a.patch) as f:
        text = cause(f.read(), a.tip)
    if text:
        print(text)
    return 0


if __name__ == "__main__":
    sys.exit(main())
