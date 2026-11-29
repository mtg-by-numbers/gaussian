#!/usr/bin/env python3
"""Check that briefs running at the same time own disjoint files (the lanes rule).

  python3 tools/orch/collide.py BRIEF.md BRIEF.md ...
  python3 tools/orch/collide.py --section "Files you own" --shared "Shared" BRIEF.md ...

Each brief lists the files it owns under a `## Files you own` heading and the files it may touch
with one-line hunks only under a `## Shared` heading (both names configurable). A path is a
backquoted token or a bare token containing `/` or a file extension; `dir/{a.rs, b.rs}` expands;
a path ending in `/` (or naming no file extension) is a directory and owns everything under it.

Prints one line per collision: `OWNED a.md b.md path` when two briefs own overlapping paths (one
must wait or the lanes must be redrawn), `SHARED a.md b.md path` when one owns what another lists
as shared (allowed only if the shared edit is one appended line). Exit status: 1 on any OWNED line,
else 0; 2 on usage errors.
"""
import argparse
import os
import re
import sys

TOKEN = re.compile(r"`([^`]+)`|([A-Za-z0-9_.\-]+(?:/[A-Za-z0-9_.\-{}, ]*)+|[A-Za-z0-9_\-]+\.[a-z]{1,5}\b)")


def expand(path):
    """dir/{a, b} -> [dir/a, dir/b]; one level of braces."""
    m = re.match(r"(.*)\{([^}]*)\}(.*)", path)
    if not m:
        return [path]
    return [f"{m.group(1)}{p.strip()}{m.group(3)}" for p in m.group(2).split(",") if p.strip()]


def paths_in(text):
    out = []
    for m in TOKEN.finditer(text):
        tok = (m.group(1) or m.group(2)).strip().rstrip(".,;:)")
        tok = tok.split()[0] if " " in tok and "{" not in tok else tok
        if "/" not in tok and not re.search(r"\.[a-z]{1,5}$", tok):
            continue
        out += [p.strip() for p in expand(tok) if p.strip()]
    return out


def section(text, name):
    """The paths listed under every `## <name>` heading, up to the next `## ` heading.

    A section that backquotes any path is read for backquoted paths only, so prose around them
    ("no docs/hld file") names nothing."""
    body, keep = [], False
    for line in text.split("\n"):
        if line.startswith("## "):
            keep = line[3:].strip().lower().startswith(name.lower())
            continue
        if keep:
            body.append(line)
    joined = "\n".join(body)
    if "`" in joined:
        joined = "\n".join(re.findall(r"`[^`]+`", joined))
    return paths_in(joined)


def is_dir(p):
    return p.endswith("/") or not re.search(r"\.[A-Za-z0-9]{1,6}$", os.path.basename(p))


def overlap(a, b):
    if a == b:
        return True
    for d, f in ((a, b), (b, a)):
        if is_dir(d) and f.startswith(d.rstrip("/") + "/"):
            return True
    return False


def collisions(briefs, own="Files you own", shared="Shared"):
    """[(kind, brief_a, brief_b, path)] for {name: text} briefs."""
    owned = {n: section(t, own) for n, t in briefs.items()}
    share = {n: section(t, shared) for n, t in briefs.items()}
    names, out = sorted(briefs), []
    for i, a in enumerate(names):
        for b in names[i + 1:]:
            for pa in owned[a]:
                for pb in owned[b]:
                    if overlap(pa, pb):
                        out.append(("OWNED", a, b, pa if len(pa) >= len(pb) else pb))
            for x, y in ((a, b), (b, a)):
                for po in owned[x]:
                    for ps in share[y]:
                        if overlap(po, ps):
                            out.append(("SHARED", x, y, ps))
    return sorted(set(out))


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0], epilog=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("briefs", nargs="+")
    ap.add_argument("--section", default="Files you own")
    ap.add_argument("--shared", default="Shared")
    args = ap.parse_args(argv)
    texts = {}
    for p in args.briefs:
        with open(p) as f:
            texts[os.path.basename(p)] = f.read()
    rows = collisions(texts, args.section, args.shared)
    for kind, a, b, path in rows:
        print(f"{kind} {a} {b} {path}")
    if not rows:
        print(f"collide: {len(texts)} briefs, no collisions")
    return 1 if any(r[0] == "OWNED" for r in rows) else 0


if __name__ == "__main__":
    sys.exit(main())
