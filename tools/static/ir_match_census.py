#!/usr/bin/env python3
"""Per-enum match-site census for the IR enums (#2740, slice 1). Report tier: never fails.

For each of Effect, Cond, Keyword and Prop, list every function in `crates/*/src/**/*.rs`
that has a `match` with an arm naming `<Enum>::<Variant>`. A function is `wildcard` when one
of those matches has a catch-all arm (`_ =>` or a bare binding, without a guard), else
`exhaustive`. A line scanner with brace matching, no parser: comments and string literals are
blanked first, `if let` and `matches!` are not match sites.

    python3 tools/static/ir_match_census.py             # counts per enum
    python3 tools/static/ir_match_census.py --per-fn    # and every function
    python3 tools/static/ir_match_census.py --json      # machine form
    python3 tools/static/ir_match_census.py --write     # docs/hld/spec/ir-match-census.json

The tracked JSON is the "before" number for the descriptor-table slices; no check holds it
fresh.
"""
import argparse
import json
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
ENUMS = ("Effect", "Cond", "Keyword", "Prop")
OUT = "docs/hld/spec/ir-match-census.json"

_CHAR = re.compile(r"'(?:\\[^']*|[^\\'])'")
_RAW = re.compile(r'r(#*)"')
_FN = re.compile(r"\bfn\s+(\w+)")
_MATCH = re.compile(r"\bmatch\b")
_BIND = re.compile(r"^(?:(?:ref\s+|mut\s+)*[a-z_]\w*\s*@\s*)?(?:_|(?:ref\s+|mut\s+)*[a-z_]\w*)$")


def blank(src):
    """Replace comments, strings and char literals with spaces; keep newlines and offsets."""
    out = list(src)
    i, n = 0, len(src)

    def wipe(a, b):
        for k in range(a, b):
            if out[k] != "\n":
                out[k] = " "

    while i < n:
        c = src[i]
        if src.startswith("//", i):
            j = src.find("\n", i)
            j = n if j < 0 else j
            wipe(i, j)
            i = j
        elif src.startswith("/*", i):
            depth, j = 1, i + 2
            while j < n and depth:
                if src.startswith("/*", j):
                    depth, j = depth + 1, j + 2
                elif src.startswith("*/", j):
                    depth, j = depth - 1, j + 2
                else:
                    j += 1
            wipe(i, j)
            i = j
        elif c == "r" and (i == 0 or not (src[i - 1].isalnum() or src[i - 1] == "_")) and _RAW.match(src, i):
            m = _RAW.match(src, i)
            end = src.find('"' + m.group(1), m.end())
            j = n if end < 0 else end + 1 + len(m.group(1))
            wipe(i, j)
            i = j
        elif c == '"':
            j = i + 1
            while j < n and src[j] != '"':
                j += 2 if src[j] == "\\" else 1
            wipe(i, j + 1)
            i = j + 1
        elif c == "'" and _CHAR.match(src, i):
            j = _CHAR.match(src, i).end()
            wipe(i, j)
            i = j
        else:
            i += 1
    return "".join(out)


def close_of(s, i):
    """Index of the bracket closing the one at s[i]."""
    depth = 0
    for j in range(i, len(s)):
        if s[j] in "{([":
            depth += 1
        elif s[j] in "})]":
            depth -= 1
            if depth == 0:
                return j
    return len(s) - 1


def fn_spans(s):
    """(name, start, end) for each `fn` with a body."""
    spans = []
    for m in _FN.finditer(s):
        j, depth = m.end(), 0
        while j < len(s):
            if s[j] in "([":
                depth += 1
            elif s[j] in ")]":
                depth -= 1
            elif depth == 0 and s[j] == ";":
                break
            elif depth == 0 and s[j] == "{":
                spans.append((m.group(1), m.start(), close_of(s, j)))
                break
            j += 1
    return spans


