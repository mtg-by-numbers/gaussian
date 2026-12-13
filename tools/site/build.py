#!/usr/bin/env python3
"""Build the GitHub Pages site from docs/: one HTML page per markdown file.

  python3 tools/site/build.py OUT_DIR        # build the site; exit 1 on any failed check below
  python3 tools/site/build.py --check        # run every check without writing files (offline waves unless WAVES_FILE is set)
  python3 tools/site/build.py --write-index  # refresh docs/history/README.md's generated table and chart

Five sections, in the top bar's order (tools/site/nav.py holds them, their groups and every
page's short nav title): Design (docs/hld, the glossary, templates and the dev
measurements of docs/reports/), Compliance (docs/compliance.md and the rule groups of
docs/rules/), Roadmap, Articles (docs/blog/) and Benchmarks (docs/bench/: two generated pages
that must match the bench JSON, tools/bench/page.py --check; the retired bench pages are
redirects, MOVED). Internal agent, review, and history records are excluded from the published site.
Markdown, Mermaid fences and byte-layout SVGs go through
tools/spike/site.py's renderer; Mermaid renders in the browser from one pinned CDN build
(MERMAID_URL, MERMAID_SRI). Generated on every build: the reports index (table and chart, so
adding a report is a file drop: see docs/history/README.md), the bench page's core-scaling section
(from docs/reports/scaling-32.md, CORE_SCALING), and the compliance page's tiles,
chart and roadmap dates (from docs/hld/spec/analytics.json and docs/roadmap.json), and the
roadmap page's chart and table with each row's counts filled from its sources (the M1 lists and
GitHub issues besides the committed analytics row), its state moved by the merged pull requests
that name it and read from its links, and the newest commit as "we are here" (tools/site/roadmap_live.py, roadmap_sources.py), also published as
roadmap-live.json with the commit it was built at; --check draws them as committed. The evaluation
panel (docs/eval/README.md) is drawn by tools/eval/panel.py from the panel the `eval` workflow uploaded,
which the pages workflow downloads (EVAL_PANEL_FILE); with none, and under --check, each tile says
"no run yet".

The build fails on a broken link or anchor, a table cell too wide for its box, a nav title
over nav.NAV_MAX characters, a `<details>` and `<summary>` written on one line, and a `## `
heading of a page with no `<h2 id>` in its built page (nav.py has the last three).
"""
import glob, html, importlib.util, json, os, re, shutil, subprocess, sys
from datetime import date

import markdown
from markdown.extensions.toc import TocExtension

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import nav  # noqa: E402  (sections, nav titles and the menu checks; standard library only)

