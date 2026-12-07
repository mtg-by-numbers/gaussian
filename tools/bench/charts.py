#!/usr/bin/env python3
"""SVG charts for the benchmark pages: one colour per engine, direct labels, log scales.

The pages are generated (tools/bench/page.py); a chart is a small SVG file under
docs/bench/img/ that the markdown references as an image. The site inlines it
and themes it with the page's tokens (tools/spike/site.py `inline_svg`); on its
own (GitHub's file view) it follows the reader's colour scheme.

  from charts import delta_bars, engine_bars, grouped_bars, trend
  svg = engine_bars("One decision, everyone passes", "instructions",
                    [("gaussian", 15982), ("dirac", 17823), ("gorge", 149243)])
  svg = delta_bars("Moved since the previous baseline", [("search_mark@4", -29.8), ("derive_full@8", 2.5)])

Rules the charts keep (docs/README.md rule on charts; dataviz practice):
- An engine has ONE colour everywhere. It is never the only cue: the name is
  printed beside its bar and every value is printed in text ink.
- Bars are horizontal and thin, so names and numbers read left to right.
- A log scale is used when the largest value is 20 or more times the smallest
  positive one, and the chart says so; bars on a log scale start at the axis
  minimum, so length reads as orders of magnitude, not as a ratio of areas.
- Numbers carry thousands separators; axis ticks are 1, 10, 100 ... or round steps.
- A change is never colour alone: a bar's sign and its side of the zero line say the same thing.
"""
import html
import math

# One fixed colour per engine, the same in light and dark (validated against
# both surfaces: lightness band, chroma, colour-vision separation; slot 4 is
# under 3:1 on the light surface, which the printed names and values relieve).
ENGINES = {
    "gaussian": "#338ced",
    "dirac": "#e76624",
    "gorge": "#009a7c",
}
SPARE = ["#d28e05", "#e24d8b"]  # the next reference engines, in this order

# The two directions of a change (delta_bars): a colour each, never the only cue (the sign and the
# side of the zero line say the same thing). Distinct from every engine colour, so no bar reads as a
# third engine.
WORSE = "#b93a54"   # more instructions than the previous baseline
BETTER = "#2f8f6f"  # fewer instructions

FONT = "ui-sans-serif,system-ui,-apple-system,'Segoe UI',sans-serif"
MONO = "ui-monospace,SFMono-Regular,Menlo,monospace"
STYLE = (
    "<style>"
    f".gxt{{font:600 13px {FONT};fill:var(--svg-fg,#1c2128)}}"
    f".gxn{{font:12px {FONT};fill:var(--svg-fg,#1c2128)}}"
    f".gxv{{font:12px {MONO};fill:var(--svg-fg,#1c2128)}}"
    f".gxm{{font:11px {FONT};fill:var(--svg-muted,#5d6570)}}"
    f".gxa{{font:10.5px {MONO};fill:var(--svg-muted,#5d6570)}}"
    ".gxg{stroke:var(--svg-rule,#dedbd4);stroke-width:1}"
    ".gxb{stroke:var(--svg-muted,#5d6570);stroke-width:1}"
    "@media (prefers-color-scheme: dark){"
    ".gxt,.gxn,.gxv{fill:#e8eaed}.gxm,.gxa{fill:#9aa3ad}.gxg{stroke:#2a3036}.gxb{stroke:#9aa3ad}}"
    "</style>"
)


def colour(engine, extra=None):
    """The engine's colour; unknown engines take the spare slots in the order met."""
    if engine in ENGINES:
        return ENGINES[engine]
    # "gaussian mark", "dirac NoElide": one engine measured one way keeps its engine's colour
    head = engine.split(" ", 1)[0]
    if head in ENGINES:
        return ENGINES[head]
    extra = extra if extra is not None else []
    if engine not in extra:
        extra.append(engine)
    return SPARE[extra.index(engine) % len(SPARE)]


def num(v):
    """A value as printed: thousands separators; one decimal under 100 when it has one."""
    if v is None:
        return "n/a"
    if abs(v) < 100 and v != int(v):
        return f"{v:,.1f}"
    return f"{int(round(v)):,}"


def short(v):
    """An axis tick: 1, 10, 500, 2k, 1.5M."""
    for div, suf in ((1e9, "G"), (1e6, "M"), (1e3, "k")):
        if abs(v) >= div:
            s = f"{v / div:.1f}".rstrip("0").rstrip(".")
            return s + suf
    return f"{v:g}"


