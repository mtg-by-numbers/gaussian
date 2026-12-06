#!/usr/bin/env python3
"""Refuse a comment that cites a review document that is not in the tree (#573).

Comments once cited review findings by document and number (a REVIEW- id and an
F-number); the documents are not tracked outside docs/history/ and docs/reports/, so a
cite there points nowhere. Slices removed the cites crate by crate; this is the
check that keeps them out. It scans the tracked files under crates/, tools/ and docs/
(docs/history/, docs/reports/, this check and its test excluded) for the pattern
REVIEW- followed by an id, prints file:line per hit and exits 1 on any.

KNOWN is one-sided: sites still on main, per file, that an open slice removes. A
site outside KNOWN, or more sites than its count, fails. A KNOWN entry with fewer
or no sites prints "stale, remove me: <file>" and passes, so the slices land in any
order.

  python3 tools/static/review_cites.py [--root DIR]
"""
import argparse
import os
import re
import subprocess
import sys

PATTERN = re.compile("REVIEW" + r"-[A-Za-z0-9-]+")
ROOTS = ("crates/", "tools/", "docs/")
SKIP_PREFIX = ("docs/history/", "docs/reports/")
SKIP_FILES = ("tools/static/review_cites.py", "tools/static/test_review_cites.py")

# file -> lines still citing, on main. Each goes when its slice lands.
KNOWN = {
}


def in_scope(path):
    return (
        path.startswith(ROOTS)
        and not path.startswith(SKIP_PREFIX)
        and path not in SKIP_FILES
    )


def scan(files):
    """files: {path: text}. Returns [(path, line_number, line)] for every hit."""
    hits = []
    for path in sorted(files):
        if not in_scope(path):
            continue
        for n, line in enumerate(files[path].splitlines(), 1):
            if PATTERN.search(line):
                hits.append((path, n, line.strip()))
    return hits


def judge(hits, known):
    """Returns (failing hits, stale KNOWN files)."""
    per = {}
    for h in hits:
        per.setdefault(h[0], []).append(h)
    bad = []
    for path, rows in per.items():
        allowed = known.get(path, 0)
        if len(rows) > allowed:
            bad.extend(rows)
    stale = sorted(p for p, c in known.items() if len(per.get(p, ())) < c)
    return bad, stale


def tracked(root):
    out = subprocess.run(
        ["git", "-C", root, "ls-files", "-z"], check=True, capture_output=True
    ).stdout.decode()
    files = {}
    for rel in out.split("\0"):
        if not rel or not in_scope(rel):
            continue
        try:
            with open(os.path.join(root, rel), encoding="utf-8") as f:
                files[rel] = f.read()
        except (UnicodeDecodeError, OSError):
            continue
    return files


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("--root", default=os.path.join(os.path.dirname(__file__), "..", ".."))
    args = ap.parse_args(argv)
    bad, stale = judge(scan(tracked(args.root)), KNOWN)
    for p in stale:
        print("stale, remove me: " + p)
    for path, n, line in bad:
        print("%s:%d: %s" % (path, n, line))
    if bad:
        print("review_cites: FAIL %d cite(s) of a review document not in the tree; say the rule or the reason instead" % len(bad))
        return 1
    print("review_cites: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