ROOT = os.path.dirname(os.path.dirname(HERE))
DOCS = os.path.join(ROOT, "docs")
ASSETS = os.path.join(HERE, "assets")
REPO = "https://github.com/mtg-by-numbers/gaussian"
SITE = "https://mtg-by-numbers.github.io/gaussian/"
MERMAID_URL = "https://cdn.jsdelivr.net/npm/mermaid@11.4.1/dist/mermaid.min.js"
MERMAID_SRI = "sha384-rbtjAdnIQE/aQJGEgXrVUlMibdfTSa4PQju4HDhN3sR2PmaKFzhEafuePsl9H/9I"
SEVERITIES = ["blocker", "fix-soon", "later", "nit"]
# Retired pages: old URL -> (new page, its section when the old URL has no fragment). Each is written as a
# small redirect page that keeps a fragment (the old anchors live on under the same names).
MOVED = {
    "bench/results.html": ("bench/methods.html", "bench-results"),
    "bench/compare.html": ("bench/methods.html", "reference-engines"),
    "bench/search-sim.html": ("bench/methods.html", "search-sim"),
    "bench/scaling.html": ("bench/methods.html", "scaling-with-the-board"),
    "bench/audit.html": ("bench/methods.html", "number-audit"),
    # the How it works explainers moved into their design docs as worked examples (owner, 12-06)
    "blog/00-series-map.html": ("hld/00-overview.html", "build-time-and-run-time"),
    "blog/02-oracle-text-to-bytes.html": ("hld/02-ir-program-filters.html", "worked-example-one-card-to-bytes"),
    "blog/03-what-it-lowers-to.html": ("hld/02-ir-program-filters.html", "op-catalogue"),
    "blog/05-one-door.html": ("hld/03-events-journal.html", "worked-example-one-door-one-cast"),
    "blog/06-frames.html": ("hld/04-control-stack.html", "worked-example-a-cast-across-a-decision"),
    "blog/11-anatomy-of-a-reference-server.html": ("hld/17-wire-protocol.html", "worked-example-the-life-of-one-answer"),
    "blog/16-filters.html": ("hld/02-ir-program-filters.html", "filter-capacity-built-and-open"),
    "blog/18-card-layouts.html": ("hld/11-copy-faces.html", "worked-example-a-card-with-more-than-one-face"),
    "blog/20-layers-copy-grants.html": ("hld/06-layers.html", "worked-example-six-effects-on-one-creature"),
    "blog/21-lowering-a-filter.html": ("hld/02-ir-program-filters.html", "worked-example-lowering-a-filter"),
    "blog/22-history.html": ("hld/03-events-journal.html", "worked-example-what-happened-this-turn"),
    # Writing a bot and Registering a bot became one page (owner, 12-06)
    "bot-authors.html": ("bot-howto.html", "the-example-berserk"),
    # the Evidence report became a generated section of Compliance (owner, 12-06)
    "evidence.html": ("compliance.html", "evidence-over-time"),
    # the queue runbook became a folded section of the merge queue design (owner, 12-06)
    "hld/24-queue-runbook.html": ("hld/23-merge-queue.html", "runbook"),
    # State encoding folded into Encoders as the built rows/1 layout; the Canon contract became the Canonical decisions section of Policies (owner, 12-06)
    "state-encoding.html": ("hld/22-encoders.html", "built-today-the-rows1-layout"),
    "hld/27-canon-contract.html": ("hld/26-policies.html", "canonical-decisions"),
    # the three not-yet-built multiplayer and variant rules pages became one (owner, 12-06)
    "rules/801-805-multiplayer-options.html": ("rules/800-905-not-implemented.html", "deferred-cr-801-to-805-multiplayer-options"),
    "rules/806-811-multiplayer-variants.html": ("rules/800-905-not-implemented.html", "deferred-cr-807-to-811-multiplayer-variants"),
    "rules/904-905-archenemy-conspiracy.html": ("rules/800-905-not-implemented.html", "deferred-cr-904-to-905-archenemy-and-conspiracy-draft"),
}
# Old fragments that moved: "page.html" keeps the fragment's name there, "page.html#anchor" renames it.
MOVED_FRAGMENTS = {
    "rules/801-805-multiplayer-options.html": {
        "rule-map": "rules/800-905-not-implemented.html#deferred-cr-801-to-805-multiplayer-options",
        "scenarios": "rules/800-905-not-implemented.html#scenarios",
        "how-the-reference-engines-do-it": "rules/800-905-not-implemented.html#the-reference-engines",
    },
    "rules/806-811-multiplayer-variants.html": {
        "rule-map": "rules/800-905-not-implemented.html#deferred-cr-807-to-811-multiplayer-variants",
        "scenarios": "rules/800-905-not-implemented.html#scenarios",
        "how-the-reference-engines-do-it": "rules/800-905-not-implemented.html#the-reference-engines",
    },
    "rules/904-905-archenemy-conspiracy.html": {
        "rule-map": "rules/800-905-not-implemented.html#deferred-cr-904-to-905-archenemy-and-conspiracy-draft",
        "scenarios": "rules/800-905-not-implemented.html#scenarios",
        "how-the-reference-engines-do-it": "rules/800-905-not-implemented.html#the-reference-engines",
    },
    "state-encoding.html": {
        "what-a-seat-sees": "hld/22-encoders.html",
        "sizes-and-versioning": "hld/22-encoders.html",
        "how-option-codes-map-to-positions": "hld/22-encoders.html",
        "masked-versus-clairvoyant-views": "hld/22-encoders.html",
        "the-canonical-decision-encoding": "hld/26-policies.html#canonical-decisions",
        "worked-example": "hld/22-encoders.html#worked-example-one-priority-decision",
        "the-evaluator-interface": "hld/22-encoders.html",
        "what-this-page-does-not-cover": "hld/22-encoders.html#built-today-the-rows1-layout",
    },
    "hld/27-canon-contract.html": {
        "rules-designed-here": "hld/26-policies.html#rules-designed-here",
        "classify-every-difference-first": "hld/26-policies.html",
        "the-code-space": "hld/26-policies.html",
        "question-shapes": "hld/26-policies.html",
        "option-ordering": "hld/26-policies.html",
        "what-a-run-compares": "hld/26-policies.html",
        "named-gaps": "hld/26-policies.html",
        "conformance-fixtures": "hld/26-policies.html",
        "versioning": "hld/26-policies.html",
    },
    "bot-authors.html": {
        "1-what-a-bot-is": "policies.html#what-a-bot-is",
        "2-a-bot-that-inherits-from-the-default-bot": "bot-howto.html#the-example-berserk",
        "3-register-it-and-play-it": "bot-howto.html#track-a-a-bot-in-the-gaussian-tree",
        "4-the-same-bot-as-your-own-crate": "bot-howto.html#track-b-a-bot-in-your-own-crate",
        "5-plugging-into-the-evaluation-interface": "bot-howto.html#plugging-into-the-evaluation-interface",
        "6-checks-before-you-trust-a-result": "bot-howto.html#a7-what-a-reviewer-checks",
    },
    "bench/compare.html": {
        "not-like-for-like": "bench/index.html",
    },
    "blog/00-series-map.html": {
        "build-time-and-run-time": "hld/00-overview.html#build-time-and-run-time",
        "one-transition": "hld/00-overview.html#one-transition",
        "the-crate-graph": "hld/00-overview.html#the-suite",
    },
    "blog/02-oracle-text-to-bytes.html": {
        "one-invented-card-every-stage": "hld/02-ir-program-filters.html#worked-example-one-card-to-bytes",
        "pinned-face-releases": "hld/02-ir-program-filters.html#failure-modes",
        "readings-and-selections": "hld/02-ir-program-filters.html#failure-modes",
        "refusals": "hld/02-ir-program-filters.html#failure-modes",
        "the-cards-bytes": "hld/02-ir-program-filters.html#worked-example-one-card-to-bytes",
        "the-pipeline": "hld/02-ir-program-filters.html#flow",
        "what-the-front-end-promises-the-engine": "hld/02-ir-program-filters.html#context",
        "why-our-own-ir": "hld/02-ir-program-filters.html#decisions",
    },
    "blog/03-what-it-lowers-to.html": {
        "147-ops-in-ten-groups": "hld/02-ir-program-filters.html#op-catalogue",
        "an-op-8-bytes-three-operands": "hld/02-ir-program-filters.html#data",
        "filters-four-clauses-and-a-residual": "hld/02-ir-program-filters.html#algorithms",
        "keyword-templates": "hld/02-ir-program-filters.html#keyword-actions-cr-701",
        "the-name-table-and-program-scope": "hld/02-ir-program-filters.html#data",
        "the-records": "hld/02-ir-program-filters.html#data",
    },
    "blog/05-one-door.html": {
        "a-slot-the-object-record": "hld/01-store-identity-zones.html#records",
        "an-event-16-bytes": "hld/03-events-journal.html#data",
        "dirty-bits-and-generations": "hld/03-events-journal.html#the-dirty-summary",
        "emit-the-door": "hld/03-events-journal.html#worked-example-one-door-one-cast",
        "event-batches-four-phases": "hld/03-events-journal.html#event-batches",
        "the-budget": "hld/01-store-identity-zones.html#byte-ledger",
        "the-full-ring-and-the-chain-hash": "hld/03-events-journal.html#chain-hash",
        "the-undo-mark": "hld/03-events-journal.html#undo-marks",
        "three-buffers": "hld/01-store-identity-zones.html#byte-ledger",
    },
    "blog/06-frames.html": {
        "decisions-and-the-legal-list": "hld/04-control-stack.html#decisions",
        "step-and-apply": "hld/04-control-stack.html#flow",
        "the-byte-stack": "hld/04-control-stack.html#data",
        "the-frame-state-machine": "hld/04-control-stack.html#the-frame-state-machine",
        "the-replace-frame": "hld/04-control-stack.html#data",
        "where-a-suspended-procedure-lives": "hld/04-control-stack.html#how-the-reference-engines-do-it",
        "why-a-resumable-decision-needs-no-heap": "hld/04-control-stack.html#worked-example-a-cast-across-a-decision",
    },
    "blog/11-anatomy-of-a-reference-server.html": {
        "honest-limits-today": "hld/17-wire-protocol.html#worked-example-the-life-of-one-answer",
        "the-life-of-one-answer": "hld/17-wire-protocol.html#worked-example-the-life-of-one-answer",
        "the-pieces": "hld/17-wire-protocol.html#worked-example-the-life-of-one-answer",
        "the-tests-that-pin-its-promises": "hld/17-wire-protocol.html#scenarios",
        "threading-and-waiting": "hld/17-wire-protocol.html#worked-example-the-life-of-one-answer",
        "where-it-allocates-and-why-the-engine-does-not": "hld/17-wire-protocol.html#worked-example-the-life-of-one-answer",
    },
    "blog/16-filters.html": {
        "open-questions": "hld/02-ir-program-filters.html#filter-capacity-built-and-open",
        "the-compiled-record": "hld/02-ir-program-filters.html#worked-example-lowering-a-filter",
        "the-plan-three-phases": "hld/02-ir-program-filters.html#filter-capacity-built-and-open",
        "what-a-check-costs": "hld/02-ir-program-filters.html#cost-and-allocation",
        "what-a-filter-is": "hld/02-ir-program-filters.html#algorithms",
        "what-each-operand-rule-changes": "hld/02-ir-program-filters.html#filter-capacity-built-and-open",
        "what-each-phase-unblocks": "hld/02-ir-program-filters.html#filter-capacity-built-and-open",
        "what-the-plan-costs": "hld/02-ir-program-filters.html#filter-capacity-built-and-open",
        "where-the-engine-checks-one": "hld/02-ir-program-filters.html#where-a-filter-is-tested",
        "why-120-cards-are-refused": "hld/02-ir-program-filters.html#filter-capacity-built-and-open",
    },
    "blog/18-card-layouts.html": {
        "1-one-card-several-faces": "hld/11-copy-faces.html#worked-example-a-card-with-more-than-one-face",
        "2-which-face-is-shown-where": "hld/11-copy-faces.html#worked-example-a-card-with-more-than-one-face",
        "4-adventure-and-split": "hld/11-copy-faces.html#worked-example-a-card-with-more-than-one-face",
        "6-what-is-on-main-and-what-is-not": "hld/11-copy-faces.html#worked-example-a-card-with-more-than-one-face",
    },
    "blog/20-layers-copy-grants.html": {
        "1-the-layer-walk": "hld/06-layers.html#worked-example-six-effects-on-one-creature",
        "2-timestamps-and-dependencies": "hld/06-layers.html#worked-example-six-effects-on-one-creature",
        "3-copy-effects": "hld/11-copy-faces.html#worked-example-a-card-with-more-than-one-face",
        "4-granted-abilities": "hld/06-layers.html#granted-abilities",
        "5-floating-effects": "hld/06-layers.html#records-from-a-resolution",
    },
    "blog/21-lowering-a-filter.html": {
        "1-what-the-parser-hands-over": "hld/02-ir-program-filters.html#worked-example-lowering-a-filter",
        "2-lowering-names-the-meaning": "hld/02-ir-program-filters.html#worked-example-lowering-a-filter",
        "3-compile-fits-it-to-the-record": "hld/02-ir-program-filters.html#worked-example-lowering-a-filter",
        "4-the-compiled-record": "hld/02-ir-program-filters.html#worked-example-lowering-a-filter",
        "5-what-is-refused-and-where": "hld/02-ir-program-filters.html#worked-example-lowering-a-filter",
        "6-after-the-record-scopes-and-sets": "hld/02-ir-program-filters.html#where-a-filter-is-tested",
    },
    "blog/22-history.html": {
        "1-per-seat-counts-the-history-row": "hld/03-events-journal.html#worked-example-what-happened-this-turn",
        "2-combat-one-mask-per-attacker": "hld/03-events-journal.html#worked-example-what-happened-this-turn",
        "3-per-object-marks-the-links-pool": "hld/03-events-journal.html#worked-example-what-happened-this-turn",
        "4-object-lifetime-facts-the-facts-word": "hld/01-store-identity-zones.html#facts-word",
        "5-how-a-condition-reads-one": "hld/03-events-journal.html#worked-example-what-happened-this-turn",
        "6-why-these-homes": "hld/03-events-journal.html#worked-example-what-happened-this-turn",
        "coming-next": "hld/03-events-journal.html#worked-example-what-happened-this-turn",
    },
}
INDEX_BEGIN, INDEX_END = "<!-- reports-index:begin (generated by tools/site/build.py) -->", "<!-- reports-index:end -->"
CHART_MARK = "REPORTSCHARTBLOCK"

