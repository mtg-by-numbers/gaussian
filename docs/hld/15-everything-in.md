# Everything in: deferred rules and their landing plans

Nothing is out of scope forever ([D23](00-decisions.md)). The 365 CR ids that
the rules docs mark `out-of-scope` today become 331 `deferred` ids in 16 groups,
each with a landing plan below, and 34 `definition` ids with no game effect.
Every deferred group lands only on capacity reserved now
([D24](00-decisions.md)): 8 of the 32 reserved event kinds, 5 facets, 10
zone-number blocks, 5 seat bytes, 7 header bytes, one slot field, one store pool
and two frame kinds.

A landing adds rows, tables and code; it never changes an existing record layout
or number, and a freeze test proves it. Terms: [glossary](../glossary.md).

## Rules designed here

<details>
<summary>Deferred rule groups and the rules docs that point here: 16 rows</summary>

| Group | CR ids | Count | Rules docs that point here |
|---|---|---:|---|
| Planechase | 901 to 901.15c, 116.2i, 706.7, 704.6f, 800.4p | 40 | [900-902](../rules/900-902-casual-variants.md), [116-117](../rules/116-117-special-actions-priority.md), [705-706](../rules/705-706-coins-and-dice.md), [703-704](../rules/703-704-turn-and-state-based-actions.md), [800](../rules/800-multiplayer.md) |
| Range of influence and attack direction | 801 to 801.18, 803 to 803.1b, 804 to 804.2 | 36 | [800-905](../rules/800-905-not-implemented.md) |
| Two-Headed Giant | 810 to 810.11, 119.1a, 119.4a, 704.6a, 704.6b | 32 | [800-905](../rules/800-905-not-implemented.md), [119](../rules/119-life.md), [703-704](../rules/703-704-turn-and-state-based-actions.md) |
| Team variants (Team vs. Team, Emperor, Alternating Teams) | 808 to 808.5, 809 to 809.7, 811 to 811.5 | 32 | [800-905](../rules/800-905-not-implemented.md) |
| Stickers and tickets | 123 to 123.9, 400.7m, 103.2d, 107.17, 107.17a | 31 | [122-123](../rules/122-123-counters-stickers.md), [400-408](../rules/400-408-zones.md), [100-105](../rules/100-105-general.md), [107-108](../rules/107-108-numbers-cards.md) |
| Shared team turns | 805 to 805.10f, 117.6, 502.2a, 121.2d | 29 | [800-905](../rules/800-905-not-implemented.md), [116-117](../rules/116-117-special-actions-priority.md), [500-505](../rules/500-505-turn-beginning-main.md), [121](../rules/121-drawing.md) |
| Archenemy | 904 to 904.13d, 703.4e, 704.6e, 505.3, 119.1e | 27 | [800-905](../rules/800-905-not-implemented.md), [703-704](../rules/703-704-turn-and-state-based-actions.md), [500-505](../rules/500-505-turn-beginning-main.md), [119](../rules/119-life.md) |
| Conspiracy and hidden agenda | 905 to 905.6, 116.2j, 103.2e, 702.106 to 702.106f | 24 | [800-905](../rules/800-905-not-implemented.md), [116-117](../rules/116-117-special-actions-priority.md), [100-105](../rules/100-105-general.md), [702-b](../rules/702-b-multiplayer.md) |
| Grand Melee | 807 to 807.5b | 21 | [800-905](../rules/800-905-not-implemented.md) |
| Subgames and their restarts | 730.1 to 730.6, 728.6, 728.7 | 18 | [724-730](../rules/724-730-control-designations-subgames.md) |
| Formats and limited | 100.5, 100.7, 206.4, 315.1, 903.12b, 903.13 to 903.13g | 13 | [100-105](../rules/100-105-general.md), [200-213](../rules/200-213-parts-of-a-card.md), [311-315](../rules/311-315-nontraditional-card-types.md), [903](../rules/903-commander.md) |
| Vanguard | 902 to 902.7, 119.1b | 11 | [900-902](../rules/900-902-casual-variants.md), [119](../rules/119-life.md) |
| Attractions and Contraptions | 701.45, 701.45a, 701.51 to 701.51c, 701.52, 701.52a, 505.5 | 9 | [701-choices](../rules/701-choices-and-faces.md), [500-505](../rules/500-505-turn-beginning-main.md) |
| Ante | 407 to 407.4, 800.4n | 6 | [400-408](../rules/400-408-zones.md), [800](../rules/800-multiplayer.md) |
| Host-imposed results | 104.3k, 104.4i | 2 | [100-105](../rules/100-105-general.md) |
| **Should be `definition`** | 201.1, 201.3c, 201.6, 203.1, 204.1, 206.1, 206.2, 206.5, 207.2b, 207.3, 213.1 to 213.1g, 306.4, 306.7, 733.1a, 733.1c, 800.3, 100.6, 100.6a, 100.6b, 724.5b, 714.1 to 714.5 | 34 | [200-213](../rules/200-213-parts-of-a-card.md), [300-310](../rules/300-310-card-types.md), [733-734](../rules/733-734-shortcuts-illegal-actions.md), [800](../rules/800-multiplayer.md), [100-105](../rules/100-105-general.md), [724-730](../rules/724-730-control-designations-subgames.md), [712-714](../rules/712-714-double-faced.md) |

</details>

The `definition` rows describe printing, presentation, retired rules or tournament
procedure; they constrain nothing the engine does. CR 714 (substitute cards) is
among them: the engine always holds the real double-faced or meld card, so a
substitute is a client rendering of the front face in hidden zones. CR 724.5b holds
by construction, because the engine poses only rules decisions.

## HLD

### Context

![Context](img/15-context.svg)

A deferred row names its group here. The landing change draws only on reserved
capacity, adds table rows and IR variants, and passes the freeze test; then its
rule-map rows flip from `deferred` to `not-impl`, and its passing scenarios flip
them to `follows` ([16](16-scenarios.md)). The ledger has no `designed` status.

### Inventory

![Deferred and definition ids by group: 365 ids, the team groups hold 150](img/15-inventory.svg)

Grouped by mechanic, the 72 `out-of-scope` rows across 24 rules docs hold 365 ids;
16 groups keep 331 of them `deferred`. The team groups (Range, 2HG, Teams, Shared
turns, Melee) hold 150 ids and share one hook, the seat's team field.

### Flow

![Flow](img/15-flow.svg)

A landing that needs capacity this page did not reserve stops and amends this page
first, so the reservation is visible before any record moves. Golden replays of
games that do not use the group must reproduce their hash chains bit for bit.

### Decisions

<details>
<summary>Full numbers: decisions, 8 rows</summary>

