# Copy, undo or play it out: what a search step costs, and why it decides how fast an engine can learn

A search repeats one small loop thousands of times per move: leave a position, play
a line, read where it ends, come back. How the engine comes back (copy the state,
undo the line, or replay it) sets the price of every pass through the loop. This
article compares the three on measured numbers from gaussian and from the two
public reference engines, gorge and dirac, then turns those numbers into
self-play throughput.

Sources: the bench pages ([method](../bench/README.md), [results](../bench/results.md),
[comparison](../bench/compare.md)) and their JSON ([`bench-baseline.json`](../hld/spec/bench-baseline.json)
at commit `9a06f75a55`, [`bench-reference.json`](../hld/spec/bench-reference.json) at gorge
`28d54c578e`); the design topics [01](../hld/01-store-identity-zones.md),
[03](../hld/03-events-journal.md), [04](../hld/04-control-stack.md),
[05](../hld/05-cast-resolve.md), [12](../hld/12-state-blob.md) and
[14](../hld/14-speed-alloc.md); the [performance review at 1b83484](../reports/audit-performance-1b83484.md).
Numbers marked **note** come from the measurement notes for the next baseline (the same
four decks played on three engines), not yet on the bench pages.

## How to read the numbers

| Kind | Meaning | Example |
|---|---|---|
| measured | a bench in the committed JSON, Callgrind `Ir` per unit, four seats | `fork` 100,800 |
| note | measured, from the notes for the next baseline | gorge 137.7M per game |
| estimate | arithmetic over measured inputs, every input named | crossover depth 8 to 12 |
| to be measured | no number yet; listed once, [at the end](#to-be-measured) | redeal cost |

Instructions are the measurement and time is a rule of thumb: a modern core retires
1 to 3 instructions per cycle at about 3 GHz ([how to read these numbers](../bench/README.md#how-to-read-these-numbers)).
Callgrind counts every word of a block copy, the hardware counter about once, so copies
are given under both ([copies count differently](../bench/results.md#copies-count-differently)).

## 1. What a search needs from a rules engine

```mermaid
flowchart LR
  R{"root"} -->|"make child"| C[("child")]
  C -->|"root action"| A["apply one action"]
  A --> RO["rollout: D decisions"]
  RO --> L(["leaf"])
  L -->|"drop child"| R
```

| Term | Meaning here |
|---|---|
| search sim | one pass of the loop: make a child of a root, apply one root action, roll out D more decisions with a fixed policy, read the leaf, drop the child |
| root | the position the search starts from: a posed decision with two or more legal actions |
| child | the search sim's working copy of the root: an undo mark on the root itself, or a fork of it |
| rollout | the D decisions answered by the fixed policy after the root action |
| leaf | where the rollout ends: each seat's life and whether the game is over |
| redeal | sampling the cards a seat cannot see before a line is played (determinising, [01](../hld/01-store-identity-zones.md)) |
| runout | a rollout played to the end of the game |

The engine owes the search four things, and each has a price:

| The search needs | gaussian's mechanism | Price, measured |
|---|---|---|
| list the legal actions | the legal list at every posed decision ([04](../hld/04-control-stack.md)) | `legal` 4,553 per listing (stub cards) |
| apply one and reach the next decision | `apply` then `step` | `transition` 15,982 (stub cards); `real_game` 37,867 (real cards) |
| come back to the root | an undo mark or a fork | `search_mark` 37,641; `fork` 100,800 |
| hide what the seat cannot see | known masks and a redeal | to be measured |

## 2. Three ways to come back to the root

```mermaid
flowchart TB
  subgraph copy[Copy]
    C1[("root")] -->|"memcpy"| C2[("child")]
    C2 --> C3["play line"] --> C4["drop child"]
  end
  subgraph undo[Undo]
    U1[("root")] -->|"open mark"| U2["play line"]
    U2 -->|"journal writes"| U3[("mark buffer")]
    U3 -->|"roll back"| U1
  end
  subgraph replay[Play out and replay]
    P1[("checkpoint")] -->|"replay actions"| P2[("position")]
    P2 --> P3["play line"] --> P4["discard"]
  end
```

| | Copy (fork) | Undo (mark and rollback) | Play out and replay |
|---|---|---|---|
| Cost follows | bytes of the state | bytes the line wrote | decisions since the checkpoint |
| Tax on the line itself | none | every write under a mark journals its prior bytes | none |
| Memory | one state per live child | one bounded mark buffer, inside the store | a checkpoint and a list of actions |
| Fails when | the state is large | the line outgrows the mark buffer | the line from the checkpoint is long |
| gaussian | live-bytes fork of store and `derived` ([14](../hld/14-speed-alloc.md#live-fork)) | undo mark, the one rollback mechanism ([03](../hld/03-events-journal.md)) | state blob plus actions plus random results ([12](../hld/12-state-blob.md)) |
| dirac | one flat copy of a 42,576 B state | none | none measured |
| gorge | clone of a pointer graph | none (compensating events) | replay from config and seed ([12](../hld/12-state-blob.md)) |

### Copy

gaussian's fork copies two buffers: the store (122,496 B at four seats) and `derived`,
the views (99,496 B); `Scratch` is per thread and never copied ([01](../hld/01-store-identity-zones.md)).
The live-bytes fork skips the mark buffer past its head, the control stack above its
used mark and views not built yet: about 153,000 of 221,992 B with no mark open
([14](../hld/14-speed-alloc.md#live-fork)). dirac copies one flat state; gorge walks a pointer
graph and allocates.

![Copy one mid-game state](img/09-copy.svg)

![Bytes one copy of a game holds](img/09-bytes.svg)

| Engine | What is copied | Callgrind `Ir` | Hardware counter | Allocations |
|---|---|---:|---:|---:|
| gaussian | live bytes of store + `derived` | 100,800 | 8,343 | 0 |
| dirac | `State.CopyFrom`, 37,432 B of a 42,576 B state | 4,590 | 1,031 | 0 |
| gorge | `CloneInto` a spare, then release | 390,470 | 309,199 | 36 |

Copy cost follows state size: gaussian's state is 5.2 times dirac's and its copy costs
22 times as many Callgrind instructions, 8 times on the hardware counter
([comparison](../bench/compare.md)).

### Undo

An undo mark records where the mark buffer stood; every write under it journals the
bytes it overwrites (an `UndoRec`: 8-byte header plus prior bytes); rollback copies them
back and sets the restored facets dirty, so `derived` refreshes what the line changed
([03](../hld/03-events-journal.md)).

```mermaid
flowchart LR
  M["open mark"] --> E["emit event"]
  E -->|"prior bytes"| B[("mark buffer")]
  B --> F{"buffer full?"}
  F -->|yes| S[["capacity stall"]]
  F -->|no| E
  E --> RB["roll back"]
  RB -->|"restore, set dirty"| D[("derived refresh")]
```

![Undo per event under one mark](img/09-undo.svg)

| Undo quantity | Value | Source |
|---|---:|---|
| one action tried, mark to rollback and re-pose | 37,641 | `search_mark`, measured |
| the same action on a fork | 113,731 | `search_fork`, measured |
| apply alone (`search_fork` - `fork`) | 12,931 | arithmetic |
| fixed price of coming back by undo, R (`search_mark` - apply) | 24,710 | arithmetic: rollback, view refresh and re-pose |
| undo per event, whole (emit included) | 1,055 | `undo_16`, measured |
| undo tax per event, u (emit under a mark 421 against 285 without, rollback 580 per record) | 716 | [review](../reports/audit-performance-1b83484.md) P10, at an older commit (`undo_16` then 1,030) |
| events per decision, e | 8.73 | review, pass-only decision |
| mark buffer, bytes for records | 45,496 at four seats, 90,616 at eight | [03](../hld/03-events-journal.md), sized from the mass reshuffle |
| mark stack | four marks | [01](../hld/01-store-identity-zones.md) byte ledger |
| largest records | zone move 104 B, draw 120 B, 99-card shuffle 3,208 B | [01](../hld/01-store-identity-zones.md#bookkeeping-worst-cases) |

The buffer bounds the line. It was sized for one worst case under one mark: every seat
shuffles hand and graveyard into its library and draws seven (45,456 B). A line that writes
more stops with `CapacityExceeded{undo}`, counted and shown to the gate; there is no fork
fallback ([03](../hld/03-events-journal.md)). The four-deep mark stack is shared with the
engine's own use: a cast holds a mark from announcement to commitment
([05](../hld/05-cast-resolve.md)).

| Line under one mark | Fits the 45,496 B buffer? | Basis |
|---|---|---|
| one action, a few decisions | yes | `search_mark` runs it with no stall |
| a mass reshuffle | yes, just | the sizing case |
| a rollout of D decisions | while D x bytes per decision < 45,496 | bytes per decision: to be measured |
| a runout to the end of a game (about 1,050 decisions) | no, estimate | at even 100 B per decision it needs about 105,000 B |

### Play it out and replay

No restore at all: re-derive the position from a checkpoint by replaying the decisions
since it. gaussian's checkpoint is the state blob, and a position sent over a wire is
"blob plus the actions and random results that follow" ([12](../hld/12-state-blob.md)).

```mermaid
flowchart LR
  B[("blob k")] -->|"decode"| S[("store")]
  S -->|"apply actions"| P[("position")]
  P -->|"hash"| H{"hashes agree?"}
  H -->|yes| OK(["verified"])
  H -->|no| DV["name first event"]
```

| Replay quantity | Value | Source |
|---|---:|---|
| encode plus decode one blob | 3,037,764 | `blob`, measured |
| one real-card decision | 37,867 | `real_game`, measured |
| replay is cheaper than a blob round trip while the line is under | about 80 decisions | arithmetic: 3,037,764 / 37,867 |

Replay is the slow way to search and the right way to check: identical replays let a worker
send only the actions it chose, and the receiver re-runs them and compares hashes.

### Which wins

The crossover between undo and copy, with copy cost C, undo's fixed price R, undo tax per
event u, events per decision e and rollout depth D: undo wins while R + D x e x u < C, and
the mark buffer holds the line.

| Inputs (Callgrind, four seats) | C | R | e | u | Undo wins while |
|---|---:|---:|---:|---:|---|
| tax from the review split | 100,800 | 24,710 | 8.73 | 716 | D < (100,800 - 24,710) / 6,251 = **12.2** |
| whole undo per event (conservative) | 100,800 | 24,710 | 8.73 | 1,055 | D < 76,090 / 9,212 = **8.3** |
| the bare rule D x e x u < C, no R | 100,800 | 0 | 8.73 | 716 to 1,055 | D < 10.9 to 16.1 |
| hardware counter | 8,343 | 23,198 | 8.73 | about 1,058 | never: R alone exceeds C |

The counters disagree because a fork is a block copy: about 153,000 bytes of memory traffic
that Callgrind counts word by word and the hardware counter counts almost once. Neither is
wall time; the search-sim bench will settle it.

![Estimated cost of one search sim by rollout depth](img/09-depth.svg)

| Use | Wins | Why |
|---|---|---|
| shallow search, many branches (D under about 8) | undo | R (24,710) is a quarter of C under Callgrind, and the tax is paid on few events |
| deep rollouts (D over about 12) | copy | the tax grows with every event and the buffer fills; a fork has no tax |
| runouts to the end of the game | copy once, then play with no mark | no mark open means no journal; one game overflows the buffer |
| parallel workers | copy, or replay to ship work | one child per worker; blob plus actions crosses a wire and checks by hash |
| hidden-information resampling | copy per sample, undo inside it | a redeal is a large write; sims under it are shallow |
| verification, divergence hunting | replay | determinism makes replays identical ([12](../hld/12-state-blob.md)) |

## 3. Hidden information: redeal

Magic hides hands and libraries. A search for a seat may not read them, so before it plays a
line it samples a world consistent with what that seat knows, searches it, and repeats over
many samples.

```mermaid
flowchart LR
  R[("root")] --> K["read known masks"]
  K --> H["hidden slots for seat"]
  H --> P["sample a permutation"]
  P --> W["write card, face"]
  W --> D[("CHARS_BASE dirty")]
  D --> S["search this world"]
  S -->|"next sample"| R
```

Each slot carries a known mask, the seats that know its card in a hidden zone or face down
([01](../hld/01-store-identity-zones.md)). A redeal for seat d collects the hidden slots whose
mask lacks d, permutes their `card` and `face` per owner, writes them back and sets `CHARS_BASE`
dirty: O(hidden slots), nothing else changes ([01](../hld/01-store-identity-zones.md)). Cards the
seat has seen stay put; random results inside the line come from the `Search` chance source
([03](../hld/03-events-journal.md)). The same masks redact a blob to a seat view
([12](../hld/12-state-blob.md)). gorge's `Determinize`
([source](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/state/determinize.go#L72))
re-deals hidden zones but, by its own documentation, cannot tell revealed cards: partial.

| Redeal on | What it costs | Basis |
|---|---|---|
| a fork | C, then one write per hidden slot, no journal | fork 100,800 measured; writes estimated |
| the root under an undo mark | the writes plus their undo records; a 99-card shuffle journals 3,208 B | [01](../hld/01-store-identity-zones.md#bookkeeping-worst-cases) |
| four seats' hidden cards (about 360) under a mark | about 11,500 B, a quarter of the buffer, before the line starts | estimate at 32 B a card, the shuffle's rate |
| the permutation itself | about 1,000 instructions for 60 cards | 01, a design estimate |
| `derived` after the redeal | between one slot's refresh and a full rebuild | `derive_dirty1` 4,909 to `derive_full` 405,310, measured |

A redeal can dominate. With many samples and few sims per sample, its price is paid per sim:
at the full-rebuild bound it is about as large as a whole search sim at D = 8 (415,522,
estimated below). Redeal once per sample on a fork, then run that sample's sims by undo, and
it is paid once.

| Marks in use | Holder |
|---|---|
| 1 | the redeal (when not on a fork) |
| 2 | the search sim's child |
| 3 | a cast in progress inside the line |
| 4 | spare |

## 4. Runouts

A runout plays to the end of the game with a cheap policy. One restore is spread over
hundreds of decisions, so what dominates is the plain per-decision cost with real cards,
legal list included. The measured case is one game: the same four decks, the same deal and
the same policy on three engines, with identical lands, casts, attackers and combat damage
turn by turn (**note**).

![One game of real cards](img/09-game.svg)

| Engine | Posed decisions | Per posed decision | Per game | Allocations per decision |
|---|---:|---:|---:|---:|
| gaussian | 1,053 | 37,867 (measured, `real_game`) | 39.9M | 0 |
| dirac, every decision posed | 1,003 | 12,025 (**note**) | 12.06M | 0.038 |
| dirac, default elision | 170 | 68,360 (**note**) | 11.6M | 0.038 |
| gorge | 1,009 | 136,501 (**note**) | 137.7M | 7.24 |

Decision elision means an engine does not pose a decision with only one option; it answers
it and steps on. dirac's default elides 833 of 1,003 decisions, which saves only 4% of the
rules work (12.06M to 11.6M per game) but removes 83% of the points where a policy or a search
must run. A "decision" also means different things per engine:

![Decisions in that one game](img/09-decisions.svg)

| Engine | Mana payment | Attackers | Land play |
|---|---|---|---|
| gaussian | 65 mana-window decisions | one decision per attacker | its own decision |
| gorge | each land tapped as a priority decision | one multi-select | a decision |
| dirac | automatic | one at a time, then done | elided when forced |

gaussian's 1,053 by kind: priority 917, mana 65, attackers 48, blockers 17, target 2,
mulligan 4. Per game it is 3.3 times dirac and 0.29 times gorge.

## 5. Why this decides learning speed

A self-play learner makes its training positions by playing games with a search at each
move. To first order:

```mermaid
flowchart LR
  G["games per hour"] --> M["searched moves"]
  M --> S["sims per move"]
  S --> C["cost per sim"]
  C --> R["restore cost"]
  C --> T["decision cost x D"]
```

instructions per game = searched moves x sims per move x cost per sim + the game itself;
cost per sim = restore + (D + 1) x cost per decision (+ D x e x u under undo).

| Budget choice | Value | Why |
|---|---:|---|
| sims per move | 100 | a modest search |
| rollout depth D | 8 | inside undo's winning range |
| searched moves per game | 170 | decisions with two or more options in the measured game (dirac's posed count); an assumption for all three |
| instructions per second per core | 3G to 9G | 1 to 3 per cycle at 3 GHz |

| Engine (child by) | Cost per sim | Per move | Per game | Seconds per game | Games per core-hour |
|---|---:|---:|---:|---:|---:|
| gaussian (undo) | 415,522 | 41.6M | 7.10G | 0.8 to 2.4 | 1,520 to 4,560 |
| gaussian (fork) | 441,607 | 44.2M | 7.55G | 0.8 to 2.5 | 1,430 to 4,290 |
| dirac (fork) | 112,815 | 11.3M | 1.93G | 0.2 to 0.6 | 5,600 to 16,800 |
| gorge (fork) | 1,618,979 | 161.9M | 27.66G | 3.1 to 9.2 | 390 to 1,170 |

All estimates. Inputs: `real_game`, `fork`, `search_mark`, `search_fork` (measured); dirac's and
gorge's fork (measured, reference JSON) and per decision (**note**); e and u from the review.
gorge's garbage collection is not counted (it was measured with collection off).

![Estimated self-play games per core-hour](img/09-budget.svg)

At D = 8 the restore is 18% of gaussian's sim; the other 82% is real-card decisions. So the
levers, by how much each moves the budget:

| Design choice | What it moves | Measured | Effect on the budget |
|---|---|---|---|
| state size | copy cost, cache footprint | 221,992 B against 42,576 B; fork 100,800 against 4,590 | copy is 23% of a gaussian fork sim at D = 8, 4% of dirac's |
| undo against copy | restore | R 24,710 against C 100,800 (Callgrind) | 6% less per sim at D = 8; 55% less at D = 0 (62,577 against 138,667) |
| cost per real decision | everything | 37,867 against 12,025 | gaussian's sim is 3.7 times dirac's; this is the gap |
| automatic payment | decisions per cast | 65 of 1,053 are mana windows | about 6% fewer decisions; fewer branch points to search |
| decision elision | search points, not rules work | 1,003 to 170 posed, 12.06M to 11.6M per game | the searched-move count; gaussian would need its own one-option count |
| maintained legal lists | the legal list per decision | `legal` 4,553 with stub cards; review P4: about 3,200 saved per decision, estimate | grows with real hands; the `cast_cand` and `mana_potential` views are reserved, unbuilt |
| incremental derived state | apply and rollback | `derive_dirty1` 4,909 against `derive_full` 405,310 | `transition` 58,509 to 15,982, `search_mark` 277,378 to 37,641 over four baselines |
| zero allocation | allocator and collector time | 0, 0 and 7.24 per real decision | gorge: 236 allocations per action tried |
| determinism | checkable distributed work | Callgrind repeats agree exactly; blob plus actions replays | a worker's result is verified by re-running its actions |

![gaussian per unit over its baselines](img/09-history.svg)

## 6. What gaussian chose, what it costs, what is open

| | Where gaussian stands | Evidence |
|---|---|---|
| ahead | trying a move by undo: 37,641, against 804,547 (dirac) and 1,849,108 (gorge) for fork, apply, drop | `search_mark`; [comparison](../bench/compare.md) (dirac's row also runs its elided turn flow) |
| ahead | no allocation anywhere in play or search | every bench under the checking allocator |
| ahead | redeal reads per-slot known masks, so revealed cards stay revealed | [01](../hld/01-store-identity-zones.md), [12](../hld/12-state-blob.md) |
| behind | state size and copy: 5.2 times dirac's bytes, 22 times its copy (Callgrind) | `fork` |
| behind | cost per real decision: 3.1 times dirac's (37,867 against 12,025), 3.3 times per game | `real_game`; **note** |
| behind | no automatic payment: 65 mana-window decisions per game | **note** |
| behind | few cards: the measured decks avoid what the compiler cannot lower yet | **note** |
| open | the hardware counter says fork is cheaper than undo at every depth | `fork` 8,343 against R 23,198 |
| open | the mark buffer's reach in decisions | to be measured |

![Try one move and come back](img/09-try.svg)

### To be measured

| Cell | Waits on |
|---|---|
| search sim by depth (D = 0, 8, 32), by mark and by fork, on all three engines | the search-sim bench; the depth chart above is an estimate until then, and its numbers may move |
| wall time of a fork against a rollback | a timed run; neither instruction counter is wall time |
| undo bytes journalled per real-card decision, so the mark buffer's reach in decisions | the search-sim bench |
| events per real-card decision (e above is the pass-only figure) | a profile of `real_game` |
| a redeal's cost: permutation, writes, `derived` refresh | `gx-search`'s determinise and a bench |
| gaussian's count of one-option decisions in the measured game | a count in `real_game` |
| self-play games per core-hour, measured end to end | a search driver |

## Glossary additions

- **search sim**: one simulation of a search: make a child of a root, apply one root action,
  roll out D more decisions with the fixed policy, read the leaf, drop the child.
- **root**, **child**, **rollout**, **leaf**: as in the table in section 1.
- **redeal**: determinising the cards a seat cannot see, by the known masks.
- **runout**: a rollout played to the end of the game.
- **decision elision**: answering a decision with one option without posing it.

## References

- Bench method, results and comparison: [README](../bench/README.md), [results](../bench/results.md), [comparison](../bench/compare.md).
- The figures are regenerated by `tools/bench/article_charts.py`, which reads the bench JSON and
  prints every piece of arithmetic quoted above.
- Design: [01](../hld/01-store-identity-zones.md) (store, fork, known masks, determinise, worst
  cases), [03](../hld/03-events-journal.md) (undo marks, mark buffer, chance sources),
  [04](../hld/04-control-stack.md) (decisions and the legal list), [05](../hld/05-cast-resolve.md)
  (the cast's mark), [12](../hld/12-state-blob.md) (blob, replay, redaction),
  [14](../hld/14-speed-alloc.md) (live-bytes fork, allocation).
- Where the instructions go: [performance review at 1b83484](../reports/audit-performance-1b83484.md).
- Earlier in this series: [One door](05-one-door.md) for the store and undo marks,
  [Frames, not call stacks](06-frames.md) for decisions, [What gorge and dirac taught us](01-gorge-lessons.md).
