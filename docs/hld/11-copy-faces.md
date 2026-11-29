# Copies, faces and merged permanents (HLD to LLD)

Every card frame in CR 707 to 722, 730 and 731 is **data in the program** (a
face table per card definition, face-down profiles, keyword expansions) plus a
few bytes of **face state** in the store. Layer 1 of the `chars` walk turns
the two into copiable values: a 4-byte **copy value** that a copy effect can
snapshot by value. No frame has its own code path through `chars`. Mechanism:
the stage walk in [continuous effects and layers](06-layers.md). Terms:
[glossary](../glossary.md).

## Rules designed here

| CR | Designed here | Rules doc |
|---|---|---|
| 707 | copy values, copy effects in stage 1a, copies of spells and abilities, casting copies | [707-copying](../rules/707-copying.md) |
| 708 | face-down profiles in stage 1b, turning face up and down | [708-face-down](../rules/708-face-down.md) |
| 709 to 711 | split halves and Rooms, flip faces, leveler bands | [709-711-split-flip-leveler](../rules/709-711-split-flip-leveler.md) |
| 712, 713 | double-faced and meld faces, transform and convert, hidden-zone sameness | [712-713-double-faced](../rules/712-713-double-faced.md) |
| 714 to 722 | Saga, Adventure, Class, Attraction, Prototype, Case, Omen, Station, Preparation frames | [714-722-card-frames](../rules/714-722-card-frames.md) |
| 730, 731 | merged permanents (piles), day and night | [730-731-merge-day-night](../rules/730-731-merge-day-night.md) |

## HLD

### Context

```mermaid
flowchart LR
  subgraph prog[program, from gx-compile::layout]
    FT[face table per card:<br/>main, back, flipped, left, right,<br/>inset, prototype, melded]
    FD[face-down profiles:<br/>morph, manifest, disguise, cloak]
    KW[keyword expansions:<br/>chapters, level bands, class bars,<br/>station bands, door unlocks]
  end
  subgraph store[store]
    FS[object face state:<br/>face, cast-as, face-down profile,<br/>flipped, base copy value]
    PL[(pile records:<br/>merged components)]
    DG[designations: doors, class level,<br/>solved, prepared; game: day, night]
  end
  EV[events: Transform, Convert,<br/>TurnFaceUp, TurnFaceDown, Flip,<br/>Meld, Merge, Unlock, Designate] --> FS & PL & DG
  FT --> L0[layer-0 values]
  FS --> L0
  PL --> L0
  L0 --> S1a[stage 1a: copy effects]
  FD --> S1b
  S1a --> S1b[stage 1b: face-down profile] --> CV([copiable values: CHARS_COPY])
  KW --> CE[ce entries: statics gated on<br/>counters and designations]
  DG --> CE
  CV --> L2[stages 2..7d]
  CE --> L2
```

### Flow

```mermaid
sequenceDiagram
  autonumber
  participant Cast as control::cast
  participant Ev as gx-core::event
  participant St as store face state
  participant Dv as gx-view::derive
  Cast->>Cast: 601.2a: choose face or alternative (half, inset, prototype, back face)
  Cast->>Ev: emit(ZoneMove hand to stack, cast-as = inset)
  Ev->>St: face = inset, cast-as = Adventure; incarnation bump
  Dv->>Dv: layer 0 reads the inset face only (715.3b)
  Note over Cast,Dv: resolution: exile instead of graveyard (715.3d), cast-as kept as a designation for the later cast permission
  Ev->>St: ZoneMove stack to exile: face reset to main (715.4)
  Cast->>Ev: later, emit(Transform permanent)
  Ev->>St: face = back, TIMESTAMP new (613.7g); same incarnation (712.18)
  Dv->>Dv: R = that object; stage 1a reads back face; effects on it continue
```

### Decisions

