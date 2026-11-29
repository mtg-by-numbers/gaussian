# Store, identity and zones (HLD to LLD)

A game is {program, store, derived}. The store is one flat, pointer-free `Copy`
buffer of 51,920 bytes at four seats (512 slots of 64 bytes plus fixed regions)
holding only canonical rules state: what the state blob exports, what hashing
covers and what the Undo journal restores. Every view lives in `derived`, a
second fixed pointer-free buffer of about 47 KB owned by `gx-view`, so a fork is
two `memcpy`s and nothing needs a destructor. An object is a slot at one incarnation; every
zone move bumps the incarnation (CR 400.7), so a stale ObjRef fails to resolve
instead of reaching the new object. Hidden information is only the `card` and
`face` fields of slots in hidden zones plus each slot's `known` seat mask, which
is what makes determinisation and the seat view a pass over one field.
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
  subgraph core[gx-core]
    store[(store<br/>header, seats, slots,<br/>zone order, LKI, pools)]
    zone[zone<br/>ZoneMove, Shuffle,<br/>LibraryOrder, Reveal]
    ev[event<br/>emit]
    jr[journal<br/>NoJournal, Undo, Full]
  end
  subgraph view[gx-view: derived buffer]
    dirty[dirty bits,<br/>generations]
    chars[chars]
    sv[seat_view]
  end
  subgraph edge[edge crates]
    fork[gx-search::fork<br/>memcpy store + derived]
    det[gx-search::determinise]
    blob[gx-blob]
  end
  ev --> zone --> store
  ev --> jr
  ev -->|write-set| dirty --> chars
  chars -->|copy at departure| store
  store --> sv
  store --> fork
  store --> det
  store <--> blob
```

### Flow: one zone move

```mermaid
sequenceDiagram
  autonumber
  participant Op as exec (MOVE op)
  participant Rep as replace
  participant Ev as event::emit
  participant St as store
  participant Ch as gx-view chars
  participant Tr as trigger
  Op->>St: resolve ObjRef (slot, incarnation)
  alt stale incarnation
    St-->>Op: none: the move does nothing (CR 400.7)
  end
  Op->>Rep: ZoneMove would happen (CR 400.6: event decided first)
  Rep-->>Op: final destination, owner-redirected (CR 400.3)
  Op->>Ch: read chars of the leaving object
  Op->>Ev: emit ZoneMove{obj, to, pos, cause}
  Ev->>St: write LKI record (chars copy, new_ref)
  Ev->>St: unlink from source segment, link into destination
  Ev->>St: incarnation += 1, reset per-object fields, timestamp
  Ev->>Ch: mark ZONE, INCARNATION, ORDER, LKI dirty for the slot (derived)
  Ev->>Tr: ZoneMove reaches trig_index (leaves-zone triggers read LKI)
