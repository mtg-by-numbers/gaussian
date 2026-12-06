#!/usr/bin/env python3
"""Walls of text and long open tables (docs/README.md rule 2). Report tier: never fails.

  python3 tools/spike/prose_check.py            # count per page, worst first
  python3 tools/spike/prose_check.py --all      # also every finding with its line
  python3 tools/spike/prose_check.py FILE...    # only these docs

Findings, per page:
- wall: a prose paragraph over WALL words with no table, list or diagram next to it,
  or over 1.5 * WALL words anywhere.
- run: back-to-back prose paragraphs (nothing but prose between them) over RUN words,
  outside a fold.
- table: a table over ROWS body rows that is neither inside a fold nor the page's
  main table. The main table is the one under a `<!-- main-table -->` line; in a
  rules doc with no such line, the rule map (header cell "CR") is it.
- opening: the first OPENING lines hold no diagram, table, figure or short summary
  (a first paragraph of at most three sentences).
- summary: a fold whose summary says "N rows" while its table has another count.

A fold is `<details>` and `<summary>One line: N rows</summary>` on their own lines,
a blank line, the Markdown, a blank line, `</details>` (tools/spike/site.py renders it).
check.py prints the totals; this file lists the pages.
"""
import glob, os, re, sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
WALL, RUN, ROWS, OPENING = 120, 300, 5, 40
MAIN = "<!-- main-table -->"
SKIP = ("docs/reports/", "docs/history/")  # dated records keep their form


def blocks(text):
    """(kind, first line, lines) for each block; kind is fence, mermaid, table, list,
    heading, figure, html, fold-open, fold-close or para. Fold markers are their own blocks."""
    out, lines, i = [], text.split("\n"), 0
    while i < len(lines):
        line = lines[i]
        s = line.strip()
        if not s:
            i += 1
            continue
        if s.startswith("```"):
            j = i + 1
            while j < len(lines) and not lines[j].strip().startswith("```"):
                j += 1
            out.append(("mermaid" if s.startswith("```mermaid") else "fence", i + 1, lines[i:j + 1]))
            i = j + 1
            continue
        if re.match(r"<details\b", s):
            out.append(("fold-open", i + 1, [line]))
            i += 1
            continue
        if s.startswith("<summary>"):
            out.append(("summary", i + 1, [line]))
            i += 1
            continue
        if s == "</details>":
            out.append(("fold-close", i + 1, [line]))
            i += 1
            continue
        j = i
        while j < len(lines) and lines[j].strip() and not lines[j].strip().startswith(("```", "<details", "</details>")):
            j += 1
            if j < len(lines) and lines[j].startswith("#") and not s.startswith("|"):
                break  # a heading right under a paragraph starts its own block
        chunk = lines[i:j]
        if s.startswith("|"):
            kind = "table"
        elif s.startswith("#"):
            kind = "heading"
            chunk = [line]
            j = i + 1
        elif re.match(r"([-*+]|\d+\.)\s", s):
            kind = "list"
        elif s.startswith("![") or s.startswith("<svg") or s.startswith("<figure"):
            kind = "figure"
        elif s.startswith("<"):
            kind = "html"
        elif s.startswith(">"):
            kind = "quote"
        else:
            kind = "para"
        out.append((kind, i + 1, chunk))
        i = j
    return out


def words(lines):
    text = " ".join(lines)
    text = re.sub(r"\]\([^)]*\)", "]", text)  # a link's target is not prose
    return len(re.findall(r"[A-Za-z0-9][\w'’.\-/]*", text))


def sentences(lines):
    text = re.sub(r"`[^`]*`", "x", " ".join(lines))
    text = re.sub(r"\]\([^)]*\)", "]", text)
    text = re.sub(r"\b(e\.g|i\.e|vs|cf|etc)\.", "x", text)
    return len(re.findall(r"[.!?](?:\s|$)", text)) or 1


def body_rows(lines):
    return max(0, len([l for l in lines if l.strip().startswith("|")]) - 2)


