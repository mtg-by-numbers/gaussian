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
  OT[("Oracle text")] --> OG["oracle-grammar"]
  OG -->|readings| FR["gx-front::ogram"]
  OG -->|refusal| RF[("refusals.tsv")]
  FR --> IR[("gx-ir")]
  IR --> CF["gx-compile::filter"]
  IR --> CR["gx-compile::routine"]
  IR --> CK["gx-compile::keyword"]
  IR --> CL["gx-compile::layout"]
  CK --> CF & CR
  CF & CR & CL --> PG[("gx-prog program")]
  PG --> EX["gx-core::exec"]
  PG --> CH["gx-view::chars"]
  CH --> EX
```

`gx-front::ogram` lowers, dedupes and selects readings; a refused card is a
row in `refusals.tsv`, not a pool member. The program holds cards, faces,
abilities, routines, filters and tables; `chars` reads its faces for layer 0
and builds each slot's signature.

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
| Op width | 8 bytes, fixed; three u16 operands | variable length; 16 bytes | fixed width decodes with one load; operands that do not fit go to the routine's constant pool. |
| How an ObjRef reaches an op | through a typed register or a context slot (`ctx.self`, `ctx.controller`, target *i*); an operand names the register, never the ObjRef | a 4-byte ObjRef inside the operand | an operand is u16 and the program is immutable, so it can never hold a run-time object; the register holds the 4-byte ObjRef and resolve checks its incarnation ([01](01-store-identity-zones.md)). |
| Evaluation | flat linear routines over typed registers, applied in order (D14, below) | a pointer tree; a deferred command buffer | CR 608.2c; see *Evaluation model*. |

## LLD

### Data

```mermaid
classDiagram
  CardDefinition "1" *-- "1..8" Face
  Face "1" *-- "*" AbilityRec
  AbilityRec --> Routine
  AbilityRec --> FilterRec
  FilterRec "1" *-- "1..4" Clause
  FilterRec --> Routine : residual
  Routine "1" *-- "*" Op
```

The class diagram shows relationships only; every record's bytes are below.
This doc is the single owner of the signature layout and of `Face` (D9);
[06](06-layers.md) and [11](11-copy-faces.md) cite them. Types (blue) name the
encoding of each field, so a `u32 offset`, a `u16 routine` id and a `u64 facets`
set read as different things even at the same width.

![Program header, 88 bytes](img/02-program-header.svg)

![Card definition, 16 bytes](img/02-card-def.svg)

![Face, 48 bytes](img/02-face.svg)

![AbilityRec, 24 bytes](img/02-ability.svg)

An ability's `trig_kind` and `trig_qual` are its **bucket key**
([03](03-events-journal.md), D5). `trig_qual` is a u8 index into the program's
qualifier-row table; row 0 is the empty qualifier every kind but `ZoneMove`
uses. A `ZoneMove` row holds the set of 03's zone-move classes the trigger can
hit (`Enter`, `Die`, `LeaveExile`, `LeaveHand`, `LeaveLibrary`, `Cease`,
`ToGraveyard`, `ToExile`, `ToHand`, `ToLibrary`, `ToStack`, `ToCommand`,
`Other`) as a u16, plus a cause mask and from- and to-zone masks tested after
the bucket read. "Dies" compiles to `{Die}`; "leaves the battlefield" to
`{Die, LeaveExile, LeaveHand, LeaveLibrary}`.

![FilterRec, 24 bytes](img/02-filter.svg)

![Clause, 32 bytes](img/02-clause.svg)

![Routine, 32 bytes](img/02-routine.svg)

![Op, 8 bytes](img/02-op.svg)

A typical card (one face, two abilities, two filters of one clause, three
routines of 12 ops) is about 600 B, so a 4-seat game of four 100-card
Commander decks with about 350 distinct cards links to about 210 KB, plus the
name table (about 30,000 names, about 600 KB, shared by every game). The program
does not depend on the seat count; only the store does.

The **signature** is 128 bits in `chars`, one for every slot (D9). Its
characteristic bits come from the layer walk ([06](06-layers.md)) and are
**chars fields**, published with the slot's view generation; its owner, zone and
status bits copy store facets. `controller` is the `chars` controller after
layer 2, not the store's `CONTROLLER` (D12).

![Signature, 16 bytes](img/02-signature.svg)

Subtypes are not in the signature: a `chars` entry keeps four subtype ids
inline, spills the rest ([06](06-layers.md)), and carries an all-creature-types
flag (changeling, CR 702.73); the residual op `HAS_SUBTYPE` scans them. Mana
value, power, toughness, counters, names and history are residual too.

### Algorithms

**Filter compile** (`gx-compile::filter`), once per filter:

```mermaid
flowchart TB
  A[("IR filter tree")] --> B["negation normal form"]
  B --> C{"at most 4 clauses?"}
  C -- no --> R1["shared atoms only"]
  C -- yes --> D["classify each literal"]
  D --> E["signature atom"]
  D --> F["residual atom"]
  E --> G["mask, want, patch"]
  F --> H["residual routine"]
  G & H --> I["read-sets"]
  R1 --> I
  I --> O[("FilterRec, Clauses")]
