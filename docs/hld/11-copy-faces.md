# Copies, faces and merged permanents

Every card frame in CR 707 to 723, 731 and 732 is **data in the program** (the
`Face` rows of a card definition, owned by [02](02-ir-program-filters.md),
face-down profiles, keyword expansions) plus a few bytes of **face state** in
the store. Layer 1 of the `chars` walk turns the two into copiable values: a
4-byte **copy value** that a copy effect can snapshot by value. No frame has its
own code path through `chars`.

Every face change is one event, `SetFace` with a face-change code (D5); a spell
copy is a new object created through `act`. Mechanism: the layer walk in
[continuous effects and layers](06-layers.md). Terms:
[glossary](../glossary.md).

## Rules designed here

<details>
<summary>Full numbers: rules designed here, 6 rows</summary>

| CR | Designed here | Rules doc |
|---|---|---|
| 707 | copy values, copy effects in sublayer 1a, copies of spells and abilities, casting copies | [707-copying](../rules/707-copying.md) |
| 708 | face-down profiles in sublayer 1b, turning face up and down | [708-face-down](../rules/708-face-down.md) |
| 709 to 711 | split halves and Rooms, flip faces, leveler bands | [709-711-split-flip-leveler](../rules/709-711-split-flip-leveler.md) |
| 712 to 714 | double-faced and meld faces, transform and convert, hidden-zone sameness, substitute cards | [712-714-double-faced](../rules/712-714-double-faced.md) |
| 715 to 723 | Saga, Adventure, Class, Attraction, Prototype, Case, Omen, Station, Preparation frames | [715-723-card-frames](../rules/715-723-card-frames.md) |
| 731, 732 | merged permanents (piles), day or night as a designation | [731-732-merge-day-night](../rules/731-732-merge-day-night.md) |

</details>

## HLD

### Context

```mermaid
flowchart LR
  subgraph prog[program]
    FT[("Face rows, 02")]
    FD[("face-down profiles")]
    KW[("band keywords")]
  end
  subgraph store[store]
    FS[("face state")]
    PL[("piles")]
    PA[("patches")]
    DG[("designations")]
  end
  EV["SetFace, ZoneMove"] --> FS & PL & PA
  DS["Designate"] --> DG
  FT & FS & PL & PA --> L0["layer 0"]
  L0 --> S1a["sublayer 1a"]
  S1a --> S1b["sublayer 1b"]
  FD --> S1b
  S1b --> CV(["copiable values"])
  KW & DG --> CE["ce entries"]
  CV & CE --> L2["layers 2 to 7d"]
```

The program holds every face a card can show (main, back, flipped, left,
right, inset, prototype, melded) as 02 `Face` rows, plus face-down profiles
(morph, manifest, disguise, cloak) and band keywords (chapters, level bands,
class levels, station bands, door unlocks). The store holds which row is up, the
patches of copy exceptions and the piles of merged permanents; designations
(class level, solved, prepared) gate statics through `ce`.

### Flow

```mermaid
flowchart LR
  subgraph cast[control::cast]
    CH{"which face?"} --> MV["act: ZoneMove to stack"]
  end
  subgraph resolve[resolution]
    EX["act: ZoneMove to exile"]
  end
  subgraph later[later turn]
    TR["act: SetFace transform"]
  end
  MV --> FS[("face state")]
  EX --> FS
  TR --> FS
  FS --> DV["derive: layer 0"]
  MV --> EX --> TR
```

An Adventurer card cast as its Adventure (601.2a picks the face: a half, the
inset, a prototype or the back) moves to the stack with `cast_as = inset` and a
new incarnation; layer 0 then reads only the inset face (716.3b). On resolution
it goes to exile instead of the graveyard (716.3d), its face state resets to the
main face (716.4), and a designation keeps the later cast permission. A later
`SetFace{transform}` on a permanent sets the back face and a new timestamp
(613.7g) and keeps the incarnation (712.15); R is that object.

### Decisions

<details>
<summary>Full numbers: decisions, 8 rows</summary>

