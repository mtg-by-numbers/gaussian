#!/usr/bin/env python3
"""The clutter counts (rule 94a): a change that raises one fails.

    python3 tools/static/onesource.py [--base SHA] [--tree DIR] [--ref REV]

Counts, at `--ref` (default HEAD) and at the merge base of `--base` and it, what a second reader or a special
case adds: lane files and the lines in them, KINDS lists, exempt functions, `consume(`, `read_rewritten(`,
`Value::Obj(` and `thread_local!` in the reader, functions written twice in the reader, the accept lists of the
member check, and for payment the part kinds named in gx-core, the condition codes named in a payment file and
the functions of the "can it be paid" family. A count that rose fails, naming the files where it rose. A fall
and a move of lines between files pass. There is no exemption list and no label that waives it.

Nothing is stored: both sides are read from git objects, so there is no baseline to keep or to edit. On a pull
request CI checks out the merge of it into main with no history, so there the base is that merge's first
parent (fetched when missing); elsewhere it is `git merge-base`. A base that cannot be read fails. With no
`--base` (the full run on main) there is nothing to compare: the counts are printed.
"""
import argparse
import collections
import hashlib
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
FRONT, COMPILE, CORE = "crates/gx-front/src", "crates/gx-compile/src", "crates/gx-core/src"
LANES = FRONT + "/lower/lanes"
PAY = [CORE + "/payment", CORE + "/control/question", CORE + "/control/question.rs",
       CORE + "/control/activate/afford", CORE + "/control/activate/afford.rs", CORE + "/control/pay",
       CORE + "/control/pay.rs"]
MEMBER = "crates/gx-compile/tests/member_check.rs"
CENSUS = "crates/gx-compile/tests/census.counts"

FN = re.compile(r"^\s*(?:pub(?:\([a-z: ]+\))? )?(?:const |unsafe )*fn ([a-z_0-9]+)", re.M)
TOP = re.compile(r"^(?:pub(?:\([a-z: ]+\))? )?(?:const )?(fn [a-z_0-9]+[^\n]*\{\n(?:.*\n)*?\}\n)", re.M)
PAID = re.compile(r"pays|payable|afford|can_pay|castable")


class Unreadable(Exception):
    pass


def git(tree, *args, data=None):
    p = subprocess.run(["git", "-C", tree, *args], input=data, capture_output=True)
    if p.returncode != 0:
        raise Unreadable("git %s: %s" % (" ".join(args), p.stderr.decode("utf-8", "replace").strip()))
    return p.stdout


def files(tree, rev, *paths):
    """path -> text of every .rs file under `paths` at `rev`."""
    listed = git(tree, "ls-tree", "-r", rev, "--", *paths).decode()
    names = [line.split("\t")[1] for line in listed.splitlines() if line.endswith(".rs")]
    blobs = git(tree, "cat-file", "--batch", data="".join("%s:%s\n" % (rev, n) for n in names).encode())
    out, i = {}, 0
    for n in names:
        j = blobs.index(b"\n", i)
        head = blobs[i:j].split()
        if len(head) != 3:
            raise Unreadable("%s:%s cannot be read" % (rev, n))
        size = int(head[2])
        out[n] = blobs[j + 1:j + 1 + size].decode("utf-8", "replace")
        i = j + 2 + size
    return out


def file_at(tree, rev, path):
    """The text of `path` at `rev`, "" when the commit does not have it."""
    if not git(tree, "ls-tree", rev, "--", path):
        return ""
    return git(tree, "show", "%s:%s" % (rev, path)).decode("utf-8", "replace")


def twice(texts):
    """(how many copies too many, {file: copies in it of a repeated function}): top-level functions of three
    lines or more whose text, white space apart, is written more than once."""
    seen = collections.defaultdict(list)
    for name, text in texts.items():
        for m in TOP.finditer(text):
            if m[1].count("\n") >= 3:
                seen[hashlib.sha1(re.sub(r"\s+", "", m[1]).encode()).digest()].append(name)
    extra = sum(len(v) - 1 for v in seen.values() if len(v) > 1)
    where = collections.Counter(n for v in seen.values() if len(v) > 1 for n in v)
    return extra, where