```

A signature atom is a bit, a polarity and an optional context patch; a
contradictory clause is dropped. Residual atoms become one routine that reads
the matching clause index in `r1`. When the disjunctive form exceeds four
clauses, one clause keeps the atoms every branch shares and the rest goes
residual. `chars_reads` and `self_reads` collect the fields and facets of every
atom on the candidate, `ctx_reads` those of every patch and context read.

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
`CTRL_EQ`) and a one-op residual `NE r0, ctx.self`. `chars_reads` is
`{CHARS_TYPES, CHARS_CONTROLLER}` (the layer-2 controller, D12), `self_reads`
is `{ZONE}`, `ctx_reads` is `{SRC_CONTROLLER, SRC_SELF}`.

**Routine compile** (`gx-compile::routine`): each IR instruction lowers to a
fixed op pattern. Cost is linear in IR nodes; no op runs at compile time.

| IR construct | Op pattern | CR |
|---|---|---|
| receipt (the typed result of an earlier instruction) | a register, its type fixed at compile time | 608.2c |
| `If` | a condition routine, then `JUMP_IF_NOT` | 608.2c |
| `Optional` ("you may") | `CHOOSE_MAY`, then a conditional jump | 608.2d |
| a target | a slot in the ability's target table, chosen by the `Cast` or `Activate` frame; read at resolution with `TARGET i`, which re-tests its filter | 601.2c, 608.2b |
| a set of objects or players ("each opponent") | `FOR_EACH_*` over a zone segment or index bucket, then `NEXT`; no list is built | 608.2c |
| a number (X, "for each") | constant, register, or a count op reading a maintained count | 107.3 |
| an object reference | a register or context slot holding the ObjRef | 400.7 |

**Keyword expansion** (`gx-compile::keyword`): the contract every CR 702 doc
uses. A keyword's row names everything it becomes; nothing else in the engine
knows the keyword exists.

| Column | Meaning | Example: cycling {2} (702.29) | Example: flying (702.9) | Example: ward {2} (702.21) |
|---|---|---|---|---|
| sig bit | signature bit for filters and checks, or none | none | bit 80 | bit 97 |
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

**Card layout** (`gx-compile::layout`): one card definition per Oracle card; the face
table holds every face the CR treats as a set of characteristics.

| Layout | Faces | Notes |
|---|---|---|
| normal, token definition | 1 | |
| split, fused split | 2 halves; the combined characteristics are derived in `chars` (CR 709.4) | mana value off the stack is the sum (CR 202.3d) |
| flip | 2 (unflipped, flipped) | CR 710 |
| transforming DFC, modal DFC | 2 | back face mana value from the front (CR 202.3b) |
| meld piece, melded | 1 each; the melded card is its own card definition that names its two pieces | CR 713, 202.3c |
| adventurer (CR 715), omen, preparer | 2 (the card, the spell part) | layouts as oracle-grammar names them |
| room | 2 doors | a split layout (CR 709) |
| dungeon, plane, phenomenon, scheme, vanguard, conspiracy | 1 | command-zone cards, CR 309 to 315 |

### Evaluation model

A routine is executed, never interpreted as a tree (D14): `gx-core::exec` walks
its ops by program counter; registers live in the `Resolve` frame; constants
live in the program; working memory comes from the caller's `Scratch` (D2). The
table compares this with a generic zero-allocation AST evaluator.

| Technique | Generic zero-alloc evaluator | gaussian | Why |
|---|---|---|---|
| node storage | flat node pool or reverse-Polish array | takes it: a routine is a flat run of 8-byte ops with jumps | one load per step; no pointers, so the program is a byte slice |
| identifiers | interned ids | takes it: name ids u32, card, face, subtype and routine ids u16 | compares are integer compares; the program never holds text |
| values | tagged value union | rejects the run-time tag: registers are 4 bytes, each typed at compile time | the compiler knows every receipt's type; no tag check per op |
| working memory | caller-provided scratch | takes it: the per-thread `Scratch` (D2) and the frame's registers | `gx-core` has no `alloc`; a suspended routine keeps its state in the frame |
| collections | iterators instead of slices | takes it: `FOR_EACH_*` loops over zone segments and index buckets; counts are maintained, never built | no list to allocate; "for each" is a loop |
| side effects | a deferred command buffer applied at the end | rejects it: each op calls `act`, which applies its events before the next op | CR 608.2c: later instructions see the results of earlier ones |
| simultaneity | implicit in the buffer flush | explicit: events that happen at once share an event batch id (D5) | triggers and replacements see one batch ("dies at the same time") without deferring mutation |

### Read-sets and write-sets

| Element | Reads (facets) | Writes (facets) |
|---|---|---|
| filter signature clause | chars fields of its bits (`CHARS_TYPES`, `CHARS_COLORS`, `CHARS_ABILITIES`, `CHARS_CONTROLLER`) and store facets (`CHARS_BASE` for the owner, `ZONE`, `TAPPED`, `PHASING`, `FACE_DOWN`, `COMBAT`) | none |
| filter context patch | `SRC_CONTROLLER`, `SRC_SELF` | none |
| residual atoms | chars fields `CHARS_PT`, `CHARS_SUBTYPES`, `CHARS_NAME`; store facets `COUNTERS`, `DAMAGE`, `ATTACH`, `HISTORY`, `STACK` (targets) as the atom needs | none |
| routine | `reads` and `chars_reads`: the union of its ops' reads | the union of the write-sets of the kinds in `events`; a layer part also `chars_writes` |
| compile and link | IR files | program bytes (build time only) |

### Incremental behaviour

```mermaid
stateDiagram-v2
  [*] --> Clean
  Clean --> Stale: self facet written
  Clean --> Stale: chars field changed
  Clean --> Stale: context generation moved
  Stale --> Clean: derive re-tests
  Clean --> Gone: incarnation changes
  Gone --> [*]