_spec = importlib.util.spec_from_file_location("bench_page", os.path.join(ROOT, "tools", "bench", "page.py"))
bench_page = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(bench_page)


def load_spike_site():
    """tools/spike/site.py, loaded by path (the name `site` is the stdlib's)."""
    path = os.path.join(ROOT, "tools/spike/site.py")
    spec = importlib.util.spec_from_file_location("spike_site", path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


spike = load_spike_site()


def gh_slug(value, separator="-"):
    """GitHub's heading anchors: lower case, punctuation dropped, spaces to hyphens."""
    return re.sub(r"[^\w\- ]", "", value.strip().lower()).replace(" ", separator)


def read(rel):
    return open(os.path.join(DOCS, rel), encoding="utf-8").read()


def title_of(text, rel):
    m = re.search(r"^# (.+)$", text, re.M)
    return re.sub(r"[`*]", "", m.group(1)).strip() if m else rel


# ---------------------------------------------------------------- reports


CELL_RUN = 36  # the longest run a table cell may hold with no break point; the build fails past it


def breakable(text):
    """text with a <wbr> after each separator (/ :: _ . , ( | : =) inside any run over 20 characters."""
    def run(m):
        return re.sub(r"(::|[/_.,(|:=])(?=[\w!*])", r"\1<wbr>", m.group(0))
    return re.sub(r"\S{21,}", run, text)


def unbreakable(body):
    """Runs in rendered table cells over CELL_RUN characters with no space, <wbr> or hyphen to break at.
    Such a run sets its column's minimum width and pushes the other columns past the table's box."""
    out = []
    for cell in re.findall(r"<td[^>]*>(.*?)</td>", body, re.S):
        text = html.unescape(re.sub(r"<(?!wbr)[^>]+>", "", cell))
        out += [r for r in re.split(r"\s+|<wbr>|(?<=-)", text) if len(r) > CELL_RUN]
    return out


def table_rows(lines, start):
    """Cells of the markdown table whose header is lines[start]."""
    rows = []
    for line in lines[start:]:
        if not line.startswith("|"):
            break
        rows.append([c.strip() for c in line.strip().strip("|").split("|")])
    return rows[0], [r for r in rows[2:]]


def report_meta(rel):
    """A report's header fields and its findings by severity."""
    text = read(rel)
    lines = text.split("\n")
    meta = {"rel": rel, "title": title_of(text, rel), "counts": dict.fromkeys(SEVERITIES, 0)}
    for i, line in enumerate(lines):
        if not line.startswith("|") or (i and lines[i - 1].startswith("|")):
            continue
        head, rows = table_rows(lines, i)
        if [h.lower() for h in head[:2]] == ["field", "value"]:
            for r in rows:
                meta[r[0].lower()] = r[1] if len(r) > 1 else ""
        elif "severity" in [h.lower() for h in head]:
            col = [h.lower() for h in head].index("severity")
            for r in rows:
                sev = r[col].strip("*` ").lower() if col < len(r) else ""
                meta["counts"][sev] = meta["counts"].get(sev, 0) + 1
    meta["verdict"] = meta.get("verdict", "").strip("* ")
    meta.setdefault("filed", "")
    return meta


def report_label(meta):
    m = re.search(r"PR #(\d+)", meta["title"])
    if m:
        return f"PR #{m.group(1)}"
    m = re.search(r"wave (\d+)", meta["title"])
    if m:
        return f"wave {m.group(1)} audit"
    m = re.search(r"main at (\w+)", meta["title"])
    return f"main {m.group(1)}" if m else meta["title"][:18]


def reports():
    rels = [os.path.relpath(p, DOCS) for p in glob.glob(os.path.join(DOCS, "history/reports/*.md"))]
    metas = [report_meta(r) for r in rels if not r.endswith("README.md")]
    return sorted(metas, key=lambda m: (m["filed"], m["rel"]), reverse=True)


def chart_svg(metas, standalone):
    """Findings by severity per report: one stacked bar per report, newest first."""
    light = ["#0a4d4a", "#2f8a84", "#86c3bd", "#d3e8e5"]
    dark = ["#86e3da", "#4aa79f", "#2d6d68", "#20403d"]
    ink_l, ink_d = ["#ffffff", "#ffffff", "#10302e", "#10302e"], ["#0d2422", "#0d2422", "#e6f4f2", "#e6f4f2"]
    lw, bw, rh, top = 150, 500, 26, 44
    width, height = lw + bw + 60, top + rh * len(metas) + 12
    scale = bw / max([sum(m["counts"].get(s, 0) for s in SEVERITIES) for m in metas] + [1])
    out = [f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" role="img" '
           f'aria-label="Findings by severity per report" class="sevchart"><style>'
           ".st{font:12px ui-sans-serif,system-ui,sans-serif;fill:var(--svg-fg,#1c2128)}"
           ".sm{font:11px ui-monospace,SFMono-Regular,Menlo,monospace;fill:var(--svg-muted,#5d6570)}"]
    for i in range(4):
        out.append(f".s{i}{{fill:var(--sev-{i},{light[i]})}}.t{i}{{font:600 11px ui-monospace,Menlo,monospace;fill:var(--sev-ink-{i},{ink_l[i]})}}")
    if standalone:
        out.append("@media (prefers-color-scheme: dark){.st{fill:#dde2e7}.sm{fill:#98a1ab}"
                   + "".join(f".s{i}{{fill:{dark[i]}}}.t{i}{{fill:{ink_d[i]}}}" for i in range(4)) + "}")
    out.append("</style>")
    x = lw
    for i, sev in enumerate(SEVERITIES):
        out.append(f'<rect class="s{i}" x="{x}" y="10" width="12" height="12" rx="2"/>'
                   f'<text class="st" x="{x + 17}" y="20">{sev}</text>')
        x += 92
    for j, m in enumerate(metas):
        y = top + j * rh
        out.append(f'<text class="st" x="{lw - 10}" y="{y + 15}" text-anchor="end">{html.escape(report_label(m))}</text>')
        x = lw
        for i, sev in enumerate(SEVERITIES):
            n = m["counts"].get(sev, 0)
            if not n:
                continue
            w = n * scale
            out.append(f'<rect class="s{i}" x="{x:.1f}" y="{y}" width="{w:.1f}" height="{rh - 6}"><title>{sev}: {n}</title></rect>')
            if w >= 16:
                out.append(f'<text class="t{i}" x="{x + w / 2:.1f}" y="{y + 14}" text-anchor="middle">{n}</text>')
            x += w
        total = sum(m["counts"].get(s, 0) for s in SEVERITIES)
        out.append(f'<text class="sm" x="{x + 6:.1f}" y="{y + 14}">{total}</text>')
    out.append("</svg>")
    return "".join(out)


def index_markdown(metas, chart):
    """The generated part of docs/history/README.md: the chart, then the table in a closed fold."""
    rows = ["| Filed | Report | Verdict | Blockers | Findings | Target |", "|---|---|---|---|---|---|"]
    for m in metas:
        total = sum(m["counts"].values())
        rows.append(f"| {m['filed']} | [{m['title']}](reports/{os.path.basename(m['rel'])}) | {m['verdict']} "
                    f"| {m['counts'].get('blocker', 0)} | {total} | {m.get('target', '')} |")
    fold = ["<details>", f"<summary>Full numbers: every report, {len(metas)} rows</summary>", ""] + rows + ["", "</details>"]
    return f"Findings by severity per report, newest first:\n\n{chart}\n\n" + "\n".join(fold) + "\n"


def with_index(text, metas, chart):
    a, b = text.find(INDEX_BEGIN), text.find(INDEX_END)
    if a < 0 or b < a:
        raise SystemExit("docs/history/README.md: generated-index markers missing")
    return text[:a + len(INDEX_BEGIN)] + "\n" + index_markdown(metas, chart) + text[b:]


def write_index():
    metas = reports()
    os.makedirs(os.path.join(DOCS, "history/img"), exist_ok=True)
    open(os.path.join(DOCS, "history/img/findings-by-severity.svg"), "w").write(chart_svg(metas, True) + "\n")
    path = os.path.join(DOCS, "history/README.md")
    text = with_index(open(path).read(), metas, "![Findings by severity per report](img/findings-by-severity.svg)")
    open(path, "w").write(text)
    print(f"wrote docs/history/README.md and its chart: {len(metas)} reports")


# ---------------------------------------------------------------- pages


def all_titles():
    """{rel: `# ` title} for every page (nav.pages: docs/*.md and one directory down)."""
    return {rel: title_of(read(rel), rel) for rel in nav.pages(DOCS)}


def plan(titles, metas):
    """The sections of nav.py, over the pages that exist."""
    return nav.plan(lambda r: r in titles, titles, [m["rel"] for m in metas])


# ---------------------------------------------------------------- compliance page

ANALYTICS = os.path.join(DOCS, "hld", "spec", "analytics.json")
ROADMAP = os.path.join(DOCS, "roadmap.json")
COMPLIANCE_TILES, COMPLIANCE_CHART = "<!-- compliance:tiles -->", "<!-- compliance:chart -->"
LEDGER_STATES = [("follows", "follow"), ("partial", "partial"), ("n/a", "n/a: definitions"),
                 ("deferred", "deferred, with a landing plan"), ("not-impl", "not yet proven")]


def ledger_row():
    """The newest row of analytics.json (tools/analytics/analytics.py writes it; rows[-1] is the newest)."""
    with open(ANALYTICS, encoding="utf-8") as f:
        rows = json.load(f)["rows"]
    return rows[-1]


def with_stale_note(body):
    """The compliance page says so under its title when the newest evidence row is over 3 days old (#4807)."""
    spec = importlib.util.spec_from_file_location("evidence", os.path.join(ROOT, "tools", "analytics", "evidence.py"))
    ev = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(ev)
    rows = ev.series(ev.load(os.path.join(ROOT, ev.DATA_REL))["rows"], ev.load_seeds(os.path.join(ROOT, ev.SEEDS_REL)))
    note = ev.stale_note([{"date": d} for d, _ in rows], date.today().isoformat())
    if not note:
        return body
    return body.replace("</h1>", f'</h1>\n<p class="asof"><strong>Out of date.</strong> {html.escape(note.split("** ", 1)[1])}</p>', 1)


def stat(q, v, u, href):
    return (f'<a class="stat" href="{href}"><span class="stat-q">{html.escape(q)}</span>'
            f'<span class="stat-v">{html.escape(v)}</span><span class="stat-u">{html.escape(u)}</span></a>')


def compliance_tiles(row, analytics_href):
    """Four tiles from the newest analytics row, and the line that names its commit. A row that
    carries `unproven` gets a fifth: the rule ids one mutant away from `follows`. An older row
    leaves it out, never at zero."""
    led = row["ledger"]
    tiles = [stat("Rule ids that follow", f"{led['follows']:,}", f"of {led['ids']:,} at the CR pin", "#where-the-ledger-stands"),
             stat("Scenarios", f"{row['scenarios']:,}", "small games that can fail", "#how-a-rule-is-proved"),
             stat("Mutants", f"{row['mutants']:,}", "deliberately wrong engines", "#how-a-rule-is-proved"),
             stat("Deferred", f"{led['deferred']:,}", "rule ids, each with a landing plan", "#statuses")]
    if "unproven" in led:
        tiles.append(stat("Unproven", f"{led['unproven']:,}",
                          "rule ids whose scenarios pass but no mutant proves them", "#statuses"))
    return (f'<div class="stats{" cols5" if len(tiles) == 5 else ""}">{"".join(tiles)}</div>\n<p class="asof">Counts at commit <code>{html.escape(row["commit"])}</code>, '
            f'from the newest row of the <a href="{analytics_href}">measures</a>.</p>')


def compliance_chart(row):
    """Rule ids by CR section: one stacked bar per section, follows first, each segment titled."""
    secs = row["ledger"]["sections"]
    names = nav.CR_SECTIONS
    lw, bw, rh, top = 168, 470, 30, 48
    total = {k: sum(secs[k].get(s, 0) for s, _ in LEDGER_STATES) for k in secs}
    scale = bw / max(list(total.values()) + [1])
    height = top + rh * len(names) + 8
    out = [f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {lw + bw + 120} {height}" role="img" '
           'aria-label="CR ledger: rule ids by CR section and status" class="ledchart">']
    x = 0
    for i, (st, word) in enumerate(LEDGER_STATES):
        out.append(f'<rect class="l{i}" x="{x}" y="6" width="12" height="12" rx="2"/><text class="lt" x="{x + 17}" y="16">{word}</text>')
        x += 17 + 7.2 * len(word) + 18
    for j, (k, name) in enumerate(names.items()):
        y = top + j * rh
        row_ = secs.get(k, {})
        out.append(f'<text class="lt" x="{lw - 10}" y="{y + 15}" text-anchor="end">{k}xx {html.escape(name)}</text>')
        x = lw
        for i, (st, word) in enumerate(LEDGER_STATES):
            n = row_.get(st, 0)
            if not n:
                continue
            w = max(n * scale, 1.5)
            out.append(f'<rect class="l{i}" x="{x:.1f}" y="{y + 2}" width="{w:.1f}" height="{rh - 10}"><title>{k}xx {name}: '
                       f'{n:,} {st}</title></rect>')
            x += w
        out.append(f'<text class="lm" x="{x + 8:.1f}" y="{y + 15}"><tspan class="lf">{row_.get("follows", 0):,}</tspan> of {total[k]:,}</text>')
    out.append("</svg>")
    return "".join(out)


def roadmap_rows():
    with open(ROADMAP, encoding="utf-8") as f:
        data = json.load(f)
    return {r["name"]: r for sec in data["sections"] for r in sec["rows"]}


def roadmap_dates(text, live=None):
    """`<!-- roadmap:NAME -->` becomes that roadmap row's state and dates, so no date is typed by hand.
    `live` is the live roadmap (live_roadmap) when the build has one: its rows' states are the derived ones."""
    rows = {r["name"]: r for sec in live["sections"] for r in sec["rows"]} if live else roadmap_rows()

    def one(m):
        r = rows.get(m.group(1).strip())
        if r is None:
            raise SystemExit(f"site: docs/compliance.md names roadmap row {m.group(1)!r}, which docs/roadmap.json lacks")
        state = {"done": "done", "active": "in work", "planned": "planned"}.get(r["state"], r["state"])
        return f" is {state}: {r['start'][:10]} to {r['end'][:10]}"
    return re.sub(r"<!-- roadmap:([^>]+?) -->", one, text)


def out_path(rel):
    if rel == "README.md":
        return "docs.html"
    if os.path.basename(rel) == "README.md":
        return os.path.join(os.path.dirname(rel), "index.html")
    return rel[:-3] + ".html"


def mask_code(text):
    """The text with fenced and inline code blanked, newlines kept, so links in code are not links."""
    return re.sub(r"```.*?```|`(?:[^`\n]|\n(?![ \t]*\n))*`", lambda m: re.sub(r"[^\n]", " ", m.group(0)), text, flags=re.S)


WAVES_MARK = "<!-- waves -->"
ROADMAP_SVG_MARK = "ROADMAPLIVESVG"


def live_roadmap(offline=False):
    """The live roadmap (tools/site/roadmap_live.py build): counts from every source, rows moved by the merged
    pull requests that name them and by their links, `as_of` the newest commit. None offline: the page then shows the committed chart and
    table as they are. Never committed."""
    if offline:
        return None
    import roadmap_live
    return roadmap_live.build()


def with_live_roadmap(text, live):
    """roadmap.md with the generated table and the chart reference replaced by the live ones."""
    import roadmap
    head, rest = text.split(roadmap.BEGIN, 1)
    text = head + roadmap.table(live) + rest.split(roadmap.END, 1)[1]
    return re.sub(r"!\[[^\]]*\]\(img/roadmap\.svg\)", ROADMAP_SVG_MARK, text, count=1)


def live_roadmap_figure(live):
    """The live chart, inlined as the committed one would be (tools/spike/site.py inline_svg)."""
    import roadmap
    svg = spike.drop_dark(roadmap.svg(live))
    return f'<figure class="lay">{svg}</figure>'


def waves_text(offline=False):
    """The roadmap's Waves section: the file the pages workflow wrote (WAVES_FILE), else read live now.
    Generated at build time and never committed; offline it is a short note (tools/site/waves.py)."""
    path = os.environ.get("WAVES_FILE")
    if path and os.path.exists(path):
        return open(path, encoding="utf-8").read()
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    import waves
    if offline:
        return waves.UNAVAILABLE + "\n"
    return waves.section()


EVAL_PAGE = "eval/README.md"


def eval_panel_html():
    """The evaluation panel's body: tiles, trends and verdicts from EVAL_PANEL_FILE, or "no run yet"."""
    sys.path.insert(0, os.path.join(ROOT, "tools", "eval"))
    import panel
    return panel.MARK, panel.render(panel.load(os.environ.get("EVAL_PANEL_FILE")))


def tiles(body):
    """An ordered list right after a `<!-- tiles -->` line renders as numbered tiles (the invariants
    page). Item n gets the anchor `i<n>`, so a decision or the home page can point at it; an item
    whose check covers only part of its rule ("Enforced in part") gets the class `part`."""
    def one(m):
        n = [0]

        def li(t):
            n[0] += 1
            part = ' class="part"' if "Enforced in part" in t.group(1) else ""
            return f'<li id="i{n[0]}"{part}>{t.group(1)}</li>'
        inner = re.sub(r"<li>(.*?)</li>", li, m.group(1), flags=re.S)
        # A code span stays on one line, but a long test name breaks after its underscores.
        inner = re.sub(r"<code>([^<]{25,})</code>", lambda c: '<code class="long">' + c.group(1).replace("_", "_<wbr>") + "</code>", inner)
        return '<ol class="tiles">' + inner + "</ol>"
    return re.sub(r"<!-- tiles -->\s*<ol>(.*?)</ol>", one, body, flags=re.S)


def invariants():
    """The bold line of each invariant, in order, from docs/hld/00-invariants.md."""
    path = os.path.join(DOCS, "hld", "00-invariants.md")
    if not os.path.exists(path):
        return []
    text = open(path, encoding="utf-8").read()
    return [re.sub(r"[`*]", "", m.group(1)).rstrip(".") for m in re.finditer(r"^\d+\. \*\*(.+?)\*\*", text, re.M)]


# ---------------------------------------------------------------- bench age

# docs/bench/README.md is generated from the bot's baseline and cannot say how old that baseline is:
# the page is rebuilt from main on every push, so the build knows. Both dates are the commits' own, never
# the wall clock, so the same two commits always print the same line.
STALE_DAYS = 2  # the page's numbers are the baseline's; past two days the bot has not re-measured them


def bench_baseline():
    """bench-baseline.json's commit and date: what every number on the bench page was measured at."""
    with open(bench_page.BASELINE, encoding="utf-8") as f:
        return json.load(f)


def bench_head():
    """(commit, date) of the commit this site is built from, from `git log -1 --format=%H %cI`,
    which needs the commit itself and no history (a shallow checkout has that). None when git is
    missing, fails, or the output is not a commit and a date."""
    try:
        p = subprocess.run(["git", "-C", ROOT, "log", "-1", "--format=%H %cI"],
                           capture_output=True, text=True, timeout=30)
    except (OSError, subprocess.SubprocessError):
        return None
    parts = p.stdout.split()
    return (parts[0], parts[1]) if p.returncode == 0 and len(parts) >= 2 else None


def bench_age_days(measured, built):
    """Whole days from the baseline's date to the build's date (each a timestamp's `YYYY-MM-DD`), so a
    build N calendar days after the measurement prints N."""
    return (date.fromisoformat(built[:10]) - date.fromisoformat(measured[:10])).days


def bench_freshness(baseline, head_commit, head_date):
    """One line for the bench page: when the numbers were measured, and the commit the site was built
    from with how long ago that is. `stale` past STALE_DAYS, so a page that shows old numbers says so.
    With no head commit (git failed) the line names only the baseline."""
    measured = (f'Bench numbers measured at <code>{html.escape(str(baseline["commit"])[:10])}</code> '
                f'on {baseline["date"][:10]}')
    if not (head_commit and head_date):
        return f'<p class="bench-age">{measured}.</p>'
    days = bench_age_days(baseline["date"], head_date)
    n, when = abs(days), "later" if days >= 0 else "earlier"
    span = "the same day" if n == 0 else f"{n} day{'s' if n != 1 else ''} {when}"
    stale = " stale" if days > STALE_DAYS else ""
    return (f'<p class="bench-age{stale}">{measured}; this site built from '
            f'<code>{html.escape(str(head_commit)[:10])}</code> ({head_date[:10]}), {span}.</p>')


def with_bench_age(body, baseline, head):
    """The freshness line right after the bench page's first paragraph (its intro), before the tiles."""
    commit, head_date = head if head else (None, None)
    end = body.find("</p>")
    if end < 0:
        return body
    return body[:end + 4] + "\n" + bench_freshness(baseline, commit, head_date) + body[end + 4:]


# The bench page's core-scaling section. docs/bench/README.md is generated from the bench JSON
# (tools/bench/page.py) and written only by the pins workflow, so a hand-measured section cannot live in
# it: it lives in a report between these markers and joins the built bench page here.
CORE_SCALING = "reports/scaling-32.md"
CORE_BEGIN, CORE_END = "<!-- core-scaling:begin -->", "<!-- core-scaling:end -->"


def core_scaling_section(report_text):
    """The marked block of the core-scaling report, its relative links rewritten from docs/reports/ to
    docs/bench/ (a link up out of docs/reports/ reads the same from docs/bench/). None with no markers."""
    a, b = report_text.find(CORE_BEGIN), report_text.find(CORE_END)
    if a < 0 or b < a:
        return None
    block = report_text[a + len(CORE_BEGIN):b].strip("\n")
    page = os.path.basename(CORE_SCALING)

    def fix(m):
        target = m.group(2)
        if re.match(r"^[a-z][a-z0-9+.-]*:", target) or target.startswith("../"):
            return m.group(0)
        target = f"../reports/{page}{target}" if target.startswith("#") else f"../reports/{target}"
        return f"{m.group(1)}({target})"
    return re.sub(r"(!?\[[^\]]*\])\(([^)\s]+)\)", fix, block)


def with_core_scaling(text, report_text):
    """The bench page's markdown with the core-scaling section placed before "## Not like for like"
    (before the provenance rule when that heading is gone); the text unchanged with no section."""
    block = core_scaling_section(report_text) if report_text else None
    if not block:
        return text
    for mark in ("\n## Not like for like", "\n---\n"):
        at = text.find(mark)
        if at >= 0:
            return text[:at] + "\n" + block + "\n" + text[at:]
    return text.rstrip("\n") + "\n\n" + block + "\n"


class Site:
    def __init__(self, out=None, offline=False):
        self.out = out
        self.offline = offline
        self._live_roadmap = False
        self.metas = []
        self.titles = all_titles()
        self.sections = plan(self.titles, self.metas)
        self.items = {i.rel: i for sec in self.sections for i in sec.items()}
        self.pages = list(self.items)
        self.known = set(self.pages)
        self.errors, self.anchor_checks, self.anchors = [], [], {}
        self.headings = {}
        self.errors += nav.long_titles(self.sections)

    def live_roadmap(self):
        """The live roadmap, read once per build (None offline)."""
        if self._live_roadmap is False:
            self._live_roadmap = live_roadmap(self.offline)
        return self._live_roadmap

    def href(self, src, full, frag):
        """The href for a link in docs/src to `full` (relative to docs/), or None if broken."""
        if nav.is_excluded(full):
            return None
        if full.endswith(".md") and full in self.known:
            rel = os.path.relpath(out_path(full), os.path.dirname(out_path(src)))
            return rel + (f"#{frag}" if frag else "")
        if full.endswith(".md") and not full.startswith(".."):
            return None
        repo_path = os.path.normpath(os.path.join("docs", full))
        if repo_path.startswith("..") or not os.path.exists(os.path.join(ROOT, repo_path)):
            return None
        kind = "tree" if os.path.isdir(os.path.join(ROOT, repo_path)) else "blob"
        return f"{REPO}/{kind}/main/{repo_path}" + (f"#{frag}" if frag else "")

    def scan_links(self, rel, text):
        """Check every relative link and image in the source; record anchors to verify later."""
        base = os.path.dirname(rel)
        masked = mask_code(re.sub(r"```mermaid\n.*?```", lambda m: re.sub(r"[^\n]", " ", m.group(0)), text, flags=re.S))
        for m in re.finditer(r"(!?)\[([^\]]*)\]\(([^)\s]+)\)", masked):
            target, line = m.group(3), masked.count("\n", 0, m.start()) + 1
            if re.match(r"^[a-z][a-z0-9+.-]*:", target):
                continue
            path, _, frag = target.partition("#")
            full = os.path.normpath(os.path.join(base, path)) if path else rel
            where = f"docs/{rel}:{line}"
            if m.group(1) and not os.path.exists(os.path.join(DOCS, full)):
                self.errors.append(f"{where}: image {target} does not exist")
            elif not m.group(1) and self.href(rel, full, frag) is None:
                self.errors.append(f"{where}: broken link {target}")
            elif frag and full in self.known:
                self.anchor_checks.append((where, full, frag, target))

    @staticmethod
    def public_markdown(rel, text):
        """Filter internal agent/review references out of pinned/generated pages at render time."""
        if rel == "blog/README.md":
            text = text.replace("Fifteen articles for readers outside the project, in five sections.",
                                "Fourteen articles for readers outside the project, in four sections.")
            text = text.replace("the\nthird is how the code gets built; the fourth",
                                "the\nthird")
            text = text.replace("the fifth is a series", "the fourth is a series")
            text = re.sub(r"\n## How it is built\n\n11\. \[Building with agents\]\(08-building-with-agents\.md\):[^\n]*\n",
                          "\n", text)
            for old, new in (("12. ", "11. "), ("13. ", "12. "), ("14. ", "13. "), ("15. ", "14. ")):
                text = text.replace("\n" + old, "\n" + new)
        elif rel == "analytics.md":
            text = text.replace('class="stats cols3"', 'class="stats cols5"')
            text = text.replace('href="analytics/bench-reviews.html#bench"', 'href="bench/index.html"')
            text = re.sub(r'<a class="stat" href="analytics/bench-reviews\.html#reviews">.*?</a>', "", text)
            text = text.replace("every measure: 9 rows", "every measure: 8 rows")
            text = re.sub(r"\n\| Review reports, blockers filed \|[^\n]*", "", text)
            text = re.sub(r"\n\| \[Bench, reviews and merges\]\(analytics/bench-reviews\.md\) \|[^\n]*", "", text)
            text = text.replace(", the card census test and the review reports at that commit",
                                " and the card census test at that commit")
        elif rel == "blog/32-using-the-engine.md":
            text = re.sub(r"\n+The mistakes behind these rules, with the pull requests that show them, are in\s+"
                          r"\[Do not\]\(\.\./agents/do-not\.md\)\.\s*\Z", "\n", text)
        elif rel == "blog/09-search-copy-undo-playout.md":
            text = re.sub(r";\s+the dated \[performance review at 1b83484\]\(\.\./history/reports/audit-performance-1b83484\.md\)",
                          "", text)
        return text

    @staticmethod
    def strip_excluded_links(rel, text):
        """Strip relative markdown links to excluded internal pages to plain text."""
        base = os.path.dirname(rel)
        masked = mask_code(re.sub(r"```mermaid\n.*?```", lambda m: re.sub(r"[^\n]", " ", m.group(0)), text, flags=re.S))
        out, last = [], 0
        for m in re.finditer(r"(!?)\[([^\]]+)\]\(([^)\s]+)\)", masked):
            if m.group(1):
                continue
            target = m.group(3)
            if re.match(r"^[a-z][a-z0-9+.-]*:", target) or target.startswith("#"):
                continue
            path, _, _ = target.partition("#")
            full = os.path.normpath(os.path.join(base, path)) if path else rel
            if nav.is_excluded(full):
                out.append(text[last:m.start()])
                out.append(text[m.start(2):m.end(2)])
                last = m.end()
        return "".join(out) + text[last:]

    def render(self, rel):
        text = self.strip_excluded_links(rel, self.public_markdown(rel, read(rel)))
        if rel == "compliance.md":
            text = roadmap_dates(text, self.live_roadmap())
        if rel == "bench/README.md" and os.path.exists(os.path.join(DOCS, CORE_SCALING)):
            text = with_core_scaling(text, read(CORE_SCALING))
        if rel == "roadmap.md":
            text = text.replace(WAVES_MARK, waves_text(offline=self.offline))
            if self.live_roadmap():
                text = with_live_roadmap(text, self.live_roadmap())
        self.errors += nav.one_line_folds(rel, text)
        self.scan_links(rel, text)
        md = markdown.Markdown(extensions=["tables", "fenced_code", "sane_lists", TocExtension(slugify=gh_slug)])
        body = spike.render(rel, self.known, link=lambda full, frag: self.href(rel, full, frag) or "#broken", md=md, text=text)
        if rel == "roadmap.md" and self.live_roadmap():
            body = body.replace(f"<p>{ROADMAP_SVG_MARK}</p>", live_roadmap_figure(self.live_roadmap()))
        if rel == "compliance.md":
            body = with_stale_note(body)
            row = ledger_row()
            body = body.replace(COMPLIANCE_TILES, compliance_tiles(row, out_path("analytics.md")))
            body = body.replace(COMPLIANCE_CHART, f'<figure class="chart scroll" tabindex="0" role="region" '
                                 f'aria-label="CR ledger chart (scrolls sideways on a narrow screen)">{compliance_chart(row)}</figure>')
        if rel == EVAL_PAGE:
            mark, panel_html = eval_panel_html()
            body = body.replace(mark, panel_html)
        body = tiles(body)
        if rel == "bench/README.md":
            body = with_bench_age(body, bench_baseline(), bench_head())
        body = re.sub(r'<div class="tw"><table>(.*?)</table></div>', self.table, body, flags=re.S)
        for run in unbreakable(body):
            self.errors.append(f"docs/{rel}: a table cell holds a run of over {CELL_RUN} characters with no break "
                               f"point, which widens its column past the box: {run}")
        self.anchors[rel] = set(re.findall(r'\bid="([^"]+)"', body))
        self.errors += nav.missing_h2(rel, text, body)
        toc = []

        def walk(tokens):
            for t in tokens:
                if t["level"] in (2, 3):
                    toc.append((t["level"], t["id"], html.unescape(re.sub(r"<[^>]+>", "", t["name"]))))
                walk(t["children"])
        walk(md.toc_tokens)
        self.headings[rel] = toc
        return body

    @staticmethod
    def table(m):
        inner = m.group(1)
        head = re.search(r"<tr>(.*?)</tr>", inner, re.S)
        cols = len(re.findall(r"<th", head.group(1))) if head else 0
        wide = " wide" if cols >= 5 else ""
        if len(re.findall(r"<tr>", inner)) > 16:
            wide += " long"
        # A long run (a path, a test name, a slash list) breaks after a separator, never mid-word, so no
        # cell's minimum width pushes the other columns out of the box (unbreakable() checks what is left).
        inner = re.sub(r">([^<]+)<", lambda t: ">" + breakable(t.group(1)) + "<", inner)
        inner = re.sub(r"(</code>[/,:|]?)(?=[^\s<]|<code>)", r"\1<wbr>", inner)  # `a`/`b`: a run across spans
        return f'<div class="tw{wide}" tabindex="0" role="region" aria-label="table"><table>{inner}</table></div>'

    # --------------------------------------------------------- chrome

    def section_of(self, rel):
        for sec in self.sections:
            if any(i.rel == rel for i in sec.items()):
                return sec
        raise KeyError(rel)

    def group_of(self, rel):
        for g in self.section_of(rel).groups:
            if rel in g.rels():
                return g
        raise KeyError(rel)

    def nav(self, rel):
        """The left menu: the sections as a switcher (shown on phones, where the top bar has no
        room for them), then the current section's groups. A group is a fold; it starts open unless
        it is long and secondary (nav.CLOSED, the rule sections) and does not hold this page."""
        here = os.path.dirname(out_path(rel))
        cur = self.section_of(rel)

        def link(r):
            return os.path.relpath(out_path(r), here)
        secs = "".join(f'<a href="{link(sec.first())}"' + (' aria-current="true"' if sec is cur else "") + f">{sec.name}</a>"
                       for sec in self.sections)
        out = [f'<nav class="secs" aria-label="Sections">{secs}</nav>',
               f'<nav class="tree" aria-label="{cur.name}"><a class="tree-h" href="{link(cur.first())}">{cur.name}</a>']
        for g in cur.groups:
            lis = []
            for i in g.items:
                num = f'<span class="num">{html.escape(i.num)}</span>' if i.num else ""
                lis.append(f'<li{" class=numbered" if i.num else ""}><a href="{link(i.rel)}"'
                           + (' aria-current="page"' if i.rel == rel else "")
                           + f'>{num}<span class="t">{html.escape(i.title)}</span></a></li>')
            kind = "nums cr" if any(len(i.num) > 2 for i in g.items) else "nums" if any(i.num for i in g.items) else "dots"
            ul = f'<ul class="{kind}">{"".join(lis)}</ul>'
            if g.heading is None:
                out.append(ul)
                continue
            shut = g.closed and rel not in g.rels()
            count = f'<span class="n" aria-label="{len(g.items)} pages">{len(g.items)}</span>' if g.closed else ""
            out.append(f'<details class="grp"{"" if shut else " open"}><summary><span class="gh">{html.escape(g.heading)}</span>'
                       f"{count}</summary>{ul}</details>")
        out.append("</nav>")
        return "".join(out)

    def pager(self, rel):
        seq = [i.rel for i in self.section_of(rel).items()]
        i = seq.index(rel)
        here = os.path.dirname(out_path(rel))
        parts = []
        for j, cls, word in ((i - 1, "prev", "Previous"), (i + 1, "next", "Next")):
            if 0 <= j < len(seq):
                parts.append(f'<a class="{cls}" href="{os.path.relpath(out_path(seq[j]), here)}" rel="{cls}">'
                             f'<span>{word}</span>{html.escape(self.items[seq[j]].label())}</a>')
            else:
                parts.append("<span></span>")
        return f'<nav class="pager" aria-label="Previous and next">{"".join(parts)}</nav>'

    def page(self, rel, title, body, root, toc=(), crumbs="", source=None, wide=False):
        mermaid = 'class="mermaid"' in body
        toc_html = ""
        if len(toc) > 1:
            items = "".join(f'<li class="l{lv}"><a href="#{i}">{html.escape(t)}</a></li>' for lv, i, t in toc)
            toc_html = f'<aside class="toc" aria-label="On this page"><h2>On this page</h2><ul>{items}</ul></aside>'
        side = "" if wide else (f'<aside class="side" aria-label="Site"><details class="navwrap" open>'
                                f'<summary><span class="mn">Menu</span><span class="here">{html.escape(self.items[rel].label())}</span></summary>'
                                f'{self.nav(rel)}</details></aside>')
        src = (f'<p class="src">Source: <a href="{REPO}/blob/main/docs/{source}"><code>docs/{html.escape(source)}</code></a></p>'
               if source else "")
        scripts = f'<script src="{root}assets/site.js"></script>'
        if mermaid:
            scripts += (f'<script src="{MERMAID_URL}" integrity="{MERMAID_SRI}" crossorigin="anonymous"></script>'
                        f'<script src="{root}assets/diagrams.js"></script>')
        tabs = "".join(
            f'<a href="{root}{out_path(sec.first())}"' + (' aria-current="true"' if rel and self.section_of(rel) is sec else "")
            + f">{sec.name}</a>" for sec in self.sections)
        return f"""<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{html.escape(title)} · gaussian</title>
<meta name="description" content="gaussian: a rules-first Magic: The Gathering engine suite in Rust. Design, compliance, roadmap, articles and benchmarks.">
<link rel="stylesheet" href="{root}assets/site.css">
<script>try{{var t=localStorage.getItem('gx-theme');if(t)document.documentElement.setAttribute('data-theme',t)}}catch(e){{}}</script>
</head>
<body class="{'home' if wide else 'doc'}" data-root="{root}">
<a class="skip" href="#content">Skip to content</a>
<header class="top">
<a class="brand" href="{root}index.html"><span class="mark" aria-hidden="true">γ</span>gaussian</a>
<nav class="tabs" aria-label="Sections">{tabs}</nav>
<div class="search" role="search"><input type="search" id="q" placeholder="Search titles and headings" aria-label="Search" autocomplete="off"><kbd>/</kbd><ul id="results" hidden></ul></div>
<button class="theme" type="button" aria-label="Theme" title="Theme: system, light or dark"><span class="ic" aria-hidden="true"></span><span class="lbl">system</span></button>
</header>
<div class="shell{' wide' if wide else ''}{' has-toc' if toc_html else ''}">
{side}<main id="content">{crumbs}<article class="prose">{body}</article>{src}{'' if wide else self.pager(rel)}</main>
{toc_html}</div>
<footer class="foot"><p>gaussian is Apache-2.0. Magic: The Gathering is a trademark of Wizards of the Coast; this project is unofficial and not affiliated with it. <a href="{REPO}">Repository</a></p></footer>
{scripts}
</body>
</html>
"""

    def landing(self):
        """The home page: what gaussian is, the invariants it keeps, and the sections."""
        def n(key):
            return sum(len(sec.items()) for sec in self.sections if sec.key == key)
        inv = invariants()
        inv_html = "".join(f'<li><a href="{out_path("hld/00-invariants.md")}#i{i}"><span class="num">{i}</span>'
                           f'<span class="t">{html.escape(t)}</span></a></li>' for i, t in enumerate(inv, 1))
        led = ledger_row()["ledger"]
        hld = len([r for r in self.pages if r.startswith("hld/") and not os.path.basename(r).startswith("00-")])
        rows = [
            ("design", "Design", f"The invariants, the lead decisions and {hld} design docs, from the store's bytes to the web "
             "client; how the docs are written; and the current measurements.",
             [("quickstart.md", "Quickstart"), ("hld/00-invariants.md", "Invariants"),
              ("hld/00-decisions.md", "Decisions"), ("hld/00-overview.md", "Overview"), ("glossary.md", "Glossary")]),
            ("compliance", "Compliance", f"{led['follows']:,} of {led['ids']:,} rule ids proven by a scenario a wrong engine fails. "
             "How a rule is proved, the CR ledger, and the rule groups that give every rule id one home.",
             [("compliance.md", "How rules are proved")]),
            ("roadmap", "Roadmap", "What is done, what is in work and what is planned, and the measures kept on every merge.",
             [("roadmap.md", "Where the build is"), ("analytics.md", "Measures over time")]),
            ("articles", "Articles", f"{n('articles') - 1} articles for readers outside the project: why the design looks "
             "the way it does, what it costs, and how it works.",
             [("blog/README.md", "All articles")]),
            ("bench", "Benchmarks", "How fast gaussian is against the reference engines, counted in instructions, and every "
             "method and number behind it.",
             [("bench/README.md", "How fast is gaussian"), ("bench/methods.md", "Methods and data")]),
        ]
        secs = []
        for key, name, blurb, links in rows:
            if not any(sec.key == key for sec in self.sections):
                continue
            more = "".join(f'<a href="{out_path(r)}">{t}</a>' for r, t in links if r in self.known)
            first = next(sec.first() for sec in self.sections if sec.key == key)
            secs.append(f'<li><h2><a href="{out_path(first)}">{name}</a></h2><p>{blurb}</p><p class="links">{more}</p></li>')
        actions = (
            f'<div class="hero-actions">'
            f'<a class="btn-primary" href="{out_path("quickstart.md")}">Quickstart</a>'
            f'<a href="{out_path("hld/00-overview.md")}">Architecture overview</a>'
            f'<a href="{out_path("compliance.md")}">Compliance ledger</a>'
            f'<a href="{out_path("bench/README.md")}">Benchmarks</a>'
            f'</div>'
        )
        body = (f'<div class="hero"><h1>gaussian</h1><p class="lede">A rules-first Magic: The Gathering engine suite in Rust. '
                f'Every rule of the Comprehensive Rules has one home in the engine, and counts as followed only when it has '
                f'a passing scenario that a deliberately wrong engine fails.</p>{actions}</div>'
                f'<section class="home-inv" aria-labelledby="inv-h"><h2 id="inv-h"><a href="{out_path("hld/00-invariants.md")}">'
                f'The invariants</a></h2><p>What every change keeps, and the check that fails when one is broken.</p>'
                f'<ol class="invlist">{inv_html}</ol></section>'
                f'<ul class="home-secs">{"".join(secs)}</ul>')
        return self.page(None, "gaussian", body, "", wide=True)

    def check(self):
        """Run every build check and render all pages in memory without writing to disk."""
        stale = bench_page.check()
        if stale:
            raise SystemExit(f"site: {stale}")
        bodies = {rel: self.render(rel) for rel in self.pages}
        for where, full, frag, target in self.anchor_checks:
            if frag not in self.anchors[full]:
                self.errors.append(f"{where}: missing anchor #{frag} in {target}")
        dsts = {out_path(rel) for rel in self.pages}
        for old in MOVED:
            if old in dsts:
                self.errors.append(f"site: {old} is both a page and a redirect")
        by_out = {out_path(rel): rel for rel in self.pages}
        for old, (new, section) in MOVED.items():
            targets = [(new, section)] + [tuple(v.split("#", 1)) for v in MOVED_FRAGMENTS.get(old, {}).values() if "#" in v]
            for page, frag in targets:
                rel = by_out.get(page)
                if rel is None or frag not in self.anchors.get(rel, ()):
                    self.errors.append(f"site: redirect {old} lands on {page}#{frag}, which does not exist")
        if self.errors:
            for e in self.errors:
                print(e)
            raise SystemExit(f"site: {len(self.errors)} failed checks (links, anchors, tables, nav titles, folds, headings)")
        rendered, search = [], []
        for rel in self.pages:
            dst = out_path(rel)
            root = "../" * dst.count("/")
            sec, grp = self.section_of(rel), self.group_of(rel)
            name = sec.name
            crumbs = (f'<p class="crumbs"><a href="{root}{out_path(sec.first())}">{name}</a>'
                      + (f'<span>{html.escape(grp.heading)}</span>' if grp.heading else "") + "</p>")
            rendered.append((dst, self.page(rel, self.titles[rel], bodies[rel], root, self.headings[rel], crumbs, rel)))
            search.append({"t": self.titles[rel], "u": dst, "s": name, "h": [[t, i] for lv, i, t in self.headings[rel] if lv == 2]})
        return rendered, self.landing(), search

    def build(self):
        rendered, landing, search = self.check()
        real = os.path.realpath(self.out)
        if real in (os.path.realpath(ROOT), os.path.realpath(DOCS)) or os.path.realpath(ROOT).startswith(real + os.sep):
            raise SystemExit(f"site: refusing to replace {self.out}: pick an output directory of its own")
        if os.path.isdir(self.out):
            shutil.rmtree(self.out)
        os.makedirs(os.path.join(self.out, "assets"))
        for name in os.listdir(ASSETS):
            shutil.copy(os.path.join(ASSETS, name), os.path.join(self.out, "assets", name))
        with open(os.path.join(self.out, "assets/site.css"), "a") as f:
            f.write("\n/* byte-layout SVG tokens (tools/spike/site.py) */\n" + spike.svg_tokens() + "\n")
        for dst, html_page in rendered:
            os.makedirs(os.path.dirname(os.path.join(self.out, dst)), exist_ok=True)
            with open(os.path.join(self.out, dst), "w", encoding="utf-8") as f:
                f.write(html_page)
        with open(os.path.join(self.out, "index.html"), "w", encoding="utf-8") as f:
            f.write(landing)
        with open(os.path.join(self.out, "assets/search.js"), "w", encoding="utf-8") as f:
            f.write("window.GX_SEARCH=" + json.dumps(search, ensure_ascii=False, separators=(",", ":")) + ";\n")
        for old, (new, section) in MOVED.items():
            dst = os.path.join(self.out, old)
            if os.path.exists(dst):
                raise SystemExit(f"site: {old} is both a page and a redirect")
            here = os.path.dirname(old)
            target = os.path.relpath(new, here)
            frag = {}
            for k, v in MOVED_FRAGMENTS.get(old, {}).items():
                page, hash_, anchor = v.partition("#")
                frag[k] = os.path.relpath(page, here) + hash_ + anchor
            with open(dst, "w", encoding="utf-8") as f:
                f.write(f"""<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>Moved</title>
<meta http-equiv="refresh" content="0; url={target}#{section}">
<link rel="canonical" href="{SITE}{new}">
<script>var h=location.hash.slice(1),m={json.dumps(frag)};var t=m[h];location.replace(t&&t.indexOf("#")>=0?t:(t||"{target}")+"#"+(h||"{section}"));</script>
</head><body><p>This page moved to <a href="{target}#{section}">{target}</a>.</p></body></html>
""")
        if self.live_roadmap():
            import roadmap_live
            with open(os.path.join(self.out, "roadmap-live.json"), "w", encoding="utf-8") as f:
                json.dump(roadmap_live.published(self.live_roadmap()), f, indent=1, sort_keys=True)
        open(os.path.join(self.out, ".nojekyll"), "w").close()
        print(f"site: wrote {len(self.pages) + 1} pages to {self.out} ({len(self.metas)} reports)")


def main():
    if sys.argv[1:] == ["--write-index"]:
        write_index()
        return
    if sys.argv[1:] == ["--check"]:
        site = Site(offline=True)
        site.check()
        print(f"site: ok ({len(site.pages) + 1} pages checked, {len(site.metas)} reports)")
        return
    if len(sys.argv) != 2 or sys.argv[1].startswith("-"):
        raise SystemExit(__doc__)
    Site(sys.argv[1]).build()


if __name__ == "__main__":
    main()
