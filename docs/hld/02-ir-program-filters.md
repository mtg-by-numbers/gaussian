# IR, program and filters (HLD to LLD)

Oracle text reaches the engine through one path: oracle-grammar parses it,
`gx-front::ogram` lowers each accepted reading into `gx-ir`, and `gx-compile`
turns the IR into a pointer-free **program** of 8-byte **ops**, **filters** and
**card definitions**. A filter is at most four 128-bit **signature** tests plus
one residual routine, so the common predicate ("creature you control") costs
two 128-bit compares and no op dispatch. Keywords are not interpreted at run
time: each one expands at compile time into abilities, statics, replacements,
checks or cast options, under one contract that every CR 702 doc fills in.
Terms: [glossary](../glossary.md).

## Rules designed here

| CR | What this topic designs | Rules doc |
|---|---|---|
| 112 | a spell is a card (or copy) on the stack; its characteristics come from its card definition through `chars` | [112-spells](../rules/112-spells.md) |
| 113 | the ability kinds of the IR and the program (spell, activated, triggered, static, mana, loyalty), the zones each functions in (113.6), sources and controllers (113.7, 113.8) | [113-abilities](../rules/113-abilities.md) |
| 115 | target specifications compiled from the IR; target legality as a filter (115.2, 115.3, 115.5) | [115-targets](../rules/115-targets.md) |
| 200 to 213 | the parts of a card: which become characteristics in the face table, which stay presentation | [200-213-parts-of-a-card](../rules/200-213-parts-of-a-card.md) |
| 205, 300 to 315 | the type, subtype and supertype tables, the per-type rules that compile into intrinsic abilities and checks | [300-310-card-types](../rules/300-310-card-types.md), [311-315-nontraditional-card-types](../rules/311-315-nontraditional-card-types.md) |
| 702 (contract only) | the keyword expansion contract; each keyword's own row lives in its CR 702 doc | the 702 docs |

## HLD

### Context

```mermaid
flowchart LR
  OT["Oracle text<br/>(snapshot id)"] --> OG["oracle-grammar<br/>parse_card"]
  OG -->|"readings (1..n)"| FR["gx-front::ogram<br/>lower, dedupe, select"]
  OG -->|Refusal| RF[("refusals.tsv<br/>card not in pool")]
  FR --> IR[("gx-ir<br/>published per card")]
  IR --> CF["gx-compile::filter"]
  IR --> CR["gx-compile::routine"]
  IR --> CK["gx-compile::keyword"]
  IR --> CL["gx-compile::layout"]
  CK --> CF & CR
  CF & CR & CL --> PG[("gx-prog program<br/>cards, faces, abilities,<br/>routines, filters, tables")]
  PG --> EX["gx-core::exec"]
  PG --> CH["gx-view::chars<br/>(base characteristics,<br/>signature)"]
  CH --> EX
```

Everything left of `gx-prog` runs at build time and may allocate (signed-off
scopes `front.parse`, `front.lower`, `compile.card`, `compile.link`). The
program is read-only bytes at run time; `gx-core` and `gx-view` index it and
never allocate.

### Flow

```mermaid
flowchart LR
  subgraph F["front end: once per Oracle update"]
    OT[("Oracle text")] --> OG["oracle-grammar"]
    OG -->|readings| LO["lower,<br/>canonicalise"]
    LO --> ONE{"one reading?"}
    ONE -->|no| SEL{"selection<br/>file?"}
  end
  OG -->|refusal| RF[["refused:<br/>unsupported"]]
  SEL -->|no| RF
  ONE -->|yes| IR[("published IR<br/>cards/ID.gxir")]
  SEL -->|yes| IR
  subgraph C["compile: once per card"]
    KW["expand<br/>keywords"] --> FI["filters to<br/>clauses"] --> RO["effects to<br/>routines"]
  end
  IR --> KW
  RO --> CD[("card<br/>definition")]
  subgraph L["link: once per game"]
    LK["link"]
  end
  CD --> LK
  KT[("keyword<br/>templates")] --> LK
  NT[("name table")] --> LK
  LK --> PG[("program")]
```

Data is drawn as cylinders and steps as boxes. A refusal is a result: the card
reports unsupported. Several readings that survive dedupe need a selection file
naming the one to keep. Each filter compiles to signature clauses plus a
residual routine and its read-sets.

### Decisions

