# Store, identity and zones (HLD to LLD)

A game is {program, store, derived}, run with a per-thread `Scratch`. The
store is one flat, pointer-free `Copy` buffer of 63,616 bytes at four seats
(512 slots of 64 bytes plus fixed regions, 64-byte aligned) holding only canonical rules state:
what the state blob exports, what hashing covers and what undo restores
([D1](00-decisions.md)). Every view, dirty bit and generation lives in
`derived`, a second fixed pointer-free buffer (77,840 bytes) owned by `gx-view`,
so a fork is two `memcpy`s and nothing needs a destructor. This topic holds the
one byte ledger for the store, `derived` and `Scratch` ([D8](00-decisions.md));
other topics cite it. An object is a slot at one incarnation; every zone move
bumps the incarnation (CR 400.7), so a stale ObjRef fails to resolve instead of
reaching the new object. Hidden information is only the `card` and `face`
fields of slots in hidden zones plus each slot's `known` seat mask, which is
what makes determinisation and the seat view a pass over one field.
Terms: [glossary](../glossary.md).

## Rules designed here

| CR | What this topic designs | Rules doc |
|---|---|---|
| 108.3, 108.4, 109, 110.1 to 110.3, 110.5 | owner, controller, object, permanent status as store fields | [109-111](../rules/109-111-objects-permanents-tokens.md), [107-108](../rules/107-108-numbers-cards.md) |
| 111.1 to 111.8 | token slots: creation, ceasing to exist, no return | [109-111](../rules/109-111-objects-permanents-tokens.md) |
| 114 | emblem slots in the command zone | [114](../rules/114-emblems.md) |
| 122.2 | counters cleared on a zone move | [122-123](../rules/122-123-counters-stickers.md) |
| 400.1 to 400.12 | zones, public and hidden, owner redirection, order, new object rule and its exceptions | [400-408](../rules/400-408-zones.md) |
| 401 to 408 | each zone's order, visibility and piles | [400-408](../rules/400-408-zones.md) |

The `chars` entries that LKI copies are designed in [06 layers](06-layers.md);
the state blob that imports and exports the store in [12 state blob](12-state-blob.md);
the byte and instruction budgets in [14 speed and allocation](14-speed-alloc.md).

## HLD

### Context

```mermaid
flowchart LR
  subgraph state[gx-state]
    store[("store<br/>header, seats, slots,<br/>zones, LKI, pools")]
    zone["zone<br/>segments, LKI"]
    ev["emit"]
    jr["journal<br/>mark buffer"]
  end
  subgraph view[gx-view]
    dv[("derived<br/>dirty, chars, indexes")]
    sv["seat_view"]
  end
  subgraph core[gx-core]
    act["act(event)"]
  end
  subgraph edge[edge crates]
    fork["gx-search fork"]
    det["determinise"]
    blob["gx-blob"]
  end
  act --> ev --> zone --> store
  ev --> jr
  ev -->|"set dirty"| dv
  dv -->|"chars copy"| zone
  store --> sv & fork & det
  store <--> blob
```

`emit` folds each event into the store, journals it and sets dirty bits in
`derived` ([D4](00-decisions.md)); the LKI copy is the departing slot's pre-batch
`chars` entry, taken in batch phase 2. Fork, determinisation and the blob read the store
only; fork also copies `derived` ([D17](00-decisions.md)).

### Flow: one zone move

```mermaid
flowchart LR
  OP["MOVE op"] --> R{"ObjRef<br/>resolves?"}
  R -->|no| NO["nothing happens"]
  R -->|yes| P["act: probe<br/>repl_index"]
  P --> RF["Replace frame"] --> E
  P -->|"no entry"| E["emit ZoneMove"]
  E --> L[("LKI record")]
  E --> SEG["move segment,<br/>bump incarnation"]
  SEG --> D[("derived:<br/>set dirty")]
  E --> OB["observe:<br/>look-back triggers"]
  L --> OB
```

