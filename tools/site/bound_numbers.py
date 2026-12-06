#!/usr/bin/env python3
"""A number in prose that moves with the build is bound to a named source, never typed.

A page marks the number with a pair of comments around the text it shows:

    <!--num ledger.ids-->3,329<!--/num-->  rule ids        (default format: thousands commas)
    <!--num census.cards:,-->31,593<!--/num-->             (`:` then a Python format spec)

The key is one of tools/site/roadmap_sources.py's analytics names (ledger.<state>, census.<count>,
bench.<bench>_<seats>) or `row.commit` (the newest row's commit, 12 characters) and `row.date`
(its day, YYYY-MM-DD). The values are the newest row of docs/hld/spec/analytics.json, so a page quoting the
ledger or the census says what the analytics page says. The committed text is what the marker last held:

  python3 tools/site/bound_numbers.py            # list the markers and what each holds now
  python3 tools/site/bound_numbers.py --check    # fail on an unknown key, an unclosed marker or text that differs
  python3 tools/site/bound_numbers.py --write    # rewrite every marker's text from the newest row

`tools/analytics/analytics.py snapshot` runs --write after it writes the row (the pins workflow's pull
request carries the pages, listed in tools/ci/pins.py), and `analytics.py --check` runs --check, so a page
cannot drift from the row it names. A count of the M1 lists or of GitHub issues is not bound here: those
exist only when the site builds (roadmap_sources.py), and a page that needs one says "measured when the
site builds".
"""
import glob
import json
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
sys.path.insert(0, os.path.join(ROOT, "tools", "bench"))
import manifest  # noqa: E402
import roadmap_sources as sources  # noqa: E402

ANALYTICS = os.path.join(ROOT, "docs", "hld", "spec", "analytics.json")
MARK = re.compile(r"<!--num ([A-Za-z][A-Za-z0-9_.-]*?)(?::([^>]*?))?-->(.*?)<!--/num-->", re.S)
OPEN = re.compile(r"<!--num ")
SKIP = ("docs/history/",)


def values(path=ANALYTICS):
    """{key: value} of the newest analytics row, with row.commit and row.date."""
    if not os.path.exists(path):
        return {}
    doc = manifest.load(path, lambda ctx: (ctx["field"], "-", "-", "python3 -I tools/analytics/analytics.py snapshot"))
    out, _ = sources.analytics_values(doc)
    last = doc["rows"][-1] if doc.get("rows") else {}
    if last.get("commit"):
        out["row.commit"] = last["commit"][:12]
    if last.get("date"):
        out["row.date"] = last["date"][:10]
    return out


def shown(vals, key, fmt):
    """The text of a key, or None when the key is not a source."""
    if key not in vals:
        return None
    v = vals[key]
    spec = "," if fmt is None else fmt
    return v if isinstance(v, str) else format(v, spec)


def pages(root=ROOT):
    """Repo-relative paths of the markdown files that carry a marker."""
    out = []
    for path in sorted(glob.glob(os.path.join(root, "docs", "**", "*.md"), recursive=True) + [os.path.join(root, "README.md")]):
        rel = os.path.relpath(path, root).replace(os.sep, "/")
        if rel.startswith(SKIP) or not os.path.exists(path):
            continue
        with open(path, encoding="utf-8") as f:
            if OPEN.search(f.read()):
                out.append(rel)
    return out


def fill(text, vals):
    """(new text, [problem]) with every marker's text set from `vals`."""
    problems = []

    def one(m):
        text_now = shown(vals, m.group(1), m.group(2))
        if text_now is None:
            problems.append(f"unknown source {m.group(1)!r}")
            return m.group(0)
        return f"<!--num {m.group(1)}{'' if m.group(2) is None else ':' + m.group(2)}-->{text_now}<!--/num-->"
    out = MARK.sub(one, text)
    if len(OPEN.findall(out)) != len(MARK.findall(out)):
        problems.append("a <!--num ...--> marker is not closed by <!--/num-->")
    return out, problems


def read(path):
    with open(path, encoding="utf-8") as f:
        return f.read()


def problems(root=ROOT, vals=None):
    """Failure lines: one per marker whose text differs from its source, or is malformed."""
    vals = values() if vals is None else vals
    out = []
    for rel in pages(root):
        text = read(os.path.join(root, rel))
        new, bad = fill(text, vals)
        out += [f"bound_numbers: {rel}: {b}" for b in bad]
        if not bad and new != text:
            old = [m.group(3) for m in MARK.finditer(text)]
            now = [m.group(3) for m in MARK.finditer(new)]
            diff = [f"{a} -> {b}" for a, b in zip(old, now) if a != b]
            out.append(f"bound_numbers: {rel} drifts from analytics.json ({'; '.join(diff)}); run tools/site/bound_numbers.py --write")
    return out


def write(root=ROOT, vals=None):
    """Rewrite every marker's text; the paths changed."""
    vals = values() if vals is None else vals
    changed = []
    for rel in pages(root):
        path = os.path.join(root, rel)
        text = read(path)
        new, bad = fill(text, vals)
        if bad:
            raise SystemExit(f"bound_numbers: {rel}: {'; '.join(bad)}")
        if new != text:
            with open(path, "w", encoding="utf-8") as f:
                f.write(new)
            changed.append(rel)
    return changed


def main(argv):
    if argv == ["--check"]:
        bad = problems()
        for b in bad:
            print(b)
        print(f"bound_numbers: {'FAIL' if bad else 'ok'} ({len(pages())} pages)")
        return 1 if bad else 0
    if argv == ["--write"]:
        for rel in write():
            print(f"bound_numbers: wrote {rel}")
        return 0
    vals = values()
    for rel in pages():
        for m in MARK.finditer(read(os.path.join(ROOT, rel))):
            print(f"{rel}: {m.group(1)} = {shown(vals, m.group(1), m.group(2))} (page has {m.group(3)!r})")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
