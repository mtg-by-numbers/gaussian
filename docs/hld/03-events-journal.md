# Events, journal and determinism

Every write to the store is one 16-byte event passed to `emit`, which journals it, folds it and dirties what it wrote. This page is the single event catalogue and owns the four-phase batch contract.

Every write to the store is one 16-byte **event** passed to `emit`. This page
is the single event catalogue: 83 ordinary kinds in use below ordinal 96 (measured at `b0efcfb2f`, the `[[kind]]` rows of `docs/hld/spec/events.toml`; 91 rows with the eight reserved-for-deferred kinds), each with its payload and
its static **write-set**. A kind is a u8 and a kind mask a u128; at most 112
ordinary kinds are used (ordinals 0 to 95 and 104 to 119) and 96 to 103 and 120 to 127 are reserved for deferred mechanics, each
assigned by a landing plan in [15](15-everything-in.md) (D23, D24).
**D5, D24 (owner 12-06):** ordinary kinds may also use 104 to 119 (the deferred groups keep 96 to
103 and 120 to 127). A kind byte of 128 or more is an **internal kind**: a journal row (an undo mark,
a snapshot, a flag clear) that no trigger, replacement, bucket key, `emits` set or routine `events`
mask can name. Its kind mask is empty (`EventKind::mask` is 0, never an aliased bit), `WRITES` is
indexed by the whole byte (256 entries), and it has no bucket. Existing ordinals do not move (they
are in journal bytes and pins). Rejected: wider masks (every listener test doubles and about 45
`u128` sites change), and merging rare kinds into a family with a sub-kind in `cause` (renumbering
breaks journals; allowed only as a style for new families).

`emit` journals the event, folds it into the store, sets dirty bits and bumps
the **generation** of each facet it wrote; dirty bits and generations live in
`derived`, never in the store. Every event carries an **event-batch** id, so
simultaneous events are one batch.

