#!/usr/bin/env python3
"""The M1 and M1+ deck floors (roadmap F4), re-pinned on main by the pins workflow.

The gate is the `m1_progress` test itself (crates/gx-bench/tests/m1_precons/floors.rs). It fails a
pull request in two cases: a card the file lists as compiled stops compiling, or a list's blocked
cards gain one the file does not list. Per card, not per count: a count floor the bot raises leaves
room that two changes can spend together (crossed merges, 12-19, census #6293).

This script only writes the file. It reads the test's lines:

    m1_progress: <list> cards=<n> compiled=<n> blocked=<n>
    m1_ids: <list> compiled <oracle id> <oracle id> ...
    m1_ids: <list> blocked <oracle id> ...

`<list>` is a deck list stem: `001`, `002`, `004`, `005` for the four M1 lists, and `plus-<stem>`
for the M1+ precon lists. The floors live in one file, `FLOORS` (a derived pin, written only by the
pins workflow, see tools/ci/pins.py), with three kinds of line:

    <list> TAB <compiled> TAB <blocked>          the counts at the last re-pin (they restate the ids)
    compiled-id TAB <list> TAB <oracle id>       compiled at a re-pin; the union over re-pins
    blocked-id TAB <list> TAB <oracle id>        blocked at a re-pin; the union over re-pins

  python3 tools/ci/m1_floors.py repin  < test-output

A re-pin writes this run's counts and adds this run's ids. It never drops an id. A list this run
did not measure keeps its lines. A run that measured nothing writes nothing.
"""
import argparse
import os
import re
import sys

FLOORS = "crates/gx-bench/tests/m1/m1.floors"
LINE = re.compile(r"^m1_progress: (\S+) cards=(\d+) compiled=(\d+) blocked=(\d+)\s*$")
IDS = re.compile(r"^m1_ids: (\S+) (compiled|blocked)((?: \S+)*)\s*$")
KINDS = ("compiled", "blocked")


def parse_run(text):
    """({list: (compiled, blocked)}, {(kind, list): {ids}}) from the test's output."""
    counts, ids = {}, {}
    for line in text.splitlines():
        line = line.strip()
        m = LINE.match(line)
        if m:
            counts[m.group(1)] = (int(m.group(3)), int(m.group(4)))
            continue
        m = IDS.match(line)
        if m:
            ids.setdefault((m.group(2), m.group(1)), set()).update(m.group(3).split())
    return counts, ids


def parse_floors(text):
    """(counts, ids) as parse_run returns them. A malformed line is an error naming it, never a zero."""
    counts, ids = {}, {}
    for n, line in enumerate(text.splitlines(), 1):
        if not line.strip() or line.startswith("#"):
            continue
        f = line.split("\t")
        bad = ValueError(f"{FLOORS}:{n}: malformed line: {line!r}")
        if len(f) != 3 or not all(f):
            raise bad
        kind = f[0][: -len("-id")] if f[0].endswith("-id") else None
        if kind in KINDS:
            ids.setdefault((kind, f[1]), set()).add(f[2])
        elif f[1].isdigit() and f[2].isdigit():
            counts[f[0]] = (int(f[1]), int(f[2]))
        else:
            raise bad
    return counts, ids


def render(counts, ids):
    out = [f"{k}\t{c}\t{b}\n" for k, (c, b) in sorted(counts.items())]
    for kind in KINDS:
        for (k, stem), s in sorted(ids.items()):
            if k == kind:
                out += [f"{kind}-id\t{stem}\t{i}\n" for i in sorted(s)]
    return "".join(out)


def repin(old, run):
    """The floors after this run: its counts, and the union of the id lines."""
    (old_counts, old_ids), (counts, ids) = old, run
    new_counts = {**old_counts, **counts}
    new_ids = {k: set(v) for k, v in old_ids.items()}
    for k, s in ids.items():
        new_ids.setdefault(k, set()).update(s)
    return new_counts, new_ids


def read_floors(path):
    if not os.path.exists(path):
        return {}, {}
    with open(path) as f:
        return parse_floors(f.read())


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("mode", choices=("repin",))
    ap.add_argument("--floors", default=FLOORS)
    a = ap.parse_args(argv)
    run = parse_run(sys.stdin.read())
    try:
        old = read_floors(a.floors)
    except ValueError as e:
        print(e)
        return 1
    if not run[0]:
        print("m1_floors: no list measured; nothing written")
        return 0
    new = repin(old, run)
    text = render(*new)
    changed = text != render(*old)
    if changed:
        with open(a.floors, "w") as f:
            f.write(text)
    n = sum(len(s) for s in new[1].values())
    print(f"m1_floors: {len(new[0])} list(s), {n} id line(s), {'changed' if changed else 'unchanged'}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
