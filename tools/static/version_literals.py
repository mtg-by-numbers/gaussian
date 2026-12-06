#!/usr/bin/env python3
"""Reject a test that restates a version literal (#2741).

A test that writes `assert_eq!(casting::VERSION, "casting/6")` breaks, in an
unrelated PR, the day another PR bumps casting's version. The const is the
truth: compare against it, or leave the check out. This scans every tracked
crates/*/tests/*.rs and crates/*/src/**/*.rs for the two forms

  assert_eq!(<path>::VERSION, "<name>/<n>")    (either argument order)
  assert_eq!(<expr>.version, "<name>/<n>")

prints each hit as file:line and exits 1 when there is any. The rule is kept in
test_version_literals.py, whose KNOWN list holds the sites a pending PR removes.

  python3 tools/static/version_literals.py [--root DIR]
"""
import argparse
import fnmatch
import os
import re
import subprocess
import sys

LIT = r'"[A-Za-z_][\w-]*/\d+"'
SUBJ = r"(?:[\w:]*::VERSION|[\w.()&*\[\]]*\.version)\b"
FORMS = re.compile(
    r"assert_eq!\(\s*(?:%s\s*,\s*%s|%s\s*,\s*%s)" % (SUBJ, LIT, LIT, SUBJ)
)
GLOBS = ("crates/*/tests/*.rs", "crates/*/src/*.rs")


def tracked(root):
    """Tracked .rs files under crates/ that the rule covers."""
    out = subprocess.run(
        ["git", "ls-files", "crates"], cwd=root, check=True, capture_output=True, text=True
    ).stdout.split("\n")
    # fnmatch's `*` crosses `/`, so crates/*/src/*.rs reaches nested modules.
    return [f for f in out if f.endswith(".rs") and any(fnmatch.fnmatch(f, g) for g in GLOBS)]


def scan(text):
    """The 1-based line of each restated version literal in `text`."""
    return [text.count("\n", 0, m.start()) + 1 for m in FORMS.finditer(text)]


def scan_tree(root):
    """Every (file, line) hit in the tracked files, sorted."""
    hits = []
    for f in tracked(root):
        try:
            with open(os.path.join(root, f), encoding="utf-8") as fh:
                text = fh.read()
        except OSError:
            continue
        hits += [(f, n) for n in scan(text)]
    return sorted(hits)


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--root", default=os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))
    args = ap.parse_args()
    hits = scan_tree(args.root)
    for f, n in hits:
        print("%s:%d: restates a version literal; compare against the const" % (f, n))
    return 1 if hits else 0


if __name__ == "__main__":
    sys.exit(main())
