#!/usr/bin/env python3
"""The buildout roadmap: docs/roadmap.json -> docs/img/roadmap.svg and the table in docs/roadmap.md.

A Gantt chart with one row per workstream and a "we are here" line. The time axis has two
parts, because the work so far took hours and the work ahead takes weeks: the first day is
drawn by the hour, the days after it by the day.

No number and no time in the roadmap is typed by hand:

- a row's counts come from `from`, a template over named sources (tools/site/roadmap_sources.py:
  the ledger, census and bench counts of the newest analytics row, the M1 lists' compiled and
  blocked counts, bug and story issues, issues per milestone), e.g.
  `"from": "{m1.compiled:,} of {m1.cards:,} cards compile"`; `measure` is the judgement text after it;
- "we are here" is main's newest commit when the site builds (tools/site/roadmap_live.py); drawn
  offline, it is the newest end of a done row, labelled "as written";
- a row's state and its judgement text move with merged pull requests that name the row (a
  `roadmap:<ROW-ID>` label or a `Roadmap: <ROW-ID> <state>` line in the body), read when the site
  builds (tools/site/roadmap_live.py).

A count typed into the `measure` of a row that is not done ("386 of 400") fails `--check`, unless
the row declares where it was counted in `measure_source` (a hand run with no published summary);
the table shows that source beside it.

This tool draws the JSON as written: the committed chart and table. The published site draws the
live roadmap (tools/site/build.py), never committed.

  python3 tools/site/roadmap.py            write the SVG and the table
  python3 tools/site/roadmap.py --check    exit 1 if either is stale or a count is typed
  python3 tools/site/roadmap.py --drift    print two counts and never fail: the rows that are not done and end
                                           before today, and those that link only closed issues (GitHub, a token)
"""
import collections
import datetime as dt
import html
import json
import os
import re
import sys
import urllib.parse

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "tools", "bench"))
sys.path.insert(0, os.path.join(ROOT, "tools", "analytics"))
import charts  # noqa: E402  (one chart system: its fonts, text classes and theme tokens)
import manifest  # noqa: E402  (one row per published number)
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import roadmap_sources as sources  # noqa: E402  (the named sources a row's `from` reads)

DATA = os.path.join(ROOT, "docs", "roadmap.json")
ANALYTICS = os.path.join(ROOT, "docs", "hld", "spec", "analytics.json")
SVG = os.path.join(ROOT, "docs", "img", "roadmap.svg")
PAGE = os.path.join(ROOT, "docs", "roadmap.md")
REPO_URL = "https://github.com/mtg-by-numbers/gaussian"
BEGIN, END = "<!-- roadmap-table:begin -->", "<!-- roadmap-table:end -->"

BLUE = charts.ENGINES["gaussian"]
MARK = charts.ENGINES["dirac"]
LEFT, HOURS_W, DAYS_W, RIGHT = 262, 210, 250, 238
ROW, SECTION, TOP = 24, 26, 78
STATE = {"done": "done", "active": "in work", "planned": "planned", "parked": "parked"}
# The site drops everything from the first dark-mode block on, so our rules go before it.
_BASE, _DARK = charts.STYLE.split("@media", 1)
STYLE = (
    _BASE
    + f".rmd{{fill:{BLUE}}}.rma{{fill:{BLUE};fill-opacity:.3}}"
    ".rmp{fill:var(--svg-muted,#5d6570);fill-opacity:.3}"
    f".rmh{{stroke:{MARK};stroke-width:2}}.rmw{{font:600 12px {charts.FONT};fill:var(--svg-fg,#1c2128)}}"
    ".rmk{fill:var(--svg-fg,#1c2128)}"
    + "@media" + _DARK.replace("}}</style>", "}.rmp{fill:#9aa3ad}.rmw,.rmk{fill:#e8eaed}}</style>"))


def when(text):
    return dt.datetime.fromisoformat(text)


def written_as_of(data):
    """The newest end of a done row: the offline "we are here", so the committed chart moves only when the
    JSON does (a row in work may start ahead of today, so its start is not read)."""
    times = [r["end"] for s in data["sections"] for r in s["rows"] if r["state"] == "done"]
    newest = max((when(t) for t in times), default=when(data["hours_day"]))
    return newest.strftime("%Y-%m-%dT%H:%M")


