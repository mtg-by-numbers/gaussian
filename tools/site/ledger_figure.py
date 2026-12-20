#!/usr/bin/env python3
"""docs/hld/img/16-ledger.svg: the CR ledger's two stacked bars, the bottom one drawn from the newest evidence row.

The top bar is the dry engine at the 3,311-id pin (`DRY`, historical: that run is over and does not move). The
bottom bar and the note under the legend are the newest row of docs/hld/spec/evidence.json (the daily row
tools/site/bound_numbers.py binds the pages to), so the figure says what the prose beside it says. The
file's own head (its <style> block, the dark block and the marker) is kept as committed; only the body is drawn.

  python3 tools/site/ledger_figure.py            # print the counts the figure shows
  python3 tools/site/ledger_figure.py --check    # fail when the figure is missing or cannot be drawn from the row
  python3 tools/site/ledger_figure.py --write    # redraw it (tools/analytics/evidence.py append does)
"""
import html
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))

EVIDENCE = os.path.join(ROOT, "docs", "hld", "spec", "evidence.json")
FIGURE = os.path.join(ROOT, "docs", "hld", "img", "16-ledger.svg")
# state, css class; the evidence row spells them proven, partial, not_impl, na, deferred
STATES = (("follows", "k7"), ("partial", "k6"), ("not-impl", "k5"), ("n/a", "k9"), ("deferred", "k10"))
EVIDENCE_KEY = {"follows": "proven", "partial": "partial", "not-impl": "not_impl", "n/a": "na", "deferred": "deferred"}
# the dry-engine run at the 2026-11-06 pin (historical: nothing follows, the ledger had no engine yet)
DRY = {"title": "dry engine, at the 3,311-id pin (historical)", "ids": 3311,
       "counts": {"follows": 0, "partial": 0, "not-impl": 2762, "n/a": 218, "deferred": 331}}
X0, WIDTH = 40, 620


def esc(s):
    return html.escape(s, quote=False)


def head(svg):
    """The committed file up to the end of its <defs>: the style, the dark block, the arrow marker."""
    end = svg.index("</defs>") + len("</defs>")
    return svg[:end]


def newest_row():
    with open(EVIDENCE, encoding="utf-8") as f:
        return json.load(f)["rows"][-1]


def bar(title, counts, ids, y, parts):
    parts.append(f'<text x="{X0}" y="{y - 8}" class="s">{esc(title)}</text>')
    x = X0
    for state, cls in STATES:
        v = counts[state]
        if not v:
            continue
        w = v / ids * WIDTH
        parts.append(f'<rect x="{x:.1f}" y="{y}" width="{w:.1f}" height="30" class="{cls}"/>')
        if w > 54:
            parts.append(f'<text x="{x + w / 2:.1f}" y="{y + 19}" text-anchor="middle" class="wt">{v:,}</text>')
        else:
            parts.append(f'<text x="{x + w / 2:.1f}" y="{y + 46}" text-anchor="middle" class="s sm">{v}</text>')
        x += w


def body(row):
    led = row["ledger"]
    counts = {s: led[EVIDENCE_KEY[s]] for s, _ in STATES}
    ids = led["ids"]
    if sum(counts.values()) != ids:
        raise SystemExit(f"ledger_figure: the row's states add to {sum(counts.values())}, not its {ids} ids")
    parts = ['<text x="14" y="18" class="b">CR ledger: where each rule id stands</text>']
    bar(DRY["title"], DRY["counts"], DRY["ids"], 52, parts)
    bar(f"with the engine, {ids:,} ids, evidence row {row['commit'][:8]}", counts, ids, 142, parts)
    parts.append(f'<path d="M{X0} 128V122" class="gr"/>')
    lx = X0
    for state, cls in STATES:
        parts.append(f'<rect x="{lx}" y="212" width="12" height="10" class="{cls}"/><text x="{lx + 17}" y="221" class="mu">{state}</text>')
        lx += 40 + len(state) * 7
    parts.append(f'<text x="{X0}" y="244" class="mu">top row: the dry-engine run measured at the earlier pin; bottom row: '
                 f'evidence.json newest row ({row["date"][:10]}), {counts["follows"]} follows</text>')
    return "\n".join(parts)


def render(row=None, current=None):
    """The figure's text for a row, with the head of `current` (default: the committed file)."""
    if current is None:
        with open(FIGURE, encoding="utf-8") as f:
            current = f.read()
    return head(current) + "\n" + body(row or newest_row()) + "\n</svg>\n"


def check():
    """Structural only: the figure exists, has the head the generator keeps, and the newest row can be drawn.

    It does not compare the figure's text with the newest row: the pins bot is the only writer of both (evidence.py
    append redraws it and the evidence patch carries it), so a pull request can neither cause nor fix a difference,
    and a row landing between its check and its merge would turn main red. The bot rewrites the figure on its next run."""
    try:
        with open(FIGURE, encoding="utf-8") as f:
            have = f.read()
        head(have)
        render(current=have)
    except (OSError, ValueError, KeyError, IndexError, json.JSONDecodeError) as e:
        print(f"ledger_figure: docs/hld/img/16-ledger.svg or the newest evidence row is unusable: {e!r}")
        return 1
    return 0


def main(argv):
    if argv == ["--check"]:
        rc = check()
        print(f"ledger_figure: {'FAIL' if rc else 'ok'}")
        return rc
    if argv == ["--write"]:
        text = render()
        with open(FIGURE, "w", encoding="utf-8") as f:
            f.write(text)
        print("ledger_figure: wrote docs/hld/img/16-ledger.svg")
        return 0
    row = newest_row()
    print({s: row["ledger"][EVIDENCE_KEY[s]] for s, _ in STATES}, "of", row["ledger"]["ids"], "ids, row", row["commit"][:12])
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
