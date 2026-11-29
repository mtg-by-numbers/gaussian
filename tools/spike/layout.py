#!/usr/bin/env python3
"""Render record layouts and memory maps from TOML specs to SVG.

  python3 tools/spike/layout.py            # every docs/hld/layouts/*.toml -> docs/hld/img/*.svg
  python3 tools/spike/layout.py --check    # exit 1 if any SVG is missing or stale

A spec holds either a [record] (a byte grid, 8 bytes per row, like an RFC packet
diagram) or a [map] (proportional bars of a buffer's regions). Docs embed the SVG
with ![alt](img/<name>.svg). Field kinds pick the colour; the legend lists them.
"""
import glob, html, os, re, sys, textwrap, tomllib

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
SPECS = os.path.join(ROOT, "docs/hld/layouts")
OUT = os.path.join(ROOT, "docs/hld/img")

KINDS = {  # kind: (light fill, dark fill, legend)
    "identity": ("#dbe6fb", "#22345a", "identity"),
    "zone": ("#d9efe6", "#1d3d33", "zone and order"),
    "status": ("#f6e7c8", "#4a3a1a", "status"),
    "counters": ("#f3dcd0", "#4d2c1f", "counters and damage"),
    "stack": ("#e7dcf6", "#352a4f", "stack and choices"),
    "link": ("#d6eef3", "#1c3f47", "links"),
    "chars": ("#e3e8d2", "#363d22", "characteristics"),
    "control": ("#efd8e3", "#47243a", "control and pending"),
    "effects": ("#dde3f0", "#2b3346", "effects"),
    "seats": ("#ece5da", "#3c352b", "seats and header"),
    "index": ("#f1e3d3", "#45331f", "indexes"),
    "dirty": ("#e1e1e1", "#333840", "dirty and generations"),
    "reserve": ("#f5f6f8", "#1a1f27", "reserve"),
    "objects": ("#cddcf8", "#24375d", "objects and zones"),
    "effectsg": ("#d3ecc4", "#28401f", "characteristics and effects"),
    "procedure": ("#e2d5f8", "#3a2b57", "procedure: stack, choices, control, pending, combat"),
    "seatsg": ("#fae0ab", "#4d3b14", "seats and header"),
    "indexes": ("#f8cfbf", "#55291c", "indexes and caches"),
    "book": ("#dedfe3", "#383d46", "dirty bits and generations"),
}

STYLE = """<style>
.lt{font:600 12px ui-monospace,SFMono-Regular,Menlo,monospace;fill:var(--svg-fg,#18202b)}
.ls{font:11px ui-monospace,SFMono-Regular,Menlo,monospace;fill:var(--svg-muted,#5a6474)}
.lty{font:500 11px ui-monospace,SFMono-Regular,Menlo,monospace;fill:var(--svg-type,#1f5fbf)}
.lh{font:600 13px system-ui,-apple-system,"Segoe UI",sans-serif;fill:var(--svg-fg,#18202b)}
.le{stroke:var(--svg-rule,#9aa3b0);stroke-width:1}
.lg{stroke:var(--svg-rule,#9aa3b0);stroke-width:1;stroke-dasharray:3 3}
.ltg{stroke:var(--svg-accent,#c0392b);stroke-width:1.5;stroke-dasharray:6 4}
.lta{font:600 11px system-ui,sans-serif;fill:var(--svg-accent,#c0392b)}
.lbg{fill:var(--svg-bg,#ffffff)}
%s
@media (prefers-color-scheme: dark){
.lt,.lh{fill:var(--svg-fg,#e3e7ee)}.lty{fill:var(--svg-type,#7fb0ff)}.ls{fill:var(--svg-muted,#9aa4b4)}.le,.lg{stroke:var(--svg-rule,#4a5260)}
.lbg{fill:var(--svg-bg,#171c24)}.ltg{stroke:var(--svg-accent,#ff8f7a)}.lta{fill:var(--svg-accent,#ff8f7a)}
%s}
</style>"""


def kind_css():
    light = "\n".join(f".lk-{k}{{fill:var(--svg-k-{k},{v[0]})}}" for k, v in KINDS.items())
    dark = "\n".join(f".lk-{k}{{fill:var(--svg-k-{k}-d,{v[1]})}}" for k, v in KINDS.items())
    return STYLE % (light, dark)


def esc(s):
    return html.escape(str(s), quote=True)


def text_fits(s, px, char=7.2):
    return len(s) * char <= px - 6


def legend(kinds, x, y, width):
    out, cx, cy = [], x, y
    for k in kinds:
        label = KINDS[k][2]
        w = 18 + len(label) * 6.6 + 18
        if cx + w > x + width:
            cx, cy = x, cy + 20
        out.append(f'<rect class="lk-{k} le" x="{cx}" y="{cy}" width="12" height="12" rx="2"/>'
                   f'<text class="ls" x="{cx + 17}" y="{cy + 10}">{esc(label)}</text>')
        cx += w
    return out, cy + 20


