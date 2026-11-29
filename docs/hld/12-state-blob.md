# State blob and cross-engine replication (HLD to LLD)

A game from any engine is one full-information state blob plus the actions and random results after it, so a divergence re-runs from the blob before it. The blob is canonical and at most 32 KB at four seats.

<div class="stats"><div class="stat"><span class="stat-q">Blob size, at most</span><span class="stat-v">32 KB</span><span class="stat-u">four seats, uncompressed</span></div><div class="stat"><span class="stat-q">Levels</span><span class="stat-v">2</span><span class="stat-u">L0 neutral, L1 with the control stack</span></div><div class="stat"><span class="stat-q">Re-run from</span><span class="stat-v">1 blob</span><span class="stat-u">the one before the sync point</span></div><div class="stat"><span class="stat-q">Certified A</span><span class="stat-v">3</span><span class="stat-u">gaussian plus two non-family</span></div></div>

Cross-engine analysis rests on full state export: a game taken from any engine
is one **state blob** plus the **actions** and **random results** that follow
it. The blob is canonical (objects are ordered by what they are, never by an
engine's ids), full-information (every library in order, every hand, every
face-down identity) and small: at most 32 KB at four seats before compression.
It has two levels (D10): **L0** is engine-neutral state at a priority point with
no frames, exported by every reference engine; **L1** is L0 plus the canonical
control stack, exported by gaussian only, at any decision.

A divergence found at **sync point** k re-runs from blob k-1 alone, and a result
is certified A only when two non-family engines agree with gaussian.

## Rules designed here

<details>
<summary>Full numbers: rules designed here, 7 rows</summary>

| CR | What this topic designs | Rule docs that point here |
|---|---|---|
| 400.2 | public and hidden zones: what the blob carries in full and what a seat view removes | [400-408-zones.md](../rules/400-408-zones.md) |
| 401.2, 404.2, 405.1, 406.3, 408.1 | which zones have an order the rules give (library, graveyard, stack) and which are unordered (hand, battlefield, exile, command) | [400-408-zones.md](../rules/400-408-zones.md) |
| 613.7 | timestamps carried as ranks, not engine clock values; the tie-break for equal objects | [613-layers.md](../rules/613-layers.md) |
| 701.24a, 705.1, 706.1 | shuffles, coin flips and die rolls travel as explicit random results (`Shuffle` and `Chance`, [03](03-events-journal.md)) | [701-information.md](../rules/701-information.md), [705-706-coins-and-dice.md](../rules/705-706-coins-and-dice.md) |
| 117.3d, 101.4, 117.4 | the L0 sync point: a seat receiving priority, with turn order carried for APNAP and the pass counter | [116-117-special-actions-priority.md](../rules/116-117-special-actions-priority.md) |
| 601.2, 734.1 | L1: a blob taken mid-cast carries the control stack and the open undo mark | [600-601-casting.md](../rules/600-601-casting.md), [733-733-shortcuts-illegal-actions.md](../rules/733-734-shortcuts-illegal-actions.md) |
| 903.8, 903.10a | commander tax and commander damage as blob facets | [`rules/903-commander.md`](../rules/903-commander.md) |

</details>

This topic homes no rule id itself; it designs the data every other home must
be able to export and import.

## HLD

### Context

```mermaid
flowchart LR
  subgraph core[gx-state and gx-view]
    ST[(store)] --> SV[seat_view view]
    RNG["rng<br/>ChanceSource"]
  end
  subgraph blob[gx-blob]
    CAN[canon<br/>canonical order] --> COD[codec<br/>sections, bytes]
    COD --> DIF[diff<br/>facet names]
    RED[redact<br/>to seat blob]
  end
  subgraph oracle[gx-oracle]
    HG[gorge harness Go]
    HF[forge harness JVM]
    HX[xmage harness JVM]
    HP[phase harness Rust]
    DR[differ<br/>lockstep, certify]
  end
  ST -->|export| CAN
  COD -->|import| ST
  HG & HF & HX & HP -->|blob bytes| COD
  DR --> HG & HF & HX & HP
  DR --> DIF
  RNG -. random results .-> DR
  SV -. must equal .-> RED
  SCEN[gx-scenario ledger] --> DR
```

`gx-blob` knows nothing of any engine: it holds the schema, the canonical
ordering, the codec, the diff and the redaction to a seat. `gx-oracle` holds
one harness per reference engine, each a separate process that speaks one
line protocol, plus the differ that drives them in lockstep.

### Flow

