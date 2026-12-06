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

<figure class="strip"><ol>
<li><b>Program header</b><span>88 B: versions, source hash, table counts</span></li>
<li><b>Card definition</b><span>16 B: name id, layout, faces; never text</span></li>
<li><b>Face, 1 to 8</b><span>48 B: signature, cost, types, P/T</span></li>
<li><b>Ability</b><span>24 B: kind, cost, targets, timing</span></li>
<li class="hi"><b>Routine and filter</b><span>routine 40 B of 8 B ops; filter 24 B of 1 to 4 clauses</span></li>
</ol><figcaption>A program is a chain of small fixed records, none over 88 bytes; effects end as routines of 8-byte ops.</figcaption></figure>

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

## An op: 8 bytes, three operands

| Byte | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 |
|---|---|---|---|---|---|---|---|---|
| Field | opcode low byte | modes, page | a lo | a hi | b lo | b hi | c lo | c hi |
| Type | u8 | 6 + 2 bits | u16 | | u16 | | u16 | |

| Mode | Bits | Operand means | Written |
|---|---|---|---|
| register | 0 | one of the `Resolve` frame's 8 registers | `r3` |
| immediate | 1 | the u16 itself | `#12` |
| constant | 2 | index into the routine's constant pool | `k4` |
| context slot | 3 | one of 8 context values | `ctx.self` |

The second byte holds the three 2-bit modes and a 2-bit **page**: the first two
bytes read as one 16-bit word make a 10-bit opcode, four pages of 256. Fixed width
decodes with one load. An operand too wide for 16 bits goes to the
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

Each opcode's row in the op table names what each operand slot accepts (`dst`
takes a register only, `pc` an immediate only). A program that breaks a row
fails its load check, not a game.

## 109 ops in nine groups

<figure class="bars">
<div class="bar"><span>control</span><span class="t"><i style="--v:0.571"></i><b>12</b></span></div>
<div class="bar"><span>register</span><span class="t"><i style="--v:0.667"></i><b>14</b></span></div>
<div class="bar"><span>query</span><span class="t"><i style="--v:0.667"></i><b>14</b></span></div>
<div class="bar"><span>choice</span><span class="t"><i style="--v:0.333"></i><b>7</b></span></div>
<div class="bar hi"><span>zone</span><span class="t"><i style="--v:1.000"></i><b>21</b></span></div>
<div class="bar"><span>status</span><span class="t"><i style="--v:0.524"></i><b>11</b></span></div>
<div class="bar"><span>amount</span><span class="t"><i style="--v:0.571"></i><b>12</b></span></div>
<div class="bar"><span>effect</span><span class="t"><i style="--v:0.333"></i><b>7</b></span></div>
<div class="bar"><span>turn</span><span class="t"><i style="--v:0.524"></i><b>11</b></span></div>
<figcaption>109 ops in nine groups; zone moves are the largest group, with 21.</figcaption></figure>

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

<figure class="strip"><ol>
<li class="hi"><b>0x00 to 0x9F: used</b><span>the nine op groups</span></li>
<li><b>0xA0 to 0xAF: used</b><span>the overflow group so far</span></li>
<li><b>0xB0 to 0x3BF: free</b><span>ordinary growth, the rest of page 0 then pages 1 to 3</span></li>
<li class="off"><b>0x3C0 to 0x3FF: reserved</b><span>deferred rules, eight opcodes each, on page 3</span></li>
</ol><figcaption>Opcodes fill their group's range, then the free codes; the top 64 codes are held for deferred rules.</figcaption></figure>

A new op goes to its group's range first, then the free codes. 0x3C0 to 0x3FF (page 3) is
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

Testing candidate `o` against a filter, step by step:

```text
sig = signature(o)                          # one 16 B load
for k in 0..clause_count:                   # at most four clauses
    patch = ctx.controller_bit if clause[k].patched else 0   # "you control"
    if sig & (clause[k].mask | patch) == clause[k].want | patch:   # ~6 instructions
        return run(residual, r0 = o, r1 = k) if residual else true
return false                                # no clause hit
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

<div class="stats cols3"><div class="stat"><span class="stat-q">phase.rs TargetFilter</span><span class="stat-v">61</span><span class="stat-u">object predicate kinds</span></div><div class="stat"><span class="stat-q">oracle-ir ObjectFilter</span><span class="stat-v">112</span><span class="stat-u">object predicate kinds</span></div><div class="stat"><span class="stat-q">Forge CardProperty</span><span class="stat-v">297</span><span class="stat-u">object predicate kinds</span></div></div>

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