| Decision | Chosen | Alternatives | Why (refs) |
|---|---|---|---|
| What a frame is | rows of the face table plus keyword expansions; the only run-time state is which row is up and a few designations | a state object per frame (Forge's card states, gorge's faces with flags) | CR 709 to 723 differ only in which characteristics exist in which zone; that is a lookup, not code |
| Copiable values | `CopyVal` of 4 bytes: card, face or face-down profile, patch id | copy all characteristics into the copy (XMage, phase.rs) | 707.2b needs a by-value snapshot; a face reference plus an exception patch is exactly the copiable values (707.9b), and it fits in a `CeRecord` |
| Copy exceptions | patch pool in the store: name, types, colours, P/T, mana cost, added abilities; patches chain | flags on the copy effect | 707.9b: exceptions become copiable, so a copy of a copy must carry them |
| Face changes | one event kind, `SetFace` with a face-change code (transform, convert, flip, meld, merge, unlock, day and night), plus `TurnFaceUp` and `TurnFaceDown` (D5); same incarnation unless the object changes zone | one event kind per frame; swap the object (incarnation bump) | 712.15, 708.8 and 731.2c: the permanent stays the same object; one kind keeps the catalogue under 64 kinds |
| Spell and ability copies | a new object through `act(ZoneMove{cause Create})`, whose fold copies the stack fields and target records | `memcpy` of the stack record into a free slot | `emit` is the single mutation door: a copy must journal, bump the incarnation, set dirty and be seen by triggers ("whenever you copy") like any other creation (707.10, 707.12) |
| Patch lifetime | a reference count in the patch, changed only by event folds; the fold that drops it to zero frees it | free by scan; keep forever | 707.9b exceptions live as long as something copies through them; a count in the store survives fork, undo and blob export |
| Merged permanents | one object plus a pile record listing its components | one object per component with links | 731.2: one permanent, one ObjRef; components matter only for characteristics and leaving the battlefield |
| Day and night | a header designation with a turn-based check in the untap step | a game-wide effect | 732.1: a designation of the game; 732.2 is a turn-based action |

</details>

## LLD

### Data

```mermaid
classDiagram
  CardDefinition "1" *-- "1..8" Face
  FaceState --> CopyVal : base
  CopyVal --> Face
  CopyVal --> Patch
  Patch --> Patch : parent
  CeRecord --> CopyVal : copy value
  Pile --> FaceState
```

The card definition and `Face` are [02](02-ir-program-filters.md)'s records; a face-down
profile is a `Face` row of kind face-down profile (no name, no cost, no colour,
2/2, its abilities in its ability span). The card definition's `meld` field links meld
pieces and the melded card.

![CopyVal, 4 bytes](img/11-copy-value.svg)

![Face state, 6 bytes per slot](img/11-face-state.svg)

The grid puts `base` first so the CopyVal sits on a 4-byte boundary; the slot
holds `cast_as` and `down` at offsets 50 and 51 and `base` at 52 ([01](01-store-identity-zones.md)).

![Patch, 24 bytes](img/11-patch.svg)

![Pile, 48 bytes](img/11-pile.svg)

The slot already holds `face` (the row up), `pile` and the status bits flipped,
face-down, copy and transformed ([01](01-store-identity-zones.md)). This topic
needs the store pools below; the ledger in 01 sizes and places them (D8).

| Need | Record | Count | Lifetime owner |
|---|---|---|---|
| face state per slot | 6 B (`cast_as`, `down`, `base`) | S | the slot: reset by every `ZoneMove` fold, except `base` of a token or copy, carried until it ceases ([D20](00-decisions.md); CR 111.7, 707.10a) |
| patch pool | `Patch`, 24 B | 32 to start, measured at G0 | its `refs` count, below |
| pile pool | `Pile`, 48 B | 16 to start | freed by the `ZoneMove` fold that moves the pile's permanent |
| day or night | a game designation, 2 bits in the store header (`DESIGNATION`) | 1 | `SetFace{day-night}` |

**Patch lifetime.** A patch's `refs` counts its holders: `CeRecord`s whose copy
value names it, slot `base` values that name it, LKI records, and child patches.
Only event folds in `gx-state::emit` change it: `CeAdd` and a `ZoneMove{cause
Create}` whose base names it add one; so does the `ZoneMove` fold that writes an
LKI record whose copied `chars` entry has a copy value naming the patch, since
that record still reports the copied characteristics (CR 608.2h).

`CeEnd` of a copy record, a `ZoneMove` of a token or copy out of the battlefield
or stack (its base cleared), the freeing of an LKI record that names it (its own
reference count reaching zero, D17), and the freeing of a child subtract one. A
patch is therefore never reused while an LKI record still names it. The fold
that drops `refs` to zero frees the patch in the same event and subtracts one
from its parent, so undo restores both together.