def as_of(data):
    return data.get("as_of") or written_as_of(data)


def row_milestones(r):
    """A row's milestone numbers: `milestone` is one GitHub milestone number or a list of them."""
    m = r.get("milestone")
    return [m] if isinstance(m, int) and not isinstance(m, bool) else list(m) if isinstance(m, list) else []


def link_items(r):
    """[(text, url), ...] a row links to, from the JSON alone: each milestone (with its open and closed issue
    counts when the build derived them into `_ms`), then the hand-written `links`: issues, a milestone, a label."""
    out = []
    for n in row_milestones(r):
        c = (r.get("_ms") or {}).get(n)
        out.append((f"milestone {n}" + (f" ({c['open']} open, {c['closed']} closed)" if c else ""),
                    f"{REPO_URL}/milestone/{n}"))
    links = r.get("links") or {}
    for n in links.get("issues", []):
        out.append((f"#{n}", f"{REPO_URL}/issues/{n}"))
    if isinstance(links.get("milestone"), int) and links["milestone"] not in row_milestones(r):
        out.append((f"milestone {links['milestone']}", f"{REPO_URL}/milestone/{links['milestone']}"))
    if links.get("label"):
        out.append((f"label {links['label']}", f"{REPO_URL}/issues?q=" + urllib.parse.quote(f'is:issue label:"{links["label"]}"')))
    seen = set()
    return [x for x in out if not (x[1] in seen or seen.add(x[1]))]


def link_cell(r):
    return " · ".join(f"[{t}]({u})" for t, u in link_items(r)) or "none"


def shown(r):
    """A row's measure as printed: the filled counts and judgement text, and a typed count's declared source."""
    return r["measure"] + (f" (counted by hand: {r['measure_source']})" if r.get("measure_source") else "")


class Axis:
    """Hours of the first day on the left, whole days after it on the right."""

    def __init__(self, data):
        self.day0 = when(data["hours_day"])
        self.day1 = self.day0 + dt.timedelta(days=1)
        self.end = when(data["end"]) + dt.timedelta(days=1)

    def x(self, t):
        if t <= self.day1:
            part = max((t - self.day0).total_seconds(), 0) / 86400
            return LEFT + part * HOURS_W
        part = min((t - self.day1) / (self.end - self.day1), 1.0)
        return LEFT + HOURS_W + part * DAYS_W


def bar(x0, x1, y, cls, tip):
    w = max(x1 - x0, 3.0)
    return (f'<rect class="{cls}" x="{x0:.1f}" y="{y}" width="{w:.1f}" height="12" rx="3">'
            f"<title>{html.escape(tip)}</title></rect>")


