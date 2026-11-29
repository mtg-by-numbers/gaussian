# Why effects are routines ("scripting")

People ask whether gaussian "scripts" its cards. It does not, in the sense of a
hand-written script per card. Some abilities become **data**: records and filters
the views read. Others become **programs**: flat routines of ops the interpreter
runs. This article draws the line, says why each side is where it is, and shows
what happens to a card the grammar cannot lower.

Sources: [02](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/02-ir-program-filters.md)
(program, evaluation model), [06](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/06-layers.md)
(continuous effects), [15](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/15-everything-in.md)
(deferred rules), [D14](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/00-decisions.md).

## Data or program

```mermaid
flowchart TB
  A[("IR ability")] --> K{"kind?"}
  K -->|static| CE["layer parts:<br/>ce view entries"]
  K -->|keyword| KT["keyword template"]
  K -->|"one-shot effect"| RO["effect routine"]
  K -->|"triggered"| TR["bucket key + filter"]
  TR --> RO
  K -->|"activated, spell"| CO["cost + targets"]
  CO --> RO
  KT --> CE & RO & CK["named check"]
  CE --> D[("data")]
  CK --> D
  RO --> P[("program")]
```

<details>
<summary>Full numbers: data or program, 8 rows</summary>

| Ability part | Becomes | Data or program | Read by |
|---|---|---|---|
| static ability ("creatures you control get +1/+1") | layer parts in the `ce` view, a filter for the affected set | data | `derive`'s layer walk |
| effect from resolution ("until end of turn") | a 28-byte `CeRecord` in the store, plus a locked set when 611.2c fixes the members | data | the layer walk |
| trigger condition | bucket key (`trig_kind`, `trig_qual`) and a filter | data | `act`'s observe step |
| target requirement | a target slot: filter, count range, uniqueness | data | the `Cast` frame, `TARGET` at resolution |
| keyword | a template row: sig bit, abilities, statics, replacements, checks | data, plus routines it names | compile, combat, views |
| one-shot effect | a flat routine of ops | program | `gx-core::exec` |
| cost | cost legs, `PAY_COST` | program | the `Cast` and `Activate` frames |
| condition ("if you do") | a predicate routine, `CALL` into a register | program | `exec` |

</details>

