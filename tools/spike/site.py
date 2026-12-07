#!/usr/bin/env python3
"""Render docs/ to one static review page (for the Phase 0 review before GitHub).

  python3 tools/spike/site.py OUT.html

Markdown is rendered here; Mermaid fences become <pre class="mermaid"> blocks,
which the artifact viewer renders. Links between docs become in-page anchors.
"""
import glob, html, os, re, sys

import markdown

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import check  # noqa: E402
import layout  # noqa: E402

ROOT = check.ROOT
DOCS = os.path.join(ROOT, "docs")

MERMAID_JS = """
(function () {
  if (!window.mermaid) { return; }
  var root = document.documentElement;
  var dark = root.getAttribute('data-theme') === 'dark' ||
    (root.getAttribute('data-theme') !== 'light' && window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches);
  mermaid.initialize({ startOnLoad: false, theme: dark ? 'dark' : 'neutral', securityLevel: 'strict',
    flowchart: { htmlLabels: true, curve: 'basis' }, fontFamily: 'Inter, system-ui, sans-serif' });
  var pending = Array.prototype.slice.call(document.querySelectorAll('pre.mermaid'));
  var queue = Promise.resolve(), seq = 0;
  function draw(nodes) {
    nodes.forEach(function (n) {
      queue = queue.then(function () {
        if (n.getAttribute('data-processed') || n.classList.contains('err')) { return; }
        var src = n.textContent, id = 'gxd' + (++seq);
        return mermaid.render(id, src).then(function (r) {
          n.innerHTML = r.svg; n.setAttribute('data-processed', 'true');
          if (r.bindFunctions) { r.bindFunctions(n); }
        }, function () {
          n.classList.add('err');
          var stray = document.getElementById('d' + id); if (stray) { stray.remove(); }
        });
      });
    });
  }
  function start() {
    if (location.hash === '#render-all') {
      var report = [];
      Promise.all(pending.map(function (n) {
        var id = n.parentNode.id, src = n.textContent;
        return mermaid.parse(src).then(function () { report.push({ id: id, ok: true }); },
          function (e) { report.push({ id: id, ok: false, msg: String(e && e.message || e).slice(0, 300) }); });
      })).then(function () {
        var out = document.createElement('pre'); out.id = 'render-report'; out.textContent = JSON.stringify(report);
        document.body.appendChild(out);
      });
      return;
    }
    if (!('IntersectionObserver' in window)) { draw(pending); return; }
    var io = new IntersectionObserver(function (entries) {
      draw(entries.filter(function (e) { return e.isIntersecting; }).map(function (e) { io.unobserve(e.target); return e.target; }));
    }, { rootMargin: '1200px 0px' });
    pending.forEach(function (n) { io.observe(n); });
  }
  (document.fonts && document.fonts.ready ? document.fonts.ready : Promise.resolve()).then(start, start);
})();
"""


def doc_id(rel):
    return re.sub(r"[^a-z0-9]+", "-", rel.lower().replace(".md", "")).strip("-")


def ordered_docs():
    first = ["README.md", "open-questions.md", "glossary.md"]
    hld = sorted(os.path.relpath(p, DOCS) for p in glob.glob(os.path.join(DOCS, "hld/*.md")))
    rules = sorted(os.path.relpath(p, DOCS) for p in glob.glob(os.path.join(DOCS, "rules/*.md")))
    return [d for d in first if os.path.exists(os.path.join(DOCS, d))], hld, rules


def title_of(text, rel):
    m = re.search(r"^# (.+)$", text, re.M)
    return m.group(1).strip() if m else rel


def inline_svg(path):
    """A byte-layout SVG for inlining: its own dark-mode block dropped, so the page's tokens theme it."""
    return cap_width(drop_dark(open(path).read()))


DARK_MEDIA = "@media (prefers-color-scheme: dark){"