| Decision | Chosen | Alternatives | Why (refs) |
|---|---|---|---|
| What a frame is | rows of the face table plus keyword expansions; the only run-time state is which row is up and a few designations | a state object per frame (Forge's card states, gorge's faces with flags) | CR 709 to 722 differ only in which characteristics exist in which zone; that is a lookup, not code |
| Copiable values | `CopyVal` of 4 bytes: card, face, face-down profile, patch id | copy all characteristics into the copy (XMage, phase.rs) | 707.2b needs a by-value snapshot; a face reference plus an exception patch is exactly the copiable values (707.9b), and it fits in a `CeRecord` |
| Copy exceptions | patch pool in the store: name, types, colours, P/T, mana cost, added abilities; patches chain | flags on the copy effect | 707.9b: exceptions become copiable, so a copy of a copy must carry them |
| Face changes | events with static write-sets (`FACE`, `TIMESTAMP`); same incarnation unless the object changes zone | swap the object (incarnation bump) | 712.18, 708.8 and 730.2c: the permanent stays the same object |
| Merged permanents | one object plus a pile record listing its components | one object per component with links | 730.2: one permanent, one ObjRef; components matter only for characteristics and leaving the battlefield |
| Day and night | a header designation with a turn-based check in the untap step | a game-wide effect | 731.1: a designation of the game; 731.2 is a turn-based action |

## LLD

### Data

```mermaid
classDiagram
  class Face {
    <<program, per face>>
    kind: u8 main, back, flipped, left, right, inset, prototype, melded
    name: u16
    cost: u16 (mana-cost table id)
    colour_indicator: u8
    types: card u16, super u8, sub u16 x6
    pt: i16 x2 (or none)
    abilities: first u16, count u8
    sig: u64 x2 (precomputed)
  }
  class FaceTable {
    <<program, per card>>
    faces: first u16, count u8
    layout: u8 normal, split, flip, dfc, mdfc, meld, adventure, omen, prepare, prototype, room
    meld_partner: u16 card, result u8 face
  }
  class FaceDownProfile {
    <<program>>
    id: u8 plain, morph, manifest, disguise, cloak
    pt: 2/2, abilities: none or ward-2 routine
  }
  class CopyVal {
    <<4 B>>
    card: u16
    face: u8 (or face-down profile, high bit)
    patch: u8 (0 = none)
  }
  class Patch {
    <<store pool x32, 16 B>>
    parent: u8
    kind mask: u8 name, types, colours, pt, cost, abilities
    operands: 14 B
  }
  class ObjectFace {
    <<store, per object, 8 B>>
    face: u8
    cast_as: u8 normal, half, fused, inset, prototype, transformed, face-down
    down: u8 profile or 0
    flags: u8 flipped, merged, is-copy
    base: CopyVal (tokens and copies)
  }
  class Pile {
    <<store pool x16, 50 B>>
    obj: ObjRef
    len: u8
    comps: (card u16, owner u8, flags u8, face u8) x9
  }
  FaceTable "1" *-- "1..8" Face
  ObjectFace --> CopyVal
  CopyVal --> Patch
  Pile --> ObjectFace
```

Store cost at four seats: 8 B per object (4 KB for 512 slots, counted in
[01](01-store-identity-zones.md)), patches 0.5 KB, piles 0.8 KB, designations
inside the object's flag word and the header. Eight seats: the same pools,
sized again at G0.

### Algorithms

**Layer-0 values: which face is up.** One lookup per object in R; no branch per
frame beyond this table.

```mermaid
flowchart TB
  Z{zone and state} -->|token or copy| B[base CopyVal]
  Z -->|merged permanent| P[top component's face 730.2a;<br/>abilities of every component when the merge says so]
  Z -->|stack, cast as half| H[that half 709.3b]
  Z -->|stack, fused| F[both halves combined 709.4d]
  Z -->|stack or battlefield, inset or prototype| I[inset or prototype row 715.3b, 718.3b, 720.3b]
  Z -->|battlefield or stack, face index set| D[face index: back, flipped, melded 712.8d to g, 710.1b]
  Z -->|any zone, split card| C[combined halves 709.4]
  Z -->|otherwise| M[main face 712.8a, 715.4, 720.4, 722.4]
  B & P & H & F & I & D & C & M --> S1a[stage 1a]
```

