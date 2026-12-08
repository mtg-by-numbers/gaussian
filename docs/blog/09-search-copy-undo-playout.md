# Copy, undo or play it out

*Building a bot · part 2 of 16*


A search bot thinks by trying lines of play in its head, thousands of them for every move it
makes. Each try leaves the real position, plays a short line, scores where it ends and comes
back. How the engine comes back (copy the position, undo the line, or replay it from a saved
point) sets the price of every try, and so how fast a bot can learn by playing itself.

> **The short version**
>
> - A search's inner loop is "leave, play, score, come back". The coming back is the part the rules engine controls.
> - There are three ways back: **copy** the position first, **undo** what the line wrote, or **replay** from a checkpoint. Each one pays for something different.
> - In gaussian, undo is cheaper for short lines and copying wins for long ones, crossing at about eleven decisions of rollout under one counter; on the processor's own counter copying wins everywhere. The two counters disagree because a copy is one big block move.
> - For self-play, the search is nearly the whole cost of a game, so the price of one try decides how many games a core plays per hour. gaussian manages between half and two-thirds of the rate of dirac, a lean reference engine.
> - Undo has a hard limit: a fixed-size buffer. Short searches fit easily; playing a game to its end does not.

*Previously in this series: [How a search looks ahead](13-search-primer.md), a primer on tree search for a four-seat pod.*

<div class="stats cols3"><a class="stat" href="#6-what-gaussian-chose-what-it-costs-what-is-open"><span class="stat-q">Trying one move by undo</span><span class="stat-v">16,637</span><span class="stat-u">instructions, against 804,365 for dirac (every decision posed) and 1,849,108 for gorge to copy, apply and drop</span><span class="stat-c">measured at 8a6fad5b92</span></a><a class="stat" href="#which-wins"><span class="stat-q">Where undo stops winning</span><span class="stat-v">D = 11</span><span class="stat-u">rollout decisions, under Callgrind; fork wins at every depth on the hardware counter</span><span class="stat-c">measured at 8a6fad5b92</span></a><a class="stat" href="#5-why-this-decides-learning-speed"><span class="stat-q">The search's share of a self-play game</span><span class="stat-v">99.5%</span><span class="stat-u">100 sims per move at depth 8; the game itself is the rest</span><span class="stat-c">estimate, measured at 8a6fad5b92</span></a></div>

## How to read the numbers

Every number here is a count of machine instructions, taken two ways. Callgrind, a
simulator, counts every instruction exactly and gives the same answer on every run. The
processor's hardware counter counts what the chip really retired. They agree closely, except
on one thing that matters a lot on this page: copying a block of memory. Callgrind counts a
block copy word by word, while the processor does it in about one instruction, so copies look
far dearer under Callgrind. Where that changes the answer, both are given.

Instructions are not time, but a rough rule turns them into time: a modern core does one to
three instructions per clock tick at about three billion ticks a second. The comparisons are
against two public reference engines: dirac, a compact engine with one small flat state, and
gorge, an earlier engine built around a graph of objects.

<details>
<summary>Engineering notes: sources, kinds of number, counters</summary>

