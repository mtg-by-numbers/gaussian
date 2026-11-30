# Copy, undo or play it out

A search repeats one small loop thousands of times per move: leave a position, play
a line, read where it ends, come back. How the engine comes back (copy the state,
undo the line, or replay it) sets the price of every pass through the loop, and so
how fast an engine can learn by self-play. The three are compared here on measured
numbers from gaussian and from two public reference engines, gorge and dirac.

Sources: the bench pages ([method](../bench/methods.md#how-a-number-is-taken), [results](../bench/methods.md#bench-results),
[comparison](../bench/methods.md#reference-engines), [search sim](../bench/methods.md#search-sim)); the design topics
[01](../hld/01-store-identity-zones.md), [03](../hld/03-events-journal.md), [04](../hld/04-control-stack.md),
[05](../hld/05-cast-resolve.md), [12](../hld/12-state-blob.md) and [14](../hld/14-speed-alloc.md).

<!-- gen:sources -->
Numbers from: gaussian commit `b8f12d7605` (release profile (fat link-time optimisation, 1 codegen unit); [`bench-baseline.json`](../hld/spec/bench-baseline.json) and [`bench-search-sim.json`](../hld/spec/bench-search-sim.json)); gorge and dirac at gorge commit `28d54c578e` (go1.26.3 linux/amd64, gc, -trimpath, no -gcflags (optimised: no -N -l), no -race, GOAMD64=v1 (read from the binary with `go version -m`); [`bench-reference.json`](../hld/spec/bench-reference.json)). Every number below is generated from those files by `tools/bench/article_charts.py`; Callgrind `Ir` per unit at four seats unless a column says otherwise. Every gorge and dirac number is not reproducible from this repository: their drivers are untracked copies.
<!-- /gen:sources -->

## How to read the numbers

| Kind | Meaning |
|---|---|
| measured | a bench or a reference-engine row in the committed JSON |
| estimate | arithmetic over measured inputs, every input named (the worked budget) |
| to be measured | no number yet; listed once, [at the end](#to-be-measured) |

Instructions are the measurement and time is a rule of thumb: a modern core retires
1 to 3 instructions per cycle at about 3 GHz ([how to read these numbers](../bench/methods.md#how-to-read-these-numbers)).
Callgrind counts every word of a block copy, the hardware counter about once, so copies
are given under both ([copies count differently](../bench/methods.md#copies-count-differently)).

## 1. What a search needs from a rules engine

```mermaid
flowchart LR
  R{"root"} -->|"make child"| C[("child")]
  C -->|"root action"| A["apply one action"]
  A --> RO["rollout: D decisions"]
  RO --> L(["leaf"])
  L -->|"drop child"| R
```

The terms (search sim, root, child, rollout, leaf, common decision, redeal, runout, decision
elision) are the [glossary](../glossary.md#speed-and-allocation)'s; the
[search sim page](../bench/methods.md#what-one-search-sim-is) defines the measured loop.

The engine owes the search four things, and each has a price:

<!-- gen:needs -->
| The search needs | gaussian's mechanism | Price, measured (Callgrind) |
|---|---|---|
| list the legal actions | the legal list at every posed decision ([04](../hld/04-control-stack.md)) | `legal` 2,684 per listing (stub cards) |
| apply one and reach the next decision | `apply` then `step` | `transition` 10,428 (stub cards); `real_game` 14,937 per posed decision (real cards) |
| come back to the root | an undo mark or a fork | `search_mark` 23,463; `fork` 74,205 |
| hide what the seat cannot see | known masks and a redeal | to be measured |
<!-- /gen:needs -->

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

<details>
<summary>Full table: three ways to come back to the root, 7 rows</summary>

| | Copy (fork) | Undo (mark and rollback) | Play out and replay |
|---|---|---|---|
| Cost follows | bytes of the state | bytes the line wrote | decisions since the checkpoint |
| Tax on the line itself | none | every write under a mark journals its prior bytes | none |
| Memory | one state per live child | one bounded mark buffer, inside the store | a checkpoint and a list of actions |
| Fails when | the state is large | the line outgrows the mark buffer | the line from the checkpoint is long |
| gaussian | live-bytes fork of store and `derived` ([14](../hld/14-speed-alloc.md#live-fork)) | undo mark, the one rollback mechanism ([03](../hld/03-events-journal.md)) | state blob plus actions plus random results ([12](../hld/12-state-blob.md)) |
| dirac | one flat copy of its fixed-size state | none | none measured |
| gorge | clone of a pointer graph | none (compensating events) | replay from config and seed ([12](../hld/12-state-blob.md)) |

</details>

### Copy

<!-- gen:copy -->
gaussian's fork copies two buffers: the store (122,496 B at four seats) and `derived`, the views (99,736 B); `Scratch` is per thread and never copied ([01](../hld/01-store-identity-zones.md)). The live-bytes fork skips the mark buffer past its head, the control stack above its used mark and views not built yet ([14](../hld/14-speed-alloc.md#live-fork)). dirac copies one flat state; gorge walks a pointer graph and allocates.

![Copy one mid-game state](img/09-copy.svg)

![Bytes one copy of a game holds](img/09-bytes.svg)

| Engine | What is copied | Callgrind `Ir` | Hardware counter | Allocations |
|---|---|---:|---:|---:|
| gaussian | live bytes of store + `derived` (222,232 B whole) | 74,205 | 7,254 | 0 |
| dirac (not reproducible from this repository) | `State.CopyFrom`, 37,432 B of a 42,576 B state | 4,590 | 1,031 | 0 |
| gorge (not reproducible from this repository) | `CloneInto` a spare, then release | 390,470 | 309,199 | 36 |

Copy cost follows state size: gaussian's state is 5.2 times dirac's and its copy costs 16 times as many Callgrind instructions, 7 times on the hardware counter ([comparison](../bench/methods.md#reference-engines)).
<!-- /gen:copy -->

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

<!-- gen:undo -->
<details>
<summary>Full numbers: undo, 9 rows</summary>

| Undo quantity | Value | Source |
|---|---:|---|
| one action tried, mark to rollback and re-pose | 23,463 | `search_mark`, measured |
| the same action on a fork | 83,844 | `search_fork`, measured |
| apply alone (`search_fork` - `fork`) | 9,639 | arithmetic |
| fixed price of coming back by undo, R (`search_mark` - apply) | 13,824 | arithmetic: rollback, view refresh and re-pose |
| undo per event, whole (emit included) | 936 | `undo_16`, measured |
| mark buffer written per real-card common decision | 221 B | search sim, D = 0 to 32 by mark: 240 to 7,263 B per sim, measured |
| mark buffer, bytes for records | 45,496 at four seats | [03](../hld/03-events-journal.md), sized from the mass reshuffle |
| mark stack | four marks | [01](../hld/01-store-identity-zones.md) byte ledger |
| largest records | zone move 104 B, draw 120 B, 99-card shuffle 3,208 B | [03](../hld/03-events-journal.md), [01](../hld/01-store-identity-zones.md#bookkeeping-worst-cases) |

</details>
<!-- /gen:undo -->

The buffer bounds the line. It was sized for one worst case under one mark: every seat
shuffles hand and graveyard into its library and draws seven ([03](../hld/03-events-journal.md)). A line that writes
more stops with `CapacityExceeded{undo}`, counted and shown to the gate; there is no fork
fallback ([03](../hld/03-events-journal.md)). The four-deep mark stack is shared with the
engine's own use: a cast holds a mark from announcement to commitment
([05](../hld/05-cast-resolve.md)).

<!-- gen:fits -->
| Line under one mark | Fits the 45,496 B buffer? | Basis |
|---|---|---|
| one action, a few decisions | yes | `search_mark` runs it with no stall |
| a mass reshuffle | yes, just | the sizing case |
| a rollout of D common decisions | while D is under about 206 | 221 B per common decision, measured on the real-card game |
| a runout to the end of a game (984 common decisions) | no | it needs about 217,000 B at the measured rate (estimate) |
<!-- /gen:fits -->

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

<!-- gen:replay -->
| Replay quantity | Value | Source |
|---|---:|---|
| encode plus decode one blob | 2,958,936 | `blob`, measured |
| one real-card posed decision | 14,937 | `real_game`, measured |
| replay is cheaper than a blob round trip while the line is under | about 198 decisions | arithmetic: 2,958,936 / 14,937 |
<!-- /gen:replay -->

Replay is the slow way to search and the right way to check: identical replays let a worker
send only the actions it chose, and the receiver re-runs them and compares hashes.

### Which wins

Undo pays a journal tax on every write of the line and a fixed price to roll back and re-pose;
copy pays the state's bytes once. Which is cheaper is measured, not modelled:

<!-- gen:crossover -->
Measured on the [search sim](../bench/methods.md#search-sim): 21 roots of the real-card game, the same 336 simulations at each depth, D counted in common decisions on both engines (dirac with every decision posed), gaussian with explicit payment. Instructions per simulation:

| D | gaussian mark | gaussian fork | Cheaper, Callgrind | gaussian mark | gaussian fork | Cheaper, hardware counter | dirac fork, Callgrind | dirac fork, hardware counter |
|---:|---:|---:|---|---:|---:|---|---:|---:|
| 0 | 65,549 | 118,561 | mark (45% less) | 65,200 | 51,433 | fork (21% less) | 25,259 | 20,915 |
| 8 | 191,469 | 212,974 | mark (10% less) | 188,747 | 143,417 | fork (24% less) | 108,267 | 98,760 |
| 32 | 756,816 | 604,546 | fork (20% less) | 734,849 | 521,087 | fork (29% less) | 403,154 | 368,760 |

By Callgrind, mark is cheaper up to about D = 11, fork beyond (linear between the measured depths). By the hardware counter, fork is cheaper at every measured depth, D = 0 included. Per rollout decision from D = 0 to 32, mark costs 21,740 (Callgrind) and 21,060 (hardware) against fork's 15,284 and 14,770: the journal tax under a mark grows with the line, while the fork's copy is paid once. The counters disagree on the fixed part because a fork is a block copy that Callgrind counts word by word and the processor about once; neither is wall time.
<!-- /gen:crossover -->

![One search sim by rollout depth, Callgrind](img/09-depth.svg)

![One search sim by rollout depth, hardware counter](img/09-depth-perf.svg)

<!-- gen:wins -->
<details>
<summary>Full table: which wins, 6 rows</summary>

| Use | Wins | Why |
|---|---|---|
| shallow search, many branches (D = 0 to 8) | undo by Callgrind, copy by the hardware counter | the cheaper child at D = 0 and 8: mark and mark under Callgrind, fork and fork on the hardware counter |
| deep rollouts (D = 32) | copy | the cheaper child at D = 32: fork under Callgrind, fork on the hardware counter; the journal tax grows with every event and the buffer holds about 206 common decisions |
| runouts to the end of the game | copy once, then play with no mark | no mark open means no journal; one game overflows the buffer |
| parallel workers | copy, or replay to ship work | one child per worker; blob plus actions crosses a wire and checks by hash |
| hidden-information resampling | copy per sample, undo inside it | a redeal is a large write; sims under it are shallow |
| verification, divergence hunting | replay | determinism makes replays identical ([12](../hld/12-state-blob.md)) |

</details>
<!-- /gen:wins -->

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

<!-- gen:redeal -->
| Redeal on | What it costs | Basis |
|---|---|---|
| a fork | C, then one write per hidden slot, no journal | `fork` 74,205 measured; writes estimated |
| the root under an undo mark | the writes plus their undo records; a 99-card shuffle journals 3,208 B | [01](../hld/01-store-identity-zones.md#bookkeeping-worst-cases) |
| four seats' hidden cards (about 360) under a mark | about 11,500 B, a quarter of the buffer, before the line starts | estimate at 32 B a card, the shuffle's rate |
| the permutation itself | about 1,000 instructions for 60 cards | 01, a design estimate |
| `derived` after the redeal | between one slot's refresh and a full rebuild | `derive_dirty1` 2,867 to `derive_full` 138,610, measured |

A redeal can dominate. With many samples and few sims per sample, its price is paid per sim: at the full-rebuild bound it is 0.7 times a whole search sim at D = 8 by mark (191,469, measured). Redeal once per sample on a fork, then run that sample's sims by undo, and it is paid once.
<!-- /gen:redeal -->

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
turn by turn. Whole-game totals compare across engines; per-decision figures divide by every
decision, posed or elided.

![One game of real cards](img/09-game.svg)

<!-- gen:runout -->
| Engine | Posed decisions | Elided | Per game, Callgrind | Per decision (posed + elided) | Allocations per decision |
|---|---:|---:|---:|---:|---:|
| gaussian, explicit payment | 1,053 | 0 | 15.73M | 14,937 | 0 |
| gaussian, automatic payment | 988 | 0 | 16.07M | 16,263 | 0 |
| dirac, every decision posed (not reproducible from this repository) | 1,003 | 0 | 12.46M | 12,424 | 0.036 |
| dirac, default elision (not reproducible from this repository) | 170 | 833 | 12.44M | 12,402 | 0.036 |
| gorge (not reproducible from this repository) | 1,009 | 0 | 137.73M | 136,501 | 7.24 |
<!-- /gen:runout -->

<!-- gen:elision -->
Decision elision means an engine does not pose a decision with only one option; it answers it and steps on. dirac's default elides 833 of 1,003 decisions: per game it costs 12.44M against 12.46M with every decision posed (-0.2%; the driver's run-to-run spread was not recorded, so the sign is not shown to be real), but it removes 83% of the points where a policy or a search must run. Per-decision figures above divide by every decision, posed or elided, so they count the same decisions.

A "decision" also means different things per engine:
<!-- /gen:elision -->

![Decisions in that one game](img/09-decisions.svg)

| Engine | Mana payment | Attackers | Land play |
|---|---|---|---|
| gaussian | mana-window decisions, or none with automatic payment | one decision per attacker | its own decision |
| gorge | each land tapped as a priority decision | one multi-select | a decision |
| dirac | automatic | one at a time, then done | elided when forced |

<!-- gen:kinds -->
gaussian's 1,053 by kind: priority 917, mana 65, attackers 48, blockers 17, target 2, mulligan 4; with automatic payment the 65 mana-window decisions go and 988 remain. Per game gaussian is 1.3 times dirac and 0.11 times gorge (Callgrind, whole games).
<!-- /gen:kinds -->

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

instructions per game = searched moves x sims per move x cost per sim + the game itself.
The cost per sim is measured (the search sim at D = 8); the rest are stated choices.

<!-- gen:budget_inputs -->
| Budget choice | Value | Why |
|---|---:|---|
| sims per move | 100 | a modest search |
| rollout depth D | 8 common decisions | a measured depth of the search sim |
| searched moves per game | 170 | common decisions with two or more common actions in the measured game: 170 on gaussian, 170 on dirac, the same decisions |
| instructions per second per core | 3G to 9G | 1 to 3 per cycle at 3 GHz |
<!-- /gen:budget_inputs -->

<!-- gen:budget -->
<details>
<summary>Full numbers: why this decides learning speed, 10 rows</summary>

| Engine (child) | Counter | Cost per sim (measured) | Per move | Per game, search + play | Games per core-hour |
|---|---|---:|---:|---:|---:|
| gaussian, child by mark | Callgrind | 191,469 | 19.15M | 3.27G | 3,302 to 9,906 |
| gaussian, child by mark | hardware | 188,747 | 18.87M | 3.22G | 3,350 to 10,050 |
| gaussian, child by fork | Callgrind | 212,974 | 21.30M | 3.64G | 2,970 to 8,910 |
| gaussian, child by fork | hardware | 143,417 | 14.34M | 2.45G | 4,402 to 13,207 |
| gaussian, mark, automatic payment | Callgrind | 192,766 | 19.28M | 3.29G | 3,280 to 9,839 |
| gaussian, mark, automatic payment | hardware | 190,116 | 19.01M | 3.25G | 3,326 to 9,977 |
| gaussian, fork, automatic payment | Callgrind | 214,646 | 21.46M | 3.67G | 2,947 to 8,840 |
| gaussian, fork, automatic payment | hardware | 145,142 | 14.51M | 2.48G | 4,350 to 13,049 |
| dirac, child by fork | Callgrind | 108,267 | 10.83M | 1.85G | 5,828 to 17,485 |
| dirac, child by fork | hardware | 98,760 | 9.88M | 1.69G | 6,388 to 19,165 |

</details>

Estimates over measured inputs: cost per sim is the search-sim bench at D = 8; the game itself is `real_game` times posed decisions on gaussian and the measured whole game on dirac; gorge has no search-sim run and is left out. Every engine is charged the same searched moves, counted in the same common decisions.
<!-- /gen:budget -->

![Estimated self-play games per core-hour](img/09-budget.svg)

<!-- gen:budget_text -->
The search is 99.5% of gaussian's game at this budget; the game itself is the rest. Per sim, gaussian by mark is 1.8 times dirac under Callgrind; on the hardware counter gaussian's cheaper child (fork) is 1.5 times dirac. The levers, by how much each moves the budget:
<!-- /gen:budget_text -->

<!-- gen:levers -->
<details>
<summary>Full table: why this decides learning speed, 9 rows</summary>

| Design choice | What it moves | Measured | Effect on the budget |
|---|---|---|---|
| state size | copy cost, cache footprint | 222,232 B against 42,576 B; `fork` 74,205 against 4,590 | making the child is 36% of a gaussian fork sim at D = 8, 4% of dirac's (Callgrind stage tables) |
| undo against copy | restore | the search sim by depth, above | mark is cheaper at D = 8 by Callgrind, fork by the hardware counter; the gap is under 24% of a sim |
| cost per real decision | everything | per rollout decision, D = 0 to 32: gaussian mark 21,740, dirac 11,884 | gaussian's sim is 1.8 times dirac's; this is the gap (stage tables on the [search sim](../bench/methods.md#search-sim) page) |
| automatic payment | decisions per cast | 65 of 1,053 posed decisions are mana windows | 65 fewer posed decisions per game; a D = 8 sim by mark +0.7% |
| decision elision | search points, not rules work | dirac: 170 posed, 833 elided per game | the searched-move count; gaussian would need its own one-option count (its common decisions with two or more actions: 170) |
| maintained legal lists | the legal list per decision | `legal` 2,684 with stub cards; legal option generation 27,394 of a D = 8 sim | the `cast_cand` and `mana_potential` views are reserved, unbuilt |
| incremental derived state | apply and rollback | `derive_dirty1` 2,867 against `derive_full` 138,610 | `transition` 14,756 to 10,428, `search_mark` 39,493 to 23,463 over the release-profile baselines (#283 on) |
| zero allocation | allocator and collector time | 0, 0.036 and 7.24 per real decision | gorge: 236 allocations per action tried |
| determinism | checkable distributed work | Callgrind repeats agree exactly; blob plus actions replays | a worker's result is verified by re-running its actions |

</details>
<!-- /gen:levers -->

![gaussian per unit over its baselines](img/09-history.svg)

## 6. What gaussian chose, what it costs, what is open

<!-- gen:stands -->
<details>
<summary>Full table: what gaussian chose, what it costs, what is open, 7 rows</summary>

| | Where gaussian stands | Evidence |
|---|---|---|
| ahead | trying a move by undo: 23,463, against 804,365 (dirac, every decision posed) and 1,849,108 (gorge) for fork, apply, drop | `search_mark`; [comparison](../bench/methods.md#reference-engines) |
| ahead | no allocation anywhere in play or search | every bench under the checking allocator |
| ahead | redeal reads per-slot known masks, so revealed cards stay revealed | [01](../hld/01-store-identity-zones.md), [12](../hld/12-state-blob.md) |
| behind | state size and copy: 5.2 times dirac's bytes, 16 times its copy (Callgrind) | `fork` |
| behind | cost per real search sim: 1.8 times dirac's at D = 8 (Callgrind), 1.3 times per whole game | search sim; `real_game` |
| behind | few cards: the measured decks avoid what the compiler cannot lower yet | the decks |
| open | which child is cheaper depends on the counter at D = 0 and 8 | search sim by depth, above |

</details>
<!-- /gen:stands -->

![Try one move and come back](img/09-try.svg)

### To be measured

| Cell | Waits on |
|---|---|
| the search sim on gorge, by depth | a gorge search-sim driver (its copy is a pointer-graph clone) |
| wall time of a fork against a rollback | a timed run; neither instruction counter is wall time |
| a redeal's cost: permutation, writes, `derived` refresh | `gx-search`'s determinise and a bench |
| gaussian's count of one-option decisions in the measured game | a count in `real_game` |
| self-play games per core-hour, measured end to end | a search driver |

## References

- Bench method, results and comparison: [README](../bench/methods.md#how-a-number-is-taken), [results](../bench/methods.md#bench-results), [comparison](../bench/methods.md#reference-engines).
- Every number and figure is generated by `tools/bench/article_charts.py` from the bench JSON
  (`--check` fails when the article disagrees; `tools/bench/page.py --check` runs it).
- Design: [01](../hld/01-store-identity-zones.md) (store, fork, known masks, determinise, worst
  cases), [03](../hld/03-events-journal.md) (undo marks, mark buffer, chance sources),
  [04](../hld/04-control-stack.md) (decisions and the legal list), [05](../hld/05-cast-resolve.md)
  (the cast's mark), [12](../hld/12-state-blob.md) (blob, replay, redaction),
  [14](../hld/14-speed-alloc.md) (live-bytes fork, allocation).
- Where the instructions go: the [search sim](../bench/methods.md#the-path-each-engine-takes-d--8) stage tables;
  the dated [performance review at 1b83484](../reports/audit-performance-1b83484.md).
- Earlier in this series: [One door](05-one-door.md) for the store and undo marks,
  [Frames, not call stacks](06-frames.md) for decisions, [What gorge and dirac taught us](01-gorge-lessons.md).

<!-- gen:provenance -->

---

*Provenance.* Measured at `b8f12d7605` with uncommitted changes to `crates/gx-bench/src/suite.rs` on 2026-11-30 02:24 UTC, release profile (fat link-time optimisation, 1 codegen unit), binary SHA-256 `cadd686596a0db21`. Counters and tools: Callgrind from valgrind-3.26.0; the hardware counter from perf version 7.0.14; rustc 1.98.0 (88d9e12ae 2026-08-18); C library glibc 2.43; hardware-counter host x86_64 cpu family 26, model 68, stepping 0, kernel 7.0.0-44-generic, 1-minute load 18.9 to 18.2 on 32 cores. Reference engines: gorge and dirac at gorge `28d54c578e`; their numbers are not reproducible from this repository unless a row says so. Every number on this page with its source file, row and counter: [`bench-manifest.json`](../hld/spec/bench-manifest.json). Re-make it: `python3 tools/bench/article_charts.py`.
<!-- /gen:provenance -->