def use_log(values, log):
    """Whether to draw a log scale: asked for, or the spread is 20 times or more."""
    pos = [v for v in values if v and v > 0]
    if log is not None:
        return bool(log) and bool(pos)
    return bool(pos) and len(pos) == len([v for v in values if v is not None]) and max(pos) / min(pos) >= 20


def scale(values, log, width):
    """(to_x, ticks, lo): maps a value to a bar length in 0..width."""
    pos = [v for v in values if v is not None and v > 0]
    top = max(pos) if pos else 1.0
    if log:
        lo = 10 ** math.floor(math.log10(min(pos)))
        hi = 10 ** math.ceil(math.log10(top))
        if hi == lo:
            hi = lo * 10
        span = math.log10(hi) - math.log10(lo)
        ticks = [10 ** e for e in range(int(math.log10(lo)), int(math.log10(hi)) + 1)]

        def to_x(v):
            if v is None or v <= 0:
                return 0.0
            return (math.log10(v) - math.log10(lo)) / span * width
        return to_x, ticks, lo
    # the largest round step (1, 2 or 5 times a power of ten) that still gives
    # three or more intervals, so the axis ends close to the longest bar
    mag = 10 ** math.floor(math.log10(top))
    step = mag / 10
    for m in (10, 5, 2, 1, 0.5, 0.2, 0.1):
        if top / (mag * m) >= 3:
            step = mag * m
            break
    hi = math.ceil(top / step - 1e-9) * step
    ticks = [i * step for i in range(int(round(hi / step)) + 1)]
    return (lambda v: 0.0 if not v or v < 0 else v / hi * width), ticks, 0


def _frame(title, unit, log, rows_h, left, plot_w, right, note):
    """Opening tags, title, and the y of the first row."""
    top = 38
    height = top + rows_h + 30 + (16 if note else 0)
    width = left + plot_w + right
    label = html.escape(title, quote=True)
    out = [f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" width="{width}" '
           f'height="{height}" role="img" aria-label="{label}">', STYLE,
           f'<text class="gxt" x="0" y="15">{html.escape(title)}</text>']
    sub = unit + (", log scale" if log else "")
    out.append(f'<text class="gxm" x="{width}" y="15" text-anchor="end">{html.escape(sub)}</text>')
    return out, top, height, width


def _axis(out, to_x, ticks, left, top, rows_h):
    """Grid lines and tick labels under the rows."""
    for t in ticks:
        x = left + to_x(t)
        out.append(f'<line class="gxg" x1="{x:.1f}" y1="{top - 4}" x2="{x:.1f}" y2="{top + rows_h}"/>')
        out.append(f'<text class="gxa" x="{x:.1f}" y="{top + rows_h + 14}" text-anchor="middle">{short(t)}</text>')
    out.append(f'<line class="gxb" x1="{left}" y1="{top - 4}" x2="{left}" y2="{top + rows_h}"/>')


def _bar(x, y, w, h, fill, tip):
    """A bar with its data end rounded and a hover title."""
    w = max(w, 2.0)
    r = min(3.0, h / 2, w)
    d = (f"M{x:.1f},{y:.1f}h{w - r:.1f}a{r},{r} 0 0 1 {r},{r}v{h - 2 * r:.1f}"
         f"a{r},{r} 0 0 1 -{r},{r}h-{w - r:.1f}z")
    return f'<path d="{d}" fill="{fill}"><title>{html.escape(tip)}</title></path>'


def _bar_left(x, y, w, h, fill, tip):
    """`_bar` mirrored: the data end (its left) rounded, its anchor end square."""
    w = max(w, 2.0)
    r = min(3.0, h / 2, w)
    d = (f"M{x + w:.1f},{y:.1f}h-{w - r:.1f}a{r},{r} 0 0 0 -{r},{r}v{h - 2 * r:.1f}"
         f"a{r},{r} 0 0 0 {r},{r}h{w - r:.1f}z")
    return f'<path d="{d}" fill="{fill}"><title>{html.escape(tip)}</title></path>'


