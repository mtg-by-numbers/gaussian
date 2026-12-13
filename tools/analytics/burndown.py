"""The burndown figure of the compliance page: the open rule ids by day, partial and not-impl stacked,
with the proven line over them (#4807). Standard library only; `svg(points, mark)` returns the text.

A point is (day "YYYY-MM-DD", {"proven": n|None, "partial": n|None, "not_impl": n|None}); a day with no
partial or not-impl leaves a gap in the stack, never a zero. The look is that of the other figures in
docs/img: the same type, the same rule colour and the same dark-mode rules, in colour.
"""
from datetime import date

W, H = 684, 268
X0, X1, Y0, Y1 = 64, 534, 208.0, 38.0  # plot box: left, right, baseline, top
STYLE = (
    ".gxt{font:600 13px ui-sans-serif,system-ui,-apple-system,'Segoe UI',sans-serif;fill:var(--svg-fg,#1c2128)}"
    ".gxn{font:12px ui-sans-serif,system-ui,-apple-system,'Segoe UI',sans-serif;fill:var(--svg-fg,#1c2128)}"
    ".gxm{font:11px ui-sans-serif,system-ui,-apple-system,'Segoe UI',sans-serif;fill:var(--svg-muted,#5d6570)}"
    ".gxa{font:10.5px ui-sans-serif,system-ui,-apple-system,'Segoe UI',sans-serif;fill:var(--svg-muted,#5d6570)}"
    ".gxg{stroke:var(--svg-rule,#dedbd4);stroke-width:1}"
    ".gxk{stroke:var(--svg-muted,#5d6570);stroke-width:1.2;stroke-dasharray:4 3}"
    ".gxp{fill:#b07d00;fill-opacity:.55;stroke:#b07d00;stroke-width:1.2}"
    ".gxo{fill:#c9432c;fill-opacity:.45;stroke:#c9432c;stroke-width:1.2}"
    ".gxl{fill:none;stroke:#1f8a4c;stroke-width:2.2;stroke-linejoin:round;stroke-linecap:round}"
    ".gxd{fill:#1f8a4c;stroke:var(--svg-bg,#ffffff);stroke-width:2}"
    "@media (prefers-color-scheme: dark){.gxt,.gxn{fill:#e8eaed}.gxm,.gxa{fill:#9aa3ad}.gxg{stroke:#2a3036}"
    ".gxk{stroke:#9aa3ad}.gxp{fill:#d9a62e;stroke:#d9a62e}.gxo{fill:#e5705a;stroke:#e5705a}"
    ".gxl{stroke:#4fc07f}.gxd{fill:#4fc07f;stroke:#14181c}}"
)


def num(n):
    return f"{n:,}"


def nice_max(top):
    """The axis top and its step: a round number over `top`, in four steps or so."""
    step = 1
    while step * 4 < top:
        step *= 10
    for m in (1, 2, 2.5, 5, 10):
        if step * m * 4 >= top:
            return int(step * m * 4), int(step * m)
    return int(step * 40), int(step * 10)