def drop_dark(svg):
    """`svg` without its `@media (prefers-color-scheme: dark){...}` blocks, each cut at its own
    matching brace. Every rule outside them stays, before the block or after it: a figure whose
    classes are defined after its dark block keeps them (a cut to `</style>` dropped them, and
    their boxes drew black on the site)."""
    out, i = [], 0
    while True:
        j = svg.find(DARK_MEDIA, i)
        if j < 0:
            return "".join(out) + svg[i:]
        k, depth = j + len(DARK_MEDIA), 1
        while k < len(svg) and depth:
            depth += {"{": 1, "}": -1}.get(svg[k], 0)
            k += 1
        out.append(svg[i:j])
        i = k


def cap_width(svg):
    """Never draw a figure wider than it was drawn: the column scales a figure down to fit,
    never up, so a 460-unit figure keeps its 13px labels instead of growing to 1.7x."""
    head = re.search(r"<svg\b[^>]*>", svg)
    if not head or "max-width" in head.group(0):
        return svg
    tag = head.group(0)
    m = re.search(r'\swidth="([0-9.]+)(?:px)?"', tag) or re.search(r'viewBox="[-0-9.]+[ ,]+[-0-9.]+[ ,]+([0-9.]+)', tag)
    if not m:
        return svg
    w = f"{float(m.group(1)):g}px"
    cap = f"--w:{w};max-width:min(100%,{w})"
    if ' style="' in tag:
        tag2 = tag.replace(' style="', f' style="{cap};', 1)
    else:
        tag2 = tag[:4] + f' style="{cap}"' + tag[4:]
    return svg[:head.start()] + tag2 + svg[head.end():]


def render(rel, known, link=None, md=None, text=None):
    """One doc's HTML body. `link(full, frag)` maps a relative link's target (a path
    relative to docs/, and its fragment) to an href; the default makes in-page anchors.
    `md` is a markdown.Markdown to convert with; `text` overrides the file's text."""
    if text is None:
        text = open(os.path.join(DOCS, rel)).read()
    blocks = []

    def keep(m):
        blocks.append(m.group(1))
        return f"\n\nMERMAIDBLOCK{len(blocks) - 1}\n\n"
    text = re.sub(r"```mermaid\n(.*?)```", keep, text, flags=re.S)
    base = os.path.dirname(rel)
    figs = []

    def fig(m):
        src = os.path.normpath(os.path.join(DOCS, base, m.group(2)))
        if not os.path.exists(src):
            return m.group(0)
        # An article's figure states its message under it: the alt text, one line.
        cap = f"<figcaption>{html.escape(m.group(1))}</figcaption>" if rel.startswith("blog/") and m.group(1) else ""
        figs.append(f'<figure class="lay">{inline_svg(src)}{cap}</figure>')
        return f"\n\nFIGBLOCK{len(figs) - 1}\n\n"
    text = re.sub(r"!\[([^\]]*)\]\(([^)\s]+\.svg)\)", fig, text)
    # Folds (docs/README.md rule 2): `<details>` and `<summary>…</summary>` on their own
    # lines, Markdown inside, `</details>` on its own line. Each marker becomes a placeholder
    # paragraph, so the Markdown between them (tables, code, diagrams, figures) renders as usual.
    summaries = []

    def fold_open(m):
        summaries.append(m.group(2))
        return f"\n\nFOLDOPEN{len(summaries) - 1}{'X' if m.group(1) else ''}\n\n"
    def folds(chunk):
        chunk = re.sub(r"^<details( open)?>[ \t]*\n<summary>(.*?)</summary>[ \t]*$", fold_open, chunk, flags=re.M)
        return re.sub(r"^</details>[ \t]*$", "\n\nFOLDCLOSE\n\n", chunk, flags=re.M)
    # Fenced code keeps its text: a `<details>` example inside a fence is not a fold.
    text = "".join(p if p.startswith("```") else folds(p) for p in re.split(r"(^```.*?^```)", text, flags=re.M | re.S))

    def relink(label, target):
        if re.match(r"^[a-z]+://", target) or target.startswith("#"):
            return f"[{label}]({target})"
        path, _, frag = target.partition("#")
        full = os.path.normpath(os.path.join(base, path)) if path else rel
        if link:
            return f"[{label}]({link(full, frag)})"
        if full in known:
            return f"[{label}](#{doc_id(full)})"
        return f"[{label}](#pending-{doc_id(full)})"
    # Relink only prose: fenced code blocks and inline code keep their text exactly.
    # Links are found with code blanked out (so a link whose label is code still counts),
    # then rewritten in the original text.
    masked = re.sub(r"```.*?```|`(?:[^`\n]|\n(?![ \t]*\n))*`", lambda m: " " * len(m.group(0)), text, flags=re.S)
    out, last = [], 0
    for m in re.finditer(r"\[([^\]]+)\]\(([^)\s]+)\)", masked):
        label = text[m.start(1):m.end(1)]
        out.append(text[last:m.start()])
        out.append(relink(label, m.group(2)))
        last = m.end()
    text = "".join(out) + text[last:]
    if md is None:
        md = markdown.Markdown(extensions=["tables", "fenced_code", "sane_lists"])
    body = md.convert(text)
    for i, b in enumerate(blocks):
        body = body.replace(f"<p>MERMAIDBLOCK{i}</p>", f'<div class="dia" id="dia-{doc_id(rel)}-{i}"><pre class="mermaid">{html.escape(b)}</pre></div>')
    for i, f in enumerate(figs):
        body = body.replace(f"<p>FIGBLOCK{i}</p>", f)
    for i, s in enumerate(summaries):
        inline = re.sub(r"^<p>|</p>$", "", markdown.markdown(s).strip())
        fid = f"fold-{doc_id(rel)}-{i}"
        for opened in ("", "X"):
            body = body.replace(f"<p>FOLDOPEN{i}{opened}</p>",
                                f'<details class="fold" id="{fid}"{" open" if opened else ""}><summary>{inline}</summary><div class="fold-body">')
    body = body.replace("<p>FOLDCLOSE</p>", "</div></details>")
    body = body.replace("<table>", '<div class="tw"><table>').replace("</table>", "</table></div>")
    did = doc_id(rel)
    body = re.sub(r"<h1>(.*?)</h1>", lambda m: f'<h1 id="{did}">{m.group(1)}</h1>', body, count=1)
    return body


