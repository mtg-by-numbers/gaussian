#!/usr/bin/env python3
"""Reject a test that restates a version literal (#2741).

A test that writes `assert_eq!(casting::VERSION, "casting/6")` breaks, in an
unrelated PR, the day another PR bumps casting's version. The const is the
truth: compare against it, or leave the check out. This scans every tracked
crates/*/tests/*.rs and crates/*/src/**/*.rs for the two forms

  assert_eq!(<path>::VERSION, "<name>/<n>")    (either argument order)
  assert_eq!(<expr>.version, "<name>/<n>")

and, in any crate, any test-code use (tests/ files, `#[cfg(test)]` tails) of the text of a
non-test `const *VERSION*: &str` or `const *PIN*: &str` as a string literal.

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


ALL = ("crates/*.rs",)


def tracked(root, globs=GLOBS):
    """Tracked .rs files under crates/ that the rule covers."""
    out = subprocess.run(
        ["git", "ls-files", "crates"], cwd=root, check=True, capture_output=True, text=True
    ).stdout.split("\n")
    # fnmatch's `*` crosses `/`, so crates/*/src/*.rs reaches nested modules.
    return [f for f in out if f.endswith(".rs") and any(fnmatch.fnmatch(f, g) for g in globs)]


def scan(text):
    """The 1-based line of each restated version literal in `text`."""
    return [text.count("\n", 0, m.start()) + 1 for m in FORMS.finditer(text)]


# A string const named *VERSION* or *PIN*: the truth a test must compare against.
CONST = re.compile(
    r'\bconst\s+[A-Z0-9_]*(?:VERSION|PIN)[A-Z0-9_]*\s*:\s*&(?:\'static\s+)?str\s*=\s*"([^"\\\n]+)"'
)
MIN_LEN = 4  # a bare "2" or "v1" is too common to be a restated pin


def test_start(path, text):
    """Offset where test code begins in `text`: 0 for an integration test file."""
    if "/tests/" in path or path.endswith("/tests.rs"):
        return 0
    m = re.search(r"#\[cfg\(test\)\]", text)
    return m.start() if m else None


def consts(files):
    """{value: [(file, offset)]} for every non-test version or pin string const."""
    out = {}
    for f, text in files.items():
        t = test_start(f, text)
        if t == 0:
            continue
        for m in CONST.finditer(text):
            if len(m.group(1)) >= MIN_LEN and (t is None or m.start() < t):
                out.setdefault(m.group(1), []).append((f, m.start()))
    return out


def scan_restated(files):
    """(file, line) of each test-code use of a const's string value, as a literal."""
    known = consts(files)
    hits = []
    for f, text in files.items():
        t = test_start(f, text)
        if t is None:
            continue
        for v in known:
            for m in re.finditer(re.escape('"%s"' % v), text[t:]):
                at = t + m.start()
                # a test const defining the same text is a restatement too
                hits.append((f, text.count("\n", 0, at) + 1))
    return hits


def scan_tree(root):
    """Every (file, line) hit in the tracked files, sorted."""
    hits = []
    files = {}
    for f in tracked(root, ALL):
        try:
            with open(os.path.join(root, f), encoding="utf-8") as fh:
                files[f] = fh.read()
        except OSError:
            continue
    for f, text in files.items():
        if any(fnmatch.fnmatch(f, g) for g in GLOBS):
            hits += [(f, n) for n in scan(text)]
    hits += scan_restated(files)
    return sorted(set(hits))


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
