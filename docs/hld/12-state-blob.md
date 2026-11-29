# State blob and cross-engine replication (HLD to LLD)

Cross-engine analysis rests on full state export: a game taken from any
engine is one **state blob** plus the **actions** and **random results** that
follow it. The blob is canonical (objects are ordered by what they are, never
by an engine's ids), full-information (every library in order, every hand,
every face-down identity) and small: at most 32 KB at four seats before
compression. A divergence found at **sync point** k re-runs from blob k-1
alone, and a result is certified A only when two non-family engines agree with
gaussian.

## Rules designed here

| CR | What this topic designs | Rule docs that point here |
|---|---|---|
| 400.2 | public and hidden zones: what the blob carries in full and what a seat view removes | `rules/400-zones.md` |
| 401.2, 404.2, 405.1, 406.3, 408.1 | which zones have an order the rules give (library, graveyard, stack) and which are unordered (hand, battlefield, exile, command) | `rules/400-zones.md` |
| 613.7 | timestamps carried as ranks, not engine clock values | `rules/613-layers.md` |
| 701.24a, 705.1, 706.1 | shuffles, coin flips and die rolls travel as explicit random results | `rules/701-keyword-actions.md`, `rules/705-706-coins-dice.md` |
| 117.3d, 101.4 | the sync point: a seat receiving priority, with turn order carried for APNAP | `rules/117-timing-priority.md` |
| 903.8, 903.10a | commander tax and commander damage as blob facets | [`rules/903-commander.md`](../rules/903-commander.md) |

This topic homes no rule id itself; it designs the data every other home must
be able to export and import.

## HLD

### Context

```mermaid
flowchart LR
  subgraph core[gx-core and gx-view]
    ST[(store)] --> SV[seat_view view]
    RNG[rng: Seeded or Scripted]
  end
  subgraph blob[gx-blob]
    CAN[canon<br/>canonical order] --> COD[codec<br/>sections, bytes]
    COD --> DIF[diff<br/>facet names]
    RED[redact<br/>blob to seat blob]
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
sequenceDiagram
  autonumber
  participant D as gx-oracle differ
  participant G as gaussian
  participant F as Forge harness
  participant X as XMage harness
  participant P as phase.rs harness
  participant B as gx-blob
  D->>G: load blob 0 (or a scenario start)
  D->>F: load blob 0
  D->>X: load blob 0
  D->>P: load blob 0
  loop each sync point k
    D->>G: apply actions and random results of k
    D->>F: same
    D->>X: same
    D->>P: same
    G-->>D: blob hash k
    F-->>D: blob hash k
    X-->>D: blob hash k
    P-->>D: blob hash k
    D->>D: hashes agree on each engine's coverage mask?
  end
  D->>B: on first disagreement at k: full blobs k-1 and k from all engines
  B-->>D: diff: facets that differ, per object, per engine
  D->>G: re-run from blob k-1 with verify and Full journal
  G-->>D: events between k-1 and k
```

Hashes are compared at every sync point; full blobs are exported only around
the first disagreement. A harness that cannot import a blob replays from
the game's start with the same actions and random results, which costs time
but not determinism (see the table under *How the reference engines do it*).

### Decisions