```

An entry goes stale when `emit` writes a facet in its `self_reads` for that
object, when `derive` reports a change to a field in its `chars_reads`, or
when a facet in its `ctx_reads` gets a new generation. Filters are what views cache: `trig_index`, `sba_cand` and `cast_cand` keep
(filter, object) results and refresh one only when its `self_reads` meet the
object's dirty bits, its `chars_reads` meet the slot's changed fields, or its
`ctx_reads` meet the dirty facet generations. The
program itself never changes, so a filter's read-sets are constants the views
read once at game start.

### Cost and allocation

| Work | Cost per transition |
|---|---|
| filter test, signature only | 1 load of 16 B, about 6 instructions per clause |
| register read of an ObjRef | 1 load of 4 B plus the resolve compare |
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
- `chars_reads`, `self_reads` and `ctx_reads` are complete: under `verify`, each cached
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
| an object carries more than 4 subtypes | 205.3 | the rest go to the `chars` spill pool ([06](06-layers.md)); spill overflow is a capacity stall, counted |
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
    g1[("Forge script lines")] --> g2["cards.SA records"] --> g3["handlers by APICode"]
  end
  subgraph Forge
    f1[("card script")] --> f2["AbilityFactory"] --> f3["SpellAbility, ApiType"]
    f2 --> f4[("Valid strings")]
  end
  subgraph XMage
    x1[("Java class per card")] --> x2["CardImpl constructor"] --> x3["Effects, Filters, Predicates"]
  end
  subgraph phase.rs
    p1[("Oracle text")] --> p2["phase-parser"] --> p3[("phase-ast enums")] --> p4["run-time tree walk"]
  end
```

gorge's `cards.SA` record is an API name plus a parameter map. Forge's `Valid`
strings are read by `CardProperty` on every test. XMage's constructor adds
`Ability` objects whose effects and filters are classes. phase.rs's parser is
hand-written and its `Effect` and `TargetFilter` trees are walked at run time.