def findings(rel, text):
    """(line, kind, message) for one doc."""
    bs = blocks(text)
    out, depth, fold_rows, summary = [], 0, [], None
    has_marker = MAIN in text
    structure = {"table", "list", "mermaid", "figure", "fence", "fold-open", "fold-close", "summary"}
    for k, (kind, line, chunk) in enumerate(bs):
        if kind == "fold-open":
            depth += 1
            fold_rows, summary = [], None
        elif kind == "summary":
            summary = (line, chunk[0])
        elif kind == "fold-close":
            depth = max(0, depth - 1)
            m = summary and re.search(r"\b(\d+) rows\b", summary[1])
            if m and len(fold_rows) == 1 and int(m.group(1)) != fold_rows[0]:
                out.append((summary[0], "summary", f"fold says {m.group(1)} rows, its table has {fold_rows[0]}"))
        elif kind == "table":
            n = body_rows(chunk)
            if depth:
                fold_rows.append(n)
                continue
            prev = bs[k - 1] if k else None
            main = prev and prev[0] == "html" and prev[2][-1].strip() == MAIN
            if not main and not has_marker and rel.startswith("docs/rules/"):
                head = [c.strip() for c in chunk[0].strip().strip("|").split("|")]
                main = head and head[0] == "CR"
            if n > ROWS and not main:
                out.append((line, "table", f"table of {n} rows outside a fold"))
        elif kind == "para":
            w = words(chunk)
            near = {bs[j][0] for j in (k - 1, k + 1) if 0 <= j < len(bs)}
            if w > 1.5 * WALL or (w > WALL and not near & structure):
                out.append((line, "wall", f"paragraph of {w} words"))
            if not depth and (k == 0 or bs[k - 1][0] != "para"):
                j, run = k, 0
                while j < len(bs) and bs[j][0] == "para":
                    run += words(bs[j][2])
                    j += 1
                if j - k > 1 and run > RUN:
                    out.append((line, "run", f"{j - k} prose paragraphs in a row, {run} words"))
    lines = text.split("\n")
    head = "\n".join(lines[:OPENING])
    first = [b for b in blocks(head) if b[0] not in ("heading", "html")]
    ok = any(b[0] in ("mermaid", "table", "figure") for b in first)
    if not ok and first and first[0][0] == "para" and sentences(first[0][2]) <= 3:
        ok = True
    if not ok:
        out.append((1, "opening", f"first {OPENING} lines: no diagram, table or short summary"))
    return out


def docs(args):
    if args:
        return [os.path.relpath(os.path.abspath(a), ROOT) for a in args]
    paths = sorted(glob.glob(os.path.join(ROOT, "docs/**/*.md"), recursive=True))
    return [r for r in (os.path.relpath(p, ROOT) for p in paths) if not r.startswith(SKIP)]


def report(root=ROOT, rels=None):
    """{rel: [(line, kind, message)]} for every doc with a finding."""
    out = {}
    for rel in rels or docs([]):
        f = findings(rel, open(os.path.join(root, rel), encoding="utf-8").read())
        if f:
            out[rel] = f
    return out


def ranked(rep):
    return sorted(rep.items(), key=lambda kv: (-len(kv[1]), kv[0]))


def kinds(fs):
    c = {}
    for _, k, _ in fs:
        c[k] = c.get(k, 0) + 1
    return ", ".join(f"{n} {k}" for k, n in sorted(c.items()))


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    rep = report(ROOT, docs(args))
    total = sum(len(v) for v in rep.values())
    print(f"prose: {total} findings on {len(rep)} pages (report only, rule 2)")
    for rel, fs in ranked(rep):
        print(f"  {len(fs):3d}  {rel}  ({kinds(fs)})")
        if "--all" in sys.argv:
            for line, kind, msg in fs:
                print(f"         {rel}:{line}: {kind}: {msg}")


if __name__ == "__main__":
    main()
