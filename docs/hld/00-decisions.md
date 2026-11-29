# Lead decisions

The core topics were written in parallel, and a review found them disagreeing
on where state lives, on byte budgets and on names. These decisions settle
every such conflict. Where a core topic disagrees with this page, this page
wins and the topic is wrong. Terms: [glossary](../glossary.md).

```mermaid
flowchart LR
  subgraph build[gx-state: no_std, no alloc]
    ST[("store<br/>canonical rules state")]
    DV[("derived<br/>views, dirty, generations")]
    EM["emit: journal, write,<br/>set dirty, bump generation"]
  end
  subgraph view[gx-view]
    DR["derive: pull-based,<br/>refresh on read when dirty"]
  end
  subgraph core[gx-core]
    OP[op] --> ACT["act(event)"]
    ACT -->|"1 probe repl_index"| RF[Replace frame]
    ACT -->|"2 final events"| EM
    ACT -->|"3 observe"| TR["trigger look-back<br/>to pending area"]
  end
  EM --> ST & DV
  DR --> DV
  ST --> DR
  SC[("Scratch<br/>per thread, never forked")] -.-> core & view
```

| # | Decision | Settles | Owner doc |
|---|---|---|---|
| D1 | The store holds canonical rules state only: what the blob exports, the hash covers and undo restores. `derived` holds every view, cache, dirty bit and generation. Canonical state now held in views moves to the store: delayed triggers, prevention shields, and per-trigger bookkeeping such as `last_turn` and `on_stack`. | store vs derived | [01](01-store-identity-zones.md) |
| D2 | One per-thread `Scratch` buffer, owned by the caller of `step()` and `apply()`, holds all transient working memory: the layer walk, the combat solver's nodes and arcs, the replacement ETB projection, event payload staging. It is never forked and is not part of the store or `derived`. | five scratch homes | [14](14-speed-alloc.md) |
| D3 | Crates: `gx-state` (store and derived layouts, facets, event kinds, `emit`, journal, rng) is used by `gx-view` (derive), and both are used by `gx-core` (exec, frames, `act`, replace, trigger, legal). This breaks the `gx-core` and `gx-view` cycle. | crate cycle | [00](00-overview.md) |
| D4 | `emit(event)` journals, writes, sets dirty bits and bumps generations. It never probes, never derives, never suspends. Ops call `act(event)`: probe `repl_index` for the event's kind and run the `Replace` frame when an entry applies (a choice suspends; the op restarts at its pc and reads the frame's result), then `emit` the final events, then observe: match triggers against the event and LKI into the pending area. Derive is pull-based: an entry refreshes when read while dirty, views in dependency order `ce`, `chars`, then indexes. | `emit` overload, probe owner, derive order | [03](03-events-journal.md), [07](07-replacement.md), [08](08-triggers.md) |
| D5 | [03](03-events-journal.md) is the single event catalogue, at most 64 kinds, so index buckets are keyed by 03's kinds as a u64 mask. It gains: `ZoneMove` causes `Create`, `Cease` and `Meld`; `SetDecision`; `DeclareAttacker`, `DeclareBlocker`, `RemoveFromCombat`; `SetFace` with a face-change code (transform, convert, flip, meld, merge, unlock, day and night); `CeEnd`; `LinkSet` and `LinkClear`; an event-batch id in every event. Every event that changes `ZONE` bumps the incarnation, `PushSpell` and `Draw` included (CR 400.7). Random results are `Chance` events with `ChanceSource` = `Rng`, `Tape` or `Search`. No compensating events: `CastReversed` goes. | event names in 04 to 13 | [03](03-events-journal.md) |
| D6 | One rollback mechanism: the journal's undo mark. Every journal mode keeps the events since the newest open mark in a fixed buffer; `NoJournal` keeps only that. Overflow is a capacity stall, counted and visible to the gate, never a fork. The Cast frame opens a mark at 601.2a and closes it at `CastCommitted`; CR 733 rolls back to it. | cast undo log, fork fallback | [03](03-events-journal.md), [05](05-cast-resolve.md) |
| D7 | The control stack is a byte stack in the store of variable-size frames, each with an 8-byte header (kind, size, pc). Large frames carry their payload inline. 04's frame table lists every frame, `Replace`, `DeclareAttackers` and `DeclareBlockers` included, with its size. Pass state is one pass counter (CR 117.4). | frame sizes, pass mask | [04](04-control-stack.md) |
| D8 | [01](01-store-identity-zones.md) holds the one byte ledger for the store, `derived` and `Scratch`, record by record, each with its owner doc. Other docs cite it and never restate totals. 01 assigns the slot's 14-byte reserve. Every width scales with S (512 slots at four seats, 1,024 at eight). | every size conflict | [01](01-store-identity-zones.md) |
| D9 | `chars` has one entry per slot and a signature for every slot. No "trivial objects" cap. Entries are at most 48 bytes, with a spill pool for long granted-ability lists and text maps; spill overflow is a capacity stall. [02](02-ir-program-filters.md) owns the signature layout and the `Face` record; 11 cites them. | 06 vs 01 and 02 | [06](06-layers.md) |
| D10 | Two blob levels. L0: engine-neutral state at a priority point, no frames, exported by every reference engine. L1: L0 plus the canonical control stack, gaussian only, at any decision. | mid-cast export | [12](12-state-blob.md) |
| D11 | Generations only go up within a game. A blob import starts a new game epoch at zero, which is not a decrease. | 03 vs 12 | [03](03-events-journal.md) |
| D12 | Facets are store-only, at most 64; the store's characteristic input is one facet, `CHARS_BASE` (card, face, copy and patch state). The `CHARS_*` names (`CHARS_TYPES` with supertypes, `CHARS_COLORS`, `CHARS_CONTROLLER`, `CHARS_PT` and the rest) are fields of the `chars` view, versioned by view generations. A filter's read-set has two parts: store facets (`self_reads`, `ctx_reads`) and `chars_reads`. `CONTROLLER` is the store's controller; `CHARS_CONTROLLER` is the layer-2 result. Single facet names: `PHASING`, `FACE_DOWN`, `KNOWN`, `SEAT_STATUS`, `CMDR_DAMAGE`, `SEAT_COUNTERS` (poison, rad, energy). | facet synonyms | [glossary](../glossary.md) |
| D13 | One word per concept. **stage**: a frame's position only; layers use layer and sublayer. **family**: engine lineage only (the operator's word); **event group** and **SBA check** for the others. **link**: the build step only; **linked-ability record** for CR 607; **insert** and **remove** for zone segments. **mark**: the undo mark only; "set dirty"; the `DEATHTOUCHED` flag. **event batch** for simultaneous events. **bucket key** for index buckets. | stage, family, link, mark | [glossary](../glossary.md) |
| D14 | Evaluation: flat linear routines, not a pointer tree; interned ids; typed registers in the frame; constants in the program; working memory from `Scratch`; queries iterate index loops or read maintained counts, never build lists. Mutation is not deferred to a command buffer: CR 608.2c makes later instructions see earlier results, so `act` applies in order and simultaneity is explicit through event batches. | the generic zero-alloc evaluator the operator shared | [02](02-ir-program-filters.md) |
| D15 | Orders the rules leave to players (CR 613.7m, 712.21a, 730.3a) are decisions; the blob records the chosen order. | 06 open question | [06](06-layers.md) |
| D16 | Combat declares one creature per action. Clients submit a whole-board form as one `apply_run`. | 10 open question | [10](10-combat.md) |
| D17 | A mana ability activated with priority resets the pass counter (it is an action, CR 117.4). Frame events go in the `Full` journal only. LKI records are freed by reference count over their holders (stack objects, pending and delayed triggers). The eight-seat store target is what it measures (about 88 KB); four seats keep 64 KB. A new history fact in the blob bumps the schema version. Forge and XMage replay from game start with scripted `Chance` results; importers only if that proves too slow. Fork copies `derived`; a lazy rebuild is measured at G0. | open questions | each topic |
| D18 | dirac's 1,014,846 instructions per four-seat transition may include bot search. Re-measure a rules-only transition before using it as the yardstick. | 14 yardstick | [14](14-speed-alloc.md) |
| D19 | Diagrams: byte layouts are TOML specs rendered by `tools/spike/layout.py` (record grids and memory maps), never class diagrams. Mermaid labels holding parentheses, braces, colons or semicolons are quoted; sequence messages use no semicolons. | rendering | [README](../README.md) |

For the operator: Two-Headed Giant this year, and the Un-set keyword actions
(Assemble, Attractions, CR 701.45, 701.51, 701.52), stay open.