def svg(points, mark=None):
    """The figure. `mark` is (day, text): a dashed rule at that day, drawn when the day is inside the range."""
    pts = [(date.fromisoformat(d), v) for d, v in points]
    if not pts:
        return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H}" width="{W}" height="{H}" role="img" '
                f'aria-label="Open rule ids by day"><style>{STYLE}</style><text class="gxt" x="0" y="15">Open rule ids by day</text>'
                f'<text class="gxm" x="299" y="127" text-anchor="middle">no data yet</text></svg>')
    d0, d1 = pts[0][0], pts[-1][0]
    span = max((d1 - d0).days, 1)
    x = lambda d: X0 + (X1 - X0) * (d - d0).days / span  # noqa: E731
    open_ = [(d, v["not_impl"], v["partial"]) for d, v in pts if v.get("not_impl") is not None and v.get("partial") is not None]
    proven = [(d, v["proven"]) for d, v in pts if v.get("proven") is not None]
    top, step = nice_max(max([n + p for _, n, p in open_] + [p for _, p in proven] + [1]))
    y = lambda n: Y0 - (Y0 - Y1) * n / top  # noqa: E731
    out = [f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H}" width="{W}" height="{H}" role="img" '
           f'aria-label="Open rule ids by day, partial and not-impl, with the proven line"><style>{STYLE}</style>',
           '<text class="gxt" x="0" y="15">Open rule ids by day</text><text class="gxm" x="684" y="15" text-anchor="end">rule ids</text>']
    for v in range(0, top + 1, step):
        out.append(f'<line class="gxg" x1="{X0}" y1="{y(v):.1f}" x2="{X1}" y2="{y(v):.1f}"/>'
                   f'<text class="gxa" x="{X0 - 6}" y="{y(v) + 3.5:.1f}" text-anchor="end">{num(v)}</text>')
    shown = {d: None for d, _ in pts}
    for i, d in enumerate(shown):
        if len(shown) <= 8 or i % ((len(shown) + 7) // 8) == 0 or d == d1:
            out.append(f'<text class="gxa" x="{x(d):.1f}" y="228" text-anchor="middle">{d.isoformat()[5:]}</text>')
    if open_:
        low = [(x(d), y(n)) for d, n, _ in open_]
        high = [(x(d), y(n + p)) for d, n, p in open_]
        base = [(x(d), Y0) for d, _, _ in open_]
        poly = lambda cls, top_, bot: ('<polygon class="%s" points="%s"/>' % (  # noqa: E731
            cls, " ".join(f"{a:.1f},{b:.1f}" for a, b in top_ + bot[::-1])))
        out.append(poly("gxo", low, base))
        out.append(poly("gxp", high, low))
        for d, n, p in open_:
            out.append(f'<circle cx="{x(d):.1f}" cy="{y(n):.1f}" r="8" fill="none" pointer-events="all"><title>{d.isoformat()}'
                       f' not-impl: {num(n)} rule ids; partial: {num(p)} rule ids</title></circle>')
    if len(proven) > 1:
        out.append('<polyline class="gxl" points="%s"/>' % " ".join(f"{x(d):.1f},{y(n):.1f}" for d, n in proven))
    for d, n in proven:
        out.append(f'<circle class="gxd" cx="{x(d):.1f}" cy="{y(n):.1f}" r="4"><title>{d.isoformat()} proven: {num(n)} rule ids</title></circle>')
    if mark and d0 <= date.fromisoformat(mark[0]) <= d1:
        mx = x(date.fromisoformat(mark[0]))
        out.append(f'<line class="gxk" x1="{mx:.1f}" y1="{Y1 - 8}" x2="{mx:.1f}" y2="{Y0}"/>'
                   f'<text class="gxm" x="{mx - 4:.1f}" y="{Y1 - 1}" text-anchor="end">{mark[0]}: {mark[1]}</text>')
    labels = []  # (wanted y, text), the newest day of each series, spread so that none overlaps
    if open_:
        d, n, p = open_[-1]
        labels += [(y(n + p), f"partial <tspan font-weight=\"600\">{num(p)}</tspan>"),
                   (y(n / 2), f"not-impl <tspan font-weight=\"600\">{num(n)}</tspan>")]
    if proven:
        labels.append((y(proven[-1][1]), f"proven <tspan font-weight=\"600\">{num(proven[-1][1])}</tspan>"))
    last = -99.0
    for want, text in sorted(labels):
        ly = max(want + 4, last + 15)
        last = ly
        out.append(f'<text class="gxn" x="544" y="{ly:.1f}">{text}</text>')
    out.append('<text class="gxm" x="0" y="246">open ids: partial and not-impl, stacked; proven: the line. Drawn between the days that were measured.</text></svg>')
    return "".join(out)
