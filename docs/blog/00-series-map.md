# The crate map

A game in gaussian is an immutable **program**, a flat **store** and a **control stack**
inside the store. This page draws the crates that hold them, what runs at build time and
what at run time, and one transition through the core.

Links to gaussian's docs are pinned to main at
[`2eb1c23`](https://github.com/mtg-by-numbers/gaussian/tree/2eb1c23c251d97400f3e1542a61384c8fe13c918).

## The crate graph

```mermaid
flowchart TB
  subgraph build[Build time]
    front[gx-front] --> ir[gx-ir] --> compile[gx-compile] --> prog[("gx-prog<br/>program")]:::store
  end
  subgraph core["Core: no_std, no alloc"]
    state["gx-state<br/>store, events"]:::key --> view["gx-view<br/>views"]:::key --> corec["gx-core<br/>frames, act"]:::key
    state --> corec
  end
  prog --> view & corec
  subgraph edge[Edge: signed-off allocation]
    blob[gx-blob] --> oracle[gx-oracle]
    scen[gx-scenario] --> oracle
    log[gx-log]
    search[gx-search]
    server[gx-server]
    bench[gx-bench]
  end
  state --> blob
  corec --> scen & log & search & server & bench
```

Arrows point from a crate to its users. The three core crates form no cycle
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

```mermaid
flowchart LR
  subgraph B["build: allocates"]
    OT[("Oracle text")] --> FE["front end"] --> IR[("IR")] --> CP["compile, link"]
  end
  CP --> PG[("program bytes")]
  subgraph R["run: no allocation"]
    ST[("store")] --> STEP["step / apply"]
    PG --> STEP
    STEP -->|"emit"| ST
    STEP --> DEC(["decision"])
  end
```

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
