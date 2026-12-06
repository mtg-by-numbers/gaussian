# <Topic>

<!-- Template for docs/hld/NN-<slug>.md. Delete these comments.

A design doc says how the part works now. It is not a history of how it got there,
and it holds no to-do list: no "built in build 2", no audit, review or pull-request
ids, no dated decisions, no "used to", no status the Roadmap page holds. An open
question is a GitHub issue, not a section. A new term is a row in docs/glossary.md,
a new module is a row of the module map in docs/hld/00-overview.md, and a story is
an issue; none of them is a section here.

Lead = the design decision in one or two sentences, with its key number. Terms from
docs/glossary.md only. Add the doc's short nav title to TITLES in tools/site/nav.py. -->

## Rules designed here

<!-- The CR ids and ranges this topic designs, and the rules/ docs that point here. -->

## HLD

<!-- Figures are hand-drawn coloured SVGs in docs/hld/img/NN-<topic>.svg, each linked by a Markdown image
whose path is img/NN-<topic>.svg, not Mermaid (only a chart a test parses stays Mermaid, like the first ops chart of 02). Palette: blue, red, green, amber;
every fill has a dark-mode variant; text reads 11 to 14 px at 740 px wide; colour is explained by a legend or direct
labels. Copy the style of the figures already in docs/hld/img/. -->

### Context

<!-- Figure: where this mechanism sits: crates, frames, views, events it touches. -->

### Flow

<!-- Figure: the main procedure, one lane per module, left to right. -->

### Decisions

| Decision | Chosen | Alternatives | Why (refs) |
|---|---|---|---|

## LLD

### Data

<!-- Figure: store records and view entries with field widths. -->

<!-- Byte budget per record and in total at 4 and 8 seats. -->

### Algorithms

<!-- One flowchart or at most 25 lines of pseudocode per algorithm; state its cost. -->

### Read-sets and write-sets

| Element | Reads (facets) | Writes (facets) |
|---|---|---|

### Incremental behaviour

<!-- What dirties what; which entries refresh; a stateDiagram-v2 for lifecycles. -->

### Cost and allocation

<!-- Expected work per transition (ops, probes, entries refreshed). Allocations: none in
gx-core and gx-view; elsewhere, each one names its alloc_scope id and pool. Measured
numbers are the Benchmarks pages'; link them, do not copy them. -->

### Invariants and verify

<!-- What verify recomputes from scratch and compares; asserts. -->

### Failure modes

| Case | CR | Handling |
|---|---|---|

## How the reference engines do it

<!-- For gorge, Forge, XMage and phase.rs: where (pinned links from tools/spike/refs.py or
your own reading at the pinned sha), how (a small diagram if the approach differs from ours),
and a verdict with evidence. A chart for anything numeric that compares engines or
compares gorge's statuses across this topic's rules (tools/spike/refs.py --stats). -->

<!-- A comparison is a hand-drawn SVG, not a bar chart: a dot-and-interval chart or a dumbbell with colour for meaning,
saved under img/ beside the doc and embedded as an image with a one-sentence caption. -->

| Engine | Where | Approach | Verdict | Evidence |
|---|---|---|---|---|

## What we take and what we avoid

## Scenarios

| Scenario | Proves |
|---|---|
