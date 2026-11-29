#!/usr/bin/env python3
"""Resolve rebase or merge conflict hunks mechanically, one rule per file.

  python3 tools/orch/conflicts.py both [--dry-run] [FILE...]   # keep both sides, main's first
  python3 tools/orch/conflicts.py main [--dry-run] [FILE...]   # keep main's side only
  python3 tools/orch/conflicts.py list                         # the conflicted files, one per line

With no FILE it works on every conflicted file of the checkout in the current directory
(`git diff --name-only --diff-filter=U`). It prints `FILE HUNKS` per file and exits 1 if a file
has unbalanced markers (left untouched).

Which side is main's: during a REBASE onto main, the upper side (`<<<<<<< HEAD`) is main and the
lower side is the commit being replayed; during a MERGE of main into a branch it is the other way
round, so pass --merge to treat the lower side as main's. A diff3 base section (`|||||||`) is
dropped.

When to use which (the orchestration skill's failure table):
  both   registration lists, module lists, test lists, appended table rows: each side added lines
  main   a generated file (then regenerate it), or a duplicate of a fix main already has
Never use either on logic: hand it back to the author. Read the result, then build and test.
"""
import argparse
import re
import subprocess
import sys

HUNK = re.compile(
    r"^<<<<<<< [^\n]*\n(?P<upper>.*?)(?:^\|\|\|\|\|\|\| [^\n]*\n.*?)?^=======\n(?P<lower>.*?)^>>>>>>> [^\n]*(?:\n|\Z)",
    re.S | re.M,
)
MARKERS = ("<<<<<<< ", "=======", ">>>>>>> ")


def resolve(text, rule, merge=False):
    """Return (new text, hunk count) for one file's text; rule is 'both' or 'main'."""
    def pick(m):
        main, branch = (m.group("lower"), m.group("upper")) if merge else (m.group("upper"), m.group("lower"))
        return main + branch if rule == "both" else main
    return HUNK.subn(pick, text)


def balanced(text):
    """True when no conflict marker is left over after resolution."""
    return not any(line.startswith(MARKERS) for line in text.split("\n"))


def conflicted():
    out = subprocess.run(["git", "diff", "--name-only", "--diff-filter=U"], capture_output=True, text=True, check=True)
    return [p for p in out.stdout.split("\n") if p]


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0], epilog=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("rule", choices=["both", "main", "list"])
    ap.add_argument("files", nargs="*")
    ap.add_argument("--dry-run", action="store_true", help="count hunks, write nothing")
    ap.add_argument("--merge", action="store_true", help="the lower side is main's (a merge, not a rebase)")
    args = ap.parse_intermixed_args(argv)
    if args.rule == "list":
        print("\n".join(conflicted()))
        return 0
    bad = 0
    for path in args.files or conflicted():
        with open(path) as f:
            text = f.read()
        new, n = resolve(text, args.rule, args.merge)
        if not balanced(new):
            print(f"{path} UNBALANCED: left untouched, resolve by hand")
            bad = 1
            continue
        print(f"{path} {n}")
        if n and not args.dry_run:
            with open(path, "w") as f:
                f.write(new)
    return bad


if __name__ == "__main__":
    sys.exit(main())
