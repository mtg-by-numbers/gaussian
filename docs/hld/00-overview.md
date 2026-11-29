# gaussian HLD: overview and module map

gaussian is a rules-first Magic engine suite in Rust. A game is an immutable
**program**, a flat **store** and a **control stack** inside the store. Every
mutation is an **event** with a static write-set. Every derived fact is a
**view** with a read-set, refreshed only where the two meet. This doc fixes
the crates, the module map (the only legal values for a rule's home) and the
step loop. Terms: [glossary](../glossary.md).

## The suite

```mermaid
flowchart TB
  subgraph build[Build time]
    ogram[gx-front<br/>oracle-grammar adapter] --> ir[gx-ir]
    ir --> compile[gx-compile]
    compile --> prog[gx-prog<br/>program format]
  end
  subgraph core[Core: no_std, no alloc]
    corec[gx-core<br/>store, control, exec, events]
    view[gx-view<br/>derived views]
    corec <--> view
  end
  prog --> corec
  subgraph edge[Edge crates: allocate only in signed-off scopes]
    blob[gx-blob<br/>state blob schema, codec, diff]
    log[gx-log<br/>journal, replay]
    enc[gx-encode<br/>seat view to rows]
    scen[gx-scenario<br/>scenarios, ledger]
    search[gx-search<br/>fork, determinise, search]
    infer[gx-infer<br/>Evaluator trait]
    server[gx-server]
    client[gx-client<br/>wasm + gorge client adapter]
    oracle[gx-oracle<br/>reference-engine exporters, differ]
    bench[gx-bench]
    galloc[gx-alloc<br/>checking allocator, pools]
  end
  corec --> blob & log & enc & scen & search
  search --> infer
  corec --> server --> client
  blob --> oracle
  scen --> oracle
  galloc -.-> edge
```

Arrows point from a crate to the crates that use it. `gx-core` and `gx-view`
use no crate outside the core and cannot allocate (`no_std`, no `alloc`).
Bazel builds everything; `Cargo.toml` lists dependencies for `crate_universe`
and rust-analyzer.

## Module map

A rule's **home** is one row of this table plus a **mechanism**. A doc that
needs a module not listed proposes it under *Glossary additions*.

| Crate | Module | Owns | Mechanisms |
|---|---|---|---|
| `gx-front` | `ogram` | Oracle text to IR through oracle-grammar | `front` |
| `gx-ir` | `card`, `ability`, `effect`, `filter`, `cost`, `keyword`, `value` | the typed IR | `front` |
| `gx-compile` | `filter` | filter to signature mask + residual ops; read-sets | `compile` |
| | `routine` | effects, costs, conditions to routines | `compile` |
| | `keyword` | keyword abilities expanded into abilities, statics, replacements, checks | `compile` |
| | `layout` | card definition layout, face tables | `compile` |
| `gx-prog` | `op` | the op set and its encoding (8 bytes) | `op` |
| | `card`, `table` | card definitions, static tables (types, subtypes, counters, colours) | `table` |
| `gx-core` | `store` | store layout, facets, slots, ObjRef, generations | `table` |
| | `zone` | zone membership and order (CR 400) | `event` |
| | `event` | event kinds, write-sets, `emit` | `event` |
| | `exec` | the op interpreter | `op` |
| | `control::turn`, `control::step` | turn and step frames (CR 500 to 514) | `frame` |
| | `control::priority` | priority and passing (CR 117) | `frame` |
| | `control::cast`, `control::activate` | casting and activating (CR 601, 602, 605) | `frame` |
| | `control::resolve` | resolution (CR 608) | `frame` |
| | `control::choose` | every player choice inside a frame | `frame`, `decision` |
| | `control::trigger` | putting triggered abilities on the stack, ordering (CR 603.3) | `frame` |
| | `control::sba` | state-based actions loop (CR 704) | `frame`, `check` |
| | `control::combat` | declarations, damage assignment (CR 506 to 511) | `frame` |
| | `control::game` | start, mulligan, end of game, multiplayer departures | `frame` |
| | `replace` | applying replacement and prevention effects (CR 614 to 616) | `index`, `op` |
| | `trigger` | matching events to triggered abilities, delayed triggers | `index` |
| | `mana` | mana pool, payment, restrictions | `op`, `check` |
| | `cost` | cost totals and payment order (CR 601.2f to h, 118) | `op`, `check` |
| | `target` | target legality and rechecks (CR 115, 608.2b) | `check` |
| | `legal` | listing the legal actions at a decision | `decision` |
| | `journal` | `NoJournal`, `Undo`, `Full` | `event` |
| | `rng` | the seeded random stream (shuffles, coin flips, dice) | `op` |
| | `verify` | full recompute and compare (feature) | `check` |
| `gx-view` | `chars` | CR 613 characteristics and signatures | `view` |
| | `ce` | the continuous effect set, dependencies (CR 611, 613.8) | `view` |
| | `trig_index`, `repl_index` | event-kind indexes for triggers and replacements | `index` |
| | `sba_cand` | objects and players that may need a state-based action | `view` |
| | `mana_potential` | what each player could pay (Hall's condition over colour subsets) | `view` |
| | `cast_cand` | castable and activatable candidates | `view` |
| | `seat_view` | what each seat may know | `view` |
| | `derive` | dirty tracking, refresh order | `view` |
| `gx-blob` | `schema`, `codec`, `diff` | the canonical state blob | `table` |
| `gx-log` | `log`, `replay` | event logs, replays | `event` |
| `gx-encode` | `rows` | seat view to fixed rows | `view` |
| `gx-scenario` | `dsl`, `run`, `ledger` | scenarios and the CR ledger | `check` |
| `gx-search` | `fork`, `determinise`, `tree` | search | `decision` |
| `gx-oracle` | `gorge`, `forge`, `xmage`, `phase`, `differ` | exporters to the state blob, cross-engine runs | `check` |
| `gx-alloc` | `check`, `pool` | allocation sign-off, arenas and pools over jemalloc | `table` |

## One transition

```mermaid
sequenceDiagram
  autonumber
  participant Seat
  participant Exec as gx-core exec
  participant Ctl as control stack (in store)
  participant Store as store facets
  participant Derive as gx-view derive
  Seat->>Exec: apply(action)
  Exec->>Ctl: resume the top frame with the action
  loop until a frame needs a decision
    Ctl->>Exec: run the frame's next ops
    Exec->>Store: emit(event): write-set facets change, generations bump
    Exec->>Derive: read a view (chars, ce, indexes...)
    Derive->>Store: refresh only entries whose read-set meets dirty facets
    Derive-->>Exec: view
    Exec->>Ctl: push or pop frames (Priority, Cast, Resolve, Sba...)
  end
  Exec-->>Seat: decision (legal actions from legal + cast_cand)
```

A transition never rebuilds state. The cost is proportional to the facets the
events wrote and the view entries that read them. Budgets: none fixed yet
(operator, 11-28): we measure instruction counts per transition from day one
and set numbers after the first week.

## The incremental loop

```mermaid
flowchart LR
  E[event kind] -->|static write-set| W[facets written]
  W --> D[dirty bits per object<br/>+ facet generations]
  D --> Q{view entry's read-set<br/>meets dirty?}
  Q -- no --> K[keep cached entry]
  Q -- yes --> R[recompute that entry]
  R --> X[may dirty dependent views:<br/>chars to signature to filters to indexes]
  X --> Q
```

Each view declares what it reads. `derive` refreshes views in a fixed
dependency order: `ce`, then `chars` (and signatures), then `trig_index`,
`repl_index`, `sba_cand`, `mana_potential`, `cast_cand`, `seat_view`. Under
`verify`, every view is also recomputed from nothing and compared.

## The store

```mermaid
classDiagram
  class Store {
    header: turn, step, active seat, priority seat, rng
    seats[N]: life, poison, mana pool, counters, flags
    objects[512]: slot table
    zones: ordered slot lists per seat and zone
    control: frame stack
    ce: continuous effect records
    pending: triggers waiting, delayed triggers
    generations: one counter per facet
    dirty: per-object facet bits
  }
  class Object {
    incarnation u16
    card u16 (program id)
    face u8, zone u8, owner u8, controller u8
    status bits: tapped, flipped, face-down, phased out
    counters, damage, attachments
    timestamp u32
  }
  Store "1" *-- "512" Object
```

The store is pointer-free and `Copy`. `N` is a const seat count up to 8
(operator, 11-28). The target is 64 KB at four seats; the eight-seat size is
measured at G0. Characteristics are not stored: they live in the `chars` view.
LKI records live in the store because they outlast the object.

## Cross-engine replication

```mermaid
sequenceDiagram
  participant R as reference engine (gorge, Forge, XMage, phase.rs)
  participant X as gx-oracle exporter
  participant B as gx-blob
  participant G as gaussian
  R->>X: game at decision k
  X->>B: canonical state blob k
  B->>G: import blob k into a fresh store
  R->>R: apply actions k+1..k+m
  G->>G: apply the same actions
  R->>X: export blob k+m
  G->>B: export blob k+m
  B-->>B: diff names the facets that differ
```

A divergence at step 4,000 replays from the step-3,999 blob alone. The blob
schema is engine-neutral: it names objects by canonical order, not by any
engine's ids, and carries only rules-relevant state. See the core topic
[state blob and cross-engine replication](12-state-blob.md).

## Allocation

```mermaid
flowchart LR
  A[allocation request] --> C{inside gx-core<br/>or gx-view?}
  C -- yes --> N[impossible:<br/>no_std, no alloc]
  C -- no --> S{inside alloc_scope id<br/>listed in alloc/signoffs.toml?}
  S -- no --> F[test and bench allocator fails]
  S -- yes --> P[pool or arena over jemalloc:<br/>store slabs, search nodes,<br/>encoder batch arena, log rings]
```

## Core topics

Hard mechanisms, each written from HLD down to LLD in its own doc.

| # | Doc | CR | Holds |
|---|---|---|---|
| 01 | [store, identity and zones](01-store-identity-zones.md) | 109 to 111, 400 to 408, 400.7 | store layout, ObjRef, zone moves, LKI, fork, undo, allocation |
| 02 | [IR, program and filters](02-ir-program-filters.md) | 112, 113, 115, 207, 208 | oracle-grammar to IR, compile, ops, signatures, read-sets |
| 03 | [events, journal and determinism](03-events-journal.md) | 701 (actions as events), 104.4 | `emit`, write-sets, journal, RNG, replay |
| 04 | [turn, priority and the control stack](04-control-stack.md) | 116, 117, 500 to 514 | frames, priority, steps, decisions |
| 05 | [casting, activating and resolving](05-cast-resolve.md) | 601, 602, 605, 606, 608, 118, 106 | the cast frame, costs, mana payment, resolution |
| 06 | [continuous effects and layers](06-layers.md) | 604, 611, 612, 613 | `ce`, `chars`, dependencies, the derive engine |
| 07 | [replacement and prevention](07-replacement.md) | 614, 615, 616, 120 | `repl_index`, application order, self-replacement |
| 08 | [triggered abilities](08-triggers.md) | 603 | `trig_index`, LKI matching, delayed and state triggers, ordering |
| 09 | [state-based and turn-based actions](09-sba.md) | 703, 704 | `sba_cand`, the `Sba` frame |
| 10 | [combat](10-combat.md) | 506 to 511 | declarations, requirements and restrictions, damage |
| 11 | [copies, faces and merged permanents](11-copy-faces.md) | 707 to 712, 715, 718, 720, 730 | copiable values, faces, face-down, mutate |
| 12 | [state blob and cross-engine replication](12-state-blob.md) | 400.2, all hidden zones | `gx-blob`, exporters, differ, seat view |
| 13 | [multiplayer and Commander](13-multiplayer.md) | 800 to 811, 903 | range of influence, leaving players, commander rules |
| 14 | [speed and allocation](14-speed-alloc.md) | none | budgets, measurement, `gx-alloc`, pools |

CR numbers in this table are a first cut; each core topic lists the exact ids
it designs and the rule docs that point to it.
