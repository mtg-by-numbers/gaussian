#!/usr/bin/env python3
"""Guard edited expectations: a pull request that removes or replaces an `[expect]` fact of an
existing scenario must say, in its body, which rule and why the old fact was wrong (HEALTH T1).

    python3 tools/static/expect_guard.py [--base REF] [--body-file FILE]

Adding a fact, or a whole scenario, or deleting a scenario, needs nothing. For each existing
`scenarios/**/*.scn` whose `[expect]` facts (the non-blank, non-comment lines of every `[expect]`
section, order ignored) lose one the base had, the body needs a line

    Expectation changed: <a rule id the scenario cites> <why the old fact was wrong, 5+ words>

The body comes from --body-file, else the `pull_request.body` of GITHUB_EVENT_PATH. Outside a pull
request event with neither given (a local run) the check says so and passes: CI is where it binds.
Exit 0 pass, 1 violations.
"""
import argparse
import collections
import json
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "tools", "ci"))
import diffbase  # noqa: E402

NOTE_RE = re.compile(r"^\s*Expectation changed:\s*(.+?)\s*$", re.M)
RULE_RE = re.compile(r"\d+(?:\.\d+[a-z]?)*")
MIN_WORDS = 5


def facts(text):
    """The multiset of `[expect]` fact lines of a scenario's text."""
    out, inside = collections.Counter(), False
    for raw in text.splitlines():
        line = raw.strip()
        if line.startswith("[") and line.endswith("]"):
            inside = line == "[expect]"
        elif inside and line and not line.startswith("#"):
            out[line] += 1
    return out


def cited(text):
    """Rule ids a scenario names: its `cites` and `source cr-rule` lines."""
    ids = set()
    for line in text.splitlines():
        parts = line.split()
        if parts[:1] == ["cites"]:
            ids.update(parts[1:])
        elif parts[:2] == ["source", "cr-rule"]:
            ids.update(parts[2:3])
    return ids


def covered(notes, ids):
    """True when one note names a cited rule id and gives a reason of MIN_WORDS words or more."""
    for note in notes:
        words = note.split()
        if len(words) >= MIN_WORDS and ids & {w.strip(",;:()") for w in words}:
            return True
    return False


def violations(changes, body):
    """changes: (path, base text, head text) of existing scenarios; the paths that need a note."""
    notes = NOTE_RE.findall(body or "")
    bad = []
    for path, old, new in changes:
        if sum((facts(old) - facts(new)).values()) and not covered(notes, cited(old) | cited(new)):
            bad.append(path)
    return bad


def git(*args):
    p = subprocess.run(["git", *args], cwd=ROOT, capture_output=True, text=True)
    return p.stdout if p.returncode == 0 else None


def diff_changes(since):
    """(path, base text, head text) for each scenario modified or renamed since `since`."""
    out = git("diff", "-M", "--name-status", since, "HEAD", "--", "scenarios") or ""
    changes = []
    for line in out.splitlines():
        cols = line.split("\t")
        if cols[0][0] not in "MR" or not cols[-1].endswith(".scn"):
            continue
        old = git("show", "%s:%s" % (since, cols[1])) or ""
        new = git("show", "HEAD:%s" % cols[-1]) or ""
        changes.append((cols[-1], old, new))
    return changes


def main(argv):
    ap = argparse.ArgumentParser()
    ap.add_argument("--base", default="origin/main")
    ap.add_argument("--body-file")
    args = ap.parse_args(argv)
    body = None
    if args.body_file:
        body = open(args.body_file, encoding="utf-8").read()
    elif os.environ.get("GITHUB_EVENT_NAME") == "pull_request":
        with open(os.environ["GITHUB_EVENT_PATH"], encoding="utf-8") as f:
            body = (json.load(f).get("pull_request") or {}).get("body") or ""
    since, note = diffbase.diff_base(args.base, cwd=ROOT)
    mb = (git("merge-base", since, "HEAD") or "").strip()
    bad = violations(diff_changes(mb or since), body if body is not None else "")
    if note:
        print(note)
    if bad and body is None:
        print("expect-guard: no pull request body here (local run); CI checks it. Would need a note for:")
    elif bad:
        print("expect-guard: FAIL, a fact of an existing scenario was removed or replaced; the body needs")
        print("  a line `Expectation changed: <rule id> <why the old fact was wrong>` for:")
    else:
        print("expect-guard: ok")
    for p in bad:
        print("  " + p)
    return 1 if bad and body is not None else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