| Decision | Chosen | Alternatives | Why (refs) |
|---|---|---|---|
| Whose IR the engine reads | our own `gx-ir`, lowered from oracle-grammar's `oracle-ir` | read `oracle-ir` directly | `oracle-ir` serves printing and round trips: it keeps receipts, spellings and `Named` forms ([`cards.rs`](https://github.com/vishvananda/oracle-grammar/blob/727c7c64b2752e993db0732716b2c7beeebfe95c/crates/oracle-ir/src/ir/cards.rs#L36)), and its schema is at version 229 with 50 frozen versions since 180 ([`ir.rs`](https://github.com/vishvananda/oracle-grammar/blob/727c7c64b2752e993db0732716b2c7beeebfe95c/crates/oracle-ir/src/ir.rs#L9)). One lowering module absorbs that churn. |
| Which upstream build we read | a pinned **face release** (`faces-oracle-<snapshot>-s<schema>-g<version>`) plus its `frozen_json` schema | build the grammar from source in our tree | Release tags are immutable and carry asset hashes ([`releases.md`](https://github.com/vishvananda/oracle-grammar/blob/727c7c64b2752e993db0732716b2c7beeebfe95c/docs/releases.md)); gorge already pins one this way. |
| Refusals | the card is not in the pool; its reason goes to `refusals.tsv` | partial card with missing parts | oracle-grammar refuses rather than guess ([`Refusal`](https://github.com/vishvananda/oracle-grammar/blob/727c7c64b2752e993db0732716b2c7beeebfe95c/src/engine.rs#L152)); a partial card plays wrong silently. |
| Multiple readings | lower all; drop the ones equal in `gx-ir`; if more than one remains, a reviewed entry in `front/readings.toml` (with a CR or ruling cite) picks one, else refuse | first reading; ranking | upstream returns every distinct reading and never orders them by score ([SPEC](https://github.com/vishvananda/oracle-grammar/blob/727c7c64b2752e993db0732716b2c7beeebfe95c/SPEC.md#L56)). Two readings can collapse in `gx-ir` when they differ only in printing. |
| Filter form | up to 4 signature clauses `(sig & mask) == want`, each with an optional context patch, then one residual routine | a tree walk (phase.rs), string properties (Forge), predicate objects (XMage) | the clause test is branch-free and needs no op dispatch; residual work runs only for survivors. |
| Context-relative atoms | the signature carries one-hot controller and owner bits, so "you control" and "an opponent controls" patch `mask` and `want` from the context at test time | always residual | "you control" is in most battlefield filters; one OR per patch keeps it in the signature. |
| Keywords | expanded at compile time into templates in the program; a granted keyword is a template id plus a parameter index | a keyword interpreter at run time | one contract, one place per keyword; grants (CR 613 layer 6) need no new code. |
| Program scope | per game: the linked cards of every deck and sideboard, all keyword templates, token definitions they create, and the shared name table | the whole card library | locality: about 100 card definitions instead of about 30,000; the name table serves CR 201.4 choices. |
| Op width | 8 bytes, fixed | variable length; 16 bytes | fixed width decodes with one load; operands that do not fit go to the routine's constant pool. |

## LLD

### Data

```mermaid
classDiagram
  class ProgramHeader {
    magic u32
    prog_version u16
    ir_version u16
    source_hash 32 bytes
    section offsets u32 x 12
  }
  class CardDef {
    name u32
    layout u8
    face_count u8
    first_face u16
    keyword_span u32
    flags u16
  }
  class Face {
    name u32
    mana_cost u32 (index into cost table)
    mana_value u8
    colors u8
    color_indicator u8
    types u16
    supertypes u8
    subtype_span u32
    power i8, toughness i8, pt_star u8
    loyalty u8, defense u8
    ability_span u32
    base_sig u128
  }
  class AbilityRec {
    kind u8
    zones u8
    flags u16
    cost routine u16
    effect routine u16
    targets span u16
    trigger event u16
    trigger filter u16
    condition routine u16
    timing u8, limit u8
    link_group u8
  }
  class FilterRec {
    clause_first u16
    clause_count u8
    patch u8
    residual routine u16
    self_reads u64
    ctx_reads u64
  }
  class Clause {
    mask u128
    want u128
  }
  class Routine {
    op_first u32
    op_count u16
    regs u8
    const_first u16
  }
  class Op {
    opcode u8
    modes u8
    a u16
    b u16
    c u16
  }
  CardDef "1" *-- "1..4" Face
  Face "1" *-- "*" AbilityRec
  AbilityRec --> Routine
  AbilityRec --> FilterRec
  FilterRec "1" *-- "1..4" Clause
  FilterRec --> Routine : residual
  Routine "1" *-- "*" Op
```

Byte budget: `CardDef` 16 B, `Face` 48 B, `AbilityRec` 24 B, `FilterRec` 24 B
plus 32 B per clause, `Routine` 12 B, `Op` 8 B. A typical card (one face,
two abilities, two filters of one clause, three routines of 12 ops) is about
550 B, so a 4-seat game of four 100-card Commander decks with about 350
distinct cards links to about 190 KB, plus the name table (about 30,000 names,
about 600 KB, shared by every game). The program does not depend on the seat
count; only the store does.

The **signature** (128 bits, in `chars`, one per slot):

| Bits | Field | Facet |
|---|---|---|
| 0 to 15 | card types (artifact, battle, conspiracy, creature, dungeon, enchantment, instant, kindred, land, phenomenon, plane, planeswalker, scheme, sorcery, vanguard, spare) | `CHARS_TYPES` |
| 16 to 23 | supertypes (basic, legendary, ongoing, snow, world, 3 spare) | `CHARS_TYPES` |
| 24 to 31 | colours W, U, B, R, G, colourless, multicoloured, spare | `CHARS_COLORS` |
| 32 to 39 | controller, one-hot per seat | `CONTROLLER` |
| 40 to 47 | owner, one-hot per seat | `OWNER` |
| 48 to 55 | zone, one-hot (library, hand, battlefield, graveyard, stack, exile, command, ante) | `ZONE` |
| 56 to 71 | status: tapped, flipped, face-down, phased-out, token, copy, transformed, attacking, blocking, blocked, summoning-sick, is spell, is ability, is card, is permanent, spare | `TAPPED`, `STATUS`, `COMBAT`, `ZONE` |
| 72 to 119 | keyword bits for the 48 keywords filters and checks ask about most (flying, reach, first strike, double strike, deathtouch, lifelink, trample, vigilance, haste, menace, defender, hexproof, shroud, indestructible, infect, wither, flash, changeling, ...) | `CHARS_ABILITIES` |
| 120 to 127 | spare (assigned by the 702 docs) | |

Subtypes are not in the signature: `chars` keeps up to 12 subtype ids inline per
object plus `ALL_CREATURE_TYPES` (changeling, CR 702.73) and the residual op
`HAS_SUBTYPE` scans them. Mana value, power, toughness, counters, names and
history are residual too.

### Algorithms

**Filter compile** (`gx-compile::filter`), once per filter:

```mermaid
flowchart TB
  A["IR filter tree"] --> B["negation normal form"]
  B --> C{"DNF has at most 4 clauses?"}
  C -- no --> R1["1 clause: the signature atoms shared by every branch;<br/>the rest of the tree is residual"]
  C -- yes --> D["classify each literal"]
  D --> E["signature atom: bit, polarity,<br/>optional context patch"]
  D --> F["residual atom: an op sequence returning a bool"]
  E --> G["clause mask, want; drop a contradictory clause"]
  F --> H["one residual routine;<br/>reads the matching clause index in r1"]
  G & H --> I["self_reads = facets of every atom on the candidate<br/>ctx_reads = facets of every patch and context read"]
  R1 --> I
```

**Filter test** (`gx-core::exec`), per candidate: about 6 instructions per
clause, plus the residual routine when there is one.

```text
test(filter f, candidate o, context ctx) -> bool
  sig = chars.signature[o.slot]                  // o already resolved: incarnation checked
  hit = NONE
  for k in 0 .. f.clause_count:
      c = program.clause[f.clause_first + k]
      (mask, want) = patch(c, f.patch, ctx)      // OR in one-hot(ctx.controller) etc.
      if sig & mask == want: hit = k; break
  if hit == NONE: return false
  if f.residual == NONE: return true
  return exec.run_predicate(f.residual, r0 = o, r1 = hit, ctx)
```

The scope's example "another creature you control" compiles to one clause
(creature bit set; controller bit `one-hot(ctx.controller)` set; patch
`CTRL_EQ`) and a one-op residual `NE r0, ctx.self`. `self_reads` is
`{CHARS_TYPES, CONTROLLER}`, `ctx_reads` is `{SRC_CONTROLLER, SRC_SELF}`.

**Routine compile** (`gx-compile::routine`): each IR instruction lowers to a
fixed op pattern. Oracle-grammar receipts (the typed result of an earlier
instruction) become registers; `If` becomes a condition routine and a
conditional jump; `Optional` becomes `CHOOSE_MAY` and a jump; a target becomes
a slot in the ability's target table, chosen by the `Cast` or `Activate` frame
(CR 601.2c) and read at resolution with `TARGET i`, which re-tests its filter
(CR 608.2b). Cost: linear in IR nodes; no op runs at compile time.

**Keyword expansion** (`gx-compile::keyword`): the contract every CR 702 doc
uses. A keyword's row names everything it becomes; nothing else in the engine
knows the keyword exists.

| Column | Meaning | Example: cycling {2} (702.29) | Example: flying (702.9) | Example: ward {2} (702.21) |
|---|---|---|---|---|
| sig bit | signature bit for filters and checks, or none | none | bit 72 | bit 89 |
| abilities | activated or triggered abilities, as templates with parameter slots | activated, zone hand, cost {2} + discard self, effect draw 1 | none | triggered on `BecameTarget` by an opponent's spell or ability, effect counter unless {2} is paid |
| statics | continuous effects it creates (a layer, a target set) | none | none | none |
| replacements | replacement effects (`repl_index` entries) | none | none | none |
| checks | named checks other frames run | none | `BLOCK_EVASION_FLYING` in `control::combat` (509.1b) | none |
| cast options | alternative or additional costs, timing, zones it lets a card be cast from | none | none | none |
| instances | `independent` (each instance works, CR 113.2c) or `redundant` | independent | redundant | independent |
| events | event kinds it adds for triggers ("when you cycle") | `Cycled` | none | none |

A granted keyword (CR 613 layer 6) adds `(template id, parameter index)` to the
object's ability list in `chars`; the parameters (costs, filters, numbers) were
compiled with the card that grants it.

**Card layout** (`gx-compile::layout`): one `CardDef` per Oracle card; the face
table holds every face the CR treats as a set of characteristics.

| Layout | Faces | Notes |
|---|---|---|
| normal, token definition | 1 | |
| split, fused split | 2 halves; the combined characteristics are derived in `chars` (CR 709.4) | mana value off the stack is the sum (CR 202.3d) |
| flip | 2 (unflipped, flipped) | CR 710 |
| transforming DFC, modal DFC | 2 | back face mana value from the front (CR 202.3b) |
| meld piece, melded | 1 each; the melded card is its own `CardDef` that names its two pieces | CR 713, 202.3c |
| adventurer (CR 715), omen, preparer | 2 (the card, the spell part) | layouts as oracle-grammar names them |
| room | 2 doors | a split layout (CR 709) |
| dungeon, plane, phenomenon, scheme, vanguard, conspiracy | 1 | command-zone cards, CR 309 to 315 |

### Read-sets and write-sets

| Element | Reads (facets) | Writes (facets) |
|---|---|---|
| filter signature clause | the facets of its bits (`CHARS_TYPES`, `CHARS_COLORS`, `CHARS_ABILITIES`, `CONTROLLER`, `OWNER`, `ZONE`, `TAPPED`, `STATUS`, `COMBAT`) | none |
| filter context patch | `SRC_CONTROLLER`, `SRC_SELF` | none |
| residual atoms | `CHARS_PT`, `CHARS_SUBTYPES`, `CHARS_NAME`, `COUNTERS`, `DAMAGE`, `ATTACH`, `HISTORY`, `TARGETS` as the atom needs | none |
| routine | declared per routine: the union of its ops' read facets | the union of the write-sets of the event kinds its ops emit |
| compile and link | IR files | program bytes (build time only) |

### Incremental behaviour

```mermaid
stateDiagram-v2
  [*] --> Clean
  Clean --> Stale: emit writes a facet in self_reads of this object
  Clean --> Stale: a facet in ctx_reads gets a new generation
  Stale --> Clean: derive re-runs the test for this (filter, object) entry
  Clean --> Gone: the object's incarnation changes
  Gone --> [*]
```

Filters are what views cache: `trig_index`, `sba_cand` and `cast_cand` keep
(filter, object) results and refresh one only when its `self_reads` meet the
object's dirty bits or its `ctx_reads` meet the dirty facet generations. The
program itself never changes, so a filter's read-sets are constants the views
read once at game start.

### Cost and allocation

| Work | Cost per transition |
|---|---|
| filter test, signature only | 1 load of 16 B, about 6 instructions per clause |
| filter test, residual | plus one routine run, usually 1 to 4 ops |
| op dispatch | 1 load of 8 B, one indirect branch |
| keyword | no run-time cost beyond the abilities and checks it expanded into |
| compile, link | none at run time; link of a 4-seat game is measured at G0 |

Allocations: none in `gx-core` and `gx-view` (the program is a borrowed byte
slice). Build time: `front.parse`, `front.lower`, `compile.card` and
`compile.link`, each a bump arena freed per card or per link.

### Invariants and verify

- Every filter's compiled form agrees with the IR filter evaluated by a naive
  tree interpreter (`gx-compile` test only) on generated objects: a property
  test over all filters in the library, run in CI.
- `self_reads` and `ctx_reads` are complete: under `verify`, each cached
  (filter, object) result is recomputed from scratch after every transition; a
  difference means a read-set left out a facet.
- Every op's read facets are within its routine's declared read-set; asserted
  by `gx-compile` when the routine is built.
- A `gx-ir` card round-trips: disassembling its compiled program gives back the
  canonical IR (`gx-compile` test).
- No program offset points outside its section; checked once at load.

### Failure modes

| Case | CR | Handling |
|---|---|---|
| oracle-grammar refuses the text (lexical, limit, no parse, binding) | none | card not in the pool; `refusals.tsv` row with the refusal kind |
| the IR holds an upstream `Named` (unreduced) form | none | `gx-front::ogram` refuses the card, kind `unreduced` |
| two or more readings differ in `gx-ir` and no selection entry exists | none | refuse, kind `ambiguous`; the selection file needs a CR or ruling cite |
| the face release schema is not the one `ogram` lowers | none | build fails; `ogram` matches one schema version exactly |
| an IR construct has no op pattern | none | refuse, kind `no-lowering`, naming the IR variant |
| a filter's DNF exceeds 4 clauses | none | shared atoms stay in the signature, the rest goes residual (slower, still correct) |
| an object would carry more than 12 subtypes | 205.3 | the `chars` entry sets an overflow flag and `verify` fails; a capacity limit, counted |
| a keyword has no contract row | 702 | refuse the card, kind `keyword` |

## How the reference engines do it

```mermaid
xychart-beta
  title "Effect vocabulary: one-shot effect kinds per front end"
  x-axis ["gorge APICode", "oracle-ir Operation", "Forge ApiType", "phase.rs Effect", "gaussian op target"]
  y-axis "kinds" 0 --> 250
  bar [84, 161, 204, 239, 120]
```

```mermaid
xychart-beta
  title "Filter vocabulary: object predicate kinds per front end"
  x-axis ["phase.rs TargetFilter", "oracle-ir ObjectFilter", "Forge CardProperty branches"]
  y-axis "kinds" 0 --> 300
  bar [61, 112, 297]
```

Counts are enum variants or branches at the pins: gorge
[`APICode`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/cards/compiled_codes.go#L49),
oracle-grammar [`Operation`](https://github.com/vishvananda/oracle-grammar/blob/727c7c64b2752e993db0732716b2c7beeebfe95c/crates/oracle-ir/src/ir/program.rs#L112)
and [`ObjectFilter`](https://github.com/vishvananda/oracle-grammar/blob/727c7c64b2752e993db0732716b2c7beeebfe95c/crates/oracle-ir/src/ir/objects.rs#L463),
Forge [`ApiType`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/ability/ApiType.java#L15)
and the `property.equals` or `startsWith` branches of
[`CardProperty`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/card/CardProperty.java#L42),
phase.rs [`Effect`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/phase-ast/src/types/ability.rs#L22088)
and [`TargetFilter`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/phase-ast/src/types/ability.rs#L8198).
gaussian's 120 is a target, not a count. A larger vocabulary is not better: the
op set must be small enough that `verify` and the scenarios cover every op.

```mermaid
flowchart LR
  subgraph gorge
    g1["Forge script lines"] --> g2["cards.SA:<br/>API name + param map"] --> g3["effects handlers<br/>by APICode"]
  end
  subgraph Forge
    f1["card script"] --> f2["AbilityFactory"] --> f3["SpellAbility + ApiType<br/>effect class"]
    f2 --> f4["Valid strings, read by<br/>CardProperty at run time"]
  end
  subgraph XMage
    x1["one Java class per card"] --> x2["CardImpl constructor<br/>adds Ability objects"] --> x3["Effect and Filter objects<br/>with Predicates"]
  end
  subgraph phase.rs
    p1["Oracle text"] --> p2["phase-parser<br/>(hand-written)"] --> p3["phase-ast Effect,<br/>TargetFilter"] --> p4["tree walk at run time"]
  end
```

| Engine | Where | Approach | Verdict | Evidence |
|---|---|---|---|---|
| gorge | [`cards.SA`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/cards/ir.go#L11), [`cardc`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/cardc/doc.go), [`OGRAM.lock`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/cardc/OGRAM.lock) | Forge scripts parsed into `SA` records: an API name, a parameter map and a sub-ability link, with a parameter set compiled at load. A typed IR (`cardc/ir`) and an oracle-grammar reader (`cardc/ogram`, schema 193) exist but nothing that plays a game imports them. | partial | Behaviour follows Forge's scripts closely (113.1 to 113.3d follow), but the front end is GPL-3.0 text that cannot be published, filters stay strings, and the typed IR is not yet on the play path. |
| Forge | [`AbilityFactory.getAbility`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/ability/AbilityFactory.java#L200), [`ApiType`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/ability/ApiType.java#L15), [`CardProperty.cardHasProperty`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/card/CardProperty.java#L42) | Each script line becomes a `SpellAbility` whose `ApiType` names one effect class; sub-abilities chain by SVar name. Filters (`ValidTgts`, `ValidCard`) stay strings and are split and compared on every test, about 297 string branches in a 2,135-line file. | partial | Broad and battle-tested, but every filter test re-reads text, read-sets are unknowable, and wording maps to behaviour only through hand-written scripts. |
| XMage | [`CardImpl`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/cards/CardImpl.java#L56), [`FilterImpl.match`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/filter/FilterImpl.java#L36), [`CyclingAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/CyclingAbility.java#L17) | One Java class per card builds its abilities in the constructor. A filter is a list of predicate objects ANDed on each test. A keyword is a class that composes an ordinary ability: cycling is an activated ability from the hand with a draw effect. | partial | Typed and precise per card, and its keyword classes are the nearest thing to our expansion contract. But there is no IR: behaviour is code, one class per card. The card classes (`Mage.Sets`) are not in the pinned checkout, so no card class was read. |
| phase.rs | [`parse_oracle_text`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/phase-parser/src/parser/oracle.rs#L9390), [`matches_target_filter`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/filter.rs#L4627), [`coverage.rs`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/coverage.rs#L6036) | A hand-written parser (about 785,000 lines with tests across `phase-parser` and `phase-ast`) turns Oracle text into `phase-ast` enums. Filters are trees walked per test. Text it cannot read becomes `Effect::Unimplemented`, which `coverage.rs` reports as a gap. | partial | The same input as ours (Oracle text) and a typed AST, but one parser with no refusal or multiple-reading discipline, a tree walk per filter test, and keywords synthesised into abilities in several places (for example [`keywords.rs`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/keywords.rs#L518)). Whether a card with a gap can enter a game is not established. |
| oracle-grammar | [`Refusal`](https://github.com/vishvananda/oracle-grammar/blob/727c7c64b2752e993db0732716b2c7beeebfe95c/src/engine.rs#L152), [`Parsed`](https://github.com/vishvananda/oracle-grammar/blob/727c7c64b2752e993db0732716b2c7beeebfe95c/src/engine.rs#L160), [`UnifiedCard`](https://github.com/vishvananda/oracle-grammar/blob/727c7c64b2752e993db0732716b2c7beeebfe95c/crates/oracle-ir/src/ir/cards.rs#L8) | An EBNF grammar with one meaning per production. Every distinct reading is returned, refusals are explicit, the IR is versioned and frozen per schema, and the grammar prints IR back to Oracle text. | our front end | Not a rules engine, by its own scope ([SPEC](https://github.com/vishvananda/oracle-grammar/blob/727c7c64b2752e993db0732716b2c7beeebfe95c/SPEC.md#L3)); it gives us the reading, we own the execution. |

## What we take and what we avoid

- Take from oracle-grammar: refusals and multiple readings as first-class
  results; frozen, versioned schemas; a print-back check that the IR says what
  the card says.
- Take from XMage: a keyword is a composition of ordinary abilities, not a
  special case scattered across the engine (its `CyclingAbility` shape is our
  contract's cycling row).
- Take from gorge: compiled codes resolved once at load rather than names
  compared during play.
- Avoid Forge's string filters re-read on every test, and phase.rs's per-test
  tree walks: both make read-sets impossible to state, which the incremental
  views need.
- Avoid phase.rs's placeholder effects: a card we cannot read is not in the pool.
- Avoid a per-card class or per-card code: every card is data.

## Scenarios

| Scenario | Proves |
|---|---|
| "Another creature you control dies" trigger: compiled filter is one clause and one residual op; the trigger fires for a second creature, not for itself | filter compile, 113.3c, read-sets |
| A creature gains cycling from an effect; it can cycle from the hand only while the effect applies to it there | keyword templates, 113.6, 702.29 |
| Two cycling instances on one card: two activated abilities, either usable | 113.2c, keyword `independent` |
| Two flying instances: one flying | keyword `redundant` |
| A split card off the stack: mana value is the sum; on the stack, the half cast | face table, 202.3d |
| A card whose readings differ and have no selection entry is refused and listed | front refusal, multiple readings |
| Ward triggers when an opponent's ability targets the permanent, not when its controller's does | keyword expansion to a triggered ability, 702.21 |

## Epics and stories

| Item | Kind | Label | Done when |
|---|---|---|---|
| Front end: oracle-grammar to `gx-ir` | epic | area/front | every card of the first Standard set is lowered or refused with a kind |
| Pin a face release and its frozen schema | story | area/front | `ogram` reads one release by hash; a schema mismatch fails the build |
| Refusal and selection files | story | area/front | `refusals.tsv` and `readings.toml` are generated and reviewed; a selection needs a cite |
| `gx-ir` types and published card files | story | area/ir | the IR crate, its version constant and a card file per accepted card |
| Compiler and program format | epic | area/compile | a 4-seat game's program links from IR and passes load checks |
| Op set and 8-byte encoding | story | area/prog | every opcode listed with its operands, read facets and event kind; disassembler round-trips |
| Filter compile and test | story | area/compile | the property test of compiled filters against the tree interpreter passes for the library |
| Keyword expansion contract | story | area/compile | the contract table type exists and the first 20 evergreen keywords fill it |
| Card layout and face tables | story | area/compile | every layout in the table above compiles; mana value cases of CR 202.3 pass |
| Name table for CR 201.4 | story | area/prog | choosing a card name offers every Oracle name and nothing else |

## Open questions

1. Subtypes inline (12 per object) or a per-object 512-bit set in `chars`: the
   set costs 64 B per slot (32 KB per game) but makes `HAS_SUBTYPE` one test.
2. Which 48 keywords get signature bits: a census of filters and checks over the
   first Standard sets should decide, not this list.
3. Do we fork oracle-grammar to add constructs it refuses, or file upstream and
   wait? The front-end rule says one front end, ours or a fork; the cost of a
   fork is re-releasing faces.
4. Is a game's program linked per game (locality) or shared across all games of
   a server process (one copy)? Both are immutable; the choice is cache against
   memory.

## Glossary additions

- **clause**: one `(sig & mask) == want` test of a filter, with an optional context patch.
- **context patch**: the rule that ORs a context value (the source's controller, owner) into a clause's mask and want at test time.
- **residual**: the routine a filter runs after a clause matches, for atoms the signature cannot hold.
- **reading**: one distinct meaning oracle-grammar returns for a card's text.
- **refusal**: oracle-grammar's or `gx-front::ogram`'s answer that a card has no acceptable reading; the card is not in the pool.
- **selection**: a reviewed entry that picks one reading when several remain in `gx-ir`.
- **face release**: a pinned, immutable oracle-grammar data release (faces, outcomes, manifest) read by `gx-front::ogram`.
- **keyword template**: a keyword's compiled abilities with parameter slots, shared by every card that has or grants that keyword.
- **link**: the build step that selects a game's card definitions, templates and tables into one program.
- **name table**: every Oracle card name with a 32-bit id, shared by all programs (CR 201.4).

## Module map additions

| Crate | Module | Owns | Mechanisms |
|---|---|---|---|
| `gx-front` | `readings` | the selection file and the refusal list | `front` |
| `gx-prog` | `filter` | filter records, clauses and read-sets | `filter` |
| `gx-compile` | `link` | linking a game's program from card IR | `compile` |