def engine_bars(title, unit, rows, log=None, note=None, best="low", ratios=True):
    """One bar per engine. `rows` is [(engine, value)] or [(engine, value, label)];
    a value of None draws no bar and prints its label ("to be measured").
    `best` is "low" or "high": the ratio printed beside each value is against the best.
    `ratios=False` prints each value alone, and every bar takes gaussian's colour: the rows are then
    one series (a workload's symbols, say), not engines, so no two rows are compared as engines."""
    rows = [(r[0], r[1], r[2] if len(r) > 2 else None) for r in rows]
    values = [v for _, v, _ in rows]
    log = use_log(values, log)
    left, plot_w, right, bar_h, gap = 96, 420, 190, 16, 12
    # room for the longest row label (about 7 px a character at the label size), so none is cut off
    left = max(left, int(7 * max((len(r[0]) for r in rows), default=0)) + 16)
    rows_h = len(rows) * (bar_h + gap)
    out, top, _, _ = _frame(title, unit, log, rows_h, left, plot_w, right, note)
    to_x, ticks, _ = scale(values, log, plot_w)
    _axis(out, to_x, ticks, left, top, rows_h)
    pos = [v for v in values if v is not None and v > 0]
    ref = (min(pos) if best == "low" else max(pos)) if pos else None
    # with a zero among the values there is no ratio to print: zero is simply best
    zero = ratios and best == "low" and any(v == 0 for v in values)
    extra = []
    for i, (eng, v, lab) in enumerate(rows):
        y = top + i * (bar_h + gap) + gap / 2
        out.append(f'<text class="gxn" x="{left - 10}" y="{y + bar_h - 4}" text-anchor="end">{html.escape(eng)}</text>')
        if v is None:
            out.append(f'<text class="gxm" x="{left + 6}" y="{y + bar_h - 4}">{html.escape(lab or "to be measured")}</text>')
            continue
        w = to_x(v)
        txt = num(v)
        if zero:
            txt += "  best" if v == 0 else ""
        elif ratios and ref and v > 0 and len(pos) > 1:
            ratio = v / ref if best == "low" else ref / v
            txt += "  best" if abs(ratio - 1) < 0.005 else f"  {ratio:.1f}x"
        if lab:
            txt += "  " + lab
        # a single series is one colour: its rows are symbols, not engines
        out.append(_bar(left, y, w, bar_h, colour(eng, extra) if ratios else ENGINES["gaussian"],
                        f"{eng}: {num(v)} {unit}"))
        out.append(f'<text class="gxv" x="{left + max(w, 2) + 8:.1f}" y="{y + bar_h - 4}">{html.escape(txt)}</text>')
    if note:
        out.append(f'<text class="gxm" x="0" y="{top + rows_h + 34}">{html.escape(note)}</text>')
    out.append("</svg>")
    return "".join(out)


def grouped_bars(title, unit, groups, engines, log=None, note=None, palette=None):
    """Several engines per category (stages of a path, benches, seat counts).
    `groups` is [(category, {engine: value})]; `engines` fixes the order and the legend; `palette`
    ({name: colour}) colours series that are not engines (the policies of docs/policy-cost.md)."""
    values = [g[1].get(e) for g in groups for e in engines]
    log = use_log(values, log)
    left, plot_w, right, bar_h, inner, gap = 190, 380, 130, 11, 3, 14
    block = len(engines) * (bar_h + inner) - inner
    rows_h = len(groups) * (block + gap)
    out, top, _, width = _frame(title, unit, log, rows_h + 22, left, plot_w, right, note)
    # legend: a swatch and the engine's name, in text ink
    x = left
    extra = []
    for e in engines:
        out.append(f'<rect x="{x}" y="{top - 14}" width="10" height="10" rx="2" fill="{(palette or {}).get(e) or colour(e, extra)}"/>')
        out.append(f'<text class="gxn" x="{x + 15}" y="{top - 5}">{html.escape(e)}</text>')
        x += 15 + 7.2 * len(e) + 18
    top += 22
    to_x, ticks, _ = scale(values, log, plot_w)
    _axis(out, to_x, ticks, left, top, rows_h)
    for gi, (cat, vals) in enumerate(groups):
        y0 = top + gi * (block + gap) + gap / 2
        out.append(f'<text class="gxn" x="{left - 10}" y="{y0 + block / 2 + 4:.1f}" text-anchor="end">{html.escape(cat)}</text>')
        for ei, e in enumerate(engines):
            v = vals.get(e)
            y = y0 + ei * (bar_h + inner)
            if v is None:
                out.append(f'<text class="gxm" x="{left + 6}" y="{y + bar_h - 2}">none</text>')
                continue
            w = to_x(v)
            out.append(_bar(left, y, w, bar_h, (palette or {}).get(e) or colour(e, extra), f"{cat}, {e}: {num(v)} {unit}"))
            out.append(f'<text class="gxv" x="{left + max(w, 2) + 6:.1f}" y="{y + bar_h - 1}">{num(v)}</text>')
    if note:
        out.append(f'<text class="gxm" x="0" y="{top + rows_h + 34}">{html.escape(note)}</text>')
    out.append("</svg>")
    return "".join(out)


