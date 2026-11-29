# <Topic> (HLD to LLD)

<!-- Template for docs/hld/NN-<slug>.md. Delete these comments. Lead = the design
decision in one or two sentences, with its key number. Terms from docs/glossary.md only. -->

## Rules designed here

<!-- The CR ids and ranges this topic designs, and the rules/ docs that point here. -->

## HLD

### Context

```mermaid
flowchart LR
  %% where this mechanism sits: crates, frames, views, events it touches
```

### Flow

```mermaid
sequenceDiagram
  %% the main procedure, one participant per module
```

### Decisions

| Decision | Chosen | Alternatives | Why (refs) |
|---|---|---|---|

## LLD

### Data

```mermaid
classDiagram
  %% store records and view entries with field widths
```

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
gx-core and gx-view; elsewhere, each one names its alloc_scope id and pool. -->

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

```mermaid
xychart-beta
  title "..."
  x-axis [...]
  y-axis "..." 0 --> 10
  bar [...]
```

| Engine | Where | Approach | Verdict | Evidence |
|---|---|---|---|---|

## What we take and what we avoid

## Scenarios

| Scenario | Proves |
|---|---|

## Epics and stories

<!-- The GitHub work this design yields: one epic, its stories, each with an area/* label. -->

| Item | Kind | Label | Done when |
|---|---|---|---|

## Open questions

## Glossary additions

## Module map additions