```

### Decisions

| Decision | Chosen | Alternatives | Why (refs) |
|---|---|---|---|
| Object identity | `ObjRef = (slot u16, incarnation u16)`; slot reused, incarnation never reset | stable id per card for the whole game (gorge, Forge, XMage), u64 incarnation (phase.rs) | One compare enforces CR 400.7; 4 bytes fit in an op operand. gorge needs two stamps (`Incarnation` and `ZoneGen`) because its id is stable and its first stamp only moved at the battlefield boundary ([object.go](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/state/object.go#L1150)). |
| Object record | 64 bytes, one cache line, fixed | gorge's 1,600-byte `Object` plus slices | 512 x 64 = 32 KB; a ZoneMove touches one line. Characteristics are in `chars`, not here. |
| Slot count | const `S`: 512 at up to 4 seats, 1,024 at 5 to 8 | 512 always | Four 100-card decks plus tokens fit 512; eight do not. |
| Zone order | one `[u16; S]` order array cut into segments, one header per zone | linked list through the records; `Vec` per zone | Contiguous, pointer-free, `Copy`; a move is two `memmove`s of at most 2 KB; iteration is a slice. |
| Hidden information | only `card`, `face` of slots in hidden zones, with a `known` seat mask per slot | hidden zones in a separate struct; per-seat copies | Objects in a library or hand are fresh objects (CR 400.7) that hold nothing else, so determinisation rewrites one field per hidden slot. |
| Shuffle | permute `card`/`face` among the library's slots and the order segment, using `rng` | permute the order array only | Slot numbers are public. A slot seen as card X before a shuffle must not still be X after it. |
| LKI | fixed table of 128 records in the store, each a `chars` copy plus `new_ref` and `cause` | per-object snapshot (phase.rs), copy of the whole battlefield per resolution (Forge) | Copy only what leaves; CR 400.7e to j need the "new object" link, which `new_ref` gives in one hop. |
| LKI lifetime | freed when the stack and pending triggers are empty at a Priority frame | refcounts; ring overwrite | Every reference to LKI comes from a stack object, a pending trigger or a frame; effects that outlive that copy the values they need. |
| Where views live | in `derived`, a second fixed buffer owned by `gx-view`; never in the store | views inside the store | Spike lead decision: the store is exactly the canonical state, so blob export, hashing and undo never touch caches. |
| Fork | `memcpy` of the store and of `derived` (97 KB at four seats) | copy-on-write maps (phase.rs), deep object copy (gorge, Forge, XMage); store only plus a full derive | Two copies are a few thousand instructions, under 1% of dirac's 1,014,846 per four-seat transition; a full derive would cost more. |
| Undo | byte-level journal over store offsets, in a caller buffer; undoing an event marks its write-set facets dirty so `derived` refreshes | snapshot per decision; journalling `derived` too | `gx-core` has no `alloc`; the buffer comes from a `gx-alloc` pool. Derived data is never journalled: it is recomputed from what undo dirtied. |

## LLD

### Data

```mermaid
classDiagram
  class Store {
    header 64 B
    seats [SeatRec; N]
    slots [Slot; S]
    free [u64; S/64]
    order [u16; S]
    zone_hdr [ZoneHdr; 3N+4]
    lki [LkiRec; 128]
    targets [ObjRef; 256]
    counter_pool [CounterCell; 256]
    choice_pool [u32; 128]
    control [Frame; 32]
    ce [CeRec; 128]
    pending [PendRec; 96]
    combat [CombatRec; 64]
    history [u16; 256]
  }
  class Slot {
    incarnation u16
    card u16
    face u8
    zone u8
    owner u4, controller u4
    known u8 (seat mask)
    status u16
    timestamp u32
    damage u16
    attached ObjRef 4 B
    counters [CounterCell; 3] 12 B
    counter_spill u16
    cast_x u16
    cast_flags u16
    stack_ability u16
    stack_source ObjRef 4 B
    targets_at u16
    choice_at u16
    pile u16
    reserve 14 B (fields ordered by alignment in code)
  }
  class LkiRec {
    old ObjRef 4 B
    new_ref ObjRef 4 B
    cause ObjRef 4 B
    from_zone u8, to_zone u8
    owner u4, controller u4
    epoch u8
    chars_copy 48 B
  }
  class ZoneHdr {
    start u16
    len u16
  }
  Store "1" *-- "S" Slot
  Store "1" *-- "128" LkiRec
  Store "1" *-- "3N+4" ZoneHdr
```

`status` bits: tapped, flipped, face-down, phased-out (CR 110.5), token, copy,
summoning-sick, transformed, attacking, blocking, revealed-top (CR 401.5),
in-a-pile-face-down (CR 406.4). `CounterCell` is u32: kind 8 bits, count 24 bits.
Zones are numbered library, hand, graveyard per seat (3N), then battlefield,
stack, exile, command. Ante (CR 407) is out of scope and has no zone number.

```mermaid
xychart-beta
  title "Store bytes by region at four seats (total 51,920 of 65,536)"
  x-axis ["slots", "ce", "lki", "pending", "control", "zones", "targets", "counters", "seats", "combat", "history", "other"]
  y-axis "bytes" 0 --> 34000
  bar [32768, 3072, 8192, 1536, 1024, 1152, 1024, 1024, 528, 512, 512, 576]