### Algorithms

**Layer-0 values: which face is up.** One lookup per object in R; no branch per
frame beyond this table, tested top to bottom.

<details>
<summary>Full numbers: algorithms, 8 rows</summary>

| Object | Layer-0 values | CR |
|---|---|---|
| token or spell copy | its `base` CopyVal | 111.4, 707.10 |
| merged permanent | the top component's face; abilities of every component | 731.2a |
| on the stack, cast as a half | that half | 709.3b |
| on the stack, fused | both halves combined | 709.4d |
| on the stack or battlefield, cast as inset or prototype | the inset or prototype row | 716.3b, 719.3b, 721.3b |
| on the stack or battlefield, face index set | that row: back, flipped, melded | 712.6c to 712.6e, 713.5b, 713.5c, 710.1b |
| a split card in any other zone | combined halves | 709.4 |
| otherwise | the main face | 712.6a, 716.4, 721.4, 723.4 |

</details>

**Sublayers 1a and 1b.** Copy entries apply in timestamp and dependency order;
each replaces the working `CopyVal` with its snapshot, then applies its own
patch on top (707.9). Sublayer 1b replaces the result with the face-down profile
when `down` is set (708.2), unless the copy effect copied a face-down object,
in which case the snapshot already holds the profile (707.2). The result is
`CHARS_COPY`.

```text
copy_snapshot(src):                      # at CeAdd time (707.2b) or as the static applies (707.2c)
  v = copiable value of src from chars    # sublayer-1b result of the source
  return v                                # 4 bytes; a later change to src does not reach it
make_copy_effect(src, exceptions):
  v = copy_snapshot(src)
  if exceptions: v.patch = new Patch(parent = v.patch, exceptions)   # 707.9b
  act(CeAdd{layer 1a, value v})          # CeAdd's fold adds one to v.patch.refs
```

Cost: one table lookup for layer 0, one patch walk (rarely more than two links)
per copy entry. A static copy effect (707.2c) takes its snapshot during the walk
and stores nothing; its exceptions are program constants, not patches.

**Copying a spell** (707.10). The copy is a new object, never a `memcpy`:

```text
copy_spell(spell, controller):
  act(ZoneMove{cause Create, to Stack, copy_of spell, controller})
    # fold: take a free slot, new incarnation, base = spell's copiable values (707.10),
    #       copy cast_x, cast_flags, stack_ability, cast_as; duplicate target and
    #       choice records; set the copy status bit; refs += 1 on base.patch
  if the copy may choose new targets (707.10c): push Choose; target events write them
```

The new object goes through journal, dirty bits and trigger observation like
any other creation, so "whenever you copy a spell" and replacement effects see
it.

**Face lifecycle of a transforming double-faced permanent.**

```mermaid
stateDiagram-v2
  [*] --> FrontHidden
  FrontHidden --> FrontStack: cast front
  FrontHidden --> BackStack: cast transformed
  FrontStack --> FrontBF: resolves
  BackStack --> BackBF: resolves
  FrontHidden --> FrontBF: put onto battlefield
  FrontHidden --> BackBF: put transformed
  FrontBF --> BackBF: transform
  BackBF --> FrontBF: transform
  FrontBF --> FrontHidden: leaves
  BackBF --> FrontHidden: leaves
```

In a library or hand only the main face exists (712.6a). It is cast front face
up (712.8) or transformed (712.8a), resolves with the same face (712.10), or
is put onto the battlefield either way (712.11, 712.11a). `SetFace{transform}`
gives a new timestamp (613.7g, 712.15). Leaving the battlefield makes a new
object with the main face (400.7). Turning it face down is refused (712.13).

**Legality checks on face events.** Each is a test inside the op; a refused
event emits nothing.

<details>
<summary>Full numbers: algorithms, 6 rows</summary>

| Event | Refused when | CR |
|---|---|---|
| `SetFace{transform}`, `SetFace{convert}` | the permanent is not double-faced, is a meld card, or is face down | 712.7, 701.27d, 713.1c, 712.12a |
| `SetFace{transform}`, `SetFace{convert}` | the face it would turn to is an instant or sorcery face | 701.27e, 701.28e |
| `TurnFaceDown` | the permanent is double-faced or melded | 712.13, 713.7, 731.2j |
| `TurnFaceUp` of a merged permanent | a component is an instant or sorcery card: it stays face down and is revealed | 731.2g |
| `SetFace{flip}` | the permanent is already flipped (flipping is one way) | 710.4 |
| `SetFace{unlock}` | the door is already unlocked | 709.5 |

