#!/usr/bin/env python3
"""A number in prose that moves with the build is bound to a named source, never typed.

A page marks the number with a pair of comments around the text it shows:

    <!--num ledger.ids-->3,329<!--/num-->  rule ids        (default format: thousands commas)
    <!--num census.cards:,-->31,593<!--/num-->             (`:` then a Python format spec)

The key is one of tools/site/roadmap_sources.py's analytics names (ledger.<state>, census.<count>,
bench.<bench>_<seats>) or `row.commit` (the newest row's commit, 12 characters) and `row.date`
(its day, YYYY-MM-DD). The values are the newest row of docs/hld/spec/evidence.json (the daily row) for the keys it holds
(ledger.ids, ledger.follows, ledger.not-impl, census.cards, census.compiled, row.*), else the newest row of
docs/hld/spec/analytics.json. `--check` also fails when the evidence row is over 3 days older than HEAD in the full gate
(GATE_MODE=full, main's scheduled run); on a pull request or a local run it prints a warning on stderr. The committed text is what the marker last held:

  python3 tools/site/bound_numbers.py            # list the markers and what each holds now
  python3 tools/site/bound_numbers.py --check    # fail on an unknown key, an unclosed marker or text that differs
  python3 tools/site/bound_numbers.py --write    # rewrite every marker's text from the newest row

`tools/analytics/analytics.py snapshot` runs --write after it writes the row (the pins workflow's pull
request carries the pages, listed in tools/ci/pins.py), and `analytics.py --check` runs --check, so a page
cannot drift from the row it names. A count of the M1 lists or of GitHub issues is not bound here: those
exist only when the site builds (roadmap_sources.py), and a page that needs one says "measured when the
site builds".
"""
import datetime
import glob
import json
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
sys.path.insert(0, os.path.join(ROOT, "tools", "bench"))
import manifest  # noqa: E402
import roadmap_sources as sources  # noqa: E402

ANALYTICS = os.path.join(ROOT, "docs", "hld", "spec", "analytics.json")
EVIDENCE = os.path.join(ROOT, "docs", "hld", "spec", "evidence.json")
# A bound number is read from the newest evidence row (a daily row, tools/analytics/evidence.py); the check fails
# when that row is older than this many days at the checked commit, so a stalled pins job turns the gate red
# instead of leaving a stale figure that still "matches" its source.
MAX_AGE_DAYS = 3
# evidence-row ledger field -> the marker key analytics.json spells it as
EVIDENCE_LEDGER = {"ids": "ids", "proven": "follows", "not_impl": "not-impl", "partial": "partial", "deferred": "deferred"}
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
    # the daily evidence row is newer than the analytics snapshot (frozen at 12-01): its counts win
    ev = evidence_row()
    for k, name in EVIDENCE_LEDGER.items():
        if isinstance((ev.get("ledger") or {}).get(k), int):
            out["ledger." + name] = ev["ledger"][k]
    for k in ("cards", "compiled"):
        if isinstance((ev.get("census") or {}).get(k), int):
            out["census." + k] = ev["census"][k]
    if ev.get("commit"):
        out["row.commit"] = ev["commit"][:12]
    if ev.get("date"):
        out["row.date"] = ev["date"][:10]
    return out


def evidence_row(path=EVIDENCE):
    """The newest row of docs/hld/spec/evidence.json, or {}."""
    if not os.path.exists(path):
        return {}
    with open(path, encoding="utf-8") as f:
        rows = json.load(f).get("rows") or []
    return rows[-1] if rows else {}


def head_date():
    """The committer date of HEAD as a date, or None outside a git checkout."""
    try:
        out = subprocess.run(["git", "-C", ROOT, "log", "-1", "--format=%cI"], capture_output=True, text=True, check=True).stdout.strip()
        return datetime.date.fromisoformat(out[:10])
    except (OSError, subprocess.CalledProcessError, ValueError):
        return None


def age_problems(row=None, today=None, max_days=MAX_AGE_DAYS):
    """A failure line when the newest evidence row is more than `max_days` older than `today` (HEAD's date)."""
    row = evidence_row() if row is None else row
    today = head_date() if today is None else today
    if today is None:
        return []
    try:
        day = datetime.date.fromisoformat(str(row.get("date", ""))[:10])
    except ValueError:
        return [f"bound_numbers: the newest evidence row in {os.path.relpath(EVIDENCE, ROOT)} has no date"]
    age = (today - day).days
    if age > max_days:
        return [f"bound_numbers: the newest evidence row is {age} days old at this commit (row {day}, limit {max_days}); "
                "the bound numbers are stale: fix the pins `evidence` job, then run tools/analytics/evidence.py append"]
    return []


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
        stale = age_problems()
        if os.environ.get("GATE_MODE") == "full":
            bad += stale  # main's scheduled gate: a stalled evidence job turns it red
        else:
            for w in stale:  # a pull request (or a local run) only hears of it: the cause is not the PR's
                print(w.replace("bound_numbers: ", "bound_numbers: warning: ", 1), file=sys.stderr)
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
