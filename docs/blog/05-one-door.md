# One door: the store, events and undo

A gaussian game is a shared program plus two flat, pointer-free `Copy` buffers:
the **store** (canonical rules state) and **derived** (every view, dirty bit and
generation). Every write to the store goes through one function, `emit`. This
article shows the store's budget, the door, and how the same bytes give undo,
replay and a chain hash.

Sources: [01](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/01-store-identity-zones.md)
(byte ledger), [03](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/03-events-journal.md)
(events, journal), D1, D4, D6, D8, D17 in
[00-decisions](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/00-decisions.md),
and the size test
[`layout_store.rs`](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/crates/gx-state/tests/layout_store.rs).

## Three buffers

| Buffer | Holds | Exported, hashed, undone? | Forked? |
|---|---|---|---|
| store | canonical rules state only (D1) | yes | yes |
| `derived` | views, caches, dirty bits, generations | no: `verify` can rebuild it | yes |
| `Scratch` | the layer walk, combat solver, staged batches, legal list (D2) | no: nothing in it survives a decision | never |

## The budget

<div class="stats cols3"><div class="stat"><span class="stat-q">Doc ledger, first cut</span><span class="stat-v">63,616 B</span><span class="stat-u">store at four seats</span><span class="stat-c">01's ledger</span></div><div class="stat"><span class="stat-q">Code, ledger v2</span><span class="stat-v">108,544 B</span><span class="stat-u">store at four seats</span><span class="stat-c">the size test, #220</span></div><div class="stat"><span class="stat-q">Ceiling</span><span class="stat-v">131,072 B</span><span class="stat-u">128 KB, D17</span></div></div>