def svg(data):
    ax, now = Axis(data), when(as_of(data))
    rows_h = sum(SECTION + ROW * len(s["rows"]) for s in data["sections"])
    width, height = LEFT + HOURS_W + DAYS_W + RIGHT, TOP + rows_h + 46
    bottom = TOP + rows_h
    title = "Buildout: what is done, what is in work, what is planned"
    out = [f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" width="{width}" '
           f'height="{height}" role="img" aria-label="{title}">', STYLE,
           f'<text class="gxt" x="0" y="15">{title}</text>',
           f'<text class="gxm" x="{width}" y="15" text-anchor="end">times in UTC</text>']
    split = LEFT + HOURS_W
    out.append(f'<text class="gxm" x="{LEFT + HOURS_W / 2}" y="{TOP - 22}" text-anchor="middle">'
               f'{ax.day0:%b %d}, by the hour</text>')
    out.append(f'<text class="gxm" x="{split + DAYS_W / 2}" y="{TOP - 22}" text-anchor="middle">'
               f'{ax.day1:%b %d} to {when(data["end"]):%b %d}, by the day</text>')
    ticks = [(ax.day0 + dt.timedelta(hours=h), f"{h:02d}h") for h in (0, 6, 12, 18)]
    d = ax.day1
    while d < ax.end:
        if d.day in (1, 8, 15, 22, 29):
            ticks.append((d, f"{d:%b %d}"))
        d += dt.timedelta(days=1)
    for t, label in ticks:
        x = ax.x(t)
        out.append(f'<line class="gxg" x1="{x:.1f}" y1="{TOP - 8}" x2="{x:.1f}" y2="{bottom}"/>')
        out.append(f'<text class="gxa" x="{x:.1f}" y="{bottom + 14}" text-anchor="middle">{label}</text>')
    out.append(f'<line class="gxb" x1="{split}" y1="{TOP - 14}" x2="{split}" y2="{bottom + 4}" stroke-dasharray="2 3"/>')
    y = TOP
    for s in data["sections"]:
        out.append(f'<text class="gxt" x="0" y="{y + 17}">{html.escape(s["name"])}</text>')
        y += SECTION
        for r in s["rows"]:
            x0, x1 = ax.x(when(r["start"])), ax.x(when(r["end"]) + (dt.timedelta(days=1) if "T" not in r["end"] else dt.timedelta()))
            word = STATE[r["state"]] + (", not linked" if r.get("_unlinked") else "")
            tip = f'{r["name"]}: {word}, {shown(r)}'
            out.append(f'<text class="gxn" x="8" y="{y + 15}">{html.escape(r["name"])}</text>')
            if r["state"] == "done":
                out.append(bar(x0, x1, y + 5, "rmd", tip))
            elif r["state"] in ("planned", "parked"):
                out.append(bar(x0, x1, y + 5, "rmp", tip))
            else:
                xn = min(max(ax.x(now), x0 + 3), x1)
                out.append(bar(x0, x1, y + 5, "rma", tip))
                out.append(bar(x0, xn, y + 5, "rmd", tip))
            if r.get("open"):
                e = x1 + 3
                out.append(f'<path class="{"rmp" if r["state"] in ("planned", "parked") else "rma"}" '
                           f'd="M{e:.1f},{y + 5}l7,6l-7,6z"/>')
            out.append(f'<text class="gxm" x="{split + DAYS_W + 16}" y="{y + 15}">'
                       f'{html.escape(word + " · " + shown(r))}</text>')
            y += ROW
    for m in data["milestones"]:
        x = ax.x(when(m["at"]) + dt.timedelta(days=1))
        out.append(f'<line class="gxb" x1="{x:.1f}" y1="{TOP - 8}" x2="{x:.1f}" y2="{bottom}" stroke-dasharray="4 3"/>')
        out.append(f'<path class="rmk" d="M{x:.1f},{bottom + 22}l6,6l-6,6l-6,-6z"/>')
        out.append(f'<text class="gxn" x="{x - 10:.1f}" y="{bottom + 32}" text-anchor="end">'
                   f'{html.escape(m["name"])}, {when(m["at"]):%b %d}</text>')
    xn = ax.x(now)
    out.append(f'<line class="rmh" x1="{xn:.1f}" y1="{TOP - 8}" x2="{xn:.1f}" y2="{bottom + 4}"/>')
    out.append(f'<text class="rmw" x="{xn:.1f}" y="{bottom + 32}" text-anchor="middle">'
               f'{"we are here" if data.get("_head") else "as written"} · {now:%b %d %H:%M}</text>')
    lx = 0
    for cls, label in (("rmd", "done or time spent"), ("rma", "in work, time left"), ("rmp", "planned")):
        out.append(f'<rect class="{cls}" x="{lx}" y="{TOP - 48}" width="18" height="8" rx="2"/>')
        out.append(f'<text class="gxm" x="{lx + 24}" y="{TOP - 40}">{label}</text>')
        lx += 44 + 6.2 * len(label)
    out.append("</svg>")
    return "".join(out) + "\n"


