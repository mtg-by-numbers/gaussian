# What it lowers to

The compiler's output is a **program**: immutable, pointer-free bytes that every
fork of a game shares. It holds card definitions, faces, abilities, routines of
8-byte ops, filters and a handful of tables. This article walks the records, the
op set, the filter form and the counts.

Source throughout:
[02-ir-program-filters.md](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/02-ir-program-filters.md)
(**02**) and its layout specs in
[`docs/hld/layouts/02-*.toml`](https://github.com/mtg-by-numbers/gaussian/tree/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/layouts).
The op table and encoding are built in `gx-prog::op` (#211).

## The records

```mermaid
flowchart LR
  PH[("program header")] --> CD["card definition"]
  CD -->|"1 to 8"| FA["face"]
  FA --> AB["ability record"]
  AB --> RO["routine"]
  AB --> FI["filter record"]
  FI -->|"1 to 4"| CL["clause"]
  FI -->|residual| RO
  RO --> OP["ops, 8 B each"]
  RO --> KP[("constant pool")]
```

<details>
<summary>Full numbers: the records, 8 rows</summary>

| Record | Bytes | Main fields |
|---|---:|---|
| program header | 88 | magic, program and IR versions, 32-byte source hash, a u32 count per table |
| card definition | 16 | name id, keyword span, first face, meld partner, layout, face count, flags |
| face | 48 | 16-byte base signature, name, mana cost, subtype and ability spans, types, P/T, loyalty, defense |
| ability record | 24 | kind, zones, cost, effect, targets, trigger filter, condition, `trig_kind`, `trig_qual`, timing, limit, linked id |
| filter record | 24 | first clause, clause count, patch, residual routine, `chars_reads`, `self_reads`, `ctx_reads` |
| clause | 32 | `mask` (16 B), `want` (16 B) |
| routine | 40 | first op, constant pool, op count, register count, flags, read masks, u128 `events` kind mask |
| op | 8 | opcode, operand modes, operands a, b, c |

</details>

Field lists are read from the layout TOMLs; sizes are their `size` lines. A card
definition never holds text: names are u32 ids into the name table.

```mermaid
xychart-beta
  title "Record sizes in bytes"
  x-axis ["program header", "face", "clause", "routine", "ability", "filter", "card def", "op"]
  y-axis "bytes" 0 --> 100
  bar [88, 48, 32, 40, 24, 24, 16, 8]
```

## An op: 8 bytes, three operands

| Byte | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 |
|---|---|---|---|---|---|---|---|---|
| Field | opcode | modes | a lo | a hi | b lo | b hi | c lo | c hi |
| Type | u8 | 2 bits x 3 | u16 | | u16 | | u16 | |

| Mode | Bits | Operand means | Written |
|---|---|---|---|
| register | 0 | one of the `Resolve` frame's 8 registers | `r3` |
| immediate | 1 | the u16 itself | `#12` |
| constant | 2 | index into the routine's constant pool | `k4` |
| context slot | 3 | one of 8 context values | `ctx.self` |

Fixed width decodes with one load. An operand too wide for 16 bits goes to the
routine's constant pool. An `ObjRef` never sits in an operand: the program is
immutable, so a run-time object reaches an op only through a register or a
context slot, and resolving it checks the incarnation (02, Decisions).

<details>
<summary>Full numbers: an op: 8 bytes, three operands, 7 rows</summary>

| Context slot | # | Holds |
|---|---:|---|
| `self` | 0 | the ability's source object |
| `controller` | 1 | the seat controlling the ability |
| `owner` | 2 | the seat owning the source |
| `active` | 3 | the active seat |
| `event_a`, `event_b` | 4, 5 | the trigger event's `a` and `b` fields |
| `event_n` | 6 | the trigger event's amount |
| `x` | 7 | the value of X (CR 107.3) |

</details>

```mermaid
flowchart LR
  OP[("op, 8 B")] --> OC["opcode"] --> ROW[("op table row")]
  OP --> MD["mode bits"]
  ROW --> SL{"slot accepts<br/>mode?"}
  MD --> SL
  SL -->|yes| EX["exec runs it"]
  SL -->|no| BAD[["load check fails"]]
```

Each opcode's row in the op table names what each operand slot accepts (`dst`
takes a register only, `pc` an immediate only). A program that breaks a row
fails its load check, not a game.

## 109 ops in nine groups

```mermaid
xychart-beta
  title "Ops per op group"
  x-axis ["control", "register", "query", "choice", "zone", "status", "amount", "effect", "turn"]
  y-axis "ops" 0 --> 24
  bar [12, 14, 14, 7, 21, 11, 12, 7, 11]
```

<details>
<summary>Full numbers: 109 ops in nine groups, 9 rows</summary>

| Op group | Opcodes | Examples |
|---|---|---|
| control | 0x00 | `RET`, `RETURN`, `JUMP_IF_NOT`, `CALL`, `TEST`, `FOR_EACH_OBJ`, `NEXT`, `BATCH_OPEN` |
| register | 0x10 | `LOAD`, `ADD`, `MIN`, `EQ`, `NE`, `EVENT_LOAD`, `EVENT_STORE` |
| query | 0x20 | `GET`, `COUNT`, `HAS_SUBTYPE`, `TARGETS_ANY`, `FOLLOW` |
| choice | 0x30 | `TARGET`, `CHOOSE_MAY`, `CHOOSE_OBJ`, `CHOOSE_NUMBER` |
| zone | 0x40 | `MOVE`, `DESTROY`, `DRAW`, `MILL`, `SHUFFLE`, `CREATE_TOKEN` |
| status | 0x60 | `TAP`, `UNTAP`, `PHASE_OUT`, `SET_FACE`, `ATTACH_TO`, `DESIGNATE` |
| amount | 0x70 | `ADD_COUNTERS`, `GAIN_LIFE`, `DEAL_DAMAGE`, `ADD_MANA`, `PAY_COST` |
| effect | 0x80 | `ADD_EFFECT`, `DELAY`, `REFLEX`, `LINK`, `FLIP`, `ROLL` |
| turn | 0x90 | `ADD_TURN`, `SKIP_NEXT`, `END_TURN`, `LOSE_GAME`, `RESTART` |

</details>

Counts are 02's chart, kept equal to the op table by a test that parses the
catalogue and fails on any difference in name, opcode, operand slot, read facet
or emitted kind ([Op catalogue](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/02-ir-program-filters.md#op-catalogue)).
Opcodes are frozen and append-only, like event kinds.

```mermaid
flowchart LR
  subgraph used["used: 0x00 to 0x9F"]
    U["nine op groups"]
  end
  subgraph free["free: 0xA0 to 0xBF"]
    F["ordinary growth"]
  end
  subgraph held["reserved: 0xC0 to 0xFF"]
    H["deferred groups,<br/>8 opcodes each"]
  end
  used --> free --> held
```

A new op goes to its group's range first, then the free block. 0xC0 to 0xFF is
held in eight-opcode blocks for deferred rules (stickers, ante, subgames,
Planechase, Archenemy, Attractions, Conspiracy, Grand Melee); [Why effects are routines](04-effects-are-routines.md) lists them.

## Filters: four clauses and a residual

A filter is at most four **clauses** `(sig & mask) == want` over a 128-bit
**signature**, then one **residual** routine for what the signature cannot hold.

| Signature bytes | 0-1 | 2 | 3 | 4 | 5 | 6 | 7 | 8-9 | 10-15 |
|---|---|---|---|---|---|---|---|---|---|
| Field | types | supertypes | colours | controller | owner | zone | spare | status | keywords |
| Form | 16 bits | 8 bits | 8 bits | one-hot seat | one-hot seat | one-hot | reserve | 16 bits | 48 bits |

Source: [`02-signature.toml`](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/layouts/02-signature.toml).
Subtypes, mana value, power, toughness, counters and names are residual.

```mermaid
flowchart TB
  C["candidate o"] --> S[("signature of o")]
  S --> K{"clause k:<br/>sig and mask<br/>equals want?"}
  P["context patch:<br/>OR controller bit"] --> K
  K -->|"no, next k"| K
  K -->|"none hit"| F["false"]
  K -->|hit| R{"residual?"}
  R -->|no| T["true"]
  R -->|yes| RR["run residual<br/>r0 = o, r1 = k"]
```

| Step | Cost |
|---|---|
| signature load | 1 load of 16 B |
| one clause | about 6 instructions, branch-free compare |
| context patch | one OR into `mask` and `want` |
| residual | one routine run, usually 1 to 4 ops |

"Another creature you control" is one clause (creature bit, controller bit from
the context) plus a two-op residual (`NE r2, r0, ctx.self`; `RETURN r2`). A
filter whose disjunctive form needs more than four clauses keeps the shared atoms
in one clause and moves the rest to the residual: slower, still correct.

```mermaid
xychart-beta
  title "Object predicate kinds per front end"
  x-axis ["phase.rs TargetFilter", "oracle-ir ObjectFilter", "Forge CardProperty"]
  y-axis "kinds" 0 --> 300
  bar [61, 112, 297]
```

Counts are enum variants or string branches at the pins in 02's
[reference section](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/docs/hld/02-ir-program-filters.md#how-the-reference-engines-do-it).
gaussian has no predicate-kind enum to count: every predicate becomes signature
bits or residual ops.

| Engine | Filter form | Read-set stated? |
|---|---|---|
| Forge | `Valid` strings split and compared on every test | no |
| XMage | a list of predicate objects ANDed per test | no |
| phase.rs | a `TargetFilter` tree walked per test | no |
| gaussian | clauses plus residual, compiled once | yes: `chars_reads`, `self_reads`, `ctx_reads` |

Read-sets matter because views cache (filter, object) results and refresh one
only when its read-set meets a dirty bit ([One door](05-one-door.md)).

## Keyword templates

```mermaid
flowchart LR
  KW["keyword row"] --> SB["sig bit"]
  KW --> AB["abilities"]
  KW --> ST["statics"]
  KW --> RP["replacements"]
  KW --> CK["checks"]
  KW --> CO["cast options"]
  KW --> EV["event kinds"]
```

| Keyword | Sig bit | Expands to | Instances |
|---|---|---|---|
| flying (702.9) | bit 80 | check `BLOCK_EVASION_FLYING` in combat | redundant |
| cycling {2} (702.29) | none | activated ability from hand: cost {2} + discard self, draw 1; event `Cycled` | independent |
| ward {2} (702.21) | bit 97 | triggered ability on `BecameTarget` by an opponent: counter unless {2} is paid | independent |

A keyword's row names everything it becomes; nothing else in the engine knows the
keyword exists. A granted keyword (layer 6) is a (template id, parameter index)
pair added to the object's ability list in `chars`.

## The name table and program scope

| Table | Holds | Size |
|---|---|---|
| name table | every Oracle name of one pinned card-data release, sorted; id = sorted index | about 30,000 names, about 600 KB |
| a four-seat Commander program | linked cards, templates, tokens they create | about 350 distinct cards, about 220 KB |
| the whole card library | not loaded | about 30,000 card definitions |

Every program linked from one release shares the name table, so CR 201.4 "choose
a card name" offers exactly the release's names. The program does not depend on
the seat count; only the store does. Sizes are 02's estimates, to be measured
when link is built.