**Stage 1a and 1b.** Copy entries apply in timestamp and dependency order;
each replaces the working `CopyVal` with its snapshot, then applies its own
patch on top (707.9). Stage 1b replaces the result with the face-down profile
when `down` is set (708.2), unless the copy effect copied a face-down object,
in which case the snapshot already holds the profile (707.2). The result is
`CHARS_COPY`.

```text
copy_snapshot(src):                      # at CeAdd time (707.2b) or as the static applies (707.2c)
  v = copiable value of src from chars    # stage-1b result of the source
  return v                                # 4 bytes; a later change to src does not reach it
make_copy_effect(src, exceptions):
  v = copy_snapshot(src)
  if exceptions: v.patch = new Patch(parent = v.patch, exceptions)   # 707.9b
  emit CeAdd{stage 1a, value v}
```

Cost: one table lookup for layer 0, one patch walk (rarely more than two links)
per copy entry. A patch with no live reference is freed when the last
`CeRecord` or base naming it ends.

**Face lifecycle of a transforming double-faced permanent.**

```mermaid
stateDiagram-v2
  [*] --> FrontHidden: in library or hand: main face only (712.8a)
  FrontHidden --> FrontStack: cast front face (712.11)
  FrontHidden --> BackStack: cast transformed (712.11a)
  FrontStack --> FrontBF: resolves, same face (712.13)
  BackStack --> BackBF: resolves back face up
  FrontHidden --> FrontBF: put onto battlefield (712.14)
  FrontHidden --> BackBF: put onto battlefield transformed (712.14a)
  FrontBF --> BackBF: Transform, new stamp (613.7g, 712.18)
  BackBF --> FrontBF: Transform
  FrontBF --> FaceDownBF: turn face down refused (712.16)
  FrontBF --> FrontHidden: leaves: new object, main face (400.7)
  BackBF --> FrontHidden: leaves
```

**Legality checks on face events** (each is a test inside the op; a refused
event emits nothing): transform or convert only a double-faced permanent that
is not a meld card and not face down, and not into an instant or sorcery face
(712.9, 712.10, 712.4c, 712.15a); never turn a double-faced or melded permanent
face down (712.16, 730.2j); a face-down merged permanent holding an instant or
sorcery stays face down and is revealed (730.2g); flipping is one way (710.4).

### Read-sets and write-sets

| Element | Reads (facets) | Writes (facets) |
|---|---|---|
| `Transform`, `Convert` (`SetFace` in [03](03-events-journal.md)) | `FACE`, `ZONE` | `FACE`, `CHARS_BASE`, `TIMESTAMP` |
| `TurnFaceUp`, `TurnFaceDown` | `FACE`, `CHARS_TYPES` of pile components | `FACE`, `CHARS_BASE`, `TIMESTAMP` |
| `Flip` | `FACE` | `FACE`, `TIMESTAMP` |
| `Meld` | `ZONE` of both cards | `ZONE`, `FACE`, `PILE`, `TIMESTAMP` |
| `Merge` (mutate) | `ZONE` | `PILE`, `FACE`; no `TIMESTAMP` (730.2c) |
| `Designate` (door, class level, solved, prepared) | none | `DESIGNATION` |
| `DayNight` | header spell counts of the previous turn | `DAY_NIGHT` |
| layer 0 and stages 1a, 1b | `FACE`, `ZONE`, `PILE`, `CE` copy records | `CHARS_COPY` |
| statics from level, station, class and chapter bands | `COUNTERS` (level, charge, lore), `DESIGNATION` | their own stage's facet |

### Incremental behaviour

A face event dirties `FACE` on one object, so R starts with that object. Its
dependents join R by the usual rule: entries whose filters read
`CHARS_COPY`-derived facets (name, types, colours) and copy entries whose
source is that object, but only for **static** copy effects (707.2c); a
resolution copy effect holds its snapshot and is not reached (707.2b).

### Cost and allocation