def trend(title, unit, labels, series, log=None, note=None):
    """Lines over ordered points (baselines, depths). `series` is {name: [values]};
    a series takes the colour of the engine its first word names, anything else gaussian's."""
    values = [v for vs in series.values() for v in vs]
    log = use_log(values, log)
    left, plot_w, plot_h = 64, 470, 170
    # room for the longest end label: its name, a space and its value, in the 12 px label font
    # (about 0.6 em a character), after the 10 px gap from the line end; 150 at the least
    last_vals = [[v for v in vs if v is not None][-1:] for vs in series.values()]
    longest = max((len(f"{name} {num(v[0])}") for (name, _), v in zip(series.items(), last_vals) if v), default=0)
    right = max(150, 10 + math.ceil(0.6 * 12 * longest) + 6)
    top, height = 38, 38 + plot_h + 44 + (16 if note else 0)
    width = left + plot_w + right
    label = html.escape(title, quote=True)
    out = [f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" width="{width}" '
           f'height="{height}" role="img" aria-label="{label}">', STYLE,
           f'<text class="gxt" x="0" y="15">{html.escape(title)}</text>',
           f'<text class="gxm" x="{width}" y="15" text-anchor="end">'
           f'{html.escape(unit + (", log scale" if log else ""))}</text>']
    to_y_len, ticks, _ = scale(values, log, plot_h)
    for t in ticks:
        y = top + plot_h - to_y_len(t)
        out.append(f'<line class="gxg" x1="{left}" y1="{y:.1f}" x2="{left + plot_w}" y2="{y:.1f}"/>')
        out.append(f'<text class="gxa" x="{left - 6}" y="{y + 3.5:.1f}" text-anchor="end">{short(t)}</text>')
    n = max(len(labels), 2)
    xs = [left + i * plot_w / (n - 1) for i in range(len(labels))]
    shown, edge = [], None
    for x, lab in reversed(list(zip(xs, labels))):  # the newest label stays; older ones that would touch it drop
        if lab is not None and str(lab) != "" and (edge is None or edge - x >= 62):
            shown.append((x, lab))
            edge = x
    for x, lab in reversed(shown):  # written left to right
        out.append(f'<text class="gxa" x="{x:.1f}" y="{top + plot_h + 20}" text-anchor="middle">{html.escape(str(lab))}</text>')
    extra = []
    ends = []
    dashes = {}
    for name, vs in series.items():
        # a series takes the colour of the engine its first word names ("dirac fork" is
        # dirac's); a series that names no engine keeps gaussian's. Series of one colour
        # are told apart by a dash pattern, counted per colour, and by the label at the end
        head = name.split(" ", 1)[0]
        col = colour(head, extra) if head in ENGINES else ENGINES["gaussian"]
        k = dashes.get(col, 0)
        dashes[col] = k + 1
        dash = ("", ' stroke-dasharray="6 4"', ' stroke-dasharray="2 4"')[k % 3]
        pts = [(x, top + plot_h - to_y_len(v)) for x, v in zip(xs, vs) if v is not None]
        if not pts:
            continue
        path = "M" + "L".join(f"{x:.1f},{y:.1f}" for x, y in pts)
        out.append(f'<path d="{path}" fill="none" stroke="{col}" stroke-width="2" stroke-linejoin="round"{dash}/>')
        for (x, y), v in zip(pts, [v for v in vs if v is not None]):
            out.append(f'<circle cx="{x:.1f}" cy="{y:.1f}" r="4" fill="{col}" stroke="var(--svg-bg,#ffffff)" '
                       f'stroke-width="2"><title>{html.escape(name)}: {num(v)} {html.escape(unit)}</title></circle>')
        ends.append((pts[-1][1], name, [v for v in vs if v is not None][-1]))
    # direct labels at the line ends, pushed apart so they never overlap
    ends.sort()
    last = -1e9
    for y, name, v in ends:
        y = max(y, last + 14)
        last = y
        out.append(f'<text class="gxn" x="{left + plot_w + 10}" y="{y + 4:.1f}">{html.escape(name)} '
                   f'<tspan class="gxv">{num(v)}</tspan></text>')
    if note:
        out.append(f'<text class="gxm" x="0" y="{top + plot_h + 38}">{html.escape(note)}</text>')
    out.append("</svg>")
    return "".join(out)


