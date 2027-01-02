# State blob and cross-engine replication

A game from any engine is one full-information state blob plus the actions and random results after it, so a divergence re-runs from the blob before it. The blob is canonical and at most about 123 KB at four seats (77 KB without an open mark).

Cross-engine analysis rests on full state export: a game taken from any engine
is one **state blob** plus the **actions** and **random results** that follow
it. The blob is canonical (objects are ordered by what they are, never by an
engine's ids), full-information (every library in order, every hand, every
face-down identity) and small: at most about 123 KB at four seats before compression.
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

![How the blob codec, canonical order, redaction and the harnesses fit together](img/12-blob-context.svg)

`gx-blob` knows nothing of any engine: it holds the schema, the canonical
ordering, the codec, the diff and the redaction to a seat. `gx-oracle` holds
one harness per reference engine, each a separate process that speaks one
line protocol, plus the differ that drives them in lockstep.

### Flow

![The lockstep loop: sync-point hashes, diff of full blobs, re-run](img/12-blob-lockstep.svg)

The parity system that runs today compares canonical decision traces, not blobs; its protocol,
decisions and numbers are in [Cross-engine parity](#cross-engine-parity), which wins where this
paragraph differs. The blob loop below is how a confirmed divergence is reduced. The differ drives
gaussian and the non-family harnesses in lockstep and compares only hashes at each sync point. Full blobs are exported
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
| Certification | A: two of Forge, XMage, phase.rs agree with gaussian; gorge never counts alone. B: exactly one of Forge, XMage, phase.rs agrees (gorge may agree beside it). C: only gorge agrees, or abstentions leave fewer than two engines. B and C sit in the ledger's `cert` column and never count toward a rule's status ([16](16-scenarios.md)) | majority of all engines | gorge and gaussian share design lineage (family); agreement within a family proves little |

</details>

## LLD

### Data

![The sections of a blob and their counts](img/12-blob-records.svg)

![Blob header, 32 bytes](img/12-blob-header.svg)

The figure's `hash` note is stale: the 128-bit hash covers the seven header fields
before it (magic to object count) and then every section (`blob_hash`,
`crates/gx-blob/src/codec.rs`; `HASHED_HEADER` is the `hash` offset, line 372).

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

The hard bound is 131,292 B at four seats and 258,852 B at eight, a mark section for an L1 blob mid-cast included; without it an L0 blob is at most 85,684 B at four seats and 168,124 B at eight (`StoreCodec::MAX_BYTES` and `BYTES`, when every pending trigger row is in use; 80,524 B and 160,444 B when none waits). Two sections carry the facts ([01](01-store-identity-zones.md#facts-word)): `seat_facts` after `seats`, and `facts` after `slots`, written in the slots' canonical order so a word travels with its object; the diff reads both under `DESIGNATION`. The cross-engine canonical export leaves them out until a parity brief adds the designations the other engines expose. An `ability` byte
is the ordinal of the ability in the card definition, which the IR numbers in
Oracle text order, so every engine can name it.

ObjectRec status bits (u16): tapped, flipped, face down, phased out,
transformed, summoning sick (CR 302.6), attacking, blocking, renowned,
suspected, saddled, token, copy, LKI. Monstrous is not a status bit: it lives in
the facts word's `desig` bit 32 ([01](01-store-identity-zones.md#facts-word),
CR 701.37b), and the canonical export does not carry the facts word yet. The
commander marker is not a status bit: it is the record's own `cmdr` field,
exported from the slot's physical marker ([D20](00-decisions.md),
[13](13-multiplayer.md)), so an import knows which card is a commander in any
zone (CR 903.3d).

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

![The canonical order steps: position, key0, four rounds, ranks, sort, rewrite](img/12-blob-canonical.svg)

Built (#94): `gx-blob::canon::n4::canon(src, work, out)` (and `n8`) copies
the store into the caller's `out`, rewrites every reference there to CIx and
every timestamp to its rank, and returns a `Canonical` order; encoding `out`
through it (`Canonical::encode`) gives the canonical blob. A round adds to
each key a sum of mixed neighbour keys, a multiset hash, so no neighbour list
is sorted; a store with no edge runs no round, any other runs four. Keys are
`u64` hashes (the crate's `mix`), not dense `u16` colours: densifying would
cost a sort per round. Ranks cover objects, effects, keyword counters and
stickers, start at 1, and `next_ts` follows the last. A link row that holds a
timestamp (`ACT_ONCE_GRANT`, the mark of a granted "activate only once" ability;
`ACT_ONCE_TURN_GRANT`, `ACT_COUNT_GRANT`, `ACT_TALLY_GRANT` and `ACT_TALLY_OF`, the
per-turn marks of granted "activate only once each turn" and "activate no more
than N times each turn" abilities; and `TRIG_ONCE_GRANT`, the per-turn mark of
a granted once-each-turn triggered ability, CR 113.2c, 602.5c: a place among
one effect's grants above, 13 bits of timestamp below)
has those bits rewritten to the rank of the effect or object that has them and
left out of the object's key; a row no item has names an ended grant and keeps no
bits, but for the last two, which an ability on the stack still reads (602.2): the youngest
ended grant takes the highest number, the next one the number below. Slots below the
high-water mark sort first (free ones after live ones, keyed by incarnation
and the stale references that name them); never-used slots keep their
places. Unordered zone segments are rewritten in CIx order. Measured once
(Callgrind, optimised build, differenced over run counts; its commit was not
recorded, so its figures are not kept here), it costs several times the
estimate above: most of it the copy of the store into `out` and the keys and
rounds (each `mix` folds a word byte by byte), the rest edges, sorts and the rewrite.
Writing the blob straight from the source through the permutation would
drop the copy; a one-multiply word hash would cut the keys by more than half. Not yet: an L1 store (frames or an
open undo mark) is refused, since frame payloads and undo records carry
slot references; `pending` rows are compacted into `0..n` in canonical
sorted order with one fixed free mask (`0..n` used, `n..` free), while the
other pools (`ce`, LKI, counter spill and the rest) still keep engine
order; incarnations are not renumbered in the full canonical blob (a seat's redacted copy renumbers them per slot, see Redact below). What an LKI row names in its spill
entries (attached objects, blocked attackers, a spell's targets) is renumbered and marks its objects; `choices`
values are opaque (a stack ability's departed source is an `Lki` row, whose
`attached` host is already a reference edge).

**Intents between sync points (D22).**

![How one intent tape drives each engine's own decision mechanism](img/12-blob-intent-tape.svg)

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
the game, as for an unsupported card. Until blob exporters exist for every
engine, phase-1 cross-engine parity runs refine D22 intents into sorted
canonical decisions and a sync-point projection hash ([26 policies](26-policies.md#canonical-decisions)).

- **Encode**: write each section into a caller-provided buffer of 64 KB;
  no allocation. **Decode** into a gaussian store: build the program from the
  card table through the front end (cached per card set), allocate slots in CIx
  order with incarnation 1, write facets through import events, rebuild
  effect entries as `ce` records that point at the source ability's
  routine, then run `derive` once. An L1 blob also pushes its frames and
  reopens its undo mark, with CIx targets mapped back to slots. Import starts a
  new game epoch: every generation starts at zero (D11). `batch_next` is not
  reset: decode writes the header's counter as the blob holds it, and a
  replay from the blob takes exactly the batch ids its rows name, whatever
  the counter's value ([03 "Invariants and verify"](03-events-journal.md#invariants-and-verify)), so it never
  depends on the counter starting at zero.

  Built: while an undo mark is open the store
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
  every slot past the high-water mark is a never-used one. The waiting-trigger table
  (`pending`, tag 17; #7557) is sparse: `pending_free` is no longer a
  separate section; `pending` carries the `pending_free` mask words first
  (padding bits past the last row written as zero), followed by only the
  live `Pending` rows in ascending row order. Decode checks before writing
  that the payload holds the mask, every padding bit past the last row is
  zero (`Invalid::PendingPad`), and the length equals the mask plus the
  live rows (`mask_bytes + used * Pending::SIZE`) with nothing left over;
  every free row decodes to `Pending::ZERO` and the mask matches
  `free_mask` bit for bit. The format schema version is `0x86c3` (34499,
  replacing `0xdfcb`); older saves are refused with `CodecError::Schema`. The order hook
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
  object is so hidden — since a hidden agenda's named card lives there (CR
  702.106b, [15](15-everything-in.md)) — except the public kinds in
  `gx-view::seat_view::PUBLIC_LINKS` (`FORETOLD`, `PLOTTED`, `WARPED`,
  `PLAY_PERMIT`, `HELD`; restated in `gx-blob::redact::PUBLIC_LINKS`
  and pinned equal by `gx-scenario`), whose values carry only public facts (CR
  406.3, 702.143a, 702.170a); a library becomes its count plus the known
  positions; zero the header's number of legal actions for a seat that neither decides
  nor answers, since it depends on that player's hidden cards (CR 402.3, 708.5), and with
  it the bounds of that player's choice of objects; zero for every seat the registers and the
  saved word of a `Resolve` frame, which can hold a test of a card one player looks at or the
  order of a scry (CR 701.20e, 701.22a), the turn's count of
  real choices and the loop detection's fingerprints, which are taken over hidden cards;
  take the question about a card just drawn, and the one about the cards of an opening hand,
  off the control stack of every seat that is not asked (CR 702.94a, 103.6), the latter as if
  the first turn were next; zero the answer in the link row of a secret choice that is not revealed yet, but for
  the seat that chose it, which is another than the one asked when that one left (CR 800.4g), and the one that controls
  the chooser now (CR 101.4, 724.4; `emit::secret`): both seats stay, since all see who has chosen for whom; then
  re-canonicalise.

  Built: `gx-blob::redact::redact(blob, seat, room, out)`: `redact::cover` over the blob's
  bytes, then the new numbers of face-down cards (below). `gx-view::seat_view` is `cover`'s
  other half, over the store (`sees`, `hidden`, `sees_at` per slot, `redact_slot`, `redact_slots`, `redact_links`). Both
  read only `ZONE` and `KNOWN`: no separate face-down test, since the
  `TurnFaceDown` fold narrows `known` to the controller (CR 708.5), a face-down cast
  adds the controller to who knew the card and still does (below), and a new controller of a face-down
  permanent is shown it by a `LookAt`. The
  controller of a controlled seat (CR 724.4, seat fact `ctl_by`) needs no reader
  of its own: wherever a fold grants a seat a `known` bit (`ZoneMove` into a
  hand, `LookAt`, `Reveal`, `TurnFaceDown`) `zone::widen_known` grants the
  controller's bit too, so its seat view and redaction read what the controlled
  seat's do, and the controller keeps it until the object moves. `Conceal`
  takes out only the mask it names. A move into a library keeps the bits of
  who saw the card go there (`zone::known_in_library`, CR 400.2), and of who
  knew it when every player sees which card moves (CR 401.2). A move into a hand
  keeps them too (`zone::known_in_hand`, CR 400.2). When a card leaves a hand
  for a library, or face down, and nobody is shown which, the other seats lose that
  card and every card left there (one `Conceal` each, `gx-core::act::hand_known`,
  CR 402.3); the only card of a hand they still know wherever it went. A card
  exiled face down for another player to look at and play (CR 406.3) is known to
  that one seat and not to its owner: the same batch's `Conceal` and `LookAt`
  rows move the one bit of the mask. A hidden
  object keeps zone, owner, controller, counters, damage, attachments and
  the public status bits (tapped, face down, phased out, token, copy,
  summoning sick, attacking, blocking; flipped and transformed name a face,
  so they go); its card becomes the unknown card (id 0), and its face,
  copiable values (`base`), commander marker and subgame origin are cleared.
  A face-down permanent or spell keeps its face-down bit and profile byte
  (`down`), so the `chars` a seat derives from its blob or seat root are its
  face-down characteristics, which are public (CR 708.2, 708.4); the seat view
  shows them (`seat_view::public_chars`), never the hidden face's.
  The control stack is redacted by one rule (CR 400.2): object picks and
  candidates of a `Choose` frame and a `Resolve` frame's set registers lose
  the bits of hidden slots and of slots whose object left the game, as with its
  player (800.4a), and what counts hidden cards is zeroed (`redact_counts`, above); a `Replace` frame whose staged rows tell of a hidden library or
  hand card (the cards about to be milled, a card just drawn, an order of a library) loses its
  rows, runs and payload (`gx_state::event::emit::withhold_rows`). When any
  `Resolve` frame is on the stack, or a `Replace` frame lost its rows,
  `REDACTED_RESOLVE` is set
  on `Control::flags` so `StoreCodec::decode` refuses a mid-resolution seat
  copy with `Invalid::RedactedResolve` (`decode_view` loads it for read-only
  inspection, and `gx-core::control` refuses to play on with
  `StepError::RedactedResolve`); every other frame byte is public
  (`gx-view::seat_view::redact_frames` is the store-side half). A left row of
  the combat table ([10](10-combat.md)) loses its creature when that slot is
  hidden now (`redact_left`).
  A mark section's saved bytes are zeroed in a seat blob (record headers
  stay): a record can hold a hidden card's prior identity, and a seat view
  is never rolled back. Hidden library and hand cards are renumbered per owner
  onto their sorted slot indices (libraries top-to-bottom, hands sorted by
  observable fields with `order` sorted ascending), normalized
  (`incarnation = zone::HIDDEN_INCARNATION`, which no object of a game
  reaches, so that no reference to an object that is gone finds the card
  (CR 400.7), `known = 0`, `timestamp = 0`, `facts = 0`), with
  `Lki::new_ref` cleared where it names one (`gx-blob::redact` and
  `gx-view::seat_view::redact_hidden`, CR 401.2, 402.3; #7825), so a seat's
  exported copy reveals nothing about original slot numbers across hidden
  reorders or draws. The seat view is computed on demand, not kept as a
  derived view (`seat_view::pull` stays not built).

  **Face-down cards** (CR 708.5, 406.3; #7825). A slot keeps its card for the whole game, so the slot of a
  card that lies face down told every seat that had seen the card which one it is. `gx-blob::canon::hidden`
  gives such cards new numbers in a copy.

  - **Numbers.** The cards hidden from the seat share, by owner, the slot numbers they have among them: the
    library from the top, the hand, then what lies face down elsewhere.
  - **Order.** The last are ordered by zone, by place in an ordered zone, by when they came as far as all saw,
    and by what the copy shows of them
    (the canonical key, taken once every name of a card is gone; what is not hidden counts under its own number, a
    row of a pool with its place). Their own timestamps are no part of it,
    as cards that come together are stamped by their slots.
  - **When they came** (CR 708.6). Their timestamps fall into runs: a card put face down is stamped as it moves
    and as it is turned, so stamps at most two apart may be of one batch, and anything further apart had
    something else stamped between, which all saw. Runs keep their order.
  - **One run.** Two cards manifested one after the other (CR 701.40e) and two put face down at once are
    stamped alike, and the store says nothing else of when they came. The order of the first two is public; that
    of the others follows their slots and is not. So within a run the order is by what the copy shows: it tells no
    slot (a test holds this for two manifests, whatever then happens to one of them), but it may give two cards
    that came one after the other the other way round, when something else tells them apart. Keeping their order
    needs the engine to stamp the two kinds apart, which this rewrite cannot do.
  - **Not covered.** Two cards put face down in one batch with a third stamp between them (a keyword counter or an
    attachment as they enter; a +1/+1 counter is not stamped) are two runs, in the order of their slots.
  - **Timestamps.** Those of one zone and run are dealt out in the same order. This changes no play: a face-down card
    has no ability that a timestamp orders, and turned up it gets a new one (CR 613.7f).
  - **Names.** What names the card, or the spell it was, follows it. A name of another object that is gone
    stays as it is. The row that says what the card was in a hand or a library loses its names.
  - **One list.** The rewrite is the canonical form's (`canon::rewrite`). A record or a store region that gets
    a new field is not built until that list says whether it names a slot.
  - **Rows.** The engine writes the rows of several cards in slot order. So the link rows, the combatants with their
    block pairs and the spilled counters of the hidden ones follow the new numbers, and the counters' timestamps are
    dealt out so. The rows of the other pools keep their places: one that came for several cards at once can still
    tell the order of two that the copy shows apart by something else.
  - **Frames.** While a card lies face down hidden from the seat, only the frames of the game, the turn, the
    step and priority are kept. The body of any other is zeroed and `REDACTED_RESOLVE` is set. The same holds
    for the frame of a cast or an activation whose card is in a hidden hand, as while a card is foretold. An
    open mark is closed.

  - **Public incarnations** (CR 402.3, 400.7; #7953). A card's incarnation rises on every zone
    move, including moves between hidden zones (library and hand). Leaving true incarnations on
    public objects would tell another seat how often a public card had moved while hidden. Before
    face-down numbering runs, `gx-blob::canon::incarnation` collects every non-hidden incarnation
    appearing per slot across slots, every pool (including a sneak spell's `target + 1` choice
    word, CR 702.190b) and every live control frame (`Cast`, `Activate`, `Resolve` and its target
    LKI tail, unpacked `Replace` rows and payloads, and miracle `Choose`) through one shared
    visitor (`canon::rewrite::visit_all_refs`), maps each slot's distinct incarnations in
    ascending order starting at `1`, separating them by a gap of `2` except where a publicly
    observable transition in the seat's copy links `a` directly to `next_incarnation(a)` (`b` is
    the slot's current visible incarnation or a cast battlefield permanent whose face-down spell
    is still referenced, a live `Lki` `old -> new_ref` row records `a -> b`, or a staged
    `ZoneMove` in an unpacked `Replace` frame moves `a` to `b`), and rewrites every slot, pool
    reference, 16-bit link tag
    (including `0x0000` for slot 0 at incarnation `16k` when the link row's owner is not hidden)
    and control-frame reference with that mapping. Hidden sentinels (`HIDDEN_INCARNATION`,
    `HIDDEN_SPELL`, `HIDDEN_NAMED`) are kept untouched. An `Lki` row whose object went to a library
    or hand and has moved on names no successor in the copy (`redact::hidden`), so what a hidden
    zone alone names ties nothing. The freed entries of the last-known spill pool are cleared; and the game's own store and full-state
    saved format are unchanged.

  - **A player who left** (CR 800.4a; #7825). Their cards are gone, a free slot says nothing of whose it was,
    and a row may still name a card that lay face down or in a library. Once a player has left, every stored name
    of what is in a free slot gets a stand-in number, as a name of a card of a hidden library or hand does
    (`canon::hidden_refs`).

  A copy with none of these is byte for byte what `cover` wrote. No copy holds the state of the
  game's random generator: it would tell every later shuffle (CR 701.24a).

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
| redact | `KNOWN`, `ZONE`, `FACE_DOWN`, control frames | none (a new blob) |
| `rng` under `Tape` | the tape cursor | `RNG` and `ORDER` through `Chance` and `Shuffle` |
| differ, per sync point | blob hash only | none |

### Incremental behaviour

![Life of a lockstep run from blob 0 to certified or diagnosed](img/12-blob-diff-life.svg)

Engines that import re-run from blob k-1 too; the diagnosed scenario is blob
k-1 plus the actions of k. The blob is not maintained incrementally: canonical order depends on every
object, so a blob is built from scratch at each sync point where one is
needed. In lockstep runs only the hash is built, from the same buffer.

### Cost and allocation

| Step | Work | Allocation |
|---|---|---|
| export at four seats | about 200,000 instructions for `canon`, 20,000 for encode | none: fixed arrays `[u16; S]` for keys, caller buffer |
| hash | one pass over at most 123 KB | none |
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
- **Seat view agreement**: `cover(export(s), seat) == export_seat_view(s, seat)`,
  where the right side is built from `gx-view::seat_view`. The generator
  is no part of a view: `cover` alone blanks it. Under `verify` this
  runs after every transition in scenario runs.
- **Hidden numbers**: after every action of every scenario, a seat gets the same copy of the game
  and of the same game with the library and hand cards it does not know numbered in the reverse order,
  every record that names one following (`canon::exchange_hidden`, the corpus twins; CR 401.2). So
  nothing in a later copy ties such a card to a number an earlier copy showed. Face-down cards are not
  exchanged: a record may name what such a card was before by a number all saw, and rows written in slot
  order keep their places; the twins that swap the cards themselves hold those.
- **Replay determinism**: a replay (blob plus actions plus random results)
  run twice gives equal blobs at every sync point.
- **The record's staged stream is framed** (#439): its first word is the
  version (`STAGED_VERSION`, 2), then each staged row's entry is a header
  (two words: the row's kind in bits 0 to 7, the word count in bits 8 to 31)
  and its words. Replay refuses another version, a header that names
  another kind than its row's, and a count the staging rule
  (`staged_len`, shared by the writer and the replay) does not give, so a
  length rule changed in one place cannot shift every later entry. A
  shuffle's order stays on the tape, whose encoding is self-delimiting.
- **A checkpointed record starts at its checkpoint store** (#439):
  `Record::checkpoint` replays the record, takes the store as its new start
  and keeps the log's tail and chain hash, so its replay folds from the
  checkpoint's hash and gives the store and hash of the whole log.
- **The open mark replays**: a mark open in the store is canonical state
  (L1 carries it), so the `Full` log records its open and close (`MarkOpen`,
  `MarkClose`) and each change of the guard savepoint line (`SaveLine`) while
  a mark is open ([03](03-events-journal.md) "Undo marks", "Savepoints"). A
  record started from a blob taken mid-cast therefore replays both the close
  and the records journalled under the savepoint. The rows are `Full`-only:
  a search run logs nothing and pays nothing for them.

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

## Cross-engine parity

This section is the parity system as it will stand, and what of it runs today. Where it and the
blob sections above disagree, this section wins: the comparison runs on canonical decision traces,
and the blob is the artifact a confirmed divergence is reduced to, not the thing each step compares.

### Where it stands (2026-12-08)

<details>
<summary>Full numbers: where it stands (2026-12-08), 6 rows</summary>

| Partner | Corpus | Games identical | Decisions matched | Kind |
|---|---|---|---|---|
| the sister engine, two seats | `pairs15-120`, `canon-fixed` | 113 of 120 (94.2%); 7 excluded `unencodable` | 10,855 of 11,399 (95.2%) | family: never certifies |
| the sister engine, two seats | `pairs15-120`, `canon-heuristic` | 110 of 120 (91.7%); 9 excluded, 1 `projection` | 13,527 of 14,355 (94.2%) | family |
| the sister engine, two seats | `pairs15-120`, `canon-random` | 104 of 120 (86.7%); 15 excluded, 1 `projection` | 15,510 of 16,219 (95.6%) | family |
| the two Java reference engines | none | not measured: no driver | not measured | non-family |
| the third-party Rust engine | none | not measured: its adapter does not compile at the engine's current API | not measured | non-family |
| the engine-neutral compliance suite | none | not measured: no adapter | not applicable | expected outcomes |

</details>

Measured with `tools/xengine/parity/lockstep.py` (gaussian `9f6a467b7`, the sister engine's driver
at its follower pin). A hand run of 1,000 two-seat games on 2026-12-06 gave 915 identical under
`canon-fixed`. An outside review this week cited earlier hand runs at 0 of 174 and 191 of 1,000
identical; those had no pinned corpus, and nothing re-measures them, which is why the corpus run and
its headline rule below exist. This comparison ended
on 2026-12-08. The current one is against partner B, an independent engine: 21,992 of 23,664 games
alike on 2026-12-22 ([Agreement today](../compliance.md#agreement-today)). Level A needs two
independent engines, so no rule is certified A.

### Decisions

<details>
<summary>Full numbers: decisions, 12 rows</summary>

| # | Decision | Why |
|---|---|---|
| X1 | The unit compared is the canonical decision trace (`gx-oracle::canon`, `trace`): a `D` record per posed decision, an `S` projection hash at each sync point, an `E` record per game. The full blob is exported only to reduce a confirmed divergence. | The trace path has produced every number above; the blob differ has produced none. Comparing a projection hash at each sync point catches a state difference one decision after it happens. |
| X2 | gaussian leads and deals; a partner follows its trace as an answer script, decision by decision, by canonical action code. | gaussian is the engine under test, and its dealer is the only one that writes the shared start file. Either side can lead (both drivers take `--script`), so a leader-only bug shows up by swapping. |
| X3 | The headline is identical games over the corpus's games, per partner and policy. Exclusions and driver failures count against it; decisions matched is the second number. | A rate over compared games rises when more games are excluded. Over the corpus it can only rise by agreeing more. |
| X4 | A corpus is a committed file of deck digests, seeds per pair and policies (`tools/xengine/parity/corpus/`). Deck files stay outside the repository; a changed deck is a new corpus name. | Deck files hold card names (rule 8 and the no-names rule); a digest pins the same games without them. |
| X5 | Payment follows the canonical payment rule (grain rule 2 in `canon.rs`) on both sides: gaussian's autopay, and the follower's `-pay-min`. Payment follow (`M` records) stays a diagnostic. | Which sources pay a cost is a player's choice (CR 601.2g-h). A shared rule removes that noise without hiding a source one engine wrongly offers, which the follow diagnostic's `pay_offer_diff` still reports. |
| X6 | Randomness travels as explicit results (`R` records for shuffles and bottom orders), never as a shared seed. A game whose chance the leader did not record is excluded as `chance` and counts against the headline. | Generators differ between engines; a seed agrees only within one engine. |
| X7 | A first difference has one class from a fixed list (below). Every sub-class in a run either matches a row of `known-classes.tsv` with an issue, or is reported as unexplained. A known row that matched nothing in a run is reported stale. A known row never removes a game from the denominator. | Suppression that hides games inflates the number; suppression that never expires hides fixes. |
| X8 | The sister engine counts as family: its agreement is a regression signal and a triage aid, never certification (the certification row in the decisions table above stands). | The two engines share design lineage, so agreement between them proves little about the rules. |
| X9 | The two Java reference engines are reached through the sister project's follower drivers, run as unmodified programs over a scenario-window protocol (one JSON line in, one snapshot line out). gaussian lowers its own trace into that protocol. The six placeholder modules in `gx-oracle` (`gorge`, `forge`, `xmage`, `phase`, `differ`, `harness`) are removed until one has code (#3442). | Those drivers already replay windows on those engines at scale; a second exporter of our own would repeat that work. Running a program is not copying its code (rule 8). |
| X10 | The engine-neutral compliance suite is a fourth partner of a different kind: an oracle with expected outcomes. gaussian gets an adapter for its adapter protocol (v2), the suite stays outside the tree, pinned by commit in `tools/spike/pins.toml`, and the published number is the pass rate over every case, a case with a card our census does not compile counting as refused. Its CR ids are translated to our pin (713-733 at its edition are 714-734 at ours). | It checks outcomes, not agreement, so it is independent of any engine's reading. Its cases name real cards, so we run them and copy none (rule 8). |
| X11 | The third-party Rust engine is one track: its adapter's fixes and the `--ops` and `xe_engine_step` wrappers land first, and it runs only on a quarantine box. | Its adapter does not compile at the engine's current API, and its build runs untrusted code. |
| X12 | Addendum (#3464): the CR 616.1 choice of which replacement or prevention effect applies next is the contract's `REPLACE` decision (kind 9, action `0xC7`): one option per applicable effect, the effect's source in `a`, the event's affected object or player in `b`, ascending by source, purpose 0, posed again after each application while two or more effects still apply. A decline of an optional effect, a prevention amount split and two effects of one source have no form yet and stop the game `unencodable`; the commander's return stays `YES` / `NO`. | Both engines already pose the choice at the same point and only the contract lacked a form, so both sides stopped there. Naming each effect by its source and the event by what it affects is what both engines can read without the other's internals, and the decider is already the decision's seat. |
| X13 | Addendum (#5109): a prevention shield of an amount that damage from two or more sources at once would use up without covering it (CR 615.7) is split by its player as one `CHOOSE` of `NUMBER` options per source in ascending source ref (the source in `a`, the amount prevented in `x`), every amount the later sources leave possible, a lone one elided. Effects left after CR 616.1a-d are not asked when each prevents all of the damage and nothing else, or when they are one ability of one card under one controller, mandatory, not for one use and spending nothing of its source (regeneration shields of the event's permanent count as one); the rule is `gx-core::replace::alike`, and the contract text is `canon.rs` "Replacement order". | One engine asks an amount per damage row in its own order, the other the order in which whole sources meet the shield; a per-source amount in ref order is what both can answer, and an engine that reaches only some splits lists those, so the difference is compared rather than stopped. The equal-effects rule is written once, from the engine that applies it, so the other adapter can follow it. |
| X14 | Addendum (#5995): when every applicable replacement effect on an event is optional (CR 614.1, 702.52a, 121.6), the `REPLACE` decision (kind 9, purpose 0) carries one more option `DONE` (`0xF0`, sorting after every `REPLACE`) meaning "apply none of the optional effects"; a lone optional effect is posed as `REPLACE` and `DONE`. | Optional draw replacements such as dredge stopped the adapter with `unencodable` because a decline code names no source; one `DONE` option gives a lone optional effect and a set of optional effects one shared form across adapters without conflating them with mandatory choices. |

</details>

### The decision format

A canonical decision is a seat, a kind, a purpose and a sorted list of `u64` canonical actions; the
answer is an index into the sorted list, and the trace records both the index and the action. The
action packs a verb and up to three operands, every object named by a canonical ref: a seat, a dealt
card by seat and position in the start file, or the n-th object created in play. The full contract
is the doc comment of `crates/gx-oracle/src/canon.rs`; the grain rules there are each adapter's
obligations:

- mana abilities are never options; payment follows the canonical payment rule (X5);
- a decision with one option is elided and counted (decision elision);
- attackers are posed one creature at a time, blocks as one pick list closed by `DONE`;
- cast choices follow CR 601.2 order; trigger order is one placement per decision;
- scry, surveil, damage division and "unless" are sequences of small decisions, never one large list.
- the order of replacement effects on one event is one `REPLACE` pick per application (X12).

### The lockstep protocol

![The lockstep run: a pinned corpus, gaussian leads, the partner follows the answer script, the comparator classes the first difference, triage sorts it, and the headline counts identical games over the corpus](img/12-parity-lockstep.svg)

1. **Check the corpus.** Every deck's digest must match the corpus file, or the run stops.
2. **Lead.** gaussian deals each seed, writes the start file, the card facts and its trace.
3. **Follow.** The partner plays the same start and, at each posed decision, submits the leader's
   answer by action code. Its lockstep log has one row per decision: `match`, `options` (a different
   option set; the leader's code still answers), `missing-code`, `no-row`, `leader-extra`.
4. **Compare.** `parity.py` walks both traces and names each game's first difference, its class
   and its field, or the reason it is excluded.
5. **Triage.** Each first difference is matched against `known-classes.tsv`; the rest are unexplained.
6. **Publish.** `lockstep.py` sums the policy's games into `parity-<policy>.json` and a counts-only
   `summary.json`; the pins path alone writes it to `docs/hld/spec/parity-latest.json`, which the
   evidence report on [Compliance](../compliance.md) reads. The daily run of this is off (owner 01-01):
   no workflow writes the file now.

The two drivers are separate processes that never talk while a game runs: the script is the leader's
finished trace. That is lockstep by replay, and it is what makes a run reproducible from its files.

### Normalisation

<details>
<summary>Full numbers: normalisation, 7 rows</summary>

| What differs between engines | Rule |
|---|---|
| object names and ids | canonical refs; unordered zones sorted, ordered zones kept |
| which sources pay a cost | the canonical payment rule on both sides (X5) |
| decisions one engine never asks | one-option decisions elided on both sides, and counted |
| the order of an each-player choice | APNAP from the active player (CR 101.4) on both sides |
| shuffles and random orders | explicit results the follower replays (X6) |
| where objects went after the game ended | not compared at a game-over sync point |
| a power or toughness at gaussian's `i16` bound | the game is excluded as `i16-bound` |

</details>

### Divergence classes and triage

<details>
<summary>Full numbers: divergence classes and triage, 9 rows</summary>

| Class | Means | First look |
|---|---|---|
| `start` | the first projection differs | the deal or the start-file reader |
| `sequence` | a different decision kind, seat or purpose at the same place | which engine asks what, and in which order |
| `options` | the same decision, a different option set | a legality rule: who may cast, target or activate what |
| `policy` | same options and view, different answer | the policy copies (a bug in a driver, not an engine) |
| `projection` | same decisions, a different state hash | the rule that changed the differing field |
| `botview` | the bot's input differs | a characteristic or a combat flag |
| `payment` | only tapped flags or the pool differ | the payment rule; in a followed pair, a driver defect |
| `follow` | the follower could not take the leader's payment step | an offered-source rule (CR 302.6, 106.6) |
| `chars` | `D` and `S` agree and a permanent's power, toughness, types or colours after the layers differ (`C` record, `F` bytes with `--trace-verbose`; written with `XENGINE_TRACE_CHARS=1`, battlefield only, never in the digest) | the layer rules (CR 613.1d, 613.1e, 613.4); keywords are a later change |
| `terminal` | the end record differs, or one trace stops early | the game-end rules |

</details>

Exclusions (`chance`, `stall`, `unencodable`, `refused`, `error`, `panic`, `missing`, `i16-bound`,
`driver-failed`) are counted by reason and stay in the denominator.

Triage, for every unexplained sub-class, most frequent first: re-run the pair with `--trace-verbose`;
read the differing fields; decide whose reading of the cited rule is wrong. A gaussian bug gets a
scenario that fails on it; a partner bug or a driver defect gets an issue and a `known-classes.tsv`
row naming it (`owner` is `gaussian`, `gorge` or `adapter`). The row goes when the issue closes, and a
row that matched nothing prints stale.

### What we borrow from the sister engine, and why

<details>
<summary>Full numbers: what we borrow from the sister engine, and why, 9 rows</summary>

| Its mechanism | Ours | Why |
|---|---|---|
| sorted `u64` option codes, answered by code not index | the canonical action (built) | option order never matters |
| one decision kind per small choice; multi-picks as single picks closed by `DONE` | grain rules (built) | engines split choices differently |
| autopay surface: mana taps are never options | grain rule 1 (built) | payment is not a rules question |
| shuffles and chance recorded and forced on replay | `R` records (built) | generators differ |
| a self-check that replays the lowered scenario in the leader first | lowering self-check (X9 track) | a lowering bug must never read as an engine bug |
| first-match classes that put harness causes before rules causes | the class table and `owner` column | only an engine difference is a lead |
| suppression that fails when stale; a cordon released by clean probes | stale known rows (X7) | suppression must expire |
| a committed slice run on every merge batch | the standing corpus run | a number that is not re-measured drifts |
| per-ability ledger buckets: agreeing, diagnosed, no evidence | the CR ledger's `cert` column | coverage, not one rate |

</details>

We take the ideas and write our own code; nothing is copied from its tree (rule 8).

### Phased plan

Each phase ends in a measured number, published the way X3 says.

<details>
<summary>Full numbers: phased plan, 7 rows</summary>

| Phase | Ends with |
|---|---|
| P1 one-command lockstep run on a fixed corpus (#3435) | `pairs15-120` against the sister engine: 113 of 120 (`canon-fixed`), measured |
| P2 the standing run publishes it, with stale-row triage (#3436, #3437) | `parity-latest.json` carries the corpus number on a date; target 118 of 120 `canon-fixed` |
| P3 the compliance-suite adapter (#3438) | the pass rate over the census-compatible cases (8,596 at its pin) |
| P4 a four-seat corpus (#3439) | a pod corpus number against the sister engine |
| P5 window lowering to the Java reference engines' followers (#3440) | windows agreeing with each Java engine on `pairs15-120`, first non-family lockstep number |
| P6 the third-party engine's adapter (#3441) | matched games out of 200 on its two decks |
| P7 certification | CR ids certified A in the ledger from P5 and P6 |

</details>


## How the reference engines do it

Each engine is judged on how close its existing save, snapshot or replay
comes to exporting the full state in the blob's 12 facet categories: zones
and order, status and counters and damage, attachments, stack, pending
triggers, effects from resolved abilities, turn and step and priority, mana
pools, hidden information, history, combat, commander bookkeeping.

![Facet categories each engine already exports or copies, out of twelve.](img/12-facet-categories.svg)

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