The doc ledger in 01 totals 63,616 B at four seats. The ledger-v2 pass (#220)
resized the pools from worst-case four-seat Commander cases, and the code's size
test pins 108,544 B at four seats and 172,032 B at eight, 22,528 B under the
128 KB ceiling of D17. The docs write-back of ledger v2 had not merged at this
pin, so the two disagree until it does.

**Since this pin:** ledger v2 finished in #231. The store has 640 slots at four
seats and totals 122,496 B, 8,576 B under the ceiling, and 244,032 B at eight
seats; the table below shows the sizes at the pin. The current ledger is in
[01](../hld/01-store-identity-zones.md).

<figure class="bars">
<div class="bar hi"><span>mark buffer</span><span class="t"><i style="--v:1.000"></i><b>44,736 B</b></span></div>
<div class="bar hi"><span>slots</span><span class="t"><i style="--v:0.732"></i><b>32,768 B</b></span></div>
<div class="bar"><span>LKI</span><span class="t"><i style="--v:0.138"></i><b>6,160 B</b></span></div>
<div class="bar"><span>pending</span><span class="t"><i style="--v:0.086"></i><b>3,864 B</b></span></div>
<div class="bar"><span>ce records</span><span class="t"><i style="--v:0.080"></i><b>3,600 B</b></span></div>
<div class="bar"><span>control</span><span class="t"><i style="--v:0.070"></i><b>3,136 B</b></span></div>
<div class="bar"><span>all others</span><span class="t"><i style="--v:0.319"></i><b>14,280 B</b></span></div>
<figcaption>The undo mark buffer and the slots hold 77,504 of the store's 108,544 bytes at four seats.</figcaption></figure>

Source: `STORE_ROWS` in `layout_store.rs`; every row is a ledger row, in ledger
order, at its ledger size (D8).

<details>
<summary>Full numbers: the budget, 7 rows</summary>

| Row | Bytes, 4 seats | Why it is this size |
|---|---:|---|
| slots | 32,768 | 512 slots x 64 B, one cache line per object; S scales with seats |
| mark buffer | 44,736 | prior bytes since the newest open undo mark; a 99-card shuffle under `Undo` must fit (01 measured 3,208 B for one shuffle, 104 B per zone move) |
| LKI | 6,160 | last known information, freed by reference count (D17) |
| pending | 3,864 | triggered abilities waiting for the stack: a board wipe with several death triggers each |
| ce records | 3,600 | continuous effects from resolutions (611.2) |
| control | 3,136 | the control header, the 40-byte turn plan and the frame byte stack ([Frames, not call stacks](06-frames.md)) |
| padding | 92 | hot regions start on 64-byte lines; no byte is implicit padding |

</details>

Every pool carries a free mask, counted in its bytes. Exceeding any count is a
**capacity stall**: counted and visible to the gate, never a silent drop.

## A slot, the object record

<details>
<summary>Full numbers: a slot, the object record, 6 rows</summary>

| Bytes | Fields |
|---|---|
| 0-7 | incarnation (2), card (2), face (1), zone (1), owner and controller nibbles (1), known mask (1) |
| 8-15 | status (2), damage (2), timestamp (4) |
| 16-23 | attached (4), stack source (4) |
| 24-35 | three counter cells (4 each) |
| 36-47 | counter spill, cast X, cast flags, stack ability, targets at, choice at (2 each) |
| 48-63 | pile (2), cast-as (1), face down (1), base copy value (4), origin (2), `cmdr` (1), reserve (5) |

</details>

From the slot spec [`slot.toml`](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/layouts/slot.toml); design in 01's slot layout ([Records](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/01-store-identity-zones.md#records)).
Physical fields travel with the card; transient fields reset on a zone move (D20).
An object is named only by `ObjRef` = (slot u16, incarnation u16), and every event
that changes `ZONE` bumps the incarnation (CR 400.7).

## `emit`: the door

<figure class="strip"><ol>
<li><b>op</b><span>proposes events</span></li>
<li><b>act</b><span>probes repl_index for replacements</span></li>
<li class="hi"><b>emit, per event</b><span>journal, fold, set dirty, bump generations</span></li>
<li><b>act</b><span>observes trig_index for triggers</span></li>
</ol><figcaption>Only emit writes the store; act does the probing and the observing around it.</figcaption></figure>

`emit` is the only function that takes `&mut` to a store facet (D4). It never
probes, derives or suspends; `act` does the probing around it.

<details>
<summary>Full numbers: emit: the door, 6 rows</summary>

| Step of `emit` | Work |
|---|---|
| `WRITES[kind]` | one const-table load: the kind's static write-set |
| `journal.before` | only while a mark is open: save the prior bytes |
| fold | a match on kind; writes only facets in the write-set |
| generations | one increment per written facet, 1 to 20 |
| dirty | `dirty[slot] \|= write-set` |
| `journal.record` | `Full` only: append 16 bytes, fold the chain hash |

</details>

About 30 to 60 instructions before the fold (03, Algorithms). Under `verify`,
`emit` snapshots every facet outside the write-set and fails if the fold touched one.

### An event: 16 bytes

| Bytes | 0 | 1 | 2-3 | 4-7 | 8-11 | 12-14 | 15 |
|---|---|---|---|---|---|---|---|
| Field | kind | cause | batch id | `a` (ObjRef) | `b` | `c` (amount, zone, position) | seat and flags nibbles |

From [`03-event`](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/layouts/03-event.toml).
Fixed rows journal and hash with no allocation; a variable payload (a shuffle's
order) is staged in `Scratch` just before its emit.

## Event batches: four phases

<figure class="strip"><ol>
<li><b>1. Replace</b><span>the whole batch; a choice copies it into a Replace frame</span></li>
<li><b>2. Look back</b><span>probe triggers on the state before</span></li>
<li class="hi"><b>3. Emit</b><span>write every member</span></li>
<li><b>4. After write</b><span>probe triggers; queue to the pending area</span></li>
</ol><figcaption>A batch's look-back triggers see the state before phase 3 writes it, after-write triggers the state after.</figcaption></figure>

Events that happen at once share an event-batch id (D5). Look-back triggers
("leaves the battlefield", 603.10a) see the state before any member is written;
after-write triggers see it after. A choice in phase 1 copies the staged batch
into a `Replace` frame, because nothing in `Scratch` may survive a decision.

## Dirty bits and generations

`emit` only marks; nothing is recomputed until a view entry is read while dirty.
Generations only go up within a game (D11), even on rollback: an entry cached at
generation 41 must see 42 after a rollback, not 41 again.

## The undo mark

<figure class="strip"><ol>
<li><b>Cast opens a mark</b><span>CR 601.2a</span></li>
<li class="hi"><b>Each emit saves prior bytes</b><span>into the store's mark buffer; full is a capacity stall</span></li>
<li><b>Legal at 601.2i?</b><span>yes: CastCommitted closes the mark; no: roll back</span></li>
</ol><figcaption>A cast can be undone until it is legal: its mark keeps every byte the cast overwrote.</figcaption></figure>

<details>
<summary>Full numbers: the undo mark, 6 rows</summary>

| Property | How |
|---|---|
| one rollback mechanism | the undo mark (D6); no compensating events, no whole-state copies |
| cost | the bytes the attempt wrote, typically 5 to 40 events for a cast |
| fork mid-cast | the mark buffer is a store region, so the fork carries the open mark |
| frames | the mark records the control header and decision record; rollback truncates the stack to it |
| things rollback may not undo (733.1) | `keep` records: re-emitted in order after the restore, random results replayed as `Tape` rows |
| overflow | `CapacityExceeded{undo}`, counted; no fork fallback |

</details>

| Journal mode | Keeps beyond the open mark | Cost with no mark open |
|---|---|---|
| `NoJournal` | nothing | one branch per event |
| `Undo` | marks the caller opens (search undoes a transition in place) | one branch per event |
| `Full` | every event in the `Full` ring | 16 bytes and a hash step per event |

The mode is a type parameter `J: Journal`, so search and benches pay only for the
open mark, and the same code serves undo and replay.

## The `Full` ring and the chain hash

The `Full` journal is a true ring of 32,768 rows, 512 KiB, allocated once when the
log is built, so appending, marking and rollback allocate nothing
([`log.rs`](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/crates/gx-log/src/log.rs)).
N is at least the 2,792 events one open mark can hold, plus four busy four-seat
rounds. The hash keeps folding across wraps.

| Log | `gxchain64` v1 |
|---|---|
| no rows | `0x6a09e667f3bcc908` |
| one row of 16 zero bytes | `0xe3855d0319835b6a` |
| one row `00 01 .. 0f` | `0x2f5b2cee248e9380` |
| one row of 16 `ff` bytes | `0xc9b48c739f842fbd` |

Golden vectors from 03 [Chain hash](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/03-events-journal.md#chain-hash).
Each step is a multiply-rotate fold over the row's two 8-byte words, a bijection
for either word with the other fixed. So a change to one 8-byte word always
changes the hash; a change to both words of one row can collide, since 128 bits
map onto 64. It detects divergence; it is not a security measure.

| Choice | gorge | gaussian |
|---|---|---|
| hash | SHA-256 per event | 64-bit fold, about 12 integer ops per row |
| random results | replay from the seed | `Chance` and `Shuffle` events; `Tape` replays results |
| undo | compensating event | undo mark |