Sources: the bench pages ([method](../bench/methods.md#how-a-number-is-taken), [results](../bench/methods.md#bench-results),
[comparison](../bench/methods.md#reference-engines), [search sim](../bench/methods.md#search-sim)); the design topics
[01](../hld/01-store-identity-zones.md), [03](../hld/03-events-journal.md), [04](../hld/04-control-stack.md),
[05](../hld/05-cast-resolve.md), [12](../hld/12-state-blob.md) and [14](../hld/14-speed-alloc.md).

<!-- gen:sources -->
Numbers from: gaussian commit `a424ebfd9b` (release profile (fat link-time optimisation, 1 codegen unit); [`bench-baseline.json`](../hld/spec/bench-baseline.json) and [`bench-search-sim.json`](../hld/spec/bench-search-sim.json)); gorge and dirac at gorge commit `28d54c578e` (go1.26.3 linux/amd64, gc, -trimpath, no -gcflags (optimised: no -N -l), no -race, GOAMD64=v1 (read from the binary with `go version -m`); [`bench-reference.json`](../hld/spec/bench-reference.json)). Every number below is generated from those files by `tools/bench/article_charts.py`; Callgrind `Ir` per unit at four seats unless a column says otherwise. Every gorge and dirac number is not reproducible from this repository: their drivers are untracked copies.
<!-- /gen:sources -->

| Kind | Meaning |
|---|---|
| measured | a bench or a reference-engine row in the committed JSON |
| estimate | arithmetic over measured inputs, every input named (the worked budget) |
| to be measured | no number yet; listed once, [at the end](#to-be-measured) |

Instructions are the measurement and time is a rule of thumb: a modern core retires
1 to 3 instructions per cycle at about 3 GHz ([how to read these numbers](../bench/methods.md#how-to-read-these-numbers)).
Callgrind counts every word of a block copy, the hardware counter about once, so copies
are given under both ([copies count differently](../bench/methods.md#copies-count-differently)).

</details>

## 1. What a search needs from a rules engine

A search repeats one small loop. It starts at the **root**, the real position. It makes a
**child**, a copy-like position it is allowed to change. It applies the one action it is
trying, then plays a **rollout**: a few more decisions, chosen by a cheap rule, to see where
the action leads. The position it ends on is the **leaf**; the search scores it and goes back
to the root for the next try. One pass round this loop is a **search sim**.

![One search sim leaves the root, plays a line, scores the leaf and comes back; the three ways to come back each pay for something different.](img/09-loop.svg)

To run that loop, the engine owes the search four things. It must list the legal actions at
each decision. It must apply one and step forward to the next decision. It must get back to
the root. And it must hide what the searching seat is not allowed to see, such as the other
players' hands. The first two are the ordinary work of playing a game; this page is mostly
about the third, and section 3 covers the fourth.

<details>
<summary>Engineering notes: the loop, the terms and the price of each need</summary>

<figure class="strip"><ol>
<li><b>Root</b><span>the position the search starts from</span></li>
<li><b>Make a child</b><span>a position it may change</span></li>
<li><b>Apply one action</b><span>the root action being tried</span></li>
<li><b>Roll out</b><span>D more decisions</span></li>
<li class="hi"><b>Leaf</b><span>score it, drop the child, back to the root</span></li>
</ol><figcaption>One search sim leaves the root, plays a short line and comes back; how cheaply it comes back is what this page measures.</figcaption></figure>

The terms (search sim, root, child, rollout, leaf, common decision, redeal, runout, decision
elision) are the [glossary](../glossary.md#speed-and-allocation)'s; the
[search sim page](../bench/methods.md#what-one-search-sim-is) defines the measured loop.

The engine owes the search four things, and each has a price:

<!-- gen:needs -->
| The search needs | gaussian's mechanism | Price, measured (Callgrind) |
|---|---|---|
| list the legal actions | the legal list at every posed decision ([04](../hld/04-control-stack.md)) | `legal` 2,113 per listing (stub cards) |
| apply one and reach the next decision | `apply` then `step` | `transition` 6,810 (stub cards); `real_game` 11,966 per posed decision (real cards) |
| come back to the root | an undo mark or a fork | `search_mark` 16,709; `fork` 52,332 |
| hide what the seat cannot see | known masks and a redeal | to be measured |
<!-- /gen:needs -->

</details>

## 2. Three ways to come back to the root

There are three honest ways home, and each one bills you for something different.

- **Copy.** Before the line, copy the whole position; afterwards, throw the copy away. The bill is the size of the position, paid once, however long the line is. In gaussian a copy is a **fork**.
- **Undo.** Play the line on the real position, but before every write, save the bytes about to be overwritten. Afterwards, put them all back. The bill grows with what the line changed, plus a fixed fee to roll back. In gaussian the saved point is an **undo mark**.
- **Replay.** Keep a checkpoint and the list of actions since it. To get anywhere, start from the checkpoint and play the actions again. The bill grows with the number of decisions since the checkpoint.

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

Copying is simple and its cost is easy to predict: it follows the size of the position. That
is where gaussian is at a disadvantage. Its position (the store, which holds the game, plus
`derived`, the precomputed views of it) is about five and a half times the size of dirac's
single flat state, and a copy costs about eleven times as much under Callgrind, seven times
on the hardware counter. gaussian copies only the bytes in use, never allocates, and never
copies its per-thread scratch space, but bytes are bytes.

gorge sits at the far end: its position is a web of objects linked by pointers, so a copy has
to walk the web and allocate fresh memory for each piece, dozens of allocations per copy.

<details>
<summary>Engineering notes: the fork, measured against dirac and gorge</summary>

<!-- gen:copy -->
gaussian's fork copies two buffers: the store (129,728 B at four seats) and `derived`, the views (105,016 B); `Scratch` is per thread and never copied ([01](../hld/01-store-identity-zones.md)). The live-bytes fork skips the mark buffer past its head, the control stack above its used mark and views not built yet ([14](../hld/14-speed-alloc.md#live-fork)). dirac copies one flat state; gorge walks a pointer graph and allocates.

![Copying a mid-game state: dirac's flat state is cheapest, gorge's pointer graph dearest, gaussian between.](img/09-copy.svg)

| Engine | What is copied | Callgrind `Ir` | Hardware counter | Allocations |
|---|---|---:|---:|---:|
| gaussian | live bytes of store + `derived` (234,744 B whole) | 52,332 | 7,254 | 0 |
| dirac (not reproducible from this repository) | `State.CopyFrom`, 37,432 B of a 42,576 B state | 4,590 | 1,031 | 0 |
| gorge (not reproducible from this repository) | `CloneInto` a spare, then release | 390,470 | 309,199 | 36 |

Copy cost follows state size: gaussian's state is 5.5 times dirac's and its copy costs 11 times as many Callgrind instructions, 7 times on the hardware counter ([comparison](../bench/methods.md#reference-engines)).
<!-- /gen:copy -->

</details>

### Undo

Undo turns the problem around. Instead of copying everything in case it changes, it records
only what does change. Each write under an undo mark first saves the bytes it is about to
overwrite; rolling back copies those saved bytes back and marks the affected views as stale,
so they are refreshed on demand. A short line that touches a handful of things costs very
little to take back.

The catch is the buffer that holds those saved bytes. It has a fixed size, chosen for one
worst case: every seat shuffling its hand and graveyard into its library and drawing seven.
A line that writes more than that stops with an error; there is no silent fallback to a copy.
A short search fits with room to spare. A full game does not come close.

![The undo buffer: a mass reshuffle just fits, a redeal takes about a quarter, a deep search sim a sixth; a rollout fills it at about 206 decisions; a game played to its end needs nearly five times the room.](img/09-buffer.svg)

There are also only four marks to go round, and the engine uses them for its own work too:
casting a spell holds one open from the moment it is announced until it is committed, so
a line that casts a spell inside a search uses a second mark on top of the search's own.

<details>
<summary>Engineering notes: undo records, the buffer, the mark stack</summary>

An undo mark records where the mark buffer stood; every write under it journals the
bytes it overwrites (an `UndoRec`: 8-byte header plus prior bytes); rollback copies them
back and sets the restored facets dirty, so `derived` refreshes what the line changed
([03](../hld/03-events-journal.md)).

![The more events one mark covers, the less undo costs per event.](img/09-undo.svg)

<!-- gen:undo -->
<details>
<summary>Full numbers: undo, 9 rows</summary>

| Undo quantity | Value | Source |
|---|---:|---|
| one action tried, mark to rollback and re-pose | 16,709 | `search_mark`, measured |
| the same action on a fork | 60,439 | `search_fork`, measured |
| apply alone (`search_fork` - `fork`) | 8,107 | arithmetic |
| fixed price of coming back by undo, R (`search_mark` - apply) | 8,602 | arithmetic: rollback, view refresh and re-pose |
| undo per event, whole (emit included) | 497 | `undo_16`, measured |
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

The figure's "nearly five times" is 217,000 / 45,496 (both from the table above); its D = 32
search sim bar is the measured upper end of the 240 to 7,263 B per sim range in the undo table.

</details>

### Play it out and replay

The third way never restores anything. It saves a checkpoint (in gaussian, the **state blob**,
a compact serialised copy of the whole game) and the actions and random results that follow,
and rebuilds any position by playing them again. That is slow as a search tool: saving and
loading one blob costs as much as replaying about two hundred decisions. But it is exactly the
right tool for checking work. Because the engine is deterministic, a worker can send just the
actions it chose, and the receiver re-runs them and compares a hash of the result.

<details>
<summary>Engineering notes: replay, measured</summary>

No restore at all: re-derive the position from a checkpoint by replaying the decisions
since it. gaussian's checkpoint is the state blob, and a position sent over a wire is
"blob plus the actions and random results that follow" ([12](../hld/12-state-blob.md)).

<!-- gen:replay -->
| Replay quantity | Value | Source |
|---|---:|---|
| encode plus decode one blob | 2,273,526 | `blob`, measured |
| one real-card posed decision | 11,966 | `real_game`, measured |
| replay is cheaper than a blob round trip while the line is under | about 190 decisions | arithmetic: 2,273,526 / 11,966 |
<!-- /gen:replay -->

Replay is the slow way to search and the right way to check: identical replays let a worker
send only the actions it chose, and the receiver re-runs them and compares hashes.

</details>

### Which wins

Undo pays a little on every write and a fixed fee to roll back; copy pays the whole position
once. So undo should win for short lines and copy for long ones. We measured it rather than
modelling it: 21 positions from a real-card game, the same simulations at three rollout
depths, on both counters.

![Under Callgrind, an undo mark is cheaper up to about eleven decisions of rollout and a fork beyond; on the hardware counter the fork is cheaper at every depth.](img/09-crossover.svg)

Under Callgrind the story is the expected one: undo is cheaper up to a rollout of about
eleven decisions, copying beyond. The hardware counter says copying is cheaper at every
depth, even with no rollout at all. The two disagree because a fork is mostly one block copy,
which Callgrind counts word by word and the processor does almost at once. Neither counter is
wall-clock time, so the honest summary is: for long rollouts, copy; for short ones, it is
close, and only a timed run will settle it.

What the measurement does settle is the slope. Every extra rollout decision costs more under
an undo mark than on a fork, because the mark keeps paying its tax on every write while the
fork paid once up front. Playing a game to the end, the job of a runout, is clearly a job for
a copy with no mark open.

<details>
<summary>Engineering notes: the search sim by depth</summary>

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

![Under Callgrind, an undo mark is cheaper for short rollouts and a fork for long ones.](img/09-depth.svg)

The crossover in the figure is the linear interpolation the block above states, between the
measured D = 8 and D = 32 points of the Callgrind columns.

</details>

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

Magic hides things: hands, libraries, face-down cards. A bot searching for one seat must not
peek, so before it plays a line it invents a **world**: one full guess at every card that seat
cannot see, consistent with everything it does know. It searches that world, then invents
another, and so on. Making one such guess is a **redeal**.

What the seat knows matters. If an opponent earlier revealed a card from their hand, say a
two-mana instant that counters a spell, a redeal must leave that card where it is and shuffle
only the rest. gaussian tracks this per card: each card carries a **known mask**, the set of
seats that know what it is. A redeal shuffles only the cards whose mask lacks the searching
seat, and nothing else in the position changes. gorge's equivalent shuffles hidden zones but,
by its own documentation, cannot tell a revealed card from an unrevealed one.

A redeal is a big write, so where it happens matters. Under an undo mark it eats about a
quarter of the buffer before the line even starts. On a fork it costs no journal at all. The
cheap pattern is to redeal once per world on a fork, then run that world's short searches by
undo inside it.

<details>
<summary>Engineering notes: known masks, the redeal's cost, which mark holds what</summary>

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
| a fork | C, then one write per hidden slot, no journal | `fork` 52,332 measured; writes estimated |
| the root under an undo mark | the writes plus their undo records; a 99-card shuffle journals 3,208 B | [01](../hld/01-store-identity-zones.md#bookkeeping-worst-cases) |
| four seats' hidden cards (about 360) under a mark | about 11,500 B, a quarter of the buffer, before the line starts | estimate at 32 B a card, the shuffle's rate |
| the permutation itself | about 1,000 instructions for 60 cards | 01, a design estimate |
| `derived` after the redeal | between one slot's refresh and a full rebuild | `derive_dirty1` 1,072 to `derive_full` 149,920, measured |

A redeal can dominate. With many samples and few sims per sample, its price is paid per sim: at the full-rebuild bound it is 0.8 times a whole search sim at D = 8 by mark (191,469, measured). Redeal once per sample on a fork, then run that sample's sims by undo, and it is paid once.
<!-- /gen:redeal -->

| Marks in use | Holder |
|---|---|
| 1 | the redeal (when not on a fork) |
| 2 | the search sim's child |
| 3 | a cast in progress inside the line |
| 4 | spare |

</details>

## 4. Runouts

A **runout** is the other kind of look-ahead: play the whole game to its end with a cheap,
fast policy and see who wins. One copy at the start is spread over hundreds of decisions, so
what matters is the plain cost of a decision with real cards.

To compare fairly, we played one game three times: the same four decks, the same deal and the
same policy on gaussian, dirac and gorge. The three engines played the same lands, cast the same
spells, attacked with the same creatures and dealt the same damage, turn by turn.

![One game of real cards: gorge costs an order of magnitude more than gaussian and dirac.](img/09-game.svg)

dirac is the cheapest, gaussian costs about a third more, and gorge nearly nine times as
much as gaussian, much of it in memory allocation: gorge allocates several times per decision,
gaussian never. Counting "decisions" across engines takes care, because each engine draws
the line in a different place. One engine asks a separate question for each land tapped for
mana; another pays mana automatically. dirac also skips any decision with only one option
(**decision elision**), which barely changes its cost per game but removes most of the points
where a search would have to stop and think.

<details>
<summary>Engineering notes: the runout, measured; what a decision is per engine</summary>

A runout plays to the end of the game with a cheap policy. One restore is spread over
hundreds of decisions, so what dominates is the plain per-decision cost with real cards,
legal list included. The measured case is one game: the same four decks, the same deal and
the same policy on three engines, with identical lands, casts, attackers and combat damage
turn by turn. Whole-game totals compare across engines; per-decision figures divide by every
decision, posed or elided.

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

| Engine | Mana payment | Attackers | Land play |
|---|---|---|---|
| gaussian | mana-window decisions, or none with automatic payment | one decision per attacker | its own decision |
| gorge | each land tapped as a priority decision | one multi-select | a decision |
| dirac | automatic | one at a time, then done | elided when forced |

<!-- gen:kinds -->
gaussian's 1,053 by kind: priority 917, mana 65, attackers 48, blockers 17, target 2, mulligan 4; with automatic payment the 65 mana-window decisions go and 988 remain. Per game gaussian is 1.3 times dirac and 0.11 times gorge (Callgrind, whole games).
<!-- /gen:kinds -->

</details>

## 5. Why this decides learning speed

A bot that learns by self-play makes its training data by playing games against itself, with
a search at every move. The cost of a game is roughly: moves searched, times sims per move,
times the cost of one sim, plus the game itself. Take a modest search, 100 sims per move with
rollouts of eight decisions, over the 170 moves in our measured game that have a real choice.

![The search is nearly all of a self-play game's cost, so the cost of one sim sets how many games a core plays per hour.](img/09-selfplay.svg)

The search is almost the entire bill: the game itself is a rounding error. So games per
core-hour come straight from the cost of one sim. At this budget gaussian plays roughly three to
thirteen thousand games per core-hour, depending on how many instructions the processor
manages per tick; dirac, with its smaller state and cheaper decisions, plays one and a half to
nearly two times as many. The gap is mostly the cost of a real-card decision, not the choice of copy or undo, which
moves the total by less than a quarter either way.

That points at the levers worth pulling: a smaller state to copy, cheaper decisions (legal
lists kept up to date rather than rebuilt, views refreshed only where something changed),
fewer decisions posed at all (automatic mana payment, skipping one-option decisions), and
keeping allocation at zero. Some have already been pulled: gaussian's cost per unit has fallen
steadily since its first baselines.

<details>
<summary>Engineering notes: the worked budget and its inputs</summary>

A self-play learner makes its training positions by playing games with a search at each
move. To first order:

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

</details>

<details>
<summary>Engineering notes: the generated budget chart, the levers, the history</summary>

![Estimated: the search is nearly all of a self-play game's cost, so the cost of one sim sets games per core-hour.](img/09-budget.svg)

<!-- gen:budget_text -->
The search is 99.5% of gaussian's game at this budget; the game itself is the rest. Per sim, gaussian by mark is 1.8 times dirac under Callgrind; on the hardware counter gaussian's cheaper child (fork) is 1.5 times dirac. The levers, by how much each moves the budget:
<!-- /gen:budget_text -->

<!-- gen:levers -->
<details>
<summary>Full table: why this decides learning speed, 9 rows</summary>

| Design choice | What it moves | Measured | Effect on the budget |
|---|---|---|---|
| state size | copy cost, cache footprint | 234,744 B against 42,576 B; `fork` 52,332 against 4,590 | making the child is 36% of a gaussian fork sim at D = 8, 4% of dirac's (Callgrind stage tables) |
| undo against copy | restore | the search sim by depth, above | mark is cheaper at D = 8 by Callgrind, fork by the hardware counter; the gap is under 24% of a sim |
| cost per real decision | everything | per rollout decision, D = 0 to 32: gaussian mark 21,740, dirac 11,884 | gaussian's sim is 1.8 times dirac's; this is the gap (stage tables on the [search sim](../bench/methods.md#search-sim) page) |
| automatic payment | decisions per cast | 65 of 1,053 posed decisions are mana windows | 65 fewer posed decisions per game; a D = 8 sim by mark +0.7% |
| decision elision | search points, not rules work | dirac: 170 posed, 833 elided per game | the searched-move count; gaussian would need its own one-option count (its common decisions with two or more actions: 170) |
| maintained legal lists | the legal list per decision | `legal` 2,113 with stub cards; legal option generation 27,394 of a D = 8 sim | the `cast_cand` and `mana_potential` views are reserved, unbuilt |
| incremental derived state | apply and rollback | `derive_dirty1` 1,072 against `derive_full` 149,920 | `transition` 14,756 to 6,810, `search_mark` 39,493 to 16,709 over the release-profile baselines (#283 on) |
| zero allocation | allocator and collector time | 0, 0.036 and 7.24 per real decision | gorge: 236 allocations per action tried |
| determinism | checkable distributed work | Callgrind repeats agree exactly; blob plus actions replays | a worker's result is verified by re-running its actions |

</details>
<!-- /gen:levers -->

![gaussian's cost per unit has fallen since its first baselines (Callgrind, log scale).](img/09-history.svg)

</details>

## 6. What gaussian chose, what it costs, what is open

**Where gaussian is ahead.** Trying a single move by undo is cheap: about fifty times cheaper than
copying, applying and dropping in dirac, and over a hundred times cheaper than in gorge. Nothing allocates memory anywhere in
play or search. And a redeal respects what each seat has actually seen.

**Where it is behind.** Its position is several times dirac's size, so copying costs much more,
and a real-card search sim costs nearly twice dirac's. The measured decks are also limited to
cards the compiler can already handle.

**What is open.** For short rollouts, which way back is cheaper depends on which counter you
believe. A timed run, a redeal benchmark, a search-sim driver for gorge, and an end-to-end
count of self-play games per core-hour are still to come.

The lesson for the rest of the series: the way back to the root is a real design choice, but
it is not where most of the cost lives. The cost lives in each decision a search plays through,
and in how many decisions it stops at. The [next article](14-search-lessons-and-direction.md)
takes the search primer's open questions and answers them with measurements from gorge's search.

<!-- gen:stands -->
<details>
<summary>Full table: what gaussian chose, what it costs, what is open, 7 rows</summary>

| | Where gaussian stands | Evidence |
|---|---|---|
| ahead | trying a move by undo: 16,709, against 804,365 (dirac, every decision posed) and 1,849,108 (gorge) for fork, apply, drop | `search_mark`; [comparison](../bench/methods.md#reference-engines) |
| ahead | no allocation anywhere in play or search | every bench under the checking allocator |
| ahead | redeal reads per-slot known masks, so revealed cards stay revealed | [01](../hld/01-store-identity-zones.md), [12](../hld/12-state-blob.md) |
| behind | state size and copy: 5.5 times dirac's bytes, 11 times its copy (Callgrind) | `fork` |
| behind | cost per real search sim: 1.8 times dirac's at D = 8 (Callgrind), 1.3 times per whole game | search sim; `real_game` |
| behind | few cards: the measured decks avoid what the compiler cannot lower yet | the decks |
| open | which child is cheaper depends on the counter at D = 0 and 8 | search sim by depth, above |

</details>
<!-- /gen:stands -->

### To be measured

| Cell | Waits on |
|---|---|
| the search sim on gorge, by depth | a gorge search-sim driver (its copy is a pointer-graph clone) |
| wall time of a fork against a rollback | a timed run; neither instruction counter is wall time |
| a redeal's cost: permutation, writes, `derived` refresh | `gx-search`'s determinise and a bench |
| gaussian's count of one-option decisions in the measured game | a count in `real_game` |
| self-play games per core-hour, measured end to end | a search driver |

*Next in this series: [What gorge's search taught us, and where gx-search goes](14-search-lessons-and-direction.md).*

## References

<details>
<summary>Engineering notes: references and how the numbers are made</summary>

- Bench method, results and comparison: [README](../bench/methods.md#how-a-number-is-taken), [results](../bench/methods.md#bench-results), [comparison](../bench/methods.md#reference-engines).
- Every number and figure is generated by `tools/bench/article_charts.py` from the bench JSON
  (`--check` fails when the article disagrees; `tools/bench/page.py --check` runs it).
- The hand-drawn figures (`09-loop`, `09-crossover`, `09-buffer`, `09-selfplay`) redraw numbers
  from this page's generated blocks; they are not regenerated by `article_charts.py`, so a
  baseline refresh that moves those numbers must redraw them too.
- Rounded ratios in the body, from this page's blocks: gorge's game "nearly nine times" gaussian's
  is 137.73M / 15.73M; trying a move by undo "about fifty" and "over a hundred" times cheaper is
  804,365 / 16,637 and 1,849,108 / 16,637; "between half and two-thirds" of dirac's games per
  core-hour is the ratio of the low ends of the budget table's ranges, row by row (gaussian against
  dirac, same counter).
- Design: [01](../hld/01-store-identity-zones.md) (store, fork, known masks, determinise, worst
  cases), [03](../hld/03-events-journal.md) (undo marks, mark buffer, chance sources),
  [04](../hld/04-control-stack.md) (decisions and the legal list), [05](../hld/05-cast-resolve.md)
  (the cast's mark), [12](../hld/12-state-blob.md) (blob, replay, redaction),
  [14](../hld/14-speed-alloc.md) (live-bytes fork, allocation).
- Where the instructions go: the [search sim](../bench/methods.md#the-path-each-engine-takes-d--8) stage tables;
  the dated [performance review at 1b83484](../history/reports/audit-performance-1b83484.md).
- Earlier articles: [the store's one door](../hld/03-events-journal.md#worked-example-one-door-one-cast) for the store and undo marks,
  [Worked example: a cast across a decision](../hld/04-control-stack.md#worked-example-a-cast-across-a-decision) for decisions, [What gorge and dirac taught us](01-gorge-lessons.md).

</details>

<!-- gen:provenance -->

---

*Provenance.* Measured at `a424ebfd9b` on 2026-12-08 14:47 UTC, release profile (fat link-time optimisation, 1 codegen unit), binary SHA-256 `f7eb1a026286c1f4`. Counters and tools: Callgrind from valgrind-3.22.0; the hardware counter from perf version 7.0.14; rustc 1.98.0 (88d9e12ae 2026-08-18); C library glibc 2.39; hardware-counter host x86_64 cpu family 26, model 68, stepping 0, kernel 7.0.0-44-generic, 1-minute load 18.9 to 18.2 on 32 cores. Reference engines: gorge and dirac at gorge `28d54c578e`; their numbers are not reproducible from this repository unless a row says so. Every number on this page with its source file, row and counter: [`bench-manifest.json`](../hld/spec/bench-manifest.json). Re-make it: `python3 tools/bench/article_charts.py`.
<!-- /gen:provenance -->