def arms(s, lo, hi):
    """Arm patterns of the match body s[lo:hi] (between its braces)."""
    pats, i = [], lo
    while i < hi:
        j, depth = i, 0
        while j < hi and not (depth == 0 and s.startswith("=>", j)):
            if s[j] in "{([":
                depth += 1
            elif s[j] in "})]":
                depth -= 1
            j += 1
        if j >= hi:
            break
        pats.append(s[i:j].strip())
        j += 2
        while j < hi and s[j].isspace():
            j += 1
        if j < hi and s[j] == "{":
            j = close_of(s, j) + 1
            while j < hi and s[j].isspace():
                j += 1
            if j < hi and s[j] == ",":
                j += 1
        else:
            depth = 0
            while j < hi and not (depth == 0 and s[j] == ","):
                if s[j] in "{([":
                    depth += 1
                elif s[j] in "})]":
                    depth -= 1
                j += 1
            j += 1
        i = j
    return pats


def catch_all(pat):
    pat = pat.lstrip("|").strip()
    if re.search(r"\bif\b", pat):
        return False
    return any(_BIND.match(p.strip()) for p in pat.split("|") if p.strip()) and "::" not in pat


def scan(src, enums=ENUMS):
    """{enum: {fn name: 'exhaustive' | 'wildcard'}} for one file's source."""
    s = blank(src)
    spans = fn_spans(s)
    found = {e: {} for e in enums}
    names = {e: re.compile(r"(?<![\w:])%s::\w+" % e) for e in enums}
    for m in _MATCH.finditer(s):
        j, depth = m.end(), 0
        while j < len(s) and not (depth == 0 and s[j] == "{"):
            depth += s[j] in "(["
            depth -= s[j] in ")]"
            if depth == 0 and s[j] == ";":
                break
            j += 1
        if j >= len(s) or s[j] != "{":
            continue
        pats = arms(s, j + 1, close_of(s, j))
        owner = [sp for sp in spans if sp[1] <= m.start() <= sp[2]]
        name = max(owner, key=lambda sp: sp[1])[0] if owner else "<top>"
        wild = any(catch_all(p) for p in pats)
        for e in enums:
            if any(names[e].search(p) for p in pats):
                kind = "wildcard" if wild else "exhaustive"
                prev = found[e].get(name)
                found[e][name] = "wildcard" if "wildcard" in (prev, kind) else kind
    return found


def census(root, enums=ENUMS):
    """{enum: [(file, fn, kind)]} over crates/*/src."""
    res = {e: [] for e in enums}
    crates = os.path.join(root, "crates")
    for crate in sorted(os.listdir(crates)):
        base = os.path.join(crates, crate, "src")
        for dp, dn, fns in os.walk(base):
            dn.sort()
            for f in sorted(fns):
                if not f.endswith(".rs"):
                    continue
                path = os.path.join(dp, f)
                with open(path, encoding="utf-8") as fh:
                    got = scan(fh.read(), enums)
                rel = os.path.relpath(path, root)
                for e in enums:
                    for name, kind in sorted(got[e].items()):
                        res[e].append((rel, name, kind))
    return res


def summary(res):
    out = {}
    for e, rows in res.items():
        out[e] = {
            "files": len({r[0] for r in rows}),
            "functions": len(rows),
            "wildcard_functions": sum(r[2] == "wildcard" for r in rows),
            "exhaustive_functions": sum(r[2] == "exhaustive" for r in rows),
        }
    return out


def head(root):
    try:
        return subprocess.check_output(["git", "-C", root, "rev-parse", "HEAD"], text=True).strip()
    except (OSError, subprocess.CalledProcessError):
        return "unknown"


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--root", default=ROOT)
    ap.add_argument("--json", action="store_true")
    ap.add_argument("--per-fn", action="store_true")
    ap.add_argument("--write", action="store_true", help="write " + OUT)
    a = ap.parse_args(argv)
    res = census(a.root)
    summ = summary(res)
    doc = {"commit": head(a.root), "enums": summ}
    if a.write:
        with open(os.path.join(a.root, OUT), "w", encoding="utf-8") as fh:
            json.dump(doc, fh, indent=2)
            fh.write("\n")
        print("wrote " + OUT)
    elif a.json:
        print(json.dumps(doc, indent=2))
    else:
        for e, v in summ.items():
            print("%s:: %d files, %d functions, %d wildcard" % (e, v["files"], v["functions"], v["wildcard_functions"]))
            if a.per_fn:
                for f, name, kind in res[e]:
                    print("  %-9s %s::%s" % (kind, f, name))
    return 0


if __name__ == "__main__":
    sys.exit(main())
