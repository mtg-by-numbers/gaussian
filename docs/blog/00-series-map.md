# The crate map

A game in gaussian is an immutable **program**, a flat **store** and a **control stack**
inside the store. This page draws the crates that hold them, what runs at build time and
what at run time, and one transition through the core.

Links to gaussian's docs are pinned to main at
[`2eb1c23`](https://github.com/mtg-by-numbers/gaussian/tree/2eb1c23c251d97400f3e1542a61384c8fe13c918).

## The crate graph

<figure class="strip"><ol>
<li><b>Build time</b><span>gx-front, gx-ir, gx-compile make gx-prog, the program</span></li>
<li class="hi"><b>Core: no_std, no alloc</b><span>gx-state store and events, gx-view views, gx-core frames and act</span></li>
<li><b>Edge: signed-off allocation</b><span>gx-blob, gx-oracle, gx-scenario, gx-log, gx-search, gx-server, gx-bench; for nets gx-encode, gx-infer, gx-simd, gx-train (<a href="34-nets-plug-in.md">article 34</a>)</span></li>
</ol><figcaption>Crates fall in three tiers: build time makes the program, a core that never allocates runs it, and edge crates use the core.</figcaption></figure>

Each tier uses only the tiers before it. The three core crates form no cycle
([D3](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/00-decisions.md)).
The full graph, with every module, is in
[00-overview.md](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/00-overview.md).

## Build time and run time

<details>
<summary>Full numbers: build time and run time, 6 rows</summary>

| | Build time | Run time |
|---|---|---|
| Crates | `gx-front`, `gx-ir`, `gx-compile` | `gx-state`, `gx-view`, `gx-core` |
| Input | Oracle text, through oracle-grammar | a linked program and a seat's action |
| Output | a program: bytes | events, a decision and its legal list |
| Allocation | signed-off scopes (`front.parse`, `compile.card`, ...) | none: `no_std`, no `alloc` |
| Runs | once per Oracle update, once per card, once per game (link) | once per transition |
| Changes when | a card's text or the IR changes | never: the program is read-only |

</details>

## One transition

```mermaid
sequenceDiagram
  participant Seat
  participant Core as gx-core
  participant State as gx-state
  participant View as gx-view
  Seat->>Core: apply(action)
  Core->>View: probe indexes
  Core->>State: emit events
  State-->>View: dirty bits
  Core->>View: read candidates
  Core-->>Seat: decision, legal list
```
