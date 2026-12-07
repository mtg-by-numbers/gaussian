---
name: docs-pages
description: Write or generate a gaussian docs page the owner will accept - something to look at first, long tables in closed "Full numbers" folds, themed Mermaid or a hand-drawn SVG, numbers from the optimised build, the lints, the site build and a headless screenshot looked at before landing. Use for any change under docs/ and for any generator that writes a page.
---

# Docs pages

The owner's rule: every page leads with something to look at, and no wall of text. The full rules are `docs/README.md` ("Rules for every doc", "Folds", "Diagram vocabulary"); this page is the checklist.

![The docs-page loop: write or generate, run the page checks, build the site, take a screenshot in light and dark, and only land when it looks right.](../../img/skill-docs-pages.svg)

## Checklist

<!-- main-table -->
<details>
<summary>Full numbers: docs-pages table, 6 rows</summary>

| Rule | How |
|---|---|
| a picture leads | a chart, a diagram or a few headline numbers within the first screen; the opening says what the page is for in at most three sentences |
| long tables fold | over the limit in `docs/README.md` rule 2: a closed `<details>` whose summary starts "Full numbers:" and states its row count; one main table per page may stay open, marked `<!-- main-table -->` |
| diagrams use the theme | a design doc's Mermaid uses node shapes and classes (`:::key`, `:::data`, `:::store`, `:::engine`, `:::decision`) from "Diagram vocabulary"; labels of a few words; no `classDef` of your own; quote labels holding parentheses, colons or semicolons. Any other page draws its figure as a coloured SVG under `img/` (teal the point, blue data, amber a check, red a failure) |
| comparisons are charts | a hand-drawn SVG (dot-and-interval, dumbbell, small multiples, a stacked share) or a table when the values are of different kinds; never a single-colour bar, an `xychart-beta` or a comparison in prose |
| numbers name their source | optimised release build, the commit, the command; generated pages change only through their generator |
| words | glossary terms only; rule ids, never rule or card text; nothing outside the engine suite |

</details>

## Commands

```sh
python3 tools/spike/check.py               # homes, diagrams, pinned links, scope words, open tables
python3 tools/site/walls.py --check        # open tables over the limit (also run by check.py)
python3 tools/spike/prose_check.py --all   # walls of prose, worst page first (report only)
python3 tools/site/build.py .spike/site    # the site; fails on a broken link or anchor
```

Pages under `docs/` one directory deep are rendered (`tools/site/build.py`, `plan()`); deeper files are not, and a link from a rendered page to an unrendered `.md` file is a broken link: link to its directory instead.

## The screenshot

Look at every page you changed before it lands. With any Chromium-family browser (`BROWSER` is its command, for example `google-chrome` or `chromium`):

```sh
mkdir -p .spike/shots
"$BROWSER" --headless=new --hide-scrollbars --window-size=1300,2400 --virtual-time-budget=8000 \
  --screenshot="$PWD/.spike/shots/PAGE.png" "file://$PWD/.spike/site/PATH/PAGE.html"
```

Never pass `--no-sandbox`. Keep shots under the worktree's `.spike/shots`. Then open the image and check: the picture leads; diagrams rendered (no raw Mermaid, no empty nodes); no open table over the limit; no clipped labels or table columns. Fix what is wrong in the source or its generator, rebuild, look again.