def table(data):
    def day(text):
        t = when(text)
        return f"{t:%b %d %H:%M}" if "T" in text else f"{t:%b %d}"
    head = (f"As of {when(as_of(data)):%Y-%m-%d %H:%M} UTC, main's newest commit." if data.get("_head") else
            f"As written in `roadmap.json` (its newest done row ends {when(as_of(data)):%Y-%m-%d %H:%M} UTC); the published "
            "site draws it at main's newest commit, with every count measured when it builds.")
    lines = [BEGIN, head, "",
             "| Area | Workstream | State | Start | End | Measure | Work |", "|---|---|---|---|---|---|---|"]
    for s in data["sections"]:
        for r in s["rows"]:
            end = day(r["end"]) + (" and on" if r.get("open") else "")
            word = STATE[r["state"]] + (" (not linked)" if r.get("_unlinked") else "")
            lines.append(f'| {s["name"]} | {r["name"]} | {word} | {day(r["start"])} | {end} | {shown(r)} | {link_cell(r)} |')
    if data.get("_live"):
        lines += ["", "State and counts of linked rows read from GitHub when the site was built; "
                  "\"not linked\" rows show the state written in `roadmap.json`."]
    src = data.get("_from_commits") or {}
    if src:
        lines += ["", "Measures filled from the data: " + "; ".join(
            f"{k} at `{v[:10]}`" if v else f"{k} when the site was built" for k, v in sorted(src.items()))
                  + " ([manifest](hld/spec/bench-manifest.json))."]
    moved = sorted({n for s in data["sections"] for r in s["rows"] for n in r.get("_moved_by", [])})
    if moved:
        lines += ["", "Rows moved by merged pull requests that name them: " + ", ".join(f"#{n}" for n in moved) + "."]
    return "\n".join(lines + [END])


def provenance(ctx):
    row, path = ctx["row"] or {}, ctx["path"]
    if "bench" in path:
        b = row.get("bench") or {}
        return "callgrind (the bench baseline's count)", b.get("baseline"), "release profile", manifest.REFRESH
    return ctx["field"], row.get("commit"), "-", "python3 -I tools/analytics/analytics.py snapshot"


LIVE_LABELS = {"m1": "M1 lists", "github": "GitHub issues"}


def measures(data, live=None):
    """Fills each `from` row's measure from the named sources (tools/site/roadmap_sources.py): the newest
    analytics row always, and with `live` ({"m1": path, "facts": GitHub facts}, the site build) the M1
    lists and the issues. A template whose source is absent reads "measured when the site builds"."""
    doc = manifest.load(ANALYTICS, provenance) if os.path.exists(ANALYTICS) else {"rows": []}
    values, commits = sources.analytics_values(doc)
    if live:
        m1, commit = sources.m1_values(live.get("m1"))
        values.update(m1)
        commits["M1 lists"] = commit
        values.update(sources.github_values(live.get("facts")))
    used = {}
    for s in data["sections"]:
        for r in s["rows"]:
            if "from" not in r:
                continue
            text = sources.fill(r["from"], values)
            r["measure"] = (text or sources.UNMEASURED) + (f"; {r['measure']}" if r.get("measure") else "")
            if text is None:
                continue
            for k in sources.keys(r["from"]):
                src = sources.source_of(k)
                label = ("bench counts" if src == "bench" else "ledger and census counts" if src in ("ledger", "census")
                         else LIVE_LABELS[src])
                used[label] = commits.get(label)
    data["_from_commits"] = used
    return data


TYPED = re.compile(r"\b\d[\d,]*(?:\s+to\s+\d[\d,]*)?\s+of\s+\d[\d,]*\b")
BASELINE = os.path.join(os.path.dirname(os.path.abspath(__file__)), "roadmap-typed-baseline.json")
# what is not a count: an issue or pull request (#2249), a rule number (CR 702.19c, 707.4), a commit, a day (Dec 04)
NOT_COUNT = re.compile(r"#\d+|\bCR\s+[\d.]+\w*|\b[0-9a-f]{9,}\b|\b(?:Nov|Dec|Jan)\s+\d+|\b\d+\.\d+\w*")
NUMBER = re.compile(r"(?<![\w.])\d[\d,]*(?![\w.]*\d)")
ROW_ID = re.compile(r"^[A-Z][A-Z0-9-]*$")