</details>

### Built decisions (first build)

These settle points the sections above leave open; the code follows them.

- **The face byte is face state.** D20 lists face state as transient, so the
  `ZoneMove` fold resets `face` to the main face (0) on every move except a
  resolving spell (stack to battlefield, 712.10), a token or copy (its face
  is what it is, 707.8a) and a `Create` (its face is the operand). 01 calls
  `face` physical; D20 decides. `Shuffle` still permutes it, always 0 there.
- **Face-down is the `FACE_DOWN` status bit**; `down` names the profile and
  0 is the plain 2/2 of 708.2a (`Program::face_down`, default the plain
  profile). Sublayer 1b is applied while layer 0 is read (one bit test on
  the status word already loaded), and a 1a copy entry leaves a face-down
  member's characteristics alone (708.10), so 1b still ends up last. A
  face-down object's copy value is its profile (`CopyVal` face high bit).
- **Sublayer 1a** runs over the leading `ce` entries only: they sort first
  by layer, so with no copy effect the walk reads one entry and stops. A
  copy record holds its `CopyVal` in `regs[0..2]`; its part's op is
  `Copy`. A static copy effect (707.2c) has no record and is not built.
  A copy takes the copied face's protection quality with its keyword
  (707.2, 702.16a; AUDIT-w5 W5-12). Not built: the object's static,
  triggered and replacement abilities are still read by its slot's card,
  so an object that became a copy keeps its own and gains none (707.2);
  `copy_val::patch` is not applied in 1a.
- **Layer 0 needs no combine step.** A split card's main row (face 0) is
  the compiled combination of its halves (709.4), its halves faces 1 and 2;
  a card cast as a half or an inset has that face index on the stack
  (709.3b, 716.3b). So layer 0 is always `face(card, face)`.
- **A token is made with its card and face equal to its copy value**, and
  `base` holds the same value plus the patch, so layer 0 reads one row.
- **Face-change legality** (the table above) lives in `exec`'s `SET_FACE`:
  a face that does not exist is a blank row (no name, no types); transform
  and convert toggle between faces 0 and 1. `TurnFaceUp` and
  `TurnFaceDown` on an object already that way leave it as it is.

### Built decisions (second build)

- **A spell or ability copy is its own event kind, `CopyStack` (76)**, not
  a `ZoneMove{Create}` nor a `PushSpell`: its fold takes a free slot onto
  the stack and copies card, face, `cast_as`, `cast_x`, `cast_flags`,
  `stack_source` (707.10b), `stack_ability`, and duplicates the targets and
  choice runs (modes, shares), all saves before the first write. Its
  `base` is the original's copiable values and it has the `COPY` status.
  No `CastCommitted` follows, so cast counts and cast triggers never see
  it (707.10).
- **`COPY_STACK_OBJECT dst, src, who` offers new targets itself** (707.10c)
  while `CHANGE_TARGETS` is unbuilt: when the copy has a target, the op
  asks the `Resolve` frame for a `Cast` frame with the `NEW_TARGETS` flag,
  which starts at 601.2c over the copy's run, checks at 601.2e, and pops
  with no payment and no `CastCommitted`. Keeping a target is answering
  with it; a target that is no longer legal cannot be kept (a deviation
  from 707.10c's "even if illegal").
- **A copy of a permanent spell becomes a token as it resolves**
  (707.10f, 608.3f): the `ZoneMove` fold sets `TOKEN` on a `COPY` object
  moving from the stack to the battlefield. 704.5e is the `COPY_GONE`
  object check: a copy that is not a token, off the stack, ceases to exist.
- **The face cast is the cast action's operand**: slot (bits 8 to 18),
  cast-as mode (4 to 7), face (0 to 3), so one card's codes sort together
  and before the next slot's ([04](04-control-stack.md#data), canonical
  order). The `Cast` frame keeps them in `face` and `cast_as`, and
  `PushSpell`'s `c` writes them on the stack object. `Program::layout`
  (02-card-def `layout`) says which faces a card offers: modal both
  (712.8b), split each half (709.3), Adventurer the creature or the inset
  (716.3); a normal card lists one action, face 0 and mode 0.
