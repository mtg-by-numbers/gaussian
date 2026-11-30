# gaussian HLD: overview and module map

gaussian is a rules-first Magic engine suite in Rust. A game is an immutable
**program**, a flat **store** and a **control stack** inside the store. Every
mutation is an **event** with a static write-set.

Every derived fact is a **view** in the `derived` buffer with a read-set,
refreshed when read while dirty. This doc fixes the crates, the module map (the
only legal values for a rule's home) and the step loop. Terms:
[glossary](../glossary.md); where a topic disagrees, the [lead
decisions](00-decisions.md) win.

## The suite

```mermaid
flowchart LR
  subgraph build[Build time]
    front[gx-front] --> ir[gx-ir] --> compile[gx-compile] --> prog[("gx-prog<br/>program")]:::store
  end
  subgraph core["Core: no_std, no alloc"]
    state["gx-state<br/>store, events, journal"]:::key --> view["gx-view<br/>derive, views"]:::key
    view --> corec["gx-core<br/>exec, frames, act"]:::key
    state --> corec
  end
  prog --> view & corec
```

The edge crates build on the core; only they may allocate, and only under a signed-off scope.

```mermaid
flowchart LR
  state["gx-state"]:::key
  view["gx-view"]:::key
  corec["gx-core"]:::key
  subgraph edge[Edge: signed-off allocation only]
    blob[gx-blob] --> oracle[gx-oracle]
    enc[gx-encode]
    log[gx-log]
    scen[gx-scenario] --> oracle
    bench[gx-bench]
    infer[gx-infer] --> search[gx-search]
    server[gx-server] --> client[gx-client]
    server --> web[gx-web]
    scen --> web
    log --> server
    bench --> server
  end
  state --> blob
  view --> enc
  corec --> log & scen & bench & infer & search & server
  galloc[gx-alloc] -.-> edge
```

Arrows point from a crate to the crates that use it. The three core crates form
no cycle ([D3](00-decisions.md)): `gx-state` holds the layouts, event kinds and
`emit`; `gx-view` derives views from it; `gx-core` runs frames and calls both.
Bazel builds everything; `Cargo.toml` lists dependencies for `crate_universe`
and rust-analyzer.

## Module map

A rule's **home** is one row of this table plus a **mechanism**. A doc that
needs a module not listed proposes it under *Module map additions*.

<!-- main-table -->
<details>
<summary>Full numbers: module map, 64 rows</summary>

| Crate | Module | Owns | Mechanisms |
|---|---|---|---|
| `gx-front` | `ogram` | Oracle text to IR through oracle-grammar | `front` |
| | `readings` | the selection file and the refusal list | `front` |
| `gx-ir` | `card`, `ability`, `effect`, `filter`, `cost`, `keyword`, `value` | the typed IR | `front` |
| `gx-compile` | `filter` | filter to signature clauses + residual; read-sets | `compile` |
| | `routine` | effects, costs, conditions to routines | `compile` |
| | `keyword` | keywords expanded into abilities, statics, replacements, checks | `compile` |
| | `layout` | card definition layout, face tables | `compile` |
| | `link` | doc comment only: a game's program is linked in `gx-bench::real_cmdr::link` (pool, deck lists, legality word, `RealBook::of`) | `compile` |
| `gx-prog` | `op` | the op set and its 8-byte encoding | `op` |
| | `card`, `table` | card definitions, deck facts, static tables (types, subtypes, counters, colours, names) | `table` |
| | `filter` | filter records, clauses and read-sets | `filter` |
| | `format` | format rows (one per format; Free-for-All and two-player are columns), the legality word, deck checks (CR 903.5, 903.12) | `table`, `check` |
| `gx-state` | `store` | store and `derived` layouts, facets, slots, ObjRef, store records and pools | `table` |
| | `zone` | zone membership, segments and order (CR 400) | `event` |
| | `event` | event kinds, write-sets, `emit`, event batches | `event` |
| | `journal` | `NoJournal`, `Undo`, `Full`; the undo mark and mark buffer | `event` |
| | `rng` | `ChanceSource`: `Rng` live, `Tape` scripted, `Search`; `Chance` events | `event`, `op` |
| | `scratch` | the per-thread `Scratch` layout (walk, solver, staging) | `table` |
| | `nest` | the `Nest` layout for subgames: one store and one `derived` per depth, the depth (CR 730, [15](15-everything-in.md)) | `table` |
| `gx-core` | `exec` | the op interpreter | `op` |
| | `act` | probe, `Replace` frame, `emit`, observe, combat check | `event` |
| | `control` | the frame byte stack: header, push, pop | `frame` |
| | `control::game` | `Game`: start, mulligan, end, departures | `frame` |
| | `control::turn`, `control::step` | `Turn`, `Step` (CR 500 to 514) | `frame` |
| | `control::priority` | `Priority`, pass counter, `apply_run` (CR 117, 733) | `frame` |
| | `control::cast`, `control::activate` | `Cast`, `Activate` (CR 601, 602, 605) | `frame` |
| | `control::resolve` | `Resolve` (CR 608) | `frame` |
| | `control::choose` | `Choose`: every player choice inside a frame | `frame`, `decision` |
| | `control::trigger` | `TriggerOrder`: putting triggers on the stack (CR 603.3) | `frame` |
| | `control::sba` | `Sba`: the state-based action loop (CR 704) | `frame`, `check` |
| | `control::replace` | `Replace`: CR 616.1 order and choices | `frame`, `decision` |
| | `control::combat` | `DeclareAttackers`, `DeclareBlockers`, `CombatDamage` (CR 506 to 511) | `frame` |
| | `control::combat::solver` | requirement maximum and extendability tests | `check` |
| | `control::subgame` | `Subgame`: a game inside a game (CR 728.6, 730, [15](15-everything-in.md)) | `frame` |
| | `replace` | the `repl_index` probe and replacement routines (CR 614 to 616) | `index`, `op` |
| | `trigger` | observe: events to triggered abilities, delayed triggers | `index` |
| | `mana` | mana pool, payment, restrictions | `op`, `check` |
| | `cost` | cost totals and payment order (CR 601.2f to h, 118) | `op`, `check` |
| | `target` | target legality and rechecks (CR 115, 608.2b) | `check` |
| | `legal` | the legal list at a decision | `decision` |
| | `verify` | full recompute and compare (feature) | `check` |
| `gx-view` | `chars` | CR 613 characteristics and signatures | `view` |
| | `ce` | the continuous effect set, dependencies (CR 611, 613.8) | `view` |
| | `trig_index`, `repl_index` | kind-mask buckets for triggers and replacements | `index` |
| | `sba_cand` | objects and seats that may need a state-based action | `view` |
| | `mana_potential` | what each seat could pay (Hall's condition) | `view` |
| | `cast_cand` | castable and activatable candidates | `view` |
| | `seat_view` | what each seat may know | `view` |
| | `derive` | pull-based refresh, dependency order | `view` |
| `gx-blob` | `schema`, `codec`, `diff` | the canonical state blob | `table` |
| | `canon` | canonical order (CIx) by colour refinement | `table` |
| | `redact` | a blob to a seat blob | `view` |
| `gx-log` | `log`, `replay` | event logs, replays | `event` |
| `gx-encode` | `schema`, `encoder`, `view`, `registry`, `rows`, `kit` | encoders by name and schema hash: the seat view they read, the registry, the reference `rows/1`, the conformance kit ([22](22-encoders.md)) | `view`, `check` |
| `gx-scenario` | `dsl`, `run`, `ledger` | scenarios and the CR ledger | `check` |
| `gx-search` | `fork`, `determinise`, `tree` | search | `decision` |
| `gx-infer` | `evaluator`, `net` | the `Evaluator` trait search calls; a net header's encoder resolve ([22](22-encoders.md)) | `decision`, `check` |
| `gx-oracle` | `gorge`, `forge`, `xmage`, `phase`, `differ` | exporters to the state blob, cross-engine runs | `check` |
| | `harness` | the process protocol the four harnesses share | `check` |
| `gx-server` | `session` | four-seat sessions, seats, the whole-board combat form as multi-id answers (no shortcut proposals yet); the other modules are listed in [17](17-wire-protocol.md#module-map-additions) | `decision` |
| `gx-client` | `wasm`, `adapter` | the browser client and the gorge client adapter (`term`: [17](17-wire-protocol.md#module-map-additions)) | `decision` |
| `gx-web` | `serve`, `http`, `table`, `ask`, `board`, `frames`, `out`, `demo` | the reference web client's server over `gx-server` sessions; `demo` serves invented cards through `gx-scenario` | `decision`, `table` |
| `gx-bench` | `transition`, `suite` | instruction counts per transition (differenced counts) | `check` |
| `gx-alloc` | `check`, `pool` | allocation sign-off, memory pools over jemalloc | `table` |

</details>

## One transition

```mermaid
sequenceDiagram
  autonumber
  participant Seat
  participant Exec as gx-core exec
  participant Act as gx-core act
  participant Emit as gx-state emit
  participant Derive as gx-view derive
  Seat->>Exec: apply(action)
  loop until a frame needs a decision
    Exec->>Act: act(event)
    Act->>Derive: probe repl_index
    Derive-->>Act: fresh bucket
    Act-->>Exec: push Replace, maybe suspend
    Act->>Emit: final events
    Act->>Derive: observe trig_index
    Act->>Emit: TriggerPend per match
  end
  Exec->>Derive: read cast_cand
  Exec-->>Seat: decision, legal list
```

`act` is the only caller of `emit` ([D4](00-decisions.md)). A `Replace` choice
suspends the op, which restarts at its pc and reads the frame's result.
`emit` journals, writes the store, sets dirty bits and bumps generations; it
never probes or derives.

A transition never rebuilds state. Its cost is proportional to the facets the
events wrote and the view entries then read while dirty. Budgets: none fixed
yet (operator, 11-28): instruction counts per transition are measured from
day one and numbers are set after the first week.

## The incremental loop

```mermaid
flowchart LR
  subgraph write[emit: write side]
    E[event kind] -->|static write-set| W[("store facets")]
    E --> D[("dirty bits,<br/>generations")]
  end
  subgraph read[derive: pull side]
    R[read view entry] --> Q{entry dirty?}
    Q -- no --> K[cached entry]
    Q -- yes --> U["refresh: ce,<br/>chars, indexes"]
    U --> K
  end
  D -.-> Q
  W --> U
```

`emit` only marks; nothing is recomputed until something reads. A read of a
dirty entry refreshes it in dependency order: `ce`, then `chars` and signatures,
then the indexes and candidate views. Under `verify`, every view is also
recomputed from nothing and compared.

## The store

```mermaid
flowchart LR
  P[("program<br/>immutable, shared")] --> G{{a game}}
  S[("store<br/>canonical rules state<br/>blob, hash, undo")] --> G
  D[("derived<br/>views, dirty bits, generations<br/>rebuilt by verify")] --> G
  G -->|fork| F["two memcpys:<br/>store + derived"]
  X[("Scratch<br/>per thread, never forked")] -.-> G
```

A game is a shared program plus two flat, pointer-free `Copy` buffers. The
store holds only rules state; `derived` holds everything computed from it.
`Scratch` is working memory owned by the caller of `step()`, outside both
([D2](00-decisions.md)). `N` is a const seat count up to 8 (operator, 11-28).
The four-seat store ceiling is 128 KB ([D17](00-decisions.md)); regions, the slot
record and the byte ledger, with every total, are in [store, identity and zones](01-store-identity-zones.md#data).

![store and derived by region, at four and eight seats](img/store-map.svg)

## Cross-engine replication

```mermaid
sequenceDiagram
  participant R as reference engine
  participant X as gx-oracle harness
  participant B as gx-blob
  participant G as gaussian
  R->>X: game at decision k
  X->>B: blob k
  B->>G: import blob k
  X->>R: actions k+1..k+m
  X->>G: the same actions
  R->>X: blob k+m
  G->>B: blob k+m
  X->>B: diff both blobs
  B-->>X: differing facets
```

The reference engines are gorge, Forge, XMage and phase.rs. A divergence at
step 4,000 replays from the step-3,999 blob alone. The blob names objects by
canonical index, not by any engine's ids, and carries only rules state; see
[state blob and cross-engine replication](12-state-blob.md).

## Allocation

```mermaid
flowchart LR
  A[allocation request] --> C{"core crate?"}
  C -- yes --> N[impossible]
  C -- no --> S{"signed-off scope id?"}
  S -- no --> F[allocator fails test]
  S -- yes --> P[("memory pool<br/>over jemalloc")]
```

The core crates are `no_std` without `alloc`. Elsewhere every allocation sits
in an `alloc_scope!` listed in `alloc/signoffs.toml`; memory pools are store
slabs, search nodes, the encoder batch arena and log rings
([speed and allocation](14-speed-alloc.md)).

## Core topics

Hard mechanisms, each written from HLD down to LLD in its own doc.

<details>
<summary>The core topics, their CR groups and what each holds: 17 rows</summary>

| # | Doc | CR | Holds |
|---|---|---|---|
| 00 | [lead decisions](00-decisions.md) | none | D1 to D24: the rulings that settle conflicts between topics |
| 01 | [store, identity and zones](01-store-identity-zones.md) | 109 to 111, 400 to 408, 400.7 | store layout, ObjRef, zone moves, LKI, fork, undo, the byte ledger |
| 02 | [IR, program and filters](02-ir-program-filters.md) | 112, 113, 115, 207, 208 | oracle-grammar to IR, compile, ops, signatures, read-sets |
| 03 | [events, journal and determinism](03-events-journal.md) | 701 (actions as events), 104.4 | the event catalogue, `emit`, write-sets, journal, random results, replay |
| 04 | [turn, priority and the control stack](04-control-stack.md) | 116, 117, 500 to 514 | the frame table, priority, steps, decisions |
| 05 | [casting, activating and resolving](05-cast-resolve.md) | 601, 602, 605, 606, 608, 118, 106 | the cast frame, costs, mana payment, resolution |
| 06 | [continuous effects and layers](06-layers.md) | 604, 611, 612, 613 | `ce`, `chars`, dependencies, derive |
| 07 | [replacement and prevention](07-replacement.md) | 614, 615, 616, 120 | `repl_index`, `act`'s probe, the `Replace` frame |
| 08 | [triggered abilities](08-triggers.md) | 603 | `trig_index`, observe, LKI, delayed and state triggers, ordering |
| 09 | [state-based and turn-based actions](09-sba.md) | 703, 704 | `sba_cand`, the `Sba` frame |
| 10 | [combat](10-combat.md) | 506 to 511 | declarations, requirements and restrictions, damage |
| 11 | [copies, faces and merged permanents](11-copy-faces.md) | 707 to 712, 716, 719, 721, 731 | copiable values, faces, face-down, mutate |
| 12 | [state blob and cross-engine replication](12-state-blob.md) | 400.2, all hidden zones | `gx-blob`, exporters, differ, seat view |
| 13 | [multiplayer and Commander](13-multiplayer.md) | 800 to 811, 903 | range of influence, leaving players, commander rules |
| 14 | [speed and allocation](14-speed-alloc.md) | none | budgets, measurement, `gx-alloc`, memory pools, `Scratch` |
| 15 | [everything in](15-everything-in.md) | every deferred id | landing plans that only add, reserved capacity, card coverage by format |
| 16 | [scenarios and the CR ledger](16-scenarios.md) | none | the scenario file format, the run loop over the `Engine` trait, ledger statuses, tickets, affected scenarios |
| 17 | [sessions and the wire protocol](17-wire-protocol.md) | none | `gx-server` sessions, the JSON-lines protocol, seat views on the wire, bot seats, the terminal client |
| 18 | [production service (planning)](18-production-service.md) | none | a plan, not built: accounts, tables, the game record, version pins, replay, spectators, clocks, scaling, the roadmap |
| 19 | [analytics (planning)](19-analytics.md) | none | the measures kept per commit: the CR ledger, scenarios and mutants, card reach, bench rows, review findings, merges; their sources, history file and page |
| 20 | [the demo container image](20-container-image.md) | none | `deploy/docker`, the image's build stages, first-start card fetch, loopback publishing, the publish workflow |

</details>

CR numbers in this table are a first cut; each core topic lists the exact ids it
designs and the rule docs that point to it.