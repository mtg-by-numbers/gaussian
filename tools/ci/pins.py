#!/usr/bin/env python3
"""Derived pins have one writer: the `pins` workflow, never a feature pull request.

Some tracked files are derived from the code: the census floors and ids, the event-stream pins, the bench
baseline with the pages generated from it, the analytics rows with their page and charts,
the coverage rows with their page and charts,
and the evidence rows with their page. Several pull requests in the merge queue would
each change them, each from its own base, and every one after the first would conflict or
fail in its group (owner 12-01). So the `pins` workflow (.github/workflows/pins.yml) rewrites
them on main after merges, in a pull request that touches nothing else. Every check over
them is written so that a feature never needs to: the census test passes when a count
rises, and the bench gate compares against the baseline the workflow keeps current.

  python3 tools/ci/pins.py --base REF   # fail when REF..HEAD mixes a pinned path with any other
  python3 tools/ci/pins.py --list       # the pinned and generated paths, one per line
  python3 tools/ci/pins.py --only-ours  # fail when a path read from stdin (one per line) is not one of them
  python3 tools/ci/pins.py --census     # print 1 when the paths on stdin move a census floor, else 0

A change that touches only pinned and generated paths passes: that is the workflow's own
pull request, or a reviewed hand edit that lowers a floor. The gate runs this on pull
requests only; a merge-queue group holds several pull requests at once and is not checked.
"""
import argparse
import fnmatch
import os
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import diffbase  # noqa: E402

# The census floors, the files the workflow's `raise the census floors` step writes
# (GX_CENSUS_PIN=1). They are the only part of its patch that moves a count: the red-first step's
# strength.json row is also a derived pin, but a run that merely appended a row re-measured nothing,
# so the bench is not due (tools/bench/due.py --census-changed).
CENSUS = (
    "crates/gx-compile/tests/census.counts",
    "crates/gx-compile/tests/census.ids",
)
# The M1 and M1+ deck floors (tools/ci/m1_floors.py), raised by the same workflow step. Not a census
# floor: a run that moves them alone does not make the bench due.
M1_FLOORS = "crates/gx-bench/tests/m1/m1.floors"
# The row-stream and decision-hash pins (#2741): a change to the event stream never edits them.
STREAM_PINS = "crates/gx-bench/tests/stream_hash.pins"
# Files a feature pull request must not change.
PINNED = CENSUS + (
    M1_FLOORS,
    # the event-stream pins of gx-bench's stream_hash test, re-measured by the workflow's `stream` job
    STREAM_PINS,
    "docs/hld/spec/bench-baseline.json",
    "docs/hld/spec/analytics.json",
    "docs/hld/spec/strength.json",
    "docs/hld/spec/coverage.json",
    "docs/hld/spec/evidence.json",
    # the standing lockstep run's counts-only summary (tools/xengine/parity/summary.py), read by evidence.py
    "docs/hld/spec/parity-latest.json",
)
# Files regenerated from the pinned ones, which the workflow's pull request also carries.
GENERATED = (
    "docs/hld/spec/bench-manifest.json",
    "docs/bench/*",
    "docs/blog/*",
    # tools/bench/article_charts.py writes the wire-protocol page's answer block and figure
    "docs/hld/17-wire-protocol.md",
    "docs/hld/img/17-answer.svg",
    # the analytics snapshot writes the page, its charts and the roadmap's figures after the row
    "docs/analytics.md",
    "docs/analytics/*.md",
    "docs/img/analytics-*.svg",
    # the scenarios page's ledger figure draws the newest analytics row (tools/site/ledger_figure.py)
    "docs/hld/img/16-ledger.svg",
    "docs/roadmap.md",
    "docs/img/roadmap.svg",
    # the proving page and its charts are derived from strength.json
    "docs/proving.md",
    "docs/img/proving-*.svg",
    # the coverage page and its charts are derived from coverage.json
    "docs/coverage.md",
    "docs/img/coverage-*.svg",
    # the evidence report is a generated section of the compliance page, from evidence.json (tools/analytics/evidence.py)
    "docs/compliance.md",
    # prose that quotes the newest analytics row through <!--num ...--> markers (tools/site/bound_numbers.py)
    "README.md",
    "docs/hld/16-scenarios.md",
    "docs/hld/19-analytics.md",
    "docs/quickstart.md",
    "docs/hld/02-ir-program-filters.md",
)


def pinned(path):
    return path in PINNED


def ours(path):
    return pinned(path) or any(fnmatch.fnmatch(path, g) for g in GENERATED)


def census_moved(paths):
    """Whether a change moved a census floor, not merely another derived pin or page."""
    return any(p in CENSUS for p in paths)


def problems(paths):
    """The pinned paths a change must not hold, empty when it is a feature or a pins-only change."""
    hit = sorted(p for p in paths if pinned(p))
    if not hit or all(ours(p) for p in paths):
        return []
    return hit


def strays(paths):
    """The paths that are neither pinned nor generated: what the pins workflow's patch must not hold."""
    return sorted(p for p in paths if p and not ours(p))


def changed(base):
    base, note = diffbase.diff_base(base)
    if note:
        print(note)
    out = subprocess.run(["git", "diff", "--name-only", "--no-renames", base, "HEAD"],
                         capture_output=True, text=True)
    if out.returncode != 0:
        raise SystemExit(f"pins: cannot read the diff since {base}: {out.stderr.strip()}")
    return [line for line in out.stdout.splitlines() if line]


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--base", help="the commit the change builds on")
    ap.add_argument("--list", action="store_true")
    ap.add_argument("--only-ours", action="store_true", help="check the paths on stdin: the workflow's patch holds nothing else")
    ap.add_argument("--census", action="store_true", help="print 1 when the paths on stdin move a census floor, else 0")
    a = ap.parse_args(argv)
    if a.list:
        print("\n".join(PINNED + GENERATED))
        return 0
    if a.census:
        print(int(census_moved(sys.stdin.read().splitlines())))
        return 0
    if a.only_ours:
        stray = strays(sys.stdin.read().splitlines())
        for p in stray:
            print(f"pins: {p} is not a derived pin or generated page; the workflow's patch must not carry it")
        return 1 if stray else 0
    if not a.base:
        ap.error("--base is required")
    hit = problems(changed(a.base))
    if not hit:
        print("pins: ok, no feature change edits a derived pin")
        return 0
    for p in hit:
        print(f"pins: {p} is written only by the pins workflow; drop it from this change "
              f"(git checkout {a.base} -- {p})")
    return 1


if __name__ == "__main__":
    sys.exit(main())