- **An Adventure resolves into exile** (716.3d): `destination` sends an
  `INSET` spell to exile, and the `ZoneMove` fold (cause `Resolve`) marks
  it `cast_as = ON_ADVENTURE`, which any later move clears. The permission
  is the spell's controller as it resolved, not its owner: the fold keeps
  that seat as the slot's controller in exile, where a move would reset it
  to the owner. That seat's `adventures` count (01-seat, the last reserve
  byte) rises with the same fold and falls when the card leaves, so the cast
  listing reads exile only when the count is not 0.
- **Face state through resolution**: a face-down spell resolves face down
  with its profile (708.4), and a face-down object leaving the stack or
  battlefield any other way is known to every seat (708.9).

### Built decisions (third build)

- **A move onto the battlefield may name its face.** A `ZoneMove` that is
  not a `Create` carries in `b` the face the permanent enters with (low 4
  bits) and bit 8 for transformed (712.9, 712.11a); 0 is the main face, so
  every existing move is unchanged and the fold's cost is one `b != 0`
  test. Playing a land sets it from the action.
- **Playing a modal card's land face** is its own special action,
  `PLAY_BACK` (operand bits 16 to 23 = 1), listed after `PLAY_LAND` for a
  card whose layout is modal and whose face 1 is a land (712.9). The
  layout is read only while a land play is open, once per hand card. A
  transforming card is played front face up (712.8).
- **The cast listing reads each slot once** (`faces::read_card`) and a
  normal card lists through the same single call as before faces
  existed; the layout is the only added program read per hand card.

### Read-sets and write-sets

<details>
<summary>Full numbers: read-sets and write-sets, 12 rows</summary>

| Element | Reads (facets) | Writes (facets) |
|---|---|---|
| `SetFace{transform}`, `SetFace{convert}` | `CHARS_BASE`, `ZONE` | `CHARS_BASE`, `TIMESTAMP` |
| `TurnFaceUp`, `TurnFaceDown` | `CHARS_BASE`, pile components | `CHARS_BASE`, `TIMESTAMP` |
| `SetFace{flip}` | `CHARS_BASE` | `CHARS_BASE`, `TIMESTAMP` |
| `ZoneMove{cause Meld}` and `SetFace{meld}` in one batch | `ZONE` of both cards | `ZONE`, `INCARNATION`, `CHARS_BASE`, `PILE`, `TIMESTAMP` |
| `SetFace{merge}` (mutate) and `ZoneMove{cause Cease}` of the spell | `ZONE` | `PILE`, `CHARS_BASE`; no `TIMESTAMP` (731.2c) |
| `SetFace{unlock}` | `DESIGNATION` | `DESIGNATION`, `CHARS_BASE` |
| `Designate` (class level, solved, prepared) | none | `DESIGNATION` |
| `SetFace{day-night}` | header spell counts of the previous turn | `DESIGNATION` |
| `ZoneMove{cause Create}` of a spell copy | the copied spell's stack fields | `ZONE`, `INCARNATION`, `STACK` (targets), `CHARS_BASE` |
| `CeEnd` of a copy record | none | `CE`, `CHARS_BASE` |
| layer 0 and sublayers 1a, 1b | `CHARS_BASE`, `ZONE`, `PILE`, `CE` copy records | chars field `CHARS_COPY` |
| statics from level, station, class and chapter bands | `COUNTERS` (level, charge, lore), `DESIGNATION` | their own layer's chars fields |

</details>

### Incremental behaviour

A face event sets `CHARS_BASE` dirty on one object, so R starts with that object. Its
dependents join R by the usual rule: entries whose filters read
`CHARS_COPY`-derived chars fields (name, types, colours) and copy entries whose
source is that object, but only for **static** copy effects (707.2c); a
resolution copy effect holds its snapshot and is not reached (707.2b).

### Cost and allocation

A frame adds no work per transition unless its face state changes. Transform,
flip and face-up cost one walk of R as in [06](06-layers.md). Copying a spell
is one `ZoneMove{cause Create}` fold plus the copy of its target and choice
records. No allocation: faces and profiles are program tables; patches and
piles are fixed store pools whose exhaustion is a declared capacity stall.

### Invariants and verify