def typed_numbers(measure):
    """The numbers typed into a row's judgement text (`measure`), as written: no issue, rule or commit number."""
    return sorted(n.rstrip(",") for n in NUMBER.findall(NOT_COUNT.sub(" ", measure or "")))


def typed_problems(data, baseline=None):
    """A ratchet on typed numbers: a row that is not done may hold only the numbers its entry in
    tools/site/roadmap-typed-baseline.json lists (what was typed when the check began, until a source can
    feed it); a new typed number fails, and an entry the row no longer needs is stale. Never add a line:
    read the count from a source with `from`, or declare `measure_source`."""
    if baseline is None:
        baseline = json.load(open(BASELINE)) if os.path.exists(BASELINE) else {}
    out, rows = [], set()
    for s in data["sections"]:
        for r in s["rows"]:
            rid = r.get("id", "")
            rows.add(rid)
            if r["state"] == "done":
                continue
            have = collections.Counter(typed_numbers(r.get("measure")))
            allowed = collections.Counter(baseline.get(rid, []))
            if r.get("measure_source"):
                have = collections.Counter()
            for n in sorted((have - allowed).elements()):
                out.append(f"row {rid}: the number {n!r} is typed into `measure`; read it from a source with `from` "
                           "(tools/site/roadmap_sources.py), or name where it was counted in `measure_source`")
            for n in sorted((allowed - have).elements()):
                out.append(f"row {rid}: baseline number {n!r} is no longer typed; stale, remove it from "
                           "tools/site/roadmap-typed-baseline.json")
    out += [f"baseline row {rid}: no such row; stale, remove it from tools/site/roadmap-typed-baseline.json"
            for rid in sorted(set(baseline) - rows)]
    return out


def problems(data):
    """What the JSON must not hold: a count typed into a row that is not done (it goes stale at the next
    merge; read it from a source, or declare `measure_source`), a template naming no known source, a
    row id a pull request could not name, or two rows with one id."""
    out, seen = [], set()
    for s in data["sections"]:
        for r in s["rows"]:
            rid = r.get("id", "")
            if not ROW_ID.match(rid):
                out.append(f"row {r['name']!r}: id {rid!r} is not upper case letters, digits and dashes")
            if rid in seen:
                out.append(f"row {rid}: the id is used twice")
            seen.add(rid)
            for k in sources.keys(r.get("from")):
                if sources.source_of(k) not in ("ledger", "census", "bench", "m1", "github"):
                    out.append(f"row {rid}: `from` names {k!r}, which no source has (tools/site/roadmap_sources.py)")
            m = TYPED.search(r.get("measure") or "")
            if m and r["state"] != "done" and not r.get("measure_source"):
                out.append(f"row {rid}: the count {m.group(0)!r} is typed into `measure`; read it from a source "
                           "with `from`, or name where it was counted in `measure_source`")
    return out


def milestone_problems(data, milestones=None):
    """The roadmap and GitHub milestones must align (owner 12-05). Offline: every row names a milestone (a
    number or a list). With `milestones` (GitHub's {number: {"state", "title"}}, read when the site builds):
    every named milestone exists, and every open milestone is named by a row or listed in `no_row`
    ({"<number>": "reason"}), the explicit "this milestone has no roadmap row, because ..." declaration."""
    out, named = [], set()
    for s in data["sections"]:
        for r in s["rows"]:
            ms = row_milestones(r)
            if not ms or not all(isinstance(x, int) and x > 0 for x in ms):
                out.append(f"row {r.get('id')}: `milestone` must be a GitHub milestone number or a list of them")
            named.update(ms)
    no_row = data.get("no_row") or {}
    for n, why in no_row.items():
        if not str(why).strip():
            out.append(f"no_row {n}: a milestone with no roadmap row needs a reason")
    if milestones is not None:
        for n in sorted(named):
            if str(n) not in milestones:
                out.append(f"a row names milestone {n}, which GitHub does not have")
        for n, m in sorted(milestones.items(), key=lambda kv: int(kv[0])):
            if m["state"] == "open" and int(n) not in named and n not in no_row:
                out.append(f"milestone {n} ({m['title']}) is open and no roadmap row names it; add a row's "
                           "`milestone`, or list it in `no_row` with a reason")
    return out


