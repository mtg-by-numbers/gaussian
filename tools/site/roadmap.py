#!/usr/bin/env python3
"""The buildout roadmap: docs/roadmap.json -> docs/img/roadmap.svg and the table in docs/roadmap.md.

A Gantt chart with one row per workstream and a "we are here" line. The time axis has two
parts, because the work so far took hours and the work ahead takes weeks: the first day is
drawn by the hour, the days after it by the day. Nothing reads the clock: "we are here" is
`as_of` in the JSON, so the output changes only when the data does. A row with `from` in
place of `measure` takes its measure from the newest row of docs/hld/spec/analytics.json
(tools/analytics): `{follows:,} of {ids:,} rule ids` names the ledger and census counts, and
`{transition_4:,.0f} instr. per decision` a bench row (`<bench>_<seats>`, the baseline's count the
row copies). Each filled measure is a row of docs/hld/spec/bench-manifest.json.

This tool draws the JSON as written: the committed chart and table. The published site draws the
live roadmap instead (tools/site/roadmap_live.py): each row's `links` read from GitHub, and `as_of`
from the newest commit, at build time, never committed.

  python3 tools/site/roadmap.py            write the SVG and the table
  python3 tools/site/roadmap.py --check    exit 1 if either is stale
"""
import datetime as dt
import html
import json
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "tools", "bench"))
sys.path.insert(0, os.path.join(ROOT, "tools", "analytics"))
import charts  # noqa: E402  (one chart system: its fonts, text classes and theme tokens)
import manifest  # noqa: E402  (one row per published number)

DATA = os.path.join(ROOT, "docs", "roadmap.json")
ANALYTICS = os.path.join(ROOT, "docs", "hld", "spec", "analytics.json")
SVG = os.path.join(ROOT, "docs", "img", "roadmap.svg")
PAGE = os.path.join(ROOT, "docs", "roadmap.md")
BEGIN, END = "<!-- roadmap-table:begin -->", "<!-- roadmap-table:end -->"

BLUE = charts.ENGINES["gaussian"]
MARK = charts.ENGINES["dirac"]
LEFT, HOURS_W, DAYS_W, RIGHT = 262, 210, 250, 238
ROW, SECTION, TOP = 24, 26, 78
STATE = {"done": "done", "active": "in work", "planned": "planned"}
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
    ax, now = Axis(data), when(data["as_of"])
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
            tip = f'{r["name"]}: {word}, {r["measure"]}'
            out.append(f'<text class="gxn" x="8" y="{y + 15}">{html.escape(r["name"])}</text>')
            if r["state"] == "done":
                out.append(bar(x0, x1, y + 5, "rmd", tip))
            elif r["state"] == "planned":
                out.append(bar(x0, x1, y + 5, "rmp", tip))
            else:
                xn = min(max(ax.x(now), x0 + 3), x1)
                out.append(bar(x0, x1, y + 5, "rma", tip))
                out.append(bar(x0, xn, y + 5, "rmd", tip))
            if r.get("open"):
                e = x1 + 3
                out.append(f'<path class="{"rmp" if r["state"] == "planned" else "rma"}" '
                           f'd="M{e:.1f},{y + 5}l7,6l-7,6z"/>')
            out.append(f'<text class="gxm" x="{split + DAYS_W + 16}" y="{y + 15}">'
                       f'{html.escape(word + " · " + r["measure"])}</text>')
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
               f'we are here · {now:%b %d %H:%M}</text>')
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
    lines = [BEGIN, f"As of {when(data['as_of']):%Y-%m-%d %H:%M} UTC.", "",
             "| Area | Workstream | State | Start | End | Measure |", "|---|---|---|---|---|---|"]
    for s in data["sections"]:
        for r in s["rows"]:
            end = day(r["end"]) + (" and on" if r.get("open") else "")
            word = STATE[r["state"]] + (" (not linked)" if r.get("_unlinked") else "")
            lines.append(f'| {s["name"]} | {r["name"]} | {word} | {day(r["start"])} | {end} | {r["measure"]} |')
    if data.get("_live"):
        lines += ["", "State and counts of linked rows read from GitHub when the site was built; "
                  "\"not linked\" rows show the state written in `roadmap.json`."]
    src = data.get("_from_commits") or {}
    if src:
        lines += ["", "Measures filled from the data: " + "; ".join(f"{k} at `{v[:10]}`" for k, v in sorted(src.items()))
                  + " ([manifest](hld/spec/bench-manifest.json))."]
    return "\n".join(lines + [END])


def provenance(ctx):
    row, path = ctx["row"] or {}, ctx["path"]
    if "bench" in path:
        b = row.get("bench") or {}
        return "callgrind (the bench baseline's count)", b.get("baseline"), "release profile", manifest.REFRESH
    return ctx["field"], row.get("commit"), "-", "python3 -I tools/analytics/analytics.py snapshot"


def measures(data):
    """Fills each `from` row's measure from the newest analytics row: ledger and census counts, and bench
    rows as `<bench>_<seats>` (the baseline's counts that row copies)."""
    doc = manifest.load(ANALYTICS, provenance) if os.path.exists(ANALYTICS) else {"rows": []}
    last = doc["rows"][-1] if doc["rows"] else {}
    values = {k: v for part in ("ledger", "census") for k, v in (last.get(part) or {}).items()
              if isinstance(v, int) and not isinstance(v, bool)}
    bench = last.get("bench") or {}
    values.update({k.replace("/", "_"): v for k, v in (bench.get("rows") or {}).items()})
    used = {}
    for s in data["sections"]:
        for r in s["rows"]:
            if "from" in r:
                try:
                    r["measure"] = r["from"].format(**values)
                    if "_" in r["from"] and bench.get("baseline"):
                        used["bench counts"] = bench["baseline"]
                    elif last.get("commit"):
                        used["ledger and census counts"] = last["commit"]
                except KeyError:
                    r["measure"] = "not measured yet"
    data["_from_commits"] = used
    return data


def main():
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
        return 1 if stale or st else 0
    open(SVG, "w").write(picture)
    open(PAGE, "w").write(fresh)
    manifest.update(entries)
    return 0


if __name__ == "__main__":
    sys.exit(main())