`verify` re-derives layer 0 from the face table for every object and compares
`CHARS_COPY`. Asserts: an object outside the stack and battlefield has
`face = main` and `cast_as = normal` (712.6a, 716.4, 721.4); `flipped` never
clears while the object exists (710.4); a pile's `len` is at least 2; the top
component's token flag equals the object's token status (731.2d); every
patch's `refs` equals the count of its holders (LKI records included) found by a scan.

### Failure modes

<details>
<summary>Full numbers: failure modes, 8 rows</summary>

| Case | CR | Handling |
|---|---|---|
| Copy of a copy with exceptions | 707.9b, 707.3 | the snapshot carries the patch chain |
| Copy effect from a static ability | 707.2c | snapshot taken each walk as the entry applies, not stored |
| Face-down permanent becomes a copy | 708.10 | 1a replaces the value, 1b reapplies the profile |
| Patch or pile pool full | none | capacity stall, named and counted |
| Copy of a melded or transformed permanent | 707.8, 707.8a | snapshot names the face up; a token copy of a double-faced card keeps the card, so it can transform |
| Merged permanent leaves | 731.3, 713.8 | `ZoneMove` of the object moves every component; the owner's order is a decision recorded in the blob (D15) |
| Effect looks for the object a melded or merged permanent became | 713.8c, 731.3c | the move returns every new ObjRef, and the routine's follow register holds all of them |
| Room copies | 709.5b | half existence is part of `CopyVal` (face rows), door designations are not |

</details>

## How the reference engines do it

```mermaid
xychart-beta
  title "gorge coverage: rows that follow, percent"
  x-axis ["707", "708", "709", "710", "711", "712", "715", "716", "717", "719", "720", "721", "722", "723", "731", "732"]
  y-axis "percent" 0 --> 100
  bar [58, 71, 91, 88, 100, 53, 92, 100, 88, 100, 67, 92, 57, 75, 39, 100]
```

| Group | 707 | 708 | 709 | 710 | 711 | 712 | 715 | 716 | 717 | 719 | 720 | 721 | 722 | 723 | 731 | 732 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| rows | 33 | 14 | 22 | 8 | 9 | 58 | 13 | 12 | 8 | 10 | 6 | 12 | 7 | 12 | 18 | 6 |
| follow | 19 | 10 | 20 | 7 | 9 | 31 | 12 | 12 | 7 | 10 | 4 | 11 | 4 | 9 | 7 | 6 |

Counts from `refs.py --stats 7`. 712 has 5 rows that
deviate (transform and face-down gates); 731 has 5 not implemented (face-down,
flip and transform components); 718 has no Attraction support at all.