def link_problems(data):
    """A row in work or planned must render at least one link to its work (its milestone, issues or a label):
    a row nothing links to cannot be checked by a reader."""
    return [f"row {r.get('id')}: state {r['state']} and no link to its work (set `milestone`, or `links` issues/label)"
            for s in data["sections"] for r in s["rows"] if r["state"] != "done" and not link_items(r)]


def late_rows(data, today):
    """Ids of the rows that are not done, are not open-ended and end before `today` (a date)."""
    return [r["id"] for s in data["sections"] for r in s["rows"]
            if r["state"] != "done" and not r.get("open") and when(r["end"]).date() < today]


def closed_only_rows(data, issues):
    """Ids of the rows that are not done and link issues, every one of them closed. `issues` is
    {"<number>": {"state": ...}} from GitHub (tools/site/roadmap_live.py's facts); a row with a milestone or
    label link reads the facts' milestone and labels too."""
    out = []
    for s in data["sections"]:
        for r in s["rows"]:
            links = r.get("links") or {}
            if r["state"] == "done" or not (links.get("issues") or links.get("milestone") or links.get("label")):
                continue
            nums = {str(n) for n in links.get("issues", [])}
            nums |= {k for k, i in issues.items()
                     if ("milestone" in links and i.get("milestone") == links["milestone"])
                     or ("label" in links and links["label"] in i.get("labels", []))}
            if nums and all(issues.get(n, {}).get("state") == "closed" for n in nums):
                out.append(r["id"])
    return out


def drift(data, today, issues=None):
    """The two lines `--drift` prints: how many rows are late, and how many link only closed issues."""
    rows = [r for s in data["sections"] for r in s["rows"]]
    late = late_rows(data, today)
    lines = [f"roadmap: {len(rows)} rows; {len(late)} not done and ending before {today}: " + (", ".join(late) or "none")]
    if issues is None:
        lines.append("roadmap: rows with only closed issues not counted (no GitHub token or no network)")
    else:
        closed = closed_only_rows(data, issues)
        lines.append(f"roadmap: {len(closed)} not done with only closed issues: " + (", ".join(closed) or "none"))
    return lines


def main():
    if "--drift" in sys.argv:
        import roadmap_live  # noqa: E402  (the GitHub reader; only this flag needs it)
        data, issues = json.load(open(DATA)), None
        tok = roadmap_live.waves.token()
        if tok:
            try:
                issues = roadmap_live.fetch(tok)["issues"]
            except Exception as e:  # noqa: BLE001  (a report never fails on the network)
                sys.stderr.write(f"roadmap: {type(e).__name__}: {e}\n")
        print("\n".join(drift(data, dt.date.today(), issues)))
        return 0
    manifest.begin()
    data = measures(json.load(open(DATA)))
    picture, page = svg(data), open(PAGE).read()
    head, rest = page.split(BEGIN, 1)
    fresh = head + table(data) + rest.split(END, 1)[1]
    m = {"commit": "", "command": "python3 tools/site/roadmap.py", "whole_page": False}
    entries = {manifest.rel(PAGE): manifest.entry(PAGE, "tools/site/roadmap.py", table(data), m)}
    if "--check" in sys.argv:
        stale = [p for p, want in ((SVG, picture), (PAGE, fresh)) if not os.path.exists(p) or open(p).read() != want]
        for p in stale:
            print(f"roadmap: {os.path.relpath(p, ROOT)} is stale; run tools/site/roadmap.py")
        st = manifest.stale(entries)
        for x in st:
            print(f"roadmap: {x}")
        bad = (problems(json.load(open(DATA))) + typed_problems(json.load(open(DATA)))
               + milestone_problems(json.load(open(DATA)))
               + link_problems(json.load(open(DATA))))
        for x in bad:
            print(f"roadmap: docs/roadmap.json: {x}")
        return 1 if stale or st or bad else 0
    open(SVG, "w").write(picture)
    open(PAGE, "w").write(fresh)
    manifest.update(entries)
    return 0


if __name__ == "__main__":
    sys.exit(main())