def count(tree, rev):
    """({count name: (total, {file: its part})}, {figures that are only reported}) at `rev`."""
    front, comp, core = files(tree, rev, FRONT), files(tree, rev, COMPILE), files(tree, rev, CORE)
    lower = {n: t for n, t in front.items() if n.startswith(FRONT + "/lower")}
    lanes = {n: t for n, t in front.items() if n.startswith(LANES + "/")}
    pay = {n: t for n, t in core.items() if any(n == p or n.startswith(p + "/") for p in PAY)}
    ctl = {n: t for n, t in core.items() if n.startswith((CORE + "/control", CORE + "/payment"))}

    def per(texts, f):
        where = collections.Counter({n: f(n, t) for n, t in texts.items()})
        return sum(where.values()), where

    def hits(texts, pattern):
        return per(texts, lambda _, t: len(re.findall(pattern, t)))

    def lines(texts):
        return per(texts, lambda n, t: 0 if "/tests/" in n or n.endswith("/tests.rs") else t.count("\n"))

    member = file_at(tree, rev, MEMBER)
    defaults = re.search(r"const DEFAULTS: \[[^;]*; (\d+)\]", member)
    same = re.search(r"fn same_meaning\b.*?\n}\n", member, re.S)
    accepted = (int(defaults[1]) if defaults else 0) + (len(re.findall(r"=>|\|\|", same[0])) if same else 0)
    c = collections.OrderedDict()
    c["lane files"] = per(lanes, lambda *_: 1)
    c["lines in lane files"] = lines(lanes)
    c["KINDS lists"] = hits(front, r"(?:const|static) [A-Z_]*KINDS\b")
    c["exempt functions"] = hits(front, r"fn [a-z_0-9]*exempt[a-z_0-9]*")
    c["consume("] = hits(front, r"consume\(")
    c["read_rewritten("] = hits(front, r"read_rewritten\(")
    c["Value::Obj( by hand"] = hits(front, r"Value::Obj\(")
    c["thread_local!"] = hits(front, r"thread_local!")
    c["same function twice"] = twice(front)
    c["member check accept lists"] = (accepted, collections.Counter({MEMBER: accepted}))
    c["pay: part kinds named in gx-core"] = hits(core, r"\b(?:leg|spell_legs)::[A-Z_0-9]+")
    c["pay: condition codes in payment files"] = hits(pay, r"\bstatic_cond::[A-Z_0-9]+")
    c['pay: "can it be paid" functions'] = per(ctl, lambda _, t: sum(1 for m in FN.finditer(t) if PAID.search(m[1])))
    cards = re.search(r"^compiled\t(\d+)", file_at(tree, rev, CENSUS), re.M)
    info = {"reader lines": lines(front)[0], "compiler lines": lines(comp)[0],
            "functions in lower/": hits(lower, FN)[0], "cards": int(cards[1]) if cards else 0}
    return c, info


def merge_base(tree, base, ref, env):
    """The commit the change is compared with."""
    if env.get("GITHUB_EVENT_NAME") == "pull_request":
        head = git(tree, "cat-file", "-p", ref + "^{commit}").decode()
        parents = re.findall(r"(?m)^parent ([0-9a-f]+)$", head.split("\n\n")[0])
        if len(parents) == 2:  # CI's checkout: the merge of the pull request into main
            try:
                git(tree, "cat-file", "-e", parents[0] + "^{commit}")
            except Unreadable:
                git(tree, "fetch", "-q", "--depth=1", "origin", parents[0])
            return parents[0]
    return git(tree, "merge-base", base, ref).decode().strip()


def rises(before, after):
    """[(name, total before, total after, [(file, before, after)])] of the counts that rose."""
    out = []
    for name, (total, where) in after.items():
        old, was = before[name]
        if total > old:
            up = sorted(((f, was[f], n) for f, n in where.items() if n > was[f]), key=lambda x: (x[1] - x[2], x[0]))
            out.append((name, old, total, up))
    return out


def main(argv=None, env=os.environ):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--base", default="")
    ap.add_argument("--tree", default=ROOT)
    ap.add_argument("--ref", default="HEAD")
    args = ap.parse_args(argv)
    try:
        if not args.base:
            if env.get("GATE_MODE") == "pr":
                print("one-source: FAIL: a pull request run got no base commit: nothing can be compared")
                return 1
            for name, (total, _) in count(args.tree, args.ref)[0].items():
                print("  %-40s %7d" % (name, total))
            print("one-source: no base: the counts of %s, nothing to compare" % args.ref)
            return 0
        base = merge_base(args.tree, args.base, args.ref, env)
        before, after = count(args.tree, base)[0], count(args.tree, args.ref)[0]
    except Unreadable as err:
        print("one-source: FAIL: the base %s or %s cannot be read, so nothing was compared: %s"
              % (args.base or "(none)", args.ref, err))
        return 1
    print("one-source, %s -> %s" % (base[:11], args.ref))
    for name, (total, _) in after.items():
        old = before[name][0]
        print("  %-40s %7d -> %7d%s" % (name, old, total, "  ROSE" if total > old else "  fell" if total < old else ""))
    up = rises(before, after)
    for name, old, total, where in up:
        print("one-source: FAIL: `%s` rose, %d -> %d, in:" % (name, old, total))
        for path, was, now in where[:15]:
            print("    %s: %d -> %d" % (path, was, now))
        if len(where) > 15:
            print("    and %d more files" % (len(where) - 15))
    if up:
        print("one-source: fold it into the one place that already does this, or switch the card off; there is "
              "no waiver (rule 94a)")
        return 1
    print("one-source: ok: no count rose")
    return 0


if __name__ == "__main__":
    sys.exit(main())
