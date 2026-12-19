#!/usr/bin/env python3
"""Bench-row pins: a number in prose that is a baseline row, kept to the history file.

  python3 tools/bench/prose_pins.py           # rewrite every `now` pin to the current baseline's value
  python3 tools/bench/prose_pins.py --check   # exit 1 if a pin names no row or commit, or a commit pin's text is wrong

A page (any markdown under docs/ but the dated records in docs/reports/ and docs/history/) writes a
number that is one row of one baseline as

    <!-- pin legal@8 448e20c08 -->2,300<!-- /pin -->
    <!-- pin search_tree_cmdr_s100@4 now G3 -->0.045<!-- /pin -->

The row is `bench@seats` as docs/bench/history.json names it; the commit is a prefix (7 or more hex
digits) of one baseline in that file, or `now` for the newest. The text between the comments is the
value printed with thousands separators, and one decimal when the text has a point. An optional
fourth word scales it: `G3` is the value over a billion to 3 decimals, `M2` over a million to 2,
`M2/100` over a million after dividing by 100 (a per-simulation figure of a 100-simulation row). `--check` fails
when the row or commit is not in the history, or a pin at a commit prints other than the row's value there, so a
typo cannot stay in an article. Only `now` pins are rewritten by a run: a pin at a commit records what the
baseline was, so a mismatch there is a wrong number, never a stale one. `--check` does not compare a `now` pin's
text with the newest baseline: only the pins bot appends a baseline (and rewrites every `now` pin as it does), so
a pull request can neither cause nor fix that difference, and one landing between a PR's check and its merge
turned main red (the bound_numbers case of 12-19, #6292). A `now` pin fails only when no baseline has its row.
Numbers that are not baseline rows (a per-pull-request run, a perf-stat figure) are not pins.
`page.py --check` runs `check()`.
"""
import json
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
DOCS = os.path.join(ROOT, "docs")
HISTORY = os.path.join(DOCS, "bench", "history.json")
SKIP = (os.path.join(DOCS, "reports"), os.path.join(DOCS, "history"))
PIN = re.compile(r"(<!-- pin (\S+) (\S+)(?: ([GM]\d(?:/\d+)?))? -->)([^<]*)(<!-- /pin -->)")


def baselines():
    with open(HISTORY, encoding="utf-8") as fh:
        return json.load(fh)["baselines"]


def printed(value, text, scale=None):
    """`value` as a pin's text prints it: scaled by `scale` (G3, M2, M2/100) or by the text's own point."""
    if scale:
        div, nd = {"G": 1e9, "M": 1e6}[scale[0]] * int(scale.split("/")[1] if "/" in scale else 1), int(scale[1])
        return f"{value / div:,.{nd}f}"
    return f"{value:,.1f}" if "." in text else f"{value:,.0f}"


def resolve(commit, bl):
    """The baseline a pin's commit names, or an error message."""
    if commit == "now":
        return bl[-1], None
    if not re.fullmatch(r"[0-9a-f]{7,40}", commit):
        return None, f"commit {commit!r} is neither `now` nor 7 or more hex digits"
    hit = [b for b in bl if b["commit"].startswith(commit)]
    if len(hit) != 1:
        return None, f"commit {commit} names {len(hit)} baselines in docs/bench/history.json"
    return hit[0], None


def want(row, commit, text, bl, scale=None):
    """(value as it should print, None) or (None, the problem) for one pin."""
    b, err = resolve(commit, bl)
    if err:
        return None, err
    v = b["rows"].get(row)
    if v is None:
        return None, f"no row {row} at {b['commit'][:9]} in docs/bench/history.json"
    return printed(v, text, scale), None


def pages():
    for dirpath, dirs, files in os.walk(DOCS):
        dirs[:] = [d for d in dirs if os.path.join(dirpath, d) not in SKIP]
        for f in sorted(files):
            if f.endswith(".md"):
                yield os.path.join(dirpath, f)


def scan(write=False):
    """(problems, number of pins); with `write`, `now` pins are rewritten in place."""
    bl, problems, count = baselines(), [], 0
    for path in pages():
        with open(path, encoding="utf-8") as fh:
            text = fh.read()
        if "<!-- pin " not in text:
            continue
        rel = os.path.relpath(path, ROOT)

        def sub(mt):
            nonlocal count
            count += 1
            row, commit, scale, shown = mt.group(2), mt.group(3), mt.group(4), mt.group(5)
            line = text.count("\n", 0, mt.start()) + 1
            if commit == "now" and not write:  # the bot's text: only a row no baseline has is a problem
                if not any(row in b["rows"] for b in bl):
                    problems.append(f"{rel}:{line}: pin {row} now: no baseline in docs/bench/history.json has row {row}")
                return mt.group(0)
            right, err = want(row, commit, shown, bl, scale)
            if err:
                problems.append(f"{rel}:{line}: pin {row} {commit}: {err}")
            elif right != shown:
                if write and commit == "now":
                    return mt.group(1) + right + mt.group(6)
                problems.append(f"{rel}:{line}: pin {row} {commit} prints {shown} but the baseline row is {right}")
            return mt.group(0)
        new = PIN.sub(sub, text)
        if write and new != text:
            with open(path, "w", encoding="utf-8") as fh:
                fh.write(new)
    return problems, count


def check():
    """None when every pin matches the history, else the problems."""
    problems, _ = scan()
    return "\n  ".join(problems) if problems else None


def main(argv=None):
    a = sys.argv[1:] if argv is None else argv
    if a not in ([], ["--check"]):
        print(__doc__)
        return 2
    problems, count = scan(write=not a)
    if problems:
        print("pins: " + "\n  ".join(problems))
        return 1
    print(f"pins: {count} pin(s) match docs/bench/history.json")
    return 0


if __name__ == "__main__":
    sys.exit(main())
