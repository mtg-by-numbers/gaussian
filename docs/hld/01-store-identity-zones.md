# Store, identity and zones

A game is one flat, pointer-free store plus a second buffer of views, so a fork is two copies and undo is a rollback. This page holds the byte ledger every other topic cites.

A game is {program, store, derived}, run with a per-thread `Scratch`. The store
is one flat, pointer-free `Copy` buffer of 131,072 bytes at four seats (640
slots of 64 bytes plus fixed regions, 64-byte aligned) holding only canonical
rules state: what the state blob exports, what hashing covers and what undo
restores ([D1](00-decisions.md)). Every view, dirty bit and generation lives in
`derived`, a second fixed pointer-free buffer (105,016 bytes) owned by `gx-view`,
so a fork is two `memcpy`s and nothing needs a destructor.

This topic holds the one byte ledger for the store, `derived` and `Scratch`
([D8](00-decisions.md)); other topics cite it. An object is a slot at one
incarnation; every zone move bumps the incarnation (CR 400.7), so a stale ObjRef
fails to resolve instead of reaching the new object. Hidden information is only
the `card` and `face` fields of slots in hidden zones plus each slot's `known`
seat mask, which is what makes determinisation and the seat view a pass over one
field. Terms: [glossary](../glossary.md).

## Rules designed here

<details>
<summary>Full numbers: rules designed here, 6 rows</summary>

| CR | What this topic designs | Rules doc |
|---|---|---|
| 108.3, 108.4, 109, 110.1 to 110.3, 110.5 | owner, controller, object, permanent status as store fields | [109-111](../rules/109-111-objects-permanents-tokens.md), [107-108](../rules/107-108-numbers-cards.md) |
| 111.1 to 111.8 | token slots: creation, ceasing to exist, no return | [109-111](../rules/109-111-objects-permanents-tokens.md) |
| 114 | emblem slots in the command zone | [114](../rules/114-emblems.md) |
| 122.2 | counters cleared on a zone move | [122-123](../rules/122-123-counters-stickers.md) |
| 400.1 to 400.12 | zones, public and hidden, owner redirection, order, new object rule and its exceptions | [400-408](../rules/400-408-zones.md) |
| 401 to 408 | each zone's order, visibility and piles | [400-408](../rules/400-408-zones.md) |

</details>

The `chars` entries that LKI copies are designed in [06 layers](06-layers.md);
the state blob that imports and exports the store in [12 state blob](12-state-blob.md);
the byte and instruction budgets in [14 speed and allocation](14-speed-alloc.md).

## HLD

### Context

![Which crate owns which part of the store path: act calls emit, emit writes zones and the journal and sets dirty bits.](img/01-store-crates.svg)

`emit` folds each event into the store, journals it and sets dirty bits in
`derived` ([D4](00-decisions.md)); the LKI copy is the departing slot's pre-batch
`chars` entry, taken in batch phase 2. Fork, determinisation and the blob read the store
only; fork also copies `derived` ([D17](00-decisions.md)).

### Flow: one zone move

![The MOVE op: resolve the reference, probe replacements, emit ZoneMove, write the LKI record, move the segment and set dirty.](img/01-move-op.svg)