def record_svg(spec):
    r = spec["record"]
    per = r.get("width", 8)
    cw, rh, gx, top = 84, 46, 52, 54
    fields, bit = [], 0  # offsets in bits
    for f in r["fields"]:
        nbits = f.get("bits", 8 * f.get("bytes", 0))
        fields.append(dict(f, off=bit, nbits=nbits))
        bit += nbits
    size = r["size"]
    for f in fields:  # natural alignment: Rust #[repr(C)] would pad a misaligned field
        nb = f.get("bytes", 0)
        typ = f.get("type", "")
        if nb >= 2 and "bits" not in f:
            m = re.search(r"\b([iu])(8|16|32|64)\b|\bObjRef\b|\bf(32|64)\b", typ)
            if m:
                align = 2 if m.group(0) == "ObjRef" else int(m.group(2) or m.group(3)) // 8
            elif "[" in f["name"] or nb not in (2, 4, 8):
                align = 1  # byte arrays and untyped multi-byte blobs
            else:
                align = nb
            if f["off"] % (8 * align):
                sys.exit(f"{r['name']}: field {f['name']} ({nb} bytes) at byte {f['off'] // 8} is not {align}-byte aligned")
    if bit != size * 8:
        sys.exit(f"{r['name']}: fields total {bit / 8} bytes, size says {size}")
    rows = (size + per - 1) // per
    W = gx + per * cw + 8
    out = [f'<text class="lh" x="0" y="18">{esc(r["title"])}</text>']
    for b in range(per):
        out.append(f'<text class="ls" x="{gx + b * cw + cw / 2}" y="{top - 8}" text-anchor="middle">+{b}</text>')
    for row in range(rows):
        y = top + row * rh
        out.append(f'<text class="ls" x="{gx - 8}" y="{y + rh / 2 + 4}" text-anchor="end">{row * per:#04x}</text>')
    kinds = []
    for f in fields:
        k = f.get("kind", "reserve")
        if k not in kinds:
            kinds.append(k)
        start, end = f["off"], f["off"] + f["nbits"]
        segs, rowbits = [], per * 8
        while start < end:  # split across rows; whole rows merge into one block
            row = start // rowbits
            row_end = min(end, (row + 1) * rowbits)
            if segs and start % rowbits == 0 and row_end - start == rowbits and segs[-1][3]:
                segs[-1][2] += 1
            else:
                segs.append([start, row_end, 1, start % rowbits == 0 and row_end - start == rowbits])
            start = row_end
        best = max(range(len(segs)), key=lambda i: (segs[i][1] - segs[i][0]) * segs[i][2])
        for i, (s0, s1, nrows, _) in enumerate(segs):
            row = s0 // rowbits
            x = gx + (s0 - row * rowbits) / 8 * cw
            w = (s1 - s0) / 8 * cw
            y = top + row * rh
            h = rh * nrows
            out.append(f'<rect class="lk-{k} le" x="{x:.1f}" y="{y}" width="{w:.1f}" height="{h}"/>')
            if i != best:
                continue
            name = f["name"] if text_fits(f["name"], w) else f.get("short", f["name"])
            typ = f.get("type", "")
            if text_fits(name, w):
                ty = y + (h / 2 - 2 if typ and text_fits(typ, w, 6.6) else h / 2 + 4)
                out.append(f'<text class="lt" x="{x + w / 2:.1f}" y="{ty:.1f}" text-anchor="middle">{esc(name)}</text>')
                if typ and text_fits(typ, w, 6.6):
                    out.append(f'<text class="lty" x="{x + w / 2:.1f}" y="{y + h / 2 + 13:.1f}" text-anchor="middle">{esc(typ)}</text>')
    leg, ly = legend(kinds, gx, top + rows * rh + 16, per * cw)
    out += leg
    notes = [f for f in fields if f.get("note")]
    ny = ly + 6
    wrapc = int(per * cw / 6.7)
    for f in notes:
        label = f.get("short", f["name"])
        lines = textwrap.wrap(f["note"], wrapc - len(label) - 2)
        for i, ln in enumerate(lines):
            head = f'<tspan class="lt">{esc(label)}</tspan>  ' if i == 0 else ""
            dx = 0 if i == 0 else (len(label) + 2) * 7.2
            out.append(f'<text class="ls" x="{gx + dx:.1f}" y="{ny + 4}">{head}{esc(ln)}</text>')
            ny += 16
        ny += 2
    H = ny + 6
    return W, H, out


def kb(n):
    return f"{n / 1024:.1f} KB" if n >= 1024 else f"{n} B"