Random outcomes are `Chance` and `Shuffle` events whose **random results** the
journal records, so a **replay** is a state blob plus the actions and random
results after it, and never needs the seed. Rollback has one mechanism, the
**undo mark**. Every event batch runs one four-phase contract, owned
[below](#event-batches). Terms: [glossary](../glossary.md); decisions D4, D5,
D6, D11 and D24 of [00-decisions](00-decisions.md) set this page.

## Rules designed here

<details>
<summary>Full numbers: rules designed here, 10 rows</summary>

| CR | What this topic fixes | Rules doc |
|---|---|---|
| 701 (all keyword actions) | each keyword action is one event kind, a `ZoneMove` with a named `cause`, or an `Act` notification (catalogue below) | the 701 docs |
| 121.1, 121.2, 121.5 | `Draw` is its own kind; a library-to-hand `ZoneMove` is not a draw | [121](../rules/121-drawing.md) |
| 103.4, 119.3, 119.5 | life changes only through `GainLife` and `LoseLife`; there is no "set life" kind. Starting life is not a change: `GameSetup` writes it before the game begins (103.4) | [119](../rules/119-life.md) |
| 400.7 | every kind whose write-set holds `ZONE` also holds `INCARNATION`: `ZoneMove`, `Draw`, `PushSpell`, `PushAbility`, `PopStack`, `CopyStack`; `Shuffle` also bumps the library's slots because it moves card identity between them, and `LibraryRandomBottom` the slots it moves ([01](01-store-identity-zones.md)) | 400 docs, [01](01-store-identity-zones.md) |
| 500.12 | no event is emitted between steps; `StepEnd` and `StepBegin` are adjacent | [500 to 505](../rules/500-505-turn-beginning-main.md) |
| 603.2, 603.2c, 603.10a | trigger events are emitted events; a batch is one look-back state, probed before any member is written, and one occurrence for "one or more" triggers | [08](08-triggers.md) |
| 704.3, 510.2, 800.4a | state-based actions, combat damage and a departure are each one event batch | [09](09-sba.md), [10](10-combat.md), [13](13-multiplayer.md) |
| 704.5b | `Draw` from an empty library writes `SEAT_MARKS` (the drew-from-empty flag) | [09](09-sba.md) |
| 701.24, 705, 706 | shuffles, coin flips and die rolls are `Shuffle` and `Chance` events carrying their results | 701 and 705/706 docs |
| 734.1 | an illegal cast or activation rolls back to its undo mark | [733, 734](../rules/733-734-shortcuts-illegal-actions.md), [05](05-cast-resolve.md) |

</details>

## HLD

### Context

![Events flow from act into emit, which folds into the store, sets dirty bits and writes the journal; the journal feeds the log ring.](img/03-event-flow.svg)

`emit` (in `gx-state::event`) is the only function that takes `&mut` to a
store facet. Ops never call it directly: they call `act` in `gx-core`, which
probes replacements, emits the final events and observes triggers (D4). Views
never write.

### Flow

![An op's event: replacement probe, look-back probe, then emit journals, folds, sets dirty and journals the record before the after-write probe.](img/03-emit-path.svg)

A single event is a batch of one, so this is the [batch contract](#event-batches)
with one member: `act` probes `repl_index` by the event's bucket key; a
choice suspends the op, which restarts at its pc and reads the `Replace`
frame's result ([07](07-replacement.md)). Look-back probes read the state
before the write, after-write probes the state after it ([08](08-triggers.md)).
`emit` itself never probes, derives or suspends.

### Decisions

<details>
<summary>Full numbers: decisions, 13 rows</summary>

| Decision | Chosen | Alternatives | Why (refs) |
|---|---|---|---|
| Mutation door | one `emit` in `gx-state::event`; folds are private to it | direct field writes with notification events (Forge, XMage, phase.rs) | A missing write-set is a compile error, not a stale view; gorge's [`events.Apply`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/events/apply.go#L155) proves one door holds in a full engine. |
| Who probes | `act` in `gx-core`: replace, emit, observe (D4) | probe inside `emit` and suspend it | A suspended `emit` would resume mid-fold; restarting the op at its pc keeps `emit` a straight line. |
| Event size | 16 bytes fixed, variable payload staged in `Scratch` | an enum of arbitrary size (phase.rs [`GameEvent`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/types/events.rs#L985)) | Fixed rows journal and hash with no allocation; a shuffle's order is staged in `Scratch` (D2) in phase 3, just before its emit, so no staged payload crosses a decision. |
| Kind count | a u8 kind, a u128 kind mask; at most 112 ordinary kinds used (0 to 95, 104 to 119), 96 to 103 and 120 to 127 reserved for deferred mechanics (D24) | a u64 mask of 64 kinds; an open enum | One AND still tests a mask; 16 reserved ordinals let a deferred rule land without renumbering ([15](15-everything-in.md)). |
| Bucket key | (kind, qualifier): `ZoneMove` splits into zone-move classes by from-zone, to-zone and cause; other kinds use the kind alone | one bucket per kind | Dies, enters, exile and draw listeners would otherwise share one hot `ZoneMove` bucket (D5). |
| Kind numbering | `#[repr(u8)]`, append-only, ordinals frozen by a test | renumbering per release | Logs and chain hashes stay valid across versions; gorge does the same ([`Kind`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/events/event.go#L48)). |
| Keyword actions | `ZoneMove` with a `cause` for moves; own kinds for state changes; one `Act` kind with an action id for notifications that write nothing else | one kind per keyword action | Keeps the catalogue well under 96; "dies" and "leaves" triggers match one zone-move class with a cause mask. |
| Simultaneity | an event-batch id in every event | one event per object with no grouping | CR 603.2c, 603.10a and 704.3 read a batch as one occurrence and one look-back state. |
| Journal | type parameter `J: Journal` | a runtime flag; always journal | Search and bench pay only for the open undo mark; the same code serves undo and replay. |
| Rollback | one undo mark: the store's mark buffer keeps the prior bytes since the newest open mark, and each mark records the control header (`top`, `used`, `depth`) and the decision record; overflow is a capacity stall (D6) | whole-state copy at each bookmark (XMage, phase.rs); a buffer beside the store; fork when the buffer fills; compensating events (gorge) | A cast rolls back in about the bytes it wrote, under every journal mode; a fork mid-cast carries the open mark; no reader skips a reversal event. |
| Randomness | `Chance` and `Shuffle` events; `ChanceSource` is `Rng` live, `Tape` in replay or import, `Search` when determinising | replay from the seed (gorge, phase.rs) | A replay survives a generator change, an engine fix that draws one more number, and an import from an engine that never had our seed. |
| Generator | xoshiro256** in `gx-state::rng`, 32 bytes in the store header | ChaCha20 (phase.rs), PCG (gorge [`rng.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/rng.go#L14)) | Fast, `no_std`, no dependency, `Copy`; cryptographic strength buys nothing once results are recorded. |
| Chain hash | `gxchain64` v1, a 64-bit multiply-rotate fold in `gx-log` over the 16-byte rows ("Chain hash" below) | a fixed-key SipHash; SHA-256 per event (gorge [`Log`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/events/log.go#L16)) | Divergence detection, not security; about 12 integer operations per row against about 10 SipHash rounds, inside `emit`'s 30 to 60 instructions; the blob differ names the facet. |

</details>

## LLD

### Data

![Event, 16 bytes](img/03-event.svg)

![UndoRec header, 8 bytes](img/03-undo-rec.svg)

![Undo mark, 16 bytes](img/03-mark.svg)

![Full journal mark, 16 bytes](img/03-full-mark.svg)

![Journal trait implemented by NoJournal, Undo and Full; the store owns a mark buffer and Full owns a log ring.](img/03-journal-types.svg)

The mark buffer is a store region ([01](01-store-identity-zones.md), D6): a
fixed byte array of `UndoRec` headers, each followed by the prior bytes it
saved, plus a stack of at most four open undo marks. A journal mode only decides
what it keeps beyond the open mark; the buffer itself is store bytes, so a fork
taken mid-cast carries the open mark and either branch can roll back. Each mark
records the buffer offset, 04's control header (`top`, `used`, `depth`, flags)
and the decision record as they stood at the moment it opened. generations are
`derived` regions; [01](01-store-identity-zones.md) holds their bytes and the
store header's `batch_next` counter.

**Codes.** Each u8 code below is numbered in listing order. The `region` of an
`UndoRec` is the store region it restores; `flags` of a `Chance` row holds its
`ChanceSource`; the `cause` of a `Chance` row is its purpose (CR 705, 706).

| Field | Codes |
|---|---|
| `UndoRec.region` | slot 0, seat 1, header 2, order 3, lki 4 (target 0 a row at `64 x row`, 1 free words, 2 spill entries at `16 x id`, 3 the `refs` byte of a row at `64 x row + 11`), pools 5, control 6 (target 1 turn plan, 2 frame bytes), ce 7, pending 8, combat 9, history 10, keep 11, full 12 (a `Full` journal mark follows), keep data 13 (a kept shuffle's order), facts 14 (a slot's facts word, or with `target` bit 15 a seat's facts record) |
| `ZoneMove.c` | destination zone in the low byte, position in the high 16 bits: 0 the top, k with k objects above it, `0xFFFF` the bottom; the from-zone is the slot's zone |
| `Chance` source (`flags`) | `Rng` 0, `Tape` 1, `Search` 2 |
| `Chance` purpose (`cause`) | coin 0, die 1, pick 2, planar 3, seating 4, reroll 5 (CR 706.8b), order 6 (a pick that orders hidden cards, CR 401.4, 701.24a) |

<details>
<summary>Full numbers: data, 7 rows</summary>

| Record | Size | Lives in |
|---|---|---|
| `Event` | 16 B, drawn above | journal rows, `Full` ring, a `Replace` frame's staged batch |
| `UndoRec` | 8 B header plus prior bytes; `len` is the exact byte count and the stored bytes are padded to 8; region `keep` is followed by 16-byte keep records instead | mark buffer |
| undo mark | 24 B, drawn above: `buffer_at` is u32, since the eight-seat buffer passes 64 KB | mark buffer's mark stack, four deep |
| `Full` journal mark | 16 B, drawn above: ring tail and chain hash | the store's mark buffer, after an `UndoRec` of region `full` (12), one per open undo mark under `Full`; `gx-log` keeps no stack of marks |
| mark buffer | the same in every mode, sized per seat count from the mass reshuffle in [01](01-store-identity-zones.md#bookkeeping-worst-cases): 45,504 B at four seats, 90,624 B at eight (`store::mark_buffer_bytes`); a zone move journals 104 B, a draw 120 B, a 99-card shuffle 3,208 B (`gx-state` test `mark_buffer_capacity_measured`). The first 8 bytes hold its cursor (head u32, open-mark count u8, the open savepoint's `save_used` u16, zero with none, and 1 zero byte), so 45,496 B (90,616 B) hold records; then the four-mark stack. A frame's 4-byte mark handle holds the stack index in its low byte and the mark's offset in the high 24 bits | store |
| `Full` ring | per game, 32,768 rows of 16 B (512 KiB) allocated once in `alloc_scope!(log.ring)`; it wraps over the oldest rows, never stalls, and refuses a mark or an export older than its rows ([14](14-speed-alloc.md#full-journal-ring)) | `gx-log` |
| payload staging (a shuffle's order, multi-object lists) | within one transition step, never across a decision | `Scratch` (D2) |

</details>

### The event catalogue

Each kind has one write-set, declared beside it in `const WRITES: [FacetSet;
128]`. **MOVE** names the full write-set of `ZoneMove`, which this table owns:
`ZONE`, `INCARNATION`, `ORDER`, `LKI`, `TIMESTAMP`, `CONTROLLER`,
`CONTROL_SINCE`, `KNOWN`, `TAPPED`, `PHASING`, `FACE_DOWN`, `CHARS_BASE`,
`COUNTERS`, `DAMAGE`, `DEATHTOUCHED`, `ATTACH`, `DESIGNATION`, `SEAT_MARKS`, `COMBAT`,
`STACK`, `CE`, `PILE`, `CONTROL`, `TALLY` (a played land counts toward the
seat's lands played this turn, CR 305.2; the set tail's stale-slot sweep writes
frame bytes; 02 "Set registers"), `STICKERS` (CR 123.5).

The slot reset (CR 400.7, 110.5b, 122.2, 506.4) writes all of them; `CE` is the
carry of 400.7a to 400.7d, `CONTROL_SINCE` restarts summoning sickness (CR
302.6), and `COMBAT` is the removal from combat, so a zone move needs no
`RemoveFromCombat`. `ControlChange` likewise clears its object's combat status
in its own fold (506.4). `RemoveFromCombat` is only for explicit removals: an
effect, type loss (the combat check), phasing and regeneration.

<details>
<summary>Every kind with its payload and write-set: 80 rows</summary>

| # | Event group | Kind | Payload (a, b, c, cause, flags) | Write-set | CR actions and names used elsewhere |
|---:|---|---|---|---|---|
| 0 | zone | `ZoneMove` | a obj (with cause `Create`: slot in the low 16 bits, `base` card in the high 16), seat the departed seat whose cards are dropped (800.4b); also the controller a card enters under when an effect (Cause::Effect) puts it onto the battlefield from a zone other than the stack (110.2a, 400.6), b with cause `Create`: card (bits 0 to 15), face (16 to 23), owner (24 to 31); any other move onto the battlefield: the face it enters with (low 4 bits), bit 8 transformed (712.9, 712.11a) and bit 9 tapped (614.1d); any other move into a library: bit 5 in a random order with others, bit 6 every player sees which card moves, so who knew it still does (401.2), bits 8 to 15 the seats that know the card there (400.2, 401.4); any move into exile of a spell that resolves: bit 11 it was cast as an Adventure and goes on one, which no other effect that exiles it says (716.3d); with cause `Cease`: the card, when it lay face down and is revealed as its owner leaves (708.9, 702.143f), or the melded permanent it is part of, c to zone and position, cause, flags with cause `Create`: token 1, copy 2 (D20); with cause `Discard`: cycled 4 (702.29c); with cause `Destroy`: can't be regenerated 4 (701.19c); with cause `Sacrifice`, `Discard` or `Exile`: 8 where the move is only asked about for a cost, never emitted (601.2h) | MOVE, `PENDING`, `SHIELDS` | destroy (701.8), sacrifice (701.21), exile (701.13), discard (701.9), mill (701.17), counter (701.6), return, put onto the battlefield; `Destroy`, `Discard`, `Sacrifice`, `CeaseToExist`; frees the trigger records naming the departing object (08); carries live shields across permanent-spell resolution (400.7b) |
| 1 | zone | `Draw` | seat, a obj (none when the library is empty) | MOVE, `DRAW_TALLY`, `SEAT_STATUS` | draw (121); from an empty library it moves nothing and sets the seat's drew-from-empty flag (704.5b) |
| 2 | zone | `Shuffle` | seat, c payload offset of the new order, flags source | `ORDER`, `KNOWN`, `CHARS_BASE`, `DESIGNATION`, `INCARNATION`, `RNG`, `CONTROL` | shuffle (701.24); `Shuffled` |
| 3 | zone | `LibraryOrder` | seat, c payload offset of the chosen order | `ORDER`, `KNOWN` | scry (701.22), surveil (701.25) order part |
| 4 | zone | `Reveal` | a obj or zone, b seat mask | `KNOWN` | reveal (701.20) |
| 5 | zone | `LookAt` | a obj or zone, b seat mask | `KNOWN` | look at |
| 6 | zone | `Conceal` | a obj or zone, b seat mask | `KNOWN` | a revealed card turned back; a player who may no longer look, or never could (406.3) |
| 7 | status | `Tap` | a obj; seat who taps it, none for its controller | `TAPPED` | tap (701.26) |
| 8 | status | `Untap` | a obj | `TAPPED` | untap (701.26) |
| 9 | status | `PhaseOut` | a obj | `PHASING` | phasing (702.26) |
| 10 | status | `PhaseIn` | a obj | `PHASING` | phasing (702.26) |
| 11 | status | `TurnFaceUp` | a obj; seat who turns it face up, none for a card revealed as it is cast | `FACE_DOWN`, `CHARS_BASE`, `KNOWN`, `TIMESTAMP` | turn face up (701.40, 702.37) |
| 12 | status | `TurnFaceDown` | a obj, cause manifest or cloak | `FACE_DOWN`, `CHARS_BASE`, `KNOWN`, `TIMESTAMP` | manifest (701.40), cloak (701.58) |
| 13 | status | `SetFace` | a obj, c face index, cause face-change code: transform, convert, flip, meld, merge, unlock, day and night | `CHARS_BASE`, `TIMESTAMP`, `PILE`, `DESIGNATION` | transform (701.27), convert (701.28), flip (709), meld (701.42), merge (731), unlock (709.5); `Transform`, `Convert`, `Flip`, `Merge`, `DayNight` |
| 14 | status | `Attach` | a obj, b host | `ATTACH`, `TIMESTAMP` | attach (701.3) |
| 15 | status | `Unattach` | a obj | `ATTACH` | unattach (701.3) |
| 16 | status | `ControlChange` | a obj, seat, b ce record, flags as the turn begins | `CONTROLLER`, `CONTROL_SINCE`, `TIMESTAMP`, `COMBAT` | exchange control (701.12); `ChangeControl` |
| 17 | status | `Designate` | a obj or seat, c designation id and value | `DESIGNATION`, `SEAT_MARKS` | goad (701.15), suspect, monarch (726), initiative (727), speed, commander (903.3), the venture marker's room (309.4, 309.4c triggers on it); ids 12 to 40 are the facts registry's (`gx-state::facts`: object designations in the facts word, seat facts, [01](01-store-identity-zones.md#facts-word)) |
| 18 | status | `Undesignate` | a obj or seat, c designation id | `DESIGNATION`, `SEAT_MARKS` | the same designations ending; a seat's commander pending-return bit (903.9a) writes `SEAT_MARKS` alone |
| 19 | counter | `AddCounters` | a obj or seat, b the source object that puts them (0 if none; CR 122.6), c counter id and n; the seat field names the player who puts them on an object (CR 122.6a), or the seat holding them (its cause byte is 1, `NOT_BY_EFFECT`, for a cost, the lore counter of a turn and a result of damage; CR 614.16) | `COUNTERS` or `SEAT_COUNTERS`, `TIMESTAMP` | proliferate (701.34), the counter part of many |
| 20 | counter | `RemoveCounters` | a obj or seat, c counter id and n | `COUNTERS` or `SEAT_COUNTERS` | remove counters |
| 21 | life | `GainLife` | seat, b n, a source | `LIFE`, `LIFE_TALLY` | gain life (119) |
| 22 | life | `LoseLife` | seat, b n, a source | `LIFE`, `LIFE_TALLY` | lose life, pay life (119.4) |
| 23 | damage | `MarkDamage` | a obj, b source, c n, flags deathtouch 1 | `DAMAGE`, `DEATHTOUCHED` | damage to a creature or battle (120.3) |
| 24 | damage | `ClearDamage` | a obj, b n (0 removes all) | `DAMAGE`, `DEATHTOUCHED` | cleanup (514.2), regeneration (701.19), remove damage (02 `REMOVE_DAMAGE`) |
| 25 | damage | `DamageDealt` | a source, b recipient, c n, flags combat 1, can't be prevented 2 (615.12) | `CMDR_DAMAGE`, `TALLY` | the occurrence triggers read (120.9, 120.10); commander damage (903.10a) |
| 26 | mana | `AddMana` | seat, c mana word | `POOL` | add mana (106) |
| 27 | mana | `SpendMana` | seat, c mana word | `POOL` | pay mana (601.2h) |
| 28 | mana | `EmptyPool` | seat | `POOL` | 500.4 |
| 29 | stack | `PushSpell` | a obj, b routine, c the face cast (low 8), cast-as mode (bits 8 to 15) and face-down profile (bits 16 to 23), seat controller (none for the owner) | MOVE, `PENDING` | cast (601.2a), with the face chosen (709.3, 712.8b, 716.3) and face-down profile (708.4, 702.168b); as any move (400.7) it leaves an adventure (716.3d) and frees the trigger records naming the card; a copy of a spell is `CopyStack` |
| 30 | stack | `PushAbility` | seat controller, a new obj (a free slot), b source, c ability ordinal, flags activated 1 (602; sets the object's `cast_flags` bit 15), else triggered (603.3) | `ZONE`, `INCARNATION`, `ORDER`, `STACK`, `TIMESTAMP`, `ACT_LOG`, `KNOWN`, `CONTROLLER`, `CONTROL` | activate (602), trigger put (603.3) |
| 31 | stack | `PopStack` | a ability obj, cause `Resolve`, `Counter`, or `Cease` (its controller left the game, 800.4a) | `ZONE`, `INCARNATION`, `ORDER`, `STACK`, `PENDING`, `KNOWN`, `CONTROLLER`, `TIMESTAMP`, `CONTROL`, `LKI`, `DESIGNATION` | an ability leaves the stack, clears its facts word (400.7) and releases the LKI rows it held (D17); a spell leaves by `ZoneMove` |
| 32 | stack | `CastCommitted` | a obj, cause cast zone | `CAST_TALLY` | 601.2i, 602.2b; commander tax count (903.8); `CommanderCast`, `BecameTarget` |
| 33 | choice | `ChoiceMade` | a the chosen action code (the fold ignores it), b the 4-byte word written, c its frame-byte offset (the register; for a choice with no register, the posing frame's header bytes 4 to 8, so b keeps that frame's pc and below); clears the pending flag | `CONTROL` | vote (701.38), choose |
| 34 | choice | `SetDecision` | a seat, answerer, decision kind, decision flags (one byte each), b posing frame offset (low 16) and action count (high 16); sets the pending flag | `CONTROL` | the decision `step()` returns ([04](04-control-stack.md)) |
| 35 | control | `FramePush` | c frame kind (bits 0 to 7), size in 8-byte units (8 to 19), header flags (20 to 23); a payload offset of the body, or `0xFFFFFFFF` for a zero body; b pc | `CONTROL` | none |
| 36 | control | `FramePop` | none | `CONTROL` | none |
| 37 | control | `FrameSet` | c frame-byte offset (bits 0 to 15) and width (16 to 17: 1, 2, 4 or 8 bytes), b value, a the high word of an 8-byte value | `CONTROL` | pass counter (117.4) |
| 38 | turn | `TurnBegin` | seat, flags 1 = the newest queued extra turn | `TURN`, `CONTROL`, `TURN_PLAN`, `CONTROL_SINCE`, `LIFE_TALLY`, `DRAW_TALLY`, `CAST_TALLY`, `TALLY`, `PENDING`, `COMBAT` | 500.1; `BeginTurn`; frees the once-each-turn trigger records off the stack (603.2h, 08); clears summoning sickness of every permanent the seat controls (302.6) and the seat's `lands_played` (305.2); zeroes every seat's this-turn tallies (ids below 48, the commander casts kept: they count for the game, 903.8) and the combat header's attacked-seats masks |
| 39 | turn | `StepBegin` | c step id (the plan's cursor) | `TURN`, `TURN_PLAN`, `COMBAT` | 500.1; `BeginPhase`, `BeginStep`; the beginning of combat step clears an earlier combat's header (507.1): `COMBAT` is written, and bumped, only then |
| 40 | turn | `StepEnd` | c step id (no store bytes; the step is the `Step` frame's) | `TURN` | 500.2 |
| 41 | turn | `PriorityTo` | seat | `CONTROL`, `TURN` | 117.3 |
| 42 | turn | `AddTurn` | seat, flags (queued newest first; eight at most) | `TURN_PLAN` | 500.7 |
| 43 | turn | `AddStep` | c step id (bits 0 to 7), the step it follows (8 to 15), and a second phase that follows it (16 to 23, or 0), b the waiting entry it may join, or 0; flags `SPLIT` (1): c an entry and 1 or 2 entries; `DROP` (2): c a mask of entries that are over; eight entries at most (`gx-state::event::plan_entry`) | `TURN_PLAN` | 500.8 |
| 44 | turn | `SkipNext` | seat, c skip bit (0 untap, 1 upkeep, 2 draw, 3 combat, 4 turn), flags 1 clears it | `TURN_PLAN` | 500.11 |
| 45 | combat | `DeclareAttacker` | seat attacking seat (layer 2's), a attacker, b target, c a permanent target's layer-2 controller plus one, flags entered | `COMBAT`, `HISTORY` | 508.1; `AttackDeclared`; flag entered is 506.3 and 508.4 (put onto the battlefield attacking, not declared), `EnterAttacking` |
| 46 | combat | `DeclareBlocker` | a blocker, b attacker, flags first pair, entered | `COMBAT`, `HISTORY` | 509.1; `BecomeBlocked`, `BecomeBlocking`; flag entered is 509.4, `EnterBlocking`; flags bit 2 is 509.1h with `a` an unblocked attacker and no blocker: its row is marked blocked, no pair (`BECOME_BLOCKED`) |
| 47 | combat | `RemoveFromCombat` | a obj; 0 with flag 1 when no combatant is left, flags bit 0: the combat phase ends (511.3), and every left row goes | `COMBAT` | 506.4 explicit removals: an effect, type loss (the combat check), phasing, regeneration; a zone move or control change clears combat in its own fold |
| 48 | effect | `CeAdd` | c ce record, a payload offset, flags keep stamp | `CE`, `TIMESTAMP` | 611.2 |
| 49 | effect | `CeEnd` | c ce record | `CE` | 611.2b, 514.2, 800.4a; `EndEffect` |
| 50 | effect | `ShieldUse` | a source of the prevented damage, c shield record, b amount used | `SHIELDS` | 615.7; lowers a prevention shield's remaining amount, and a used-up shield ends; replaces 07's `CeEnd` plus `CeAdd` stopgap |
| 51 | effect | `DelayedAdd` | c delayed record, cause (bit 0: record c takes the staged last-known row of its source, which leaves; bit 1: with its facts word) | `DELAYED`, `LKI` | 603.7, 603.7d, 608.2h |
| 52 | effect | `DelayedEnd` | c delayed record | `DELAYED`, `LKI` | 603.7c |
| 53 | effect | `TriggerPend` | c pending record, a payload offset of the record; the LKI images, the event group and each object's facts word (4 u16 words, D-ARCH1) follow per the cause bits; b what the source was attacking as it left plus 1 when the ability reads it, else 0 | `PENDING`, `LKI`, `STACK` | 603.2, 608.2h |
| 54 | effect | `TriggerPut` | a the new stack object (put; it takes the row's LKI references, D17; 0 releases them), c pending record, cause put or drop | `PENDING`, `LKI`, `STACK`, `DESIGNATION` | 603.3; drop is 800.4d and 725.1a (ending the turn removes pending triggers) |
| 55 | effect | `LinkSet` | a source, c linked-ability record | `LINK` | 607 |
| 56 | effect | `LinkClear` | c linked-ability record | `LINK` | 607 |
| 57 | random | `Chance` | a bound, b value (0 to bound - 1; die natural result = value + 1), cause purpose: coin, die, pick, planar, seating, reroll, order, c marks: bit 23 the result was changed (to the value in bits 0 to 15), bit 22 superseded by a reroll, bit 21 the coin was not called (CR 705.2), flags source | `RNG` | flip a coin (705), roll a die (706), random choice; `CoinFlipped`, `DieRolled`, `DieRerolled`, `RandomChosen` |
| 58 | game | `SeatLeaves` | b seat mask, cause reason | `SEAT_STATUS`, `SEAT_MARKS`, `COMBAT` | concede (104.3a), 800.4a; `PlayerLeft`; `COMBAT`: the left rows of its attacks and of attacks on it go |
| 59 | game | `GameOver` | b seat mask of winners | `SEAT_STATUS`, `GAME`, `KNOWN` | 104.2; `KNOWN`: every face-down permanent and spell and every foretold card is revealed (708.9, 702.143f) |
| 60 | game | `Restart` | none | `GAME` | restart (728) |
| 61 | history | `Tally` | seat, c counter id and n | `TALLY` | "this turn" counts; an id from 60 on is kept of earlier turns and set to n, not added to; ids 5 to 7 (creatures died, damage taken, nonland permanents entered) are zeroed at `TurnBegin` and never written by a `Tally` event; `DamageDealt` adds the amount dealt to a seat into damage taken (per #2249; the writers for ids 5 and 7 are a queued follow-up) |
| 62 | history | `Act` | cause action id, a obj, b second obj or a number, c a number | `HISTORY` | notifications with no state of their own: `Cycled`, `Crewed`, `Saddled`, `Exploited`, `Evolved`, `Mentored`, `Trained`, `Firebent`, `Plotted`, `PhenomenonEncountered` (312.5), `Planeswalk`, `RollToVisit`, `DieStored`, `BlockersDeclared` (509.1h: closes a `DeclareBlockers` batch, frenzy listens), `Scried` (701.22d), `Surveiled` (701.25d), `Explored` (701.44b), `Amassed` (701.47b): heard even when the action could do nothing; `DamagePrevented` (615.13): `a` the source, `b` the amount, `c` which prevention of the batch, written only when an ability hears it |
| 63 | game | `GameSetup` | seat starting seat, c seat count, format row and the automatic payment option (bit 16), b starting life (0 leaves life unchanged) | `TURN`, `CONTROL`, `GAME`, `LIFE` | start of game (103.1, 103.2, 103.4): the header's seat count, starting seat and format, and each seat's starting life, which is not a life gain (119.1) |
| 64 | stack | `StackWord` | a stack object, b value, c index, count, release and pool | `STACK` | a stack object's targets and choice pools: 601.2b, 601.2c, 601.2d, 115.7, 707.10c |
| 65 | turn | `DropTurn` | seat, the newest queued extra turn's | `TURN_PLAN` | 500.11, 800.4j: the newest queued extra turn leaves the queue with no `TurnBegin` (skipped, or its seat has left) |
| 66 to 69 | none | free | | | ordinary growth |
| 70 | combat | `CombatSnap` | a obj or 0 | `COMBAT` | 510.4: as the first combat damage step begins, sets the combatant row's `fs_snap` bit (a obj) and the header's first-step flag. |
| 71 to 75 | none | free | | | ordinary growth |
| 76 | stack | `CopyStack` | a new obj (a free slot), b the copied stack object, seat the copy's controller, c the LKI row that holds its image, cause bit 0 when it has left the stack (608.2h) | `ZONE`, `INCARNATION`, `ORDER`, `STACK`, `TIMESTAMP`, `KNOWN`, `CONTROLLER`, `CONTROL`, `CHARS_BASE`, `LKI`, `DESIGNATION` | 707.10, 707.10b: a copy of a spell or ability on the stack with the original's card, face, cast-as mode, X, modes and targets; it is not cast (707.10), and its `base` is the original's copiable values; a copied triggered ability takes its own reference to each LKI row it names (D17); the copy takes `COPY_MASK` of the original's facts word, `alt`, `opt` and `ref_seat`, the choices made casting it, not the cast-from zone nor the mana spent (707.10, [01](01-store-identity-zones.md#facts-word)) |
| 77 to 79 | none | free | | | ordinary growth |
| 80 | effect | `ShieldEnd` | c shield record | `SHIELDS`, `LKI` | 514.2, 615.1, 800.4a: a prevention shield's duration ends (cleanup) or its source's owner, its recipient or its recipient's owner leaves; the row is freed and zeroed |
| 81 | control | `SbaChecked` | a seat mask | `SEAT_MARKS` | 704.5b: the state-based check read the seats' drew-from-empty flags; it clears them, whether or not the loss happens |
| 82 | control | `EmptyBatch` | none | `CONTROL` | a batch id taken with no row to carry it: a `Replace` batch that waited on a choice and whose every row was then dropped (614.6, 616.1); it names the id (the header's `batch_next`, a `CONTROL` field, which `next_batch` already advanced) and folds nothing else, so a replay takes the ids the live game took |
| 83 | game | `TailOwed` | b 1 owed, 0 paid | `SEAT_STATUS` | 800.4a: the departure tail owed bit (the seat header's `flags` bit 3); the first batch of a split departure sets it and its last clears it, so the owed rest is a header read ([13](13-multiplayer.md)) |
| 84 | damage | `DeathtouchSeen` | a obj | `DEATHTOUCHED` | 704.5h, 702.2b: the state-based check read the object's deathtouch mark; it clears the mark, whether or not the destroy happens, so a later check never destroys on a mark it already read; the marked damage stays |
| 85 | effect | `PendingLki` | c pending record, cause bit 0 when the source's facts word (4 u16 words, D-ARCH1) follows the image, bit 1 when the row keeps what the source is attacking, bit 3 when it keeps the source's stickers | `PENDING`, `LKI` | 603.3, 608.2h, 702.33d: captures a source LKI image (36-word staged payload) onto a live pending trigger whose `source_lki` is `NO_LKI`, or an image from when its source phased out, when that source leaves its zone or phases out before `TriggerPut` |
| 86 | effect | `ShieldAdd` | c shield record, a payload offset of the staged record, cause bit 0: no new record, record c takes the staged 36-word LKI image as its source's; bit 1: the image is followed by its facts word, 4 u16 words | `SHIELDS`, `LKI` | 608.2h, 615.1a, 615.7: a prevention effect creates a shield: takes a free row of the shield pool and writes the staged record |
| 87 | control | `MarkOpen` | a marks open after it opens | `CONTROL` | 734.1, 601.2a, 602.2a: an undo mark opens (cast, activation, combat payment); logged under Full only, so a replay holds the same open mark |
| 88 | control | `MarkClose` | a marks open before it closes | `CONTROL` | 734.1, 601.2a, 602.2a: the newest undo mark closes (the cast or activation commits, a combat payment ends); logged under Full only, so a replay closes the same mark |
| 89 | effect | `TargetLki` | a payload offset of the staged image, b the resolving object, c target index i | `CONTROL` | 608.2h, 400.7: a target of the resolving object leaves its zone during resolution: its last known information (36-word staged `lki.toml` image) goes into entry i of the innermost `Resolve` frame's LKI tail |
| 90 | control | `SaveLine` | a the savepoint's frame line after it | `CONTROL` | 734.1: a guard opens or releases a savepoint under an open undo mark, which moves the line below which frame writes are journalled; logged under Full only, so a replay journals the same bytes and holds the same line |
| 91 | zone | `LibraryRandomBottom` | seat, c payload offset of `[count: u16, slot_0..slot_{count-1}]` (`1 <= count <= MAX_SHUFFLE`) | `ORDER`, `KNOWN`, `INCARNATION`, `CONTROL` | put cards on the bottom of a library in a random order (401.4; 701.20d, 701.20e for the cleared reveal and new incarnation): rotates listed cards to the bottom, clears `known` and `status::REVEALED`, and advances `incarnation`; the listed cards leave every set register of the set tail (400.7) |
| 92 | effect | `GroupLki` | a payload offset of the staged 36-word `Lki` image, b stack triggered ability `ObjRef` (when cause bit 0 is 1), c pending record (when cause bit 0 is 0), cause bit 0 pending or stack, bit 1 when the member's facts word (4 u16 words, D-ARCH1) follows the image and bit 2 when the member is a spell or an activated ability a copy ability names, so the row also keeps its X, choices and targets (`lki_spill_kind::SPELL`), and of an ability its source, amount and paid object (`ABILITY`) | `PENDING`, `STACK`, `LKI` | 608.2h: snapshots a departing live member of a pending or stack triggered ability's event group into an `Lki` row and swaps its `targets`-pool slot to `(lki_row, 0)` |
| 93 | effect | `SourceLki` | a payload offset of the staged 36-word `Lki` image (`old` is the departing source's live `ObjRef`), b the stack ability `ObjRef`, cause bit 0 when the source's facts word (4 u16 words, D-ARCH1) follows the image, bit 1 when the image is of the object the activated ability's cost named (its choice word 0) and the row goes in `pile`, bit 2 when it is of the object the ability's source is or last was attached to (its second row: `pile`, or `cast_x` of a triggered ability, marked by `pile` bit 13), bit 3 when the row keeps what the source is attacking, bit 5 when it keeps the source's stickers | `STACK`, `LKI` | 113.7a, 608.2h, 702.26b: a stack ability whose source leaves its zone or phases out takes a reference on the source's `Lki` row (shared by equal image, D17) and stores row + 1 in `cast_flags` bits 0 to 12; activated and triggered alike |
| 94 | combat | `ReselectAttack` | a attacker, b new target (a seat index, or a planeswalker's or battle's `ObjRef`), c a permanent target's layer-2 controller + 1 (0: the store's) | `COMBAT` | 508.7a: rewrites one attacker row's `target` and its `defending` seat (508.5); `declared_target`, the header's `attacked_seats` and every history tally stay (the creature did not attack again); `defending` gains the new defender (506.2, 802.2) and an attacked planeswalker or battle gets its `ATTACKED` row |
| 95 to 95 | none | free | | | ordinary growth; the ordinal test fails a 113th kind |
| 96 | deferred | `StickerPut` | a obj, seat the sticker's owner, b the place of a name sticker's word, c the card id of its sheet (low 16 bits) and its number on the sheet | `STICKERS`, `TIMESTAMP` | reserved for Stickers (123.3, 123.3d), [15](15-everything-in.md) |
| 97 | deferred | `StickerRemove` | c sticker record | `STICKERS` | reserved for Stickers (123.5) |
| 98 | deferred | `OwnerChange` | a obj, seat | `OWNER`, `CHARS_BASE` | reserved for Ante (407.4, 800.4n) |
| 99 | deferred | `SeatSetup` | seat, c team, range, hand and life modifiers | `TEAM` | reserved for Teams, Vanguard, Range (805.2, 809.3a, 902.4, 902.5) |
| 100 | deferred | `SubgameBegin` | c Subgame frame offset, b seat mask | `NEST`, `CONTROL` | reserved for Subgames (730.2) |
| 101 | deferred | `SubgameEnd` | b winner mask | `NEST`, `CONTROL` | reserved for Subgames (730.1a, 730.5) |
| 102 | deferred | `MarkerPass` | seat from, b seat to | `MARKERS` | reserved for Grand Melee (807.4c, 807.4d) |
| 103 | deferred | `MarkerDrop` | b seat | `MARKERS` | reserved for Grand Melee (807.4e, 807.4g) |
| 104 to 119 | none | free | | | ordinary growth (D24 amended) |
| 120 to 127 | none | reserved, free | | | slack for a deferred group; claimed only by amending [15](15-everything-in.md) (D23, D24) |
| 128 | effect | `PatchAdd` | c patch record id (1-based; 0 none), a payload offset of the staged {parent u8, template u16, size}, b the same packed (`patch_row`) for what reads the batch before it is written; the fold reads the payload | `CHARS_BASE` | 707.9b; internal (D5) |
| 129 | effect | `PatchRef` | c patch record id (1-based), cause 0 hold (+1) or 1 release (-1) | `CHARS_BASE` | 608.2h, 603.10a, 800.4a; internal (D5): a batch that ceases a token or copy holds its patch across the batch's `TriggerPend` rows |
| 130 | combat | `BandJoin` | a attacker obj, b band id (1 to 15) | `COMBAT` | 508.1e, 702.22c, 702.22d: one declared attacker joins a band, set in its combatant row's `band`, which the row keeps until it goes (702.22e, 702.22f); internal (D5); owner decision 12-15: a kind of its own, not a flag on `CombatSnap` |
| 131 | effect | `SetLki` | a payload offset of the staged 36-word `Lki` image, b entry index i, c run length n (1 to 32), cause 0 capture or 1 free | `STACK`, `LKI`, `CONTROL` | 608.2h, 400.7j: the last-known images of a `MOVE_SET` batch's members are held in a targets-pool run the `Resolve` frame's set tail names (`run`); entry 0 allocates it, a full pool is a capacity stall, cause 1 and the frame's `FramePop` free it; internal (D5) |
| 132 | combat | `StopBlock` | a obj | `COMBAT` | 506.4d, 509.1h: an attacked planeswalker or battle that also blocks and is no creature now loses its block pairs and `BLOCKING` status and keeps its `ATTACKED` row; the attackers it blocked stay blocked; internal (D5) |

</details>

**`ControlChange` writes a subset of its write-set.** Row 16 lists the union, kept for the
static `WRITES` table. The fold (`crates/gx-state/src/event/emit/attach.rs`) writes
the controller, the `ctl_base` byte (inside `CONTROLLER`; `verify` maps byte 59 to it), the
slot's summoning-sickness bit (`CONTROL_SINCE`) and, for a combatant, `COMBAT`. It writes no
timestamp: CR 613.7 gives a control change none.

**`ControlChange` flags bit 1, "as the turn begins".** The turn start follows layer 2 once
the seat's "until your next turn" durations have ended (`follow::sync_as_turn_begins`), and
marks those rows: the control they return comes back as the turn begins (CR 611.2b, before
the turn's first step), so the permanent has been its controller's since the turn began and
the fold clears its summoning-sickness bit instead of setting it (CR 302.6). A row without
the bit is a mid-turn change and keeps the permanent summoning sick (302.6); the bit only
clears sickness for a change to the turn's active seat.

`fight`, `investigate`, `amass`, regeneration and other composite actions are
routines of several events, never one kind; regeneration is `Tap`, `ClearDamage`
and `RemoveFromCombat` in one batch. Ending the turn (CR 725.1a) is one batch of
`ZoneMove{cause Exile}` for spells, `PopStack` for abilities and
`TriggerPut{cause drop}` for pending triggers. `WouldDraw` is a `repl_index`
probe on `Draw`, not an event.

A new notification takes an `Act` action id and a new move takes a `ZoneMove`
cause, so a free ordinal is spent only on a new kind of state, and a reserved
one only by a landing plan. Rows 96 to 103 are **reserved-for-deferred** (so are 120 to 127, with no row yet): their
names, payloads and write-sets are fixed now so the ordinal test freezes them,
but no routine emits them until the group's landing in
[15](15-everything-in.md).

`Shuffle` swaps the whole physical slice `(card, face, owner, cmdr, origin)`
([D20](00-decisions.md)) between the library's slots as well as their order, so
a slot number reveals nothing ([01](01-store-identity-zones.md)); it therefore
writes `CHARS_BASE` and bumps each library slot's incarnation. `SetFace` with
code day and night and no object sets the game's day or night designation (CR
732); with an object it turns a daybound or nightbound permanent. Every name in
a write-set is a store facet (D12): the `CHARS_*` fields of the `chars` view are
never written by an event.

**ZoneMove causes** (u8, at most 32 so a cause set is one u32):

<details>
<summary>Full numbers: the event catalogue, 10 rows</summary>

| Cause | Meaning | CR |
|---|---|---|
| `Effect` | put, return or move by an effect | 400.6 |
| `Destroy`, `Sacrifice`, `Exile`, `Discard`, `Mill`, `Counter` | the keyword action | 701.8, 701.21, 701.13, 701.9, 701.17, 701.6 |
| `Resolve` | a spell leaves the stack as it resolves | 608.2n, 608.3 |
| `Play` | a land is played | 305.1 |
| `Cost` | moved to pay a cost | 601.2h |
| `Sba` | moved by a state-based action | 704.5 |
| `Leave` | exiled because its controller left the game | 800.4a |
| `Create` | a token, emblem or card brought into the game, from zone `NONE` | 111.1, 114.1 |
| `Cease` | ceases to exist, to zone `NONE`; `trig_index` masks it out of "leaves" | 111.7, 800.4a |
| `Meld` | two cards become one melded permanent | 701.42, 713.1 |

</details>

**Bucket keys** (D5). `trig_index` and `repl_index` bucket entries by a
**bucket key** of (kind, qualifier). For every kind but `ZoneMove` the
qualifier is empty and the key is the kind. A `ZoneMove` event's qualifier is
its **zone-move class**, read from a const table `ZQ[cause][from][to]` over
zone types (library, hand, graveyard, battlefield, stack, exile, command,
none, and the reserved zones of [01](01-store-identity-zones.md)), so dies,
enters, exile and draw listeners never share one hot bucket:

<details>
<summary>Full numbers: the event catalogue, 8 rows</summary>

| Class | From, to, cause | Typical listener |
|---|---|---|
| `Enter` | any to battlefield, `Create` included | enters the battlefield |
| `Die` | battlefield to graveyard | dies |
| `LeaveExile`, `LeaveHand`, `LeaveLibrary` | battlefield to exile, hand, library | leaves the battlefield, bounce |
| `Cease` | cause `Cease`, to none | none of "leaves"; tokens only (111.7) |
| `ToGraveyard`, `ToExile`, `ToHand`, `ToLibrary` | any other zone to that zone | discard, mill, countered, exiled from a graveyard |
| `ToStack`, `ToCommand` | to the stack or command zone | cast from an odd zone, commander moves (903.9) |
| `LeaveOther` | battlefield to the stack or command zone | leaves the battlefield, commander moves (903.9) |
| `Other` | any reserved zone | landings in [15](15-everything-in.md) |

</details>

Keys map to dense bucket ids through a const table, and only keys some entry can
name get a bucket. There are 128 bucket ids at most (`event::bucket::MAX`);
`bucket::COUNT` of them are used, computed from the catalogue. The top five (123
to 127) hold `repl_index`'s kept words ([07](07-replacement.md#incremental-behaviour)),
and the deferred kinds take theirs from ids `COUNT` to 122, the free ones ([15](15-everything-in.md)).
`repl_index` and `trig_index` count 128 buckets in [01](01-store-identity-zones.md)'s
ledger. An entry sits in every bucket its
kind and qualifier can hit (an over-approximation is allowed, never fewer); a
"leaves the battlefield" entry sits in `Die` and the four `Leave*` classes.

Each index keeps `kinds: u128`, the OR of its live entries' kinds, and `zq:
u16`, the OR of their zone-move classes. A probe is one AND on `kinds` (and on
`zq` for a `ZoneMove`), one bucket read, then the entry's qualifier row (02's
`trig_qual`, a cause mask and from and to zone masks) and flags tested with
ANDs. [07](07-replacement.md) and [08](08-triggers.md) cite these keys and
masks:

<details>
<summary>Full numbers: the event catalogue, 8 rows</summary>

| Mask | Kinds |
|---|---|
| `K_ZONE` | `ZoneMove`, `Draw`, `PushSpell`, `PushAbility`, `PopStack`, `CopyStack` (every `ZONE` writer) |
| `K_DAMAGE` | `MarkDamage`, `DamageDealt`, `LoseLife` with a source |
| `K_LIFE` | `GainLife`, `LoseLife` |
| `K_COUNTERS` | `AddCounters`, `RemoveCounters` |
| `K_COMBAT` | `DeclareAttacker`, `DeclareBlocker`, `RemoveFromCombat`, `CombatSnap`, `ReselectAttack` |
| `K_TURN` | `TurnBegin`, `StepBegin`, `StepEnd` |
| `K_CAST` | `CastCommitted`, `PushAbility` |
| `K_FACE` | `TurnFaceUp`, `TurnFaceDown`, `SetFace` |

</details>

**Store facets** that write-sets name (at most 64, D12): `ZONE`, `INCARNATION`,
`ORDER`, `LKI`, `TIMESTAMP`, `CONTROLLER`, `CONTROL_SINCE`, `KNOWN`, `TAPPED`,
`PHASING`, `FACE_DOWN`, `CHARS_BASE`, `COUNTERS`, `SEAT_COUNTERS`, `DAMAGE`,
`DEATHTOUCHED`, `ATTACH`, `DESIGNATION`, `PILE`, `LIFE`, `LIFE_TALLY`,
`DRAW_TALLY`, `CAST_TALLY`, `ACT_LOG`, `TALLY`, `HISTORY`, `POOL`, `STACK`,
`CONTROL`, `TURN`, `TURN_PLAN`, `COMBAT`, `CE`, `SHIELDS`, `DELAYED`, `PENDING`,
`LINK`, `RNG`, `SEAT_STATUS`, `CMDR_DAMAGE`, `GAME`: 41. Five more are reserved
for the deferred groups of [15](15-everything-in.md), making 46: `OWNER` (each
slot's owner; 02's signature already reads it, and the reserved `OwnerChange`
writes it), `STICKERS` (the sticker pool and the status bit that says an object has a row in it; every move writes it, 123.5), `TEAM` (the seat reserve's team,
range and modifier bytes and the header's options), `MARKERS` (the header's turn
markers and removal mask) and `NEST` (the header's nest depth and the `Subgame`
frame's result).

**Appended facets** (bit 46 on, append-only): `SEAT_MARKS` (seat flags only the
state-based pass reads: the drew-from-empty flag and the commander pending-return
bits, so clearing them stales `sba_cand` alone; owner decision 12-06, #470).

A `Create` also writes the owner of a free slot, so `verify` counts any write to
a slot in no zone, before or after the fold, as `ZONE`. The header's
`batch_next` belongs to `CONTROL`; a slot's `origin` and `cmdr` belong to
`CHARS_BASE`.

**Zone numbers** (zone is a u8). Library, hand and graveyard per seat take
0 to 3N - 1, seat-major (seat `s`: 3s, 3s+1, 3s+2), then battlefield, stack,
exile and command take 3N to 3N+3; `NONE` is `0xFF` ([01](01-store-identity-zones.md)).
Reserved for [15](15-everything-in.md): ante 64, subgame held 65, extra
stacks 66 to 68, then 16-number blocks of one zone per seat from 80 (Attraction
deck 80 to 95, junkyard 96 to 111, scheme deck 112 to 127, planar deck 128 to
143, Contraption deck 144 to 159, scrapheap 160 to 175). `ZQ` maps every
reserved zone to the class `Other`.

### Event batches

<a id="event-batches"></a>**The batch contract** (D4). Every event batch,
a single event included, runs four phases in this order. [07](07-replacement.md)
owns phase 1, [08](08-triggers.md) phases 2 and 4, and [09](09-sba.md) and
[10](10-combat.md) open the largest batches; all of them cite this section.

![Four phases of an event batch: replace, look-back probe, emit, after-write probe.](img/03-batch-phases.svg)

1. **Replace.** `act` probes `repl_index` for every proposed member and
   resolves replacements over the whole batch before anything is written;
   "instead" children join the batch with its id (614.1, 616.1). While no
   choice is needed the staged rows sit in `Scratch`. At a choice the staged
   batch, finished and unfinished rows alike, is copied inline into a
   variable-size `Replace` frame, 16 bytes per event, and `step()` returns:
   nothing in `Scratch` survives a decision (D2, D7). The op restarts at its pc
   and resumes from the frame.
2. **Look-back.** Before any member is emitted, `trig_index` and `chars` are
   pulled current, which is the pre-batch state since phase 1 wrote nothing.
   Look-back entries (leaves-the-battlefield, 603.10a) are matched for every
   member, and the pre-batch `chars` of every departing member is copied for
   its LKI record. Both go to `Scratch`, which is safe: phases 2 to 4 pose no
   decision.
3. **Emit.** Every final member is emitted in order; a `ZoneMove` fold takes
   its LKI copy from phase 2, so a member's LKI never sees an earlier member's
   effect. Then `TriggerPend` is emitted for each phase-2 match.
4. **After-write.** `trig_index` and `chars` are pulled again and the other
   entries (enters, becomes tapped, damage dealt) are matched against the new
   state; each match is a `TriggerPend`.

A batch opens when `act` takes an op's proposal. Procedures that do several
things at once propose one batch for all of them: the `Sba` pass (CR 704.3), the
`CombatDamage` deal stage (510.2), the untap step (502.3), the `Leave` procedure
(800.4a) and an op over a set ("destroy all creatures"). Batches do not nest; an
event a phase-4 trigger later causes is a new batch.

Damage is proposed as `DamageDealt` rows, one per source and recipient, and
simultaneous damage (combat, "each creature") is one batch of them: phase 1
prevents or replaces each row on its own, and stages each final row's results
(`LoseLife`, `MarkDamage`, counters, lifelink's `GainLife`) right after it in
the same batch ([07 "Damage"](07-replacement.md#algorithms)), so fully prevented
damage leaves no `DamageDealt` row and partly prevented damage reports the
reduced amount. `DEAL_DAMAGE` is one batch, and works inside an open one. A
pending trigger records the batch id; an entry flagged "one or more" fires once
per batch (603.2c), and 120.9 and 120.10 read damage totals by batch.

The id is the store header's `batch_next`, a u16 that wraps; only ids inside
one transition's pending area are compared, so a wrap is harmless.

<a id="no-listener"></a>**No listener.** A batch that no replacement or trigger entry can hear skips phases 2 and 4: `repl_index` holds none of its kinds (phase 1's existing test), `trig_index` is fresh and its kind mask holds none of them, and no row writes a facet in `trig_index`'s closure (`ce`, `chars`, the index), so the index is still fresh after phase 3 and matches nothing. A batch whose only writes to the closure are the status facets named below also skips both, when the closure is fresh by the mask, `ce` has no status-scoped static and the program has no ascend (`gx-core::act::listen`, #6604). Phase 4 is also skipped, with no pull, when phase 2's pull left the index fresh by the mask (no live dynamic static condition), only the rows were written since (no LKI snapshot, no phase-2 match, no ascend grant), no row writes a facet of the index's closure outside the status-only ones (`TAPPED`, `COMBAT`, `CONTROL_SINCE`, `STACK`), `ce` has no status-scoped static, and the index's kind mask holds none of the rows' kinds: a refresh then patches the written `chars` slots' status alone, owes the index no slot and is quiet, so the match is the same (CR 603.2, 603.10); the skipped refresh is paid by the next view reader that pulls (owner decision 12-05). Observers are still called for every row. With no mark open a one-row batch emits its row and then takes the id, which journals nothing and cannot fail, so it needs no guard; otherwise phase 3 runs under the guard as before, and rows, ids, journal and log bytes are unchanged.

### Algorithms

```text
fn emit<J: Journal>(g: &mut Game<J>, ev: Event):
  let w = WRITES[ev.kind]                      // const table, one load
  g.journal.before(&ev, &g.store)              // only while a mark is open: save prior bytes
  fold(&mut g.store, &ev)                       // match on kind; writes only facets in w
  for f in w.iter(): g.derived.gen[f] += 1      // popcount(w) increments, 1 to 20
  if ev.has_obj(): g.derived.dirty[ev.a.slot] |= w
  g.journal.record(&ev)                        // Full: append 16 bytes, fold into chain hash
```

Cost: one table load, one fold, one generation bump per written facet, one
dirty write and one branch for the mark. About 30 to 60 instructions before
the fold.

<a id="library-folds"></a>**`LibraryOrder` and `LookAt`** (CR 701.22a, 701.25a, 701.23a). A `LibraryOrder` row names a seat and, at its `c`, a staged payload: one header word (the number of cards in its low byte, bit 8 set when they go to the bottom) and that many slot ids of the seat's library, none twice. The fold moves the listed cards to the top (the first listed on top) or the bottom (the last listed last) and keeps every other card's order; it makes no object, changes no incarnation, writes no `KNOWN`, and is neither a `Shuffle` nor a `ZoneMove`, so no "shuffle" or zone-change trigger hears it. It is journalled as one `ORDER` record per listed card, which rollback inverts in reverse, byte for byte; the staged log keeps the header and the ids. A `LookAt` row adds the seats of its mask `b` to the `KNOWN` mask of the live object `a` (looking at a zone is not built); a `Conceal` row takes the seats of its mask out of it (CR 406.3: a card another player exiled face down is not its owner's to look at); a scry or surveil that puts two or more cards back takes them from every seat but the one that orders them and its controller, CR 401.2, while a single card stays known to who knew it; the seat view shows a known card to those seats only, and a zone move resets the mask for the card's new zone.

<a id="control-only-emit"></a>**Control-only emit.** The six control bookkeeping kinds (`FrameSet`, `SetDecision`, `ChoiceMade`, `PriorityTo`, `FramePush`, `FramePop`, D7) take `emit_control`: their own fold, then the same bumps of `WRITES[kind]`, the same seat dirty bits and the same `Full` row. It skips the fold dispatch, the set-tail sweep test and the slot, controlled and library bookkeeping, which these kinds never touch. The five frame and decision folds and the helpers they call (`save_frames`, `mark_used`, `frames_full`) are `#[inline(always)]` and nothing else sees the `Regions` view, so the compiler builds only the slices a fold reads instead of the whole view of about forty, which cuts the instructions of every decision. It lives in the child module `control/emit_fast.rs`. Its bytes equal `emit`'s for every outcome, held by a test; any change to `emit`'s bookkeeping is made in both. Under `verify`, `emit` also snapshots every facet outside `w` and
fails if the fold touched one.

![A random result comes from Rng, a recorded Tape or a Search picker; a tape mismatch is a Divergence.](img/03-chance-source.svg)

A coin, a die or a random pick is one `Chance` with its bound, value and
purpose; a die's natural result is value + 1 (CR 706.2). `Search` takes each
result from a **picker** that `gx-search` supplies. A **tape** is a stream of
u32 words read in order: a `Chance` is three words (a header naming the kind and
purpose, the bound, the value) and a `Shuffle` is two words (a header, the
library length) then one word per position. A shuffle is one `Shuffle` whose
staged order is the random result: `Rng` draws it internally, `Tape` reads the
order, and `Full` records the order, not the draws, so a replay from another
engine's order works.

### Undo marks

![Undo mark lifecycle in a cast: open, journal before each event, then commit at 601.2i or roll back.](img/03-mark-lifecycle.svg)

The `Cast` and `Activate` frames open a mark at 601.2a (602.2a) and close it
at `CastCommitted`; CR 734.1 rolls back to it. The mark records the
control header below the marking frame (`top`, `used`, `depth`, flags) and the
decision record. Rollback walks the records backwards, restores each prior
byte range, then restores the whole control header and decision record from
the mark, which drops the marking frame and every frame above it and returns
their bytes, so a rolled-back cast leaks no control-stack bytes. It then sets
dirty bits for the restored facets and bumps their generations again.

Every `gx-core` rollback goes through `rollback::to_mark`
(`crates/gx-core/src/rollback.rs`), whose `#[cold]` frame holds room for
`KEPT_EVENTS` (16) kept events; a mark that holds more is a counted `KeepOut`
stall, never a silent drop.

Frame events (`FramePush`, `FramePop`, `FrameSet`) are recorded in the `Full`
journal (D17); an open mark saves prior bytes for them only below its `used`.

A mark's open and close are canonical state (`docs/hld/12-state-blob.md`
"Replication"), so under `Full` they are logged too: `MarkOpen` when the mark
opens and `MarkClose` when it closes, one bare row each, with no batch id. A
replay opens the same mark with the `Full` journal mark the live log handed it
and closes it at the same row, so a decision posed mid-cast replays from its
own log. The rows are written only when the journal records events, so
`NoJournal` and `Undo` (search) pay nothing for them.

#### Undo record walk and dirty marking (P10)

- Rollback is linear in the records: one forward walk validates every record (so a
  malformed one fails before any byte moves) and keeps the first 128 record
  offsets on the stack, which is the whole range in every search step; a longer
  range takes up to 128 checkpoints, then walks each segment forward once and
  restores it backward.
  The same walk counts the live keep events and kept order words (it decodes a
  header only for a keep record), so the pass that copies keeps out runs only
  for a rollback that has some; most search rollbacks have none.
- A buffer holds at most 128 x 128 records (a const check). The record keeps its
  8-byte header and needs no trailing length: a footer would add 8 bytes to every
  record whose prior bytes fill their last word (an 8-byte order record among
  them), past the worst case 01 sizes the buffer from.
- A restored slot range sets dirty each restored byte's facet from the slot byte
  table, except the status word, whose bits own different facets: there only the
  facets of the bits the restore flipped, so a rolled-back tap sets `TAPPED` dirty
  and not `CHARS_BASE`. The other regions keep their byte tables.
- A record that covers one field of a slot or a seat is written to that field in
  place (#6599). Any other range goes through the region's typed record image. The
  store is typed fields and never a byte slice (no `unsafe`).
- Frame bytes above `used` are always zero (a pop zeroes its frame). While a mark is open, a frame write saves (region `control`, 6) the prior bytes of the part of its range below the newest open mark's `used`, and rollback zeroes the frame bytes from the mark's `used` up. Under a `Cast` mark no frame below the marking frame is written, so nothing is saved ([04](04-control-stack.md)); under a caller's `Undo` mark the pass counter and popped frames below it are, so a whole transition rolls back in place (D6, D17). The turn plan is saved whole before each write under a mark.
- Under `Full`, opening a mark also pushes a `Full` journal mark (the ring tail
  and the rolling chain hash) into the mark buffer as a region `full` record, so
  `gx-log` needs no mark stack; rollback truncates the ring to that tail and
  restores the hash, so no event of the attempt remains in any journal
  ([05](05-cast-resolve.md)). Closing a mark pops both. An overflow stops the
  transition with `CapacityExceeded{undo}`, counted and shown to the gate; there
  is no fork fallback and no compensating event.

#### Keep records (CR 734.1)

An `UndoRec` with region `keep` holds, in place
of prior bytes, the final 16-byte events of a mana ability that rollback may
not reverse: one that moved a card to or out of a library (not to the stack),
shuffled a library or revealed library cards, plus the earlier mana abilities
of the cast when a kept one paid a mana cost ([05](05-cast-resolve.md)).
The `SeatLeaves` of a player who left in the middle of another
player's cast is kept the same way, under that cast's own mark
(`push_keep_of`; [13](13-multiplayer.md) "Leave").

A hand reveal is reversible and is undone. Rollback skips `keep` records while
it restores bytes, then re-emits them in order through `emit` and the
after-write probe, without a second replacement probe. The mark itself never
moves.

A kept random result stays as it was: a kept `Shuffle`'s order (staged in `payload` at keep time, whatever its source) is copied into the mark buffer as region `keep data` (13) records beside its keep record, and rollback re-emits every kept `Chance` and `Shuffle` as a `Tape` row with its recorded result. The generator is never redrawn: it stays as the mark restored it, so an un-kept `Chance` rolled back draws the same value again.

#### Savepoints (D6)

An event batch is all or nothing (D4, "Event batches"), so `act` and `emit_batch` guard phases 3 and 4.

With no mark open the guard is a mark of its own, since records are kept only under a mark. With a mark open it is a **savepoint**: a buffer position to undo back to that takes no mark level, so a batch never uses one of the four (a search `Undo` mark, a `Cast` mark, a `Replace` answer's mark and a mana ability's `Activate` mark fit together).

A savepoint holds, on the caller's stack, the buffer head, the control header and decision record (as a mark would), the `Full` journal mark under `Full`, and the enclosing savepoint's frame line. While it is open the cursor's `save_used` (bytes 5 and 6) holds its control-stack `used`, and a frame write saves the prior bytes below the higher of the newest mark's `used` and `save_used`, exactly what a mark opened there would save.

Releasing it keeps its records for the newest mark and puts the enclosing frame line back. Undoing back to it restores its records newest first, truncates the buffer to its head, zeroes frame bytes above its `used`, restores the control header and decision record and, under `Full`, the log; keep records pushed since it are dropped, since the batch they came with is undone whole.

A trial (`control::real`, [05](05-cast-resolve.md#real-steps-inside-a-listing)) takes one while a decision is pending and undoes back to it inside the same listing. It then puts the `CONTROL` generation back, since the undo raises it and the pending decision is tagged with it.

A savepoint lives within one batch or one trial and never across a decision, so `save_used` is zero at every decision and the blob and hash see the same bytes.

Under `Full`, while a mark is open, each change of `save_used` is logged as a
`SaveLine` row carrying the line after it (`a`): the line a guard's savepoint
set when it opened, and the enclosing line it puts back when it is released.
A replay holds the same line and so journals the same frame bytes as the live
game, which is what makes the records of a batch under a savepoint match
record for record.

#### Bare savepoints

With no mark open the guard is a **bare** savepoint, not a mark of its own. While it is open the cursor's last byte (7, `bare`) is 1, so `emit` journals as under a mark, and `save_used` is its frame line. Releasing it drops its records with one truncate and clears the byte: no mark level was taken, so nothing nests under it.

Undoing back to any savepoint restores every record since it newest first, including those of a mark opened since it, and closes those marks. `apply`'s answer guard ([04](04-control-stack.md)) uses this: a resume that opens a mark of its own (a cast or an activation begins) leaves that mark above the guard's records, so the guard is undone and the answer runs again unguarded. That keeps the mark buffer byte-equal to an unguarded answer. Under an open mark, `bare` is an ordinary savepoint. `bare` is zero at every decision.

| Mode | Keeps beyond the open mark | Cost with no mark open |
|---|---|---|
| `NoJournal` | nothing | one branch per event |
| `Undo` | marks the caller opens too (search undoes a transition in place) | one branch per event |
| `Full` | every event in the `Full` ring | 16 bytes and a hash step per event |

### Read-sets and write-sets

<details>
<summary>Full numbers: read-sets and write-sets, 6 rows</summary>

| Element | Reads (facets) | Writes (facets) |
|---|---|---|
| `emit` | none beyond the event's targets | `WRITES[kind]` in the store; dirty and generations in `derived` |
| `Journal::before` | the bytes of `WRITES[kind]` for the event's targets; skipped for frame events | the store's mark buffer region |
| rollback | the mark buffer and the mark's control header and decision record; under `Full`, the `Full` journal mark | every field recorded since the mark, `CONTROL` (header and decision record); the ring tail and chain hash in `gx-log`, from the mark buffer's `full` record; dirty and generations in `derived` |
| `Full::record` | the event | the log ring (outside the store) |
| `rng` under `Rng` | `RNG` | `RNG` (through `Chance`, `Shuffle`) |
| `act` observe ([08](08-triggers.md)) | `trig_index`, `chars` of the subject, LKI | `PENDING` (through `TriggerPend`) |

</details>

### Incremental behaviour

![Derived entry states Clean, Dirty, Refreshed and RolledBack.](img/03-dirty-states.svg)

A facet's dirty bits may feed several views; a refresh consumes a bit only when
every other built view that reads the facet and has no owed set (`ce`, `chars`)
is fresh, and records the slot in the owed set of each one that has
([06](06-layers.md#incremental-behaviour); "The owed sets" below).

<a id="pull-schedule"></a>View contents are exact at every reader that pulls; the counters in
`derived` (view generations, the seen words, `ChEntry.gen`, `CHARS_OUT`) may
depend on when pulls happen, not only on the state: a refresh skipped where no
reader needs it (phase 4 under "No listener") is paid at the next pull, where
two changes to one slot may count once (owner decision 12-05).

#### The fresh mask

One u32 in `derived` (view-generation word 15, so no
byte is added) holds a bit per view: set when that view and the views it
depends on were fresh at its last pull and no facet it reads has been bumped
since.

Every generation bump clears bits: `emit` clears the row
`STALES[kind]`, a constant table built from `WRITES` and each view's input
facets (`VIEW_READS`, which gx-view asserts equal to its specs at compile
time); a bump outside `emit` (rollback, a test's direct write) that meets any
view's inputs clears the whole mask. A pull whose closure's bits are all set
is one load and a test; otherwise it runs the stamp compare below, refreshes,
sets the closure's bits and clears the bits of every view that depends on a
view whose output moved. `ce` and `chars` report a move through their output
generations; any other refresh counts as a move.

A program whose `ce` build recorded a dynamic static condition (CR 611.3a)
never takes the fast path: such a condition reads a facet no stamp carries (a
seat's `LIFE`), so a life change clears no bit it would see. The build records
that in the fresh-mask word's spare bit 16 (gx-state `DYN`, gx-view
`ce::rebuild`), which the pull reads with the mask word it already loads
(`derive::DYN`), and `set_fresh` keeps it. When that pull finds nothing such a
condition reads dirty, it notes the sum of those facets' generations in the
word of a view that is not built; while the sum is the same, the next pull is
answered from that without the test (`dynamic::answered`).

A zeroed `derived` (a new epoch, a blob import) has no bit
set, so every view is re-checked; a fork copies the mask with the rest. The
mask is a cache of "nothing to do" and never a generation: stamps and the
decision tag do not read it. No view reads `CONTROL`, so frame and decision
writes keep every view fresh.

#### The dirty summary

Beside the masks, `derived` keeps one bit per slot
(S/8 bytes, the first half of the 01 ledger's "slot summaries" row), set by
the same marking function that ORs a slot's mask
(`DerivedRegions::set_dirty_slot`, used by `emit`, rollback and the scenario
engine alike). A marking drops the facets views read only on seats
(`SEAT_ONLY_READS`, such as a draw's `SEAT_STATUS` on every library card) from
the slot's mask, and sets the summary bit only when a facet some view reads
(`ANY_READ`) is left: one test per marking, so a draw does not put the whole
library in the summary.

A view takes its bits through `take_slot` or `take_slots`, which clear a slot's
summary bit once its mask holds no facet any view reads (`ANY_READ`), so a
marking of facets no view reads (`ORDER`) leaves the summary at the next take.

So the summary is always a superset of the slots with a readable dirty bit, and
a refresh finds its changed slots by walking S/64 summary words by trailing
zeros instead of reading S masks: a one-slot change reads one word. A direct
write that zeroes masks (a test) leaves extra summary bits, which cost a test
and change no result; nothing may set a mask bit except through the marking
function. A zeroed `derived` has both zero.

**The owed sets.** Three more S-bit sets follow the summary and the `chars`
moves (the rest of 01's "slot summaries" row), one each for `trig_index`,
`repl_index` and `sba_cand`: the views a game may leave unpulled for many
refreshes of `chars`, and whose refresh tests a changed slot, not S. A take
(`take_slot`, `take_slots`) that clears a bit one of them reads records the
slot in that view's set, unless the view is fresh (its fresh bit is set, so it
wrote down every bit it reads at its last refresh). The view's refresh walks
the summary and its owed set, and empties the set once it is built. So
`derive::takeable` ignores these views: `chars` takes every bit it reads at
once, and its refresh seeds R from the slots that changed since its own last
refresh, never from bits other stale views have not taken yet. `chars` also
records a slot whose `LOST_ALL` flag it flipped (the indexes read that one
bit of its entries) in the sets of both indexes, and every slot in both after
a refresh from zero.

**The record-write count and the seen words.** View-generation word 10 counts
writes to the `ce` records and locked sets: `emit` adds one for each `CeAdd`
and `CeEnd` it folds, and rollback one for each record, free-mask, locked-set
or locked-free word it restores; like every generation it only goes up (D11).
Words 11 to 13 are the **seen words** of the quiet refreshes of `ce`,
`trig_index` and `repl_index` ([06](06-layers.md#incremental-behaviour),
[07](07-replacement.md#incremental-behaviour),
[08](08-triggers.md#incremental-behaviour)): what the view's store-wide inputs
summed to at its last build. A stale view whose seen word equals that sum now,
and none of whose sources is in the dirty summary (or, for the indexes, its
owed set) with a dirty input, keeps its bytes. The dirty bits a stale view reads stay set until it refreshes,
because no other view may take them while it is stale, so the summary holds
every slot that changed since its last build. Word 14 holds `derived`'s
[slot high-water mark](01-store-identity-zones.md#slot-high-water-mark)
(`SLOT_HIGH`, `crates/gx-state/src/event/emit/derived.rs`) and word 15 the
fresh mask: no view-generation word is free. No store byte
is added; a zeroed `derived` restarts the count and seen words at 0 with the
view generations, so every view rebuilds.

Generations only go up within a game (D11), even on rollback: a view entry
that cached generation 41 must see 42 after a rollback, not 41 again. Each
view entry keeps the generations it was built from; a refresh compares them
against `derived.gen`. The `CONTROL` generation is a posed decision's tag, so a rollback that finds the control header and decision record as the mark saved them (a listing's trial of a cast on the stack writes no frame) does not bump it; no view reads it. A blob import starts a new game epoch with every
generation at zero, which is not a decrease.

### Chain hash

The chain hash is `gxchain64` version 1, a multiply-rotate fold over each
16-byte row in log order. It detects divergence and is not a security
measure. Every exporter computes it bit for bit; `gx-log` pins it.

```text
SEED = 0x6A09E667F3BCC908      hash of the empty log
M1   = 0x9E3779B97F4A7C15
M2   = 0xD6E8FEB86659FD93

step(h, row):                  row = the event's 16 bytes, Event::to_bytes order
    w0 = row[0..8]  as a little-endian u64
    w1 = row[8..16] as a little-endian u64
    h  = rotl(h ^ (w0 * M1), 29) * M2
    h  = rotl(h ^ (w1 * M1), 29) * M2
    h  = h ^ (h >> 32)
chain(rows) = fold step over rows, in log order, from SEED
```

Arithmetic is u64 modulo 2^64, `rotl` rotates left and `>>` is a logical
shift. Each step is a bijection of the running hash for a fixed row, and of
one row word for the other fixed. So two logs of equal length that differ in
one 8-byte word of one row always hash differently.

**A row changed in both 8-byte words can collide**: 128 bits map onto 64, so
such a change is detected with high probability, not with certainty.

<details>
<summary>Full numbers: chain hash, 7 rows</summary>

| Log | Chain hash |
|---|---|
| no rows | `0x6a09e667f3bcc908` |
| one row of 16 zero bytes | `0xe3855d0319835b6a` |
| one row `00 01 02 .. 0f` | `0x2f5b2cee248e9380` |
| one row of 16 `ff` bytes | `0xc9b48c739f842fbd` |
| the three rows above, in that order | `0xf7ebeee123233546` |
| 1,000 rows, byte `j` of row `i` = `((16 i + j) * 37 + 11) mod 256` | `0x1bea16c7e22eec17` |
| `step(0, 00 01 02 .. 0f)` | `0x1bd51036c3bb02d3` |

</details>

### Cost and allocation

| Path | Work per event | Allocation |
|---|---|---|
| `NoJournal`, no mark open | emit core only | none |
| any mode, mark open | plus 8 B header and 2 to 64 prior bytes copied | none: fixed store region |
| `Full` | plus 16 bytes appended and a 64-bit hash step | none per event: `gx-log`'s ring of 32,768 rows is allocated once with the log in `alloc_scope!(log.ring)` ([14](14-speed-alloc.md#full-journal-ring)) |
| rollback of a cast | the records since the mark, typically 5 to 40 events, and one store to `top` | none |

### Invariants and verify

- Every fold writes only `WRITES[kind]` (verify: shadow compare of untouched facets).
- For every kind, `ZONE` in `WRITES[kind]` implies `INCARNATION` in it (CR 400.7; a const test over the table). Two kinds write `INCARNATION` and no `ZONE`: `Shuffle` (with `CHARS_BASE`) and `LibraryRandomBottom` (without), so a view that keeps an object reference must read `INCARNATION` itself.
- At most 112 ordinary kinds (every kind outside 96 to 103 and 120 to 127 counts); the ordinal test fails a renumbering, a 113th kind, or a kind at 96 to 103 or 120 to 127 that no landing plan in [15](15-everything-in.md) names.
- Rollback to a mark gives a store byte-identical to the one at the mark (verify compares with a fork taken at the mark); `derived` differs only by higher generations.
- Every event of one batch carries the same batch id; the batch's look-back probes all run before its first fold, and its after-write probes after its last.
- `Scratch` holds no staged row, match or LKI copy when `step()` returns a decision; a staged batch at a decision is in a `Replace` frame.
- Replaying a `Full` journal from its starting blob gives the same event rows and chain hash.
- Replay never guesses a batch id (#486). Every row that opens a batch carries the id `next_batch` handed out for it: `act`'s and `emit_batch`'s rows, a `DropTurn`, a reflexive or state trigger's `TriggerPend`, and each kept row a rollback re-emits (a batch of one with a fresh id, since the rollback gave the old one back). A batch that took its id and ends with no row (a `Replace` batch that waited on a choice and whose every row was then dropped) names it in an `EmptyBatch` row. Frame rows (`FramePush`, `FramePop`, `FrameSet`, `SetDecision`, `ChoiceMade`) carry 0 and open none. Replay takes an id through `next_batch` only when a non-frame row names the header's `batch_next`, whatever its value (0x8001 included), so an id the live game took that no row names leaves replay behind and `verify` refuses the store. A cost with no pip takes no id. While a `Replace` batch waits on its choice, the id it took is not named yet, so a replay at that decision is one id behind (as before #486); its first row, or its `EmptyBatch`, names it.
- A `Record` (`gx_log::replay`) records each row on one path: `Record::record` is its `FullLog::append`, and a `Chance` row's result reaches the tape from the row; `Record::record_with` stages what `StagedLog::stage` stages (a shuffle's order to the tape, any other payload to the body words); a `LibraryOrder`'s words are read at its `c`, the others' at `a`, and replay hands them back at `c` and never reads the tape for it). A buffer too small for a push marks the record lost (`Record::is_lost`), and replay refuses it. `replay_into` and `verify_into` fold into caller-owned buffers; `replay_with` and `verify` wrap them. An action is pushed at its commit, after `apply` returns, so a rollback to a mark taken after it keeps it and one taken before its rows drops it (#487). Replay refuses a `Chance` or `Shuffle` row whose source nibble is no `SourceFlag` before it rewrites the nibble (#488). The staged words are framed (#439): the stream opens with a version word (`STAGED_VERSION`), and each row's entry is a two-word header (the row's kind in bits 0 to 7, its word count in bits 8 to 31) and its words; one rule, `gx_state::event::emit::staged_len`, gives the count to both the writer (`staged::stage`) and the replay, which refuses another version (`StagedVersion`), a header naming another kind (`StagedKind`) and a count the rule does not give (`StagedLength`). The record keeps one rollback stamp per entry (its tail and its first word), not per word, and a restore cuts whole entries after one binary search (#476 item 2). `Record::checkpoint` moves a record's start to its replayed store (#439): the rows, actions, tape and staged entries before it are dropped, and the ring resumes at the same tail and chain hash (`FullRing::resume`), so the record replays from the checkpoint to the same store and hash as the whole log, and a game longer than the ring replays in checkpointed parts; a `Full` mark taken before the checkpoint is refused afterward, as one the ring has wrapped past is.
- The store is never pinned by a number: `gx-bench`'s `stream_hash` test checks that two runs of one stream end at one store hash, that a rollback of each chunk of a seeded walk restores the store byte for byte, so a store write outside `emit` is caught, and that a probe undone under its mark leaves the whole store (every field, including the padding rows the blob omits) equal to the start. Its pins are in `tests/stream_hash.pins`, derived: the pins workflow's `stream` job regenerates them with `GX_STREAM_PIN=1` (the cause line of its pull request names the drives that moved), and no feature pull request edits them. `walk4` and `walk8` pin `(rows, row_hash)`, `search4` and `search8` pin `(200, decision_hash)`, and `wipe4` and `wipe8` pack `log.n ^ (asked << 32)` in the row column beside `row_hash`.
- `tests/replay.rs` replays the seeded walk, and a wipe's placed triggers, from their own log at four and eight seats: a `FullLog` whose `staged()` returns its `StagedLog` side (`gx_state::journal::StagedLog: FullLog`, so `FullLog` stays dyn-compatible, #488) takes each row's staged payload through `StagedLog::stage` just before `append` (a frame body, a `CeAdd` record and its locked set, a trigger or delayed record and its LKI images, a `LibraryOrder`'s header word and slot ids, a shuffle order, an `Rng` one redrawn from the generator the fold started from), so `gx_log::replay::Record`, fed by the game alone, rebuilds from its starting blob a store byte-equal to the live one, with the same rows and chain hash. `verify` compares the final store excluding `header.rng`. A store write that undo reverses but no row explains fails it. A log whose `staged()` is `None` (the default) costs nothing: the seam is behind a constant and a default that inlines to `None`.
- Every folded kind that is not deferred has a replay test. `gx-bench`'s `replay_game` replays a real four-seat game from its record at every decision and pins, in `NEVER_LOGGED`, the kinds that game never logs; `replay_kinds` replays each of those from a minimal batch emitted under `Full` into a `Record`, and a second record of the same start with one operand of the row changed must fail `verify` with `ReplayError::Store`. An exactness test walks every folded, non-deferred kind and fails on one with no test, in either file's lists or in another test named in `COVERED_ELSEWHERE`. A decision posed mid-cast holds an open undo mark, which replay does not yet reproduce: `replay_game` checks only decisions with no mark open, and an ignored pin test names the gap (#437).
- No `HashMap`, no float, no wall clock, no address-dependent order anywhere in `gx-state`, `gx-core` or `gx-view`; padding bytes of the store are zero, so two equal games have equal bytes.
- Iteration that can reach an event is in slot order, seat order from the active player (CR 101.4), or timestamp order.

### Failure modes

<details>
<summary>Full numbers: failure modes, 7 rows</summary>

| Case | CR | Handling |
|---|---|---|
| Replacement turns one event into several | 614.1 | `act` emits each in one batch; the journal sees them in order |
| An event targets a stale ObjRef | 400.7 | `act` drops it before `emit`; the op reports "did nothing" for 609.3 |
| Mark buffer full in a long cast | 734.1 | capacity stall `CapacityExceeded{undo}`, counted; the size is measured at G0 |
| Tape runs out, or kind, bound or purpose differs on replay | none | replay stops with `Divergence{event index, expected, got}` |
| New kind inserted mid-enum, a 113th kind, or an unplanned reserved ordinal | none | ordinal test fails the build |
| A staged batch too large for the control stack at a replacement choice | 616.1 | capacity stall, counted; [04](04-control-stack.md) sizes the stack |
| Mandatory loop | 104.4b, 733.4 | detected by `control::game`; see [04](04-control-stack.md) |

</details>

## Worked example: one door, one cast

This traces a cast through the door in plain words; the spec is above. `emit` is the only function
that takes `&mut` to a store facet (D4); `act` does the probing around it, and `emit` itself never
probes, derives or suspends.

<figure class="strip"><ol>
<li><b>op</b><span>proposes events</span></li>
<li><b>act</b><span>probes repl_index for replacements</span></li>
<li class="hi"><b>emit, per event</b><span>journal, fold, set dirty, bump generations</span></li>
<li><b>act</b><span>observes trig_index for triggers</span></li>
</ol><figcaption>Only emit writes the store; act does the probing and the observing around it.</figcaption></figure>

Events that happen at once share an event-batch id (D5), and a batch runs four phases: replace the
whole batch (a choice copies it into a `Replace` frame, since nothing in `Scratch` survives a
decision), probe the look-back triggers on the state before, emit every member, probe the
after-write triggers on the state after ([Event batches](#event-batches)).

<figure class="strip"><ol>
<li><b>Cast opens a mark</b><span>CR 601.2a</span></li>
<li class="hi"><b>Each emit saves prior bytes</b><span>into the store's mark buffer; full is a capacity stall</span></li>
<li><b>Legal at 601.2i?</b><span>yes: CastCommitted closes the mark; no: roll back</span></li>
</ol><figcaption>A cast can be undone until it is legal: its mark keeps every byte the cast overwrote.</figcaption></figure>

The cast costs the bytes it wrote, typically 5 to 40 events. The mark buffer is a store region, so a
fork mid-cast carries the open mark. Rollback may not undo what CR 733.1 says stays: `keep` records
are re-emitted in order after the restore, and random results replay as `Tape` rows. Overflow is
`CapacityExceeded{undo}`, counted, with no fork fallback.

The journal mode is a type parameter `J: Journal`, so search and benches pay only for the open mark
and the same code serves undo and replay:

| Journal mode | Keeps beyond the open mark | Cost with no mark open |
|---|---|---|
| `NoJournal` | nothing | one branch per event |
| `Undo` | marks the caller opens (search undoes a transition in place) | one branch per event |
| `Full` | every event in the `Full` ring | 16 bytes and a hash step per event |

The `Full` ring ([`log.rs`](https://github.com/mtg-by-numbers/gaussian/blob/0d7724f32/crates/gx-log/src/log.rs),
`RING_ROWS`) is 32,768 rows, 512 KiB, allocated once when the log is built (measured at `0d7724f32`),
so appending, marking and rollback allocate nothing. N is at least the 2,792 events one open mark can
hold plus four busy four-seat rounds, and the chain hash keeps folding across wraps. Against gorge, which hashes with SHA-256 per event, replays
random results from the seed and undoes with a compensating event, gaussian folds about 12 integer
operations per row, records `Chance` and `Shuffle` results (`Tape` replays them) and undoes with the mark.

## Worked example: what happened this turn

Many cards ask a question about the turn so far: "if you gained life this turn", "the first time you
draw each turn", "if this creature dealt damage this turn". There is no single history table. The
placement rule (D-ARCH1) sends each fact to a home by its shape.

![Each this-turn fact lives where its shape fits, from one byte per seat to a 128-byte history row.](img/03-placement.svg)

| Fact shape | Home | Cleared | Why |
|---|---|---|---|
| a count per seat, this turn | the seat's history row: 64 `u16` tallies, 128 B (512 B at four seats) | `TurnBegin` zeroes ids 0 to 59, keeping the commander-cast count (CR 903.8) | hot and dense, one sweep clears it |
| a mask per attacker | the combat header: one byte per seat (4 B at four seats) | `TurnBegin` | already open during combat |
| one object, this turn, any width | a links-pool row under a per-turn id (8 B a row, S/2 rows, 2,560 B at four seats) | `clear_turn_marks` frees every live per-turn row | no per-object field |
| one object, the life of the object, 8 bits | the facts word (8 B a slot, 5,120 B at four seats) | a zone move keeps only the fields marked carried | read without a scan |

The byte counts are the ledger's ([01](01-store-identity-zones.md#byte-ledger)), and each tally id's writer is in
[01](01-store-identity-zones.md#records). Every tally write is a saturating add inside `emit`'s fold, so it is
journalled and undone with the rest of the turn. The sweep reads each seat's 48 tallies as 12 words and skips a zero word.

**Combat.** Declaring an attack ORs the defender's bit into the attacker's byte of the combat header;
"if you attacked this turn" tests that the controller's byte is non-zero (`attacked_this_turn`,
`trigger/cond.rs`). History ids 60 to 63 are reserved for such facts and nothing writes them.

**Per-object marks.** The per-turn class is the id range `0x7E00-0x7EFF` of one registry (`gx-core/src/marks.rs`).
Id `0x7E02` on a source holds the seat mask it dealt combat damage to; writing each combat damage row rewrites
the row in the same batch (it is no row of the batch's replacement staging: nothing replaces a record), so a second
recipient adds a bit. Ids `0x7EA0` to `0x7EA3` on a permanent hold the damage it was dealt this turn (CR 120.3), a row for each player who
controlled a source: the seat in bits 0 to 2, the points above them, at most 8,191. A sum is a watch of the edge
`DEALT_TO`, whose filter is asked of the source as the damage is dealt; `act::tally::sums` writes the row after the batch
and `GET_TALLY` reads it, given the permanent, or given a player for what their sources dealt the ability's own source. The
row stays when the permanent leaves (CR 608.2h). The edges `DEALT_BY` and `COMBAT_DEALT_BY` keep the same rows on the
source of the damage, for the player who controlled it then: `GET_TALLY` answers the most points of one source, or with
`BIT_COUNT` how many sources there are. Each source that deals damage in a turn needs a row, and
the pool has 325 at four seats for these and all other links: with one such sum about 105 attackers that all connect fit in one combat, with two fewer than 95. A program holds at most four sums; a fifth fails its build by name, and
a full link pool stops the game (`Staging`, or `Links` in the middle of a batch whose other rows fill it), never with a sum that is too small. Id `0x7E96` on an object holds who put counters on it this turn, those it entered with included (CR 122.6, 122.6a):
bits 0 to 7 the seats that put any, bits 8 to 15 those that put a +1/+1 counter. `act::counters_put` writes it in the
batch of the `AddCounters` row, and only for a program that asks (`rare` bit 17); the filter atom `COUNTERS_PUT` reads
it. Id `0x7E98` on a permanent that was tapped to crew another holds the tag of that one, `0x7E99` the same for saddle,
one row for each pair (CR 702.122c, 702.171c), written as the cost is paid and only for a program that asks (`rare` bit 30); the
filter atom `CREWED` reads it. An object that leaves and comes back is a new object without either mark (CR 400.7). A once-each-turn key sets bit 15 on the routine id and stores the turn number; the sweep frees a key whose turn is not
the current one. When the pool is empty the sweep tests one bitmap word and emits nothing, so a quiet game pays nothing.
The cost of the links choice is a linear scan of used rows on read, which is why a hot read belongs in a counter or the facts word.

<details>
<summary>Worked example: "the first time you draw each turn", from card text to a counter</summary>

<figure class="strip"><ol>
<li><b>Card text</b><span>"the first time you draw each turn"</span></li>
<li><b>Compile</b><span>layout/nth.rs picks DRAWS = id 2</span></li>
<li><b>Program row</b><span>Cond TALLY_NTH, id in the filter slot</span></li>
<li class="hi"><b>Match</b><span>trigger/cond.rs: history[seat][id] equals the value</span></li>
<li><b>Store</b><span>the seat's history row, u16 x 64; the draw's move event adds 1</span></li>
</ol><figcaption>"The first time you draw this turn" compiles to a read of one counter in the seat's history row.</figcaption></figure>

Whether a permanent has dealt damage at all, or combat damage, since it became the object it is (CR 120.2a, 510.2, 400.7) is
one link row on it (`HAS_DEALT`, 0x7FC3), staged behind the damage row in the same batch by `gx-core::replace::has_dealt` and only
for a program that asks (side flag 16); the filter atom `HAS_DEALT` reads it. It goes when the permanent does, not at a turn's
end, and a full link pool never takes the row of a permanent that is there.

That a creature was declared as a blocker this turn (CR 509.1g) is bit 6 of the turn's mark `DONE_THIS_TURN` (0x7E93), written for
a program that asks (side flag 18) once every defending player has declared; bit 7 is that it became blocked (CR 509.1h),
by a declaration or by an effect. The filter atom `DONE_THIS_TURN` reads both.

Which creature blocked which this turn is one link row a declared pair, on the blocker with the attacker's tag
(`BLOCKED_PAIR`, 0x7E80 to 0x7E8F: an id for each combat phase of the turn, CR 506.1), and the combat phase a creature last
attacked in and last blocked in is one row on it (`COMBAT_PHASES`, 0x7E9E, a byte each). `gx-core::control::combat::history` writes
both as attackers and blockers are declared, only for a program that asks (side flag 20), and the filter atom `COMBAT_HISTORY` reads
them: "this combat" is the id, or the byte, of the phase that is on, so nothing is cleared between two combats. A creature put
onto the battlefield attacking or blocking has neither (CR 508.4, 509.4), and a mark stays when it leaves combat (CR 506.4).
A seventeenth combat phase in one turn has no id: its first block stops the game (`Links`), as a full link pool does.
The players a creature was declared against this turn (CR 508.1b, 508.6) are a bit a seat in its row `ATTACKED_PLAYERS` (0x7E9D),
written with the declaration for a program that asks (side flag 19); the player quality `ATTACKED_BY_SOURCE` reads it.

What happened in an earlier turn ("if you lost life last turn", "if you haven't been dealt combat damage since your last turn",
CR 500.1, 603.4) is one row a program keeps for each seat, `gx-prog::spell::tally::Kept`: over a count of one turn, a
fixed tally or a watch, either the count of the turn just before (`span::LAST_TURN`) or whether there was any since the seat's own turn
(`span::SINCE_OWN_TURN`), or in any turn of the game before this one (`span::THIS_GAME`, read with this turn's count). `span::OWN_LAST_TURN`
is the count of the seat's own last turn, whole: a mask of seats for "who attacked you during their last turn", which a combat check names (508.6). A card names it as a watch with a `span`, `gx-bench::real::watches` gives the program at most four such rows (ids 60
to 63) and refuses a fifth by name, and `gx-core::control::turn` writes them just before `TurnBegin`, when everything of the old turn has
happened, a second cleanup step included (514.3a), and its counts still stand. Every seat's row is kept from the first turn on, so a card that enters later
finds it. A skipped turn writes nothing new (500.11). It is asked as "at least one" or "none", never as a number. A program with no such card keeps no
row and pays one length test a turn.

Three condition kinds read history. `TALLY_NTH` is "the nth time this turn"; `TURN_HISTORY` compares a
tally with a number ("if a creature died this turn"); `ATTACKED_THIS_TURN` is raid, "at least one" or "none"
only. For `TALLY_NTH` the compiler maps a draw to tally id 2 and a first life gain to id 0. A spell cast reads the fixed
cast tally of its kind (any spell, not a creature, an instant or a sorcery), and any other kind of spell a watch can test is a
watch of edge `CAST`. "One or more cards for the first time each turn" is a watch of edge `DISCARDED` or `PUT_INTO_GRAVEYARD`
with `batches` set: however many of its cards pass at one time, it counts one. A count with no home refuses by name (`engine:nth each turn`, `engine:nth life gain`); "during each of your turns" rides on the id as a flag. At match time the
trigger code reads `history[controller][id]` after the event's own fold, so a first draw sees a count of 1. A compiled
program reads any id with the `GET_TALLY` opcode, which bounds-checks it against 64.

The front end reaches the same row through `Expr::TurnHistory` (one seat's tally, or the sum over every seat) and
`Cond::OpponentHistory` (some opponent still in the game passes a comparison); the measures are the `History` enum in
`gx-ir/src/arith.rs`, and a shape with no home refuses by name, for example `engine:turn history over opponents`.
A count of the tokens of one predefined kind a player created this turn ("the Treasure tokens you created this
turn", CR 111.2, 111.10; owner decision 12-15, #5512) takes no fixed id: the this-turn range is full (ids 0 to 24 are
named, 28 to 58 are the program's watched filters (31 at most), 59 is spare, and 60 to 63 are history a turn's start does not clear), and a kind
is a subtype id of the program's own table, which a fixed id cannot name. The front end reads it as `Expr::Watched` of
the appended `WatchEdge::Created` over the kind's subtype (Treasure, Food, Clue or Blood); `act` counts a
`Cause::Create` token row that enters, once for the creator whoever it enters under, in the watch's id (`edge::CREATED`). A watch of edge `CAST` counts a `CastCommitted` spell once
for its caster, tested as it becomes cast (CR 601.2i); a copy or an ability is no cast.
The layout is unchanged: no store field, event kind or tally id is added. "You or another player" and other windows are
not read yet.

Per-object marks have their own readers: `damage_seats` scans the used link rows for the source, and the cast listing asks
`any_mark` for the cast-this-turn id.

</details>

<details>
<summary>Where it lives</summary>

- `crates/gx-state/src/event.rs` (tally ids), `event/emit/seats.rs` (`fold_tally`), `event/emit/control.rs` (turn clear), `event/emit/combat.rs` (attacked mask)
- `crates/gx-core/src/act/tally.rs` (the move tallies), `marks.rs` (link id registry, `damage_seats`), `control/activate/costs/loyalty.rs` (`clear_turn_marks`)
- `crates/gx-state/src/facts.rs` (facts word fields), `docs/hld/layouts/01-slot-facts.toml`
- `crates/gx-core/src/trigger/cond.rs` (`tally_nth`), `crates/gx-compile/src/layout/nth.rs`

</details>

Not built: per-object this-turn marks for saddled, crewed, blocked and became-a-target (the registry holds
damage, cast-this-turn, read-ahead, play-permit and mode marks), and a history measure for "spells cast this turn" and for attackers.

## Pair and per-object combat history reads

A design note for #2365, before any code (owner, 12-16): which reads of "what happened to this object" a
card asks for, which of them serve cards, and where each one lives. It applies the placement rule of the
worked example above: the module map gives the store's history to `gx-state`'s `event` and `facts`
([00-overview](00-overview.md), module map rows `event` and `facts`) and the engine's per-turn marks to
the `gx-core::marks` registry. Built since: the pair record (`link::DAMAGE_PAIR`) and the
any-damage record (`link::DAMAGE_SEAT_ANY`), both in `gx-core::marks`, and three of the filters
that read them ([PR split](#pr-split)). Not every row of the table below is built.

| Read | Cards that compile in full with it | Home | New store bytes |
|---|---|---|---|
| a creature dealt damage by a given object this turn (a pair) | 25 | links-pool row, new per-turn id | 0 |
| a creature that dealt damage to a player this turn | 8 | links-pool row (existing combat id, new any-damage id) | 0 |
| blocked by a given creature this combat (a pair) | 1 | existing block pairs and departed-blocker LKI | 0 |
| creatures of a type attacked this combat | 1 | read at the attack, no record | 0 |
| attacked or blocked this combat (per object) | 0: dropped | two facts-word bits, when a card needs them | 0 |

### Census

Measured at `60c05a47e` with `gx-census` on the pinned release `faces-oracle-20261126100203-s240-g0.22.0-r4`
(`crates/gx-front/src/ogram.rs:35`): 32,722 cards in `verdicts.tsv`. A read is matched on the IR tree of
the `EventHistory` it lowers, not on card text. A card **compiles in full** with a read when every history
tree it has is of the read's shape and every refusal it has is one the read removes
(`ObjectFilter::Condition`, `ObjectRef::Candidate`, `HistoryWindow::ThisCombat`). Thirteen cards refuse on
`HistoryWindow::ThisCombat` at this commit (nine at `03e4fdc3e`, the 12-16 census): twelve are below, and
one is melee's count of players attacked, a per-seat read (`BatchPer::Defender`, `engine:mechanic Melee`),
not a pair fact.

<details>
<summary>Every read the census found: 8 rows</summary>

| Read | IR shape (`EventHistory`) | Cards | In full | Other refusals of the rest (cards) |
|---|---|---|---|---|
| damaged by the ability's source this turn | `Damage { sources: SameObject(Source), recipients: Objects(SameObject(Candidate)) }`, `ThisTurn` | 28 | 20 | `ReplacementActive::Battlefield` 4, `ObjectAction::Regenerate` 1, `BattlefieldState::Changes` 1, `Layout::flip` 1, `ObjectSet::FromHistoryDestinations` 1 |
| damaged by the object the source is attached to | the same with `sources: SameObject(AttachedTo(Source))` | 4 | 2 | `EventSpec::WithOtherObject` 1, `ObjectRef::EventOther` 1, `ReplacementActive::Battlefield` 1 |
| the candidate damaged the event's object | `sources: SameObject(Candidate)`, `recipients: Objects(SameObject(EventSubject))` | 3 | 2 | `ObjectRef::Bound` 1, `Instruction::ForEachObject` 1 |
| damaged by a target | `sources: SameObject(Target(0))` | 2 | 1 | `ObjectAction::Regenerate` 1 |
| the candidate dealt damage to a player | `sources: SameObject(Candidate)`, `recipients: Players(..)`, kind `Any` (7) or `Combat` (2) | 9 | 8 | `BattlefieldState::Changes` 1 |
| attacked or blocked this combat, one object | `Object { event: Attacks or Blocks, objects: SameObject(Candidate) }`, `ThisCombat` | 9 | 0 | `TurnPoint::CombatEnds` 7, `Operation::PutCountersCapped` 4, `Duration::EndOfCombat` 1, `CounterName::VelocityCounter` 1, `ObjectState::ControlledSinceTurnBegan` 1, `AttackDefenders::Objects` 1, `Duration::DuringNextTurn` 1 |
| blocked by, or blocked, a given creature this combat | `Pair { event: BecomesBlockedBy, objects: SameObject(Candidate), others: SameObject(Target(0)) }`, `ThisCombat`; one card reads its own blocks | 2 | 1 | `TurnWindow::Combat` 1 |
| creatures of a type attacked this combat | `Object { event: Attacks, objects: Subtype(..) }`, `ThisCombat`, two of them | 2 | 1 | the other card is the per-object row's |

</details>

The four damage-pair rows are one read (37 cards, 25 in full); the 9 player rows are another. The
per-object combat row compiles nothing on its own: 7 of its 9 cards also need the end of combat as a
trigger point, `TurnPoint::CombatEnds`, which refuses 104 cards and is the only refusal of 60. That point is
not a history read and gets its own issue. The this-turn block pairs ("blocked by a creature of a kind this
turn", 11 cards, 3 in full) read a filter on the other object at the block and are not designed here.

### What each read needs

**A damage pair** (CR 120.3, 120.2a). Bit 54 of the facts word says an object was dealt damage this turn,
not by what, so the read needs one record per (source, recipient) pair. The home is a per-turn row of the
links pool under a new id `DAMAGE_PAIR` (`0x7E0B`, free in `gx-core/src/marks.rs`'s range): owner the
source's `ObjRef`, value the recipient's 16-bit link tag (`gx-core/src/trigger/link.rs`), written by
`LinkSet` with `LINK_BY_VALUE` (`gx-state/src/event/emit/link.rs`) so each recipient keeps its own row.
It is the shape of the combat-damage seat record `DAMAGE_SEAT` (`marks.rs`), written beside the damage
row in the same batch (`gx-core/src/act/toxic.rs`). Rejected: a journal scan (the `NoJournal` and
`Undo` modes that search and the bench run keep no history to scan), a new store region (the four-seat
store has no byte left, [01](01-store-identity-zones.md#byte-ledger)) and a per-object field (a pair has
no bound per object).

<details>
<summary>The damage pair, item by item: 6 rows</summary>

| Item | Design |
|---|---|
| writer | `gx-core::act::damage_results` (`act.rs`), for each positive damage row to an object from a permanent: one load of a program fact, and only in a program that reads a pair a `LinkSet` row in the same batch. `MAX_RESULTS` (`act.rs`) is 5: a row makes at most 4 results today (counters, a deathtouch mark, loyalty or defense removed, lifelink), 5 with the `wither-also-marks-damage` engine point, so the slice raises it to 6. `DamageDealt`'s write-set (`docs/hld/spec/events.toml:276`) does not change. |
| reader | an atom answered in `gx-core` before the filter runs, as `BLOCKED_BY_SOURCE` is (`gx-core/src/control/combat/mod.rs`): per candidate, first bit 54 `WAS_DEALT_DAMAGE_THIS_TURN` (one load; clear means no scan), then one pass over the used link rows for (owner, `DAMAGE_PAIR`, tag). The 20 cards of the first slice read it in a dies trigger's look-back state (CR 603.10a), before the batch writes anything. |
| size at four seats | 8 B a row in the existing pool of S/2 = 320 rows that CR 607 links and every engine mark share (01, links pool row; 2,600 B), so 0 new bytes. Rows a turn: the distinct (permanent source, damaged object) pairs of a program with a reader; a combat writes at most two a block pair, and there are at most 160 block pairs (01, block pairs row), so the worst case is over the pool. A full pool is a counted capacity stall (`Capacity::Links`, `link.rs`), never a dropped row; per-turn ids are never reclaimed (`link.rs` reclaims only ids from `0x7F00` and card links). The first slice measures the peak live rows over the soak and commander-policy runs and states it. |
| clears | `clear_turn_marks` frees every per-turn row as the next turn begins (`gx-core/src/control/activate/costs/loyalty.rs`, which also holds the per-turn test), not at cleanup: a creature that dies in the cleanup step (CR 514.3a) still reads the turn. A zone move frees nothing. |
| last-known information | a row names both objects by reference, so a source or recipient that has left still matches by the reference its event or LKI holds until the sweep; the new object a move makes has a new incarnation and never matches (CR 400.7, 608.2h). The tag keeps 4 incarnation bits, as every tag-valued mark does: an alias needs one slot reused 16 times in a turn (`INFERRED`: never seen). The id joins `TAG_VALUED` (`marks.rs`) so the blob's canonical order rewrites the value (`gx-blob/src/canon/rewrite.rs`). |
| hot path | a program with no reader pays one fact load per damage row. With one: one `LinkSet` (a scan of the pool's free bitmap, 8 B and a free word journalled) per damage row to an object, and per filtered candidate one load plus a pool pass only when bit 54 is set. |

</details>

**A player damaged by the candidate** (CR 120.3a). A seat mask per source, 8 bits at eight seats: more
than the facts word's 6 free bits (58 to 63, `gx-state/src/facts.rs`), so a per-turn row like the pair.

- Combat damage is already recorded: `DAMAGE_SEAT` and its reader `damage_seats` (`marks.rs`). The 2
  combat cards need lowering only. Since #6576 the row is written only for a program with a filter that
  asks (`Program::reads_combat_seats`), and `Filter::reads_combat_seats` is what each reader asks first.
- Any damage takes a new id `DAMAGE_SEAT_ANY` (`0x7E0C`), written like the combat row right after its
  damage row (`toxic::seat_records`), so a source that damages several players at once keeps them all,
  behind the same gate as the pair: one row per source that dealt damage to a
  player this turn, at most one a permanent.
- It clears, outlives a departure and costs as the pair does. `gx-encode`'s seat-relative rewrite of
  seat-mask marks (`gx-encode/src/view/grants_links.rs`) takes the id.

**Blocked by a given creature this combat** (CR 509.1h, 506.4). The engine already keeps this pair.

- Where: the block pairs while both are in combat (`docs/hld/layouts/10-block-pair.toml`); a departed
  blocker's attackers in its LKI spill (`lki_spill_kind::BLOCKING`, `facts.rs`, written by
  `gx-state/src/event/emit/triggers/spill/attached.rs`); read by `Filter::BlockedBy`
  (`gx-ir/src/filter.rs`). The other way round a departed attacker's blockers are there too
  (`lki_spill_kind::BLOCKED_BY`, as many as the pool has entries for, only with `rare::FOUGHT`), read by
  `Filter::BlockingObject` for the source alone.
- Needed: the lowering, and the LKI branch for a target. The card destroys its target and then reads it,
  so the blocker has left; today only the source takes that branch (`combat/mod.rs`, `src && ...`).
- No storage and no clear of its own: the table clears at CR 511.3.
- Gap, stated in the rules doc: an attacker removed from combat after it was blocked has lost its pair
  (`emit/combat.rs`) and is not matched.

**Creatures of a type attacked this combat** (CR 508.1, 603.4). The one card asks it as the intervening
"if" of a trigger on its controller's attack. As for pack tactics (#3653), it is read once at the attack,
over the attacking creatures its controller controls, and not again on resolution: an attack that happened
stays true. No storage. Whether one object of both types meets both halves is the slice's to settle with a
CR id (`INFERRED`: two objects).

**Attacked or blocked this combat, per object** (CR 506.4, 508.1, 509.1, 511.3). What exists does not
answer it:

- `ATTACKED_SEAT` (`facts.rs`) outlives a removal from combat but is 0 for an attack on a planeswalker
  or a battle; bit 55 spans every combat of the turn; a combatant row is zeroed when its creature is
  removed from combat (`emit/combat.rs`).
- It would take two facts bits, 58 attacked this combat and 59 blocked this combat (0 new bytes), set by
  the `DeclareAttacker` and `DeclareBlocker` folds: one OR in each.
- They would stay through CR 511.3 so the end of combat step reads them (CR 511.2), clear as the next
  combat begins (`emit/combat.rs`), as a turn begins and on a zone move, and go into the LKI facts spill
  as bits 53 to 57 do.
- It serves **0 cards** alone and is dropped from the split. It comes back as a few lines in the first
  slice of the end-of-combat trigger point that needs it (1 card with that point, 5 with
  `Operation::PutCountersCapped` too).
- The read of the creatures the source itself blocked this combat also serves 0 alone (it needs `TurnWindow::Combat`); then
  `Filter::BlockedBy` over the source's LKI answers it.

### Protected changes

| Change | Slice | Protected path | Why it needs the owner |
|---|---|---|---|
| `Filter::WasDealtDamageBy(ObjRef)`, `Filter::DealtDamageTo(ObjRef)`, `Filter::DealtDamageToPlayer { players: Relation, combat: bool }` | PR 1, 3, 2 | `crates/gx-ir/src/filter.rs` | appended variants: exempt from `owner-ok` when nothing else in the file changes (#3486); listed for approval |
| the blob schema version | PR 1, 2 | none | D17: a new history fact in the blob bumps it (`INFERRED` that a new per-turn link id is one; owner to confirm) |
| bits 58 and 59 in the facts word's note | dropped read only | `docs/hld/layouts/01-slot-facts.toml` | a layout note; not in any slice below |

No slice below changes a store layout, `crates/gx-state/src/store.rs`, `crates/gx-state/src/event.rs` or
`docs/hld/spec/events.toml`: `LinkSet` (ordinal 55) and its `LINK` write-set exist, and the new rows are
separate events in the damage batch, as `DAMAGE_SEAT`'s is. PR 1 and PR 2 change `gx-core`'s damage path,
which the bench builds: each needs `benched=true` with its rows.

### PR split

Ordered by cards served per line. Line counts are estimates from the slices that added the this-turn bits
(#3886, 677 lines) and `Filter::BlockedBy` (#5681, 667 lines); each slice's own census test proves its
count.

<details>
<summary>Five slices, each under 600 lines: 5 rows</summary>

| PR | Scope | Lines | Cards | Cards per 100 lines |
|---|---|---|---|---|
| 1 | `DAMAGE_PAIR` in the marks registry and `TAG_VALUED`, the writer in `damage_results` behind a new `Program` fact (a default body and a line in `forward_program!`), the core-answered atom, `Filter::WasDealtDamageBy(Source)`, the lowering of the source-shape tree for a dies trigger's event object in `gx-front`'s `history::object` lane (`crates/gx-front/src/lower/history/object.rs:197`), two scenarios (a death after damage this turn; none after a move made a new object), the peak-rows measure | about 560 | 20 | 3.6 |
| 2 | the player read: lowering onto `DAMAGE_SEAT` for combat damage, `DAMAGE_SEAT_ANY` for any damage, `Filter::DealtDamageToPlayer`, one scenario each | about 400 | 8 (7 in full at `9913d14d3`: one more refuses `shape:source test on a look-back trigger`) | 2.0 |
| 3 | the other pair shapes: `WasDealtDamageBy(AttachedToSource)`, `WasDealtDamageBy(Target(0))` and `DealtDamageTo(EventSubject)`, on PR 1's rows | about 350 | 5 | 1.4 |
| 4 | blocked by a given creature this combat: the lowering onto `Filter::BlockedBy(Target(0))` and the departed-target LKI branch | about 180 | 1 | 0.6 |
| 5 | creatures of a type attacked this combat, read at the attack | about 220 | 1 | 0.5 |

</details>

PR 3 landed in part (#2365, recounted at `438c5fd4e` on the pinned release): of the 5 cards by IR shape, 1
compiles in full (the creature that dealt damage to the dying one, `Filter::DealtDamageTo(EventSubject)`,
atom `DEALT_DAMAGE_TO_EVENT_OBJECT`, read as `(candidate, event's object)` in the same `DAMAGE_PAIR` rows)
and 1 more lowers (`WasDealtDamageBy(AttachedToSource)`, refused at compile as `engine:filter damage pair
atom` and past that as `engine:cost move set`, so the host atom is not built). The rest stop before any pair
read: `shape:source test on a look-back trigger`, `shape:result after`, `EventSpec::WithOtherObject`,
`ReplacementActive::Battlefield`, `Instruction::ForEachObject`; the target shape (`Target(0)`, 1 card in a
delayed trigger) waits for the delayed trigger to hold its spell's targets. A routine's constant filter that
reads a pair now turns the record on too (`routine_reads_damage`).

If PR 1 runs over 600 lines, its first half is the writer, the registry rows and the reader with unit tests
(no card), and its second the IR, lowering and scenarios; they land back to back. Dropped: the per-object
attacked-or-blocked read and the read of the creatures the source blocked (0 cards each alone),
and melee's count (a per-seat read).

## How the reference engines do it

![Event kinds declared per engine, gaussian highlighted.](img/03-event-kinds.svg)


Counts are from the pinned sources: gorge's `Kind` constants, Forge's
`GameEvent*` classes in `forge/game/event`, XMage's `EventType` values and
phase.rs's `GameEvent` variants. Only gorge's and gaussian's are the mutation
itself; the other three describe mutations already made.

| Engine | Where | Approach | Verdict | Evidence |
|---|---|---|---|---|
| gorge | [`events.Apply`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/events/apply.go#L155), [`Engine.emit`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/emit.go#L44), [`Log`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/events/log.go#L16), [`replay.Replay`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/replay/replay.go#L62) | one fold function per kind; append-only `Kind`; SHA-256 chain over events; replay re-runs the intents from the logged seed and compares event by event | one door: correct; exact replay: correct but seed-bound; undo: partial | `Apply` is the only writer of `state.Game`, and `TestHeads` ([heads_test.go](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/heads_test.go#L44)) pins golden chain heads. Replay sets `cfg.Seed = l.Seed` and re-executes, so it depends on the generator and on every draw site staying put. CR 734.1 is a compensating `SpellCastReversed` event ([cast_reversal.go](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/events/cast_reversal.go)) that readers must skip, not a rollback; search clones the whole `state.Game` ([`CloneIntoDirty`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/state/game.go#L1239)). |
| Forge | [`GameSnapshot`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameSnapshot.java#L27), [`GameActionUtil.rollbackAbility`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameActionUtil.java#L949), [`PlanarDice`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/PlanarDice.java#L45) | objects mutate themselves; `GameEvent*` classes notify the UI and log; randomness comes from the process-wide `MyRandom` | one door: absent; exact replay: absent; undo: partial | A cancelled cast first tries `restoreGameState`, which only works with the off-by-default flag at [Game.java:104](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/Game.java#L104); otherwise it moves the card back by hand. Die rolls and ante picks call `MyRandom.getRandom()` directly ([Game.java:1121](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/Game.java#L1121)), so no per-game seed or record exists. |
| XMage | [`GameImpl.bookmarkState`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L978), [`restoreState`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L998), [`GameState.copy`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameState.java#L294), [`RandomUtil`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/util/RandomUtil.java#L14) | direct mutation; a `GameEvent` goes through `replaceEvent` before and `fireEvent` after ([3537](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L3537)); undo restores a deep copy of `GameState` | one door: absent; exact replay: wrong; undo: correct, costly | Every bookmark calls `saveState`, which deep-copies the whole `GameState`, and rollback swaps it back: correct for CR 734 at the price of a full copy per priority. `RandomUtil` holds one static `Random` for the process, so two games on one server share a stream and no game can replay its own draws. |
| phase.rs | [`GameRng`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/types/game_state.rs#L127), [`apply`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/engine.rs#L862), [`CastUndoForm`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/engine_casting.rs#L199), [`reconstruct_initial_state`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/replay.rs#L73) | `apply(&mut GameState, actor, action)` mutates directly and returns `GameEvent`s; a per-game ChaCha20 split into placement and outcome draws; cast undo serialises the state to JSON | one door: absent; exact replay: partial; undo: correct, costly | Replay rebuilds from a header seed and re-applies actions. The generator is skipped by serde and rehydrated from a saved word position, and the code's own note at [game_state.rs:16822](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/types/game_state.rs#L16822) records a bug where a decoded state replayed used entropy. Cast undo captures the whole state as a `serde_json::Value`, which is exact but allocates the game's full size per cast. |

![Gaussian emits events through one path; the other engines mutate objects and then notify.](img/03-other-engines.svg)

## What we take and what we avoid

- Take gorge's single fold door, append-only kinds and golden chain heads.
- Take phase.rs's split of random draws by purpose; record the result instead of the seed position.
- Take XMage's "replace before, fire after" placement of replacement and trigger matching around the mutation.
- Avoid whole-state copies for undo (XMage, phase.rs) and compensating events that every reader must know to skip (gorge).
- Avoid process-wide random streams (Forge, XMage).

## Scenarios

<details>
<summary>Full numbers: scenarios, 13 rows</summary>

| Scenario | Proves |
|---|---|
| Destroy a creature: one `ZoneMove{cause Destroy}`, incarnation bumped, LKI written, "dies" trigger pending | 701.8, 400.7, 603.2 |
| Cast a spell from hand: `PushSpell` bumps the incarnation; an ObjRef to the card in hand no longer resolves | 400.7, 601.2a |
| "Put the top card into your hand" emits `ZoneMove`, not `Draw`; a "whenever you draw" trigger does not fire | 121.5 |
| Set life to 10 from 14: one `LoseLife 4`; a "whenever you lose life" trigger fires once | 119.5 |
| Cast, pay half the cost, find the target illegal: rollback to the mark gives a byte-equal store under `NoJournal` | 734.1 |
| A cast whose records pass the mark buffer: `CapacityExceeded{undo}`, counted, no fork | D6 |
| Wrath destroys five creatures: one batch; "whenever one or more creatures die" fires once, "whenever a creature dies" five times | 603.2c, 603.10a |
| A replacement choice inside a ten-event batch: the batch is in the `Replace` frame; fork at the decision, answer differently on each branch: both finish the same batch id | D2, D4, D7 |
| Fork mid-cast with the mark open, roll back one branch: the other branch still rolls back byte-equal | D6 |
| Draw from an empty library: no `ZoneMove`, `SEAT_MARKS` written, 704.5b loses at the next SBA check | 121.3, 704.5b |
| Record a game with `Full`, change the generator, replay from the blob with the tape: same chain hash | determinism |
| Import a blob exported by another engine, apply its actions and random results: same events | replication |
| `verify` build: a fold that writes a facet outside its write-set fails | write-set invariant |

</details>
