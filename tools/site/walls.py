#!/usr/bin/env python3
"""Open tables over five rows: the owner's rule (docs/README.md rule 2 and "Folds").

  python3 tools/site/walls.py              # list every open table over prose_check.ROWS rows, worst page first
  python3 tools/site/walls.py --check      # fail on an open table not in the baseline (check.py step 9, in the gate)
  python3 tools/site/walls.py --fold FILE  # wrap each open table in FILE in a closed "Full numbers:" fold

A table is open when it is outside a `<details>` fold and is not the page's one main table
(`<!-- main-table -->`, or a rules doc's rule map); tools/spike/prose_check.py finds them (its
`table` finding), so the report and this gate never disagree. The baseline
(tools/site/walls-baseline.txt, one `page | heading | n` per line) lists the open tables that
were there when the gate began; it only shrinks: delete a line when you fold its table.
Generated pages are fixed in their generator; docs/reports/ keeps its dated form (prose_check.SKIP).
"""
import os, re, sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, os.path.join(ROOT, "tools", "spike"))
import prose_check  # noqa: E402

BASELINE = os.path.join(HERE, "walls-baseline.txt")


def heading_above(lines, line):
    for i in range(line - 2, -1, -1):
        m = re.match(r"#+\s+(.*)", lines[i])
        if m:
            return m.group(1).strip()
    return "top"


def open_tables(rel, text):
    """[(line, rows, key)] for each open table over ROWS rows in one doc; key is `page | heading | n`."""
    lines, seen, out = text.split("\n"), {}, []
    for line, kind, msg in prose_check.findings(rel, text):
        if kind != "table":
            continue
        head = heading_above(lines, line)
        seen[head] = seen.get(head, 0) + 1
        rows = int(re.search(r"\d+", msg).group(0))
        out.append((line, rows, f"{rel} | {head} | {seen[head]}"))
    return out


def scan():
    out = {}
    for rel in prose_check.docs([]):
        with open(os.path.join(ROOT, rel), encoding="utf-8") as f:
            t = open_tables(rel, f.read())
        if t:
            out[rel] = t
    return out


def baseline():
    if not os.path.exists(BASELINE):
        return set()
    with open(BASELINE, encoding="utf-8") as f:
        return {l.strip() for l in f if l.strip() and not l.startswith("#")}


def fold(path):
    """Wrap every open, unindented table in path in a closed fold; returns how many."""
    rel = os.path.relpath(os.path.abspath(path), ROOT)
    with open(path, encoding="utf-8") as f:
        text = f.read()
    lines = text.split("\n")
    n = 0
    for line, rows, _ in sorted(open_tables(rel, text), reverse=True):
        i = line - 1
        if lines[i] != lines[i].lstrip():
            continue  # a table inside a list item: fold it by hand
        j = i
        while j < len(lines) and lines[j].strip().startswith("|"):
            j += 1
        head = heading_above(lines, line)
        what = re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", head).replace("`", "")
        what = what[0].lower() + what[1:] if what[:1].isupper() and not what[1:2].isupper() else what
        lines[j:j] = ["", "</details>"]
        lines[i:i] = ["<details>", f"<summary>Full numbers: {what}, {rows} rows</summary>", ""]
        n += 1
    with open(path, "w", encoding="utf-8") as f:
        f.write("\n".join(lines))
    return n


def main():
    args = sys.argv[1:]
    if args[:1] == ["--fold"]:
        for p in args[1:]:
            print(f"walls: folded {fold(p)} tables in {p}")
        return 0
    found = scan()
    if "--check" in args:
        keys = {k for ts in found.values() for _, _, k in ts}
        base = baseline()
        new = sorted(keys - base)
        for k in sorted(base - keys):
            print(f"walls: stale baseline line (delete it from tools/site/walls-baseline.txt): {k}")
        for k in new:
            print(f"walls: open table over {prose_check.ROWS} rows; put it in a closed `Full numbers:` fold "
                  f"(docs/README.md \"Folds\"): {k}")
        print(f"walls: {len(keys)} open tables over {prose_check.ROWS} rows, {len(new)} not in the baseline")
        return 1 if new else 0
    for rel, ts in sorted(found.items(), key=lambda kv: (-len(kv[1]), kv[0])):
        print(f"  {len(ts):3d}  {rel}")
        for line, rows, k in ts:
            print(f"         {rel}:{line}: {rows} rows ({k.split(' | ', 1)[1]})")
    print(f"walls: {sum(len(t) for t in found.values())} open tables over {prose_check.ROWS} rows on {len(found)} pages")
    return 0


if __name__ == "__main__":
    sys.exit(main())
