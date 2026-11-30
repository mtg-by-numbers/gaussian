# CR 701 Keyword actions: information and library order

Keyword actions that look at, reveal, search or reorder cards change who knows
what and in what order cards sit, rarely where they are. They emit `Reveal`
(adds seats to an object's known-by mask), `LookAt` (adds one seat),
`LibraryOrder` (a chosen library order), `Shuffle` (through `gx-state::rng`)
and `ZoneMove` for what leaves. The known-by mask is what `seat_view` and
determinisation read, so information is a facet like any other. Mechanisms:
[events, journal and determinism](../hld/03-events-journal.md),
[state blob and cross-engine replication](../hld/12-state-blob.md). Terms:
[glossary](../glossary.md).

## Mechanism

```mermaid
flowchart LR
  OP[SCRY op] -->|act| LA[LookAt top N]
  LA --> KN[(KNOWN)]
  OP --> CH{Choose: top or bottom}
  CH -->|permutation| LO[LibraryOrder]
  LO --> KN
  KN -.->|read| SV[seat_view]
  SH[search ends] --> SF[Shuffle]
  SF -->|clears| KN
```

Each event goes through `act`: replacements first, then `emit`, then triggers.
`LookAt` adds the looking seat to the `KNOWN` mask of the N cards; the
`Choose` frame splits them into top and bottom and orders each part. A search
ends with `Shuffle`, which draws from the random source, permutes the library
slots' physical fields (card, owner, commander marker) as one unit (D20) and
clears their `KNOWN` masks.

| Facet | Read | Written |
|---|---|---|
| `KNOWN` (seats that know an object) | `seat_view`, determinisation | `Reveal`, `LookAt`, `Conceal`, `Shuffle` |
| `ORDER`, and the physical slot fields under `Shuffle` | ops | `LibraryOrder`, `Shuffle`, `ZoneMove` |
| `RNG` | `Shuffle`, `Chance` | `Shuffle`, `Chance` |

Cost per transition: one event per looked-at group; `Shuffle` is a seeded
Fisher-Yates over at most 128 slots. No allocation.

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 701.4-701.4b | Behold: reveal a card from hand or choose a permanent | `gx-compile::keyword` routine: choice, `Reveal` | `compile` | follows 1, unknown 1 |
| 701.20-701.20e | Reveal: show cards to all players for a time | `gx-state::event` `Reveal` with a duration | `event` | unknown 1 of 6 |
| 701.22-701.22d | Scry: look at the top N, any to the bottom, rest on top in any order | `gx-core::exec` `SCRY` op: `LookAt`, choice, `LibraryOrder`; **not built**: `emit` folds neither `LibraryOrder` nor `LookAt` (`EmitError::Unsupported`), so the op is `Unsupported` and no card lowers to it | `op` | partial: several players scry one after another |
| 701.23-701.23j | Search: look through a zone for cards, find any number, may fail to find | `gx-core::exec` `SEARCH` op (`library`): a `LIBRARY` `Choose` over the searcher's own library's cards that pass the filter, `min` 0 unless the search names no quality and an exact count (701.23b), the finds in set register `s0`; the searcher's own library only (`engine:search another library`) | `op` | follows |
| 701.24-701.24g | Shuffle: randomise a library; shuffling a library with cards outside it | `gx-state::event` `Shuffle` through `gx-state::rng`; `SHUFFLE` after a search runs whatever the search found (701.24a, 701.23b) | `event` | follows 4, not-impl 2, unknown 1 |
| 701.25-701.25d | Surveil: top N, any to the graveyard, rest on top in any order | `SURVEIL` op: `LookAt`, choice, `ZoneMove`, `LibraryOrder`; **not built**, as scry | `op` | partial: marker set before the look |
| 701.29-701.29a | Fateseal: scry an opponent's library | `SCRY` op with the library owner operand | `op` | follows |
| 701.30-701.30d | Clash: each reveals the top card, compare mana values, each may bottom it | `gx-compile::keyword` routine over players in APNAP order | `compile` | partial: no opponent choice, not APNAP |
| 701.44-701.44d | Explore: reveal top; land to hand, else a counter and may mill | `gx-compile::keyword` routine | `compile` | partial: fixed order, not APNAP |
| 701.49-701.49d | Venture into the dungeon | seat dungeon record; `control::choose` room | `event` | follows |
| 701.50-701.50f | Connive: draw, discard, counter per nonland discarded | `gx-compile::keyword` routine | `compile` | partial: fixed order, not APNAP |
| 701.56-701.56a | Time travel: add or remove a time counter from each suspended card or permanent | `gx-compile::keyword` routine: choose any number, counters | `compile` | partial: misses granted suspend, offers cards with no counters |
| 701.57-701.57c | Discover N: exile until a nonland with mana value N or less, cast it or put it in hand | `gx-compile::keyword` routine; `control::cast` free cast; random bottom order through `Chance` | `compile` | deviates: bottom order not random |

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | coverage rows | scry, surveil, clash, explore, connive partial; discover deviates | Simultaneous actions by several players are run one after another or in a fixed order rather than APNAP; discover's bottom order is not random. |
| Forge | [`ApiType`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/ability/ApiType.java#L184) (`Scry`, `Surveil`, `Explore`, `Discover`) | not established | One effect class per action. |
| XMage | `PlayerImpl` scry and surveil | not established | Not read here. |
| phase.rs | `game/effects/` | not established | Not read here. |

## Scenarios

| Scenario | Proves |
|---|---|
| Two players scry at once: both look before either orders | 701.22c |
| Search for a card with a hidden quality: the seat may fail to find | 701.23 |
| Discover 3 into a land and two expensive spells: the rest go to the bottom in random order | 701.57a |
| Surveil 2, both to the graveyard: a "whenever you surveil" trigger fires once | 701.25 |
| Shuffle clears what every seat knew about the library's order | 701.24 |