Sources: 06 [Decisions](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/06-layers.md)
("where effects live"), 02 [Data](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/02-ir-program-filters.md#data).

## Why statics are data

A static's effect is a function of the board (CR 611.3a). Storing its result
would duplicate state and invite drift, so it lives only in the `ce` view, and
the layer walk applies it. Effects from a resolution are state (611.2c): they go
in the store as `CeRecord`s. Either way the layer walk, not the card, decides
order (613), dependency (613.8) and timestamps.

| Question a static raises | Answered by | Not by |
|---|---|---|
| which objects it affects now | its filter, re-tested when a read-set bit goes dirty | the card |
| which layer and sublayer | the layer part's tag | the card |
| does it depend on another effect | a compile-time candidate mask, then a trial application | declared tags |
| when it ends | `CeRecord.dur_kind`, `CeEnd` from turn and step frames | a watcher in `emit` |

## Why one-shot effects are programs

A resolving spell's instructions run in order, and each sees what the last one
did (CR 608.2c). They also branch, loop and stop to ask a player.

<details>
<summary>Full numbers: why one-shot effects are programs, 8 rows</summary>

| What resolution needs | Rule | Op pattern |
|---|---|---|
| order: later instructions see earlier results | 608.2c | each op calls `act`, which applies its events before the next op |
| a branch ("if you do") | 608.2c | `CALL` a condition into a register, `JUMP_IF_NOT` |
| an optional step ("you may") | 608.2d | `CHOOSE_MAY` into a register, `JUMP_IF_NOT` |
| a loop ("for each opponent") | 608.2c | `FOR_EACH_SEAT` ... `NEXT`; no list is built |
| a count ("for each creature") | 107.3 | `COUNT` over a maintained count |
| a suspension (a choice mid-resolution) | 608.2d | a choice op suspends on a `Choose` frame; the routine restarts at its pc |
| simultaneity ("destroy all") | 603.10a, 704.3 | `BATCH_OPEN` ... `BATCH_CLOSE`: one event batch |
| a target recheck | 608.2b | `TARGET i` re-tests its filter; a dead register makes later ops skip |

</details>

Source: 02's routine-compile table and op semantics
([Algorithms](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/02-ir-program-filters.md#algorithms)).

### A routine, end to end

The card is invented: *Brineshore Reckoner*, sorcery: "Each opponent loses 2 life.
If an opponent lost life this way, you may draw a card."

<details>
<summary>Full numbers: a routine, end to end, 10 rows</summary>

| pc | Op | a | b | c | Note |
|---:|---|---|---|---|---|
| 0 | `LOAD` | `r1` | `#0` | | flag: someone lost life |
| 1 | `FOR_EACH_SEAT` | `r0` | opponent filter | `pc 5` | loop head; exit to 5 |
| 2 | `LOSE_LIFE` | `r0` | `#2` | | `act` applies `LoseLife` now |
| 3 | `LOAD` | `r1` | `#1` | | |
| 4 | `NEXT` | `pc 1` | | | |
| 5 | `JUMP_IF_NOT` | `r1` | `pc 9` | | "if ... this way" |
| 6 | `CHOOSE_MAY` | `r2` | `ctx.controller` | | suspends on `Choose` |
| 7 | `JUMP_IF_NOT` | `r2` | `pc 9` | | declined |
| 8 | `DRAW` | `ctx.controller` | `#1` | | |
| 9 | `RET` | | | | |

</details>

Our listing for illustration, not compiler output: the compiler is planned for
wave 6. A real lowering would read the life lost from the `LoseLife` events
rather than a flag (a replacement could make an amount 0). Ten ops are 80
bytes. The suspension at pc 6 costs no heap: the pc and the three registers sit
in the `Resolve` frame in the store (article 06).

```mermaid
sequenceDiagram
  participant Ex as exec
  participant Act as act
  participant Fr as Resolve frame
  participant Seat
  Ex->>Act: LOSE_LIFE per opponent
  Act-->>Ex: applied in order
  Ex->>Fr: save pc 6, registers
  Fr->>Seat: decision: may draw?
  Seat->>Fr: apply(yes)
  Fr->>Ex: restart at pc 6
  Ex->>Act: DRAW
```

## Routines, not trees or command buffers

<details>
<summary>Full numbers: routines, not trees or command buffers, 7 rows</summary>

| Technique | A generic zero-alloc evaluator | gaussian | Why |
|---|---|---|---|
| node storage | flat node pool or reverse-Polish array | takes it: flat runs of 8-byte ops with jumps | one load per step, no pointers |
| identifiers | interned ids | takes it: u32 names, u16 card, face and routine ids | integer compares; no text |
| values | a tagged union | rejects the run-time tag: 4-byte registers typed at compile time | no tag check per op |
| working memory | caller-provided scratch | takes it: per-thread `Scratch` and frame registers | `gx-core` has no `alloc` |
| collections | iterators | takes it: `FOR_EACH_*` over zone segments and buckets | nothing to allocate |
| side effects | a command buffer applied at the end | **rejects it**: each op applies before the next | CR 608.2c |
| simultaneity | implicit in the flush | explicit: an event-batch id | triggers see one batch without deferring mutation |

</details>

Source: 02 [Evaluation model](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/02-ir-program-filters.md#evaluation-model).
Effect routines are never `CALL`ed: the compiler inlines them, so a suspended
routine always restarts at one pc.

## No per-card scripts

```mermaid
flowchart LR
  subgraph per_card["per-card code"]
    C1["card class<br/>or script"] --> C2["its own logic"]
  end
  subgraph gx["gaussian"]
    G1[("IR")] --> G2["one compiler"] --> G3[("routines, records")]
    G3 --> G4["one interpreter"]
  end
```

| Engine | A card is | Consequence |
|---|---|---|
| XMage | a Java class per card | precise, but behaviour is code; no IR to check |
| Forge | a script of `ApiType` lines and `Valid` strings | broad, but filters re-read text on every test |
| gorge | Forge scripts compiled to `SA` records: an API name plus a parameter map | follows Forge closely; GPL text it cannot publish; filters stay strings |
| phase.rs | a typed AST from Oracle text, walked per test | same input as ours; unread text becomes a placeholder effect |
| gaussian | data plus routines compiled from `gx-ir` | every card goes through one compiler and one interpreter |

Source: 02 [How the reference engines do it](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/02-ir-program-filters.md#how-the-reference-engines-do-it).
gorge's lesson: a parameter map read by a handler per API name grows one handler
per wording, and its census tables only shrink with work (article 01). With one
compiler, a fix to a lowering fixes every card that uses the construct.

## A card the grammar cannot lower

```mermaid
flowchart TB
  T[("Oracle text")] --> P{"oracle-grammar<br/>parses?"}
  P -->|no| R1["refusal:<br/>lexical, no parse"]
  P -->|yes| L{"gx-front<br/>lowers?"}
  L -->|"Named form"| R2["refusal: unreduced"]
  L -->|"several readings"| R3["refusal: ambiguous"]
  L -->|yes| C{"compile?"}
  C -->|"no op pattern"| R4["refusal: no-lowering"]
  C -->|"no keyword row"| R5["refusal: keyword"]
  C -->|"deferred rule"| R6["refusal: deferred,<br/>names the group"]
  C -->|yes| OK[("in the pool")]
  R1 & R2 & R3 & R4 & R5 & R6 --> TSV[("refusals.tsv")]
```

A refused card is not in the pool. There is no partial card, and no run-time
"unimplemented" path. Refusal rows are counted per kind and per deferred group,
so work is ordered by the cards it unlocks (15, Decisions).

### Deferred groups and reserved opcodes

```mermaid
xychart-beta
  title "Deferred CR ids by group"
  x-axis ["Planechase", "Range", "2HG", "Teams", "Stickers", "Shared turns", "Archenemy", "Conspiracy", "Melee", "Subgames", "Formats", "Vanguard", "Attractions", "Ante", "Host"]
  y-axis "CR ids" 0 --> 45
  bar [40, 36, 32, 32, 31, 29, 27, 24, 21, 18, 13, 11, 9, 6, 2]
```

Source: 15 [Inventory](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/15-everything-in.md#inventory):
16 groups keep 331 ids `deferred` (with 34 `definition` ids, 365 in all). Nothing
is out of scope forever (D23).

<details>
<summary>Full numbers: deferred groups and reserved opcodes, 8 rows</summary>

| Opcodes | Held for |
|---|---|
| 0xC0 to 0xC7 | stickers and tickets |
| 0xC8 to 0xCF | ante |
| 0xD0 to 0xD7 | subgames |
| 0xD8 to 0xDF | Planechase |
| 0xE0 to 0xE7 | Archenemy |
| 0xE8 to 0xEF | Attractions and Contraptions |
| 0xF0 to 0xF7 | Conspiracy and hidden agenda |
| 0xF8 to 0xFF | Grand Melee, teams, unassigned |

</details>

```mermaid
flowchart LR
  G["pick a group"] --> R["claim its reservations"]
  R --> H{"hook present?"}
  H -->|no| AM["amend doc 15 first"]
  H -->|yes| A["add ops, rows, IR"]
  A --> F{"layouts frozen,<br/>golden replays same?"}
  F -->|no| AM
  F -->|yes| FL["ids leave deferred"]
```

A group lands only in capacity reserved now: opcodes, event kinds 96 to 127,
zone numbers and store records. Landing changes no existing record format, and
golden replays of games that do not use the group must keep their chain hashes
(15, Flow).
