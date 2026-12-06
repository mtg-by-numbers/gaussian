#!/usr/bin/env python3
"""Run every Python test file that no tools/gate.sh step names (#2681).

AGENTS.md says the static group runs every Python test; gate.sh lists its
`python3 -m unittest` steps by hand, so a new tools/**/test_*.py or
ops/**/test_*.py would otherwise run nowhere. This step finds each tracked
test_*.py under tools/ and ops/ (fixtures/ excluded) whose path appears in no
other gate.sh line (a glob such as tools/coverage/test_*.py counts) and runs it,
one process per file because unittest loads a file by its bare name and two
same-named files in one run shadow each other. A new test file needs no edit to
gate.sh. A file run inside another step is in COVERED_ELSEWHERE.

  python3 tools/static/pytests.py [--root DIR] [--list]
"""
import argparse
import fnmatch
import os
import re
import subprocess
import sys

ROOTS = ("tools", "ops")
# Run inside a listed step, so it needs no step of its own.
COVERED_ELSEWHERE = {
    # test_orch.py (the stamped orch-tests step) runs it.
    "tools/orch/test_preflight.py",
}
TOKEN = re.compile(r"[\w./*-]*test_[\w*]*\.py")


def tracked(root):
    """Test files under ROOTS: git's list in the repo, a plain walk elsewhere."""
    found = []
    for top in ROOTS:
        for base, dirs, files in os.walk(os.path.join(root, top)):
            dirs[:] = [d for d in dirs if d not in ("fixtures", "__pycache__")]
            for f in files:
                if f.startswith("test_") and f.endswith(".py"):
                    found.append(os.path.relpath(os.path.join(base, f), root))
    return sorted(found)


def named(gate_text, files):
    """Files some gate.sh token names, literally or as a glob."""
    out = set()
    for tok in TOKEN.findall(gate_text):
        out.update(f for f in files if fnmatch.fnmatchcase(f, tok))
    return out


def unlisted(root):
    gate = os.path.join(root, "tools", "gate.sh")
    if not os.path.exists(gate):  # a fixture root keeps its own at the top
        gate = os.path.join(root, "gate.sh")
    with open(gate, encoding="utf-8") as fh:
        text = fh.read()
    files = tracked(root)
    skip = named(text, files) | COVERED_ELSEWHERE
    return [f for f in files if f not in skip]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--root", default=".")
    ap.add_argument("--list", action="store_true")
    args = ap.parse_args()
    todo = unlisted(args.root)
    if args.list:
        print("\n".join(todo))
        return 0
    failed = []
    for f in todo:
        print(f"-- {f}", flush=True)
        if subprocess.run([sys.executable, "-m", "unittest", f], cwd=args.root).returncode:
            failed.append(f)
    print(f"pytests: {len(todo)} unlisted test file(s), {len(failed)} FAILED")
    for f in failed:
        print(f"FAILED {f}")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