A stale incarnation makes the move do nothing (CR 400.7). `act` decides the
final event first: replacements, then owner redirection (CR 400.6, 400.3);
batch phase 2 copies the pre-batch `chars` entry of every departing member
([03](03-events-journal.md#event-batches)), so no member's LKI sees an earlier
member's effect; `emit` then writes the LKI record from that copy, moves the
slot between segments, bumps the incarnation and resets per-object fields; leaves-the-zone triggers then match
against the event and the LKI record ([D4](00-decisions.md)).

### Decisions

| Decision | Chosen | Alternatives | Why (refs) |
|---|---|---|---|
| Object identity | `ObjRef = (slot u16, incarnation u16)`; slot reused, incarnation never reset | stable id per card for the whole game (gorge, Forge, XMage), u64 incarnation (phase.rs) | One compare enforces CR 400.7; 4 bytes fit one typed register or context slot, which is how ops reach an ObjRef ([02](02-ir-program-filters.md)). gorge needs two stamps (`Incarnation` and `ZoneGen`) because its id is stable and its first stamp only moved at the battlefield boundary ([object.go](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/state/object.go#L1150)). |
| Object record | 64 bytes, one cache line, fixed | gorge's 1,600-byte `Object` plus slices | 512 x 64 = 32 KB; a ZoneMove touches one line. Characteristics are in `chars`, not here. |
| Slot count | const `S`: 512 at up to 4 seats, 1,024 at 5 to 8 | 512 always | Four 100-card decks plus tokens fit 512; eight do not. |
| Zone order | one `[u16; S]` order array cut into segments, one header per zone | linked list through the records; `Vec` per zone | Contiguous, pointer-free, `Copy`; a move is two `memmove`s of at most 2 KB; iteration is a slice. |
| Hidden information | only `card`, `face` of slots in hidden zones, with a `known` seat mask per slot | hidden zones in a separate struct; per-seat copies | Objects in a library or hand are fresh objects (CR 400.7) that hold nothing else, so determinisation rewrites one field per hidden slot. |
| Shuffle | permute `card`/`face` among the library's slots and the order segment, using `rng` | permute the order array only | Slot numbers are public. A slot seen as card X before a shuffle must not still be X after it. |
| LKI | fixed table of S/8 records in the store (64 at four seats, 128 at eight), each a `chars` copy plus `new_ref`, `cause` and a reference count | per-object snapshot (phase.rs), copy of the whole battlefield per resolution (Forge) | Copy only what leaves; CR 400.7e to j need the "new object" link, which `new_ref` gives in one hop. |
| LKI lifetime | reference count over its holders: stack objects, pending triggers and delayed triggers; the fold that drops it to zero frees the record ([D17](00-decisions.md)) | free when the stack and pending area are empty at priority (XMage [`resetLKI`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L1752)); ring overwrite | A delayed trigger naming a departed object outlives an empty stack; counting holders keeps exactly the records still named, so a small table suffices. |
| Where views live | in `derived`, a second fixed buffer owned by `gx-view`; never in the store | views inside the store | [D1](00-decisions.md): the store is exactly the canonical state, so blob export, hashing and undo never touch caches. |
| Fork | `memcpy` of the store and of `derived` (141,392 B at four seats); never `Scratch` | copy-on-write maps (phase.rs), deep object copy (gorge, Forge, XMage); store only plus a full derive | About 9,000 instructions of 32-byte moves, no allocation beyond the slab block; a full derive walks every slot's layers. [D17](00-decisions.md): fork copies `derived`; a lazy rebuild is measured at G0. |
| Undo | the journal's undo mark ([D6](00-decisions.md)): prior bytes of each store field written since the mark, in a fixed mark buffer inside the store; rollback sets the restored facets dirty so `derived` refreshes | snapshot per decision; journalling `derived` too | One rollback mechanism; `derived` is never journalled, it is recomputed from what undo dirtied. Overflow is a capacity stall. |

## LLD

### Data

The store is the canonical rules state; `derived` is everything computed from
it, owned by `gx-view`, rebuilt by `verify`, and never exported, hashed or
journalled; `Scratch` is per-thread working memory that lives within one
transition step and is never forked ([D2](00-decisions.md), [14](14-speed-alloc.md#scratch)).
A fork copies the store and `derived`: 141,392 B at four seats, 277,984 B at eight.

![store, derived and Scratch by region, at four and eight seats](img/store-map.svg)

### Byte ledger

This is the one byte ledger ([D8](00-decisions.md)). Each row's record layout
is the owner doc's TOML spec; counts scale with S (512 slots at four seats,
1,024 at eight), N is the seat count. Every pool of rows carries a free mask of
one bit per row, counted in its bytes. Exceeding any count is a capacity stall,
counted and visible to the gate.

**Alignment.** The store is `#[repr(C, align(64))]` and `derived` is 8-aligned.
Padding rows are named zero bytes in the ledger, so no byte is implicit padding.
Every region starts aligned for its widest field; the hot regions of
[14](14-speed-alloc.md#hot-region-layout) (header, seat records, slots, zone
order, zone headers, control) start on 64-byte lines, so each slot is one line.
The store total is a multiple of 64 and the `derived` total a multiple of 8.

**Store**

| Record | Holds | Owner | Size | 4 seats | 8 seats |
|---|---|---|---|---:|---:|
| header | seat fields, RNG, next timestamp, `batch_next`, day and night | [01](#store-header), seat fields [13](13-multiplayer.md) | 64 B | 64 | 64 |
| seat records | mana pool, commander part, life, `SEAT_COUNTERS`, lands played, speed | [01](#seat-record); pool [05](05-cast-resolve.md), commander [13](13-multiplayer.md) | 96 B x N | 384 | 768 |
| commander damage | `cmd_damage[victim][2 x owner + index]` | [13](13-multiplayer.md) | 1 B x N x 2N | 32 | 128 |
| padding | slots start on a 64-byte line | 01 | to 64 B | 32 | 0 |
| slots | one object each | 01 | 64 B x S | 32,768 | 65,536 |
| free bitmap | unused slots | 01 | 1 bit x S | 64 | 128 |
| zone order | zone membership, in order | 01 | 2 B x S | 1,024 | 2,048 |
| zone headers | one segment per zone, dense, through a const map from zone number: 3N + 4 in use, 6N + 5 reserved ([15](15-everything-in.md)) | 01 | 4 B x (9N + 9) | 180 | 324 |
| LKI | last known information, freed by reference count (D17) | 01 | 64 B x S/8 | 4,104 | 8,208 |
| LKI spill pool | spill entries an LKI copy owns (D17) | [06](06-layers.md) | 8 B + 16 B x S/8 | 1,032 | 2,056 |
| padding | control starts on a 64-byte line | 01 | to 64 B | 60 | 36 |
| control | 04 control header, the 40-byte turn plan (CR 500.7 to 500.11, 04 "Data") and the frame byte stack (D7) | [04](04-control-stack.md) | 16 B + 40 B + 6 B x S | 3,128 | 6,200 |
| undo mark buffer | `UndoRec`s since the open marks, mark stack of four (control header and decision record in each mark) | [03](03-events-journal.md) | 4,096 B + 4 x 16 B | 4,160 | 4,160 |
| pending | triggers waiting for the stack | [08](08-triggers.md) | 24 B x S/8 | 1,544 | 3,088 |
| delayed triggers | delayed records | [08](08-triggers.md) | 24 B x S/16 | 776 | 1,544 |
| trigger records | `last_turn`, `on_stack` bookkeeping | [08](08-triggers.md) | 8 B x S/8 | 520 | 1,040 |
| shields | prevention shields | [07](07-replacement.md) | 16 B x S/16 | 520 | 1,032 |
| ce records | effects from resolution (`CeAdd`) | [06](06-layers.md) | 28 B x S/4 | 3,600 | 7,200 |
| locked sets | members a resolution effect fixed | [06](06-layers.md) | 4 B x S/32 x 16 + mask | 1,032 | 2,056 |
| combat header | phase, seats, counts, batch, `attacked_seats` | [10](10-combat.md) | 16 B + N seat masks | 20 | 24 |
| combatants | combatant table | [10](10-combat.md) | 16 B x S/4 | 2,048 | 4,096 |
| block pairs | block-pair table | [10](10-combat.md) | 4 B x S/4 | 512 | 1,024 |
| targets pool | ObjRefs a stack object targets | [05](05-cast-resolve.md) | 4 B x S/2 | 1,056 | 2,112 |
| counter spill pool | counter kinds past three, keyword counters | [01](#counter-cell) | 12 B x S/8 | 776 | 1,552 |
| choice pool | modes, chosen values of stack objects | [05](05-cast-resolve.md) | 4 B x S/4 | 528 | 1,056 |
| linked-ability records | CR 607 values | [05](05-cast-resolve.md) | 8 B x S/4 | 1,040 | 2,080 |
| patch pool | copy exceptions | [11](11-copy-faces.md) | 24 B x S/16 | 776 | 1,544 |
| pile pool | merged and melded permanents | [11](11-copy-faces.md) | 48 B x S/32 | 776 | 1,544 |
| sticker pool | reserved: stickers on permanents (CR 123, [D24](00-decisions.md)) | [15](15-everything-in.md) | 16 B x 8N + mask | 516 | 1,032 |
| history | this-turn tallies (`Tally`) | [03](03-events-journal.md) | 2 B x 64 x N | 512 | 1,024 |
| padding | total a whole number of lines | 01 | to 64 B | 32 | 48 |
| **total** | | | | **63,616** | **122,752** |

**derived**

| Record | Holds | Owner | Size | 4 seats | 8 seats |
|---|---|---|---|---:|---:|
| dirty bits | u64 facet mask per slot and per seat | [03](03-events-journal.md) | 8 B x (S + N) | 4,128 | 8,256 |
| generations | 64 facets and 16 views, u32 | [03](03-events-journal.md) | 4 B x 80 | 320 | 320 |
| `chars` | one `ChEntry` per slot | [06](06-layers.md) | 48 B x S | 24,576 | 49,152 |
| `chars` spill | long subtype, grant and text lists | [06](06-layers.md) | 16 B x S/2 | 4,096 | 8,192 |
| `ce` entries | one layer part of one effect | [06](06-layers.md) | 32 B x S/2 | 8,192 | 16,384 |
| `ce` member sets | affected slots of an entry | [06](06-layers.md) | S bits x 32 | 2,048 | 4,096 |
| `ce` orders, pairs, `ReadIndex` | layer orders, dependency candidates, 64 facets x entry bits | [06](06-layers.md) | 2 B + 4 B + 8 B per entry | 3,584 | 7,168 |
| `repl_index` | replacement entries, buckets, u128 `kinds`, u16 `zq` | [07](07-replacement.md) | 16 B x E + E/8 + 64 x E/8 + 16 + 2 + 2 B x (S + E), E = S/4 | 4,386 | 8,754 |
| padding | next region on 8 bytes | 01 | to 8 B | 6 | 6 |
| `trig_index` | trigger entries, buckets, u128 `kinds`, u16 `zq` | [08](08-triggers.md) | as `repl_index`, E = S/2 | 7,730 | 15,442 |
| padding | next region on 8 bytes | 01 | to 8 B | 6 | 6 |
| `sba_cand` | 23 slot sets, 6 seat masks, legend groups | [09](09-sba.md) | 4 + 23 x S/8 + 6 + 4 x S/8 | 1,738 | 3,466 |
| padding | next region on 8 bytes | 01 | to 8 B | 6 | 6 |
| `mana_potential` | 32-byte header and 12 planes of 64 u16 cells per seat; source per slot | [05](05-cast-resolve.md) | 1,568 B x N + 4 B x S | 8,320 | 16,640 |
| `cast_cand` | castable and activatable candidates | [05](05-cast-resolve.md) | 32 B x S/2 | 8,192 | 16,384 |
| `seat_view` | visible and countable sets | 01 | 128 B x N | 512 | 1,024 |
| **total** | | | | **77,840** | **155,296** |

**Scratch** (per thread, sized at the largest seat count the thread runs)

| Record | Holds | Owner | Size | 4 seats | 8 seats |
|---|---|---|---|---:|---:|
| layer walk copies | working `ChEntry` per object in R, started bits | [06](06-layers.md) | 48 B x S + S/2 bits | 24,608 | 49,216 |
| walk-made entries | statics a layer-1b copy or layer-3 text change made during the walk | [06](06-layers.md) | 32 B x 64 | 2,048 | 2,048 |
| walk member sets | working member set of each effect started in the walk, up to 64 | [06](06-layers.md) | S bits x 64 | 4,096 | 8,192 |
| can't-have masks | per object in R: abilities it can't have or gain, built at layer 6 | [06](06-layers.md) | 16 B x S | 8,192 | 16,384 |
| solver nodes | min-cost flow nodes | [10](10-combat.md) | 12 B x S | 6,144 | 12,288 |
| solver arcs | min-cost flow arcs | [10](10-combat.md) | 12 B x 8S | 49,152 | 98,304 |
| ETB projection | entering objects' projected `chars` | [07](07-replacement.md) | 48 B x S/32 | 768 | 1,536 |
| legal list | action codes and tag | [04](04-control-stack.md) | 4 B x 1,024 + 16 B | 4,112 | 4,112 |
| loop-check ranks | timestamp ranks for the masked fingerprint | [04](04-control-stack.md) | 4 B x (S + S/4) | 2,560 | 5,120 |
| payload staging | shuffle orders, multi-object lists | [03](03-events-journal.md) | 2 B x S | 1,024 | 2,048 |
| staged batch | batch phase 1: proposed and replaced rows before any write | [03](03-events-journal.md) | 16 B x S/2 | 4,096 | 8,192 |
| LKI copies | batch phase 2: pre-batch `ChEntry` of each departing member | [03](03-events-journal.md), [08](08-triggers.md) | 48 B x S/8 | 3,072 | 6,144 |
| look-back matches | batch phase 2: entry, member and LKI index per match | [08](08-triggers.md) | 8 B x S/8 | 512 | 1,024 |
| zeta tables | Hall test over 64 subsets: four attribute bins and the demand table | [05](05-cast-resolve.md) | 5 x 64 x 2 B | 640 | 640 |
| **total** | | | | **111,024** | **215,248** |

| Buffer | 4 seats | 8 seats | Against |
|---|---:|---:|---|
| store | 63,616 | 122,752 | 131,072 at four seats (operator, 2026-11-29; 48.5%); eight seats measured ([D17](00-decisions.md)) |
| `derived` | 77,840 | 155,296 | no target; copied by every fork |
| fork (store + `derived`) | 141,456 | 278,048 | one store-slab block ([14](14-speed-alloc.md)) |
| `Scratch` | 111,024 | 215,248 | one per thread, never forked |

**Against 64 KB.** Summed with LKI at S/4 rows (128 at four seats, the first
cut), the four-seat store was 67,380 B, 1,844 B over 64 KB. Two cuts are taken;
the wave-3 additions (the LKI spill pool, the 16-byte sticker record, the extra zone headers, the larger undo mark) fit inside
what they freed, and the carves of [15](15-everything-in.md) and the slot's `cmdr`
bits come from reserve bytes, so they add nothing.

| Change | Bytes at 4 seats | Status | Why it is safe |
|---|---:|---|---|
| 1. LKI rows S/4 to S/8 (128 to 64) | -4,104 | taken (01 owns LKI) | Reference counting ([D17](00-decisions.md)) keeps only records still named; the `FOLLOW` scan sees under 8 live records in practice. Occupancy is reported per game. |
| 2. combatants and block pairs S/2 to S/4 (256 to 128 rows) | -2,560 | taken by [10](10-combat.md) | 128 attackers and 128 blocking pairs at four seats covers token swarms; 10's open question 2 measures the largest corpus combat at G0. |
| first reservations for [D24](00-decisions.md): 8-byte sticker pool, 4N + 1 zone headers | +328 | added (wave 2, giving 63,604) | Reserved capacity, below. |
| LKI spill pool, S/8 entries | +1,032 | added ([06](06-layers.md), D17) | A store record never points into `derived`. |
| sticker record 8 B to 16 B, 8N rows | +256 | added ([15](15-everything-in.md)) | 15's record carries owner, value and timestamp. |
| zone headers for 15's reserved zones (6N + 5, was 4N + 1) | +48 | added ([15](15-everything-in.md)) | Subgame held, extra stacks, Contraption deck and scrapheap joined the list. |
| undo mark 4 B to 16 B, four marks (control header and decision record restored by rollback) | +48 | added ([03](03-events-journal.md)) | A rolled-back cast must return its frame bytes. |
| control stack 4 x S to 6 x S (2,048 to 3,072 B; 6,144 at eight) | +1,024 | added ([04](04-control-stack.md)) | A `Sba` frame plus a `Replace` frame now holds an 86-event staged batch at four seats, not 22. |
| seat, header and slot carves; slot `cmdr` bits | 0 | carved ([15](15-everything-in.md), [13](13-multiplayer.md)) | Reserve bytes renamed in place. |
| padding rows: slots and control on lines, total a whole number of lines | +100 | added (giving 63,616) | Hot regions on 64-byte lines ([14](14-speed-alloc.md#hot-region-layout)); no packed struct. 60 B at eight seats. |
| turn plan, 40 B between the control header and the frames | +64 | added ([04](04-control-stack.md), CR 500.7 to 500.11) | 40 B and 24 B more end padding, giving 63,616. |
| 3. mark buffer 4 KB to 2 KB | -2,048 | not taken | Measured: a zone move journals 104 B (the whole 64-byte slot), so 4,088 B hold 39 moves under one mark; a 99-card shuffle takes 3,208 B. Halving it would stall an `Undo` transition sooner. |

The four-seat store is 63,616 B: 1,920 B under 64 KB, within the 128 KB ceiling (operator, 2026-11-29). At eight seats
it is 122,752 B, not the 88 KB first estimated: slots alone are 64 KB and every
S-scaled table doubles. [D17](00-decisions.md) makes the eight-seat target what
it measures; cut 3 would save 2,048 B at either seat count.

**Amendments carried here.** The mark buffer is a store region, so a fork
carries an open mark ([D6](00-decisions.md)). Frames are padded to multiples of
8 bytes ([D7](00-decisions.md)); the control stack is 6 x S bytes (3,072 at four
seats, 6,144 at eight), so a large staged batch fits beside the `Sba` frame. The `Sba` frame becomes one bitset
per SBA check ([D21](00-decisions.md)): 8-byte header, 8 bytes of batch id,
step and count, 23 object checks of S bits and 6 seat checks of one byte, so
1,496 B at four seats and 2,968 B at eight (was 528). With it an SBA pass with a choice
uses 1,632 B at four seats and 3,104 B at eight, which leaves room for a
`Replace` frame of 86 staged events at four seats and 184 at eight
([04](04-control-stack.md)).

<a id="reserved-capacity"></a>**Reserved capacity** ([D23](00-decisions.md),
[D24](00-decisions.md)). Every deferred rule lands in capacity reserved now, so
landing it changes no record format; [15](15-everything-in.md) names the rule
each reservation is for. The ledger above already counts them.

| Reservation | Where | Bytes, 4 seats | 8 seats | For ([15](15-everything-in.md)) |
|---|---|---:|---:|---|
| zone headers: ante, subgame held, extra stacks 2 to 4 (one each); Attraction deck, junkyard, scheme deck, planar deck, Contraption deck, scrapheap (one each per seat) | zone headers; numbers 64 to 68 and 16-number blocks from 80 ([03](03-events-journal.md)) | 116 | 212 | CR 407, 729, 807.5, 717, 701.51 and 701.52, 314, 311 and 901, 701.45 |
| team (seat), range (u8), hand-size modifier (i8), life modifier (i16) | seat record, 7 reserve bytes, 2 left | 0 | 0 | CR 801, 805 to 810 (teams, range), 902 (Vanguard modifiers) |
| options, planar controller, nest depth, turn markers, markers to drop | store header, 15 reserve bytes, 8 left | 0 | 0 | CR 801 to 807, 311, 901, 729 |
| subgame `origin` (u16) | slot reserve | 0 | 0 | CR 729.2, 729.5 |
| sticker pool, 8 records per seat (32 at four seats, 64 at eight) and a free mask | store | 516 | 1,032 | CR 123 stickers |
| event kinds 96 to 127 | [03](03-events-journal.md)'s catalogue, a u128 kind mask | 0 | 0 | deferred mechanics' events |

![Sticker record, 16 bytes](img/15-sticker.svg)

With every reservation and padding row the four-seat store is 63,616 B:
1,920 B under 64 KB, within the 128 KB ceiling (operator, 2026-11-29). Cut 3 above would add 2,048 B of headroom if a landing needs more.

### Records

Every object is one 64-byte slot. Fields are ordered so that every multi-byte
field is aligned. Following [D20](00-decisions.md), the identity-coloured
fields (`card`, `face`, `owner`, `origin`, `cmdr`) are **physical**: they belong
to the card, `Shuffle` permutes them as one unit across library slots, and the seat
record's `cmd_card` names commanders by them. Every other field is
**transient**: it belongs to the object and a `ZoneMove` resets it, except the
carry fields below. A token or a copy keeps its `TOKEN` or `COPY` bit and its
`base` through every move until it ceases (D20; CR 111.7, 707.10a). `incarnation`, `zone` and `known` belong to the slot.

![Slot record, 64 bytes](img/slot.svg)

**The slot's 14-byte reserve** ([D8](00-decisions.md)) goes to 11's face state
(6 bytes: `cast_as`, `down`, `base`), 15's subgame `origin` (2 bytes, physical)
and 13's commander marker `cmdr` (2 bits, physical); 5 bytes and 6 bits stay in
reserve.

| Asked by | Bytes | Answer | Reason |
|---|---:|---|---|
| [11](11-copy-faces.md) face state | 6 | yes | Canonical, per slot, reset by the same `ZoneMove` fold as the slot; a side array of S x 6 bytes would cost a second cache line per move. |
| [15](15-everything-in.md) subgame origin | 2 | yes | Physical (D20): the outer game's slot a card came from must survive `Shuffle` and every zone move inside the subgame (CR 729.2, 729.5). |
| [13](13-multiplayer.md) commander marker `cmdr` | 2 bits | yes | Physical (D20): 903.3d asks about the card in any zone, and a status bit resets on a zone move. |
| [10](10-combat.md) combat row index | 2 | no | 10 finds a slot's row by scanning a few dozen live rows and its role from the `attacking` and `blocking` status bits. A back-index would duplicate state that `verify` and undo must keep equal, for a scan that is already cheap. |
| [06](06-layers.md) keyword-counter stamps | 8 to 20 | no | Keyword counters are rare. Every keyword counter goes to the counter spill pool, whose 12-byte cell carries a stamp, so the slot keeps its three inline cells at 4 bytes each. |

When an object leaves a zone, its characteristics are copied into an LKI record
so that effects and triggers can look back (CR 608.2h, 603.10). The copy is
taken in batch phase 2 from the pre-batch `chars`; any spill entries it names
are copied into the store's LKI spill pool ([06](06-layers.md)), so the record
never points into `derived` ([D17](00-decisions.md)).

![LKI record, 64 bytes](img/lki.svg)

<a id="store-header"></a>The store header is the store's first line. Turn
number and step live in 04's `Turn` and `Step` frames, not here.

![Store header, 64 bytes](img/01-header.svg)

<a id="seat-record"></a>One seat record per seat; the commander damage matrix
follows the N records.

![Seat record, 96 bytes](img/01-seat.svg)

<a id="counter-cell"></a>A slot holds three counter cells inline (kind 8,
count 24); a fourth kind, and every keyword counter, goes to the counter spill pool.

![Counter spill pool cell, 12 bytes](img/01-counter-cell.svg)

Zones are numbered seat-major: seat `s`'s library, hand and graveyard are
3s, 3s+1 and 3s+2 (3N numbers), then battlefield, stack, exile and command are
3N to 3N+3. Zone `NONE` is `0xFF`, a sentinel that means "in no zone", not a
numbered zone: a free slot, or one being created or ceasing to exist.
After them the reserved numbers of
[reserved capacity](#reserved-capacity) follow, sparse as
[15](15-everything-in.md) assigns them. Zone headers are dense: a const table
`ZONE_HEADER_IDX: [u8; 256]`, built per N at compile time, maps a zone number to
its header and holds `0xFF` for an unused number. Numbers 0 to 3N+3 map to
themselves; 64 to 68 (ante, subgame held, extra stacks 2 to 4) map to 3N+4 to
3N+8; seat `s` of the six per-seat blocks at 80 + 16b (b = 0 for the Attraction
deck up to 5 for the scrapheap) maps to 3N+9 + bN + s. That is 9N+9 headers,
153 at sixteen seats, so a u8 index suffices; a lookup is one load from the
program's constant data, not the store. Each header is 4 bytes: its segment's
first order entry and its length.

![Zone header, 4 bytes](img/01-zone-header.svg)

The `status` bits are numbered in listing order from bit 0: tapped, flipped,
face-down, phased out (CR 110.5), token, copy, summoning sick, transformed,
attacking, blocking, revealed on top (CR 401.5), face-down in a pile
(CR 406.4) and, bit 12, the `DEATHTOUCHED` flag (CR 704.5h). Bits 13 to 15 are free.

**Ids.** Seat counters, seat designations and tallies are numbered as below;
`gx-state::event` holds them as the `counter`, `designation` and `tally` modules.

| Field | Ids |
|---|---|
| seat counter (`AddCounters`, `RemoveCounters` with `seat` set; `SEAT_COUNTERS`) | poison 1 (CR 122.1f), rad 2 (CR 122.1i), energy 3 (CR 122.1g); 0 is an empty cell |
| seat designation (`Designate`, `Undesignate`; `DESIGNATION`) | `designations` bits: monarch 0 (CR 725), initiative 1 (CR 726), city's blessing 2 (CR 702.131), 3 to 7 free; speed 8 writes the `speed` byte (CR 702.179) |
| tally (`history`, 64 per seat) | life gained 0, life lost 1 (`LIFE_TALLY`); cards drawn 2 (`DRAW_TALLY`); spells cast 3, commander casts 4 (`CAST_TALLY`, CR 903.8); 5 to 47 `TALLY`, the only ids the `Tally` kind writes; 48 to 63 `HISTORY` |

### Algorithms

**Resolve** (every op operand that names an object): `slots[r.slot].incarnation == r.incarnation`
and `zone != NONE`. One load and one compare.

**ZoneMove** `{obj, to, pos, cause}` (16 bytes, [03](03-events-journal.md); `from` is the slot's current zone), cost about 300 instructions plus two `memmove`s:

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
unlink s from segment(from)         ; memmove of the tail, then shift later zone starts
p = position(to, pos)               ; top, bottom, Nth from top (401.7), or owner-chosen (401.4, 404.3)
link s into segment(to) at p
slots[s].incarnation += 1
reset transient fields (D20) to 110.5b defaults: status, damage, attached, counters (122.2), cast fields, face state
    except the carry fields listed for (from, to) in the carry table below
slots[s].zone = to; timestamp = next_timestamp()
known = public(to) ? ALL : (to is hand ? owner bit : 0)      ; 400.2, 402.3
lki[k].new_ref = (s, incarnation)
for f in WRITES[ZoneMove]: derived.dirty[s] |= f; derived.generation[f] += 1   ; derived, not store
```

**Carry table** (the CR 400.7 exceptions; everything else is reset):

| Move | Carried to the new object | CR |
|---|---|---|
| stack to battlefield (permanent spell resolves) | `ce` records naming the spell are retargeted to the new ObjRef; `cast_x`, `cast_flags` kept | 400.7a to 400.7d |
| any to any, token or copy | the `TOKEN` and `COPY` status bits and, when either is set, `base`, until a `Cease` move frees the slot ([D20](00-decisions.md)) | 111.7, 111.8, 707.10a |
| battlefield to any | nothing else on the slot; LKI `new_ref` lets leave-zone triggers find the new object | 400.7e, 400.7f |
| any to stack by a cast the effect allowed; land played by an effect | `cause` on the LKI record lets the effect's later ops find it | 400.7g to 400.7i |
| any to a public zone by an effect or a cost | as above, by `cause` | 400.7j, 400.7k |
| exile to exile; command to command; turned face down in command | a `ZoneMove` whose destination is its current zone: no segment change, incarnation bumped (every kind whose write-set holds `ZONE` bumps it, [D5](00-decisions.md)) | 400.8 to 400.10 |

**Follow** (`FOLLOW r` op, CR 400.7e to k): find `lki[k].old == r` with `cause` equal
to the running effect's source, return `new_ref` if it still resolves. One scan of
the live LKI records (at most 128, usually under 8).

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

### Read-sets and write-sets

| Element | Reads (facets) | Writes (facets) |
|---|---|---|
| `ZoneMove` event | `ZONE`, `ORDER`, `chars` entry of the slot | `ZONE`, `INCARNATION`, `LKI`, `ORDER` (03); the slot reset also clears `TAPPED`, `PHASING`, `CHARS_BASE`, `COUNTERS`, `DAMAGE`, `ATTACH`, `KNOWN` (proposed for 03's write-set) |
| `ZoneMove{cause Create}` (token, emblem, card brought in) | free bitmap | as `ZoneMove`, from zone `NONE` |
| `ZoneMove{cause Cease}` (111.7) | `ZONE` | as `ZoneMove`, to zone `NONE`; `trig_index` masks this cause out |
| `Shuffle`, `LibraryOrder` events | `ORDER` | `ORDER`, `KNOWN`; `Shuffle` also `CHARS_BASE` (proposed for 03) |
| `Reveal`, `LookAt`, `Conceal` events | none | `KNOWN` |
| resolve (operand) | `INCARNATION` of one slot | none |
| `seat_view` | `ZONE`, `ORDER`, `KNOWN`, `CHARS_BASE`, `LINK` (a hidden slot's linked-ability record values are blanked, [15](15-everything-in.md)) | none |

### Incremental behaviour

```mermaid
stateDiagram-v2
  [*] --> Free
  Free --> Live: ZoneMove cause Create (token, emblem), or deck load at game start
  Live --> Live: ZoneMove (incarnation + 1, LKI written)
  Live --> Departed: token leaves the battlefield
  Departed --> Free: ZoneMove cause Cease at the next SBA check (111.7)
  Live --> Free: game end or the owner leaves (800.4a)
```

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
| fork | `memcpy` of store 63,616 B and derived 77,840 B (four seats) | one game slab block from `gx-alloc` pool `store_slab` (sign-off `search.fork`) |
| `UndoRec` | 8 B header + old bytes of each store field written (a ZoneMove's slot bytes plus one 8-byte segment edit, remove at one zone index and insert at another, which rollback inverts; about 130 B in all); rollback then sets the restored facets dirty in `derived` | none: the mark buffer is a store region ([D6](00-decisions.md)); overflow is a capacity stall |

### Invariants and verify

`verify` recomputes and compares, after every transition:

- Each live slot appears in exactly one segment, the one its `zone` byte names; segments tile `order` without gaps.
- The free bitmap is exactly the slots with `zone == NONE`.
- Every ObjRef stored in `targets`, `ce`, `pending`, `control` and `attached` either resolves or is one an LKI record names as `old`.
- A slot in a hidden zone has `known` consistent with the events since it entered (rebuilt from the journal under `Full`).
- `chars` entries recomputed from scratch equal the incremental ones (shared with [06](06-layers.md)).

### Failure modes

| Case | CR | Handling |
|---|---|---|
| ObjRef to an object that changed zones | 400.7 | resolve fails; target is illegal (608.2b); the op does nothing |
| Card would go to another player's library, hand or graveyard | 400.3 | `replace` redirects the destination to the owner's zone before `emit` |
| Instant or sorcery card would enter the battlefield | 400.4a | `ZoneMove` check: the card stays in its zone; no event |
| Token in a zone other than the battlefield | 111.7, 111.8 | `ZoneMove{cause Cease}` at the next SBA check; any other move of it from there does nothing |
| LKI table full | 400.7, 608.2h | capacity stall, counted and reported; raise the const |
| Incarnation wraps at 65,536 moves of one slot | 400.7 | `verify` asserts no stored ObjRef is more than 32,768 incarnations behind; a game never reaches it in practice |
| More than S objects | 111.1 | capacity stall, counted |

## How the reference engines do it

```mermaid
xychart-beta
  title "Bytes copied by one fork, four seats, 240 cards in libraries (KB)"
  x-axis ["gaussian store", "gaussian store + derived", "dirac State", "gorge Object headers only"]
  y-axis "KB" 0 --> 400
  bar [62, 134, 42, 375]
```

gorge `Object` is 1,600 bytes and `dirac.State` 42,576 bytes (`unsafe.Sizeof` at the
pin); gorge's clone also copies each object's slices. Forge, XMage and phase.rs have no
fixed-size state to count.

```mermaid
xychart-beta
  title "gorge statuses over CR 400 to 408 (87 ids, 78 rows)"
  x-axis ["follows", "partial", "not-impl", "unknown", "n/a or definition"]
  y-axis "ids" 0 --> 50
  bar [46, 9, 4, 9, 10]
```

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

## Epics and stories

| Item | Kind | Label | Done when |
|---|---|---|---|
| Store layout and ObjRef | epic | area/store | the four-seat store is under 64 KB in a size test and pointer-free in a layout test |
| `Store<N, S>` regions and size test | story | area/store | `size_of` tests pin every ledger row and the totals (store 63,616 B, derived 77,840 B at N=4; 122,752 B and 155,296 B at N=8), the padding rows and the 64-byte lines of the hot regions |
| ObjRef resolve and incarnation | story | area/store | stale-reference scenarios pass |
| zone segments, ZoneMove, carry table | story | area/zone | the CR 400.7 scenarios pass under `verify` |
| LKI table, LKI spill pool, `FOLLOW` op, reference counts over holders | story | area/zone | 400.7e to k scenarios pass; table occupancy reported per game |
| Shuffle, LibraryOrder, Reveal, LookAt, `known` mask | story | area/zone | the reveal-shuffle-draw scenario shows no link in the seat view |
| Undo journal over the store | story | area/journal | random 1,000-transition games undo back to identical bytes |
| determinise over hidden slots | story | area/search | determinised stores pass `verify`; public bytes unchanged |

## Open questions

1. Eight seats: the store measures 122,752 B, not the 88 KB [D17](00-decisions.md) expected. Accept it, or shrink the slot to 48 bytes by moving the stack fields (`stack_source`, `cast_x`, `cast_flags`, `stack_ability`, `targets_at`, `choice_at`: 14 bytes) to a stack-object side table, which would save 16 KB at eight seats?
2. Cuts 2 and 3 of the ledger: [10](10-combat.md) measures the largest corpus combat at G0 to confirm cut 2 (taken), and [03](03-events-journal.md) measures the largest cast before taking cut 3.
3. Determinisation prior: the store gives the hidden slots; who supplies the candidate card pool for a seat that has not seen an opponent's list? gorge assumes the true multiset ([determinize.go](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/state/determinize.go#L72)).
4. Settled: an LKI copy copies its spill entries into the store's LKI spill pool ([D17](00-decisions.md), [06](06-layers.md)); `derived` keeps no spill reference counts.
5. Settled: the `Replace` frame holds its staged batch inline at 16 B per event, and the control stack is 6 x S bytes, so 86 events fit beside the `Sba` frame at four seats ([04](04-control-stack.md)); G0 measures the largest batch.

## Glossary additions

- **padding row**: a byte-ledger row of named zero bytes that starts the next region aligned (a 64-byte line for a hot region) or rounds a buffer's total.
- **byte ledger**: the one table of every store, `derived` and `Scratch` record with its owner doc and bytes at four and eight seats, in 01 ([D8](00-decisions.md)).
- **physical field**, **transient field**: a slot field that belongs to the card and travels with it (`card`, `face`, `owner`, `cmdr`, `origin`), or one that belongs to the object and resets on a zone move ([D20](00-decisions.md)).
- **store header**, **seat record**: the store's first 64-byte line, and the 96-byte per-seat record.
- **counter spill pool cell**: a 12-byte counter cell with a stamp and a next link, for counter kinds past three and keyword counters.
- **segment**: the run of the store's order array that holds one zone's slots, in order.
- **carry table**: the per-move list of fields that pass to the new object under the CR 400.7 exceptions; every other field resets.
- **known mask**: a slot's u8 set of seats that know its `card` and `face` while it is in a hidden zone or face down.
- **capacity stall**: a game that hits a fixed store limit (slots, LKI records, frames); counted and reported, never silent.
- **derived**: the second fixed, pointer-free `Copy` buffer of a game, owned by `gx-view`, holding every view plus dirty bits and generations; never exported, hashed or journalled.
- `ZoneMove` causes `Create` and `Cease` (proposed to [03](03-events-journal.md)): a slot entering from, or leaving to, zone `NONE`.

## Module map additions

None. `FOLLOW` is an op in `gx-prog::op`. Event kinds are those of
[03](03-events-journal.md); this topic proposes two changes there: `ZoneMove`'s
write-set gains the facets its slot reset clears, and `Shuffle`'s gains `CHARS_BASE`
(a shuffle permutes card identity among the library's slots).