MECH = ["frame", "op", "event", "view", "filter", "check", "index", "table", "compile", "front",
        "decision", "definition", "deferred"]

CSS = """
/* Layout: sticky left index of docs, one reading column; stacks to one column on phones. */
:root {
  --bg: #f6f7f9; --panel: #ffffff; --fg: #18202b; --muted: #5a6474; --rule: #dde1e7;
  --accent: #1f5fbf; --code-bg: #eef1f5;
  --m-frame: #7a4fd6; --m-op: #1f7a5a; --m-event: #b8561c; --m-view: #1f5fbf; --m-check: #a3283f;
  --m-index: #8a6a00; --m-other: #5a6474;
  --f-body: "Inter", system-ui, -apple-system, "Segoe UI", sans-serif;
  --f-head: "Space Grotesk", "Inter", system-ui, sans-serif;
  --f-mono: "JetBrains Mono", ui-monospace, "SFMono-Regular", Menlo, monospace;
}
@media (prefers-color-scheme: dark) { :root:not([data-theme="light"]) {
  --bg: #11151b; --panel: #171c24; --fg: #e3e7ee; --muted: #9aa4b4; --rule: #2a313c;
  --accent: #7fb0ff; --code-bg: #1f2630;
  --m-frame: #b79cff; --m-op: #6fd0a8; --m-event: #f0a36e; --m-view: #7fb0ff; --m-check: #ff8fa3;
  --m-index: #e3c45a; --m-other: #9aa4b4; color-scheme: dark } }
:root[data-theme="dark"] {
  --bg: #11151b; --panel: #171c24; --fg: #e3e7ee; --muted: #9aa4b4; --rule: #2a313c;
  --accent: #7fb0ff; --code-bg: #1f2630;
  --m-frame: #b79cff; --m-op: #6fd0a8; --m-event: #f0a36e; --m-view: #7fb0ff; --m-check: #ff8fa3;
  --m-index: #e3c45a; --m-other: #9aa4b4; color-scheme: dark }
body { background: var(--bg); color: var(--fg); font-family: var(--f-body); font-size: 15px; line-height: 1.55;
  padding-left: max(16px, env(safe-area-inset-left, 0px)); padding-right: max(16px, env(safe-area-inset-right, 0px)); }
.wrap { display: grid; grid-template-columns: 250px minmax(0, 1fr); gap: 32px; max-width: 1240px; margin: 0 auto; padding-block: 24px 64px; }
nav { position: sticky; top: calc(env(safe-area-inset-top, 0px) + 16px); align-self: start; max-height: calc(100vh - 32px); overflow-y: auto; font-size: 13px; }
nav h2 { font-family: var(--f-head); font-size: 12px; letter-spacing: .08em; text-transform: uppercase; color: var(--muted); margin: 18px 0 6px; }
nav a { display: block; color: var(--fg); text-decoration: none; padding: 3px 8px; border-radius: 4px; }
nav a:hover, nav a:focus-visible { background: var(--code-bg); outline: none; }
nav .stat { font-family: var(--f-mono); font-size: 12px; color: var(--muted); border-top: 1px solid var(--rule); padding-top: 10px; margin-top: 14px; }
main { min-width: 0; }
article { background: var(--panel); border: 1px solid var(--rule); border-radius: 6px; padding: 8px 32px 24px; margin-bottom: 28px; }
h1, h2, h3 { font-family: var(--f-head); line-height: 1.25; text-wrap: balance; }
h1 { font-size: 26px; margin: 22px 0 10px; } h2 { font-size: 19px; margin: 28px 0 8px; } h3 { font-size: 16px; margin: 22px 0 6px; }
p, li { max-width: 72ch; }
a { color: var(--accent); }
code { font-family: var(--f-mono); font-size: 12.5px; background: var(--code-bg); padding: 1px 5px; border-radius: 3px; }
pre:not(.mermaid) { background: var(--code-bg); padding: 12px 14px; border-radius: 5px; overflow-x: auto; }
pre:not(.mermaid) code { background: none; padding: 0; }
.tw { overflow-x: auto; margin: 12px 0; }
table { border-collapse: collapse; font-size: 13px; font-variant-numeric: tabular-nums; }
th, td { border-bottom: 1px solid var(--rule); padding: 6px 10px; text-align: left; vertical-align: top; }
th { font-family: var(--f-head); font-weight: 600; color: var(--muted); font-size: 12px; letter-spacing: .03em; }
.dia { overflow-x: auto; margin: 14px 0; padding: 8px; border: 1px dashed var(--rule); border-radius: 5px; }
pre.mermaid { background: none; margin: 0; text-align: center; }
pre.mermaid.err { text-align: left; font-family: var(--f-mono); font-size: 12px; white-space: pre; color: var(--muted); }
pre.mermaid.err::before { content: 'diagram being fixed: source shown'; display: block; font-family: var(--f-body); font-weight: 600; color: var(--m-check); margin-bottom: 6px; }
code.mech { font-weight: 600; background: none; border: 1px solid currentColor; padding: 0 5px; }
code.m-frame { color: var(--m-frame); } code.m-op { color: var(--m-op); } code.m-event { color: var(--m-event); }
code.m-view, code.m-filter { color: var(--m-view); } code.m-check { color: var(--m-check); }
code.m-index { color: var(--m-index); } code.m-other { color: var(--m-other); }
details.fold { margin: 12px 0; border: 1px solid var(--rule); border-radius: 5px; }
details.fold > summary { cursor: pointer; padding: 6px 10px; font-weight: 600; }
.fold-body { padding: 0 10px 6px; }
a[href^="#pending-"] { color: var(--muted); text-decoration: underline dotted; }
@media (max-width: 860px) { .wrap { grid-template-columns: minmax(0, 1fr); } nav { position: static; max-height: none; }
  article { padding: 4px 16px 16px; } }
@media (prefers-reduced-motion: reduce) { * { scroll-behavior: auto !important; } }
"""