| Engine | Where | Approach | Verdict | Evidence |
|---|---|---|---|---|
| gorge | [`Object.FaceIdx`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/state/object.go#L820), [`MergedCards`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/state/object.go#L892) | Card with a face list, a face index and a copied face held on the object; a copy swaps the face it reads | partial | Coverage: 707.9a and b exceptions limited to a set of kinds; transform has no meld, face-down or instant-face gate (713.1c, 712.7, 701.27e deviate); a double-faced card can be turned face down (712.13 deviates); merged face-down, flip and double-faced components not implemented (731.2f to j). |
| Forge | [`Card.addCloneState`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/card/Card.java#L4243), [`updateCloneState`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/card/Card.java#L4304), [`CardCopyService`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/card/CardCopyService.java#L140) | Each card holds named states (original, flipped, transformed, face-down, halves, inset); copy effects push clone states keyed by timestamp and the latest wins; face-down overrides any clone | correct for 613.2 ordering; others not established | Choosing the latest clone state is timestamp order within 1a, and the face-down check before the clone choice is 1b after 1a. Copy exceptions and pile handling were not read. |
| XMage | [`CopyEffect.apply`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/effects/common/CopyEffect.java#L89), [`BecomesFaceDownCreatureEffect`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/effects/common/continuous/BecomesFaceDownCreatureEffect.java#L103), [`PermanentImpl.transformed`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/permanent/PermanentImpl.java#L73) | Copy is a layer-1a continuous effect that writes the source's name, colour, cost, types and abilities onto the permanent after each reset; face-down is a 1b effect | partial | Sublayer placement is correct. The copy effect holds a copy of the source object taken when the effect starts, so 707.2b holds, but it writes fields one by one; exception handling is per effect class. |
| phase.rs | [`become_copy::resolve`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/effects/become_copy.rs#L20), [`apply_copy_sublayer_to_fixed_point`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/layers.rs#L7071), [`GameObject` face fields](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/game_object.rs#L726) | Copy is a layer-1 `CopyValues` modification with precomputed values; the copy sublayer re-runs until no new copy-granting static appears; face state is booleans plus a back-face record and a merged component list | not established | Structure matches CR 613.2; the behaviour of the fixed point and the boolean face flags across zone changes was not traced for this doc. |

## What we take and what we avoid

Take: phase.rs's copy as an ordinary sublayer-1a effect with a precomputed value,
and Forge's rule that face-down wins over any copy at the end of layer 1.
Avoid: per-frame state objects (Forge, gorge) and field-by-field copying
(XMage). A frame is a row; a copy is four bytes.

## Scenarios

<details>
<summary>Full numbers: scenarios, 11 rows</summary>

| Scenario | Proves |
|---|---|
| Clone copies a creature that is itself a copy with an exception: copy has the exception | 707.9b, 707.3 |
| Original's power changes after it is copied: copy unchanged | 707.2b |
| Face-down 2/2 becomes a copy of a 4/4: still 2/2 face down; turned up, it is the copy | 708.10, 708.8 |
| Transform a creature with a +1/+1 pump on it: pump stays, new stamp | 712.15, 613.7g |
| Try to transform a meld card and a face-down double-faced permanent: nothing happens | 713.1c, 712.12a |
| Split card in hand has both names and combined mana value; on the stack only the cast half | 709.4, 709.3b |
| Adventure spell resolves to exile; later cast as the creature from exile | 716.3d, 716.4 |
| Prototype cast, then copied on the stack: copy is the prototype | 719.3c |
| Mutate onto a token: result is a token only if the token is on top | 731.2d |
| Melded permanent dies: two cards in the graveyard in the chosen order | 713.8a |
| Day becomes night when the previous active player cast no spells | 732.2a |

</details>

## Epics and stories

<details>
<summary>Full numbers: epics and stories, 8 rows</summary>

| Item | Kind | Label | Done when |
|---|---|---|---|
| Faces and copies | epic | area/faces | all scenarios above pass under `verify`; ledger covers 707 to 732 |
| Face table and layouts in `gx-compile::layout` | story | area/compile | every layout in the corpus lowers to rows |
| `CopyVal`, patches, sublayers 1a and 1b | story | area/layers | 707.2 to 707.9 and 708.2 scenarios pass |
| Face events and their checks | story | area/faces | 712 transform and face-down scenarios pass |
| Spell and ability copies, casting copies | story | area/cast | 707.10 to 707.12 scenarios pass |
| Piles: meld and mutate | story | area/faces | 713.8 and 731 scenarios pass |
| Band keywords: chapters, levels, classes, stations, doors | story | area/compile | 711, 715, 717, 722, 709.5 scenarios pass |
| Day and night | story | area/turn | 732 scenarios pass |

</details>

## Open questions

1. Attractions (718) and stickers (612.9, 613.7k): in or out of the committed
   scope list? The rule maps give them homes so the ledger counts them either way.
2. Patch pool size: 32 is a guess; copy chains with exceptions in real decks
   need measuring before G0.

## Glossary additions

- Renamed: `CardDef` is now **card definition**; the facets `FACE` and `PATCH` are now `CHARS_BASE`, and day or night is a designation in `DESIGNATION` ([glossary](../glossary.md)).
- **face table**: a card definition's rows of characteristics, one per face or alternative frame.
- **face state**: an object's face index, cast-as mode, face-down profile and flags in the store.
- **face-down profile**: a program row giving the characteristics of a face-down object (708.2).
- **copy value** (`CopyVal`): the 4-byte form of copiable values: card, face or profile, patch.
- **patch**: a store record of copy exceptions (707.9) that chains to an earlier patch; freed by the fold that drops its `refs` to zero.
- **face-change code**: the byte on `SetFace` naming the change: transform, convert, flip, meld, merge, unlock, day-night (D5).
- **pile**: the store record listing the components of a merged or melded permanent.
- Facets (store): `PILE`, `CHARS_BASE` (face state and patches, D12), `DESIGNATION` (day or night).

## Module map additions

None: faces and layouts are `gx-compile::layout`, face events are `gx-state`
event kinds applied through `gx-core::act`, piles and patches are
`gx-state::store` pools changed by event folds, layer 0 and layer 1 are
`gx-view::chars`.