```

| Region | Record | Bytes at 4 seats (S = 512) | Bytes at 8 seats (S = 1,024) |
|---|---|---|---|
| header (turn, step, active, priority, rng 32 B, next timestamp, flags) | 64 | 64 | 64 |
| seats: life i32, poison, energy, mana pool 6 x u16, lands played, max hand, flags, commander damage [u8; N] | 128 + N | 528 | 1,088 |
| slots | 64 | 32,768 | 65,536 |
| free bitmap | S / 8 | 64 | 128 |
| order + zone headers | 2 per slot, 4 per zone | 1,024 + 64 | 2,048 + 112 |
| lki | 64 | 8,192 | 8,192 |
| targets, counter pool, choice pool | 4 | 1,024 + 1,024 + 512 | 2,048 + 2,048 + 1,024 |
| control stack | 32 x 32 | 1,024 | 1,024 |
| ce records (effects created by resolution, `CeAdd`; the `ce` view orders them) | 24 | 3,072 | 3,072 |
| pending triggers | 16 | 1,536 | 2,048 |
| combat records | 8 | 512 | 1,024 |
| history (this-turn counts for "died this turn" and the like) | 2 | 512 | 512 |
| **total** | | **51,920 (50.7 KB)** | **89,968 (87.9 KB)** |

The four-seat store is 79% of the 64 KB target, leaving 13 KB for regions
the later core topics add. Eight seats miss the target: the slot table alone
is 64 KB.

`derived` is the second buffer, owned by `gx-view`, rebuilt from the store by
`verify` and never exported, hashed or journalled. Its first-cut budget (each
view's own topic refines its line):

| Derived region | Record | Bytes at 4 seats (S = 512) | Bytes at 8 seats (S = 1,024) |
|---|---|---|---|
| per-slot dirty facet bits | 8 | 4,096 | 8,192 |
| facet generations | 4 x 64 facets | 256 | 256 |
| `chars` entries with 16-byte signature ([06](06-layers.md)) | 48 | 24,576 | 49,152 |
| `ce` view: layer order, dependencies ([06](06-layers.md)) | 16 x 128 | 2,048 | 2,048 |
| `trig_index`, `repl_index`, `cast_cand` (the indexes once assumed inside the store) | | 15,360 | 30,720 |
| `sba_cand` bitsets | | 128 | 256 |
| `mana_potential` (32 colour subsets per seat) | 64 per seat | 256 | 512 |
| `seat_view` caches (visible and countable sets per seat) | 128 per seat | 512 | 1,024 |
| **derived total** | | **47,232 (46.1 KB)** | **92,160 (90.0 KB)** |
| **store + derived (one fork)** | | **99,152 (96.8 KB)** | **182,128 (177.9 KB)** |

### Algorithms

**Resolve** (every op operand that names an object): `slots[r.slot].incarnation == r.incarnation`
and `zone != NONE`. One load and one compare.

**ZoneMove** `{obj, to, pos, cause}` (16 bytes, [03](03-events-journal.md); `from` is the slot's current zone), cost about 300 instructions plus two `memmove`s:

```text
s = slot(obj)                       ; resolved, else nothing happens
if from in {battlefield, stack} or the move is watched by a trig_index entry with lki:
    k = lki_alloc()                 ; full table = capacity stall, counted
    lki[k] = {old: obj, from, to, owner, controller, chars_copy: derived.chars[s]}  ; derived refreshed first
unlink s from segment(from)         ; memmove of the tail, then shift later zone starts
p = position(to, pos)               ; top, bottom, Nth from top (401.7), or owner-chosen (401.4, 404.3)
link s into segment(to) at p
slots[s].incarnation += 1
reset slot fields to 110.5b defaults: status, damage, attached, counters (122.2), cast fields
    except the carry fields listed for (from, to) in the carry table below
