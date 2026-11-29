# gaussian on one page: the series map

gaussian is a rules-first Magic: The Gathering engine suite in Rust (Apache-2.0,
[mtg-by-numbers/gaussian](https://github.com/mtg-by-numbers/gaussian)). A game is
an immutable **program**, a flat **store** and a **control stack** inside the store.
This series shows how it is designed and how it is being built.

Links to gaussian's docs are pinned to main at
[`2eb1c23`](https://github.com/mtg-by-numbers/gaussian/tree/2eb1c23c251d97400f3e1542a61384c8fe13c918);
links to gorge are pinned to
[`28d54c5`](https://github.com/adams-shaun/gorge/tree/28d54c578e2addac839f9cc5b159087290a9160e).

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

## Reading order

<details>
<summary>Full numbers: reading order, 13 rows</summary>

| # | Article | Read it for | Status |
|---|---|---|---|
| 00 | The series map (this page) | the crates and the build vs run split | done |
| 01 | [What gorge and dirac taught us](01-gorge-lessons.md) | each lesson, the decision it became, and its enforcement | done |
| 02 | [From oracle text to bytes](02-oracle-text-to-bytes.md) | the front-end pipeline, one invented card end to end | done |
| 03 | [What it lowers to](03-what-it-lowers-to.md) | the program: ops, filters, keyword templates, counts | done |
| 04 | [Why effects are routines](04-effects-are-routines.md) | data vs programs, and what happens to a card we cannot lower | done |
| 05 | [One door](05-one-door.md) | the store, `emit`, undo marks, the log | done |
| 06 | [Frames, not call stacks](06-frames.md) | the control stack and resumable decisions | done |
| 07 | [Proving the rules](07-proving-the-rules.md) | scenarios, the CR ledger, the static gate | done |
| 08 | [Building it with agents](08-building-with-agents.md) | waves, reviews, fix-forward, and what broke | done |
| 09 | [Copy, undo or play it out](09-search-copy-undo-playout.md) | what a search step costs, redeals and runouts, and self-play throughput | done |
| 10 | [Intents in, views out](10-wire-protocol-and-clients.md) | the wire protocol, what a seat is told, and what a client is for | done |
| 11 | [Anatomy of a reference server](11-anatomy-of-a-reference-server.md) | the server's pieces, one answer through the code, its tests and limits | done |
| 12 | [From reference server to service](12-from-reference-server-to-service.md) | the plan for users, stored games and history | done |

</details>

```mermaid
flowchart LR
  A00["00 map"] --> A01["01 lessons"]
  A01 --> A02["02 front end"] --> A03["03 program"] --> A04["04 routines"]
  A01 --> A05["05 store"] --> A06["06 frames"]
  A04 --> A07["07 proving"]
  A06 --> A07 --> A08["08 agents"]
  A06 --> A09["09 search"]
  A06 --> A10["10 wire"] --> A11["11 server"] --> A12["12 service"]
```

Readers who know compilers can start at 02. Readers who care about
data-oriented design can start at 05. Everyone should read 01 first: it says why
the design looks the way it does.

## Outlines

Each article below lists its sections and its visuals. Visuals carry the content;
prose connects them.

### 01 What gorge and dirac taught us
- Sections: two engines in one repo; the lessons table; mutation and replay;
  identity and undo; speed; coverage and licensing; what we did not take.
- Visuals: lessons table (problem → decision → enforcement); flowchart of gorge's
  undo by compensating event vs gaussian's undo mark; xychart of object and state
  bytes (gorge object, dirac state, gaussian slot, gaussian store); table of the
  reference engines' verdicts; flowchart of class census vs whack-a-mole.

### 02 From oracle text to bytes
- Sections: the pipeline; why our own IR; pinned face releases; readings and
  selections; refusals; one invented card through every stage.
- Visuals: pipeline flowchart with each stage's input and output; decisions table
  (our IR vs `oracle-ir`); readings flowchart; refusal-kind table; the invented
  card's stage-by-stage table; sequence diagram of front end, compiler and link.

### 03 What it lowers to
- Sections: the program; card definitions and faces; abilities; routines and ops;
  operand modes; filters and signatures; keyword templates; the name table;
  counts against other engines.
- Visuals: record-relationship flowchart; record size table; the op byte grid;
  op groups xychart (109 ops in nine groups); opcode map flowchart; effect and
  filter vocabulary xycharts; filter test walkthrough table.

### 04 Why effects are routines
- Sections: data or program; statics as records; one-shots as routines (608.2c
  order, branches, loops, suspensions); keywords as templates; no per-card
  scripts; what we cannot lower.
- Visuals: classification flowchart; table of ability kind → form; a routine
  listing for an invented card; evaluation-model comparison table; refusal and
  deferral flowchart; reserved-opcode table.

### 05 One door: the byte store, events and undo
- Sections: the store's budget; the byte ledger; `emit` and folds; dirty bits and
  generations; the undo mark; the `Full` log ring and chain hash.
- Visuals: store map byte grid by region; ledger xychart (bytes per region);
  `emit` flowchart; four-phase batch flowchart; undo-mark flowchart; journal
  modes table; chain-hash vector table.

### 06 Frames, not call stacks
- Sections: why a decision must be data; the byte stack; the frame table;
  `step` and `apply`; the legal list; Turn, Step and Priority; the `Replace` frame.
- Visuals: frame state machine; frame size xychart; `apply` flowchart; action-code
  table; comparison table against Forge, XMage, gorge and phase.rs.

### 07 Proving the rules
- Sections: scenarios as data; the CR ledger and its status rule; `follows` over
  time; mutation checks; the static gate's tiers and ratchet.
- Visuals: scenario lifecycle flowchart; ledger status table; `follows` xychart
  by PR; gate tier table; ratchet flowchart.

### 08 Building it with agents
- Sections: waves on disjoint files; briefs and handoffs; the gate and
  auto-merge; independent review after each wave; fix-forward; the decision
  journal; what broke and what fixed it.
- Visuals: wave timeline (gantt or flowchart); PRs-per-wave xychart; findings by
  severity xychart; `follows` xychart; lessons table (incident → fix).

### 09 Copy, undo or play it out
- Sections: what a search needs from a rules engine; copy, undo and replay
  compared, with the crossover depth; hidden information and redeals; runouts
  and decision elision; why this decides self-play throughput (a worked
  budget); what gaussian chose and what is open.
- Visuals: search-sim loop flowchart; the three restore paths; undo and replay
  flowcharts; redeal flowchart; charts (generated by
  `tools/bench/article_charts.py`) of copy cost, state bytes, undo per event,
  measured sim cost by depth (both counters), the same-decks game, decisions per game, games per
  core-hour and the baseline history; decision and budget tables.

### 10 Intents in, views out
- Sections: the shape; one decision round; the message set; a worked exchange;
  why intents only; why a list of options; what each seat is told and never
  told; setup plus answers is the whole game; why JSON lines first; versioning;
  what a client is for; kinds of client.
- Visuals: client and server flowchart; sequence diagram of one decision round;
  message table; client-claims vs server-checks table; legality flowchart;
  visibility flowchart; determinism flowchart; transport table.

### 11 Anatomy of a reference server
- Sections: the pieces; the life of one answer; threading and waiting; where it
  allocates; the tests that pin its promises; honest limits today.
- Visuals: component flowchart; piece table (file, responsibility, does not);
  sequence diagram and step table of one answer; thread and lock flowchart;
  xychart of one answer's instructions; test table; limits table.

### 12 From reference server to service
- Sections: what is kept and added; one idea (the record re-run); the catch
  (version pins); what players will notice; the road.
- Visuals: kept vs added table; record flowchart; feature table; phase table.
  The plan itself is design topic [18](../hld/18-production-service.md).