```mermaid
flowchart LR
  B0[("blob 0")] --> LD["load in<br/>every engine"]
  LD --> AP["apply actions,<br/>random results"]
  subgraph each["each sync point k"]
    AP --> HS["blob hash<br/>per engine"]
    HS --> AG{"hashes agree<br/>on coverage?"}
  end
  AG -->|yes| AP
  AG -->|"no, first time"| EX[("full blobs<br/>k-1 and k")]
  EX --> DF["gx-blob diff"]
  DF --> RR["re-run from<br/>k-1"]
  RR --> EVS[("events k-1 to k")]
```

The `gx-oracle` differ drives gaussian and the three non-family harnesses in
lockstep and compares only hashes at each sync point. Full blobs are exported
only around the first disagreement, and gaussian re-runs from blob k-1 with
`verify` and the `Full` journal to name the first differing event. A harness
that cannot import a blob replays from the game's start with the same actions
and random results, which costs time but not determinism (D17).

### Decisions

<details>
<summary>Full numbers: decisions, 14 rows</summary>

| Decision | Chosen | Alternatives | Why (refs) |
|---|---|---|---|
| Object names in the blob | canonical index (CIx) from colour refinement over the object graph | engine ids; ids assigned in creation order | engine ids differ between engines and between runs; creation order differs whenever an engine creates a hidden helper object (Forge effect cards, [`GameSnapshot`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameSnapshot.java#L72)) |
| Zone order | kept for library, graveyard, stack (CR 401.2, 404.2, 405.1); sorted canonically for hand, battlefield, exile, command | keep every engine's list order | order in an unordered zone is engine noise; keeping it makes every blob differ |
| Timestamps | ranks (0..n) over objects and effects together | engine clock values | CR 613.7 needs only order; engines count timestamps differently |
| Continuous effects | only effects that a resolved spell or ability created (CR 611.2), as (source, ability ordinal, locked values, duration, layer, rank) | every effect, including those from static abilities | static-ability effects follow from the objects and are re-derived by `ce`; exporting them would compare an engine's internals |
| Randomness | explicit random results: a shuffle is the resulting order (`Shuffle`), a flip, a roll or a pick is a `Chance` value with its purpose ([03](03-events-journal.md)) | a seed | engines use different generators (Java `Random`, ChaCha20, Go `math/rand`); a seed replays alike only in one engine |
| Levels and sync point | L0 at a seat receiving priority (CR 117.3) with no choice pending, plus game start and game end; L1 at any decision, gaussian only | one level at every decision | every engine has priority; other decisions are asked in different orders and shapes ([`WaitingFor`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/types/game_state.rs#L17201), Forge `PlayerController` calls) |
| L1 contents | L0 plus the control stack: each frame's 8-byte header and inline payload ([04](04-control-stack.md)) with every object reference rewritten to a CIx, plus the open undo mark's records with their targets rewritten the same way ([03](03-events-journal.md)) | raw store bytes | a mid-cast blob must re-import into a fresh store whose slots follow CIx order, and a CR 734.1 rollback after import needs the mark |
| Hidden information | carried in full, with a known-to seat mask per hidden object | omit hidden zones | a replay needs every library order; the seat view is a redaction of the blob, not a separate export |
| Card identity | card key: Oracle name plus face index, interned in the blob's card table | set and collector number; engine card ids | Oracle name is the only identity all four engines and the front end share |
| Codec | fixed-width little-endian sections, each tagged with its facet | JSON; protobuf | fixed records make diff by facet direct and encode without allocation |
| History | a closed list of history facts the IR's conditions can read (spells cast this turn, lands played, life lost this turn, creatures died this turn, attacked this turn) | engine watchers verbatim | XMage keeps history in [`Watcher`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/watchers/Watcher.java) objects, Forge on cards; only a closed list can be compared |
| Replay between sync points | an engine-neutral intent tape ([D22](00-decisions.md)); each harness translates intents into its engine's own decisions | engine decisions verbatim; one sync point per decision | engines split one action into different decision sequences (cast stages, one creature per action or a whole-board form), so only the action's meaning is shared |
| Ties in canonical order | sort by (zone class, key, rank); ranks are never merged, and objects tied in timestamp take consecutive ranks in key order | engine timestamps; slot order; one shared rank for equal objects | two permanents that differ only in timestamp are not interchangeable (613.7: their effects apply in that order), so their relative order is kept; objects tied in both key and timestamp are interchangeable, so either rank order gives the same bytes |
| Certification | A: two of Forge, XMage, phase.rs agree with gaussian; gorge never counts alone | majority of all engines | gorge and gaussian share design lineage (family); agreement within a family proves little |

</details>

## LLD

### Data

```mermaid
classDiagram
  class Blob
  class CardTable
  class Turn
  class Seat
  class ObjectRec
  class StackRec
  class PendingRec
  class EffectRec
  class Combat
  class Knowledge
  class ControlStack
  Blob *-- CardTable
  Blob *-- Turn
  Blob "1" *-- "2..8" Seat
  Blob "1" *-- "0..S" ObjectRec
  Blob "1" *-- "0..64" StackRec
  Blob *-- PendingRec
  Blob *-- EffectRec
  Blob *-- Combat
  Blob *-- Knowledge
  Blob "1" *-- "0..1" ControlStack : L1 only
```

![Blob header, 32 bytes](img/12-blob-header.svg)

The figure's `hash` note is stale: the 128-bit hash covers the seven header fields
before it (magic to object count) and then every section (`blob_hash`,
`crates/gx-blob/src/codec.rs:374-377`; `HASHED_HEADER` is the `hash` offset, line 372).

![Blob turn record, 16 bytes](img/12-blob-turn.svg)

![Blob seat record, 152 bytes](img/12-blob-seat.svg)

![ObjectRec, 40 bytes](img/12-blob-object.svg)

![StackRec, 24 bytes](img/12-blob-stack.svg)

![PendingRec, 16 bytes](img/12-blob-pending.svg)

![EffectRec, 24 bytes](img/12-blob-effect.svg)

The card table holds each Oracle name (UTF-8, length-prefixed) with its face
index, sorted by name bytes. Combat is a list of 4-byte pairs: (attacker CIx,
target) and (blocker CIx, blocked CIx). There is no damage-assignment order: the
current CR divides a blocked creature's damage among its blockers as its
controller chooses at assignment (CR 510.1c), so nothing is ordered at
declaration. Knowledge holds, per library, its known positions; per hidden
object the mask is the ObjectRec's `known_to`. The seat record has a fixed
16-byte commander damage row, so one schema serves every seat count.

<details>
<summary>Full numbers: data, 7 rows</summary>

| Section at four seats | Records | Bytes |
|---|---|---:|
| header | 1 x 32 | 32 |
| card table | about 400 names after interning, about 10 B each | about 4,000 |
| turn | 1 x 16 | 16 |
| seats | 4 x 152 | 608 |
| objects | 400 x 40 | 16,000 |
| stack, pending, effects, combat, knowledge | a busy turn | about 3,000 |
| **total** | | **about 23,700** |

</details>

The hard bound is 32 KB at four seats and 56 KB at eight. An `ability` byte
is the ordinal of the ability in the card definition, which the IR numbers in
Oracle text order, so every engine can name it.

ObjectRec status bits (u16): tapped, flipped, face down, phased out,
transformed, summoning sick (CR 302.6), attacking, blocking, monstrous,
renowned, suspected, saddled, token, copy, LKI. The commander marker is not a
status bit: it is the record's own `cmdr` field, exported from the slot's
physical marker ([D20](00-decisions.md), [13](13-multiplayer.md)), so an import
knows which card is a commander in any zone (CR 903.3d).

### Algorithms

**Canonical order** (in `gx-blob::canon`), about 200,000 instructions for 400
objects:

```text
canon(objects):
  1. ordered zones (library, graveyard, stack): key = (zone, owner, position)
  2. other zones: key0(o) = (zone, owner, controller, card key, face, status,
     counters, damage)                      # what the object is, alone
  3. colour refinement, at most 4 rounds:
       key[r+1](o) = (key[r](o), sorted keys[r] of objects o references
                      (attached_to, copy_of, exiled-with, targets, effect sets),
                      sorted keys[r] of objects that reference o)
       stop when the partition no longer splits
  4. rank(o) = position of o in the sort of objects and effects by
     (timestamp, key[final])                # 613.7: never merged
  5. sort by (zone class, key[final], rank); ranks are distinct, so no
     tie is left to break
  6. CIx = sorted position; rewrite every reference to CIx
```

Canonical order needs no engine ids, and it keeps timestamp order (CR 613.7):
two permanents that differ only in timestamp are not interchangeable, since
effects they generate apply in that order, so the earlier always takes the lower
rank and sorts first in every engine. Rank breaks a timestamp tie by key only,
never by an engine id or slot. Objects tied in both timestamp and key are equal
in every facet and reference, so either of their consecutive ranks gives the
same bytes: gaussian stamps simultaneous tokens apart, another engine may stamp
them alike, and both export the same blob. Where the order was a decision
(613.7m), the blob carries the chosen order ([D15](00-decisions.md)) as
distinct timestamps.

```mermaid
flowchart LR
  P["step 1<br/>position in library,<br/>graveyard, stack"] --> K0["step 2<br/>key0: the record alone,<br/>plus a mark per pool row"]
  K0 --> R1["round 1"] --> R2["round 2"] --> R3["round 3"] --> R4["round 4"]
  E[("edges: attached, stack source,<br/>targets, triggers, shields,<br/>effects, attacks, LKI")]:::data -. "both directions" .-> R1 & R2 & R3 & R4
  R4 --> RK["step 4<br/>ranks by (timestamp, key)"]
  RK --> SO["step 5<br/>sort by (free, zone,<br/>position, key, rank)"]
  SO --> RW["step 6<br/>rewrite references,<br/>timestamps to ranks"]:::key
```

Built (#94): `gx-blob::canon::n4::canon(src, work, out)` (and `n8`) copies
the store into the caller's `out`, rewrites every reference there to CIx and
every timestamp to its rank, and returns a `Canonical` order; encoding `out`
through it (`Canonical::encode`) gives the canonical blob. A round adds to
each key a sum of mixed neighbour keys, a multiset hash, so no neighbour list
is sorted; a store with no edge runs no round, any other runs four. Keys are
`u64` hashes (the crate's `mix`), not dense `u16` colours: densifying would
cost a sort per round. Ranks cover objects, effects, keyword counters and
stickers, start at 1, and `next_ts` follows the last. Slots below the
high-water mark sort first (free ones after live ones, keyed by incarnation
and the stale references that name them); never-used slots keep their
places. Unordered zone segments are rewritten in CIx order. Measured: about
580,000 instructions for 400 objects at four seats (Callgrind, optimised
build, differenced over run counts), against the 200,000 above: 147,000 is
the copy of the store into `out`, about 250,000 the keys and rounds (each
`mix` folds a word byte by byte), the rest edges, sorts and the rewrite.
Writing the blob straight from the source through the permutation would
drop the copy; a one-multiply word hash would cut the keys by more than half. Not yet: an L1 store (frames or an
open undo mark) is refused, since frame payloads and undo records carry
slot references; pool row order (pending, `ce`, LKI, counter spill and the
others) is still the engine's; incarnations are not renumbered; `choices`
values are opaque.

**Intents between sync points (D22).**

```mermaid
flowchart LR
  T[("intent tape")] --> GA["gaussian<br/>adapter"]
  T --> FA["Forge harness"]
  T --> XA["XMage harness"]
  T --> PA["phase.rs harness"]
  subgraph own["each engine's decisions"]
    GA --> GD["Choose frames"]
    FA --> FD["controller calls"]
    XA --> XD["player prompts"]
    PA --> PD["WaitingFor answers"]
  end
  GD & FD & XD & PD --> SP[("L0 blob hash<br/>at next sync")]
```

An intent states what a seat does between two sync points, in CIx and Oracle
ordinals only. Each harness answers its engine's questions from the intent,
in whatever order and shape that engine asks them; a question the intent does
not settle (an engine that auto-pays) is answered by the engine and checked
at the next sync point's hash.

![IntentRec header, 8 bytes](img/12-intent.svg)

<details>
<summary>Full numbers: algorithms, 7 rows</summary>

| Intent | Carries | gaussian translation |
|---|---|---|
| pass | seat | `Priority` pass |
| play land | card CIx, face | play-land action |
| cast | card CIx, face or alternative cost, modes, X, hybrid and Phyrexian splits, targets in Oracle order, payment (mana sources by CIx and units, object legs by CIx) | `Cast` stages 601.2a to 601.2i, then the mana window |
| activate | source CIx, ability ordinal, modes, X, targets, payment | `Activate` frame |
| declare attackers | map from attacker CIx to seat, planeswalker or battle CIx, taxes paid | one `DeclareAttacker` per creature, then finish ([D16](00-decisions.md)) |
| declare blockers | map from blocker CIx to attacker CIx list | one `DeclareBlocker` per creature, then finish |
| choose | purpose (the asking rule and source CIx), answer as a CIx list, a number or an option ordinal | the `Choose` frame whose purpose matches |

</details>

A harness that cannot express an intent in its engine (an action its engine
offers no way to take) reports it untranslatable, and that engine abstains for
the game, as for an unsupported card.

- **Encode**: write each section into a caller-provided buffer of 64 KB;
  no allocation. **Decode** into a gaussian store: build the program from the
  card table through the front end (cached per card set), allocate slots in CIx
  order with incarnation 1, write facets through import events, rebuild
  `EffectRec` entries as `ce` records that point at the source ability's
  routine, then run `derive` once. An L1 blob also pushes its frames and
  reopens its undo mark, with CIx targets mapped back to slots. Import starts a
  new game epoch: every generation and `batch_next` start at zero (D11).

  Built (REVIEW-main-c078104 F33): while an undo mark is open the store
  encodes as L1 and a **mark section** follows the regions (tag one past
  the last region's, version from the mark record's shape): the buffer's
  cursor, its records up to `head`, and the four marks; nothing past
  `head` is sent, since it is zero by the buffer's invariant. A savepoint
  open at encode is refused (`OpenMark`): none is open at a decision.
  Decode checks the section (one to four marks open, no savepoint, marks
  in buffer order within `head`, every record whole) before any byte is
  written, then reopens the mark, so a CR 734.1 rollback after import gives
  blob k-1. The hash covers every header field before it (magic, schema,
  level, seats, CR edition, card table length, object count) and then the
  sections. Decode also checks, before writing, that the object count is
  the free map's, that the level is L1 exactly when frames or a mark are
  carried, that no card table is announced (none is built yet), and that
  every slot past the high-water mark is a never-used one. The order hook
  accepts the identity, or `canon`'s order for the one store `canon`
  rewrote (`ObjectOrder::rewritten` compares the slot array's address): an
  order that permutes slots without rewriting every stored reference
  (`ObjRef`s, slot indexes in attachments, zone orders and counter cells)
  would describe another game, so `canon` brings the order and the rewrite
  together. The header record's note on `hash` predates this
  and still reads "over every section".

- **Diff** (in `gx-blob::diff`): align sections by tag; align objects by a stable
  key (zone, owner, card key, position in ordered zones, else key0) and pair the
  rest greedily by fewest differing facets; print one line per differing facet:
  `COUNTERS battlefield/seat1/<card key>#0 (+1/+1): 2 vs 1 [gaussian, xmage]`.

  Built (#94): `gx-blob::diff::diff(layout, a, b, labels, work, out)` writes
  lines such as `COUNTERS battlefield/seat1/card42#0 (counters_0): 2 vs 1
  [left, right]`, naming the slot field that differs; the card key is
  `card<id>` until a blob carries a card table. Facets are those of
  `docs/hld/spec/facets.toml`. References inside slot records compare
  through the object alignment, so a CIx shifted by another object's change
  is no difference; the free map, zone order and zone headers are covered by
  the objects' zones and positions; every other section compares by bytes
  and gives one line naming its facet and first differing byte (pool
  sections are not yet aligned by row). A line that does not fit the
  buffer is counted, never written in part. It allocates nothing: the
  alignment lives in the caller's work buffer.

- **Redact** to seat s (in `gx-blob::redact`): for every object in a hidden zone
  or face down whose `known_to` lacks s, replace card, face and chosen values
  with the unknown card key and keep zone, owner, position and the public status
  bits; blank the value of every linked-ability record (CR 607) whose owning
  object is so hidden, since a hidden agenda's named card lives there (CR
  702.106b, [15](15-everything-in.md)); a library becomes its count plus the
  known positions; then re-canonicalise.

  Built: `gx-blob::redact::redact(layout, blob, seat, out)` over the blob's
  bytes, and `gx-view::seat_view` over the store (`sees`, `hidden`,
  `sees_at` per slot, `redact_slot`, `redact_slots`, `redact_links`). Both
  read only `ZONE` and `KNOWN`: no separate face-down test, since the
  `TurnFaceDown` fold narrows `known` to the controller (CR 708.5). A hidden
  object keeps zone, owner, controller, counters, damage, attachments and
  the public status bits (tapped, face down, phased out, token, copy,
  summoning sick, attacking, blocking; flipped and transformed name a face,
  so they go); its card becomes the unknown card (id 0), and its face,
  copiable values (`base`), commander marker and subgame origin are cleared.
  A mark section's saved bytes are zeroed in a seat blob (record headers
  stay): a record can hold a hidden card's prior identity, and a seat view
  is never rolled back. The library count with known positions and the re-canonicalisation are
  not built: `canon` works on a store, and a seat blob needs it over blob
  bytes (or a store decoded from the redacted blob), so the seat blob still
  carries the source's CIx. The seat view is computed on demand, not kept as a
  derived view (`seat_view::pull` stays not built).

- **Random results** use 03's `ChanceSource` (in `gx-state::rng`): `Rng` in a
  game's own play, `Tape` in replication and import, `Search` when determinising.
  A shuffle is one `Shuffle` event whose payload is the new order; a coin flip,
  die roll or random pick is one `Chance` event with its bound, value and
  purpose. Under `Tape` each draw reads the next recorded result and fails the
  transition if its kind, bound or purpose differs. Between sync points the
  differ hands every engine the same tape, with shuffle orders as CIx lists.

### Read-sets and write-sets

| Element | Reads (facets) | Writes (facets) |
|---|---|---|
| export (`canon` + `codec::encode`) | all facets; `chars` only for summoning-sick and copy status | none |
| import (`codec::decode`) | none | all facets, through import events; a new game epoch, generations from zero |
| redact | `KNOWN`, `ZONE`, `FACE_DOWN` | none (a new blob) |
| `rng` under `Tape` | the tape cursor | `RNG` and `ORDER` through `Chance` and `Shuffle` |
| differ, per sync point | blob hash only | none |

### Incremental behaviour

```mermaid
stateDiagram-v2
  [*] --> Lockstep: blob 0 loaded
  Lockstep --> Lockstep: hashes agree
  Lockstep --> Divergent: hashes differ
  Divergent --> Narrow: diff full blobs
  Narrow --> Rerun: import blob k-1
  Rerun --> Diagnosed: first event named
  Diagnosed --> [*]: scenario written
  Lockstep --> Certified: game end
  Certified --> [*]
```

Engines that import re-run from blob k-1 too; the diagnosed scenario is blob
k-1 plus the actions of k. The blob is not maintained incrementally: canonical order depends on every
object, so a blob is built from scratch at each sync point where one is
needed. In lockstep runs only the hash is built, from the same buffer.

### Cost and allocation

| Step | Work | Allocation |
|---|---|---|
| export at four seats | about 200,000 instructions for `canon`, 20,000 for encode | none: fixed arrays `[u16; S]` for keys, caller buffer |
| hash | one pass over at most 32 KB | none |
| import | front end for unseen cards (cached), then one event per facet | `alloc_scope!(blob.import)`: program build, pool `prog` |
| diff | linear in objects after the stable-key sort | `alloc_scope!(blob.diff)`: the report, pool `report` |
| harness messages | one line per action, one blob per export | `alloc_scope!(oracle.ipc)`: ring buffers, pool `ipc` |

An export costs about 220,000 instructions at four seats and runs only in
differential runs, so it never touches the play budget.

### Invariants and verify

- **Round trip**: `export(import(b)) == b` byte for byte, for every blob a
  scenario or a differential run produces.
- **Fork-blind**: `export(fork(s)) == export(s)`; slot reuse and incarnations
  never reach the blob.
- **Seat view agreement**: `redact(export(s), seat) == export_seat_view(s, seat)`,
  where the right side is built from `gx-view::seat_view`. Under `verify` this
  runs after every transition in scenario runs.
- **Replay determinism**: a replay (blob plus actions plus random results)
  run twice gives equal blobs at every sync point.

### Failure modes

<details>
<summary>Full numbers: failure modes, 7 rows</summary>

| Case | CR | Handling |
|---|---|---|
| An engine cannot export a facet (for example pending triggers) | 603.3 | its coverage mask lacks that facet; the hash for that engine skips the section; certification needs the facet covered by two engines |
| A card one engine does not support | none | that engine abstains for the whole game; the run is certified only from the others |
| Random results run out, or kind, bound or purpose differ | 701.24a, 705.1 | the transition fails with the sync point and draw index; never fall back to a seed |
| Two engines name the same rule state with different objects (Forge effect cards in the command zone) | 408.1 | the harness folds them into `EffectRec` before export |
| A face-down object whose identity an engine does not track | 708.2 | exported with the unknown card key and flagged; that facet leaves the coverage mask |
| An intent its engine cannot express | none | untranslatable: that engine abstains for the game |
| A player who has left the game | 800.4a | the seat stays in the blob with the left bit set and no objects; see [multiplayer](13-multiplayer.md) |

</details>

## How the reference engines do it

Each engine is judged on how close its existing save, snapshot or replay
comes to exporting the full state in the blob's 12 facet categories: zones
and order, status and counters and damage, attachments, stack, pending
triggers, effects from resolved abilities, turn and step and priority, mana
pools, hidden information, history, combat, commander bookkeeping.

```mermaid
xychart-beta
  title "Facet categories (of 12) the engine's existing export carries"
  x-axis ["gorge view record", "Forge GameState text", "Forge GameSnapshot", "XMage GameState", "phase.rs JSON"]
  y-axis "categories" 0 --> 12
  bar [9, 6, 10, 12, 12]
```

A bar counts the cells marked yes in the table below; partial, no and not
established count zero. Forge's `GameSnapshot` and XMage's `GameState` are
in-memory copies, not exports, which the engine table makes plain.

<details>
<summary>Full numbers: how the reference engines do it, 13 rows</summary>

| Category | gorge view record | Forge GameState text | Forge GameSnapshot | XMage GameState | phase.rs JSON |
|---|---|---|---|---|---|
| zones and order | yes | yes | yes | yes | yes |
| status, counters, damage | yes | yes | yes | yes | yes |
| attachments | not established | yes | yes | yes | yes |
| stack | yes | partial: re-cast | yes | yes | yes |
| pending triggers | yes | no | no: suppressed | yes | yes |
| effects from resolved abilities | no: derived values | no | yes | yes | yes |
| turn, step, priority | yes | yes | yes | yes | yes |
| mana pools | yes | yes | yes | yes | yes |
| hidden information | yes | partial: face-down only | yes | yes | yes |
| history | partial: four tallies | partial: lands played | partial: cast history TODO | yes | yes |
| combat | yes | yes | yes | yes | yes |
| commander bookkeeping | yes | partial: flag only | yes | yes | yes |
| **yes count** | **9** | **6** | **10** | **12** | **12** |

</details>

gorge's cells come from [`view.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/view/view.go#L111)
and [`card.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/view/card.go#L172);
Forge's text cells from [`GameState.java`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameState.java#L129),
which writes `IsCommander` but no commander damage ([line 276](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameState.java#L276)).

| Engine | Where | Approach | Verdict | Evidence |
|---|---|---|---|---|
| gorge | [`replay.Replay`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/replay/replay.go#L62), [`FirstDivergence`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/replay/replay.go#L288), [`ProduceOmniscientRecord`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/view/omniscient_record.go#L45), [`Determinize`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/state/determinize.go#L72), [`foldShuffle`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/events/apply_zone.go#L424) | replay = config plus seed plus intents, re-run through the engine; divergence named as the first differing event | partial | A replay needs the original config and decks, because genesis bypasses events (package doc, lines 5 to 14); there is no state importer. The omniscient record exports the full-information projection plus every library in order, but derived characteristics, not the effects that produce them. Shuffle events already carry the resulting order, so random results are explicit. Determinize re-deals hidden zones but cannot tell revealed cards (its own doc says so). |
| Forge | [`GameSnapshot`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameSnapshot.java#L72), [`GameState.initFromGame`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameState.java#L161), [`GameState.applyToGame`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameState.java#L582), [`Player.shuffle`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/player/Player.java#L1607) | snapshot copies a live game into another in memory; the puzzle text format writes per-player zones with card flags | partial | The snapshot copies players, phase, combat and optionally the stack, suppresses zone triggers while copying, and leaves a TODO for this-turn cast history. The text format writes life, lands played, counters and mana pool per player and per card tapped, damage, counters, attachments, face-down, attacking; it has no pending triggers and no effects from resolved spells, and it re-creates spells on the stack by casting them. Shuffles go through `PlayerController.cheatShuffle` ([line 326](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/player/PlayerController.java#L326)), a hook a harness can use to impose an order; a single coin flip calls the global generator directly ([`FlipCoinEffect` line 216](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/ability/effects/FlipCoinEffect.java#L216)). |
| XMage | [`GameState`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameState.java#L56), [`GameState.copy`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameState.java#L294), [`GameImpl.saveState`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L834), [`Copier`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/util/Copier.java), [`Library.shuffle`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/players/Library.java#L37) | the whole game is one `Serializable` object graph keyed by UUID; saved states are Java serialization | partial | The state holds every category: continuous effects, triggers, delayed triggers, raised triggers waiting, combat, watchers, zone change counters. It is complete but not neutral: a blob exporter must walk Java ability objects and UUIDs, and an importer can only load XMage's own serialized states. The shuffle is a Fisher-Yates over the global `RandomUtil`, so results are implicit in a seed. |
| phase.rs | [`GameState`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/types/game_state.rs#L23658), [`GameRng`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/types/game_state.rs#L116), [`state-codec`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/state-codec/src/lib.rs#L1), [`filter_state_for_viewer`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/visibility.rs#L1338), [`restore_game_state`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine-wasm/src/lib.rs#L4142), [`seat-reducer`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/seat-reducer/src/lib.rs#L10) | serde JSON of the whole state, with FULL and DELTA frames hashed by SHA-256; a viewer filter for seat views; restore from its own JSON | partial, closest | The JSON carries stack, combat, pending replacement, the waiting decision and the generator as seed plus word position. Its draws are typed `Placement` or `Outcome`, which is the split gaussian's random results need, but results are still drawn, not carried. The viewer filter zeroes the seed and empties the resolution stack, and the codec refuses a filtered state as authority. `seat-reducer` is lobby seating (seat kinds, deck choice), not a seat view of a game. |

## What we take and what we avoid

Take gorge's shuffle event that carries the order, extended to every random
draw. Take phase.rs's split between placement and outcome draws, and its rule
that a seat view can never be loaded as the full state. Take Forge's
controller shuffle hook as the way a harness imposes our results without
patching rules code.

Avoid exporting engine ids or internals: XMage's object graph is complete but
cannot be compared across engines, and phase.rs's JSON is complete but its
field names are its own. Avoid replays that need the original decks and seed
(gorge): a blob must stand alone.

## Scenarios

<details>
<summary>Full numbers: scenarios, 11 rows</summary>

| Scenario | Proves |
|---|---|
| Two identical tokens with different counters swap slots in a fork: equal blobs | canonical order ignores slots |
| Two tokens made by one effect, stamped apart by gaussian and alike by Forge: equal blobs | 613.7m, rank tie-break |
| Two identical creatures entering on different turns: the earlier sorts first in every engine | 613.7, rank tie-break |
| Two otherwise identical creatures, one stamped before a resolved ability-removing effect and one after: each keeps its rank relative to the effect, so the blob does not merge them | 613.7, ranks never merged |
| One cast intent (modes, X, targets, payment) replayed through gaussian, Forge and XMage: equal L0 hashes at the next priority | D22, 601.2 |
| A whole-board declare-attackers intent replayed into gaussian's one-creature-per-action frame and XMage's bulk form | D16, D22, 508.1 |
| Aura on one of two identical creatures: colour refinement separates the two | references enter canonical order |
| Shuffle with `Tape` results in gaussian and the Forge harness: equal library order | random results replay across generators |
| Four-seat game, export at every sync point, import into a fresh store, export again: equal bytes | round trip |
| Face-down creature known to its controller only: redact to each seat equals that seat's `seat_view` | seat view agreement, CR 400.2 |
| Planted bug in a counter op at transition 4,000: differ names `COUNTERS` at sync point k and replays from k-1 in under one second | differential loop |

</details>

## Epics and stories

<details>
<summary>Full numbers: epics and stories, 13 rows</summary>

| Item | Kind | Label | Done when |
|---|---|---|---|
| State blob v1 | epic | area/blob | schema, codec, canon, diff and redact pass the scenarios above |
| Schema and codec with section tags | story | area/blob | encode and decode round trip on generated stores |
| Canonical order by colour refinement | story | area/blob | fork and slot-shuffle property tests pass |
| Diff by facet | story | area/blob | every facet tag prints a named line |
| Redact and seat view agreement under `verify` | story | area/blob | scenario runs check it every transition |
| `Tape` replay of `Shuffle` and `Chance` results ([03](03-events-journal.md)) | story | area/core | gaussian replays a Forge shuffle order |
| L1 export and import: frames and the open undo mark | story | area/blob | a blob taken mid-cast round trips and rolls back after import |
| Cross-engine harnesses | epic | area/oracle | four harnesses export blobs at sync points |
| gorge harness: export from `state.Game`, import by scripted start | story | area/oracle | blob 0 round trips through gorge |
| Forge harness: export walker, shuffle hook, scripted generator | story | area/oracle | 100 two-seat games lockstep with gaussian's coverage |
| XMage harness: export walker over `GameState`, shuffle patch | story | area/oracle | same |
| phase.rs harness: export from its JSON, `Placement` and `Outcome` draws scripted | story | area/oracle | same |
| Differ and certification ledger column | story | area/oracle | the ledger shows A, B, C or none per scenario |

</details>

## Open questions

1. Certification levels below A: should B (one non-family engine agrees) count
   toward a rule's ledger status, or only A?

Settled by D17: Forge and XMage replay from game start with scripted `Chance`
and `Shuffle` results, and gain importers only if that proves too slow; a new
history fact bumps the blob's schema version.

## Glossary additions

- **intent**: an engine-neutral statement of one seat action between sync points (pass, play land, cast, activate, declare attackers, declare blockers, choose), in CIx and Oracle ordinals ([D22](00-decisions.md)).
- **intent tape**: the intents of a replay between sync points, which each harness translates into its engine's own decisions.
- **sync point**: a point where L0 blobs are compared: a seat receiving priority
  with no choice pending, the game's start and its end.
- **canonical index** (CIx): an object's position in the blob's canonical order; the only object name inside a blob.
- **card key**: Oracle name plus face index, the engine-neutral card identity in a blob's card table.
- **L0 blob**: engine-neutral state at a sync point, with no frames; every reference engine exports it.
- **L1 blob**: an L0 blob plus the canonical control stack and the open undo mark; gaussian only, at any decision.
- **coverage mask**: the facets an engine's harness can export; hashes and certification compare only covered facets.
- **harness**: the process in `gx-oracle` that runs one reference engine, loads and exports blobs, and applies actions.
- **family**: engines that share design lineage with gaussian (gorge); a family engine's agreement counts only alongside a non-family engine.
- **certified A**: gaussian's result equals that of at least two of Forge, XMage and phase.rs on their covered facets.

## Module map additions

| Crate | Module | Owns | Mechanisms |
|---|---|---|---|
| `gx-blob` | `canon` | canonical order by colour refinement, ranks | `table` |
| `gx-blob` | `redact` | blob to seat blob | `view` |
| `gx-oracle` | `harness` | process protocol shared by the four harnesses | `check` |