| Decision | Chosen | Alternatives | Why (refs) |
|---|---|---|---|
| Object names in the blob | canonical index (CIx) from colour refinement over the object graph | engine ids; ids assigned in creation order | engine ids differ between engines and between runs; creation order differs whenever an engine creates a hidden helper object (Forge effect cards, [`GameSnapshot`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameSnapshot.java#L72)) |
| Zone order | kept for library, graveyard, stack (CR 401.2, 404.2, 405.1); sorted canonically for hand, battlefield, exile, command | keep every engine's list order | order in an unordered zone is engine noise; keeping it makes every blob differ |
| Timestamps | ranks (0..n) over objects and effects together | engine clock values | CR 613.7 needs only order; engines count timestamps differently |
| Continuous effects | only effects that a resolved spell or ability created (CR 611.2), as (source, ability ordinal, locked values, duration, layer, rank) | every effect, including those from static abilities | static-ability effects follow from the objects and are re-derived by `ce`; exporting them would compare an engine's internals |
| Randomness | explicit results: a shuffle is the resulting order, a flip is a bit, a roll is a value | a seed | engines use different generators (Java `Random`, ChaCha20, Go `math/rand`); a seed replays alike only in one engine |
| Sync point | a seat receiving priority (CR 117.3) with no choice pending, plus game start and game end | every decision | every engine has priority; other decisions are asked in different orders and shapes ([`WaitingFor`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/types/game_state.rs#L17201), Forge `PlayerController` calls) |
| Hidden information | carried in full, with a known-to seat mask per hidden object | omit hidden zones | a replay needs every library order; the seat view is a redaction of the blob, not a separate export |
| Card identity | card key: Oracle name plus face index, interned in the blob's card table | set and collector number; engine card ids | Oracle name is the only identity all four engines and the front end share |
| Codec | fixed-width little-endian sections, each tagged with its facet | JSON; protobuf | fixed records make diff by facet direct and encode without allocation |
| History | a closed list of history facts the IR's conditions can read (spells cast this turn, lands played, life lost this turn, creatures died this turn, attacked this turn) | engine watchers verbatim | XMage keeps history in [`Watcher`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/watchers/Watcher.java) objects, Forge on cards; only a closed list can be compared |
| Certification | A: two of Forge, XMage, phase.rs agree with gaussian; gorge never counts alone | majority of all engines | gorge and gaussian share design lineage (family); agreement within a family proves little |

## LLD

### Data

```mermaid
classDiagram
  class Blob {
    magic GXB1, schema u16, cr_edition u32
    seats u8, card_table_len u16, objects u16
    hash u128 over all sections after the header
  }
  class CardTable {
    entries: Oracle name (utf-8, length-prefixed), face u8
    sorted by name bytes
  }
  class Turn {
    turn u16, active u8, step u8, priority u8
    passed mask u8, extra turns [seat u8; 8]
    starting seat u8, left mask u8
  }
  class Seat {
    life i32, poison u8, counters [(kind u8, n u16); 8]
    pool [(colour u8, n u8, restriction u16); 16]
    lands_played u8, designations u16
    commander_tax [u8; 2], commander_damage [u8; 16]
    history [u16; 12]
  }
  class ObjectRec {
    cix u16, card u16, face u8, zone u8, pos u16
    owner u8, controller u8, status u16
    counters [(kind u8, n u16); 4] + overflow
    damage u16, attached_to u16, copy_of u16
    rank u16, chosen u32, known_to u8
  }
  class StackRec {
    cix u16, kind u8, ability u8, controller u8
    modes u16, x i16, targets [u16; 4] + overflow
    paid u32
  }
  class PendingRec {
    source u16 or LKI index, ability u8, controller u8
    captured [u16; 4], delayed bit, expiry u8
  }
  class EffectRec {
    source u16 or LKI index, ability u8, layer u8
    rank u16, duration u8, locked set [u16] or filter bit
    values [i16; 4]
  }
  class Combat {
    attackers [(cix u16, target u16)], blockers [(cix u16, blocked u16)]
    damage order [u16]
  }
  class Knowledge {
    per hidden object: known_to seat mask
    per library: known positions
  }
  Blob *-- CardTable
  Blob *-- Turn
  Blob "1" *-- "2..8" Seat
  Blob "1" *-- "0..512" ObjectRec
  Blob "1" *-- "0..64" StackRec
  Blob *-- PendingRec
  Blob *-- EffectRec
  Blob *-- Combat
  Blob *-- Knowledge
```

Budget at four seats: header 32 B; card table about 4 KB (100 distinct cards
per deck, 4 decks, about 10 B per name after interning); seats 4 x 160 B;
objects 400 x 32 B = 12.8 KB; stack, pending, effects, combat and knowledge
about 3 KB in a busy turn. Total about 21 KB; the hard bound is 32 KB at four
seats and 52 KB at eight. An `ability` byte is the ordinal of the ability in
the card definition, which the IR numbers in Oracle text order, so every
engine can name it.

Status bits (u16): tapped, flipped, face down, phased out, transformed,
summoning sick (CR 302.6), attacking, blocking, monstrous, renowned,
suspected, saddled, commander, token, copy, LKI.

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
  4. sort by (zone class, key[final]); ties are objects with equal keys
     whose references are also equal: swapping them changes no byte
  5. CIx = sorted position; rewrite every reference to CIx
```

Step 4 is why canonical order needs no engine ids: two objects that remain
tied are interchangeable in every facet and every reference, so any order of
them gives the same bytes. Ranks (613.7) are recomputed from each engine's
own timestamp order after step 5.

**Encode**: write each section into a caller-provided buffer of 64 KB;
no allocation. **Decode** into a gaussian store: build the program from the
card table through the front end (cached per card set), allocate slots in CIx
order with incarnation 1, write facets through import events, rebuild
`EffectRec` entries as `ce` records that point at the source ability's
routine, then run `derive` once.

**Diff** (in `gx-blob::diff`): align sections by tag; align objects by a stable
key (zone, owner, card key, position in ordered zones, else key0) and pair the
rest greedily by fewest differing facets; print one line per differing facet:
`COUNTERS battlefield/seat1/<card key>#0 (+1/+1): 2 vs 1 [gaussian, xmage]`.

**Redact** to seat s (in `gx-blob::redact`): for every object in a hidden zone
or face down whose `known_to` lacks s, replace card, face and chosen values
with the unknown card key and keep zone, owner, position and the public status
bits; a library becomes its count plus the known positions; then re-canonicalise.

**Random results** (in `gx-core::rng`): the random source is a type parameter,
`Seeded` (a game's own play) or `Scripted` (replication). Every random draw
emits an event that carries its result: `Shuffled{zone, order}`,
`CoinFlipped{bit}`, `DieRolled{value}`, `RandomChosen{index}`. Under
`Scripted`, the draw reads the next result instead of the generator and fails
the transition if the kind differs.

### Read-sets and write-sets

| Element | Reads (facets) | Writes (facets) |
|---|---|---|
| export (`canon` + `codec::encode`) | all facets; `chars` only for summoning-sick and copy status | none |
| import (`codec::decode`) | none | all facets, through import events; generations reset |
| redact | `KNOWN_TO`, `ZONE`, `FACE_DOWN` | none (a new blob) |
| `rng` under `Scripted` | `RNG` cursor | `RNG` cursor, the zone order or value the result names |
| differ, per sync point | blob hash only | none |

### Incremental behaviour

```mermaid
stateDiagram-v2
  [*] --> Lockstep: blob 0 loaded in every engine
  Lockstep --> Lockstep: sync point k, hashes agree on coverage
  Lockstep --> Divergent: hashes disagree at k
  Divergent --> Narrow: export full blobs k-1 and k, diff facets
  Narrow --> Rerun: import blob k-1 in gaussian (and in engines that import)
  Rerun --> Diagnosed: events between k-1 and k name the first differing event
  Diagnosed --> [*]: scenario written from blob k-1 plus actions of k
  Lockstep --> Certified: game end, every sync point agreed
  Certified --> [*]
```

The blob is not maintained incrementally: canonical order depends on every
object, so a blob is built from scratch at each sync point where one is
needed. In lockstep runs only the hash is built, from the same buffer.

### Cost and allocation

| Step | Work | Allocation |
|---|---|---|
| export at four seats | about 200,000 instructions for `canon`, 20,000 for encode | none: fixed arrays `[u16; 512]` for keys, caller buffer |
| hash | one pass over at most 32 KB | none |
| import | front end for unseen cards (cached), then one event per facet | `alloc_scope!(blob.import)`: program build, pool `prog` |
| diff | linear in objects after the stable-key sort | `alloc_scope!(blob.diff)`: the report, pool `report` |
| harness messages | one line per action, one blob per export | `alloc_scope!(oracle.ipc)`: ring buffers, pool `ipc` |

An export costs about a fifth of one four-seat dirac transition (1,014,846
instructions), and it runs only in differential runs, so it never touches
the play budget.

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

| Case | CR | Handling |
|---|---|---|
| An engine cannot export a facet (for example pending triggers) | 603.3 | its coverage mask lacks that facet; the hash for that engine skips the section; certification needs the facet covered by two engines |
| A card one engine does not support | none | that engine abstains for the whole game; the run is certified only from the others |
| Random results run out or change kind | 701.24a, 705.1 | the transition fails with the sync point and draw index; never fall back to a seed |
| Two engines name the same rule state with different objects (Forge effect cards in the command zone) | 408.1 | the harness folds them into `EffectRec` before export |
| A face-down object whose identity an engine does not track | 708.2 | exported with the unknown card key and flagged; that facet leaves the coverage mask |
| A player who has left the game | 800.4a | the seat stays in the blob with the left bit set and no objects; see [multiplayer](13-multiplayer.md) |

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

Counts use only cells read at the pinned sha; a cell not read counts zero.
Forge's `GameSnapshot` and XMage's `GameState` are in-memory copies, not
exports, which the table makes plain.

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

| Scenario | Proves |
|---|---|
| Two identical tokens with different counters swap slots in a fork: equal blobs | canonical order ignores slots |
| Aura on one of two identical creatures: colour refinement separates the two | references enter canonical order |
| Shuffle with `Scripted` results in gaussian and the Forge harness: equal library order | random results replay across generators |
| Four-seat game, export at every sync point, import into a fresh store, export again: equal bytes | round trip |
| Face-down creature known to its controller only: redact to each seat equals that seat's `seat_view` | seat view agreement, CR 400.2 |
| Planted bug in a counter op at transition 4,000: differ names `COUNTERS` at sync point k and replays from k-1 in under one second | differential loop |

## Epics and stories

| Item | Kind | Label | Done when |
|---|---|---|---|
| State blob v1 | epic | area/blob | schema, codec, canon, diff and redact pass the scenarios above |
| Schema and codec with section tags | story | area/blob | encode and decode round trip on generated stores |
| Canonical order by colour refinement | story | area/blob | fork and slot-shuffle property tests pass |
| Diff by facet | story | area/blob | every facet tag prints a named line |
| Redact and seat view agreement under `verify` | story | area/blob | scenario runs check it every transition |
| Scripted random source and result events | story | area/core | gaussian replays a Forge shuffle order |
| Cross-engine harnesses | epic | area/oracle | four harnesses export blobs at sync points |
| gorge harness: export from `state.Game`, import by scripted start | story | area/oracle | blob 0 round trips through gorge |
| Forge harness: export walker, shuffle hook, scripted generator | story | area/oracle | 100 two-seat games lockstep with gaussian's coverage |
| XMage harness: export walker over `GameState`, shuffle patch | story | area/oracle | same |
| phase.rs harness: export from its JSON, `Placement` and `Outcome` draws scripted | story | area/oracle | same |
| Differ and certification ledger column | story | area/oracle | the ledger shows A, B, C or none per scenario |

## Open questions

1. Where reference engines cannot import a blob (XMage, Forge beyond the
   puzzle format), re-running from blob k-1 is gaussian-only. Is a replay
   from game start, with scripted random results, fast enough for divergences
   found deep in eight-seat games, or must the Forge and XMage harnesses gain
   importers?
2. The history list is closed. Which conditions in the IR read history the
   list lacks, and does a new history fact need a schema version bump each time?
3. Certification levels below A: should B (one non-family engine agrees) count
   toward a rule's ledger status, or only A?

## Glossary additions

- **sync point**: a point where the blob is compared: a seat receiving priority
  with no choice pending, the game's start and its end.
- **canonical index** (CIx): an object's position in the blob's canonical order; the only object name inside a blob.
- **card key**: Oracle name plus face index, the engine-neutral card identity in a blob's card table.
- **random result**: the explicit outcome of a random draw (a shuffle's order, a flip's bit, a roll's value) that a replay carries instead of a seed.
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
| `gx-core` | `rng::scripted` | the `Scripted` random source and result events | `op` |