slots[s].zone = to; timestamp = next_timestamp()
known = public(to) ? ALL : (to is hand ? owner bit : 0)      ; 400.2, 402.3
lki[k].new_ref = (s, incarnation)
derived.dirty[s] |= ALL_FACETS; derived.generation[ZONE] += 1   ; derived, not store
```

**Carry table** (the CR 400.7 exceptions; everything else is reset):

| Move | Carried to the new object | CR |
|---|---|---|
| stack to battlefield (permanent spell resolves) | `ce` records naming the spell are retargeted to the new ObjRef; `cast_x`, `cast_flags` kept | 400.7a to 400.7d |
| battlefield to any | nothing on the slot; LKI `new_ref` lets leave-zone triggers find the new object | 400.7e, 400.7f |
| any to stack by a cast the effect allowed; land played by an effect | `cause` on the LKI record lets the effect's later ops find it | 400.7g to 400.7i |
| any to a public zone by an effect or a cost | as above, by `cause` | 400.7j, 400.7k |
| exile to exile; command to command; turned face down in command | a `ZoneMove` whose destination is its current zone: no segment change, incarnation bumped (03: `ZoneMove` is the only kind that bumps it) | 400.8 to 400.10 |

**Follow** (`FOLLOW r` op, CR 400.7e to k): find `lki[k].old == r` with `cause` equal
to the running effect's source, return `new_ref` if it still resolves. One scan of
the live LKI records (at most 128, usually under 8).

**Shuffle** `{seat, new order}`: the k-1 draws are `Chance` events ([03](03-events-journal.md)); the resulting permutation is applied by swapping
`(card, face)` between slots as well as order entries, then `known` of each slot
becomes the empty mask (no seat knows a library card's position after a shuffle).
Cost: 3 swaps and one `rng` draw per card, about 1,000 instructions for 60 cards.

**Determinise** (`gx-search::determinise`, for seat d): collect slots in hidden
zones whose `known` lacks d; per owner, sample a permutation of their `card`/`face`
values (or draws from a card-pool prior); write them back; mark those slots'
`CHARS_BASE` dirty. O(hidden slots); nothing else in the store changes.

### Read-sets and write-sets

| Element | Reads (facets) | Writes (facets) |
|---|---|---|
| `ZoneMove` event | `ZONE`, `ORDER`, `chars` entry of the slot | `ZONE`, `INCARNATION`, `LKI`, `ORDER` (03); the slot reset also clears `TAPPED`, `PHASED`, `FACE`, `COUNTERS`, `DAMAGE`, `ATTACH`, `KNOWN` (proposed for 03's write-set) |
| `ZoneMove{cause Create}` (token, emblem, card brought in) | free bitmap | as `ZoneMove`, from zone `NONE` |
| `ZoneMove{cause Cease}` (111.7) | `ZONE` | as `ZoneMove`, to zone `NONE`; `trig_index` masks this cause out |
| `Shuffle`, `LibraryOrder` events | `ORDER` | `ORDER`, `KNOWN`; `Shuffle` also `CHARS_BASE` (proposed for 03) |
| `Reveal`, `LookAt`, `Conceal` events | none | `KNOWN` |
| resolve (operand) | `INCARNATION` of one slot | none |
| `seat_view` | `ZONE`, `ORDER`, `KNOWN`, `CHARS_BASE` | none |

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

A ZoneMove dirties every facet of one slot, so `chars`, its signature and every
index entry that reads that slot refresh; other slots' entries refresh only if
their read-set includes `ZONE` counts (for example "for each card in your graveyard").

### Cost and allocation

| Operation | Expected work | Allocation |
|---|---|---|
| resolve ObjRef | 1 load, 1 compare | none |
| ZoneMove | about 300 instructions, 2 `memmove` of at most 2 KB, 1 LKI write of 64 B | none |
| Shuffle of 60 cards | about 1,000 instructions | none |
| fork | `memcpy` of store 51,920 B and derived 47,232 B (four seats) | one game slab block from `gx-alloc` pool `store_slab` (sign-off `search.fork`) |
| Undo entry | 4 B header + old bytes of each store field written (about 24 B per ZoneMove plus the moved order ranges); undo then marks the event's write-set dirty in `derived` | caller buffer from pool `undo_ring` (sign-off `search.undo`) |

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
  bar [51, 97, 42, 375]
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
| `Store<N, S>` regions and size test | story | area/store | `size_of` tests pin store 51,920 B and derived 47,232 B at N=4 and report N=8 |
| ObjRef resolve and incarnation | story | area/store | stale-reference scenarios pass |
| zone segments, ZoneMove, carry table | story | area/zone | the CR 400.7 scenarios pass under `verify` |
| LKI table, `FOLLOW` op, lifetime sweep | story | area/zone | 400.7e to k scenarios pass; table occupancy reported per game |
| Shuffle, LibraryOrder, Reveal, LookAt, `known` mask | story | area/zone | the reveal-shuffle-draw scenario shows no link in the seat view |
| Undo journal over the store | story | area/journal | random 1,000-transition games undo back to identical bytes |
| determinise over hidden slots | story | area/search | determinised stores pass `verify`; public bytes unchanged |

## Open questions

1. Eight seats: 1,024 slots put the store at 88 KB. Accept a larger eight-seat target, or shrink the slot record to 48 bytes by moving cast fields to a stack-object side table?
2. LKI lifetime: is "stack and pending empty at Priority" safe for every delayed trigger that names a departed object, or do some need a longer-lived LKI (for example "when that creature dies this turn" naming a creature that then changed zones twice)?
3. Determinisation prior: the store gives the hidden slots; who supplies the candidate card pool for a seat that has not seen an opponent's list? gorge assumes the true multiset ([determinize.go](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/state/determinize.go#L72)).

## Glossary additions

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