JS = """
document.querySelectorAll('td code, p code, li code').forEach(function (c) {
  var t = c.textContent.trim();
  var kinds = %s;
  if (kinds.indexOf(t) >= 0) {
    c.classList.add('mech');
    var k = {frame:'m-frame', op:'m-op', event:'m-event', view:'m-view', filter:'m-filter', check:'m-check', index:'m-index'}[t] || 'm-other';
    c.classList.add(k);
  }
});
""" % (MECH,)


def svg_tokens():
    light = ";".join(f"--svg-k-{k}:{v[0]}" for k, v in layout.KINDS.items())
    dark = ";".join(f"--svg-k-{k}:{v[1]};--svg-k-{k}-d:{v[1]}" for k, v in layout.KINDS.items())
    base = "--svg-fg:var(--fg);--svg-muted:var(--muted);--svg-rule:var(--rule);--svg-bg:var(--panel);--svg-accent:var(--m-check);--svg-type:var(--accent)"
    return (f":root{{{base};{light}}}"
            f"@media (prefers-color-scheme: dark){{:root:not([data-theme=\"light\"]){{{dark}}}}}"
            f":root[data-theme=\"dark\"]{{{dark}}}"
            ".lay{margin:16px 0;overflow-x:auto}.lay svg{max-width:100%;height:auto}")