A frame adds no work per transition unless its face state changes. Transform,
flip and face-up cost one walk of R as in [06](06-layers.md). Copying a spell
is a `memcpy` of its stack record into a new slot with `is-copy` set. No
allocation: faces and profiles are program tables; patches and piles are
fixed store pools whose exhaustion is a declared capacity stall.

### Invariants and verify

`verify` re-derives layer 0 from the face table for every object and compares
`CHARS_COPY`. Asserts: an object outside the stack and battlefield has
`face = main` and `cast_as = normal` (712.8a, 715.4, 720.4); `flipped` never
clears while the object exists (710.4); a pile's `len` is at least 2; the top
component's token flag equals the object's token status (730.2d).

### Failure modes

| Case | CR | Handling |
|---|---|---|
| Copy of a copy with exceptions | 707.9b, 707.3 | the snapshot carries the patch chain |
| Copy effect from a static ability | 707.2c | snapshot taken each walk as the entry applies, not stored |
| Face-down permanent becomes a copy | 708.10 | 1a replaces the value, 1b reapplies the profile |
| Copy of a melded or transformed permanent | 707.8, 707.8a | snapshot names the face up; a token copy of a double-faced card keeps the card, so it can transform |
| Merged permanent leaves | 730.3, 712.21 | `ZoneMove` of the object moves every component; order choice is a `Choose` frame |
| Effect looks for the object a melded or merged permanent became | 712.21c, 730.3c | the move returns every new ObjRef, and the routine's follow register holds all of them |
| Room copies | 709.5b | half existence is part of `CopyVal` (face rows), door designations are not |

## How the reference engines do it

```mermaid
xychart-beta
  title "gorge coverage: rows and follows per group"
  x-axis ["707", "708", "709", "710", "711", "712", "714", "715", "716", "718", "719", "720", "721", "722", "730", "731"]
  y-axis "rows" 0 --> 60
  bar [33, 14, 22, 8, 9, 58, 13, 12, 8, 10, 6, 12, 7, 12, 18, 6]
  bar [19, 10, 20, 7, 9, 31, 12, 12, 7, 10, 4, 11, 4, 9, 7, 6]
```

Taller bar: rows; shorter: follows (`refs.py --stats 7`). 712 has 5 rows that
deviate (transform and face-down gates); 730 has 5 not implemented (face-down,
flip and transform components); 717 has no Attraction support at all.