A stale incarnation makes the move do nothing (CR 400.7). `act` decides the
final event first: replacements, then owner redirection (CR 400.6, 400.3);
batch phase 2 copies the pre-batch `chars` entry of every departing member
([03](03-events-journal.md#event-batches)), so no member's LKI sees an earlier
member's effect; `emit` then writes the LKI record from that copy, moves the
slot between segments, bumps the incarnation and resets per-object fields; leaves-the-zone triggers then match
against the event and the LKI record ([D4](00-decisions.md)).

### Decisions

<details>
<summary>Full numbers: decisions, 11 rows</summary>

| Decision | Chosen | Alternatives | Why (refs) |
|---|---|---|---|
| Object identity | `ObjRef = (slot u16, incarnation u16)`; slot reused, incarnation never reset | stable id per card for the whole game (gorge, Forge, XMage), u64 incarnation (phase.rs) | One compare enforces CR 400.7; 4 bytes fit one typed register or context slot, which is how ops reach an ObjRef ([02](02-ir-program-filters.md)). gorge needs two stamps (`Incarnation` and `ZoneGen`) because its id is stable and its first stamp only moved at the battlefield boundary ([object.go](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/state/object.go#L1150)). |
| Object record | 64 bytes, one cache line, fixed | gorge's 1,600-byte `Object` plus slices | 640 x 64 = 40 KB; a ZoneMove touches one line. Characteristics are in `chars`, not here. |
| Slot count | const `S` = 160 x N: 320 on the two-seat layout ([D30](00-decisions.md)), 640 on the four-seat one (2 to 4 seats), 1,280 on the eight-seat one (5 to 8) | 512 at four seats (ledger v1) | Per seat: a 100-card deck, 40 triggered abilities on the stack after a board wipe, 20 tokens and copies ("Bookkeeping worst cases"); 512 left 112 slots past four decks. |
| Zone order | one `[u16; S]` order array cut into segments, one header per zone | linked list through the records; `Vec` per zone | Contiguous, pointer-free, `Copy`; a move is two `memmove`s of at most 2 KB; iteration is a slice. |
| Hidden information | only `card`, `face` of slots in hidden zones, with a `known` seat mask per slot | hidden zones in a separate struct; per-seat copies | Objects in a library or hand are fresh objects (CR 400.7) that hold nothing else, so determinisation rewrites one field per hidden slot. |
| Shuffle | permute `card`/`face` among the library's slots and the order segment, using `rng` | permute the order array only | Slot numbers are public. A slot seen as card X before a shuffle must not still be X after it. |
| LKI | fixed table of 3S/20 records in the store (96 at four seats, 192 at eight), each a `chars` copy plus `new_ref`, `attached` and a reference count | per-object snapshot (phase.rs), copy of the whole battlefield per resolution (Forge) | Copy only what leaves; CR 400.7e to j need the "new object" link, which `new_ref` gives in one hop. |
| LKI lifetime | reference count over its holders: stack objects, pending triggers and delayed triggers (a resolving routine's own copy of a target it moves lives apart, in the `Resolve` frame's LKI tail: `refs` 0, no [D17](00-decisions.md) row, popped with the frame); a holder naming a departure that already has a row (an equal image) takes that row, each LKI field of a record holding one reference; the fold that drops it to zero frees the record ([D17](00-decisions.md)) | free when the stack and pending area are empty at priority (XMage [`resetLKI`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L1752)); ring overwrite | A delayed trigger naming a departed object outlives an empty stack; counting holders keeps exactly the records still named, so a small table suffices. |
| Where views live | in `derived`, a second fixed buffer owned by `gx-view`; never in the store | views inside the store | [D1](00-decisions.md): the store is exactly the canonical state, so blob export, hashing and undo never touch caches. |
| Fork | `memcpy` of the store and of `derived` (227,496 B at four seats); never `Scratch` | copy-on-write maps (phase.rs), deep object copy (gorge, Forge, XMage); store only plus a full derive | About 9,000 instructions of 32-byte moves, no allocation beyond the slab block; a full derive walks every slot's layers. [D17](00-decisions.md): fork copies `derived`; a lazy rebuild is measured at G0. |
| Undo | the journal's undo mark ([D6](00-decisions.md)): prior bytes of each store field written since the mark, in a fixed mark buffer inside the store; rollback sets the restored facets dirty so `derived` refreshes | snapshot per decision; journalling `derived` too | One rollback mechanism; `derived` is never journalled, it is recomputed from what undo dirtied. Overflow is a capacity stall. |

</details>

## LLD

### Data

The store is the canonical rules state; `derived` is everything computed from
it, owned by `gx-view`, rebuilt by `verify`, and never exported, hashed or
journalled; `Scratch` is per-thread working memory that lives within one
transition step and is never forked ([D2](00-decisions.md), [14](14-speed-alloc.md#scratch)).
A fork copies the store and `derived`: 236,088 B at four seats, 468,216 B at eight.

![store, derived and Scratch by region, at four and eight seats](img/store-map.svg)

### Byte ledger

This is the one byte ledger ([D8](00-decisions.md)), version 2. Each row's record layout
is the owner doc's TOML spec. N is the seat count and S the slot count,
S = 160 x N: 640 slots at four seats, 1,280 at eight, 320 at two (the two-seat
layout, [D30](00-decisions.md); its column is added with its measured sizes) (see
"Bookkeeping worst cases" below). Every pool of rows carries a free mask of one bit per row,
counted in its bytes. Exceeding any count is a capacity stall, counted and
visible to the gate. Every row says why it has its size, in the **Why**
column: a CR id, a D-row, or a worst case from the table below. A row marked
*stated* has a per-seat bound that no test measures yet.

**Alignment.** The store is `#[repr(C, align(64))]` and `derived` is 8-aligned.
Padding rows are named zero bytes in the ledger, so no byte is implicit padding.
Every region starts aligned for its widest field; the hot regions of
[14](14-speed-alloc.md#hot-region-layout) (header, seat records, slots, zone
order, zone headers, control) start on 64-byte lines, so each slot is one line.
The store total is a multiple of 64 and the `derived` total a multiple of 8.

**Store**

<details>
<summary>Store byte ledger, record by record: 35 rows</summary>

| Record | Holds | Owner | Size | 4 seats | 8 seats | Why |
|---|---|---|---|---:|---:|---|
| header | seat fields (with `winners` and `game_over`), RNG, next timestamp, `batch_next`, day and night, slot high-water mark (u16, from the reserve), live-duration counts (2 x u16, from the reserve), damaged-permanent count (u16, the last of the reserve) | [01](#store-header), seat fields [13](13-multiplayer.md), mark [01](#slot-high-water-mark) | 64 B | 64 | 64 | one line of game-wide fields; the end of a game is state (CR 104.2); the mark is 2 of the 8 reserve bytes, so every slot-sized walk and the fork cost what the game uses, not S (no layout per seat count); the live-duration counts are 4 more, so a step end with nothing to end is two compares ([06](06-layers.md)), and the damaged count the last 2, so a cleanup with nothing damaged walks no slot |
| seat records | mana pool, commander part, life, `SEAT_COUNTERS`, lands played, speed | [01](#seat-record); pool [05](05-cast-resolve.md), commander [13](13-multiplayer.md) | 96 B x N | 384 | 768 | one per seat (CR 102.1) |
| seat facts | whole-game per-seat facts: turns taken, ring-bearer and level, dungeon and room, starting life, experience, tickets, `ctl_by` (who controls the seat's turn now, CR 724), 1 reserve byte; written by `Designate` ([below](#facts-word)) | [01](#facts-word) | 16 B x N | 64 | 128 | D-ARCH1: one record a seat, a field a fact, no field shared |
| commander damage | `cmd_damage[victim][2 x owner + index]` | [13](13-multiplayer.md) | 1 B x N x 2N | 32 | 128 | per victim, per commander, two a seat (CR 903.10a, 702.124) |
| padding | slots start on a 64-byte line | 01 | to 64 B | 32 | 0 | hot regions on lines ([14](14-speed-alloc.md#hot-region-layout)) |
| slots | one object each | 01 | 64 B x S | 40,960 | 81,920 | worst case: S = 160N (100 cards, 40 stacked triggers, 20 tokens and copies a seat) |
| facts word | per-object facts of 8 bits or less (alternative cost, cast-from zone, spell options, mana spent, a seat, designations), one word a slot at the slot's index; written by `Designate`, zero past `slot_high` ([below](#facts-word)) | [01](#facts-word) | 8 B x S | 5,120 | 10,240 | D-ARCH1: a fact lasts as long as its object, the word is one load beside the slot's line |
| free bitmap | unused slots | 01 | 1 bit x S | 80 | 160 | one bit per slot |
| padding | zone order starts on a 64-byte line | 01 | to 64 B | 48 | 32 | hot regions on lines (14); S/8 bytes is not a whole line |
| zone order | zone membership, in order | 01 | 2 B x S | 1,280 | 2,560 | every object is in one zone (CR 400.1) |
| zone headers | one segment per zone, dense, through a const map from zone number: 3N + 4 in use, 6N + 5 reserved ([15](15-everything-in.md)) | 01 | 4 B x (9N + 9) | 180 | 324 | CR 400.1 zones; reserved zones ([D24](00-decisions.md)) |
| LKI | last known information, freed by reference count (D17) | 01 | 72 B x 3S/20 | 6,928 | 13,848 | worst case: 24 a seat (wipe departures, delayed records, stack sources; CR 608.2h, 603.10a); one row per departed object, shared by every holder naming it |
| LKI spill pool | spill entries an LKI copy owns (D17) | [06](06-layers.md) | 8 B + 16 B x S/8 | 1,288 | 2,568 | D17; 20 a seat for 24 LKI rows, since only long subtype or grant lists spill (*stated*) |
| padding | control starts on a 64-byte line | 01 | to 64 B | 52 | 28 | hot regions on lines (14) |
| control | 04 control header, the 56-byte turn plan (CR 500.7 to 500.11, 614.10a, 04 "Data") and the frame byte stack (D7) | [04](04-control-stack.md) | 16 B + 56 B + 6 B x S | 3,912 | 7,752 | D7, D21: a `Sba` frame beside a `Replace` frame ([04](04-control-stack.md#staged-batch-capacity) counts its events) |
| undo mark buffer | `UndoRec`s since the open marks, mark stack of four (control header and decision record in each mark) | [03](03-events-journal.md) | 45,504 B + 4 x 24 B (90,624 B at eight) | 45,600 | 90,720 | worst case, measured: the mass reshuffle under one mark ([D6](00-decisions.md)) |
| pending | triggers waiting for the stack | [08](08-triggers.md) | 24 B x 215 (24 B x S/4 at two and eight seats) | 5,192 | 7,720 | 40 a seat hold the wipe's death triggers (CR 603.3, 603.10a); four seats have what D17 leaves, for one event of a large game that sets off more (#6576) |
| delayed triggers | delayed records | [08](08-triggers.md) | 24 B x S/16 | 968 | 1,936 | 10 a seat (CR 603.7; *stated*); the wipe's 8 delayed records a seat fit |
| trigger records | `last_turn`, `on_stack` bookkeeping | [08](08-triggers.md) | 8 B x S/8 | 656 | 1,304 | 20 once-each-turn sources a seat (CR 603.2h; *stated*) |
| shields | prevention shields | [07](07-replacement.md) | 16 B x S/16 | 648 | 1,296 | 10 live prevention shields a seat (CR 615; *stated*) |
| ce records | effects from resolution (`CeAdd`) | [06](06-layers.md) | 28 B x S/4 | 4,504 | 9,000 | one per stack object that resolves into an effect, 40 a seat (CR 611.2; *stated*) |
| locked sets | members a resolution effect fixed | [06](06-layers.md) | 4 B x S/32 x 16 + mask | 1,288 | 2,568 | 16 effects at once with a set fixed at resolution (CR 611.2c; *stated*) |
| combat header | phase, seats, counts, batch, `attacked_seats` | [10](10-combat.md) | 16 B + N seat masks | 20 | 24 | one combat at a time (CR 506.1) |
| combatants | combatant table | [10](10-combat.md) | 16 B x S/4 | 2,560 | 5,120 | 40 attackers or blockers a seat (CR 508.1, 509.1); 10's G0 measure sets it |
| block pairs | block-pair table | [10](10-combat.md) | 4 B x S/4 | 640 | 1,280 | one pair per combatant (CR 509.1); as combatants |
| targets pool | ObjRefs a stack object targets | [05](05-cast-resolve.md) | 4 B x S/2 | 1,320 | 2,640 | two targets for each of 40 stack objects a seat (CR 601.2c; *stated*) |
| counter spill pool | counter kinds past three, keyword counters | [01](#counter-cell) | 12 B x S/8 | 976 | 1,944 | 20 objects a seat with a fourth counter kind (CR 122.1; *stated*) |
| choice pool | modes, chosen values of stack objects | [05](05-cast-resolve.md) | 4 B x S/4 | 664 | 1,320 | one mode or value word for each of 40 stack objects a seat (CR 601.2b; *stated*) |
| linked-ability records | CR 607 values, and the engine's own marks (`gx-core::marks`) beside them | [05](05-cast-resolve.md) | 8 B x S/2 | 2,600 | 5,200 | 40 linked pairs a seat (CR 607.1; *stated*), doubled so an engine mark takes a registered row instead of a CR 607 row (D-ARCH1). One of them is a per-turn mark `0x7E02`: the seat mask this source dealt combat damage to this turn, written by the settlement of a combat `DamageDealt` row (CR 510.2, D-M1S-1). |
| patch pool | copy exceptions | [11](11-copy-faces.md) | 24 B x S/16 | 968 | 1,936 | 10 copies with an exception a seat (CR 707.9; *stated*) |
| pile pool | merged and melded permanents | [11](11-copy-faces.md) | 48 B x S/32 | 968 | 1,928 | 5 merged permanents a seat (CR 702.140; *stated*) |
| sticker pool | the stickers on objects (CR 123, [D24](00-decisions.md)) | [15](15-everything-in.md) | 16 B x 8N + mask | 516 | 1,032 | D24 reservation, 8 a seat |
| history | this-turn tallies (`Tally`) | [03](03-events-journal.md) | 2 B x 64 x N | 512 | 1,024 | one u16 per tally id (03's 64 ids) per seat; this-turn facts are store state ([D1](00-decisions.md)) |
| padding | total a whole number of lines | 01 | to 64 B | 48 | 48 | 64-byte store total (14) |
| **total** | | | | **131,072** | **258,560** | |

</details>

**derived**

<details>
<summary>`derived` byte ledger, record by record: 18 rows</summary>

| Record | Holds | Owner | Size | 4 seats | 8 seats | Why |
|---|---|---|---|---:|---:|---|
| dirty bits | u64 facet mask per slot and per seat | [03](03-events-journal.md) | 8 B x (S + N) | 5,152 | 10,304 | [D11](00-decisions.md): one mask per slot and seat |
| generations | 64 facet words and 16 view words, u32; facet word 63 is `ce`'s output generation, word 62 the stamp of the check for ended links ([09](09-sba.md)); view word 15 is the fresh mask | [03](03-events-journal.md) | 4 B x 80 | 320 | 320 | D11; the fresh mask uses a free view word, no byte added |
| slot summaries | the dirty summary: a bit per slot with a dirty bit some view reads; the `chars` moves: a bit per slot whose `chars` entry changed since `sba_cand`'s last refresh; then the **owed sets** of `trig_index`, `repl_index` and `sba_cand`, a bit per slot a take cleared a bit of that the view reads and has not yet re-tested; then `chars`' **own dirty summary**, a bit per slot whose mask holds a facet `chars` reads (`CHARS_READS`) | [03](03-events-journal.md), [06](06-layers.md), [09](09-sba.md) | 6 x S/8 | 480 | 960 | a refresh finds its changed slots by trailing zeros over S/64 words, not by reading S masks (03, 06, 09 "Incremental behaviour"); one more OR per marking. The owed sets (+240 B at four seats, +480 at eight) let `chars` take its own dirty bits while those views are stale, so a stale view no longer makes `chars` re-walk every slot it holds a bit of (03 "The owed sets"); the `chars` summary (+80 B at four seats, +160 at eight) keeps the slots those stale views hold out of `chars`' own seed loop and full-R take (06 "Incremental behaviour") |
| `chars` | one `ChEntry` per slot | [06](06-layers.md) | 56 B x S | 35,840 | 71,680 | [D9](00-decisions.md): one entry per object (CR 613) |
| `chars` spill | long subtype, grant and text lists | [06](06-layers.md) | 16 B x S/2 | 5,120 | 10,240 | half the objects with one long list (*stated*) |
| `ce` entries | one layer part of one effect | [06](06-layers.md) | 32 B x S/2 | 10,240 | 20,480 | two layer parts per `ce` record (S/4; CR 613.1) |
| `ce` member sets | affected slots of an entry | [06](06-layers.md) | S bits x 32 | 2,560 | 5,120 | 32 effects with an explicit set (*stated*) |
| `ce` orders, pairs, `ReadIndex` | layer orders, dependency candidates, 64 facets x entry bits | [06](06-layers.md) | 2 B + 4 B + 8 B per entry | 4,480 | 8,960 | one each per `ce` entry (CR 613.8) |
| `repl_index` | replacement entries, buckets, u128 `kinds`, u16 `zq`, u8 per-seat can't-lose mask | [07](07-replacement.md) | 16 B x E + E/8 + 128 x E/8 + 16 + 2 + 1 + 2 B x (S + E), E = S/4 | 6,759 | 13,499 | 128 bucket ids (67 used, ids 123 to 127 hold the refresh's kept words, 56 free for the deferred kinds, D24); the mask byte is bit `k` = seat `k` cannot lose (CR 104.3a) |
| padding | next region on 8 bytes | 01 | to 8 B | 1 | 5 | 8-byte regions |
| `trig_index` | trigger entries, buckets, u128 `kinds`, u16 `zq`, u16 state-entry count, u32 state-check stamp | [08](08-triggers.md) | as `repl_index`, E = S/2, + 2 + 4 | 12,224 | 24,424 | as `repl_index`; two trigger abilities per four objects (*stated*); the count lets the CR 603.8 hook read one word (taken from the padding below) |
| padding | next region on 8 bytes | 01 | to 8 B | 0 | 0 | 8-byte regions |
| `sba_cand` | 24 slot sets, 6 seat masks, legend groups, control-follow stamp | [09](09-sba.md), [06](06-layers.md) | 4 + 24 x S/8 + 6 + 4 x S/8 + 4 | 2,254 | 4,494 | [D21](00-decisions.md): one set per object check (CR 704.5); the last 4 bytes are the control sync's stamp (06 "Control follow"), a cache that saves the walk |
| padding | next region on 8 bytes | 01 | to 8 B | 2 | 2 | 8-byte regions |
| `mana_potential` | 32-byte header and 12 planes of 64 u16 cells per seat; source per slot; the first 3 x N x (S/8 + 8) + 3 x S bytes hold the activation sets: per seat its activators, its mana sources and its permanents with a non-mana ability (CR 602.1, 605.1a), each with a word mask, then per slot three ability masks (non-mana, mana, `{T}` in the cost, CR 107.5) that let the priority listing skip a land, or a tapped permanent whose abilities all need `{T}`, without decoding an ability (no derived byte added: the region is reserved, unbuilt) | [05](05-cast-resolve.md) | 1,568 B x N + 4 B x S | 8,832 | 17,664 | per seat and per source (CR 106) |
| `cast_cand` | castable and activatable candidates | [05](05-cast-resolve.md) | 32 B x S/2 | 10,240 | 20,480 | half the objects castable or activatable at once (*stated*) |
| `seat_view` | visible and countable sets | 01 | 128 B x N | 512 | 1,024 | one per seat (CR 400.2) |
| **total** | | | | **105,016** | **209,656** | |

</details>

Inside `mana_potential`, the activation sets take 2,976 of the region's 8,832 bytes at four seats and 7,872 of 17,664 at eight (`3 x N x (S/8 + 8) + 3 x S`), and with the battlefield face-down set (`S/8 + 8`: 88 B at four seats, 168 B at eight) `act_sets::bytes` takes 3,064 of 8,832 bytes at four seats and 8,040 of 17,664 at eight.

**Scratch** (per thread, sized at the largest seat count the thread runs)

<details>
<summary>Full numbers: byte ledger, 17 rows</summary>

| Record | Holds | Owner | Size | 4 seats | 8 seats | Why |
|---|---|---|---|---:|---:|---|
| layer walk copies | working `ChEntry` per object in R, started bits | [06](06-layers.md) | 56 B x S + S/2 bits | 35,880 | 71,760 | every object can be in R (CR 613) |
| walk-made entries | statics a layer-1b copy or layer-3 text change made during the walk | [06](06-layers.md) | 32 B x 64 | 2,048 | 2,048 | 64 at once (*stated*) |
| walk member sets | working member set of each effect started in the walk, up to 64 | [06](06-layers.md) | S bits x 64 | 5,120 | 10,240 | as walk-made entries |
| grant records | layer 6's granted routines, in walk order: one word a grant, word 0 the count | [06](06-layers.md) | 4 B x (6 (S/2 - 1) + 2) | 7,664 | 15,344 | one record for each grant the walk makes, as many as the pool holds items, and a spare word for alignment: a walk's grants and a game's have one bound ([06](06-layers.md#granted-abilities)) |
| can't-have masks | per object in R: abilities it can't have or gain, built at layer 6 | [06](06-layers.md) | 16 B x S | 10,240 | 20,480 | one per object in R (CR 613.1f) |
| solver nodes | min-cost flow nodes | [10](10-combat.md) | 12 B x S | 7,680 | 15,360 | one node per object (CR 509.1) |
| solver arcs | min-cost flow arcs | [10](10-combat.md) | 12 B x 8S | 61,440 | 122,880 | eight arcs per node (*stated*) |
| ETB projection | entering objects' projected `chars` | [07](07-replacement.md) | 56 B x S/32 | 1,120 | 2,240 | 5 objects entering at once a seat (CR 614.12; *stated*) |
| legal list | action codes and tag | [04](04-control-stack.md) | 4 B x 1,024 + 16 B | 4,112 | 4,112 | `legal::LIST` |
| loop-check ranks | timestamp ranks for the masked fingerprint | [04](04-control-stack.md) | 4 B x (S + S/4) | 3,200 | 6,400 | objects and stack (CR 733.4) |
| payload staging | shuffle orders, multi-object lists | [03](03-events-journal.md) | 2 B x S | 1,280 | 2,560 | a list of every object |
| staged batch | batch phase 1: proposed and replaced rows before any write | [03](03-events-journal.md) | 16 B x S/2 | 5,120 | 10,240 | the reshuffle's 60 moves a seat fit |
| LKI copies | batch phase 2: pre-batch `ChEntry` of each departing member | [03](03-events-journal.md), [08](08-triggers.md) | 56 B x S/8 | 4,480 | 8,960 | worst case: 20 a seat, the wipe's 10 departures twice over (CR 603.10a) |
| look-back matches | batch phase 2: entry, member and LKI index per match | [08](08-triggers.md) | 8 B x S/4 | 1,280 | 2,560 | worst case: one per pending row, 40 a seat |
| zeta tables | Hall test over 64 subsets: four attribute bins and the demand table | [05](05-cast-resolve.md) | 5 x 64 x 2 B | 640 | 640 | 6 cost attributes, 64 subsets |
| replacement batch rows | the staged rows and applied sets of one replacement batch | [07](07-replacement.md) | 16 B x 768 + 40 B x 768 | 43,008 | 43,008 | `MAX_ROWS` (#6576: 256 tokens with a counter each stage 512 rows) |
| **total** | | | | **194,312** | **338,832** | |

</details>

| Buffer | 4 seats | 8 seats | Against |
|---|---:|---:|---|
| store | 131,072 | 258,560 | 131,072 at four seats (100%, 0 B left; the end pad holds 48 B); eight seats measured ([D17](00-decisions.md)) |
| `derived` | 105,016 | 209,656 | no target; copied by every fork |
| fork (store + `derived`) | 236,088 | 468,216 | one store-slab block ([14](14-speed-alloc.md)) |
| `Scratch` | 194,312 | 338,832 | one per thread, never forked |

<a id="bookkeeping-worst-cases"></a>**Bookkeeping worst cases.** The design case is a
Commander table: each seat has a 99-card deck and a commander, 39 cards in the
library, 10 in hand, 50 in the graveyard. Each count below is per seat, so the
eight-seat store holds the same case at eight seats. Record costs are measured
in `tests/store_worst_cases.rs`: a zone move journals 104 B (the slot 72, the
segment edit 16, the timestamp 16), a draw 120 B (the move and the tally 16), a
99-card shuffle 3,208 B (32 B a card and 40 B for the generator). A `TriggerPend`
row journals 64 B holding one image and 80 B holding two (the record, its free
word, and 16 B for each image row that is already live: a hold that only raises
`refs` changes nothing else in the row, so it journals that byte, not the row's
80 B); a hold that takes a free row journals the whole 80 B and the free word
(16 B). A `Full` mark (24 B) is
arithmetic until its fold lands. The wipe is measured from emitted records, not
from arithmetic: 21,984 B at four seats and 43,968 B at eight, replacing the earlier
88 B an LKI write and 80 B a `TriggerPend` row. The control stack below a mark is its 6S frame bytes in
248-byte records plus the 56-byte turn plan: 4,032 B at four seats, 7,992 B at eight.

<details>
<summary>Full numbers: byte ledger, 9 rows</summary>

| Count | Per seat | 4 seats | 8 seats | Case |
|---|---:|---:|---:|---|
| slots S | 160 | 640 | 1,280 | 100 cards, 40 triggered abilities on the stack (a wipe of 10 permanents with four death triggers each; `PushAbility` takes a slot), 20 tokens, copies and emblems |
| pending rows | 40 | 215 | 320 | the wipe: 10 permanents, four death triggers each (its own and three that watch every death, CR 603.10a), is 160 at four seats; the 55 more are for one event of a large game (#6576) |
| LKI rows 3S/20 | 24 | 96 | 192 | the wipe's 10 departures, 8 delayed records naming a departed object, 6 stack objects whose source has left (CR 608.2h). A row is one departure's image and every holder naming it shares it by reference count, so the sizing wipe (40 departures, four watchers a seat that also die: 144 pending records, each naming its departed object) takes 40 rows, one per departure, not one per reference (`trigger_wipe4`) |
| look-back matches S/4 | 40 | 160 | 320 | one per pending row |
| LKI copies S/8 | 20 | 80 | 160 | the wipe's 10 departures, and 10 more for a batch that also moves graveyard cards |
| `TriggerOrder` frame | | 336 B | 656 B | a u16 index per pending row ([04](04-control-stack.md)) |
| undo mark buffer | 10,288 B | 45,504 B | 90,624 B | the mass reshuffle: each seat shuffles hand and graveyard into its library and draws seven (60 moves, one shuffle, 7 draws), plus the spell's move and LKI (192 B), the control stack below the mark and four `Full` marks (96 B): 45,472 B and 90,584 B, with the 8-byte cursor rounded up to a line |
| board wipe under one mark | | 26,016 B | 51,960 B | measured: 10 deaths a seat, 40 `TriggerPend` rows a seat (16 of 64 B, 144 of 80 B at four seats), 5 token ceases a seat: 21,984 B and 43,968 B of records plus the control stack (4,032 B, 7,992 B). Headroom under the reshuffle buffer: 19,480 B at four seats (45,496 B), 38,656 B at eight (90,616 B) |
| bucket ids | | 128 | 128 | 67 used, 5 kept words (ids 123 to 127, `repl_index` only: the source-slot set, the entry count, the commander byte; `KEPT` and its const assert in `repl_index/build.rs` guard the overlap, [15](15-everything-in.md)); the deferred kinds and their extra classes ([D24](00-decisions.md)) |

</details>

The eight-seat buffer passes 64 KB, so the buffer's cursor and the mark's
`buffer_at` are u32 (the mark grows from 16 to 24 bytes) and a frame's 4-byte
mark handle keeps the offset in 24 bits ([03](03-events-journal.md#undo-marks)).
A full slot pool stalls as `Capacity::Slots`, not `Record`.

**Ledger history.** Version 1 was 63,616 B at four seats (S = 512, LKI and
pending S/8, a 4 KB mark buffer, 64 bucket ids); it held 39 zone moves under one
mark and 64 pending triggers, which a four-seat wipe overflows.
Version 2 sizes each bookkeeping region from the worst cases above.

<details>
<summary>Full numbers: byte ledger, 11 rows</summary>

| Change | Bytes at 4 seats | Status | Why it is safe |
|---|---:|---|---|
| 1. LKI rows S/4 to S/8 (128 to 64) | -4,104 | taken in v1, then raised to 3S/20 (96) | Reference counting ([D17](00-decisions.md)) keeps only records still named; 96 holds the wipe. |
| 2. combatants and block pairs S/2 to S/4 | -2,560 at S = 512 | taken by [10](10-combat.md) | 160 attackers and 160 blocking pairs at four seats covers token swarms; the largest corpus combat is not measured yet. |
| v1 additions: reservations, LKI spill pool, sticker record, zone headers, 16-byte marks, 6S control stack, padding, turn plan | +2,900 | added (giving 63,616) | Each in its owner doc; reserved capacity below. |
| mark buffer 4 KB to 44,672 B; pending S/8 to 5S/16; LKI S/8 to 3S/16; bucket ids 64 to 128 | +44,928 | v2 at S = 512 (108,544) | The worst cases above. |
| slots 512 to 640 (S = 160N) | +15,488 | v2 | 400 cards, 160 stacked triggers, 80 tokens and copies. |
| pending 5S/16 to S/4, LKI 3S/16 to 3S/20 (160 and 96 rows at S = 640) | -2,504 | v2 | The same rows the wipe needs, now a fixed share of S. |
| mark buffer to 45,504 B, 24-byte marks, `pad_order` and padding | +904 | v2 (giving 122,432) | The control stack below the mark grew with S; the u32 cursor serves eight seats. |
| turn plan 40 to 48 B (#225) | +64 | v2 (giving 122,496) | 8 B more in the control row; at eight seats the end pad absorbs it (244,032 unchanged), at four the total crosses one more line. |
| facts word 8 B x S and seat facts 16 B x N (D-ARCH1) | +5,184 | v2 (giving 127,680) | One home for per-object and per-seat facts, so a fact stops borrowing a free field of another record; the four-seat store stays under the ceiling. |
| links pool S/4 to S/2 rows (D-ARCH1) | +1,296 | v2 (giving 128,960) | The engine's own marks (exert, ring level, unearth, echo, chosen type and colour, and the per-turn class) take registered rows beside CR 607's card links, so an id stops being picked by grep; the end pad absorbs 16 B and the four-seat store stays under the ceiling. |
| `ChEntry` 48 to 56 B and LKI rows 64 to 72 B: eight subtype cells (#1994, D-CAP-1994) | +768 | v2 (giving 129,728) | A fifth subtype from a layer-4 add stalled realistic games; last known information carries all eight. `derived` grows 5,120 B, `Scratch` 5,920 B. |
| 3. mark buffer halved | -22,752 | not taken | Measured: the reshuffle needs 45,456 B; half would stall an `Undo` transition. |

</details>

The four-seat store is 131,072 B, the whole 128 KB ceiling: 0 B left, the const assert in `store.rs` and the size test hold it. The next byte a record or pool needs has to come from another one, or from the 48 B of end pad. At eight
seats it is 258,560 B, which [D17](00-decisions.md) accepts as measured.

![The undo mark buffer and the slots hold 66% of the four-seat store's 131,072 bytes.](img/01-budget.svg)

**Where the bytes go.** The size test (`crates/gx-state/tests/layout_store.rs`, `STORE_ROWS`) holds
every ledger row at its ledger size (D8). Two rows hold two thirds of the store: the mark buffer
(45,600 B, the worst case of a 99-card reshuffle under one mark) and the slots (40,960 B, one
cache line each). The rest are small pools sized by a worst case: LKI 6,928 B, the facts word 5,120 B,
ce records 4,504 B, control 3,912 B and pending 3,864 B. Of the three buffers a game owns, only the store is
exported, hashed, undone and forked; `derived` is forked but rebuilt by `verify`; `Scratch` is
neither, since nothing in it survives a decision.

**Amendments carried here.** The mark buffer is a store region, so a fork
carries an open mark ([D6](00-decisions.md)). Frames are padded to multiples of
8 bytes ([D7](00-decisions.md)); the control stack is 6 x S bytes (3,840 at four
seats, 7,680 at eight), so a large staged batch fits beside the `Sba` frame.

The `Sba` frame becomes one bitset per SBA check ([D21](00-decisions.md)):
8-byte header, 8 bytes of batch id, step and count, 24 object checks of S bits
and 6 seat checks of one byte, so 1,944 B at four seats and 3,864 B at eight.
With it an SBA pass with a choice uses 2,080 B at four seats and 4,000 B at
eight, which leaves room for a `Replace` frame;
[04](04-control-stack.md#staged-batch-capacity) counts the staged events it
holds.

<a id="reserved-capacity"></a>**Reserved capacity** ([D23](00-decisions.md),
[D24](00-decisions.md)). Every deferred rule lands in capacity reserved now, so
landing it changes no record format; [15](15-everything-in.md) names the rule
each reservation is for. The ledger above already counts them.

<details>
<summary>Full numbers: byte ledger, 6 rows</summary>

| Reservation | Where | Bytes, 4 seats | 8 seats | For ([15](15-everything-in.md)) |
|---|---|---:|---:|---|
| zone headers: ante, subgame held, extra stacks 2 to 4 (one each); Attraction deck, junkyard, scheme deck, planar deck, Contraption deck, scrapheap (one each per seat) | zone headers; numbers 64 to 68 and 16-number blocks from 80 ([03](03-events-journal.md)) | 116 | 212 | CR 407, 730, 807.5, 718, 701.51 and 701.52, 314, 311 and 901, 701.45 |
| team (seat), range (u8), hand-size modifier (i8), life modifier (i16) | seat record, 7 reserve bytes, 2 left | 0 | 0 | CR 801, 805 to 810 (teams, range), 902 (Vanguard modifiers) |
| options, planar controller, nest depth, turn markers, markers to drop | store header, 15 reserve bytes, none left (the slot mark, the live-duration counts and the damaged count took 8) | 0 | 0 | CR 801 to 807, 311, 901, 730 |
| subgame `origin` (u16) | slot reserve | 0 | 0 | CR 730.2, 730.5 |
| `ctl_base` (u4): the controller layer 2 starts from while the store controller follows a control effect (06 "Control follow") | slot reserve byte 59, 4 bits left in it | 0 | 0 | CR 110.2, 613.1b |
| sticker pool, 8 records per seat (32 at four seats, 64 at eight) and a free mask | store | 516 | 1,032 | CR 123 stickers |
| event kinds 96 to 127 | [03](03-events-journal.md)'s catalogue, a u128 kind mask | 0 | 0 | deferred mechanics' events |

</details>

![Sticker record, 16 bytes](img/15-sticker.svg)

With every reservation and padding row the four-seat store is 131,072 B:
0 B left under the 128 KB ceiling.

### Records

Every object is one 64-byte slot. Fields are ordered so that every multi-byte
field is aligned. Following [D20](00-decisions.md), the identity-coloured fields
(`card`, `face`, `owner`, `origin`, `cmdr`) are **physical**: they belong to the
card, `Shuffle` permutes them as one unit across library slots, and the seat
record's `cmd_card` names commanders by them. Every other field is
**transient**: it belongs to the object and a `ZoneMove` resets it, except the
carry fields below. A token or a copy keeps its `TOKEN` or `COPY` bit and its
`base` through every move until it ceases (D20; CR 111.7, 707.10a).
`incarnation`, `zone` and `known` belong to the slot.

![Slot record, 64 bytes](img/slot.svg)

**The slot's 14-byte reserve** ([D8](00-decisions.md)) goes to 11's face state
(6 bytes: `cast_as`, `down`, `base`), 15's subgame `origin` (2 bytes, physical),
13's commander marker `cmdr` (1 byte: bits 0-1 physical commander marker, bits
2-5 transient battle protector seat + 1 for CR 310.9, bits 6-7 reserve),
`ctl_base` (1 byte: bits 0-3 controller base, bits 4-5 Class level, bit 6 Case
solved, bit 7 reserve), and the attach chain (4 bytes: `attach_head`,
`attach_next`, CR 701.3). No whole byte stays in reserve: 2 bits in `cmdr` and
1 in `ctl_base`.

<details>
<summary>Full numbers: records, 6 rows</summary>

| Asked by | Bytes | Answer | Reason |
|---|---:|---|---|
| [11](11-copy-faces.md) face state | 6 | yes | Canonical, per slot, reset by the same `ZoneMove` fold as the slot; a side array of S x 6 bytes would cost a second cache line per move. |
| [15](15-everything-in.md) subgame origin | 2 | yes | Physical (D20): the outer game's slot a card came from must survive `Shuffle` and every zone move inside the subgame (CR 730.2, 730.5). |
| [13](13-multiplayer.md) commander marker `cmdr` | 2 bits | yes | Physical (D20): 903.3d asks about the card in any zone, and a status bit resets on a zone move. |
| attach chain (`attach_head`, `attach_next`) | 4 | yes | The reverse of `attached`: a host that changes re-tests only its own attachments (704.5m to 704.5p), and a game with none pays nothing, where the alternative is a battlefield scan per changed slot. Keyed by slot, not object, so it outlives the host's move; the `Attach`, `Unattach` and `ZoneMove` folds journal both directions, so undo keeps them equal. |
| [10](10-combat.md) combat row index | 2 | no | 10 finds a slot's row by scanning a few dozen live rows and its role from the `attacking` and `blocking` status bits. A back-index would duplicate state that `verify` and undo must keep equal, for a scan that is already cheap. |
| [06](06-layers.md) keyword-counter stamps | 8 to 20 | no | Keyword counters are rare. Every keyword counter goes to the counter spill pool, whose 12-byte cell carries a stamp, so the slot keeps its three inline cells at 4 bytes each. |

</details>

When an object leaves a zone, its characteristics are copied into an LKI record
so that effects and triggers can look back (CR 608.2h, 603.10). The copy is
taken in batch phase 2 from the pre-batch `chars`; any spill entries it names
are copied into the store's LKI spill pool ([06](06-layers.md)), so the record
never points into `derived` ([D17](00-decisions.md)).

![LKI record, 72 bytes](img/lki.svg)

<a id="store-header"></a>The store header is the store's first line. Turn
number and step live in 04's `Turn` and `Step` frames, not here. The end of a
game is state, not inference: `GameOver` (CR 104.2) sets the seat fields'
`game_over` flag and its `winners` seat mask (empty on a draw, CR 104.4a), and
`Restart` (CR 727) clears them; both are the `GAME` facet. `format` (byte 6)
is read by every view, so a change to it dirties all facets.
Bytes 58 to 61 are `ce_clock` and `ce_watch`, the live `ce` records whose
duration ends only at a named point and those tested at every check
([06](06-layers.md)); `CeAdd` and `CeEnd` keep them, rollback restores them
with the header, and a blob decode recomputes them from the records.
Bytes 62 and 63 are `damaged`, the permanents with marked damage or the
deathtouch mark (CR 514.2, 702.2b): the damage folds and every move off the
battlefield keep it, `PushSpell` of a damaged permanent included (CR 400.7,
601.2a), and cleanup walks the battlefield only when it is not zero. The
header has no reserve left. `verify` maps every header byte to its
facet, and `verify::CeCounts` and `verify::Damaged` recount the three
against the records and the slots.

![Store header, 64 bytes](img/01-header.svg)

<a id="seat-record"></a>One seat record per seat; the commander damage matrix
follows the N records.

![Seat record, 96 bytes](img/01-seat.svg)

<a id="facts-word"></a>**Facts word and seat facts** (D-ARCH1). A per-object fact of 8 bits or
less that lasts as long as its object has one home, the facts word: 8 bytes a
slot (`facts[slot]`, layout `layouts/01-slot-facts.toml`), little-endian, written
by `Designate` and `Undesignate`, and by the trigger-record fold for the
`MARK_SRC` hint (08 "Lifetimes"). A per-seat fact for the whole game has
one home too, the seat facts record: 16 bytes a seat
(`layouts/01-seat-facts.toml`). The registry, `gx-state::facts`, is the only
allocator of fields and designation ids; it is where a new fact is added, and a
fact is never given a second meaning in an existing field. Its lists `FREE` (bits of
the word) and `SEAT_RESERVE` (bytes of the record) name what no fact has yet, and
`NO_ID` the bits of the word that the move itself writes, which have no id;
`facts_registry.rs` checks that each bit and byte is given once or free.

The rule for placing a fact, first match wins (rows 2 and 4 of the design; the
other rows are the choice pool, the links pool, this-turn tallies, another
record's reserve bytes and a derived view):

| # | The fact is ... | Home | How it is allocated and written |
|---|---|---|---|
| 2 | a per-object fact of at most 8 bits that lasts as long as the object (on the stack only, carried from stack to battlefield, or until it leaves its zone) | the facts word | the next free field in the word's reserve; an appended `designation` id; `Designate` / `Undesignate`; the layout says whether a stack-to-battlefield move keeps it |
| 4 | per seat and for the whole game, or for one turn of the seat (`ctl_by`, id 51: seat + 1 of the player who controls the seat's turn, 0 none, CR 724.1; set by `turn::ended` as the seat's turn begins and cleared at the next one; owner decision 12-16 00:10Z, design-1215 #3497) | the seat facts record | the next free field (`ctl_by` took the first reserve byte, offset 14); an appended `designation` id (`Designate` with a seat) |

Never: give an existing field a second meaning by object kind or flag bit;
put a designation in slot `status` (bits 13 to 15 are engine hints); pick an id
or a bit by grepping.

Facts word, v1 (bit numbers within the 64-bit word):

<details>
<summary>Full numbers: facts word, 8 rows</summary>

| Bits | Field | Carried stack to battlefield | Contents |
|---|---|---|---|
| 0-4 | `alt` | yes | alternative cost id, 0 none |
| 5-7 | `zone` | yes | 0 put, else the cast-from zone code + 1 |
| 8-15 | `opt` | yes | bit 8 gift, 9 bargain, 10 evidence, 11 casualty, 12 offspring, 13 buyback, 14 to 15 reserve |
| 16-21 | `spent` | yes | colours of mana spent (W U B R G) and one adamant bit; bit 22 cast by its own permission as though it had flash, 23 cast by a player other than the one it entered under |
| 24-27 | `ref_seat` | yes | seat + 1 |
| 28-31 | `echo_seat` | no | echo due for seat + 1 |
| 32-47 | `desig` | no | 32 monstrous, 33 renowned, 34 suspected, 35 unearthed, 36 echo asked, 37 exhausted 0, 38 exhausted 1, 39 tribute paid, 40 door 0, 41 door 1, 42 phased indirectly with its host (CR 702.26g), 43 prepared (CR 723.3a), 44 phases in after a departed controller's turn would have begun (CR 702.26n), 45 saddled (CR 702.171b), 46 held by its base controller since their turn began, while phased out (id 55; CR 302.6, 702.26d, [06](06-layers.md#control-follow)); 47 reserve |
| 48-63 | `reserve` | no | free, carved field by field by later briefs; bit 48 `MARK_SRC`: a trigger record names this slot as its source (hint, 08; not a designation); bits 49-52 `attacked_seat`: the player this creature was declared to attack in the current combat, seat + 1 (id 45; set with the declaration, kept through a reselect and a removal from combat, cleared as the next combat begins; CR 508.7a, 506.4, [10](10-combat.md)), and on an ability on the stack the defending player it names, seat + 1 (CR 508.5, [08](08-triggers.md#algorithms)); bits 53-57 per-object this-turn history flags (ids 46-50; written by the folds of the events that make them, with no row of their own: a move onto the battlefield, a positive `DamageDealt` on its recipient and source, a declared attacker; cleared on zone move per CR 400.7 and by `TurnBegin`'s fold; in no write-set: a static whose filter reads them is re-walked as a turn-history condition is, on the seats' this-turn facts; kept in the LKI facts spill): 53 `entered_this_turn` (CR 403.4), 54 `was_dealt_damage_this_turn` (CR 120.3, 120.3d, 701.15a), 55 `attacked_this_turn` (CR 508.4, 508.6), 56 `dealt_damage_this_turn` (CR 120.2a, 120.3), 57 `activated_this_turn` (id 50, CR 700.10: an ability of the permanent was put on the stack this turn; set by `Designate` from `gx-core::control::activate` for a program that reads the `ACTIVATIONS` tally; owner decision 12-15, #4971); 58 to 60 `spliced` (id 52, CR 702.47b: a spell's splice state, `0` not asked, `1` asked with none, `1 + k` for `k` spliced cards; stack only, not carried; a copy of the spell takes it, CR 707.10); 61 to 63 `arrived` (id 53, `At::Graveyard`, CR 400.7, 404.1, 514.2: a card's graveyard arrival this turn, `0` not this turn, `1` from the battlefield, `2` from a library, `3` from any other zone, `6` milled (CR 701.17a), `7` discarded (CR 701.9a, 702.35a); set by `Designate` from `gx-core`'s act tally scan beside `DESCENDED` and cleared at turn start by a graveyard walk, both only when `Program::reads_arrivals()`; not carried, cleared on any zone move; owner decision 12-16) |

</details>

`CARRY_MASK` is bits 0 to 27. A word past `slot_high` is always 0 (`Cease` and
`PopStack` clear it), so the live-bytes fork stops at the mark. `Designate`
journals the old word under undo region `FACTS` (14); a `ZoneMove` or a
`PopStack` journals it only when it changes. A copy takes `COPY_MASK` of its
original's word (`CopyStack`, CR 707.10): `alt`, `opt` and `ref_seat`, the
choices made casting it, and the `attacked_seat` an ability names (CR 508.5), not the cast-from `zone` nor the colours `spent`,
since a copy is not cast and no mana was spent on it. Bit 48 `MARK_SRC` is
engine bookkeeping: the trigger-record fold
sets it when a record naming the slot is written, a zone move clears it (it is
not carried), and the facet report and the canonical blob mask it out. An object that leaves with a nonzero word keeps it in one entry of
the store's LKI spill pool ([06](06-layers.md)), so a trigger that resolves
after its source left reads it (CR 608.2h, [08](08-triggers.md)). Seat facts, v1 (bytes): `turns_taken` u16 at 0, `ring_bearer` u16 (slot
+ 1) at 2, `ring_level` u8 at 4, `room` u8 at 5, `dungeon` u16 at 6,
`dungeons_done` u8 at 8, `start_life` u8 at 9 (the starting life total, CR
103.4 and 119.1, set once by `GameSetup`; the byte was `reserve0`, so the
record size does not move), `experience` u16 at 10, `tickets`
u16 at 12, two reserve bytes at 14. `turns_taken` is written at each of the
seat's own turn begins (CR 500.1, by `gx-core::control::turn`) and read by the
cast restriction `Casting::OnlyAfterTurn` (CR 601.3, in
`gx-core::control::cast`).

<a id="counter-cell"></a>A slot holds three counter cells inline (kind 8,
count 24); a fourth kind, and every keyword counter, goes to the counter spill pool.

![Counter spill pool cell, 12 bytes](img/01-counter-cell.svg)

Zones are numbered seat-major: seat `s`'s library, hand and graveyard are 3s,
3s+1 and 3s+2 (3N numbers), then battlefield, stack, exile and command are 3N to
3N+3. Zone `NONE` is `0xFF`, a sentinel that means "in no zone", not a numbered
zone: a free slot, or one being created or ceasing to exist. After them the
reserved numbers of [reserved capacity](#reserved-capacity) follow, sparse as
[15](15-everything-in.md) assigns them.

Zone headers are dense: a const table `ZONE_HEADER_IDX: [u8; 256]`, built per N
at compile time, maps a zone number to its header and holds `0xFF` for an unused
number. Numbers 0 to 3N+3 map to themselves; 64 to 68 (ante, subgame held, extra
stacks 2 to 4) map to 3N+4 to 3N+8; seat `s` of the six per-seat blocks at 80 +
16b (b = 0 for the Attraction deck up to 5 for the scrapheap) maps to 3N+9 + bN
+ s.

That is 9N+9 headers, 153 at sixteen seats, so a u8 index suffices; a lookup is
one load from the program's constant data, not the store. Each header is 4
bytes: its segment's first order entry and its length.

![Zone header, 4 bytes](img/01-zone-header.svg)

The `status` bits are numbered in listing order from bit 0: tapped, flipped,
face-down, phased out (CR 110.5), token, copy, summoning sick, transformed,
attacking, blocking, revealed on top (CR 401.5), face-down in a pile
(CR 406.4) and, bit 12, the `DEATHTOUCHED` flag (CR 704.5h). Bits 13 to 15 are free.
No slot sets the transformed bit: it is the place of that status in a word a view gives,
and `gx_view::chars::is_transformed` works it out from `face` (CR 701.27h).

**Ids.** Seat counters, seat designations and tallies are numbered as below;
`gx-state::event` holds them as the `counter`, `designation` and `tally` modules.

| Field | Ids |
|---|---|
| seat counter (`AddCounters`, `RemoveCounters` with `seat` set; `SEAT_COUNTERS`) | poison 1 (CR 122.1f), rad 2 (CR 122.1i), energy 3 (CR 122.1g); 0 is an empty cell |
| seat designation (`Designate`, `Undesignate`; `DESIGNATION`) | `designations` bits: monarch 0 (CR 726), initiative 1 (CR 727), city's blessing 2 (CR 702.131), enduring story 3 (CR 702.195b), 4 to 7 free; speed 8 writes the `speed` byte (CR 702.179); `CMDR_RETURN` 9 (CR 903.9a); object designations (`seat = SEAT_NONE`): `COMMANDER` 10 (CR 903.3, `cmdr` bits 0-1), `PROTECTOR` 11 (CR 310.9, `cmdr` bits 2-5, value `seat + 1`), `MONSTROUS` 12 (facts word `desig` bit 32, CR 701.37b; cleared by any zone move) |
| tally (`history`, 64 per seat) | life gained 0, life lost 1 (`LIFE_TALLY`); cards drawn 2 (`DRAW_TALLY`); spells cast 3, commander casts 4 (`CAST_TALLY`, CR 903.8); creatures that died 5 (a seat's owned creatures put into a graveyard from the battlefield, CR 700.4, 111.7), damage taken 6 (damage dealt to the seat as a player, summed, CR 120.3a) and nonland permanents entered 7 (under the seat's control), all `TALLY`; the damage fold writes 6; gx-core's `act` writes 5 and 7 with a `Tally` row after the batch's rows, since the move fold cannot see types (D-M1P-TALLY2: 5 by the dying creature's pre-batch types, 7 by the entered permanent's types once written; a land does not count); 8 and 9 `TALLY`, permanents and creatures that left the battlefield under the seat's control (`gx-core`'s `act` writes both with a `Tally` row, `act/tally.rs`); 10 to 59 `TALLY`, the open ids the `Tally` kind writes, besides 5, 7, 8 and 9; 60 to 63 what the program keeps of earlier turns, not cleared at `TurnBegin` (`Program::history_kept`, 03; `TALLY`) |

### Algorithms

**Resolve** (every op operand that names an object): `slots[r.slot].incarnation == r.incarnation`
and `zone != NONE`. One load and one compare.

**ZoneMove** `{obj, to, pos, cause}` (16 bytes, [03](03-events-journal.md); `from` is the slot's current zone), cost about 300 instructions plus one `memmove`:

```text
; batch phase 2 (03, Event batches), before any member is emitted:
s = slot(obj)                       ; resolved, else nothing happens
if from in {battlefield, stack} or the move is watched by a trig_index entry with lki:
    scratch.lki_copy[i] = derived.chars[s]   ; pre-batch chars, pulled current once for the batch
; phase 3, the ZoneMove fold:
if scratch.lki_copy[i] taken:
    k = lki_alloc()                 ; full table = capacity stall, counted
    lki[k] = {old: obj, from, to, owner, controller, refs: 0, chars_copy: scratch.lki_copy[i]}
    lki_spill_copy(lki[k])          ; D17: spill entries copied into the store's LKI spill pool
    ; holders (stack object, pending or delayed record, CeRecord) add refs; a record still at 0 when the batch ends is freed
p = position(to, pos)               ; top, bottom, Nth from top (401.7), or owner-chosen (401.4, 404.3)
move s from segment(from) to segment(to) at p   ; one memmove of the span between, then the zone starts between the two
slots[s].incarnation += 1
reset transient fields (D20) to 110.5b defaults: status, damage, attached, counters (122.2), cast fields, face state
    except the carry fields listed for (from, to) in the carry table below
slots[s].zone = to; timestamp = next_timestamp()
known = public(to) ? ALL : (to is hand ? owner bit : 0)      ; 400.2, 402.3
lki[k].new_ref = (s, incarnation)
for f in WRITES[ZoneMove]: derived.dirty[s] |= f; derived.generation[f] += 1   ; derived, not store
```

**Carry table** (the CR 400.7 exceptions; everything else is reset):

<details>
<summary>Full numbers: algorithms, 7 rows</summary>

| Move | Carried to the new object | CR |
|---|---|---|
| stack to battlefield (permanent spell resolves) | `ce` records naming the spell are retargeted to the new ObjRef; `cast_x`, `cast_flags` kept | 400.7a to 400.7d |
| stack to battlefield (permanent spell resolves) | the facts word's bits 0 to 27 (`alt`, `zone`, `opt`, `spent`, `ref_seat`); bits 28 and up, and the word of every other move, are cleared | 400.7 |
| any to any, token or copy | the `TOKEN` and `COPY` status bits and, when either is set, `base`, until a `Cease` move frees the slot ([D20](00-decisions.md)) | 111.7, 111.8, 707.10a |
| battlefield to any | nothing else on the slot; LKI `new_ref` lets leave-zone triggers find the new object | 400.7e, 400.7f |
| any to stack by a cast the effect allowed; land played by an effect | the effect's register follows the slot to its current incarnation (`exec.rs` `follow`) | 400.7g to 400.7i |
| any to a public zone by an effect or a cost | as above, by slot incarnation | 400.7j, 400.7k |
| exile to exile; command to command; turned face down in command | a `ZoneMove` whose destination is its current zone: no segment change, incarnation bumped (every kind whose write-set holds `ZONE` bumps it, [D5](00-decisions.md)) | 400.8 to 400.10 |

</details>

**Follow** (`FOLLOW r` op, CR 400.7e to k): follows the register's slot to its current
incarnation (`exec.rs` `follow`), with no LKI scan.

**Shuffle** `{seat, new order}`: the k-1 draws are `Chance` events ([03](03-events-journal.md)); the resulting permutation is applied by swapping
the whole physical slice `(card, face, owner, cmdr, origin)` as one unit ([D20](00-decisions.md)) between the library's slots.
The order entries stay as they are, so the identities are permuted once, not twice.
Every library slot's incarnation is bumped, and its `known` becomes the empty mask
(no seat knows a library card's position after a shuffle).
Cost: 5 swaps and one `rng` draw per card, about 1,000 instructions for 60 cards.

**Determinise** (`gx-search::determinise`, for seat d): collect slots in hidden
zones whose `known` lacks d; per owner, sample a permutation of their `card`/`face`
values (or draws from a card-pool prior); write them back; mark those slots'
`CHARS_BASE` dirty. O(hidden slots); nothing else in the store changes.

<a id="slot-high-water-mark"></a>**Slot high-water mark** (header `slot_high`, u16).
One past the highest slot allocated this game. The allocation fold
(`Parts::move_slot`, a move out of `NONE`: `Create` and `PushAbility`) raises
it when the slot is at or past it; nothing else writes it, and freeing a slot
(`Cease`, a stack object leaving) never lowers it. `emit` journals its two
bytes with the move, so rollback restores it, and the blob carries it with the
header. The lowest free slot is always at or below it, so a new object reuses a
freed slot before it raises the mark.

- **Invariant.** Every slot at or past the mark holds `ZERO`'s free slot, byte
  for byte. A load refuses a blob with a live slot at or past it.
- **`derived`'s own mark** (gx-state `SLOT_HIGH`, the free view-generation
  word 14; no ledger row). One past the highest slot whose dirty mask, summary
  bits, `chars` entry or view rows were written in this `derived`. Every slot
  marking raises it, and a pull raises it to the store's mark. It only goes up
  (D11), so after a rollback lowers the store's mark it still covers the rows
  the rolled-back slots left, and they are re-tested. Every slot-indexed byte
  of `derived` at or past it is as `ZERO` left it. A new epoch zeroes the whole
  `derived` ([D11](00-decisions.md)), not only its generations.
- **What it bounds.**
  - The dirty-summary and `chars`-moves walks run to `derived`'s mark in
    64-slot words (`DerivedRegions::slot_words`), and so does `take_slots`.
  - `chars`' full R is the slots below `derived`'s mark.
  - The rebuilds that collect from live slots (`ce` statics, `trig_index`,
    `repl_index`, the `sba_cand` object sets and legend groups) and `TurnBegin`'s
    summoning-sickness walk run to the store's mark.
  - The lowest-free-slot search stops at the store's mark.
  - The fork copies slots, `chars`, slot dirty masks and summaries only up to
    the marks ([14](14-speed-alloc.md#live-fork)).
- **Cost.** One compare and, rarely, a 2-byte journal record per allocation,
  and one compare per slot marking and per pull. A game that never uses a slot
  past k pays nothing for the slots from k to S.

### Read-sets and write-sets

<details>
<summary>Full numbers: read-sets and write-sets, 7 rows</summary>

| Element | Reads (facets) | Writes (facets) |
|---|---|---|
| `ZoneMove` event | `ZONE`, `ORDER`, `chars` entry of the slot | `ZONE`, `INCARNATION`, `LKI`, `ORDER` (03); the slot reset also clears `TAPPED`, `PHASING`, `CHARS_BASE`, `COUNTERS`, `DAMAGE`, `ATTACH`, `KNOWN` (proposed for 03's write-set) |
| `ZoneMove{cause Create}` (token, emblem, card brought in) | free bitmap | as `ZoneMove`, from zone `NONE` |
| `ZoneMove{cause Cease}` (111.7) | `ZONE` | as `ZoneMove`, to zone `NONE`; `trig_index` masks this cause out |
| `Shuffle`, `LibraryOrder` events | `ORDER` | `ORDER`, `KNOWN`; `Shuffle` also `CHARS_BASE` (proposed for 03) |
| `Reveal`, `LookAt`, `Conceal` events | none | `KNOWN` |
| resolve (operand) | `INCARNATION` of one slot | none |
| `seat_view` | `ZONE`, `ORDER`, `KNOWN`, `CHARS_BASE`, `LINK` (a hidden slot's linked-ability record values are blanked, [15](15-everything-in.md)) | none |

</details>

### Incremental behaviour

![Slot life states Free, Live and Departed for tokens and emblems.](img/01-token-life.svg)

A ZoneMove dirties `WRITES[ZoneMove]` of one slot ([03](03-events-journal.md)'s
write-set, which holds the reset fields), so `chars`, its signature and every
index entry that reads that slot refresh; other slots' entries refresh only if
their read-set includes `ZONE` counts (for example "for each card in your graveyard").

### Cost and allocation

| Operation | Expected work | Allocation |
|---|---|---|
| resolve ObjRef | 1 load, 1 compare | none |
| ZoneMove | about 300 instructions, 2 `memmove` of at most 2 KB, 1 LKI write of 64 B | none |
| Shuffle of 60 cards | about 1,000 instructions | none |
| fork | `memcpy` of store 131,072 B and derived 105,016 B (four seats) | one game slab block from `gx-alloc` pool `store_slab` (sign-off `search.fork`) |
| `UndoRec` | 8 B header + old bytes of each store field written (a ZoneMove's slot bytes plus one 8-byte segment edit, remove at one zone index and insert at another, which rollback inverts; about 130 B in all); rollback then sets the restored facets dirty in `derived` | none: the mark buffer is a store region ([D6](00-decisions.md)); overflow is a capacity stall |

### Invariants and verify

`verify` recomputes and compares, after every transition:

- Each live slot appears in exactly one segment, the one its `zone` byte names; segments tile `order` without gaps.
- The free bitmap is exactly the slots with `zone == NONE`.
- Every slot at or past the header's `slot_high` is a never-used free slot, and `derived`'s mark is at least the store's ([slot high-water mark](#slot-high-water-mark)).
- Every ObjRef stored in `targets`, `ce`, `pending`, `control` and `attached` either resolves or is one an LKI record names as `old`.
- A slot in a hidden zone has `known` consistent with the events since it entered (rebuilt from the journal under `Full`).
- `chars` entries recomputed from scratch equal the incremental ones (shared with [06](06-layers.md)).

### Failure modes

<details>
<summary>Full numbers: failure modes, 10 rows</summary>

| Case | CR | Handling |
|---|---|---|
| ObjRef to an object that changed zones | 400.7 | resolve fails; target is illegal (608.2b); the op does nothing |
| Card would go to another player's library, hand or graveyard | 400.3 | `replace` redirects the destination to the owner's zone before `emit` |
| Instant or sorcery card would enter the battlefield | 400.4a | `ZoneMove` check: the card stays in its zone; no event |
| Token in a zone other than the battlefield | 111.7, 111.8 | `ZoneMove{cause Cease}` at the next SBA check; any other move of it from there does nothing |
| LKI table full | 400.7, 608.2h | capacity stall, counted and reported; raise the const |
| Incarnation wraps at 65,536 moves of one slot | 400.7 | `verify` asserts no stored ObjRef is more than 32,768 incarnations behind; a game never reaches it in practice |
| A mana ability that only mana limits, repeated in one payment | 601.2g, 605.3a | declared, counted limit (#6666): each use writes records under the cast's undo mark, and no rule ends the repeats. While fewer than 16 KiB of the mark buffer are free (about three times the largest whole payment measured on the seeded offer boards), a payment window lists every source but an ability with no `{T}` and nothing but mana in its cost; the payer still pays or takes the cast back. Counted (`mutant::limit`, `UndoRoom`). A rest that needs more is the counted stall `Capacity::Undo` |
| More than S objects | 111.1 | capacity stall `Capacity::Slots`, counted (not `Record`) |
| A token swarm that doubles each turn under the uniform test policy | 111.1 | declared, counted limit (#1994, D-CAP-1994b): S stays 640 and the 128 KB ceiling stays, since the first step of 64 more slots alone passes that ceiling by 6,336 B; at e2cddfb21 it is 23 of 5,400 uniform games (seeds 1 to 2,700, orders 3012 and 2301, `runs/m1-soak.toml`'s decks), stopping as a slot, staging, pending, SBA-row or combatant stall; and 21 of 10,000 uniform games at b236028f (cyclic orders, seeds 1 to 2,500; 12 `Staging`, 9 `Record`); commander-policy games show 1 of 48,000 at 1e76c98a (orders `all`, seeds 1 to 2,000; `Staging`, need 1, free 0, a 54-item batch; #3217, owner decision 12-07, revisit with the M3 lists); with `hbot` at every seat over 12 precons 53 of 104,000 at 2e05325c65, 27 of them on the replacement rows, 384 then and 768 now (#6576) |
| One combat of 119 combatants needing 321 trigger matches in one phase | - | declared, counted limit beside D-CAP-1994b (#1994): the record table holds 320; the measured case is commander policy, order 0123, seed 5376 (`Record`, need 321, free 320); declared, not fixed |

</details>

## How the reference engines do it

![Bytes one fork copies: gaussian store and store with derived, dirac State, gorge object headers.](img/01-fork-bytes.svg)

gorge `Object` is 1,600 bytes and `dirac.State` 42,576 bytes (`unsafe.Sizeof` at the
pin); gorge's clone also copies each object's slices. Forge, XMage and phase.rs have no
fixed-size state to count.

![One square per gorge row over CR 400 to 408, coloured by status.](img/01-gorge-cr400.svg)

| Engine | Where | Approach | Verdict | Evidence |
|---|---|---|---|---|
| gorge | [`Game`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/state/game.go#L417), [`Object`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/state/object.go#L777), [`move`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/events/apply_zone.go#L594), [`CloneIntoDirty`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/state/game.go#L1239) | dense arena of 1,600-byte objects with a stable ObjID; `Incarnation` (battlefield boundary) and `ZoneGen` (every move) stamps; zone lists are slices; clone deep-copies every slice into shared arenas | partial | 400.7 is partial in its own coverage: delayed-trigger stamps and graveyard self-returns still compare `Incarnation`, not `ZoneGen`. Two stamps on one stable id is the cause; one incarnation on a reused slot removes the choice. Clone allocates per call ([1241](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/state/game.go#L1241)). |
| gorge (dirac) | [`maxStateBytes`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/dirac/kernel_test.go#L55) | pointer-free 42,576-byte `State`, fork pool | correct for its supported cards | The model this design takes: a byte bar enforced by test, no pointers in cold arrays. |
| Forge | [`GameAction.changeZone`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameAction.java#L207), [`Game.copyLastState`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/Game.java#L221), [`MagicStack`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/zone/MagicStack.java#L590), [`equalsWithGameTimestamp`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/card/Card.java#L6767) | each move builds a new `Card` with the same int id; identity across moves is the id plus a game timestamp; LKI copies the whole battlefield and graveyard before and after each resolution | partial | The new-object rule holds only where code compares timestamps (69 call sites use `equalsWithGameTimestamp`); comparing ids alone treats the new object as the old one. `copyLastState` is O(battlefield + graveyards) per resolution. Snapshot undo is off by default ([`EXPERIMENTAL_RESTORE_SNAPSHOT`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/Game.java#L104)). |
| XMage | [`GameState` copy constructor](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameState.java#L142), [`zoneChangeCounter`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameState.java#L107), [`MageObjectReference`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/MageObjectReference.java#L25), [`rememberLKI`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L3700) | UUID per card for the game; a `HashMap<UUID, Integer>` zone-change counter; references that care pair UUID and counter; LKI is a per-zone map of copied objects; battlefield entry builds a new `PermanentCard` ([ZonesHandler](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/ZonesHandler.java#L416)) | partial | The (UUID, counter) pair is our ObjRef, but plain UUID references remain common, and those do not see the new object rule. `copy()` deep-copies every collection, watcher and effect; `saveState` copies the whole state per bookmark ([GameStates](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameStates.java#L23)). |
| phase.rs | [`incarnation`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/game_object.rs#L1097), [`ObjectMap`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/types/object_map.rs#L87), [`lki_cache`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/types/game_state.rs#L26404), [`library_of`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/types/game_state.rs#L10039) | reused ObjectId plus a u64 incarnation bumped on every real zone move; objects are `Arc<GameObject>` in a persistent map, so clone shares every object and a write unshares one; zones are `im::Vector`; LKI is a persistent map of snapshots | correct for identity; clone cheap but allocating | Same identity scheme as ours, reached independently ([`bump_incarnation`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/game_object.rs#L3537)). Clone is O(1) but each first write after it allocates a new object, and lookups hash. |

## What we take and what we avoid

- Take phase.rs's (id, incarnation) pair, at 4 bytes instead of 12, and XMage's habit of naming the pair on every reference that crosses a move.
- Take dirac's byte bar and pointer-free rule, enforced by a size test from the first commit.
- Avoid Forge's whole-battlefield LKI copy: copy one `chars` entry per departing object.
- Avoid identity by stable id plus optional stamp (gorge, Forge, XMage): any reader that forgets the stamp is a CR 400.7 bug.
- Avoid persistent maps for fork: their cost is spread over every later write and every lookup.

## Scenarios

<details>
<summary>Full numbers: scenarios, 10 rows</summary>

| Scenario | Proves |
|---|---|
| Flicker a creature targeted by a pending ability; the ability's target is illegal | 400.7, 608.2b |
| Creature with a +1/+1 counter dies and returns; it has no counter | 122.2, 400.7 |
| "When this dies, return it to its owner's hand" finds the card in the graveyard; a second move first makes it fail | 400.7e |
| Permanent spell given an ability on the stack keeps it on the battlefield | 400.7a |
| Opponent's card that a player discarded ends in its owner's graveyard | 400.3 |
| Exiled card exiled again by another effect is a new object for the first effect's return | 400.8, 406.7 |
| Card revealed, shuffled into the library, drawn: the seat view gives no link between the two | 401.2, 400.2 |
| Token bounced to hand ceases to exist at the next SBA check; its leaves-the-battlefield trigger fires | 111.7, 111.8 |
| Fork at a decision, play 50 transitions on both copies, compare bytes | fork is two `memcpy`s (no CR id) |
| Undo 50 transitions: store bytes equal the start; `verify` rebuilds `derived` and it equals the refreshed one | undo restores the store only (no CR id) |

</details>
