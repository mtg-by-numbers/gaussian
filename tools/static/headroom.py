#!/usr/bin/env python3
"""Headroom report: the tracked .rs files near the 750-line warning (#2739). Report only.

    python3 tools/static/headroom.py [--cap N] [--margin N] [--json]

Lists every tracked .rs file within MARGIN lines of CAP, and every file over it, longest
first, one line each `<lines> <path> (<room> left)` (`<over> over` past the cap), then one
summary line. It always exits 0: file length is a warning, never a block (owner decision
2026-12-19, D-SIZE-1219); ratchet.py warns on files over 750 lines and enforces function-level
limits, and hotspots.py names the files to split. The default cap is the one
tools/orch/preflight.sh reads (GX_SOFT_CAP's default), the 750 CONTRIBUTING.md states.
"""
import argparse
import json
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
DEFAULT_CAP = 750
DEFAULT_MARGIN = 50


def default_cap(root=ROOT):
    """preflight.sh's SOFT_CAP default, else DEFAULT_CAP."""
    try:
        with open(os.path.join(root, "tools", "orch", "preflight.sh")) as f:
            m = re.search(r"^SOFT_CAP=\$\{GX_SOFT_CAP:-(\d+)\}", f.read(), re.M)
    except OSError:
        return DEFAULT_CAP
    return int(m.group(1)) if m else DEFAULT_CAP


def tracked_rs(root=ROOT):
    out = subprocess.run(
        ["git", "ls-files", "-z", "--", "*.rs"],
        cwd=root, capture_output=True, check=True,
    ).stdout.decode()
    return [p for p in out.split("\0") if p]


def count_lines(root, path):
    try:
        with open(os.path.join(root, path), "rb") as f:
            return f.read().count(b"\n")
    except OSError:
        return None


def near(counts, cap, margin):
    """(lines, path) pairs at or above cap - margin, longest first, ties by path."""
    hits = [(n, p) for p, n in counts.items() if n >= cap - margin]
    return sorted(hits, key=lambda h: (-h[0], h[1]))


def line(n, path, cap):
    room = cap - n
    return f"{n} {path} ({room} left)" if room >= 0 else f"{n} {path} ({-room} over)"


def summary(hits, total, cap, margin):
    over = sum(1 for n, _ in hits if n > cap)
    full = sum(1 for n, _ in hits if n == cap)
    return (
        f"headroom: {len(hits)} of {total} .rs files within {margin} lines of the {cap} cap "
        f"({over} over, {full} at the cap)"
    )


def report(counts, cap, margin, as_json=False):
    hits = near(counts, cap, margin)
    if as_json:
        return json.dumps(
            {
                "cap": cap,
                "margin": margin,
                "files": [{"path": p, "lines": n, "room": cap - n} for n, p in hits],
                "total": len(counts),
            },
            indent=2,
        )
    rows = [line(n, p, cap) for n, p in hits]
    return "\n".join(rows + [summary(hits, len(counts), cap, margin)])


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--cap", type=int, default=None, help="line cap (default: preflight.sh's)")
    ap.add_argument("--margin", type=int, default=DEFAULT_MARGIN)
    ap.add_argument("--json", action="store_true")
    args = ap.parse_args(argv)
    cap = args.cap if args.cap is not None else default_cap()
    counts = {}
    for p in tracked_rs():
        n = count_lines(ROOT, p)
        if n is not None:
            counts[p] = n
    print(report(counts, cap, args.margin, args.json))
    return 0


if __name__ == "__main__":
    sys.exit(main())
