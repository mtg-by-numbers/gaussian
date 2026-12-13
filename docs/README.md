# How the docs work

Read them as a site: <https://mtg-by-numbers.github.io/gaussian/>
(built by `tools/site/build.py`, with the [measurements](reports/README.md), the [history](history/README.md) and the
[articles](blog/README.md)).

Every rule of the game has exactly one home in gaussian. These docs say where,
why, and how the reference engines handle the same rule.

Pins: CR effective 2026-11-06; source shas in [`tools/spike/pins.toml`](../tools/spike/pins.toml).

![How the docs fit together: the glossary feeds the design docs, which feed one rules doc per CR group; the rule index and check.py keep every rule id at exactly one home.](img/readme-flow.svg)

The rule index (`.spike/index.json`) holds every CR id with the places gorge,
Forge, XMage and phase.rs handle it; `refs.py` prints its links. `check.py` proves
every rule id has exactly one home.

## Reading order

1. [quickstart.md](quickstart.md): suite layout, 23-crate architecture, core patterns, and commands to run locally.
2. [hld/00-invariants.md](hld/00-invariants.md): the fourteen invariants every change keeps, and what enforces each.
3. [glossary.md](glossary.md): the vocabulary, facet catalogue, chars fields, frames and event kinds. Every doc uses these words and no synonyms.
4. [hld/00-decisions.md](hld/00-decisions.md): the lead decisions D1 to D31. Where a topic disagrees, the decision wins.
5. [hld/00-overview.md](hld/00-overview.md): the suite, the module map (the only legal values for a rule's home) and the step loop.
6. `hld/` design docs: the hard mechanisms, each from the overview down to the bytes.
7. `rules/`: one doc per CR rule group, mapping every rule id to its home ([compliance](compliance.md)).

## Site navigation

The site has six sections. Live pages are the spec or a current measurement; history pages
are records of finished waves, kept as filed and never the spec.

<details>
<summary>Full numbers: the sections and their status, 6 rows</summary>

| Section | Holds | Status |
|---|---|---|
| Design | [quickstart](quickstart.md), `hld/`, the glossary, the contributor pages, [measurements](reports/README.md) | live |
| Compliance | [compliance](compliance.md), [proving](proving.md), `rules/` | live |
| Roadmap | the build chart and the measures kept on every merge | live |
| Articles | [blog](blog/README.md) | live |
| Benchmarks | [bench](bench/README.md), [evaluation panel](eval/README.md) | live |
| History | [wave audits and reviews](history/README.md) | history |

</details>

`tools/site/nav.py` places every page in one and gives it a **nav title** of at most
`NAV_MAX` characters, so every menu item fits one line; a page's `# ` title can be longer.
The build fails on a nav title over the limit, on a `<details>` and `<summary>`
written on one line, and on a `## ` heading missing from its built page.

The living pages sit beside the design:

| Page | What it shows |
|---|---|
| [roadmap](roadmap.md) | the buildout chart, one row per workstream, as of the newest merge |
| [analytics](analytics.md), [proving](proving.md), [coverage](coverage.md) | rule ids followed, proof strength, census and coverage floors |
| [policies](policies.md), [search bot](search-bot.md), [policy-cost](policy-cost.md), [seeding](seeding.md) | bot policies, the search bot and its open hypotheses, what each costs per decision, how seeds are drawn |
| [encoders](hld/22-encoders.md), [compliance](compliance.md) | the built seat view and rows, and the cross-engine comparison |
| [bench](bench/README.md), [profiling](bench/profiling.md) | instruction counts, the engine comparison and the profiling tools |

## Rules for every doc

<details>
<summary>Full numbers: rules for every doc, 9 rows</summary>

| # | Rule | Check |
|---|---|---|
| 1 | **Common terminology.** Use [glossary](glossary.md) terms only. A new term gets a row in the glossary, never an inline synonym. | review |
| 2 | **Pictures before prose, and no prose inside pictures.** A mechanism is a diagram first, then at most three short sentences per paragraph. Labels are at most four words; a self-message is a flowchart step; sequence diagrams only when three or more participants exchange messages; data as cylinders, decisions as diamonds, cadence as subgraphs; byte layouts from `tools/spike/layout.py`. **No walls of text:** a page opens with what it is for in at most three sentences and one picture or small table; any table over five rows goes in a closed [fold](#folds) whose summary starts "Full numbers:", except the page's one main table; a prose paragraph over about 120 words is split or turned into a table or list. | `check.py` counts diagrams and long labels and fails on an open table over five rows (`tools/site/walls.py`); `prose_check.py` reports walls, per page |
| 3 | **Comparisons are charts.** a vs b, or a now vs a before: a hand-drawn SVG (dot-and-interval, dumbbell, small multiples or a stacked share, with colour carrying the meaning), or a table when the values are of different kinds. Never a single-colour bar chart, a Mermaid `xychart-beta` bar or a comparison in prose. | review |
| 4 | **Always references.** Every rule cites its CR id. Every claim about gorge, Forge, XMage or phase.rs links pinned source (`tools/spike/refs.py` prints the links). | `check.py` link pins |
| 5 | **Judge the competition.** For each reference engine: what it does, where, and a verdict (correct, partial, wrong, absent, not established) with the evidence. | review |
| 6 | **Every rule id, one home.** Each rules doc has a rule map whose CR column covers its group's ids exactly once. | `check.py` |
| 7 | **Speed is part of the design.** Each mechanism names its read-set, its write-set, its cost per transition and its allocations (none in core crates; a sign-off id elsewhere). | review |
| 8 | **Copy nothing.** No code from any engine, no CR text beyond rule titles, no card text. Paraphrase in your own words. | review |
| 9 | **Scope.** Only the engine suite in [hld/00-overview.md](hld/00-overview.md). No work outside it is mentioned. | review |

</details>

## Tools

```sh
python3 tools/spike/index.py              # build .spike/index.json from the pins (0.2 s)
python3 tools/spike/refs.py 613           # every rule id in group 613: CR text to read, gorge row, cited source links
python3 tools/spike/refs.py 702.19 --brief
python3 tools/spike/check.py              # every id has exactly one home; diagrams; pinned links
python3 tools/spike/check.py --labels     # also list every diagram label over the word limit
python3 tools/spike/layout.py             # render docs/hld/layouts/*.toml byte layouts to docs/hld/img/*.svg
python3 tools/spike/layout.py --check     # fail if an SVG is missing or stale, or a record's fields miss its size
python3 tools/spike/site.py .spike/page.html            # build the review page from every doc
python3 tools/site/build.py OUT_DIR                      # build the GitHub Pages site; fails on a broken link or anchor
python3 tools/spike/render_check.py "$PWD/.spike/page.html"  # absolute path; render every Mermaid diagram, list failures
python3 tools/spike/prose_check.py --all     # walls of text and long open tables, worst page first (report only)
```

The CR text is fetched locally (`.cr/`, gitignored) and is for reading only.
Byte layouts are TOML specs in `hld/layouts/` (a `[record]` grid or a `[map]` of
regions), embedded as `![<record>, <size> bytes](img/NN-<record>.svg)`.

### Folds

A fold keeps reference detail one click away. The site renders it as a closed
disclosure with its summary line; GitHub renders the same Markdown the same way.

```html
<details>
<summary>Byte ledger: 41 rows</summary>

| Record | Size |
|---|---|
| ... | ... |

</details>
```

| Part | Rule |
|---|---|
| summary | one line: what is inside and how big ("Every event kind: 75 rows"); `prose_check.py` checks a stated row count |
| inside | any Markdown: tables, code, Mermaid, byte-layout figures, headings; links to anchors inside still work and open the fold |
| main table | the one table a reader comes for stays open: a `<!-- main-table -->` line just above it; in a rules doc the rule map is the default |
| site | an "Expand all" button per page; a link, a search hit or printing opens the folds it needs |

### Diagram vocabulary

Every flowchart on the site is drawn in one theme (`tools/site/assets/diagrams.js`, colours from
the `--dg-*` tokens in `site.css`, light and dark). The shape says what a node is; a class adds
what the shape cannot.

![The six node kinds of a flowchart on the site: a step, data, a shared store, a decision or check, an outside engine or tool, and the point of the picture.](img/readme-vocab.svg)

<details>
<summary>Full numbers: diagram vocabulary, 6 rows</summary>

| Node | Write it as | Drawn as |
|---|---|---|
| step (the default) | `A["apply one action"]` or `:::step` | teal outline, soft teal card |
| data, a record or bytes | `B[("store")]` (cylinder) or `:::data` on a box | blue outline, soft blue card |
| store, persisted or shared | `:::store` | blue, heavier outline |
| decision or check | `C{"dirty?"}` (diamond) or `{{"check.py"}}`, or `:::decision` | amber outline, soft amber card |
| external engine or tool | `:::engine` | grey dashed outline, muted text |
| the point of the picture | `:::key`, one or two nodes per diagram at most | filled teal, light text |

</details>

Subgraphs are regions (cadence, crate groups, sides of a boundary): a quiet panel with a small
label. A dotted edge (`-.->`) is a read or a weak link; a solid edge is a call or a flow. The
classes are defined by the site, so a diagram never writes its own `classDef` for them; on
GitHub they render unstyled.

## Pin changes

| CR pin | Ids | What moved in the docs |
|---|---|---|
| 2026-11-06 (from 2026-09-25) | 3,311 to 3,329: 135 added, 117 removed, 263 renumbered | Meld cards left 712 for a new group 713, so 713 to 733 became 714 to 734 and five rules docs were renamed (712-714, 715-723, 724-730, 731-732, 733-734); transform rules moved from 712 to 701.27 and 701.28; 605.1a: an ability whose own cost or effect moves a card to or from a library is not a mana ability (605, 02, 05); new 508.4e, 700.17, 701.72 (assimilate), 702.196 (beam me up), 903.5e (old 903.5e is 903.5f); 614.13a widened and old 614.13b removed |

## References

- Comprehensive Rules at the pin: the URL in [`tools/spike/pins.toml`](../tools/spike/pins.toml); the text stays local.
- [Magic rules blog: mana abilities](https://magic.wizards.com/en/news/feature/magic-rules-blog-mana-abilities) (2026-11-19): the 605.1a library criterion.
- [The Hobbit update bulletin](https://magic.wizards.com/en/news/announcements/the-hobbit-update-bulletin): the Comprehensive Rules changes of the 2026-11-06 release.