| Engine | Where | Approach | Verdict | Evidence |
|---|---|---|---|---|
| gorge | [`cards.SA`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/cards/ir.go#L11), [`cardc`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/cardc/doc.go), [`OGRAM.lock`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/cardc/OGRAM.lock) | Forge scripts parsed into `SA` records: an API name, a parameter map and a sub-ability link, with a parameter set compiled at load. A typed IR (`cardc/ir`) and an oracle-grammar reader (`cardc/ogram`, schema 193) exist but nothing that plays a game imports them. | partial | Behaviour follows Forge's scripts closely (113.1 to 113.3d follow), but the front end is GPL-3.0 text that cannot be published, filters stay strings, and the typed IR is not yet on the play path. |
| Forge | [`AbilityFactory.getAbility`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/ability/AbilityFactory.java#L200), [`ApiType`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/ability/ApiType.java#L15), [`CardProperty.cardHasProperty`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/card/CardProperty.java#L42) | Each script line becomes a `SpellAbility` whose `ApiType` names one effect class; sub-abilities chain by SVar name. Filters (`ValidTgts`, `ValidCard`) stay strings and are split and compared on every test, about 297 string branches in a 2,135-line file. | partial | Broad and battle-tested, but every filter test re-reads text, read-sets are unknowable, and wording maps to behaviour only through hand-written scripts. |
| XMage | [`CardImpl`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/cards/CardImpl.java#L56), [`FilterImpl.match`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/filter/FilterImpl.java#L36), [`CyclingAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/CyclingAbility.java#L17) | One Java class per card builds its abilities in the constructor. A filter is a list of predicate objects ANDed on each test. A keyword is a class that composes an ordinary ability: cycling is an activated ability from the hand with a draw effect. | partial | Typed and precise per card, and its keyword classes are the nearest thing to our expansion contract. But there is no IR: behaviour is code, one class per card. The card classes (`Mage.Sets`) are not in the pinned checkout, so no card class was read. |
| phase.rs | [`parse_oracle_text`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/phase-parser/src/parser/oracle.rs#L9390), [`matches_target_filter`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/filter.rs#L4627), [`coverage.rs`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/coverage.rs#L6036) | A hand-written parser (785,065 lines of `.rs` in `phase-parser` and `phase-ast` at the pin, counted with `find crates/phase-parser crates/phase-ast -name '*.rs' \| xargs cat \| wc -l`; 233,716 of them in test files) turns Oracle text into `phase-ast` enums. Filters are trees walked per test. Text it cannot read becomes `Effect::Unimplemented`, which `coverage.rs` reports as a gap. | partial | The same input as ours (Oracle text) and a typed AST, but one parser with no refusal or multiple-reading discipline, a tree walk per filter test, and keywords synthesised into abilities in several places (for example [`keywords.rs`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/keywords.rs#L518)). Whether a card with a gap can enter a game is not established. |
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

1. Subtypes: four inline plus spill, or a per-object 512-bit set: the set
   costs 64 B per slot but makes `HAS_SUBTYPE` one test.
2. Which 48 keywords get signature bits: a census of filters and checks over the
   first Standard sets should decide, not this list.
3. Do we fork oracle-grammar to add constructs it refuses, or file upstream and
   wait? The front-end rule says one front end, ours or a fork; the cost of a
   fork is re-releasing faces.
4. Is a game's program linked per game (locality) or shared across all games of
   a server process (one copy)? Both are immutable; the choice is cache against
   memory.

## Glossary additions

- Renamed: `CardDef` is now **card definition**; the facets `STATUS` and `TARGETS` are now `TAPPED`/`PHASING`/`FACE_DOWN` and `STACK` ([glossary](../glossary.md)). `OWNER` stays a store facet, one of the five [03](03-events-journal.md) reserves; the signature's owner byte reads it.
- **qualifier row**: the program-table row an ability's `trig_qual` names: a set of zone-move classes, a cause mask and from- and to-zone masks; with `trig_kind` it is the ability's bucket key.
- **clause**: one `(sig & mask) == want` test of a filter, with an optional context patch.
- **context patch**: the rule that ORs a context value (the source's controller, owner) into a clause's mask and want at test time.
- **residual**: the routine a filter runs after a clause matches, for atoms the signature cannot hold.
- **reading**: one distinct meaning oracle-grammar returns for a card's text.
- **refusal**: oracle-grammar's or `gx-front::ogram`'s answer that a card has no acceptable reading; the card is not in the pool.
- **selection**: a reviewed entry that picks one reading when several remain in `gx-ir`.
- **face release**: a pinned, immutable oracle-grammar data release (faces, outcomes, manifest) read by `gx-front::ogram`.
- **keyword template**: a keyword's compiled abilities with parameter slots, shared by every card that has or grants that keyword.
- **chars field**: one named output of the layer walk (`CHARS_TYPES`, `CHARS_CONTROLLER`, ...); a bit of a 16-bit field mask carried with the slot's view generation, not a store facet (D12).
- **register**: a 4-byte value slot of a routine in its frame, typed at compile time; the only way an ObjRef reaches an op.
- **link**: the build step that selects a game's card definitions, templates and tables into one program.
- **name table**: every Oracle card name with a 32-bit id, shared by all programs (CR 201.4).

## Module map additions

| Crate | Module | Owns | Mechanisms |
|---|---|---|---|
| `gx-front` | `readings` | the selection file and the refusal list | `front` |
| `gx-prog` | `filter` | filter records, clauses and read-sets | `filter` |
| `gx-compile` | `link` | linking a game's program from card IR | `compile` |
