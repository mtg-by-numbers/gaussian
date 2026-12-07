#!/usr/bin/env python3
"""Hand-drawn style SVG figures for the benchmark and report pages: flows, share bars and dumbbells.

Replaces the mermaid fences and the single-colour bar charts of the generated pages. Colour carries
meaning (a kind of box, a series, a share's rank) and is never the only cue: every box and segment
prints its words and every value is printed. The same CSS variables as charts.py, so the site themes
them in light and dark (tools/spike/site.py `inline_svg`).

  flow(title, nodes, edges)          boxes on a grid joined by arrows, back edges drawn below
  shares(title, unit, rows)          one stacked bar of shares and a keyed list, each segment its own colour
  dumbbells(title, unit, rows, ...)  one row per category, a dot per series, a rule between the dots
"""
import html

import charts

BLUE, RED, GREEN, AMBER = "#2f6fd6", "#c9432c", "#1f8a4c", "#b07d00"
PURPLE, TEAL, PINK = "#7a4fb5", "#17808a", "#c2427f"
PALETTE = [BLUE, AMBER, GREEN, RED, PURPLE, TEAL, PINK]
BG, FG, MU, RULE = "var(--svg-bg,#ffffff)", "var(--svg-fg,#1c2128)", "var(--svg-muted,#5d6570)", "var(--svg-rule,#dedbd4)"

TARGET_W = 740  # the site's content width: the viewBox width a figure aims at

KINDS = {  # kind -> (colour, what it means, shape)
    "step": (None, "a step", "box"),
    "store": (BLUE, "data", "store"),
    "ask": (AMBER, "a decision", "ask"),
    "good": (GREEN, "the result", "box"),
    "bad": (RED, "a failing path", "box"),
    "tool": (PURPLE, "a tool", "box"),
    "hot": (RED, "25% or more of the total", "box"),
    "warm": (AMBER, "10% to 25%", "box"),
}

DARK_BG = "#14181d"  # what the page paints behind a figure in the dark scheme (a standalone <img> has no variables)


def _kind_css():
    """One fill class per kind (`fgn-<kind>`): a tint of the kind's colour on the page, and in dark a translucent
    tint of it on the dark page, so a box that holds text never stays light when the text turns light."""
    light, dark = [], []
    for k, (colour, _, _) in KINDS.items():
        if colour:
            light.append(f".fgn-{k}{{fill:color-mix(in srgb,{colour} 14%,{BG});stroke:{colour}}}")
            dark.append(f".fgn-{k}{{fill:color-mix(in srgb,{colour} 26%,{DARK_BG})}}")
        else:
            light.append(f".fgn-{k}{{fill:color-mix(in srgb,{FG} 6%,{BG});stroke:{RULE}}}")
            dark.append(f".fgn-{k}{{fill:#1f252b;stroke:#4a535c}}")
    return "".join(light), "".join(dark)


_KL, _KD = _kind_css()
STYLE = (
    "<style>"
    f"text{{font-family:{charts.FONT};font-size:12px;fill:{FG}}}"
    f".m{{fill:{MU};font-size:11px}}.t{{font-weight:600;font-size:13px}}"
    f".e{{stroke:{MU};stroke-width:1.5;fill:none}}.h{{fill:{MU}}}"
    f".k{{stroke:{FG};stroke-width:1.2}}.g{{stroke:{RULE};stroke-width:1}}"
    f".fgl{{paint-order:stroke;stroke:{BG};stroke-width:3px}}.fgs{{stroke:{BG}}}.fgn{{stroke-width:1.4}}" + _KL +
    "@media (prefers-color-scheme: dark){"
    f"text{{fill:#e8eaed}}.m{{fill:#9aa3ad}}.e{{stroke:#9aa3ad}}.h{{fill:#9aa3ad}}.k{{stroke:#e8eaed}}.g{{stroke:#2a3036}}"
    f".fgs{{stroke:{DARK_BG}}}.fgl{{stroke:{DARK_BG}}}" + _KD + "}"
    "</style>"
)


def _open(title, width, height):
    label = html.escape(title, quote=True)
    return [f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" width="{width}" '
            f'height="{height}" role="img" aria-label="{label}">', STYLE]


def _tint(colour, pct=14):
    return f"color-mix(in srgb,{colour} {pct}%,{BG})"


def _lines(label):
    return label.split("<br/>")


def _w(label):
    return int(6.2 * max(len(s) for s in _lines(label))) + 20