def map_svg(spec):
    m = spec["map"]
    W, gx, bar_w, bh, gap = 860, 150, 690, 34, 22
    bars = m["bars"]
    scale_max = max(sum(r["bytes"] for r in b["regions"]) for b in bars)
    scale_max = max(scale_max, m.get("target", 0))
    step = m.get("tick", 16384)
    axis_max = ((scale_max + step - 1) // step) * step
    px = lambda n: n / axis_max * bar_w
    top = 44
    out = [f'<text class="lh" x="0" y="18">{esc(m["title"])}</text>']
    kinds, rows, y = [], [], top
    for b in bars:  # lay out first, so the grid can be drawn behind
        small = [r for r in b["regions"] if not text_fits(r["name"], px(r["bytes"]))]
        cap = textwrap.wrap("narrow: " + ", ".join(f'{r["name"]} {kb(r["bytes"])}' for r in small), int(bar_w / 6.7)) if small else []
        rows.append((b, y, cap))
        y += bh + 8 + 15 * len(cap) + gap
    axis_y = y - gap + 4
    for t in range(0, axis_max + 1, step):
        xx = gx + px(t)
        out.append(f'<line class="lg" x1="{xx:.1f}" y1="{top - 6}" x2="{xx:.1f}" y2="{axis_y}"/>')
        out.append(f'<text class="ls" x="{xx:.1f}" y="{axis_y + 14}" text-anchor="middle">{t // 1024} KB</text>')
    if m.get("target"):
        tx = gx + px(m["target"])
        out.append(f'<line class="ltg" x1="{tx:.1f}" y1="{top - 10}" x2="{tx:.1f}" y2="{axis_y}"/>')
        out.append(f'<text class="lta" x="{tx + 4:.1f}" y="{top - 12}">{esc(m.get("target_label", "target"))}</text>')
    for b, y, cap in rows:
        total = sum(r["bytes"] for r in b["regions"])
        out.append(f'<text class="lt" x="{gx - 10}" y="{y + bh / 2 + 1}" text-anchor="end">{esc(b["label"])}</text>')
        out.append(f'<text class="ls" x="{gx - 10}" y="{y + bh / 2 + 14}" text-anchor="end">{kb(total)}</text>')
        x = gx
        for r in b["regions"]:
            k = r.get("kind", "reserve")
            if k not in kinds:
                kinds.append(k)
            w = px(r["bytes"])
            out.append(f'<rect class="lk-{k} le" x="{x:.1f}" y="{y}" width="{max(w, 0.8):.1f}" height="{bh}"/>')
            if text_fits(r["name"], w):
                out.append(f'<text class="lt" x="{x + w / 2:.1f}" y="{y + bh / 2 - 1}" text-anchor="middle">{esc(r["name"])}</text>')
                if text_fits(kb(r["bytes"]), w, 6.6):
                    out.append(f'<text class="ls" x="{x + w / 2:.1f}" y="{y + bh / 2 + 12}" text-anchor="middle">{kb(r["bytes"])}</text>')
            x += w
        if cap:
            out.append(f'<rect class="lbg" x="{gx - 2}" y="{y + bh + 3}" width="{bar_w + 4}" height="{15 * len(cap) + 3}"/>')
            for i, ln in enumerate(cap):
                out.append(f'<text class="ls" x="{gx}" y="{y + bh + 15 + 15 * i}">{esc(ln)}</text>')
    leg, ly = legend(kinds, gx, axis_y + 30, bar_w)
    out += leg
    return W, ly + 4, out


def render(path):
    spec = tomllib.load(open(path, "rb"))
    W, H, body = record_svg(spec) if "record" in spec else map_svg(spec)
    name = (spec.get("record") or spec.get("map"))["name"]
    alt = esc((spec.get("record") or spec.get("map"))["title"])
    svg = (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="-8 -4 {W + 16} {H + 8}" width="{W + 16}" '
           f'role="img" aria-label="{alt}">{kind_css()}<rect class="lbg" x="-8" y="-4" width="{W + 16}" height="{H + 8}" rx="6"/>'
           + "".join(body) + "</svg>\n")
    return name, svg


def main():
    check = "--check" in sys.argv
    os.makedirs(OUT, exist_ok=True)
    stale = []
    for p in sorted(glob.glob(os.path.join(SPECS, "*.toml"))):
        name, svg = render(p)
        dst = os.path.join(OUT, name + ".svg")
        cur = open(dst).read() if os.path.exists(dst) else None
        if cur != svg:
            if check:
                stale.append(dst)
            else:
                open(dst, "w").write(svg)
                print("wrote", os.path.relpath(dst, ROOT))
    if check and stale:
        print("stale or missing (run tools/spike/layout.py):", *stale, sep="\n  ")
        sys.exit(1)


if __name__ == "__main__":
    main()
