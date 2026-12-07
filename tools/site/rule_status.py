#!/usr/bin/env python3
"""Status counts of a rules page, read from its rule map: no verdict count on a rules page is typed.

A rules doc's rule map (the table whose header starts with `CR`) gives each id a status, the first word of
its last-but-one cell ("Reference status": follows, partial, not-impl, n/a, unknown, deviates). This module
counts ids by status (a row of a range, "115.7a-115.7f", counts every id in it; a group-title row, status
`none`, counts apart) and checks the counts the page states against them:

  * the gorge row of "How the reference engines do it": its verdict cell leads with
    "follows A of B, partial P, ...", and every status it names must equal the map's count;
  * the alt text of a figure whose subject is "gorge ... statuses": the same named counts, and the
    "(N ids)" or "(of N ids)" total, which counts every id of the map, group titles included;
  * the title of that figure's SVG repeats the total.

  python3 tools/site/rule_status.py            # print each page's counts
  python3 tools/site/rule_status.py --check    # fail on a stated count that is not the map's (check.py step 11)

A page whose wording is not the lead form, or whose gorge row counts a different thing than the map
(a row of "no row for 4"), is listed in tools/site/rule-status-allow.txt, one `page<TAB>why` per line; the
list only shrinks: a page that passes is a failure while listed. The offline figures are drawn from these
counts by hand today; a figure that shows a moving count is regenerated from `status_counts`, not typed.
"""
import collections
import glob
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, os.path.join(ROOT, "tools", "spike"))
import check as spike_check  # noqa: E402  (ids_in: the one reader of a CR id cell)

ALLOW = os.path.join(HERE, "rule-status-allow.txt")
STATUSES = ("follows", "partial", "not-impl", "n/a", "unknown", "deviates")
NAMED = "|".join(re.escape(s) for s in STATUSES)
ROW = re.compile(r"^\|\s*`?\d{3}")


def status_of(cell):
    """The status word a Reference status cell leads with, or `none`/`other`."""
    word = cell.replace("`", "").strip()
    for s in STATUSES + ("none",):
        if re.match(re.escape(s) + r"\b", word) or word == s:
            return s
    return "other"


def status_counts(text):
    """Counter of ids by status over the rule map rows of a rules page's text; `total` is every id."""
    out = collections.Counter()
    for line in text.split("\n"):
        if not ROW.match(line):
            continue
        cells = [c.strip() for c in re.split(r"(?<!\\)\|", line.strip().strip("|"))]
        if len(cells) < 5:
            continue
        ids = [i for i in spike_check.ids_in(cells[0]) if isinstance(i, str)]
        out[status_of(cells[4])] += len(ids)
        out["total"] += len(ids)
    return out


def named_counts(text):
    """{status: n} for the `status N` pairs of a lead phrase such as "follows 15 of 26, partial 10, unknown 1"."""
    out = {}
    m = re.match(rf"\s*(follows)\s+(\d+)\s+of\s+\d+", text)
    if m:
        out["follows"] = int(m.group(2))
        text = text[m.end():]
    for m in re.finditer(rf",\s*({NAMED})\s+(\d+)\b", text):
        out[m.group(1)] = int(m.group(2))
    return out


def stated(text):
    """[(where, {status: n}, total or None)] the page states: its gorge row and its gorge status figures."""
    out = []
    for line in text.split("\n"):
        m = re.match(r"\|\s*gorge\s*\|.*\|\s*(follows [^|]*?)\s*\|[^|]*\|\s*$", line)
        if m:
            out.append(("gorge row", named_counts(m.group(1)), None))
    for m in re.finditer(r"^!\[([^\]]*)\]\(([^)]*)\)", text, re.M):
        alt = m.group(1)
        lead = re.search(r"gorge[^:]*statuses[^:]*:\s*(.*)$", alt) if "gorge" in alt else None
        if not lead:
            continue
        total = re.search(r"\((?:of )?(\d+) ids\)|\bof (\d+) ids\b", alt)
        n = next((int(g) for g in total.groups() if g), None) if total else None
        counts = {k: v for k, v in named_counts("," + lead.group(1)).items()}
        out.append((f"figure {m.group(2)}", counts, n))
    return out


def svg_total(page_dir, text):
    """[(src, N)] the `(N ids)` a gorge status figure's SVG title states."""
    out = []
    for m in re.finditer(r"^!\[[^\]]*gorge[^\]]*statuses[^\]]*\]\(([^)]*\.svg)\)", text, re.M):
        path = os.path.join(page_dir, m.group(1))
        if os.path.exists(path):
            t = re.search(r"<title[^>]*>([^<]*)", read(path))
            n = re.search(r"\((?:of )?(\d+) ids\)", t.group(1)) if t else None
            if n:
                out.append((m.group(1), int(n.group(1))))
    return out


def read(path):
    with open(path, encoding="utf-8") as f:
        return f.read()


def allowed():
    out = {}
    if os.path.exists(ALLOW):
        for line in read(ALLOW).splitlines():
            if line.strip() and not line.startswith("#"):
                page, _, why = line.partition("\t")
                out[page] = why
    return out


def problems(path, text):
    """What the page states that its rule map does not hold, as messages."""
    counts = status_counts(text)
    msgs = []
    for where, named, total in stated(text):
        for status, n in sorted(named.items()):
            if counts[status] != n:
                msgs.append(f"{where}: says {status} {n}, the rule map has {counts[status]}")
        if total is not None and counts["total"] != total:
            msgs.append(f"{where}: says {total} ids, the rule map has {counts['total']}")
    for src, n in svg_total(os.path.dirname(path), text):
        if counts["total"] != n:
            msgs.append(f"{src}: title says {n} ids, the rule map has {counts['total']}")
    return msgs


def check(root=ROOT):
    """Failure lines for every rules page whose stated counts differ from its map (and every stale allow line)."""
    fails, allow, seen = [], allowed(), set()
    for path in sorted(glob.glob(os.path.join(root, "docs", "rules", "*.md"))):
        rel = os.path.relpath(path, root).replace(os.sep, "/")
        msgs = problems(path, read(path))
        if rel in allow:
            seen.add(rel)
            if not msgs:
                fails.append(f"rule_status: {rel} passes; delete its line in tools/site/rule-status-allow.txt")
        else:
            fails += [f"rule_status: {rel}: {m}" for m in msgs]
    fails += [f"rule_status: {p} is listed in rule-status-allow.txt and is not a rules page" for p in sorted(set(allow) - seen) if not os.path.exists(os.path.join(root, p))]
    return fails


def main(argv):
    if argv == ["--check"]:
        fails = check()
        for f in fails:
            print(f)
        print(f"rule_status: {'FAIL' if fails else 'ok'}")
        return 1 if fails else 0
    for path in sorted(glob.glob(os.path.join(ROOT, "docs", "rules", "*.md"))):
        c = status_counts(read(path))
        print(os.path.basename(path).ljust(48), c["total"], ", ".join(f"{k} {c[k]}" for k in STATUSES + ("none", "other") if c[k]))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