def flow(title, nodes, edges, legend=True, note=None, gap=52):
    """`nodes` is [(id, label, col, row, kind)] (`<br/>` splits a label; kind is a KINDS key);
    `edges` is [(from, to, label)] or [(from, to, label, "dash")]. A node's box sits on a grid; an
    edge to a node on a later column or another row is a curve between the sides, an edge back to an
    earlier or the same column runs below the boxes. The width of a column is its widest label."""
    byid = {n[0]: n for n in nodes}
    cols = sorted({n[2] for n in nodes})
    rows = sorted({n[3] for n in nodes})
    colw = {c: max(_w(n[1]) for n in nodes if n[2] == c) for c in cols}
    rowh, nh = 62, 40
    gaps = {c: gap for c in cols}
    for e in edges:  # room for a forward edge's label between its two columns
        a, b = byid[e[0]], byid[e[1]]
        if len(e) > 2 and e[2] and b[2] > a[2]:
            gaps[a[2]] = max(gaps[a[2]], int(6.4 * len(e[2])) + 30)
    # The page shows a figure about 740 px wide, so a 12 px label reads at 12 px when the viewBox is about that wide:
    # a narrow flow spreads its columns and gaps (at most 1.7 times, then it is centred), a wide one is not squeezed.
    span = sum(colw.values()) + sum(gaps[c] for c in cols[:-1])
    f = max(1.0, min(1.7, (TARGET_W - 24) / span))
    colw = {c: round(v * f) for c, v in colw.items()}
    gaps = {c: round(v * f) for c, v in gaps.items()}
    xs, x = {}, 12
    for c in cols:
        xs[c] = x
        x += colw[c] + gaps[c]
    width = x - gaps[cols[-1]] + 12
    shift = max(0, (TARGET_W - width) // 2)
    for c in cols:
        xs[c] += shift
    width = max(width, TARGET_W)
    wrap = [e for e in edges if len(e) > 3 and e[3] == "wrap"]
    back = [e for e in edges if e not in wrap and byid[e[1]][2] <= byid[e[0]][2] and byid[e[1]][3] == byid[e[0]][3]]
    top = 34
    nback_h = 12 + 24 * len(back) if back else 6
    body = len(rows) * rowh
    height = top + body + nback_h + (26 if legend else 0) + (16 if note else 0)
    out = _open(title, width, height)
    out.append(f'<text class="t" x="12" y="16">{html.escape(title)}</text>')
    out.append('<defs><marker id="ar" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" '
               'orient="auto"><path d="M0,0L10,5L0,10z" class="h"/></marker></defs>')

    def box(n):
        i, label, c, r, kind = n
        colour, _, shape = KINDS[kind]
        w = colw[c]
        x0, y0 = xs[c], top + rows.index(r) * rowh + (rowh - nh) / 2
        cls = f"fgn fgn-{kind}"
        g = []
        if shape == "ask":
            cx, cy = x0 + w / 2, y0 + nh / 2
            g.append(f'<path d="M{x0 + 10},{y0}H{x0 + w - 10}L{x0 + w},{cy}L{x0 + w - 10},{y0 + nh}H{x0 + 10}'
                     f'L{x0},{cy}z" class="{cls}"/>')
        elif shape == "store":
            g.append(f'<rect x="{x0}" y="{y0}" width="{w}" height="{nh}" rx="16" class="{cls}"/>')
        else:
            g.append(f'<rect x="{x0}" y="{y0}" width="{w}" height="{nh}" rx="5" class="{cls}"/>')
        ls = _lines(label)
        for k, s in enumerate(ls):
            ty = y0 + nh / 2 + 4 + (k - (len(ls) - 1) / 2) * 14
            g.append(f'<text x="{x0 + w / 2}" y="{ty:.1f}" text-anchor="middle">{html.escape(s)}</text>')
        return g

    def anchors(n):
        i, label, c, r, kind = n
        x0, y0, w = xs[c], top + rows.index(r) * rowh + (rowh - nh) / 2, colw[c]
        return x0, y0, w

    nback = 0
    for e in edges:
        a, b = byid[e[0]], byid[e[1]]
        lab = e[2] if len(e) > 2 else ""
        dash = ' stroke-dasharray="5 4"' if len(e) > 3 and e[3] == "dash" else ""
        ax, ay, aw = anchors(a)
        bx, by, bw = anchors(b)
        if e in wrap:
            xr = max(xs[c] + colw[c] for c in cols) + 8
            ym = (ay + nh + by) / 2
            x1, y1 = ax + aw, ay + nh / 2
            out.append(f'<path class="e" d="M{x1},{y1}H{xr}V{ym}H{bx - 8}V{by + nh / 2}H{bx - 2}" '
                       f'marker-end="url(#ar)"/>')
        elif e in back:
            nback += 1
            yb = top + body + 12 + 24 * (nback - 1)
            x1, x2 = ax + aw / 2, bx + bw / 2
            out.append(f'<path class="e"{dash} d="M{x1},{ay + nh}V{yb}H{x2}V{by + nh + 2}" marker-end="url(#ar)"/>')
            if lab:
                out.append(f'<text class="m" x="{x1 + (x2 - x1) * 0.3}" y="{yb - 4}" text-anchor="middle">{html.escape(lab)}</text>')
        elif b[2] > a[2]:
            x1, y1, x2, y2 = ax + aw, ay + nh / 2, bx - 2, by + nh / 2
            mx = (x1 + x2) / 2
            out.append(f'<path class="e"{dash} d="M{x1},{y1}C{mx},{y1} {mx},{y2} {x2},{y2}" marker-end="url(#ar)"/>')
            if lab:
                out.append(f'<text class="m fgl" x="{x2 - 6}" y="{y2 - 6}" text-anchor="end">{html.escape(lab)}</text>')
        else:  # same column, another row: straight down or up
            cx = ax + aw / 2
            if by > ay:
                y1, y2 = ay + nh, by - 2
            else:
                y1, y2 = ay, by + nh + 2
            out.append(f'<path class="e"{dash} d="M{cx},{y1}V{y2}" marker-end="url(#ar)"/>')
            if lab:
                out.append(f'<text class="m" x="{cx + 6}" y="{(y1 + y2) / 2 + 4}">{html.escape(lab)}</text>')
    for n in nodes:
        out += box(n)
    if legend:
        used = []
        for n in nodes:
            if n[4] not in used and KINDS[n[4]][0]:
                used.append(n[4])
        lx, ly = 12, height - 8 - (16 if note else 0)
        for k in used:
            colour, what, _ = KINDS[k]
            out.append(f'<rect x="{lx}" y="{ly - 9}" width="10" height="10" rx="2" fill="{colour}"/>')
            out.append(f'<text class="m" x="{lx + 15}" y="{ly}">{html.escape(what)}</text>')
            lx += 15 + 6.4 * len(what) + 18
    if note:
        out.append(f'<text class="m" x="12" y="{height - 6}">{html.escape(note)}</text>')
    out.append("</svg>")
    return "".join(out)


def _rank_alpha(i, grey):
    """Past the seventh row the palette repeats, so those rows are drawn paler: no two rows share a look."""
    return 'opacity=".55"' if i >= len(PALETTE) and not grey else ""


def shares(title, unit, rows, other=None):
    """One stacked bar of the rows' shares, each in its own colour, and a keyed list under it with the
    label, the value and the share. `rows` is [(label, value)] largest first; `other` is a label for the
    remainder of 100 percent when the rows are a top few (a grey segment). Shares are of the rows' sum
    unless `other` is given, then of the sum plus the remainder passed as (label, value)."""
    rows = [(str(lab), v) for lab, v in rows]
    rest = None
    if other:
        rest = (str(other[0]), other[1])
    tot = sum(v for _, v in rows) + (rest[1] if rest else 0)
    left, plot_w = 12, TARGET_W - 24
    keyh = 20
    allrows = rows + ([rest] if rest else [])
    colw = (TARGET_W - 24) // 2
    nrow = (len(allrows) + 1) // 2
    height = 38 + 30 + nrow * keyh + 14
    width = left + plot_w + 12
    out = _open(title, width, height)
    out.append(f'<text class="t" x="12" y="16">{html.escape(title)}</text>')
    out.append(f'<text class="m" x="{width - 12}" y="16" text-anchor="end">{html.escape(unit)}, share of the total</text>')
    x = float(left)
    y, h = 28, 26
    for i, (lab, v) in enumerate(allrows):
        grey = rest is not None and i == len(allrows) - 1
        col = MU if grey else PALETTE[i % len(PALETTE)]
        w = plot_w * v / tot if tot else 0
        out.append(f'<rect class="fgs" x="{x:.1f}" y="{y}" width="{max(w, 1.5):.1f}" height="{h}" fill="{col}" '
                   f'{_rank_alpha(i, grey)} stroke-width="1.5"><title>{html.escape(lab)}: {charts.num(v)} {html.escape(unit)}'
                   f' ({100 * v / tot:.1f}%)</title></rect>')
        if w >= 44:
            out.append(f'<text x="{x + w / 2:.1f}" y="{y + 17}" text-anchor="middle" fill="#fff" '
                       f'style="fill:#fff;font-weight:700">{100 * v / tot:.0f}%</text>')
        x += w
    ky = y + h + 20
    for i, (lab, v) in enumerate(allrows):
        grey = rest is not None and i == len(allrows) - 1
        col = MU if grey else PALETTE[i % len(PALETTE)]
        cx = left + (i // nrow) * colw
        cy = ky + (i % nrow) * keyh
        out.append(f'<rect x="{cx}" y="{cy - 10}" width="10" height="10" rx="2" fill="{col}" '
                   f'{_rank_alpha(i, grey)}/>')
        out.append(f'<text x="{cx + 16}" y="{cy}">{html.escape(lab)}</text>')
        out.append(f'<text class="m" x="{cx + colw - 20}" y="{cy}" text-anchor="end">{100 * v / tot:.1f}%</text>')
    out.append("</svg>")
    return "".join(out)


def dumbbells(title, unit, rows, series, log=None, note=None, ratio=None):
    """`rows` is [(category, {series: value})]; `series` fixes the order, the colours and the legend.
    Each row is a rule between its series' dots (log scale when the spread is 20 times or more), every
    value printed beside its dot, and `ratio` ("last/first" or "first/last") prints the factor at the end."""
    values = [r[1].get(s) for r in rows for s in series]
    log = charts.use_log(values, log)
    left = max(120, int(7 * max(len(r[0]) for r in rows)) + 16)
    right, rowh = 190, 34
    plot_w = TARGET_W - left - right
    rows_h = len(rows) * rowh
    width = left + plot_w + right
    top = 54
    height = top + rows_h + 30 + (16 if note else 0)
    out = _open(title, width, height)
    out.append(f'<text class="t" x="12" y="16">{html.escape(title)}</text>')
    out.append(f'<text class="m" x="{width - 12}" y="16" text-anchor="end">'
               f'{html.escape(unit)}{", log scale" if log else ""}</text>')
    x = left
    for i, s in enumerate(series):
        out.append(f'<circle cx="{x + 5}" cy="{top - 22}" r="5" fill="{PALETTE[i]}"/>')
        out.append(f'<text x="{x + 15}" y="{top - 18}">{html.escape(s)}</text>')
        x += 15 + 7.2 * len(s) + 22
    to_x, ticks, _ = charts.scale(values, log, plot_w)
    for t in ticks:
        gx = left + to_x(t)
        out.append(f'<line class="g" x1="{gx:.1f}" y1="{top - 6}" x2="{gx:.1f}" y2="{top + rows_h}"/>')
        out.append(f'<text class="m" x="{gx:.1f}" y="{top + rows_h + 14}" text-anchor="middle" '
                   f'style="font-size:10.5px">{charts.short(t)}</text>')
    for i, (cat, vals) in enumerate(rows):
        cy = top + i * rowh + rowh / 2
        out.append(f'<text x="{left - 12}" y="{cy + 4}" text-anchor="end">{html.escape(cat)}</text>')
        pts = [(s, vals.get(s)) for s in series if vals.get(s) is not None]
        if len(pts) > 1:
            xa, xb = (left + to_x(v) for _, v in (min(pts, key=lambda p: p[1]), max(pts, key=lambda p: p[1])))
            out.append(f'<line x1="{xa:.1f}" y1="{cy}" x2="{xb:.1f}" y2="{cy}" stroke="{MU}" stroke-width="2.5" '
                       f'stroke-linecap="round" opacity=".55"/>')
        for j, s in enumerate(series):
            v = vals.get(s)
            if v is None:
                continue
            px = left + to_x(v)
            out.append(f'<circle cx="{px:.1f}" cy="{cy}" r="6" class="fgs" fill="{PALETTE[j]}" stroke-width="1.5">'
                       f'<title>{html.escape(cat)}, {html.escape(s)}: {charts.num(v)} {html.escape(unit)}</title></circle>')
        # values to the right of the plot, one line per series, a dot in the series' colour before each
        vx = left + plot_w + 14
        shown = [(j, vals[s]) for j, s in enumerate(series) if vals.get(s) is not None]
        for k, (j, v) in enumerate(shown):
            ty = cy + 4 + (k - (len(shown) - 1) / 2) * 13
            out.append(f'<circle cx="{vx + 4}" cy="{ty - 4:.1f}" r="3" fill="{PALETTE[j]}"/>')
            out.append(f'<text class="m" x="{vx + 12}" y="{ty:.1f}" '
                       f'style="font-family:{charts.MONO};font-size:10.5px">{charts.num(v)}</text>')
        if ratio and all(vals.get(s) for s in (series[0], series[-1])):
            a, b = vals[series[0]], vals[series[-1]]
            f = b / a if ratio == "last/first" else a / b
            out.append(f'<text class="m" x="{width - 10}" y="{cy + 4}" text-anchor="end" '
                       f'style="font-weight:600">{f:.1f}x</text>')
    if note:
        out.append(f'<text class="m" x="12" y="{height - 6}">{html.escape(note)}</text>')
    out.append("</svg>")
    return "".join(out)