def delta_bars(title, rows, note=None):
    """Bars diverging from a zero line: `rows` is [(label, percent)]. A positive value (more
    instructions than the previous baseline, so worse) grows to the right in WORSE's colour, a negative
    one to the left in BETTER's; both print their value with its sign and one decimal, so colour is
    never the only cue. Labels sit right-aligned in the left column."""
    rows = [(str(lab), v) for lab, v in (rows or [])]
    left, plot_w, right, bar_h, gap, legend = 120, 470, 24, 14, 12, 22
    # room for the longest row label (about 7 px a character at the label size), so none is cut off
    left = max(left, int(7 * max((len(lab) for lab, _ in rows), default=0)) + 16)
    half = plot_w / 2
    room = 56  # beyond a bar's data end: its printed value, about 7 px a character
    rows_h = len(rows) * (bar_h + gap)
    out, top, _, _ = _frame(title, "change", False, rows_h + legend, left, plot_w, right, note)
    # legend: a swatch and the words for each direction, in text ink
    out.append(f'<rect x="{left}" y="{top - 14}" width="10" height="10" rx="2" fill="{WORSE}"/>')
    out.append(f'<text class="gxn" x="{left + 15}" y="{top - 5}">more instructions (worse)</text>')
    out.append(f'<rect x="{left + 200}" y="{top - 14}" width="10" height="10" rx="2" fill="{BETTER}"/>')
    out.append(f'<text class="gxn" x="{left + 215}" y="{top - 5}">fewer instructions (better)</text>')
    top += legend
    zero = left + half
    to_x, ticks, _ = scale([abs(v) for _, v in rows] or [0.0], False, half - room)
    for t in ticks:
        if not t:
            continue  # the zero line is drawn on its own, heavier
        for x in (zero - to_x(t), zero + to_x(t)):
            out.append(f'<line class="gxg" x1="{x:.1f}" y1="{top - 4}" x2="{x:.1f}" y2="{top + rows_h}"/>')
            out.append(f'<text class="gxa" x="{x:.1f}" y="{top + rows_h + 14}" text-anchor="middle">{short(t)}</text>')
    out.append(f'<text class="gxa" x="{zero:.1f}" y="{top + rows_h + 14}" text-anchor="middle">0</text>')
    out.append(f'<line class="gxb" x1="{zero:.1f}" y1="{top - 4}" x2="{zero:.1f}" y2="{top + rows_h}"/>')
    for i, (lab, v) in enumerate(rows):
        y = top + i * (bar_h + gap) + gap / 2
        out.append(f'<text class="gxn" x="{left - 10}" y="{y + bar_h - 3}" text-anchor="end">{html.escape(lab)}</text>')
        w = to_x(abs(v))
        text = f"{v:+.1f}%"
        if v >= 0:
            out.append(_bar(zero, y, w, bar_h, WORSE, f"{lab}: {text} more instructions"))
            out.append(f'<text class="gxv" x="{zero + max(w, 2) + 8:.1f}" y="{y + bar_h - 3}">{html.escape(text)}</text>')
        else:
            out.append(_bar_left(zero - w, y, w, bar_h, BETTER, f"{lab}: {text} more instructions"))
            out.append(f'<text class="gxv" x="{zero - max(w, 2) - 8:.1f}" y="{y + bar_h - 3}" '
                       f'text-anchor="end">{html.escape(text)}</text>')
    if note:
        out.append(f'<text class="gxm" x="0" y="{top + rows_h + 34}">{html.escape(note)}</text>')
    out.append("</svg>")
    return "".join(out)


if __name__ == "__main__":
    import sys
    demo = engine_bars("One decision in a game where everyone passes", "instructions",
                       [("gaussian", 15982), ("dirac", 17823), ("gorge", 149243)])
    sys.stdout.write(demo + "\n")