| Engine | Where | Approach | Verdict | Evidence |
|---|---|---|---|---|
| gorge | [`Object.FaceIdx`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/state/object.go#L820), [`MergedCards`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/state/object.go#L892) | Card with a face list, a face index and a copied face held on the object; a copy swaps the face it reads | partial | Coverage: 707.9a and b exceptions limited to a set of kinds; transform has no meld, face-down or instant-face gate (712.4c, 712.9, 712.10 deviate); a double-faced card can be turned face down (712.16 deviates); merged face-down, flip and double-faced components not implemented (730.2f to j). |
| Forge | [`Card.addCloneState`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/card/Card.java#L4243), [`updateCloneState`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/card/Card.java#L4304), [`CardCopyService`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/card/CardCopyService.java#L140) | Each card holds named states (original, flipped, transformed, face-down, halves, inset); copy effects push clone states keyed by timestamp and the latest wins; face-down overrides any clone | correct for 613.2 ordering; others not established | Choosing the latest clone state is timestamp order within 1a, and the face-down check before the clone choice is 1b after 1a. Copy exceptions and pile handling were not read. |
| XMage | [`CopyEffect.apply`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/effects/common/CopyEffect.java#L89), [`BecomesFaceDownCreatureEffect`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/effects/common/continuous/BecomesFaceDownCreatureEffect.java#L103), [`PermanentImpl.transformed`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/permanent/PermanentImpl.java#L73) | Copy is a layer-1a continuous effect that writes the source's name, colour, cost, types and abilities onto the permanent after each reset; face-down is a 1b effect | partial | Sublayer placement is correct. The copy effect holds a copy of the source object taken when the effect starts, so 707.2b holds, but it writes fields one by one; exception handling is per effect class. |
| phase.rs | [`become_copy::resolve`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/effects/become_copy.rs#L20), [`apply_copy_sublayer_to_fixed_point`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/layers.rs#L7071), [`GameObject` face fields](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/game_object.rs#L726) | Copy is a layer-1 `CopyValues` modification with precomputed values; the copy sublayer re-runs until no new copy-granting static appears; face state is booleans plus a back-face record and a merged component list | not established | Structure matches CR 613.2; the behaviour of the fixed point and the boolean face flags across zone changes was not traced for this doc. |

## What we take and what we avoid

Take: phase.rs's copy as an ordinary stage-1a effect with a precomputed value,
and Forge's rule that face-down wins over any copy at the end of layer 1.
Avoid: per-frame state objects (Forge, gorge) and field-by-field copying
(XMage). A frame is a row; a copy is four bytes.

## Scenarios

| Scenario | Proves |
|---|---|
| Clone copies a creature that is itself a copy with an exception: copy has the exception | 707.9b, 707.3 |
| Original's power changes after it is copied: copy unchanged | 707.2b |
| Face-down 2/2 becomes a copy of a 4/4: still 2/2 face down; turned up, it is the copy | 708.10, 708.8 |
| Transform a creature with a +1/+1 pump on it: pump stays, new stamp | 712.18, 613.7g |
| Try to transform a meld card and a face-down double-faced permanent: nothing happens | 712.4c, 712.15a |
| Split card in hand has both names and combined mana value; on the stack only the cast half | 709.4, 709.3b |
| Adventure spell resolves to exile; later cast as the creature from exile | 715.3d, 715.4 |
| Prototype cast, then copied on the stack: copy is the prototype | 718.3c |
| Mutate onto a token: result is a token only if the token is on top | 730.2d |
| Melded permanent dies: two cards in the graveyard in the chosen order | 712.21a |
| Day becomes night when the previous active player cast no spells | 731.2a |

## Epics and stories

| Item | Kind | Label | Done when |
|---|---|---|---|
| Faces and copies | epic | area/faces | all scenarios above pass under `verify`; ledger covers 707 to 731 |
| Face table and layouts in `gx-compile::layout` | story | area/compile | every layout in the corpus lowers to rows |
| `CopyVal`, patches, stage 1a and 1b | story | area/layers | 707.2 to 707.9 and 708.2 scenarios pass |
| Face events and their checks | story | area/faces | 712 transform and face-down scenarios pass |
| Spell and ability copies, casting copies | story | area/cast | 707.10 to 707.12 scenarios pass |
| Piles: meld and mutate | story | area/faces | 712.21 and 730 scenarios pass |
| Band keywords: chapters, levels, classes, stations, doors | story | area/compile | 711, 714, 716, 721, 709.5 scenarios pass |
| Day and night | story | area/turn | 731 scenarios pass |

## Open questions

1. Attractions (717) and stickers (612.9, 613.7k): in or out of the committed
   scope list? The rule maps give them homes so the ledger counts them either way.
2. Patch pool size: 32 is a guess; copy chains with exceptions in real decks
   need measuring before G0.
3. Meld and merged piles leaving the battlefield: the owner's ordering choice
   (712.21a, 730.3a) is a decision every reference engine fixes silently. Do we
   offer it, or fix a canonical order and record a known approximation?

## Glossary additions

- **face table**: a card definition's rows of characteristics, one per face or alternative frame.
- **face state**: an object's face index, cast-as mode, face-down profile and flags in the store.
- **face-down profile**: a program row giving the characteristics of a face-down object (708.2).
- **copy value** (`CopyVal`): the 4-byte form of copiable values: card, face or profile, patch.
- **patch**: a store record of copy exceptions (707.9) that chains to an earlier patch.
- **pile**: the store record listing the components of a merged or melded permanent.
- Facets: `PILE`, `DAY_NIGHT`.

## Module map additions

None: faces and layouts are `gx-compile::layout`, face events are
`gx-core::event`, piles move through `gx-core::zone`, layer 0 and stage 1 are
`gx-view::chars`.