| Decision | Chosen | Alternatives | Why (refs) |
|---|---|---|---|
| Status for rules not yet built | `deferred` with a group and a landing plan | `out-of-scope`; silently absent | D23: nothing is out forever; a group name makes the work fileable |
| Hooks for team rules | the seat's `team` field exists from G0 and every team query goes through it; a seat's team defaults to itself | add teams when 2HG lands | an identity team map makes Free-for-All and 2HG one code path; no `if two_headed_giant` later (CR 805.4, 810.4) |
| Supplementary decks | each is a command-zone segment with its own zone number | one command zone with a tag per slot | CR 718.2, 901.4 and 904.4 keep them in the command zone; Forge does the same ([`PART_OF_COMMAND_ZONE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/zone/ZoneType.java#L38)) |
| Reserved zone numbers | fixed blocks from 64, 16 numbers per per-seat zone | numbers after 3N+4 | fixed numbers stay valid at every N, 16 seats included |
| Subgames | a caller-owned `Nest` of stores, one per depth; stores never point at each other | one store with a game id per slot | CR 730.1b: no effect crosses games; two whole stores keep every record format unchanged |
| Grand Melee | lands last, on a 16-seat build whose seat masks widen | cap at 8 seats forever | CR 807.1 normally uses it for ten or more players; widening is a per-N layout family, not a change to N of 8 or less |
| Card-level refusal | refusal kind `deferred` naming the group | refuse as `no-lowering` | the ledger counts cards blocked per group, so the order of work is by cards unlocked |
| Format legality | one 16-bit legality word per card in `gx-prog::format` | per-format card lists | a deck check is one load per card; adding a format uses a spare field |

</details>

## LLD

### Data

**Reserved event kinds** (ordinals 96 to 127 of the u8 kind, D24). Ordinals 63
to 95 stay free for ordinary growth; 96 to 127 are held for the deferred groups.

<details>
<summary>Full numbers: data, 9 rows</summary>

| # | Kind | Payload (a, b, c, cause, flags) | Write-set | Group | CR |
|---:|---|---|---|---|---|
| 96 | `StickerPut` | seat the owner, a obj, b place, c sheet and number | `STICKERS`, `TIMESTAMP` | Stickers | 123.3, 123.3d |
| 97 | `StickerRemove` | c sticker record | `STICKERS` | Stickers | 123.5 |
| 98 | `OwnerChange` | a obj, seat | `OWNER`, `CHARS_BASE` | Ante | 407.4, 800.4n |
| 99 | `SeatSetup` | seat, c team, range, hand and life modifiers | `TEAM` | Teams, Vanguard, Range | 805.2, 809.3a, 902.4, 902.5 |
| 100 | `SubgameBegin` | c Subgame frame offset, b seat mask | `NEST`, `CONTROL` | Subgames | 730.2 |
| 101 | `SubgameEnd` | b winner mask | `NEST`, `CONTROL` | Subgames | 730.1a, 730.5 |
| 102 | `MarkerPass` | seat from, b seat to | `MARKERS` | Grand Melee | 807.4c, 807.4d |
| 103 | `MarkerDrop` | b seat | `MARKERS` | Grand Melee | 807.4e, 807.4g |
| 104 to 127 | unassigned | | | slack for a group's surprise; claimed only by amending this page | |

</details>

**Reserved bucket ids** (`repl_index` and `trig_index` keep 128 dense ids,
`event::bucket::MAX`; D24). The refresh keeps its own words in the top five:

| Ids | Holder | What it holds |
|---|---|---|
| 0 to `bucket::COUNT` - 1 (67 today) | bucket keys in use | the entries whose kind a key names |
| `COUNT` to 122 | the deferred kinds and their extra classes | free; a deferred landing takes the next id and changes no record format (D23) |
| 123 to 126 | `repl_index` source-slot set | four E-bit sets, S bits: bit `si` is set when slot `si` has entries |
| 127 | `repl_index` kept counts | the slot-entry count (u16), then the commander byte (1, plus whether the build tested commanders) |

`const _: () = assert!(bucket::COUNT + KEPT <= bucket::MAX)` in
`repl_index/build.rs` guards the overlap: the day the deferred kinds push
`COUNT` past 123 the build breaks and the region layout is changed at that
point ([01](01-store-identity-zones.md), byte ledger).

Every other action a group needs reuses a kind: a planeswalk is `ZoneMove` plus
`TurnFaceUp` plus an `Act` id; setting a scheme in motion is the same; ante is
`ZoneMove` with a new cause; the planar die is `Chance` with purpose planar; a
team's shared life is `GainLife` and `LoseLife` on the team's cell.

**Appended codes** (no reservation needed, append-only and frozen): `ZoneMove`
causes `Ante`, `Subgame`; `Act` ids `Planeswalk`, `ChaosEnsues`, `SetInMotion`,
`Abandon`, `Visit`, `OpenAttraction`, `Assemble`, `Crank`, `RevealAgenda`;
`Chance` purpose `visit`; designations `PLANAR`, `EMPEROR`, `ARCHENEMY`,
`SPROCKET`; refusal kind `deferred`.

**Reserved facets** (41 of 64 used; these 5 make 46; `SEAT_MARKS`, bit 46, is the 47th, see 03):

| Facet | Holds | Group |
|---|---|---|
| `OWNER` | each slot's owner; 02's signature already names it, the catalogue lacks it | Ante (and every owner filter) |
| `STICKERS` | the sticker pool | Stickers |
| `TEAM` | the seat reserve's team, range and modifier bytes, and the header's options | Teams, 2HG, Shared turns, Range, Vanguard |
| `MARKERS` | the header's turn markers and removal mask | Grand Melee |
| `NEST` | the header's nest depth and the Subgame frame's result | Subgames |

**Reserved zone numbers** (zone is a u8; today's numbers end at 3N+3, 27 at eight
seats and 51 at sixteen). Seat `s` of a per-seat zone is block start plus `s`.

<details>
<summary>Full numbers: data, 9 rows</summary>

| Zones | Numbers | Signature zone bit | Group | CR |
|---|---|---|---|---|
| ante | 64 | spare bit 7 becomes ante | Ante | 407.2 |
| subgame held | 65 | none | Subgames | 730.2, 730.4a |
| extra stacks 2 to 4 | 66 to 68 | stack | Grand Melee | 807.5 |
| Attraction deck | 80 to 95 | command | Attractions | 718.2, 701.51b |
| junkyard (a pile, not a zone; a segment for order) | 96 to 111 | command | Attractions | 718.6a |
| scheme deck | 112 to 127 | command | Archenemy | 904.4 |
| planar deck | 128 to 143 | command | Planechase | 901.4 |
| Contraption deck | 144 to 159 | command | Contraptions | 701.45 |
| scrapheap (not in the CR; the Unstable pile for Contraptions) | 160 to 175 | command | Contraptions | 701.45a |

</details>

**Store records.** The seat record's 7 reserve bytes, the header's 15 reserve
bytes and 2 of the slot's 8 reserve bytes are carved as below. A carve renames
reserve bytes in place; no other field moves. Each grid starts at an 8-byte boundary
and shows the one existing field before the reserve, so every multi-byte field sits
at its natural alignment.

![Seat record bytes 88 to 95, 8 bytes](img/15-seat-reserve.svg)

![Store header bytes 48 to 63, 16 bytes](img/15-header-reserve.svg)

![Slot reserve, 8 bytes](img/15-slot-origin.svg)

The sticker pool is a new store region of 16-byte records, 8 per seat (32 at four
seats, 64 at eight); overflow is a capacity stall. 01 adds it to the ledger.

![Sticker record, 16 bytes](img/15-sticker.svg)

The `Subgame` frame sits in the main game's control stack above the `Resolve`
frame of the effect that started the subgame.

![Subgame frame, 24 bytes](img/15-frame-subgame.svg)

**Reserved frame kinds** (the frame header's kind is a u8 index into 04's table):
`Subgame` and `Melee`, appended after 04's last frame.

**Reserved opcodes** (the op's u8 opcode, [02](02-ir-program-filters.md)'s op
catalogue; D24). 0x00 to 0x9F hold today's nine op groups and 0xA0 to 0xBF are
free for ordinary growth. 0xC0 to 0xFF is eight blocks of 8, one per deferred
group below; a group claims its block only by amending this page.

<details>
<summary>Full numbers: data, 8 rows</summary>

| Opcodes | Group | Landing plan |
|---|---|---|
| 0xC0 to 0xC7 | free: stickers have 0xE0 to 0xE2 | [Stickers and tickets](#stickers-and-tickets-31-ids) |
| 0xC8 to 0xCF | Ante | [Ante](#ante-6-ids) |
| 0xD0 to 0xD7 | Subgames | [Subgames](#subgames-and-their-restarts-18-ids) |
| 0xD8 to 0xDF | Planechase | [Planechase](#planechase-40-ids) |
| 0xE3 to 0xE7 | Archenemy | [Archenemy](#archenemy-27-ids) |
| 0xE8 to 0xEF | Attractions and Contraptions | [Attractions and Contraptions](#attractions-and-contraptions-9-ids) |
| 0xF0 to 0xF7 | Conspiracy and hidden agenda | [Conspiracy](#conspiracy-and-hidden-agenda-24-ids) |
| 0xF8 to 0xFF | Grand Melee, teams, unassigned | [Grand Melee](#grand-melee-21-ids) |

</details>

### Landing plans

Each table is one group's whole plan. "Proves" scenarios cite their CR ids.

#### Two-Headed Giant (32 ids)

<details>
<summary>Full numbers: two-Headed Giant (32 ids), 11 rows</summary>

| Needs | What |
|---|---|
| CR ids | 810.1 to 810.11, 119.1a, 119.4a, 704.6a, 704.6b; depends on shared team turns (810.2) |
| Event kinds | `SeatSetup` (99) at game start; life and poison reuse `GainLife`, `LoseLife`, `AddCounters` on the team's cell |
| Facets | `TEAM` |
| Zones | none |
| Frames | none new; `Priority` counts live teams, which equals live seats while each seat is its own team |
| Seat fields | `team`; life totals and poison read and write the cell of `team(s)` (810.9, 810.10), while `LIFE_TALLY` stays per seat: each player still gains and loses life (810.9a), so "if an opponent lost life this turn" and "each opponent loses 2 life" count players, and only the total is the team's |
| Store pools | none |
| IR constructs | none: "you", "your team" and "each opponent" resolve through `team(s)` |
| Program tables | format row Two-Headed Giant: life 30 (119.1a), poison 15 (704.6b), first team skips its draw (810.6) |
| Scenarios | team at 0 life loses together (704.6a); paying life splits across teammates (119.4a, 810.9b); "each opponent loses 2 life" takes 4 from a team and tallies 2 per seat (810.9a); poison 15 (810.10d); concession removes the team (810.8b) |
| Why no record changes | the team byte and `TEAM` facet are reserved; with no teams `team(s) = s` and every existing replay is unchanged |

</details>

#### Shared team turns (29 ids)

<details>
<summary>Full numbers: shared team turns (29 ids), 11 rows</summary>

| Needs | What |
|---|---|
| CR ids | 805 to 805.10f, 117.6, 502.2a, 121.2d |
| Event kinds | none new; `TurnBegin` names the active team's first seat |
| Facets | `TEAM` |
| Zones | none |
| Frames | `Turn` unchanged; `Priority` uses its reserved `team_passed` seat mask ([04](04-control-stack.md)): a seat's pass sets its bit, a team counts as passed when every live teammate's bit is set, and any action clears the acting team's bits (805.5, 117.4); "active player" tests are `team(s) == team(active)` (805.4a, 805.9) |
| Seat fields | `team`; header `options` bit shared turns |
| Store pools | none |
| IR constructs | none |
| Program tables | turn-based action rows read the options bit: each team member draws (805.4b, 121.2d), team priority (805.5, 117.6), attacks against a team (805.10a to 805.10f) |
| Scenarios | both teammates draw in order (121.2d); a team passes only when both pass (805.5b); "each player's upkeep" triggers twice (805.4d) |
| Why no record changes | an option bit, the reserved team byte and the `Priority` frame's reserved `team_passed` mask; with no shared turns each team is one seat and the mask agrees with the pass counter |

</details>

#### Team variants: Team vs. Team, Emperor, Alternating Teams (32 ids)

<details>
<summary>Full numbers: team variants: Team vs. Team, Emperor, Alternating Teams (32 ids), 11 rows</summary>

| Needs | What |
|---|---|
| CR ids | 808 to 808.5, 809 to 809.7, 811 to 811.5 |
| Event kinds | `SeatSetup` (99) |
| Facets | `TEAM` |
| Zones | none |
| Frames | none new |
| Seat fields | `team`, `range` (809.3a); designation `EMPEROR` |
| Store pools | none |
| IR constructs | none |
| Program tables | format rows: team win and loss from the emperor (809.5a to 809.5c), alternating turn order (811.3), shared resources rule (809.7) |
| Scenarios | emperor loses, team loses (809.5b); attack only reachable opponents (809.3c); alternating team turn order (811.3) |
| Why no record changes | same reserved bytes as 2HG; designations are appended ids |

</details>

#### Range of influence and attack direction (36 ids)

<details>
<summary>Full numbers: range of influence and attack direction (36 ids), 11 rows</summary>

| Needs | What |
|---|---|
| CR ids | 801 to 801.18, 803 to 803.1b, 804 to 804.2 |
| Event kinds | `SeatSetup` (99) sets `range` |
| Facets | `TEAM` (range lives beside team) |
| Zones | none |
| Frames | `DeclareAttackers` reads the options bits attack left and attack right (803.1a, 803.1b); deploy is `ControlChange` to a teammate (804.2) |
| Seat fields | `range`; 0xFF unlimited, so every range test is true today |
| Store pools | none |
| IR constructs | none; `gx-core::target` and `control::choose` filter by `in_range(seat, obj)` (801.4, 801.5) |
| Program tables | format rows with range 1 or 2; the leaving rules of 801.10 and 801.14 as `Game` frame rows |
| Scenarios | an Aura cannot enchant out of range (801.8); "you win" with opponents out of range (801.14); restart involves everyone (801.17, 728.7) |
| Why no record changes | `in_range` exists from G0 and returns true for 0xFF; the check moves no field |

</details>

#### Grand Melee (21 ids)

<details>
<summary>Full numbers: grand Melee (21 ids), 11 rows</summary>

| Needs | What |
|---|---|
| CR ids | 807 to 807.5b; Planechase in Grand Melee, 901.14 to 901.14b, rides on it |
| Event kinds | `MarkerPass` (102), `MarkerDrop` (103) |
| Facets | `MARKERS` |
| Zones | extra stacks 66 to 68 (807.5) |
| Frames | `Melee` at the control stack's base holds one sub-stack per marker and picks the next decision's sub-stack (807.5a, 807.5b) |
| Seat fields | `range` (807.2a) |
| Store pools | none; control stack capacity is sized per marker at G0 |
| IR constructs | none |
| Program tables | format row with N of 16, attack left on (807.2b) |
| Scenarios | markers four seats apart (807.4b); a marker waits for its gap (807.4d); a departed marker holder (807.4e to 807.4g) |
| Why no record changes | the 16-seat build is a new layout family: seat masks widen from u8 to u16 by the same rule that doubles slots, while every layout at N of 8 or less stays frozen |

</details>

#### Planechase (40 ids)

<details>
<summary>Full numbers: planechase (40 ids), 11 rows</summary>

| Needs | What |
|---|---|
| CR ids | 901 to 901.15c, 116.2i, 706.7, 704.6f, 800.4p |
| Event kinds | none new: `Chance` purpose planar (706.7), `ZoneMove` within command segments, `TurnFaceUp`, `Act` `Planeswalk` and `ChaosEnsues`, `Designate` `PLANAR` |
| Facets | `DESIGNATION` (planar controller), `TALLY` (rolls this turn) |
| Zones | planar deck 128 to 143 |
| Frames | none; the planar die is a special action in `legal` (116.2i) whose cost reads the tally |
| Seat fields | none; header `planar_ctl` (901.6, 800.4p) |
| Store pools | none |
| IR constructs | trigger events "whenever you planeswalk", "whenever chaos ensues" (901.9b, 901.11) |
| Program tables | plane and phenomenon cards; format row with the planar option bit; the single planar deck option (901.15) |
| Scenarios | the die costs one more each roll this turn (116.2i); a phenomenon leaves by SBA (704.6f); the planar controller leaves (800.4p, 901.10) |
| Why no record changes | reused kinds, a reserved zone block and a reserved header byte |

</details>

#### Archenemy (27 ids)

<details>
<summary>Full numbers: archenemy (27 ids), 11 rows</summary>

| Needs | What |
|---|---|
| CR ids | 904 to 904.13d, 703.4e, 704.6e, 505.3, 119.1e |
| Event kinds | none new: `ZoneMove`, `TurnFaceUp`, `Act` `SetInMotion` and `Abandon` |
| Facets | `TEAM`, `DESIGNATION` (`ARCHENEMY`) |
| Zones | scheme deck 112 to 127 |
| Frames | none; a turn-based action row after the archenemy's precombat main begins (904.9, 505.3, 703.4e) |
| Seat fields | `team` (904.2); Archenemy Commander shares team life (904.13b) |
| Store pools | none |
| IR constructs | "when you set this scheme in motion"; ongoing supertype (904.11) |
| Program tables | format rows Archenemy (life 40, 119.1e), Supervillain Rumble (904.12), Archenemy Commander (904.13) |
| Scenarios | a non-ongoing scheme is abandoned by SBA (704.6e); an ongoing scheme stays (904.11); the archenemy takes the first turn (904.6) |
| Why no record changes | reused kinds, a reserved zone block, the reserved team byte |

</details>

#### Vanguard (11 ids)

<details>
<summary>Full numbers: vanguard (11 ids), 11 rows</summary>

| Needs | What |
|---|---|
| CR ids | 902 to 902.7, 119.1b |
| Event kinds | `SeatSetup` (99) sets the modifiers |
| Facets | `TEAM` |
| Zones | none: the vanguard card is in the command zone (902.6) |
| Frames | `Game` reads `life_mod` and `hand_mod` at start and at restart (902.4, 902.5) |
| Seat fields | `hand_mod`, `life_mod` |
| Store pools | none |
| IR constructs | none beyond the card's abilities |
| Program tables | vanguard cards; format row Vanguard |
| Scenarios | starting life 20 plus the modifier (902.4); maximum hand size 7 plus the modifier (902.5b); mulligan to the modified size (902.5a) |
| Why no record changes | reserved seat bytes |

</details>

#### Conspiracy and hidden agenda (24 ids)

<details>
<summary>Full numbers: conspiracy and hidden agenda (24 ids), 12 rows</summary>

| Needs | What |
|---|---|
| CR ids | 905 to 905.6, 116.2j, 103.2e, 702.106 to 702.106f |
| Event kinds | none new: `TurnFaceDown`, `TurnFaceUp`, `LinkSet` for the secretly named card, `Act` `RevealAgenda` |
| Facets | `FACE_DOWN`, `KNOWN`, `LINK` |
| Zones | none: conspiracies go to the command zone (905.4) |
| Frames | none; the reveal is a special action in `legal` (116.2j) |
| Seat fields | none |
| Store pools | none |
| IR constructs | hidden agenda and double agenda as keyword rows (702.106a to 702.106f); draft-time abilities as setup facts (905.2) |
| Program tables | conspiracy cards; a per-seat setup list of draft facts read at game start |
| Redaction | the secretly named card is a linked-ability record value; `seat_view` and `gx-blob::redact` blank the value of every linked-ability record whose owning slot is hidden from the viewer (`known` lacks the seat), not only the slot's `card` and `face` ([12](12-state-blob.md)) |
| Scenarios | the named card is hidden from opponents until revealed (702.106b), in the seat view and the redacted blob alike; revealing is a special action (116.2j) |
| Why no record changes | existing kinds and facets; draft facts arrive as setup input |

</details>

#### Stickers and tickets (31 ids)

<details>
<summary>Full numbers: stickers and tickets (31 ids), 11 rows</summary>

| Needs | What |
|---|---|
| CR ids | 123 to 123.9, 400.7m, 103.2d, 107.17, 107.17a |
| Event kinds | `StickerPut` (96), `StickerRemove` (97); tickets are `AddCounters` on a seat with counter id `TICKETS` (5) |
| Facets | `STICKERS`; `chars` reads it as layer 3, 6 and 7 inputs that are not copiable values (123.1) |
| Zones | none: the sheets of a player lie face up in the command zone, as emblems do (103.2d, 123.2c) |
| Frames | none |
| Seat fields | none (tickets are a this-game fact of the seat, as energy past its byte) |
| Store pools | the sticker pool, 16-byte records |
| IR constructs | "put a sticker", ticket costs (123.3c), "sticker" counts (123.6d, 123.6e) |
| Program tables | `Program::sticker_sheet`, `name_words` and `name_of` (`gx_prog::sticker`) |
| Scenarios | a sticker stays across a public-to-public move (400.7m, 123.5); not on an object you do not own (123.3b); a ticket cost paid once (123.3d) |
| Why no record changes | a reserved pool, reserved kinds and facet; `chars` gains an input, not a field |

</details>

Stickers are in (123.1 to 123.9 but 123.5c). A sheet is a card id of the program with ten stickers, numbered 0 to 9:
three words, three of art, two abilities, two sizes. As the game starts the first three sheets of a player's shuffled
cards go to the command zone, face up; the others leave the game for every seat (123.2a). Three or fewer sheets are the
limited game's (123.2b); a deck with more must have ten different ones.

A sticker on an object is one row of the pool: the object, the sheet, the sticker's number, the place of its word and
its timestamp. `gx_state::event::emit::sticker` keeps the rows with the object as it moves between public zones (400.7m)
and frees them as it goes to a hidden one (123.5); the status bit `STICKERED` of the slot says whether the object has one.
`gx_view::ce::sticker` gives each row the entries of its static ability: layer 3 for a word, 6 for an ability and
7b for a size (123.6 to 123.8), stamped with the later of its own timestamp and the object's (613.7k). They are not
copied (123.1).

A name made by stickers has no id in the program unless a card has those very words. It is then a number from
`0xF0000000` on, which no card name reaches: how many words it has and 23 bits of a hash, with 32 more bits beside it.
One walk that finds the same number with two different values beside it stops the game, so no two names are taken for
one. A name that was noted earlier and is compared later is compared by its number alone.

A put is also heard as the acts `STICKERED` and, by its kind, `NAME_STICKERED`, `ART_STICKERED` or `ABILITY_STICKERED`
(`act_kind` 43 to 46), staged after it by `PUT_STICKER` when an ability of the program asks: the seat is the object's
owner, who puts every sticker (123.3b), and the act's number is the kind. `COUNT_STICKERS` counts what is printed on the
stickers: name stickers on an object, those of so many letters, a letter in them (123.6d), the different vowels of the one
that the same body put (123.6e), and the powers and toughnesses on what a player controls (123.8a). A static counts its
source's in the counters form of a count (`gx_prog::count::stickers_arg`). An object that leaves keeps what it had for
such an ability in the LKI spill's kind 16 (608.2h).

**Known limits.** When a melded permanent leaves, the first of its cards keeps the stickers; its owner should choose
(123.5c). The pool holds eight stickers a seat (32 at four seats, whoever put them); the next one stops the game with a
counted capacity stall.

#### Attractions and Contraptions (9 ids)

<details>
<summary>Full numbers: attractions and Contraptions (9 ids), 11 rows</summary>

| Needs | What |
|---|---|
| CR ids | 701.45, 701.45a, 701.51 to 701.51c, 701.52, 701.52a, 505.5 (718 and 702.159 already have homes) |
| Event kinds | none new: `ZoneMove`, `TurnFaceUp`, `Chance` purpose visit, `Act` `Visit`, `OpenAttraction`, `Assemble`, `Crank` |
| Facets | `DESIGNATION` (`SPROCKET`) |
| Zones | Attraction deck, junkyard, Contraption deck, scrapheap |
| Frames | none; roll to visit is a turn-based action row (505.5) |
| Seat fields | none |
| Store pools | none |
| IR constructs | visit abilities, "open an Attraction", "assemble a Contraption" |
| Program tables | Attraction and Contraption cards with lit numbers and sprockets; deck rules (718.2a, 718.2b) |
| Scenarios | the visit roll triggers only matching lit numbers (701.52a); an Astrotorium card goes to the junkyard instead of a graveyard (718.6) |
| Why no record changes | reserved zone blocks and appended codes |

</details>

Attractions are in (718, 701.51, 701.52, 702.159); Contraptions are not. One printing of each card: the
numbers lit up are those of the printing the card data names, though CR 718.1 lets others have other
numbers. All of it reads the lights in one place (`gx_view::attraction::lights`). A copy of an Attraction
has the lights of the card it copies (702.159a, 707.2); only a card with the back itself goes to the
junkyard (718.6), so a token or an ordinary card that copies one goes to the graveyard.

#### Ante (6 ids)

<details>
<summary>Full numbers: ante (6 ids), 11 rows</summary>

| Needs | What |
|---|---|
| CR ids | 407 to 407.4, 800.4n |
| Event kinds | `OwnerChange` (98); ante itself is `ZoneMove` cause `Ante` (407.4) |
| Facets | `OWNER` |
| Zones | ante 64 |
| Frames | `Game` start antes the top card when the option bit is on (407.2) |
| Seat fields | none; header `options` bit ante |
| Store pools | none |
| IR constructs | "exchange ownership", "remove from your deck before playing if not playing for ante" (407.3) |
| Program tables | format legality: ante cards legal only in the ante option |
| Scenarios | ante zone objects stay when their owner leaves (800.4n); ownership exchange survives a zone move |
| Why no record changes | reserved zone, kind and facet; the slot's owner field exists |

</details>

#### Subgames and their restarts (18 ids)

<details>
<summary>Full numbers: subgames and their restarts (18 ids), 11 rows</summary>

| Needs | What |
|---|---|
| CR ids | 730.1 to 730.6, 728.6, 728.7 |
| Event kinds | `SubgameBegin` (100), `SubgameEnd` (101); `ZoneMove` cause `Subgame` |
| Facets | `NEST` |
| Zones | subgame held 65 (730.2, 730.4a) |
| Frames | `Subgame` (24 bytes) |
| Seat fields | none; header `nest_depth` |
| Store pools | none in the store; the caller's `Nest` holds one store and one `derived` per depth |
| IR constructs | "play a subgame", winner and loser references (730.1a) |
| Program tables | none new; the program is shared by every depth |
| Scenarios | main-game leave triggers wait for the main game (730.4a); counters stay in their game (730.4b); a restarted subgame leaves the main game alone (728.6) |
| Why no record changes | a second whole store, not a field in the first; the slot's carved `origin` is a physical field |

</details>

#### Formats and limited (13 ids)

<details>
<summary>Full numbers: formats and limited (13 ids), 7 rows</summary>

| Needs | What |
|---|---|
| CR ids | 100.5, 100.7, 206.4, 315.1, 903.12b, 903.13 to 903.13g |
| Event kinds, facets, zones, frames, seat fields | none |
| Store pools | none |
| IR constructs | none |
| Program tables | `gx-prog::format` rows and the legality word; limited rows (Commander Draft 903.13) with pool-based deck checks |
| Scenarios | a 40-card limited deck passes (100.5); a Commander Draft deck of 60 passes (903.13); a conspiracy in a constructed deck fails (315.1) |
| Why no record changes | the format row is defined at G0 with every column a variant needs |

</details>

#### Host-imposed results (2 ids)

| Needs | What |
|---|---|
| CR ids | 104.3k, 104.4i |
| Event kinds | none: `SeatLeaves` cause `Penalty` and `GameOver` with an empty winner mask |
| Frames | none; `gx-server::session` submits the result as a host action |
| Scenarios | an agreed draw ends the game with no winner (104.4i) |
| Why no record changes | appended `SeatLeaves` cause |

### Algorithms

**Team lookup** (every life, poison, active-player and opponent query):

![Algorithms](img/15-algorithms.svg)

One byte load and a compare. With no team variant every seat's team is itself,
so the branch always takes "own cell" and the existing behaviour is unchanged.

**Subgame nest** (CR 730): three participants exchange messages.

![Algorithms](img/15-algorithms-2.svg)

The caller owns `Nest`: an array of D stores and D `derived` buffers (D = 2 by
default, one subgame deep; a deeper Shahrazad is a capacity stall until D is
raised). The subgame store references main-game cards only by the integer
`origin` in each slot; the main store references the subgame only through the
`Subgame` frame's seed, seat mask and result. A fork copies all D buffers; the
blob nests the subgame's L1 blob as a `NEST` section.

**Freeze test** (`tools/spike/freeze_check.py`, one of `check.py`'s steps, so the
gate's static group runs it):

```text
lock = read("layouts.lock")            ; R/F lines: record, size, field, offset, width, kind
                                       ; E lines: enum, name, ordinal; X lines: reserved ordinal ranges
now  = describe every [record] in docs/hld/layouts/*.toml, and every machine-readable enum
       in docs/hld/spec/ and layouts/ (event_kind, facet_bit, chars_field, signature_bit)
for each record or field in lock:
    n = now[key]                       ; missing, resized or renamed = fail
    if n.offset != e.offset or n.width != e.width or n.kind != e.kind: fail unless e.kind == reserve
    if e.kind == reserve and n.kind != reserve: n must sit inside e's bit span (a carve)
for each enum: every locked (name, ordinal) is still there; no used ordinal sits in a reserved range
`--write` appends new entries and applies carves; it never rewrites a locked line
```

The lock covers the TOML specs, which the Rust layouts are generated from; Rust-only
tables (causes, `Act` ids, opcodes, refusal kinds, blob section tags) are guarded by their own
ordinal tests.

Cost: linear in records, a few milliseconds; it runs in every precheck (`check.py`).

### Read-sets and write-sets

<details>
<summary>Full numbers: read-sets and write-sets, 8 rows</summary>

| Element | Reads (facets) | Writes (facets) |
|---|---|---|
| `StickerPut`, `StickerRemove` | `ZONE`, `OWNER` | `STICKERS` |
| `OwnerChange` | `ZONE` | `OWNER`, `CHARS_BASE` |
| `SeatSetup` | none | `TEAM` |
| `SubgameBegin`, `SubgameEnd` | `ZONE`, `ORDER` | `NEST`, `CONTROL` |
| `MarkerPass`, `MarkerDrop` | `SEAT_STATUS`, `TURN` | `MARKERS` |
| team lookup | `TEAM` | none |
| `in_range` | `TEAM` | none |
| `chars` sticker input | `STICKERS` | chars fields `CHARS_NAME`, `CHARS_ABILITIES`, `CHARS_PT` |

</details>

### Incremental behaviour

`TEAM` is written once at game start, so its generation never moves in play and
the team lookup adds no refreshes. A sticker dirties one slot's `chars` entry.
`NEST` changes twice per subgame. No group adds a view; Grand Melee adds one
`cast_cand` and `legal` pass per sub-stack.

### Cost and allocation

No group adds work to a game that does not use it beyond one team-byte load per
seat query. `gx-core` and `gx-view` allocate nothing for any group. The `Nest`
buffers are the caller's: `gx-server::session` and `gx-search::fork` take them
from `alloc_scope!(nest)`, listed in the sign-off file, from a buffer pool.

### Invariants and verify

- `verify` recomputes every view in every store of the `Nest` and compares.
- Assert `team(team(s)) == team(s)`; a team's cell seat is its lowest seat.
- Assert no slot of the subgame store has `origin` outside the outer store's slots.
- Assert a zone number in a reserved block is used only once its group's format row is live.
- `freeze_check.py` and the ordinal test pass; golden replays of unchanged games are bit-identical.

### Failure modes

| Case | CR | Handling |
|---|---|---|
| A subgame inside a subgame beyond D | 730.6 | capacity stall, counted |
| A sticker pool full | 123.3 | capacity stall, counted |
| A card needs a group that has not landed | 100.7 | refusal kind `deferred` naming the group; the card is not in the pool |
| A landing needs capacity not on this page | none | the freeze test or review fails; amend this page first |
| Grand Melee at N of 8 or less | 807.1 | the format row refuses the seat count |

## Card coverage by format

![Card coverage by format](img/15-card-coverage-by-format.svg)

Every Oracle card, every face, enters `gx-front::ogram`. Each card either lowers
to the published IR or is refused with a kind (02's kinds plus `deferred`), and
`refusals.tsv` only shrinks. The ledger reports, per format, cards in the pool,
cards refused as `deferred` by group, and cards refused for any other kind.

**Legality word** in `gx-prog::format`: 16 bits per card, two bits per format
(not legal, legal, restricted, banned). The word comes from the face release's
own statuses: `gx-front::ogram::Release::legalities` reads the Oracle
snapshot's `legalities` per card (legal 1, restricted 2, banned 3, anything else
0, in the field order below), and `gx-bench` packs them into each card's
`DeckFacts::legality` when it builds a program; a card the snapshot does not list
gets the empty word. The deck check (`format::deck::check`) then refuses a card
banned or not legal in its row's field (CR 100.2a). A game's program is linked
from its deck lists (`gx-bench::real_cmdr::link`: the pool loaded once, the
lists' cards compiled once per table, at most 1,023 cards). A `--play N` run
links its four lists once and seats every seed from that link: the per-table
facts are cloned per seed and the compiled program, which a game only reads,
is handed back by each finished world to seat the next, so a seed after the
first costs no re-link.

![Card coverage by format](img/15-card-coverage-by-format-2.svg)

**Deck lists by name** (`gx-bench --decks <list>... [--play N] [--json <path>]`):
a list is pasted text, `<count> <name>` per line, a `Commander` header before
the commanders and `Deck` (or `Main`) before the rest; a sideboard, comments,
set codes and collector numbers are skipped. `real_cmdr::names` resolves each
name from the release's faces (exact, case-folded, either face of a two-faced
card, or `A // B`; a pool card and a whole name win a shared name); a name that
does not resolve is reported with its three nearest names, never guessed. An
Oracle-id file beside the list (`<stem>.ids.tsv`, any order) matches a line only
through its name: the line takes the file's id when its name resolves to it. A
line that matches none, while the file still holds an id no line took, is
reported unresolved with its line number and counts against the deck; ids are
never paired with lines by count, section or position. A list holding more than
the Commander row's `deck_max` cards is refused by `link` before any deck is
built, so a huge count is an error, not an allocation.
`real_cmdr::playable` then reports per deck: size and commanders, unresolved
names, cards not Commander-legal by the release's legality word, each card's blocking kinds from
`Pool::reasons`, the link, and the deck check (CR 903.5a size, 903.5b singleton,
903.5c colour identity) through `Linked::check`. "playable: yes" needs all of
them. Across many lists it ranks each reason by the decks it alone blocks, the
decks it touches and the cards it alone blocks, and gives a greedy fix order
(most further decks, then cards, unblocked per step). `--play N` seats the first
four lists that are fit to play (fewer repeat), links one program and plays N
seeds with the
Commander policy under the armed allocator (the policy remembers, for the rest
of the turn, each cast the engine rolled back and that it answered the attack
declaration, so a payment or an attack cost the seat cannot meet is not
re-picked for ever: CR 601.2h, 508.1d, 734.1; a game past 200,000 decisions
stops and counts one capacity stall): turns, decisions, casts, commander
casts, winners and how each seat lost, stalls (a failure line each) and census
families reached. A list that failed the deck check is not played (one line
says why; `--strip` plays the compiling lines of a failed list as a smoke test),
a list with two commanders is seated and played, and a list with more than two is
refused for play (the report still covers it). Lists and reports stay outside the repository; the JSON path is
refused inside it.

**Real lists with stand-ins** (`gx-bench --decks <list>... --standins [--play N]`):
until the classes behind the blocked cards land, a real list plays with each
card the engine cannot run replaced, and every seat says so ("real list, N
stand-ins"). The report keeps counting the real measure (`compiled=N/100`); the
stand-in line follows it: `stood in: N cards (commander: yes|no); playable:
yes|no`, then the stand-ins as Oracle id pairs (blocked, stand-in, primary
type), never names. The count judges the list a game would start: with
`--standins` the stood-in list's link and deck check replace the real list's, a
refusal prints `refused: <kind> (list <name>)`, and a refused list is never
counted clear (one copy of a nonbasic card, CR 903.5b; `Summary::clear`).

![Card coverage by format](img/15-card-coverage-by-format-3.svg)

The primary type is the first of land, creature, planeswalker, battle, artifact,
enchantment, instant, sorcery that the card has (CR 903.5b singleton, 903.5c
identity; a commander is stood in by an exact identity, CR 903.3, 903.4). A land
stands in for a land and its basic land types and mana stay inside the identity
(CR 903.5d). A blocked card has no compiled row, so its type, mana value and
identity come from the release's own record. `--standins` and `--strip` are
refused together; lists with two commanders still report the deck check's
verdict and are not seated.

**Stand-in stamp.** Every run's output header says what was stood in, so a
result can be read against the decks that played it: `gx-run pair`'s document
under `decks` (`{"source": "lists", "stems": [...], "standins": {...}}`, and
the fixed decks too), the `play` runner's summary line under `standins` (decks
in `[run] decks` order), and `gx-bench --decks` as a `stand-in stamp:` line.
The object is `{"picker": P, "per_deck": [n, ...], "commander": [bool, ...],
"digest": "<16 hex>"}`: `picker` is `real_cmdr::stamp::PICKER_VERSION` (bumped when
the same list and release could get another stand-in), `per_deck` the
stand-ins per deck, `commander` whether its commander was stood in, and
`digest` FNV-1a 64 over `<deck>\t<blocked>\t<stand-in>\n` for every pair in
deck order, Oracle ids only (`unresolved` for a line that named no card). A run
with no stand-ins writes the stamp with zeros (digest `0000000000000000`), never omits it.

`gx-run pair`'s `decks` object (fixed decks and lists) also carries `"cards"`, a
FNV-1a 64 digest of the effective lists (stand-ins applied, commander included):
`<deck>\t<card key>\t<count>\n` per distinct card in deck order, the commander as
`c`, by the card key (a hash of the Oracle id) and not by the program's dense card
number, which moves when any card changes; and `"release"`, the card release's
faces digest. Two results with different `cards` played different decks, so a
policy figure compared across them includes the card pool.

**M1 verdict** (`crates/gx-bench/tests/m1_precons.rs`, `m1_verdict`): decides
whether milestone M1 is met on four real preconstructed Commander lists without
stand-ins. The four `.ids.tsv` lists are committed under
`crates/gx-bench/tests/m1/` as Oracle ids only (owner rows D-M1 and D-M3) and
embedded at compile time with `include_str!`, so an absent list is impossible
and `GX_DECKS_DIR` is not used. `m1_verdict` runs by default: a missing card
release skips unless `GX_ORACLE_REQUIRE` is set (as in the other data tests),
and under Bazel the pinned release is declared test data so the verdict runs on
every pull request touching `gx-bench` or its dependencies and on the scheduled
full gate on main. It links every card into one program, checks one commander
per list and the Commander deck rules (CR 903.5a, 903.5b, 903.5c), plays eight
seeded four-seat games to completion within the turn cap with zero stalls and
zero armed allocations (CR 104; a draw counts as ended), and replays the first
seed to confirm determinism. Run
`GX_ORACLE_REQUIRE=1 cargo test -p gx-bench --test tests m1_precons:: -- --nocapture 2>&1 | grep '^M1'`;
the `m1_progress` test prints per-list compile progress for the four M1 lists
and the four committed M3 lists (`plus-093` to `plus-096`), plus the M1 link
verdict.

**Substituted lists** (`crates/gx-bench/tests/m1_precons.rs`, `m1_sub_verdict`,
ignored by default): checks whether four deterministically substituted lists
play, apart from the strict M1 verdict. `tools/decks/subs.py` writes them (its
module docstring is the rule: same primary type and role, colour identity
inside the commander's, singleton, cards every engine of the parity run
supports, and no random result after the deal). They carry the `-sub` stem
(`<stem>-sub.ids.tsv`, with `<stem>-sub.swaps.tsv` beside them), so
`m1_verdict` never reads them. `m1_sub_verdict` loads the `-sub` lists from
`crates/gx-bench/tests/m1/sub/` when committed there, else `GX_SUBS_DIR`, runs
the same link, deck check, play and replay checks, and prints `M1-sub: PLAYS`
with the total swap count (or `M1-sub: FAILS`). Run
`GX_ORACLE_REQUIRE=1 GX_SUBS_DIR=<dir> cargo test -p gx-bench --test tests m1_precons:: -- --ignored --nocapture 2>&1 | grep '^M1'`.

<details>
<summary>Full numbers: card coverage by format, 9 rows</summary>

| Bits | Format | Notes |
|---|---|---|
| 0 to 1 | Commander | also feeds Brawl and Oathbreaker rows' card checks |
| 2 to 3 | Legacy | |
| 4 to 5 | Vintage | the only use of restricted |
| 6 to 7 | Pauper | the snapshot's pauper status |
| 8 to 9 | Modern | |
| 10 to 11 | Pioneer | |
| 12 to 13 | Standard | |
| 14 to 15 | spare | the next constructed format |

</details>

Casual variants are format rows, not legality bits: each row names its
supplementary decks (planar, scheme, Attraction, Contraption), its starting life
and hand size, its team layout and its option bits.

**Format table** in `gx-prog::format` (`FORMATS`, in `FormatId` order): one row
per format, read once at game start (CR 806.2). Free-for-All and two-player are
not rows: every row has a seat range and a multiplayer column, and its
seat-dependent columns (life, free mulligan, first draw) take the seat count.
The table below is the built table; gx-prog's `tests/format_rules.rs` checks it
against `FORMATS` row for row and column for column, from the `| Format | Row |`
line to the first line that is not a table row.

<details>
<summary>Full numbers: card coverage by format, 9 rows</summary>

| Format | Row | Deck | Copies | Sideboard | Life 2 / multi | Hand | Commanders | Planeswalker | Colourless basics | Commander damage | Free mulligan | Two-seat first draw | Seats | Multiplayer | Outside game | Legality field |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Commander | 0 | 100 to 100 | 1 | 0 | 40 / 40 | 7 | 1 to 2 | no | no | 21 | multiplayer | skipped | 2 to 8 | Free-for-All | no | Commander |
| Brawl | 1 | 60 to 60 | 1 | 0 | 25 / 30 | 7 | 1 to 2 | yes | yes | none | always | skipped | 2 to 8 | Free-for-All | no | Commander |
| Legacy | 2 | 60 to any | 4 | 15 | 20 / 20 | 7 | none | - | - | - | multiplayer | skipped | 2 to 8 | Free-for-All | yes | Legacy |
| Vintage | 3 | 60 to any | 4 | 15 | 20 / 20 | 7 | none | - | - | - | multiplayer | skipped | 2 to 8 | Free-for-All | yes | Vintage |
| Pauper | 4 | 60 to any | 4 | 15 | 20 / 20 | 7 | none | - | - | - | multiplayer | skipped | 2 to 8 | Free-for-All | yes | Pauper |
| Modern | 5 | 60 to any | 4 | 15 | 20 / 20 | 7 | none | - | - | - | multiplayer | skipped | 2 to 8 | Free-for-All | yes | Modern |
| Pioneer | 6 | 60 to any | 4 | 15 | 20 / 20 | 7 | none | - | - | - | multiplayer | skipped | 2 to 8 | Free-for-All | yes | Pioneer |
| Standard | 7 | 60 to any | 4 | 15 | 20 / 20 | 7 | none | - | - | - | multiplayer | skipped | 2 to 8 | Free-for-All | yes | Standard |
| Limited | 8 | 40 to any | 255 | 255 | 20 / 20 | 7 | none | - | - | - | multiplayer | skipped | 2 to 8 | Free-for-All | yes | none |

</details>

Each value's CR id. A `-` is a column with no meaning for that row; "multiplayer"
in Free mulligan means free only above two seats, and "skipped" means the
starting seat skips its first draw only at two seats.

<details>
<summary>Card coverage by format, column by column: 16 rows</summary>

| Column | Commander | Brawl | Legacy to Standard |
|---|---|---|---|
| Row | the header's `format` byte ([13](13-multiplayer.md)) | same | same |
| Deck | 903.5a | 903.12d | 100.2a, 100.5 |
| Copies | 903.5b | 903.12a (903.5b) | 100.2a |
| Sideboard | 903.5f | 903.12a (903.5f) | 100.4a |
| Life 2 / multi | 119.1c, 903.7 | 119.1d, 903.12f | 103.4, 119.1 |
| Hand | 903.7 | 903.12a (903.7) | 103.5 |
| Commanders | 903.3, 702.124g | 903.12c, 702.124g | none |
| Planeswalker | 903.3 | 903.12c | none |
| Colourless basics | 903.5d | 903.12e | none |
| Commander damage | 704.6c, 903.10a | 903.12h | none |
| Free mulligan | 800.6 | 103.5c, 903.12g | 800.6 |
| Two-seat first draw | 103.8a, 800.7 | 103.8a, 800.7 | 103.8a, 800.7 |
| Seats | 903.2; eight seats is the store's widest layout ([D8](00-decisions.md)) | same | 100.1; same |
| Multiplayer | 903.2, 806.2 | 903.12a (903.2) | 806.2 |
| Outside game | 903.11 | 903.12a (903.11) | 400.11b |
| Legality field | bits 0 to 1 above | the Commander field; 903.12b's Standard pool is `deferred` | its own field above |

</details>

**Order of work**: Commander first, because it is the headline format and its pool
is nearly every card; then the Legacy and Vintage pool, which adds the cards
Commander bans and the ante and restricted cards; Modern, Pioneer, Standard and
Pauper are then subsets that need only their legality bits. Variants follow,
Two-Headed Giant first.

![Toward everything in: Commander first, then the other formats, then the variants](img/15-timeline.svg)

G0 (2026-11-29) lands every hook this page names: the reserved bytes as carved
fields with identity defaults, the zone blocks, the kind ordinals, the
`freeze_check.py` check and the `deferred` refusal kind. Dates after 2026-12-31 are
targets set by the order, not commitments.

## No band-aids: the additive-only invariant

<details>
<summary>Full numbers: no band-aids: the additive-only invariant, 6 rows</summary>

| Invariant | Checked by | Fails when |
|---|---|---|
| No existing record field moves or changes width | `freeze_check.py` over every TOML spec | a field's offset or width differs from `layouts.lock` |
| Reserve bytes are only carved | `freeze_check.py` | a new field crosses a reserve boundary |
| Event kinds, causes, `Act` ids, zone numbers, facet bits, frame kinds, opcodes and blob tags are append-only | the ordinal test in 03 and `freeze_check.py` for the enums under `spec/` | an ordinal is renumbered or a reserved one is used by a group not named here |
| No special case by format | `gx-core` lint: no match on a format id in `gx-core` or `gx-view` | behaviour keyed on a format instead of a row column or option bit |
| Old games replay unchanged | golden replays and chain heads | any hash differs on a game that does not use the group |
| Every deferred id has a plan | `check.py` | a `deferred` row's id is missing from this page's groups |

</details>

## How the reference engines do it

| Engine | Where | Approach | Verdict | Evidence |
|---|---|---|---|---|
| gorge | [`cr-scope-exclusions.tsv`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/crcoverage/cr-scope-exclusions.tsv#L1), [`800-multiplayer.md`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/crcoverage/800-multiplayer.md#L48) | a list of excluded CR groups (stickers, planes, phenomena, vanguards and more) with no landing plan; Two-Headed Giant marked unreachable for want of teams | absent | the exclusion file names whole groups; 810 is `not-impl` |
| Forge | [`ZoneType`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/zone/ZoneType.java#L24), [`GameType`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameType.java#L35), [`GameRules`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameRules.java#L13), [`SubgameEffect`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/ability/effects/SubgameEffect.java#L30) | zones for ante, scheme, planar, Attraction and Contraption decks and the junkyard, grouped as parts of the command zone; game types Vanguard, Planechase, Archenemy and Archenemy Rumble; a play-for-ante rule; a subgame is a new game object that refers to its main game and maps cards between them | partial | broadest support of the four; the subgame shares object references across games, where CR 730.1b keeps them apart; per-rule correctness not established |
| XMage | [`Zone`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/constants/Zone.java#L9), [`MultiplayerAttackOption`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/constants/MultiplayerAttackOption.java#L8), [`GameImpl`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L175), [`RollPlanarDieEffect`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/effects/common/RollPlanarDieEffect.java#L23) | range of influence and attack multiple, left or right are game constructor options; a planar die effect; the zone enum has no ante or supplementary-deck zones | partial | range and attack direction present; ante and supplementary decks absent from the zone model |
| phase.rs | [`FormatConfig`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/types/format.rs#L1550), [`teammates`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/players.rs#L475), [`custom_format`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/types/custom_format.rs#L143) | a format config with a team flag and an archenemy seat; a teammates query used by Two-Headed Giant; ante as a schema-only policy gated until an ante zone exists | partial | teams and 2HG wired through config; ante, subgames and stickers absent |

## What we take and what we avoid

- Take from Forge: supplementary decks as parts of the command zone.
- Take from phase.rs: one team query every rule calls, and format config as data.
- Avoid Forge's subgame that holds references into its main game; we keep two
  whole stores joined only by integers (CR 730.1b).
- Avoid gorge's exclusion list: an exclusion with no plan becomes a special case
  when it lands.

## Scenarios

<details>
<summary>Full numbers: scenarios, 13 rows</summary>

| Scenario | Proves |
|---|---|
| Free-for-All replays bit-identical after each landing | additive-only invariant |
| 2HG: team at 0 life loses; pay life split | 704.6a, 119.4a, 810.9b |
| Shared turns: both draw, team priority | 121.2d, 805.5b |
| Planechase: escalating die cost; phenomenon SBA | 116.2i, 704.6f |
| Archenemy: abandon a non-ongoing scheme | 704.6e, 904.10 |
| Vanguard: modified life and hand size | 119.1b, 902.4, 902.5b |
| Hidden agenda: name hidden, reveal is a special action | 702.106b, 116.2j |
| Sticker carried across public zones | 400.7m, 123.5 |
| Roll to visit triggers matching Attractions | 505.5, 701.52a |
| Ante then ownership exchange | 407.4, 800.4n |
| Shahrazad: leave triggers wait, counters stay | 730.4a, 730.4b |
| Restarted subgame leaves main game alone | 728.6 |
| Grand Melee marker spacing and removal | 807.4d, 807.4e |

</details>
