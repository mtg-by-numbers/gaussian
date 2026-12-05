#!/usr/bin/env python3
"""The M1 and M1+ deck counts as floors (roadmap F4): a pull request that lowers a deck's compiled
count, or raises its blocked-card count, fails; the pins workflow records the counts on main.

The measure is the `m1_progress` test's lines (the ones the site already parses, roadmap_sources.py):

    m1_progress: <list> cards=<n> compiled=<n> blocked=<n>

`<list>` is a deck list stem: `001`, `002`, `004`, `005` for the four M1 lists, `plus-001` to
`plus-005` for the five M1+ precon lists. The floors live in one file, `FLOORS` (a derived pin,
written only by the pins workflow, see tools/ci/pins.py), one line per list:

    <list> TAB <compiled floor> TAB <blocked ceiling>

  python3 tools/ci/m1_floors.py check  < test-output   # fail when a list is under its floor
  python3 tools/ci/m1_floors.py repin  < test-output   # raise the floors (the pins workflow only)

The check is report-only where there is nothing to hold it against: no floors file, a list with no
floor yet, or a run that printed no list (the card release or the deck lists were absent). Pass
`--require` to make an unmeasured list that has a floor a failure (the gate, where the release is
always present). A floor is lowered only by a hand edit in a reviewed diff; `repin` never lowers one
and refuses when a count is already past its floor, writing nothing.
"""
import argparse
import os
import re
import sys

FLOORS = "crates/gx-bench/tests/m1/m1.floors"
LINE = re.compile(r"^m1_progress: (\S+) cards=(\d+) compiled=(\d+) blocked=(\d+)\s*$")


def parse_counts(text):
    """{list: (compiled, blocked)} from the test's output; a list printed twice keeps the last."""
    out = {}
    for line in text.splitlines():
        m = LINE.match(line.strip())
        if m:
            out[m.group(1)] = (int(m.group(3)), int(m.group(4)))
    return out


def parse_floors(text):
    """{list: (compiled floor, blocked ceiling)}; a malformed line is an error naming it, never a zero."""
    out = {}
    for n, line in enumerate(text.splitlines(), 1):
        if not line.strip() or line.startswith("#"):
            continue
        f = line.split("\t")
        if len(f) != 3 or not f[1].isdigit() or not f[2].isdigit():
            raise ValueError(f"{FLOORS}:{n}: not `<list><TAB><compiled><TAB><blocked>`: {line!r}")
        out[f[0]] = (int(f[1]), int(f[2]))
    return out


def render(floors):
    return "".join(f"{k}\t{c}\t{b}\n" for k, (c, b) in sorted(floors.items()))


def violations(floors, counts, require=False):
    """(problems, notes): what fails the check, and what is only reported."""
    bad, notes = [], []
    for stem in sorted(set(floors) | set(counts)):
        if stem not in counts:
            (bad if require else notes).append(f"m1_floors: list {stem} was not measured")
        elif stem not in floors:
            notes.append(f"m1_floors: list {stem} has no floor yet (compiled {counts[stem][0]}, blocked {counts[stem][1]}); report-only")
        else:
            (fc, fb), (c, b) = floors[stem], counts[stem]
            if c < fc:
                bad.append(f"m1_floors: list {stem} compiles {c}, below its floor {fc}")
            if b > fb:
                bad.append(f"m1_floors: list {stem} blocks {b} cards, above its ceiling {fb}")
    return bad, notes


def repin(floors, counts):
    """The floors after this run: the larger compiled and smaller blocked of each; new lists are added.
    Raises ValueError, writing nothing, when a count is already past its floor."""
    bad, _ = violations(floors, counts)
    if bad:
        raise ValueError("\n".join(bad))
    out = dict(floors)
    for stem, (c, b) in counts.items():
        fc, fb = floors.get(stem, (c, b))
        out[stem] = (max(fc, c), min(fb, b))
    return out


def read_floors(path):
    if not os.path.exists(path):
        return {}
    with open(path) as f:
        return parse_floors(f.read())


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("mode", choices=("check", "repin"))
    ap.add_argument("--floors", default=FLOORS)
    ap.add_argument("--require", action="store_true", help="a floored list that was not measured fails")
    a = ap.parse_args(argv)
    counts = parse_counts(sys.stdin.read())
    try:
        floors = read_floors(a.floors)
        if a.mode == "check":
            bad, notes = violations(floors, counts, a.require)
            for n in notes + bad:
                print(n)
            if bad:
                return 1
            print(f"m1_floors: ok, {len(counts)} list(s) measured, {len(floors)} floored")
            return 0
        new = repin(floors, counts)
    except ValueError as e:
        print(e)
        return 1
    if new != floors:
        with open(a.floors, "w") as f:
            f.write(render(new))
    print(f"m1_floors: {len(new)} floor(s), {'raised' if new != floors else 'unchanged'}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