def main():
    out = sys.argv[1]
    first, hld, rules = ordered_docs()
    known = set(first + hld + rules)
    homed = set()
    for p in sorted(glob.glob(os.path.join(DOCS, "rules/*.md"))):
        for _, cell in check.rule_maps(p):
            homed.update(r for r in check.ids_in(cell) if not isinstance(r, tuple))
    total = len(check.ORDER)
    nav, arts = [], []
    for heading, group in (("Start", first), ("Core topics", hld), ("Rule groups", rules)):
        if not group:
            continue
        nav.append(f"<h2>{heading}</h2>")
        for rel in group:
            text = open(os.path.join(DOCS, rel)).read()
            t = html.escape(title_of(text, rel))
            nav.append(f'<a href="#{doc_id(rel)}">{t}</a>')
            arts.append(f'<article>{render(rel, known)}<p style="color:var(--muted);font-size:12px">docs/{html.escape(rel)}</p></article>')
    nav.append(f'<div class="stat">{len(homed)} / {total} CR ids homed<br/>{len(hld)} core topics, {len(rules)} rule docs<br/>CR 2026-11-06</div>')
    page = (
        '<title>gaussian design docs</title>\n'
        '<meta name="claude:viewport-fit-sides" content="cover">\n'
        '<link rel="preconnect" href="https://fonts.googleapis.com">\n'
        '<link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=Inter:wght@400;600&family=JetBrains+Mono:wght@400;600&family=Space+Grotesk:wght@500;600&display=swap">\n'
        f"<style>{CSS}{svg_tokens()}</style>\n"
        f'<div class="wrap"><nav aria-label="Documents">{"".join(nav)}</nav><main>{"".join(arts)}</main></div>\n'
        f"<script>{JS}</script>\n"
        '<script src="https://cdn.jsdelivr.net/npm/mermaid@11.4.1/dist/mermaid.min.js"></script>\n'
        f"<script>{MERMAID_JS}</script>\n"
    )
    open(out, "w").write(page)
    print(f"wrote {out}: {len(arts)} docs, {len(homed)}/{total} ids homed, {len(page)//1024} KB")


if __name__ == "__main__":
    main()
