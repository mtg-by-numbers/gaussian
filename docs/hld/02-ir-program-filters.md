# IR, program and filters

Oracle text reaches the engine through one path: [**`oracle-grammar`**](https://github.com/vishvananda/oracle-grammar) parses it,
`gx-front::ogram` lowers each accepted reading into `gx-ir`, and `gx-compile`
turns the IR into a pointer-free **program** of 8-byte **ops**, **filters** and
**card definitions**. A filter is at most four 128-bit **signature** tests plus
one residual routine, so the common predicate ("creature you control") costs two
128-bit compares and no op dispatch. Keywords are not interpreted at run time:
each one expands at compile time into abilities, statics, replacements, checks
or cast options, under one contract that every CR 702 doc fills in. Terms: [glossary](../glossary.md).

> **Front end powered by [`oracle-grammar`](https://github.com/vishvananda/oracle-grammar):** `gaussian` reads pinned, checksummed **face releases** from [`oracle-grammar`](https://github.com/vishvananda/oracle-grammar) (Apache-2.0) rather than hand-scripting cards or parsing raw English in the engine; cards upstream cannot parse unambiguously are refused, never silently guessed.

## Rules designed here

<details>
<summary>Full numbers: rules designed here, 6 rows</summary>

| CR | What this topic designs | Rules doc |
|---|---|---|
| 112 | a spell is a card (or copy) on the stack; its characteristics come from its card definition through `chars` | [112-spells](../rules/112-spells.md) |
| 113 | the ability kinds of the IR and the program (spell, activated, triggered, static, mana, loyalty), the zones each functions in (113.6), sources and controllers (113.7, 113.8) | [113-abilities](../rules/113-abilities.md) |
| 115 | target specifications compiled from the IR; target legality as a filter (115.2, 115.3, 115.5) | [115-targets](../rules/115-targets.md) |
| 200 to 213 | the parts of a card: which become characteristics in the face table, which stay presentation | [200-213-parts-of-a-card](../rules/200-213-parts-of-a-card.md) |
| 205, 300 to 315 | the type, subtype and supertype tables, the per-type rules that compile into intrinsic abilities and checks | [300-310-card-types](../rules/300-310-card-types.md), [311-315-nontraditional-card-types](../rules/311-315-nontraditional-card-types.md) |
| 702 (contract only) | the keyword expansion contract; each keyword's own row lives in its CR 702 doc | the 702 docs |

</details>

## HLD

### Context

![Oracle text through oracle-grammar, gx-front, gx-ir and the gx-compile passes to the gx-prog program, then read by exec and chars.](img/02-compile-pipeline.svg)

`gx-front::ogram` lowers, dedupes and selects readings; a refused card is a
row in `refusals.tsv`, not a pool member. The program holds cards, faces,
abilities, routines, filters and tables; `chars` reads its faces for layer 0
and builds each slot's signature.

Everything left of `gx-prog` runs at build time and may allocate (signed-off
scopes `front.parse`, `front.lower`, `compile.card`, `compile.link`). The
program is read-only bytes at run time; `gx-core` and `gx-view` index it and
never allocate.

### Flow

![Front end once per Oracle update, compile once per card, link once per game.](img/02-lifecycle-stages.svg)

Data is drawn as cylinders and steps as boxes. A refusal is a result: the card
reports unsupported. Several readings that survive dedupe need a selection file
naming the one to keep. Each filter compiles to signature clauses plus a
residual routine and its read-sets.

### Decisions

<details>
<summary>Chosen, alternatives and why: 19 rows</summary>

| Decision | Chosen | Alternatives | Why (refs) |
|---|---|---|---|
| Whose IR the engine reads | our own `gx-ir`, lowered from oracle-grammar's `oracle-ir` | read `oracle-ir` directly | `oracle-ir` serves printing and round trips: it keeps receipts, spellings and `Named` forms ([`cards.rs`](https://github.com/mtg-by-numbers/oracle-grammar/blob/01b266842c790f9f19c784d6f63dc0a997ee3a53/crates/oracle-ir/src/ir/cards.rs#L40)), and its schema is at version 240 with 61 frozen versions since 180 ([`ir.rs`](https://github.com/mtg-by-numbers/oracle-grammar/blob/01b266842c790f9f19c784d6f63dc0a997ee3a53/crates/oracle-ir/src/ir.rs#L9)). One lowering module absorbs that churn. |
| Which upstream build we read | a pinned **face release** (`faces-oracle-<snapshot>-s<schema>-g<version>`) plus its `frozen_json` schema, from our fork, which adds corrections to upstream's grammar; the address and the commit are one pin, `[oracle_grammar]` in `tools/spike/pins.toml` | build the grammar from source in our tree | Release tags are immutable and carry asset hashes ([`releases.md`](https://github.com/mtg-by-numbers/oracle-grammar/blob/01b266842c790f9f19c784d6f63dc0a997ee3a53/docs/releases.md)); gorge already pins one this way. |
| Refusals | the card is not in the pool; its reason goes to `refusals.tsv` | partial card with missing parts | oracle-grammar refuses rather than guess ([`Refusal`](https://github.com/mtg-by-numbers/oracle-grammar/blob/01b266842c790f9f19c784d6f63dc0a997ee3a53/src/engine.rs#L187)); a partial card plays wrong silently. |
| Multiple readings | lower all; drop the ones equal in `gx-ir`; if more than one remains, a reviewed entry in `front/readings.toml` (with a CR or ruling cite) picks one, else refuse | first reading; ranking | upstream returns every distinct reading and never orders them by score ([SPEC](https://github.com/mtg-by-numbers/oracle-grammar/blob/01b266842c790f9f19c784d6f63dc0a997ee3a53/SPEC.md#L87)). Two readings can collapse in `gx-ir` when they differ only in printing. |
| Filter form | up to 4 signature clauses `(sig & mask) == want`, each with an optional context patch, then one residual routine | a tree walk (phase.rs), string properties (Forge), predicate objects (XMage) | the clause test is branch-free and needs no op dispatch; residual work runs only for survivors. |
| Context-relative atoms | the signature carries one-hot controller and owner bits, so "you control" and "an opponent controls" patch `mask` and `want` from the context at test time | always residual | "you control" is in most battlefield filters; one OR per patch keeps it in the signature. |
| Keywords | expanded at compile time into templates in the program; a granted keyword is a template id plus a parameter index | a keyword interpreter at run time | one contract, one place per keyword; grants (CR 613 layer 6) need no new code. |
| Program scope | per game: the linked cards of every deck and sideboard, all keyword templates, token definitions they create, and the shared name table | the whole card library | locality: about 100 card definitions instead of about 30,000; the name table serves CR 201.4 choices. |
| Mana-ability bit | `gx-compile::routine` sets it once per activated ability from the IR: no target, could add mana, no loyalty cost, and no library move in its own cost parts or routine ops; replacement effects are never read, its own self-replacement steps are | decide at run time from the board; trust a keyword or a front-end label | CR 605.1a as changed for the 2026-11-06 pin ([rules blog post](https://magic.wizards.com/en/news/feature/magic-rules-blog-mana-abilities), [Hobbit update bulletin](https://magic.wizards.com/en/news/announcements/the-hobbit-update-bulletin)) makes the test a fact of the card's own text, so a static bit is exact and free at run time |
| Op width | 8 bytes, fixed; three u16 operands | variable length; 16 bytes | fixed width decodes with one load; operands that do not fit go to the routine's constant pool. |
| Op set | 109 ops in nine op groups with frozen opcodes, 0xA0 to 0xFF free for growth, the deferred groups' blocks pending page 3 ([Op catalogue](#op-catalogue)) | one op per oracle-grammar operation (162) or per Forge `ApiType` (204) | composite actions are routines of a few ops, so `verify` and the scenarios can cover every op; reserved blocks keep a deferred landing additive (D23, D24). |
| Op result | ops write results to a `dst` register; a predicate returns its `RETURN` operand | a condition flag in the frame | a flag must survive a suspension, so it would need frame bytes ([04](04-control-stack.md)); a register already does. |
| How an ObjRef reaches an op | through a typed register or a context slot (`ctx.self`, `ctx.controller`, target *i*); an operand names the register, never the ObjRef | a 4-byte ObjRef inside the operand | an operand is u16 and the program is immutable, so it can never hold a run-time object; the register holds the 4-byte ObjRef and resolve checks its incarnation ([01](01-store-identity-zones.md)). |
| Evaluation | flat linear routines over typed registers, applied in order (D14, below) | a pointer tree; a deferred command buffer | CR 608.2c; see *Evaluation model*. |
| Sets built during one resolution | up to 6 **set registers**, each a bitset of S/8 bytes in the `Resolve` frame's set tail ([Set registers](#set-registers)) | ObjRef lists in a store pool with register handles; views recomputed from the event log or batch ids | measured: no pool ability holds more than 5 sets live at once; 488 B worst case inside the control stack against 5,120 B of new store for lists; the log is gone under `NoJournal` (D6). CR 608.2c, 400.7j |
| Stale members | every incarnation bump clears the slot's bit in every set register, except the op's collect register, which sets it | store an incarnation per member | one rule with 06's locked sets; a bit then always names the slot's current object. CR 400.7, 400.7j |
| Multi-object choices | `CHOOSE_OBJS`: one `Choose` decision per pick into a set register, `DONE` after `min` | one decision whose answer is a subset | search branches stay dense integers ([04](04-control-stack.md)); 1,542 cards. CR 601.2c, 608.2d |
| Sets of players | a seat mask in a scalar register, walked by `FOR_EACH_MASK` | a set register | eight seats fit one byte of a 4-byte register. CR 102.1, 608.2f |
| IR version | a compile-time hash of `gx-ir`'s source files ([The IR version](#ir-version)) | a hand-bumped `IR_VERSION` number; a checked-in fingerprint verified by a test | every IR pull request edited the one number line, so each merge conflicted every other open IR pull request (D-IR-HASH, 12-06); a checked-in fingerprint is a shared line again. |

</details>

## LLD

### Data

![Record containment: a card definition holds faces, a face holds ability records, a filter record holds clauses and a routine holds ops.](img/02-card-def-records.svg)

The class diagram shows relationships only; every record's bytes are below.
This doc is the single owner of the signature layout and of `Face` (D9);
[06](06-layers.md) and [11](11-copy-faces.md) cite them. Types (blue) name the
encoding of each field, so a `u32 offset`, a `u16 routine` id and a `u64 facets`
set read as different things even at the same width.

![Program header, 88 bytes](img/02-program-header.svg)

![Card definition, 16 bytes](img/02-card-def.svg)

![Face, 48 bytes](img/02-face.svg)

The figure's 4-byte `reserve` holds the layer-0 attachment and keyword-parameter
facts in little-endian order: byte 0 (`mech`) packs `attach` in bits 0–1 (0
none, 1 Aura, 2 Equipment, 3 Fortification; CR 301.5, 301.6, 303.4) and
`landwalk` in bits 2–6 (the basic land type bitset in WUBRG order; CR 702.14a),
leaving bit 7 free; bytes 1–2 hold `enchant` (u16, the card types an Aura's host
must have one of, 0 for any permanent; CR 702.5a); byte 3 holds `protection`
(u8: bits 0–4 the colours the face has protection from, bit 5 protection from
everything, bit 6 that its printed quality filters also protect it; CR 702.16a,
702.16j). `landwalk` is the
fifth byte of layer-0 facts (a fourth field beside `attach`, `enchant` and
`protection`) and shares byte 0 with `attach` because `attach` has four values
(2 bits) and `landwalk` covers five basic land types (5 bits), keeping the
48-byte record unchanged. The face the layer walk reads
(a `Program` supplies it as `gx_view::ce::part::Face`,
`crates/gx-view/src/ce/part/face.rs`) keeps separate fields and packs or
unpacks these four bytes through `Face::mech_bytes` and
`Face::with_mech_bytes`; no program table encodes the 48-byte record yet.

![AbilityRec, 24 bytes](img/02-ability.svg)

An ability's `trig_kind` and `trig_qual` are its **bucket key**
([03](03-events-journal.md), D5). `trig_qual` is a u8 index into the program's
qualifier-row table; row 0 is the empty qualifier every kind but `ZoneMove`
uses. A `ZoneMove` row holds the set of 03's zone-move classes the trigger can
hit (`Enter`, `Die`, `LeaveExile`, `LeaveHand`, `LeaveLibrary`, `LeaveOther`, `Cease`,
`ToGraveyard`, `ToExile`, `ToHand`, `ToLibrary`, `ToStack`, `ToCommand`,
`Other`) as a u16, plus a cause mask and from- and to-zone masks tested after
the bucket read. "Dies" compiles to `{Die}`; "leaves the battlefield" to
`{Die, LeaveExile, LeaveHand, LeaveLibrary, LeaveOther}`.

![FilterRec, 24 bytes](img/02-filter.svg)

The 24-byte `FilterRec` above is the planned program-table form; it was never
built. The record as built is in [The filter record as built](#the-filter-record-as-built).

![Clause, 32 bytes](img/02-clause.svg)

![Routine, 40 bytes](img/02-routine.svg)

A routine's `events` is a u128 kind mask, as every kind mask is (D5, D24), so the
record is 40 bytes and keeps 8-byte alignment.

![Op, 8 bytes](img/02-op.svg)

A typical card (one face, two abilities, two filters of one clause, three
routines of 12 ops) is about 620 B, so a 4-seat game of four 100-card
Commander decks with about 350 distinct cards links to about 220 KB, plus the
name table (about 30,000 names, about 600 KB). The name table holds every Oracle
name of one pinned card-data release, sorted; a name's id is its sorted index, so
every program linked from that release shares the table and its ids. The program
does not depend on the seat count; only the store does.

The **signature** is 128 bits in `chars`, one for every slot (D9). Its
characteristic bits come from the layer walk ([06](06-layers.md)) and are
**chars fields**, published with the slot's view generation; its owner, zone and
status bits copy store facets. `controller` is the `chars` controller after
layer 2, not the store's `CONTROLLER` (D12).

![Signature, 16 bytes](img/02-signature.svg)

Subtypes are not in the signature: a `chars` entry keeps eight subtype ids
inline ([06](06-layers.md); more is a capacity stall), and carries an all-creature-types
flag (changeling, CR 702.73); the residual op `HAS_SUBTYPE` scans them. Mana
value, power, toughness, counters, names and history are residual too.

<a id="ir-version"></a>**The IR version** (D-IR-HASH). `gx_ir::IR_VERSION` is a
u32 computed at compile time, never edited by hand: FNV-1a over every
`crates/gx-ir/src/**/*.rs` file in path order (name, then text with `\r`
dropped), folded to 32 bits. The file list (`gx_ir::IR_SOURCES`) comes from a
scan of `src/` by `tools/gen/sources.py`, run by the crate's `build.rs` under
Cargo and by `gx_sources` in its `BUILD.bazel` under Bazel, so both builds hash
the same bytes and get the same value. Any edit under `src/`, a comment
included, gives a new version; two pull requests that append different
variants change different lines and never conflict over it. The value is an
identity, not an order: consumers compare it for equality only. It keys the
lowering cache (`gx-front::lower::cache`) and is stamped, as information, into
stall-repro files ([16](16-scenarios.md)). Code comments do not name a version
number for an appended variant; they name the pull request or the lane.

### Algorithms

**Filter compile** (`gx-compile::filter`), once per filter:

![Filter compile: negation normal form, at most four clauses, signature and residual atoms, read-sets.](img/02-filter-compile.svg)

A signature atom is a bit, a polarity and an optional context patch; a
contradictory clause is dropped. Residual atoms become up to four atoms, each tagged with the
clauses it applies to. When the disjunctive form exceeds four
clauses the card is refused (`compile:filter clauses`). `chars_reads` and `self_reads` collect the fields and facets of every
atom on the candidate, `ctx_reads` those of every patch and context read.

**Filter test** (`gx-core::exec`), per candidate: about 6 instructions per
clause, plus the residual routine when there is one.

```text
test(filter f, candidate o, context ctx) -> bool
  sig = chars.signature[o.slot]                  // o already resolved: incarnation checked
  for k in 0 .. f.clause_count:
      c = program.clause[f.clause_first + k]
      (mask, want) = patch(c, f.patch, ctx)      // OR in one-hot(ctx.controller) etc.
      if sig & mask != want: continue
      if f.residual == NONE: return true
      if exec.run_predicate(f.residual, r0 = o, r1 = k, ctx): return true
  return false                                   // no clause matched both
```

The scope's example "another creature you control" compiles to one clause
(creature bit set; controller bit `one-hot(ctx.controller)` set; patch
`CTRL_EQ`) and a two-op residual `NE r2, r0, ctx.self`, `RETURN r2`. `chars_reads` is
`{CHARS_TYPES, CHARS_CONTROLLER}` (the layer-2 controller, D12), `self_reads`
is `{ZONE}`, `ctx_reads` is `{SRC_CONTROLLER, SRC_SELF}`.

**Filters at target legality.**
A target specification carries its compiled filter inline
(`gx_prog::filter::Filter`, `Copy`, no program reference), because the
`Program` trait has no filter table yet; `gx-core::target::legal` tests it
last, on the `chars` entry it already loads, so a spec with no filter pays one
compare. Three readings of the design above:

- **Patch per clause.** Each clause carries its own patch byte, so
  "you control" and "an opponent controls" can sit in different clauses of one
  filter; 02-filter's single `patch` byte is the case of one clause.
  `CTRL_NE` and `OWNER_NE` hold when some other seat's bit is set (an
  opponent is every other seat in a free-for-all game, CR 102.3); an object
  with no controller is controlled by no opponent.
- **Residual atoms, not a routine, at target legality.** The residual of a
  target filter is up to four predicate atoms (power, toughness, mana value
  against a constant, CR 107.1), each tagged with the clauses it applies to. A candidate passes when some
  clause matches its signature and every atom tagged for that clause holds, so
  a union of clauses with one signature passes a candidate that fits any one
  of them. Target legality runs where no `Resolve` frame exists (601.2c,
  608.2b), and each atom is what the two-op residual routine would compute. A
  residual that needs ops (a number that is not a constant) refuses the card with an
  `engine:` kind.
- **"Another" in a spell's target** (`Not(SameObject(Source))`) compiles to
  no literal: the spell is on the stack and cannot target itself (CR 115.5).
  Anywhere else (an ability's target, a set, a cost) it is a `SOURCE` atom
  (`NE`, value 1) read against `FilterCx::source`, the ability's source as an
  `ObjRef` (CR 109.2, 115.1 family). An ability's candidates exclude only the
  ability itself (115.5); its source is excluded only by this atom.
- **The card the source became** (`Not(SameObject(SourceCard))`, "return another
  target artifact card from your graveyard to your hand"): an ability that
  refers to "the card this became" names the same card through a zone change,
  where "this" is a new object (CR 400.7e, 603.6). It is a `SOURCE_CARD` atom
  (`NE`, value 1) beside `SOURCE`, comparing slots and not incarnations, and
  `gx-front::lower::filter` lowers it only from the query
  `Query{index: 0, objects: InZone{objects: One(EventDestination), zone: Z}}`
  inside a trigger on the source's own zone change to `Z` (a thread-local the
  trigger's lowering holds), so the same query anywhere else keeps its kind
  refusal.
- **Player or object** (`TargetKind::Any` with a filter, "target player or
  planeswalker"): players, or a battlefield creature, planeswalker or battle
  that passes the filter (CR 115.4, 115.1).
- **Target opponent** (`Target.players == Players::Opponents`, "target opponent",
  "target opponent or planeswalker"; CR 102.2, 115.1c): the spec's player part
  names only an opponent of the controller; it is `Target::OPPONENTS`, bit 15 of the
  spec's `types` (the signature's spare card-type bit, read by no spec), which
  `target::legal` and the candidate listing test and the card-type test ignores.
- **Object of several zones** (`TargetKind::Either(Zone, Zone)`, `TargetKind::Among([Zone; 3])`,
  "target spell or permanent"; CR 115.1, 601.2c, 707.10c): one target, an object in any
  of the zones (`zones` holds a bit for each), filtered by `AnyOf` with one part a zone:
  the part names its zone (`Spell` or a stack ability, `Permanent`, else `Zone(z)`) beside
  that kind's own words. The parser writes it as modes nobody announces
  (`ModeMechanism::Implied`); `gx-front::lower::lanes::m1p_implied` writes any ability or
  mode that holds such modes again as one target and the one body the options share, so a
  copy or a changed target may take another kind.
- **A change of a spell** (the parser's `ChangeSpell`; CR 611.2a, 400.7a, 603.7b): of one
  spell, it is the continuous effect the same words make of a permanent, one record on that
  spell, which goes with it to the permanent it becomes (`gx-front::lower::effects::spell_change`).
  The next spell a player casts this turn is given cascade or storm by a delayed trigger that
  fires once (`mech::kw3::cast_grant::next_spell`); every other change of a next spell refuses.

- **Event group** (`ObjSet::EventGroup`, `Filter::EVENT_GROUP`, `atom::EVENT_GROUP`;
  CR 603.2, 603.2c, 603.10a): valid in a triggered ability whose event names an
  object, a "one or more" batch trigger (`TriggerEvent::Batch`) or a trigger
  with no batch word, whose group holds the one member the event names. Rather
  than scanning slots or using `set[0]`,
  `FOR_EACH_OBJ`, `NEXT` and `COUNT` iterate the resolving ability's event-group
  run in `store.targets` (carried from `Pending.group_at` through `Slot.choice_at`
  to `Exec.group`, [08](08-triggers.md)), yielding exact pre-move `ObjRef`s so
  `GET` reads held LKI even after tokens cease and slots are reused.
- **A commander** (`ObjSet::Commander`, `atom::COMMANDER`; CR 903.3): reads the
  slot's `cmdr` marker, which is store state and never a characteristic, so the
  atom adds no `chars` field or store facet to the read-set. The candidate
  carries one `commander` bit, filled where the candidate is built and only for
  a filter that holds the atom (`Filter::reads_commander`); a token or a copy
  never passes (CR 903.3a, 707.2), and a last-known-information entry (no live
  slot) reads false. A card's filter text reaches the atom through the compile
  side ([903](../rules/903-commander.md)).
- **Attacking a seat** (`Filter::AttackingPlayer`, `atom::ATTACKING_SEAT`; CR
  508.1b): a creature attacks one player, planeswalker or battle, so "attacking
  you" is the seat the attacker's combat-table row targets, never
  merely `Filter::Attacking`. The candidate carries one `defender` byte — `0`
  not attacking, `1` the ability's controller, `2` another seat (CR 102.3) —
  filled by the callers that hold the store (`gx_core::control::combat::defender_code`,
  through `Filter::reads_defender`) and left `0` where a layer walk has no
  combat table; a creature attacking a planeswalker or battle the controller
  controls attacks no player (508.1b, the reason `TriggerEvent::AttacksDefender`
  carries its `walkers` word), so it answers `0` too.
- **Filter site table** (`gx-compile::filter::sites`): one table (`SITES`)
  declares, for every filter site, the guarded facts (`Fact`) whose engine fills
  them — announced X, computed operands, earlier targets, defending player,
  event player, counters and attachment state, printed kinds, the card a source
  became (`SOURCE_CARD`, CR 400.7e) and damage history (`MARK`, CR 510.2). A
  filter compiled at a site that does not fill a guarded fact it reads refuses
  by that fact's refusal name; `tests/filter_sites.rs` walks every site against
  every guarded fact and requires every `needs` bit to be classed in `Fact` or
  `UNGUARDED`.
- **A count of counters** (`Filter::Counters`, `atom::COUNTERS`; CR 122.1):
  `value` packs the counter-pool id in its low byte (`atom::ANY_COUNTER` counts
  every kind, loyalty and defense included) and a constant threshold of 0 to
  127 in its high byte. The count is slot state, so the candidate carries it in
  `Candidate::counters`, filled only for a filter that holds the atom
  (`Filter::reads_counters`) from the slot's cells (`gx_view::chars::fill_counters`).
  Only a site whose engine fills it may compile the atom (`fills::TARGET`,
  `fills::ROUTINE`); anywhere else, a static's scope included (the layer walk
  does not re-test a member whose counters changed), compile refuses
  `engine:counter filter site`. A filter that counts two kinds refuses
  `engine:counter filter kinds`, and a routine that tests the count of an
  object that may have left refuses `engine:counter test of a gone object`
  (CR 122.2: the last-known information keeps no count).
- **Attachment state** (`Filter::Modified`, `Filter::Equipped`, `Filter::Enchanted`,
  `atom::WORN`; CR 700.9, 301.5, 303.4): `value` is a mask (`atom::worn`:
  equipped 1, enchanted 2, modified 4) over `Candidate::worn`, filled by
  `gx_view::chars::fill_worn` from the host's attachment chain
  (`emit::attach::attached_to`), each attachment's subtypes as layer 4 leaves
  them and its phasing, and the host's counters. Modified is a counter of any
  kind, an Equipment, or an Aura the host's own controller controls. The atom
  shares `needs::COUNTERS` (so `Filter` keeps its size): the sites that fill
  counters fill it too (`fills::TARGET`, `ROUTINE`, `TRIGGER`, `STATE`), and any
  other refuses `engine:counter filter site`. A static's scope refuses
  `engine:attachment state in a static scope`. A damage row's subject refuses
  `engine:attachment state of a gone object` unless the row is combat damage
  that tests its source: a creature deals combat damage only while it is on the
  battlefield and in combat (CR 506.4, 510.2) and the row is matched as the
  batch is dealt, before state-based actions (CR 704.3), so the source is read
  live with its attachments and counters (`gx-core::trigger::dmgtrig`).
- **Host characteristics** (`atom::HOST`; CR 301.5, 303.4, 613): `value` is a
  bitmask (`atom::host`: creature 1, land 2, artifact 4, enchantment 8,
  planeswalker 16, attacking 32, you 64, opponent 128) over `Candidate::host`,
  filled inside `gx_view::chars::fill_worn` and `fill_worn_walk` from the live
  unphased battlefield host's current `chars` entry against the filter's
  controller (CR 613.1b, 613.1d, 613.8, 702.26b). `EQ` holds when every bit in
  `value` is present on the host (and `value != 0`); `NE` is the complement.
  The atom shares `needs::COUNTERS` (so `Filter` keeps its 320-byte size and
  `Candidate` stays 64 bytes). `Filter::AttachedToMatching(F)` ("attached to a
  creature you control") compiles to one such atom when `F` is a conjunction of
  card types, "you" or "an opponent" control and attacking; anything else
  refuses `engine:host filter`.
- **The source's host** (`atom::HOST_REF`, `Filter::SharesWith(CreatureTypes,
  AttachedToSourceLki)` and `SameObject(AttachedToSourceLki)`; CR 301.5, 608.2h,
  205.3m): `value` 0 holds for the host itself, 1 for a candidate that shares a
  creature type with it, read against `FilterCx::host` (`gx-core::filter_cx::host`:
  the host now, else the one the source's held last-known row names, with its
  creature types, and the sentinel `ALL_CREATURE_SUBTYPE` for a changeling,
  CR 702.73a). A candidate's cells are cut to creature types for it
  (`gx_view::chars::filter_subtypes`). Compiled only at a routine's filter site;
  no host, no match. It refuses a negated share, as `SHARES_COLOUR` does.
  `value` 2 (`Filter::SharesWith(CreatureTypes, EventSubject)`; CR 205.3m, 603.2,
  608.2h) reads the object the resolving trigger's event is about against
  `FilterCx::event_ref` (`gx-core::filter_cx::event_ref`: the first member of the
  ability's event group, live or as its held last-known row has it); the routine
  keeps the group for it (`Filter::reads_event_object`).
  `value` 4 (`Filter::SharesWith(CreatureTypes, Source)`; CR 205.3m, 608.2h) reads the
  ability's source against `FilterCx::source_ref` (`gx-core::filter_cx::source_ref`:
  live, else as the resolving ability's held last-known row has it). Compiled only at
  a routine's filter site.
  `value` 5 (`Filter::SharesNameWith(EventSubject)`; CR 201.2a, 603.2, 608.2h) holds for a
  candidate with the name `FilterCx::event_ref` has; no name matches nothing.
  Values from 64 (`host_ref::shares`: the property, and `of::EVENT` or `of::REGISTER` plus the
  register) hold for a candidate that shares a colour, a card type, a name or a creature type with
  the event's object or with one the routine holds in a register (CR 105.2, 201.2a, 205.2a, 608.2c,
  608.2h). `FilterCx::event_ref` holds that one object, so a filter compares with one alone.
  `value` 6 (`Filter::SharesWithSet`; CR 109.3) holds for a candidate that has the property of the
  filter's `SET` operand in common with some object of the set that operand counts. The answer
  depends on the candidate, so each site that compiles it asks `gx-core::filter_cx::shared` for each
  object it looks at (`gx_view::chars::shared` walks the count) and keeps it in `Candidate::worn`
  (`worn::SHARES_SET`): a routine's filters and the targets of a spell and of a triggered ability.
  Every other site refuses by name. A filter names one such set.
- **Two targets of one word** (`atom::ALIKE`, kind 66, `Filter::Alike`; CR 205.2a, 205.3m,
  601.2c, 608.2b): `value` is the index of the first target, plus `OF_CREATURE_TYPE` for creature
  types in place of card types; `EQ` the two have one in common, `NE` they have none. An object
  with no creature type shares none, also with one of every type. Only the later of the two
  targets carries it, and it is compiled at a target site alone (`engine:filter targets alike`
  elsewhere, and beside an atom about the event's object, whose `FilterCx::event_ref` it uses).
  How the pair is chosen and judged: [05-cast-resolve.md](05-cast-resolve.md).
- **A target player of some quality** (`atom::SEAT_QUALITY`, kind 67, `Filter::Player`; CR 115.1,
  601.2c, 608.2b): the filter of a target that is a player and nothing else. `value` is one of
  `seat_quality`: is not the other player or the source's owner, has more or fewer (by `cmp`) of
  life or of what the rest of the filter counts, has the most life among the opponents of the asker
  (`MOST_LIFE`), has among what the filter counts so many that share a creature type (`ALIKE`, beside
  `HAS`), is the active player, attacked, lost life, or was dealt damage or attacked by the source
  this turn. The other player is the controller, or with `EVENT` the one
  the triggering event names. A lead of -128 to 127 in the high byte is added to the other player's
  number ("at least two more": `GE`, 2). `ANNOUNCED` asks the quality as the target is chosen and
  not again on resolution; it is set where the text says "as you activate this ability" (the
  release's `AtAnnouncement`) and nowhere else. "Another target player" is `TARGET_REF NE k`, as it is for an object.
  No other site compiles it, and no object is judged by it. Who answers it:
  [05-cast-resolve.md](05-cast-resolve.md).
- **Abilities on the stack, and what an object there targets** (`atom::STACK_FACT`,
  `atom::stack_fact`; CR 113.3, 113.7, 115.9). `Filter::StackAbility` is the status bit
  `ABILITY`, or that and `ACTIVATED` (both set in the candidate of an ability on the stack,
  never on a card or a permanent). The other tests are one mask over `Candidate::worn`, which
  no object on the stack uses, and are filled only by a target's judge
  (`gx-core::target::ability_source`); every other site refuses by name.
  `Filter::AbilityOf(F)`: the clauses of `F` carry `SOURCE` and are tested on the ability's
  source, live or as it last existed (CR 113.7a), beside the ability's own controller, zone
  and status. `Filter::HasTargetMatching(F)`: the clauses of `F` carry `TARGET` and are
  tested on each target as it is now, a target that is gone being passed over (CR 115.9b);
  the object's own clause asks for `AIMS_AT_MATCH`. `Filter::HasTargetPlayer` asks for
  `AIMS_AT_YOU`, `AIMS_AT_OTHER` or either. `Filter::SingleTarget` counts the targets
  chosen, those that left too (`SINGLE`, CR 115.9a); `Filter::OneSameTarget` is "targets
  only" (`ONE_SAME`, CR 115.9c). One filter takes one `HasTargetMatching` operand.
- **Colour among a set** (`Filter::SharesColourAmong`, `atom::COMMON_COLOUR`; CR 105.1,
  105.2, 109.4): "shares a colour with the most common colour among all permanents, or
  one tied for it" (`value` 1) and "shares a colour with a creature you control"
  (`value` 2). The candidate's five colour bits meet `FilterCx::common_colours`, which
  `gx-core::filter_cx::common_colour` fills by one pass over the battlefield (a
  phased-out permanent is skipped; colourless is no colour). `NE` is the negated form.
  Any other set refuses at the front end.
- **Keyword family** (`Filter::HasFamily`, `atom::FAMILY`; CR 702.51a): "that has
  convoke". A family with a signature bit is that bit: decayed is
  `Filter::Keyword(Decayed)` and toxic is `Filter::Keyword(Toxic(0))` (the layered
  bit, so a granted toxic counts and the number is not asked). Hexproof is
  the bit `atom::family::ANY_HEXPROOF`: the layered hexproof or the layered
  "hexproof from" (CR 702.11d). A family with no bit is one fact of the face the
  object has: `value` is a mask (`atom::family`: convoke 1) over `Candidate::family`,
  filled by `gx_view::chars::fill_family` from the entry's copy value
  (`ChEntry::copy`) through `Program::casting` (a record of `TAP_PAY` over creatures
  is convoke), in every zone: a copy of a spell that has convoke has it, a face-down
  object has none (CR 708.2a), and the face is the one the object shows (an
  Adventure, split or modal double-faced card's cast face; CR 709.3a, 715.3a). It is
  a fact of the face, never of how the spell was paid. Granting a family ("the next
  spell you cast this turn has convoke") is not lowered; when it is, it sets this
  fact too. The atom shares `needs::PRINTED`, so a site fills it where it fills the
  printed kinds (`fills::TARGET`, `ROUTINE`, `TRIGGER`); a static's scope, a cost, a
  blocking rule, a state condition and a cost reduction refuse
  `engine:keyword family site`. Every other family keeps its refusal
  `KeywordFamily::<name>`. Flashback (CR 702.34a: a casting record that lets the
  owner cast it from their graveyard), unearth (702.84a), morph (702.37a; megamorph
  counts, disguise does not) and suspend (702.62a) are the next facts of this atom
  (`atom::family` 2, 4, 8, 16): the last three are the face's own signature bit
  (`Program::face`), read in every zone; a keyword granted to an object is not
  read, and no granting of these is lowered.
  A keyword that no signature bit, record or fact shows (partner, doctor's
  companion, awaken, fading, level up, modular, freerunning, rampage, islandwalk) is a number,
  `atom::family::word`: with the bit `atom::family::WORD` the value is that number
  and no mask. What a face names is the side table `gx_prog::side::WORDS`
  (`Program::words`), what an effect gave is `GrantedStatic::words`, and
  `chars::fill_family` joins the two as the object is now: an object that lost its
  abilities keeps only the given ones (CR 613.1f). A filter asks for one number;
  a second one refuses `engine:two keyword words of one filter`. Islandwalk stands in
  no side table: `chars::landwalks_now` reads the landwalks of the object's face and
  those it was given, for the word as for what blocks it (CR 702.14a). A static's
  scope asks for a word only where it changes rules alone (CR 613.8a, 613.11).
  "With no abilities", "with a mana ability" and "with an activated ability" (CR
  113.1a, 602.1, 605.1) are bits of the `PRINTED` atom (`atom::printed::NOW`) that
  read the object as it is now: what its face prints unless it lost that, its
  keywords from any source, the abilities given to it and a basic land type's
  (CR 305.6), joined in `gx-view::chars::abilities`. A static's scope reads them
  for a change of size or a rule; one that changes an earlier layer refuses
  `engine:static scope abilities` (CR 613.8). "Double-faced" (CR 712.1) is a bit of
  the card, read of a card a routine looks at and refused of a permanent.
  "With base power 2", "base toughness 1 or less" and "power greater than its base
  power" (CR 208.4b) are the atoms `BASE_POWER`, `BASE_TOUGHNESS` and
  `POWER_OVER_BASE`: the size after copy effects and layer 7b, before counters and
  layer 7c. A program with one sets `rare::BASE_SIZE`. A trigger about an object that
  is gone refuses `engine:base size of a gone object`: nothing keeps that size.
- **The chosen creature type or colour** (`atom::CHOSEN_TYPE`, `atom::CHOSEN_COLOUR`;
  CR 607.2): the choice an entering permanent's controller made for it
  (614.1c, 614.12) is a linked-ability mark on that object
  (`gx_core::chosen`), so these atoms read the *source's* mark through
  `FilterCx::chosen_type` and `FilterCx::chosen_colour`, never the
  candidate's own. Each builder fills them only for a filter that holds one
  (`Filter::reads_chosen`), from `gx_core::chosen::fill_cx` (a store read) or
  from the links pool it already borrowed (`gx_core::chosen::marks_in`, and
  `gx_view::chars::chosen` in the layer walk). A source with no mark — a
  permanent that chose nothing, or a departed one — matches nothing: `EQ` is
  false and `NE` true, which is also `NE`'s meaning for "another". A
  layer-4 part that adds the source's chosen type is `chars`'
  `Op::AddChosenType` ([06](06-layers.md)); "add one mana of the chosen
  colour" is `ADD_MANA` with the reserved `mana::CHOSEN` type nibble
  ([05](05-cast-resolve.md), [607](../rules/607-linked-abilities.md)).

**Subtypes in faces and filters** (CR 205.3, 613.1d). Three places, one id space:

![Subtype test: face cells or the chars entry cells, chosen by the SUBTYPES flag, feed the filter atom.](img/02-subtype-cells.svg)

- **Ids.** `gx_compile::filter::Subtypes` numbers the card data's own subtype
  words from 1 in the order the program's cards first name them; one table per
  program, so faces and filters agree. The program holds ids only; the store
  never holds a name. No card of the pinned release prints more than six
  subtypes, so a face has six `u16` cells (0 empty; `SUBTYPE_CELLS`); a seventh refuses the card
  (`engine:subtype count`).
- **Derived.** A `chars` entry's eight `subtypes` cells (06-ch-entry,
  `OBJECT_SUBTYPE_CELLS`) hold a set only after a layer-4 part changed it,
  marked by `ch_flag::SUBTYPES`; otherwise the face's cells apply, read through
  the entry's copy value (layer 1 carries them, 707.2; a face-down profile has
  none, 708.2). Eight cells hold a face of four plus four added ones, or of six plus two (#1994: a
  fifth, added in layer 4, stalled four-seat games); more is a capacity stall,
  and an LKI copy carries all eight. A filter candidate carries the same eight.
  `diff` reports `CHARS_SUBTYPES` when the cells or the flag change.
- **Cost.** Layer 0 writes nothing for subtypes, so a refresh in a game with no
  subtype-changing effect costs nothing more; a slot a layer-4 subtype part
  reaches costs one program lookup and at most eight compares per id. A filter
  test fills the candidate's cells only when the filter has a `SUBTYPE` atom
  (`Filter::reads_subtypes`, a compare per atom): one program lookup per
  candidate, and none for any other filter.
- **Not built.** Changeling and "all creature types" (702.73a; the front end
  does not lower them), and 205.3d's removal of subtypes that no longer fit a
  changed card type.

A presentation label (an ability word or reminder, CR 207.2c) is lowered
through and not kept. What the engine cannot run yet refuses the card with an
`engine:` kind named for the missing op or frame stage (`engine:FOR_EACH_OBJ`,
`engine:activated targets`, `engine:cost sacrifice`); the census in
`crates/gx-compile/tests/census.rs` counts them and holds the `cards`,
`lowered` and `compiled` counts as floors in `census.counts`: a count may rise
with no edit to the file, a fall fails, and the top refusing kinds are printed, never pinned.
Beside them it holds no ceiling for unread members (#3536, #6229): the census lowers
every face under the field ledger (`gx-front::fields::tallied`), and a compiled card
whose IR holds a member that no lowering read or consumed with a reason fails the
census, which lists each such card by Oracle id with its member paths. So a change
that lets a compiled card drop a field is red on its own pull request, and nothing
is pinned for it (the `unread` line the `pins` workflow writes is 0). It is a census
failure rather than a front-end refusal: a few cards that lower and do not compile
hold unread members, and the ledger doubles a lowering pass that only the census pays. A one-member object read through
`Value::obj` (an externally tagged enum) counts its member read, and a
presentation `reminder` flag (CR 207.2a) is consumed. A lane that lowers a
rewritten copy in the original's place (a reference marked with its effect
index, a choice and its act merged, a mode's target slots shifted, a colour
named per list, an exile-and-play pair merged, a delayed trigger's reference
held) takes `fields::mark` before the copy lowers and, once it lowers, credits
a member of the original only where that lowering read the copy's
counterpart, by address or as a read of a clone of it (`fields::read_rewritten`).
A face whose layout is a sticker sheet (CR 123.2, decided by the IR's own `layout` member) lowers to a
card with `stickers` and one static ability for each of its stickers with a ticket cost
(`gx-front::lower::sticker`); a sheet with an ability that can't be given whole refuses by the word of that ability,
never in part. The deck picker leaves out a face with no card type (#6466). A member the rewrite changed that
nothing read stays unread, as does one it dropped. When the original is itself a copy (one lane lowering another's
rewrite), each credit is a read of that copy too, by address and by key and
digest, so the outer lane's credit finds it.

**Filters in routines.** An op's
`filter` operand is an immediate: the index in the routine's constant pool
of the filter's first word. `gx_prog::filter::Filter::encode` writes a
count word (clauses, atoms << 8), nine words per clause (mask, want, patch)
and two per atom; the compiler appends them after the `ADD_MANA` words, so
no `Program` table and no new record are needed (D14: constants in the
program). The ops built on it, in `gx-core::exec::each`:

- `FOR_EACH_OBJ dst, filter, exit` loads the first object in **slot order**
  that passes the filter (its zone is a signature literal of the filter),
  and `NEXT` the first after the loop register's slot. Slot order, not
  segment order: a loop reads each slot once (S compares,
  not n squared) and a member that left its zone keeps its place.
  Phased-out objects are never members (702.26b).
- `FOR_EACH_SEAT dst, seats, exit`: `seats` is `gx_prog::filter::seats`
  (0 every seat still in the game, 1 every opponent of `ctx.controller`, 2 the
  opponents who left the game too, to find what a player did, 800.4i, 3 every
  seat still in the game from `ctx.controller`, "starting with you", 701.38a, 4 the
  players the run word of the resolving object names, its first entry in the high byte, 115.4),
  the others visited in turn order from `ctx.active` (101.4). A register in its place keeps who was
  in such a set (`GET` of `SEAT_BIT` with 1 + the set in the high byte): votes, secret choices and
  the picks of each player visit whoever was in the game as the choices began, and another player
  chooses for one who left since (800.4g, `control::choose::player`).
- `COUNT dst, filter` counts the matches (107.3a); `GET dst, obj, prop`
  reads `gx_prog::filter::prop` (power, toughness, mana value, layer-2
  controller, owner; `SEAT_BIT`, a seat's own bit of a mask); a gone object leaves
  `dst` dead (608.2b). `HOST_OWNER` is the owner of the object `obj` is attached to, or was when
  that object left while the ability waited (608.2h, 701.24c).

The compiler wraps an object or player loop in `BATCH_OPEN` and
`BATCH_CLOSE` so its events happen at once (608.2c, D4), except draws and
mills (121.2). A player loop that makes tokens, puts counters or deals
damage in an event for each player, with nothing to choose, is refused (`routine::players::check`, 101.4). "Other" in a set's filter compiles to an `EQ` with
`ctx.self`, a `JUMP_IF_NOT` over its skip and a `JUMP` past the body: a
member the guard cannot decide (a dead target, 608.2b) takes neither jump
and skips the body. Registers past the targets hold loop members and
computed values; `regs` counts them.

**Activated abilities: targets, costs, timing.**
An activated ability's targets compile at `Site::Other` into
`Spell::targets` of its effect (05 "Activated abilities with targets");
"only as a sorcery" sets the effect's `timing` to `Sorcery` (602.5d).
Sacrifice, discard and life cost parts become `gx_prog::spell::Leg`s in
the new `Ability::costs` slice (kinds: sacrifice this, sacrifice chosen,
sacrifice another, discard chosen, pay life); 05 "Activation cost parts"
says how they are paid. Discard at random, `{Q}`, counter removal and a
life amount that is not a constant still refuse.
`CostPart::ManaCostOf(ObjRef)` is "pay this object's mana cost" (CR 118.6,
202.1, 602.1a); the front lowers it for the source only, and any other
object's mana cost refuses `CostPart::ManaCostOf`. Encore whose cost is not
plain mana is `Keyword::EncoreCost(Box<Cost>)` (CR 702.141a), beside
`Keyword::Encore(ManaCost)` for printed encore; a static that grants it lowers
to `Change::GrantAbility`. A granted one compiles (`mech::encore::granted`) to
encore's row with zone `GRAVEYARD | GRANTED` (`gx_compile::cycling`), so the
granting card works no graveyard ability itself, and the cost legs
`MANA_COST_OF_SOURCE` then the self-exile, so the source's mana cost is read
while the card is still in the graveyard (05 "Total cost"). The cost part
elsewhere still refuses by name (`engine:cost part mana cost of`), and a printed
`EncoreCost` as `engine:encore cost`.

**Triggered abilities.** The IR's
`Ability::Triggered` holds a `TriggerEvent` (a zone change with optional
from-zone, to-zone and object filter; leaves the battlefield; a step's
beginning for a player set; attacks, blocks, becomes tapped; cast for a
player set with a spell filter; draws, gains life, loses life for a
player set) and a `Body`. "Enters under your control" lowers to a zone
change onto the battlefield whose filter names the controller. An
intervening "if" or a per-turn limit refuses by shape for now.
`gx-compile::layout::trigger_row` splits "this" (`SameObject(Source)`)
and "another" (its negation) off the top of the object filter into the
row's object relation, compiles the rest at `Site::Other`, maps the
player set to a relation (you, an opponent, any) and compiles the body as
a routine. Its targets compile like an activated ability's (`Site::Other`)
and are chosen as it is put on the stack (08 "Compiled triggered
abilities"). A trigger whose routine adds mana is an ordinary triggered
ability, not a mana ability, because the front lowers no trigger event that
is a mana-ability event (CR 605.1b, 605.5; `tests/trigger_adds_mana.rs`); it
reads its `ADD_MANA` constants from the row's `adds`, whose words the program
puts before `words` as it does for an activated ability. A zone change the
engine does not bucket `engine:zone change trigger`. How the engine reads
the row is 08's "Compiled triggered abilities".

**An attack on a named defender** (`gx-front::lower::atkdef`, M1L-13; CR
508.3a). "Whenever a creature attacks you" and "... or a planeswalker you
control" are the `Attack` event spec: its `attackers` filter, `by` null, and
`defenders` the ability's controller, alone or with that player's
planeswalkers. They lower to `TriggerEvent::AttacksDefender { attackers,
walkers }`; every other shape refuses by shape, and so does a `Batch` around
it, each declaration being already one batch (CR 603.2c). The row carries
`seat::DEFENDER`, plus `seat::WALKERS` for the second wording, tested against
the declaration's target (`gx-core::trigger::attack`). In its body "its
controller" lowers to `PlayerRef::ActivePlayer` (CR 102.1, 508.1a), the
`ctx.active` seat; elsewhere it keeps its refusal.

**A player's attack declaration** (M1Z-14; CR 508.1, 508.3a, 508.3d).
`TriggerEvent::AttacksWith { players, attackers, min }` is "whenever you
attack with two or more creatures" and "whenever another player attacks
with two or more creatures": one declaration by a player of `players` with
at least `min` attacking creatures passing `attackers` triggers it once,
and the attacking player is the event subject. `gx-front::lower::ability::
event` lowers the release's `Batch { count, event: Attack { by, defenders:
Any } }` with `by` set (a null count is "one or more"); any other count,
defender, `per` or `including` refuses by shape. `gx-compile::layout::
atkwith` compiles the plain attack row (`On::Attacks`, the attacking
player's relation, the attackers' filter) with a trigger-time `cond::COUNT`
of the attacking creatures passing the filter, equal to `min`: each declared
attacker is its own batch, matched after its fold, so the count reaches
`min` on one declaration only. An intervening "if", a turn limit, a batch
around it, "this" among the attackers and an event-group read refuse by
name.

**A countered spell** (CORE-5; CR 603.10e, 701.6a).
`TriggerEvent::Countered { players, spells }` (IR 43) is "whenever a spell you
cast is countered": it triggers whatever zone the counter sends the spell to,
and looks back at the spell as it was on the stack (`On::Countered`, indexed
by `gx-view::trig_index`). `gx-front::lower::ability::event` lowers the
`Cast`-by-a-player shape; "this spell is countered", a set `from` and any other
object refuse by name.

**Becomes blocked** (rules chunk r21; CR 509.3c, 702.45a).
`TriggerEvent::BecomesBlocked(objects)` (IR 63) is "whenever this creature
becomes blocked": `gx-compile::layout::blocked` compiles it to the
declaration-of-blockers row (`On::BlockersDeclared`, one `Act` per attacker)
with a trigger-time `cond::EVENT_N` of at least one, so a blocked attacker
triggers once per combat however many creatures block it. An intervening "if"
or a turn limit beside it refuses by name. Bushido N lowers to a `Blocks` and a
`BecomesBlocked` trigger with one pump body (`gx-front::lower::mech::kw3::bushido`).

**Return with a counter** (rules chunk r22; CR 702.93a, 702.79a, 603.10a,
122.6). `Cond::SubjectCounters(kind, cmp, n)` (IR 93) is "if it had N counters
of a kind on it", read from the dying object as it last existed; only a
look-back trigger of the subject's own move takes it, as the row's
`cond::SUBJECT_COUNTERS`, and it is not tested again on resolution.
`Effect::PutWithCounter { set, counter }` puts a card onto the battlefield under
its owner's control with one +1/+1 or -1/-1 counter, staged in the move's own
batch (`gx-compile::routine::put_counter`). Undying and persist lower to the two
(`gx-front::lower::mech::kw3::kw4::returns`).

**The M1+ seam** (IR 44; per #2249). One append-only IR bump gives the M1+ lanes
their shapes: new `Expr::TurnHistory`, `Cond::ActivePlayerIs`, effects such as
`AddCombat`, `PutAttacking`, `Fight` and `CreateEmblem`, further
counter kinds, and eight opcodes in the overflow group (0xA6 to 0xAD). Every
appended variant is refused by its lane's name (`engine:m1p <lane> not built`)
until that lane lands, so no card behaves differently. Each lane has its own
stub files in the front, compile and mutant trees.

**An Nth occurrence in a turn** (`gx-front::lower::ability::event`,
M1L-14; CR 603.2, 119.9, 121.2). "Whenever you draw your second card each
turn" and "whenever you gain life for the first time each turn" are
`EventSpec::NthEachTurn` (its `test` an equal-to count) and
`EventSpec::FirstEachTurn` (count 1) around a player event; they lower to
`TriggerEvent::NthEachTurn(inner, n)`, and any other inner event, or a player
set that is not the ability's controller, refuses by shape
(`shape:nth each turn`). `gx-compile::layout::nth_cond` compiles the inner
event's row and adds a trigger-time `cond::TALLY_NTH` whose filter slot
carries the tally id (`gx_prog::spell::tally`, the seat's `history` row that
`GET_TALLY` reads) and whose value is `n`; `gx-core::trigger::cond::holds`
reads that tally after the event's fold, so a draw counts one per card
(CR 121.2) and the card that makes the count fires it, while the life tally
counts points, so count `1` holds when the tally is the gain's own amount and
a higher count refuses `engine:nth life gain`. A test of any of several counts ("your first or second card")
is one ability for each (`gx-front::lower::anyof`). "The first spell of a turn", whoever casts it, is `NthOfTurn`.

**Static abilities.** The IR's
`Ability::Static` holds a `StaticAbility`: a scope (`This`, `Attached`
for "enchanted" or "equipped", CR 301.5f, 303.4m, or `Objects(ObjSet)`,
CR 611.3a) and a list of `gx-ir::change::Change`, the change type shared
with the effects a spell makes. Only `Ordinary` statics over objects
lower, with pumps by constants (7c), grants of the keywords `gx-ir` has
(6) and a control change on the attached object (layer 2, CR 613.1b, the
"you control enchanted creature" of an Aura); every other static kind, subject, change or amount refuses by its
kind name. `gx-compile::statics` makes one part row per change and maps
the scope onto the five tests the layer walk's `ce::part::Filter` has
(source only, attached, card types any of, controller relation, other);
any other filter atom refuses as `engine:static filter <atom>` (subtype,
colour, compare, tapped and the rest), one kind per atom, so the census
ranks the next filter step. An X amount refuses as `engine:static amount`,
a control change on anything but the attached object as `engine:static
control scope`, and a ninth static on a face as `engine:static count`. `gx-compile` has no `gx-view`
edge, so a program maps the part rows onto `ce::part::Part`
(`gx-bench::real::statics`: routine ids `0x0800 + card * 8 + i`).

**Token making.** The IR's
`Effect::CreateTokens` holds a count (`Value`: fixed, X, or a count), the
player who creates the tokens (`PlayerRef`: they own and control them,
CR 111.2) and a `gx-ir::tokens::TokenFace`: the types, supertypes,
subtypes, colours, power and toughness and abilities the effect defines
(CR 111.3). Only a `Defined` recipe named by its subtypes lowers; its
abilities lower through the card path, so a token takes exactly the
abilities a card face could. `gx-compile::tokens` compiles each face as a
card row (`layout::compile`; the recipe's colours, mana value 0, named its
subtypes plus "Token", CR 111.4), listed per routine in effect order; a
token-making effect compiles to `CREATE_TOKEN rD, #J, who` in one batch,
unrolled to four tokens and a `ctx.x` count-down loop past that or for X
(CR 701.7a), `#J` the routine's J-th token effect. The program gives each
distinct face (deduplicated by its recipe) one card id past the cards,
writes it over `#J` and names tokens of the same name alike
(`gx-bench::real::tokens`). Refusals, counted by the census: `engine:token
count` (a counted number), `controller` (a set of players), `tapped`,
`entry` (attacking, attached, counters, another controller), `several`
(two recipes in one instruction), `pt` (not constants), `abilities of`,
`chosen` and `ability` (a token ability the card path refuses; a token or an
emblem whose ability makes tokens lists their faces on its own row, and the
link numbers them after the cards' own); other recipes (`Copy` and the
like) and explicit names by their kind names. A program with no
token-making card has no token row and pays nothing.

**Routine compile** (`gx-compile::routine`): each IR instruction lowers to a
fixed op pattern. Cost is linear in IR nodes; no op runs at compile time.

<details>
<summary>Full numbers: algorithms, 11 rows</summary>

| IR construct | Op pattern | CR |
|---|---|---|
| receipt (the typed result of an earlier instruction) | a register, its type fixed at compile time | 608.2c |
| set-valued receipt ("exiled this way", "the chosen cards") | a set register written by a set-producing op ([Set registers](#set-registers)) | 608.2c, 400.7j |
| "for each" over a receipt | `FOR_EACH_IN` over a set register, then `NEXT` | 608.2c |
| `If` | the condition's ops into a register (below), then `JUMP_IF` over the `otherwise` arm | 608.2c |
| `Optional` ("you may") | `CHOOSE_MAY` into a register, then `JUMP_IF_NOT` | 608.2d |
| `Effect::Sacrifice` | `CHOOSE_OBJ` (seat `#255` for all players or one seat) then `MOVE_SET s0, #3, #2` when `one`; `FOR_EACH_OBJ` of `MOVE o, #3, #2` in one batch when not | 701.21a, 101.4 |
| `Effect::ForEachObject` ("for each of them, ...") | the members collected by `SET_ADD`, or the set the earlier move left; `FOR_EACH_IN` over it with the body, `ObjRef::Bound` the loop's register, in one `BATCH_OPEN` when the body makes tokens or deals damage | 608.2c, 608.2f, 608.2h |
| `Effect::ChooseRest` | `CHOOSE_OBJ` (seat `#255`: each player among what they control; one seat; or `CHOOSE_OBJS` up to `n` of any player's), `SET_OP s1, s1, #0`, the rest added by `SET_ADD`, `SET_OP s1, s0, #3` so the picks leave it, then `MOVE_SET` or one batch of the act | 608.2d, 609.3, 101.4 |
| `Effect::ChooseKinds` | one pick list per kind: `FOR_EACH_SEAT` with a `CHOOSE_OBJ` of that seat for each kind inside, so a seat makes all its choices before the next, or the controller's `CHOOSE_OBJS` once per seat offset; each added to the picks by `SET_OP #2`; then as `ChooseRest`: the rest collected, the picks leave it, one `MOVE_SET` to the graveyard as a sacrifice | 608.2d, 101.4, 701.21a |
| `Effect::ChooseEach` | one pick for each opponent (or each player): the loop's player picks, `FOR_EACH_SEAT` with a `CHOOSE_OBJ` of that seat whose filter reads the loop's player from the seat register (the greatest `P` among theirs included), in turn order from the active seat with a seat that left skipped; or the controller picks, one exact `CHOOSE_OBJS` for each opponent offset with `Controller(OpponentSeat(i))`; each added to the picks by `SET_OP #2`; then `MOVE_SET` or one batch of the act over the picks | 608.2d, 101.4, 800.4a |
| `Effect::Again` | the body done again from its first effect: `JUMP` to where each pass begins, which empties the registers the body uses; with a number, a register counts the passes left (`LOAD` first of all, `SUB`, `LE`, `JUMP_IF_NOT`). Only at the end of a pass, in no loop | 608.2, 608.2h |
| a target | a slot in the ability's target table, chosen by the `Cast` or `Activate` frame; read at resolution with `TARGET i`, which re-tests its filter | 601.2c, 608.2b |
| a target you control | the same, with `Target::YOURS` (bit 7 of the spec's `zones`, which no zone code uses) set: the object's layer-2 controller must be the source's controller; kept in `zones` so the spec's fields and every literal of it stay as they are (w5-attach2) | 702.6a, 115.1 |
| a set of objects or players ("each opponent") | `FOR_EACH_OBJ` or `FOR_EACH_SEAT` over a zone segment or index bucket, then `NEXT`; no list is built | 608.2c |
| a number (X, "for each") | constant, register, `ctx.x`, or `COUNT` reading a maintained count | 107.3 |
| an object reference | a register or context slot holding the ObjRef | 400.7 |

</details>

**Flow shapes** (w7-flow; `gx-front::lower::flow`, `gx-compile::routine::flow`).
A condition, a "you may" and an intervening "if" lower to `gx-ir::flow::Cond`
and three effects, and compile inline: no condition routine, no `CALL`.

![If, May and Intervening tests all land in register rD, which selects the then or otherwise branch.](img/02-if-may-test.svg)

<details>
<summary>Full numbers: flow shapes, 8 rows</summary>

| IR | Ops | CR |
|---|---|---|
| `Compare(a, cmp, b)` | `a`, `b` through `amount` (fixed, X, `COUNT`), then `LT`/`LE`/`EQ`/`NE rD, a, b`; `Gt`, `Ge` swap the operands | 107.1 |
| `Is(o, f)` | `TEST rD, #f, o`: a dead register, a player or a gone object gives 0 | 608.2b |
| `Not(c)`, `All(v)`, `Any(v)` | `EQ rC, rC, #0`; `MIN` over the parts; `MAX` | |
| `If { cond, then, otherwise }` | cond, `JUMP_IF rD, #then`, otherwise, `JUMP #end`, then: then, end; a dead condition (608.2b) is not jumped on, so it runs the `otherwise` arm or, with none, nothing | 608.2c |
| `May(steps)` | `CHOOSE_MAY rD, ctx.controller`, `JUMP_IF_NOT rD, #end`, steps, end | 608.2d |
| `Intervening(c)`, first effect only | cond, `JUMP_IF rD, #next`, `RET`, next: (false on resolution, nothing) | 603.4, 608.2a |
| `Intervening(OnEvent(c))`, a trigger event's own condition | no op: the trigger row's `Cond` alone, never retested | 603.2 |
| the trigger row's `Cond` | a count of objects passing a filter against a constant (either side), or a filter on the source; `Not`, `All`, `Any` folded into one; else `engine:intervening if <kind>` | 603.4 |

</details>

A `then` branch that is a set loop keeps its own `BATCH_OPEN` and
`BATCH_CLOSE`. Conditions lower from `Compare` (a number and a `Compare`
test; its "you control N or more X" shape, a count of the permanents on one
player's battlefield at least a constant N, was `Controls` until schema
238 and keeps that lowering), `ObjectMatches` (the source or a target), `Not`,
`AllOf` and `AnyOf`; every other condition refuses by its `Condition::`
kind, an `Optional` whose decider is not the controller by `shape:optional
decider`, and an intervening "if" testing the source on a trigger whose event
moves its subject off the battlefield by `shape:source test on a look-back
trigger` (the row asks the source as it is, and it may have left in the same
event, 603.10a). The same test in the body reads the source as it is, or as it
last existed (608.2h). Cost: a routine pays only the ops it has; a
trigger row with no condition holds `Cond::NONE`.

**Gift** (`gx-front::lower::gift`; CR 702.174, M1L-23b). `Ability::Gift`
lowers to `Keyword::Gift` (which sets `Row.gift`, served as `Spell.gift`), the
gift instructions, and either an enters trigger whose leading effect is
`Intervening(Cond::GiftPromised)` (a permanent, 702.174b) or a spell whose
effects are `If(GiftPromised, gift, none)` then `If(GiftPromised, promised,
unpromised)` (a one-shot, 702.174j). A promised-only target is
`TargetKind::GiftOnly(TargetBase)` after every plain target (702.174m): it
compiles as its base with `Target.gift_only` (`compile:gift target order` when
a plain target follows it, `compile:gift target outside promise` when it is
read outside a gift-promised `If`). `Cond::GiftPromised` compiles as `GET
ctx.self, #prop::GIFT_PROMISED` in a routine and as a trigger's leading
`cond::GIFT_PROMISED` (a leaves trigger may keep it, 702.174k, ARCH1-a2);
`PlayerRef::GiftedPlayer` is the seat `GET ctx.self, #prop::GIFTED`.

**Kicked-only targets** (`gx-front::lower::kicker_branch`, `gx-compile::layout::kicked`; CR 702.33g, 601.2c). A kicker `CostBranch` lowers to `Casting::Kicker` and a spell whose effects are `If(Kicked, paid, unpaid)`; the unpaid targets come first and each extra paid target is `TargetKind::KickedOnly(TargetBase)` (`shape:kicker branch targets` when the unpaid targets are not a prefix of the paid ones). It compiles as its base with `Target.kicked_only`, read only inside a `Cond::Kicked` then-branch (`compile:kicked target outside kick`; `engine:kicked target with` under `KickedWith`), never before an always target, in modes, divided, beside a gift-only target or outside a spell. A plain target read only when kicked still refuses `engine:kicked target`.

**Overload and Cleave branches** (`gx-front::lower::kicker_branch`, `gx-compile::layout::alt_targets`; CR 702.96a, 702.148a, 118.9, 601.2c). An `Overload` or `Cleave` `CostBranch` on an instant or sorcery lowers to `Casting::Overload` or `Casting::Cleave` (fixed-pip mana-only alternative cost) and one spell `If(AltCostPaid(Overload or Cleave), paid, unpaid)`. Any common prefix of `unpaid` and `paid` targets stays plain; remaining `unpaid` targets become `TargetKind::UnpaidAltOnly(TargetBase)` and remaining `paid` targets follow as `TargetKind::PaidAltOnly(TargetBase)`, with paid-branch target slots shifted past the unpaid-only ones.

**Entwine branches** (`gx-front::lower::kicker_branch`, `gx-compile::casting`, `gx-core::control::cast::kick`; CR 702.42a, 702.42b, 118.8, 601.2b). An `Entwine` `CostBranch` on a modal instant or sorcery whose `paid` branch selects all modes with identical options and rules lowers to `Casting::Entwine(Cost)` (mana, sacrifice, or both) and the `unpaid` modal spell. Paying entwine sets all mode bits on the stack object, skips mode selection without marking the spell kicked (CR 702.33d), and is offered only when the entwine cost is payable and every mode has legal targets.

**Madness branches** (`gx-front::lower::kicker_branch`, `gx-compile::cycling::madness`, `gx-core::control::cast::origin::madness`; CR 702.35a, 702.35b, 107.3a, 118.9, 118.9c, 202.3e). A `Madness` `CostBranch` on an instant or sorcery whose `paid` and `unpaid` branches share identical target specs lowers to `Keyword::Madness(ManaCost)` (allowing `{X}`, compiled to `Row::madness_x` / `Program::madness_x`) and one spell `If(AltCostPaid(Madness), paid, unpaid)`. A madness cast (`origin::MADNESS`) announces and pays `madness_x` `{X}` symbols without changing the stack spell's mana value when its printed mana cost has no `{X}` (CR 118.9c, 202.3e), and designates `facts::ALT` at `COMMIT` so `Cond::AltCostPaid(AltCost::Madness)` selects the `paid` branch.

**Echo** (`gx-core::act::echo`; CR 702.30a, 603.4). A face whose entry
carries `enter::flags::ECHO` is "echo due" for the seat that gains it: a
facts-word entry (D-ARCH1: `ECHO_SEAT` holds `seat + 1`, `ECHO_ASKED` is a
flag) is written, `ECHO_ASKED` clear, as the permanent enters (after its
counters) and again, with the new seat, in the batch of each `ControlChange`
(`control::follow`; it clears `ECHO_ASKED` when set). A trigger
row's `cond::ECHO` holds while the source is a phased-in battlefield permanent
of the trigger's controller whose `ECHO_SEAT` names that seat and has
`ECHO_ASKED` clear. As a seat's upkeep step begins, after the trigger rows
have read the step's event, `echo::upkeep` designates `ECHO_ASKED` on each of
that seat's permanents with the mark, so the question is asked once per gain
whether or not the echo triggered (a permanent with no abilities then triggers
nothing later either, CR 702.30a) and whatever becomes of the trigger. Nothing clears the facts: they go with their object (400.7; neither is carried). No
event kind, opcode or reserve byte; the resolution-time test of 603.4 is the
existing `GET CONTROLLER` against `ctx.controller`.

Echo's lowering (`gx-front::lower::mech::kw2::echo`, CEN-5b): `Mechanic::Echo`
with a mana cost is an upkeep trigger whose effects are
`Intervening(Cond::EchoDue)`, `Pay(cost)` and `If(Not(Paid(0)), [sacrifice
this], [])`; any other echo cost refuses `engine:mechanic Echo`.
`Cond::EchoDue` (IR 109) is only a trigger's leading intervening "if"
(`gx-compile::routine::flow::row::echo`): the row is `cond::ECHO`, the routine
re-test is `GET rD, ctx.self, #CONTROLLER` and `EQ rD, rD, you`, and a negated
or nested one refuses `engine:intervening if`. A face with such a trigger sets
`enter::flags::ECHO` (`gx-compile::enter::is_echo`).

**Keyword expansion** (`gx-compile::keyword`): the contract every CR 702 doc
uses. A keyword's row names everything it becomes; nothing else in the engine
knows the keyword exists.

<details>
<summary>Full numbers: algorithms, 8 rows</summary>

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

</details>

**Keyword mechanics from card text** (w7-mech; `gx-front::lower::mech`,
`gx-compile::mech`). The front end lowers a mechanic one of three ways; the
census prints `census: mechanic <name> <refused> <only gap>`
(`gx-compile/tests/census_mech.rs`).

![Triage of a mechanic node: a parameterised keyword, expanded in the front end, or refused.](img/02-mechanic-triage.svg)

- **(a)** `Keyword` carries the parameter; `gx-compile::mech` sets the bit and
  the face bytes of `Row::mech` (`attach`, `enchant`, `protection`,
  `landwalk`, served as `Face` fields): protection from colours (702.16a) as a
  mask, and protection from a quality that is not a colour (702.16a: a subtype,
  a card type, a mana value, a colour count (multicoloured, monocoloured), an
  object kind (permanent, spell, card), the chosen creature type or colour, or a
  union of them) as the quality's object filter, compiled at `Site::Other` (it
  holds in any zone) onto `Row::protection_filters` with bit 6 of the byte set
  (`gx_view::chars::PROTECTION_FILTERED`, read on a cold path); a quality that
  matches every object sets bit 5 instead (702.16j); one whose filter reads the
  protected permanent's entry choice sets bit 7 as well
  (`gx_view::chars::PROTECTION_CHOSEN`), and each of the four protection checks
  fills `FilterCx`'s chosen marks from the protected permanent before it tests
  (607.2); a quality the front end cannot read (players, a chosen card type, a
  colour shared with another object), a compiled quality that reads the
  ability's source, attachment or event group (the protection checks fill only
  the protected permanent's controller and choice), or more than four
  qualities on one face refuses `engine:protection quality`; landwalk for a basic land
  type or a fixed non-basic landwalk variant (nonbasic, legendary, snow, Desert,
  snow forest, snow swamp, artifact; 702.14a, 702.14b; dynamic chosen/shared
  landwalk refuses `engine:landwalk variant`), both printed and granted in layer 6
  (613.1f), enchant (702.5a: the
  hosts' card types become the face's enchant restriction and the Aura spell's
  target; enchant player, graveyard cards, a subtype or a controller relation
  refuse `engine:enchant filter`, since the attachment check reads card types
  only), equip and fortify (702.6a, 702.67a: an activated ability of the mana
  cost, sorcery timing, one target creature or land its controller controls,
  `ATTACH_TO ctx.self, r0`; another cost or target refuses `engine:equip
  variant`), devoid (702.114a: the face's colours are none, a
  characteristic-defining ability that applies everywhere, 604.3), ward with
  a mana cost (702.21a: `Keyword::Ward` from `gx-front::lower::ability::ward`;
  the cost is `Row::mech.ward`, served by `Program::ward_cost`, and a cost the
  compact ward code cannot hold is in `Program::ward_costs`; a cost of other
  parts is `Keyword::WardCost`, its legs `Row::ward_legs`, served by
  `Program::ward_parts`: a discard or a sacrifice the payer picks, or life beside
  mana; any other part refuses by name, a second ward on a face
  `engine:ward twice`), exalted (702.83a: `Ability::Mechanic` `"Exalted"` with
  null cost, amount and filter lowers to `Keyword::Exalted` and sets bit
  `EXALTED`), and flanking (702.25a: `Keyword::Flanking` lowers to
  `Keyword::Flanking` and sets bit `FLANKING`; a second printed instance of
  either on one face refuses `engine:keyword instances` because one bit cannot
  count two triggers, 702.83b, 702.25b).
- **(b)** outlast (702.107a): `{cost}, {T}`, sorcery speed, a +1/+1 counter on
  the source.
- **(c)** every other `Ability::Mechanic` name refuses the card as
  `engine:mechanic <name>`, counted for every card that names it (a name met
  only in a filter counts too: that filter refuses the card anyway).

The program serves these face bytes (w7-attached): the real-card program
(`gx-bench::real::mech`) copies each row's `attach`, `enchant`, `protection`
and `landwalk` into the face it builds once per card, so `Program::face` stays
one copy; answers `protection_filters` from each row's compiled filters
(`gx-bench::real::protection`), which the engine reads only for a face with
bit 6 of `protection` set; and answers `has_landwalk` (some row has landwalk) and
`basic_land_subtypes` (the five basic land types' ids from the one subtype
table its faces and filters share) from two fields set when it is built. An
Aura spell then enters attached (CR 303.4a, 608.3c), equip attaches (702.6a),
and the attachment and block checks read real kinds and colours (704.5m,
704.5n, 702.16c, 702.14c). A control-changing static on "enchanted" lowers to
`Change::Control` (layer 2, 613.1b). A program that leaves the bytes at 0 plays
every Aura unattached: its spell resolves to the battlefield, attached to
nothing, and its bonus applies to nothing.

<details>
<summary>Full numbers: the mechanic census at w7-mech, top 12 by cards refused before</summary>

| Mechanic | Way | Refused before | Only gap before | Refused after |
|---|---|---:|---:|---:|
| enchant | (a) | 1,228 | 1 | 49 |
| equip | (a) | 606 | 0 | 0 |
| protection | (a) | 295 | 80 | 33 |
| ward | (c) | 220 | 17 | 220 |
| landwalk | (a) | 180 | 72 | 4 |
| morph | (c) | 153 | 40 | 153 |
| devoid | (a) | 132 | 0 | 0 |
| kicker | (c) | 126 | 0 | 126 |
| convoke | (c) | 109 | 28 | 109 |
| prowess | (c) | 97 | 29 | 97 |
| affinity | (c) | 80 | 30 | 80 |
| outlast | (b) | 12 | 2 | 0 |

</details>

A granted keyword (CR 613 layer 6) adds `(template id, parameter index)` to the
object's ability list in `chars`; the parameters (costs, filters, numbers) were
compiled with the card that grants it.

**Keyword bits.** The 48 `keywords`
bits of the signature go to every keyword a rules check reads at speed (33,
whatever their count), then to the 15 most used of the rest. The census is the
front end's IR over the census pool (every card with a legal, restricted or
banned status in any of the seven tracked paper formats, per D23; the table
below was measured on 2026-11-29 over the then-31,597 Commander-legal cards):
`cards` counts the
cards whose IR names the keyword, `asks` the cards with a filter or check that
asks "has keyword K" (`HasKeyword`, `HasKeywordFamily`). `02-signature.toml`
holds the rows; `tools/gen/layouts.py` makes them `signature_keywords::<NAME>`
masks, which `gx_view::chars::kw` re-exports.

![Cards using each of the first twelve keyword bits, and cards asking about each.](img/02-keyword-census.svg)

Blue dots are cards using the keyword; amber dots are cards asking about it. Flying
leads both (4,290 cards, 369 asking); defender is asked about most after it.

<details>
<summary>Every keyword bit in the signature: 48 rows</summary>

| Bit (signature bit) | Keyword | CR | Cards | Asks | Why |
|---|---|---|---|---|---|
| 0 (80) | flying | 702.9 | 4,290 | 369 | engine |
| 1 (81) | reach | 702.17 | 538 | 12 | engine |
| 2 (82) | first strike | 702.7 | 719 | 10 | engine |
| 3 (83) | double strike | 702.4 | 291 | 7 | engine |
| 4 (84) | deathtouch | 702.2 | 536 | 14 | engine |
| 5 (85) | lifelink | 702.15 | 656 | 6 | engine |
| 6 (86) | trample | 702.19 | 1,570 | 12 | engine |
| 7 (87) | vigilance | 702.20 | 1,097 | 10 | engine |
| 8 (88) | haste | 702.10 | 1,356 | 14 | engine |
| 9 (89) | menace | 702.111 | 612 | 9 | engine |
| 10 (90) | defender | 702.3 | 353 | 34 | engine |
| 11 (91) | indestructible | 702.12 | 477 | 5 | engine |
| 12 (92) | hexproof | 702.11 | 282 | 6 | engine |
| 13 (93) | shroud | 702.18 | 96 | 0 | engine |
| 14 (94) | flash | 702.8 | 623 | 9 | engine |
| 15 (95) | infect | 702.90 | 51 | 3 | engine |
| 16 (96) | wither | 702.80 | 37 | 0 | engine |
| 17 (97) | ward | 702.21 | 246 | 1 | engine |
| 18 (98) | protection | 702.16 | 300 | 1 | engine |
| 19 (99) | landwalk | 702.14 | 182 | 10 | engine |
| 20 (100) | fear | 702.36 | 70 | 0 | engine |
| 21 (101) | intimidate | 702.13 | 39 | 0 | engine |
| 22 (102) | shadow | 702.28 | 35 | 6 | engine |
| 23 (103) | horsemanship | 702.31 | 23 | 5 | engine |
| 24 (104) | skulk | 702.118 | 19 | 1 | engine |
| 25 (105) | flanking | 702.25 | 29 | 3 | engine |
| 26 (106) | banding | 702.22 | 31 | 0 | engine |
| 27 (107) | hexproof from | 702.11d | 19 | 0 | engine |
| 28 (108) | toxic | 702.164 | 54 | 9 | engine |
| 29 (109) | split second | 702.61 | 24 | 0 | engine |
| 30 (110) | phasing | 702.26 | 15 | 1 | engine |
| 31 (111) | decayed | 702.147 | 19 | 2 | engine |
| 32 (112) | changeling | 702.73 | 72 | 0 | engine |
| 33 (113) | devoid | 702.114 | 133 | 1 | census |
| 34 (114) | prowess | 702.108 | 108 | 0 | census |
| 35 (115) | exalted | 702.83 | 39 | 0 | census |
| 36 (116) | morph | 702.37 | 153 | 4 | census |
| 37 (117) | disguise | 702.168 | 43 | 1 | census |
| 38 (118) | kicker | 702.33 | 126 | 2 | census |
| 39 (119) | convoke | 702.51 | 112 | 3 | census |
| 40 (120) | affinity | 702.41 | 81 | 0 | census |
| 41 (121) | suspend | 702.62 | 70 | 7 | census |
| 42 (122) | cumulative upkeep | 702.24 | 64 | 1 | census |
| 43 (123) | unearth | 702.84 | 60 | 1 | census |
| 44 (124) | madness | 702.35 | 58 | 1 | census |
| 45 (125) | foretell | 702.143 | 52 | 3 | census |
| 46 (126) | cascade | 702.85 | 47 | 2 | census |
| 47 (127) | flashback | 702.34 | 6 | 8 | census |

</details>

- **Set and cleared by `chars`** (06): layer 0 copies the face's printed bits;
  layer 6 `AddKeywords`, `RemoveKeywords` and `RemoveAll` (with `LOST_ALL`)
  change them; a keyword counter `KEYWORD_FROM + k` (CR 122.1b; ids `0x80` to
  `0xAF`, the ids above are plain kinds of 122.1) grants bit `k`
  at its own timestamp within layer 6.
- **A keyword without a bit** is read from the object's ability list: a check
  scans the face's abilities and the granted `(template id, parameter index)`
  entries for the keyword's template id, a residual atom in a filter. A
  parameterised keyword with a bit (landwalk, protection, ward, toxic,
  hexproof from) uses the bit as a fast "has any" test and reads its
  parameter the same way.
- **Cost**: a keyword read is one 16-byte `chars` load plus a mask test (two
  instructions after the load); a combat declaration's candidate scan reads
  one entry per slot it already loads for types and controller.

**Card layout** (`gx-compile::layout`): one card definition per Oracle card; the face
table holds every face the CR treats as a set of characteristics.

**Card paragraphs** (`gx_ir::card::Card::paragraphs`, appended by owner decision 12-15, #4923):
a list parallel to the lowered abilities that gives each the printed paragraph it came from
(`0`: none recorded; an empty or short list records none for the rest). `gx-front`
(`lower::paragraphs`) numbers a static ability and the triggered abilities after it as one
paragraph (CR 603.11, 607.2h). `gx-compile::routine::linked` gives each such paragraph its own
link id (its number) once two paragraphs of a face each read a link; a face with one reading
paragraph, and every ability with no paragraph, keeps the face's one link. The field is not part of
the compiled face: no row or layout byte changes.

<details>
<summary>Full numbers: algorithms, 8 rows</summary>

| Layout | Faces | Notes |
|---|---|---|
| normal, token definition | 1 | |
| split, fused split | 2 halves; the combined characteristics are derived in `chars` (CR 709.4) | mana value off the stack is the sum (CR 202.3d) |
| flip | 2 (unflipped, flipped) | CR 710 |
| transforming DFC, modal DFC | 2 | back face mana value from the front (CR 202.3b) |
| meld piece, melded | 1 each; the melded card is its own card definition that names its two pieces | CR 713, 202.3c |
| adventurer (CR 716), omen, preparer | 2 (the card, the spell part) | layouts as oracle-grammar names them |
| room | 2 doors | a split layout (CR 709) |
| dungeon, plane, phenomenon, scheme, vanguard, conspiracy | 1 | command-zone cards, CR 309 to 315 |

</details>

**Mana-ability bit** (`gx-compile::routine`), once per activated ability:

![Decision chain that sets or clears the ability's bit: target slot, ADD_MANA, loyalty cost, library move.](img/02-target-bit.svg)

The library test is a scan of the cost parts and the routine's ops, including
the branches of its own self-replacement steps, for a move whose source or
destination zone is a library (draw, mill, search, put on top or bottom,
exile from the top, a library card as a cost). Reveal, look and shuffle ops
move no card. The scan never reads `repl_index`: another object's replacement
that would turn a move into a library move does not change the bit (605.1a).
A cleared bit makes the ability an ordinary activated ability (602), which uses
the stack and is activated only with priority.

### Evaluation model

A routine is executed, never interpreted as a tree (D14): `gx-core::exec` walks
its ops by program counter; registers live in the `Resolve` frame; constants
live in the program; working memory comes from the caller's `Scratch` (D2). The
table compares this with a generic zero-allocation AST evaluator.

<details>
<summary>Full numbers: evaluation model, 8 rows</summary>

| Technique | Generic zero-alloc evaluator | gaussian | Why |
|---|---|---|---|
| node storage | flat node pool or reverse-Polish array | takes it: a routine is a flat run of 8-byte ops with jumps | one load per step; no pointers, so the program is a byte slice |
| identifiers | interned ids | takes it: card, name, face, subtype and routine ids u16; an object's names are one u32 that holds up to two name ids (a split card's halves, CR 709.4a), compared by `gx-prog::table::name::shares` (CR 201.2a) | compares are integer compares; the program never holds text |
| values | tagged value union | rejects the run-time tag: registers are 4 bytes, each typed at compile time | the compiler knows every receipt's type; no tag check per op |
| working memory | caller-provided scratch | takes it: the per-thread `Scratch` (D2) and the frame's registers | `gx-core` has no `alloc`; a suspended routine keeps its state in the frame |
| collections | iterators instead of slices | takes it: `FOR_EACH_*` loops over zone segments and index buckets; counts are maintained, never built | no list to allocate; "for each" is a loop |
| side effects | a deferred command buffer applied at the end | rejects it: each op calls `act`, which applies its events before the next op | CR 608.2c: later instructions see the results of earlier ones |
| simultaneity | implicit in the buffer flush | explicit: events that happen at once share an event batch id (D5) | triggers and replacements see one batch ("dies at the same time") without deferring mutation |
| sets built in one resolution | a list per result | **set registers**: a bitset over slots in the `Resolve` frame's set tail ([Set registers](#set-registers)) | fixed bytes, one-load membership, and the same kill-on-move rule as 06's locked sets |

</details>

### Set registers

A **set-valued receipt** ("the cards exiled this way", "the chosen creatures",
"the tokens created this way") lives in a **set register**: one bit per slot,
S/8 bytes (80 at four seats, 160 at eight). A routine declares k set registers,
0 to 6, at compile time; the `Resolve` frame then carries a **set tail** of
16 + 80k bytes after its 8 registers ([04](04-control-stack.md#data)), and a
routine with none keeps the 56-byte frame. A mana ability holds no set register
(`Activate` resolves in place with no set tail, CR 605.3a, 605.3b; D6); it
refuses `engine:set in a mana ability`. Every fold that bumps a slot's
incarnation clears that slot's bit in every set register (CR 400.7), except the
**collect register** of the op now running, where it sets the bit (400.7j).

A count or total of the cards an earlier instruction discarded, milled or exiled looks back at that
instruction and does nothing to the cards (CR 608.2i). When an instruction between can move cards (a
draw can: a replacement may return a card to the hand), its ops run right after the move and the read
takes their register (`gx-compile::routine::look_back`); with none between, they run at the read. An
instruction that acts on the cards loops over the register as it runs, and misses a card that moved on.
A count that describes a permanent (a type or subtype and no "card", CR 109.2) tests the one permanent
target just before the move and counts it only if it arrived; a set of several is `MovedBefore`.

![A set-producing op clears the destination, the fold bumps a slot and sets or clears its bit; an UndoRec is kept under a mark.](img/02-set-bit-fold.svg)

**Measured demand.** Over the 57,463 abilities of the 31,597-card Commander
pool (face release `faces-oracle-20261126100203-s229-g0.8.0-r1`), 3,959
abilities on 3,861 cards name a set-valued receipt. A receipt is live from the
instruction that makes it to its last use; the chart counts each ability's
largest number of receipts live at once. Six registers cover every ability.

![Share of abilities by the most set receipts live at once; nearly all hold one.](img/02-receipts-live.svg)

| Measure (same pool) | Value |
|---|---|
| abilities with no set receipt | 53,504 |
| distinct set receipts in one ability, largest | 9 (never more than 5 live) |
| receipts used once / used twice or more | 3,866 / 1,691 |
| `ChooseObjects` bounds: one object / a constant 2 to 12 / an expression / any number | 1,324 / 178 / 168 / 128 abilities |
| set compositions: `Take`, `Matching`, `InZone`, `Union`, `Difference` | 1,406 / 1,147 / 2,019 / 704 / 574 uses |

**Designs compared.**

<details>
<summary>Full numbers: set registers, 12 rows</summary>

| Criterion | (a) bitset set registers in the `Resolve` frame (chosen) | (b) ObjRef lists in a store pool, register handles | (c) views over the event log or batch ids |
|---|---|---|---|
| where it lives | the frame's set tail, inside the control stack's 6 x S bytes | a new store row, lists of 4-byte ObjRefs | nothing per set; a 4-byte batch id per slot, or the log |
| bytes, worst case at four seats | 488 (6 live sets of any size) | a pool of 5,120 (two sets of S members), stalls beyond | 2,560 (one u32 per slot) |
| new store bytes against D17's ceiling | 0 | 5,120 | 2,560, or 4 of the slot's 5 reserve bytes (D8) |
| membership test | 1 load, shift, and: about 3 instructions | a scan: about 2n | 1 compare of the slot's batch id |
| iterate m members | S/64 word loads plus 4 per member: 58 for m = 12 | 3 per member: 36 | a scan of every slot: about 1,280 |
| stale objects (400.7) | the incarnation fold clears the bit, as for locked sets (06) | native: the ObjRef's incarnation fails to resolve | native for moved-this-way; nothing for chosen sets |
| order | slot order; library order and casting order are decisions at the op (401.4, 608.2g) | list order | batch order |
| undo and rollback | frame bytes: a write below the mark's `used` saves its prior bytes ([04](04-control-stack.md)) | store writes, journalled | store writes, journalled |
| suspension, fork | in the frame, so in the store: `memcpy` | in the store | `NoJournal` keeps no log after the mark closes (D6), so only the per-slot id works |
| L1 blob | a CIx bitset per register | a CIx list per handle | the batch ids, renumbered |
| covers | every receipt kind | every receipt kind | `Transition`, `MovedBy`, `Observed`, `Created` only; not `Selected`, `Take`, `Union`, `Difference` (4,734 cards, summed per kind) |
| verdict | chosen | rejected: 10 times the bytes and a new ledger row | rejected: covers 2,691 of those 7,425 card counts and pays a slot scan per loop |

</details>

![Worst-case bytes and instructions per twelve-member loop for bitsets, a list pool and a per-slot id.](img/02-set-design.svg)

(b) iterates fastest, but costs ten times the bytes and a linear membership
test; (a) loses 22 instructions per 12-member loop and wins everything else.

**Register model.** A routine has up to 8 scalar registers (`r0` to `r7`, 4
bytes each) and up to 6 set registers (`s0` to `s5`); the routine record's
`regs` byte holds both counts ([02-routine](#data)). A set register is
an **object set** (one bit per slot). A set of players is a seat mask in a scalar
register (bit i is seat i, CR 102.1), so it needs no set register.

A routine whose lowering asks for a ninth scalar register is lowered once more with 16, and
`gx-compile::routine::fit` gives each a register of the eight: two that hold a value at the same
time never share one, targets keep `r0` and up, and a register an op reads by its number keeps that
number. A routine that needs more than eight at once stays refused (`compile:registers`), and so
does one whose targets fill all eight places, since a word of any number may be cut short there (CR
601.2c). The crate test `every_routine` follows every path of every compiled routine: no register is
read before a write, and no set that `COLLECT_NEXT` armed is read after a second batch.

![Resolve frame set tail, 96 bytes at four seats with one set](img/04-frame-resolve-sets.svg)

**Algorithm.**

```text
set_op_first_entry(op, dst):                     // MOVE_SET, CREATE_TOKENS, TAKE_TOP, CHOOSE_OBJS
  stage the op's proposals from dst's members    // Scratch, or the Replace frame once suspended (D2)
  FrameSet dst words to 0; FrameSet tail.collect = dst; tail.batch = next batch id
  act(batch)                                     // may suspend; the op restarts at its pc (D4)
  FrameSet tail.collect = NONE

fold(event e bumping slot s's incarnation):      // ZoneMove, Draw, PushSpell, PushAbility, PopStack
  t = innermost Resolve frame with a tail        // walk `below` from top, once per batch
  for i in 0 .. t.k:
      want = (i == t.collect and e.batch == t.batch)
      if bit(t.set[i], s) != want: FrameSet the word   // UndoRec when below an open mark's used

fold(Shuffle of a library, new position p holding the card from order[p]):   // CR 701.24a, 701.24b, 701.24g
  for i in 0 .. t.k:                             // no card changes zone: members stay members
      bit(t.set[i], slot at p) = old bit(t.set[i], slot at order[p])
```

`COLLECT_NEXT` takes two flags in its operand, read by the sweep for the tokens a replacement adds to a
creation (`CREATE_EXTRA`, CR 614.1a): `COLLECT_NO_EXTRA` leaves them out, and `COLLECT_SPLIT_EXTRA`
collects them into the register after the named one.

Bits 3 to 5 of the operand say what the register takes of the batch: 0, what the batch moves or makes;
`COLLECT_DAMAGED`, the objects its `DamageDealt` rows with an amount name as dealt damage (CR 120.3,
608.2c); `COLLECT_COUNTERED`, the objects its `AddCounters` rows put at least one counter on (CR 122.6).
Such an object stays the object it is, so the row sets its bit in that register and clears none.
The rows are the ones written, after prevention, replacement and redirection. `gx-compile::routine::results`
`acting` writes the op only before a step whose objects a later instruction reads, and copies the set
once the step is done.

Beside the registers the frame keeps two numbers of that batch: the seats its `DamageDealt` rows hit, one bit for each,
and the sum of what they dealt (CR 120.3, 120.8), more than a creature's toughness included. `COLLECT_NEXT` with
`COLLECT_DAMAGED` sets both to 0. `GET dst, seat, #DEALT` reads them: high byte 0 the sum, 1 whether that seat was
hit, 2 how many seats were. It is 0 when the frame collected no damage step, and a routine that ran in between has a
frame of its own.

<details>
<summary>Full numbers: set registers, 7 rows</summary>

| Case | CR | Handling |
|---|---|---|
| a member moved by a later op | 400.7 | its bit is cleared; the old object is gone from every other set |
| a member moved by the op that collects | 400.7j | the bit stays set and now names the new object in the same slot |
| a replacement sends a member elsewhere ("exile it instead") | 614.1a, 400.7j | still in the result; a later `SET_FILTER` by zone keeps "put into a graveyard this way" exact |
| a member regenerated or indestructible | 701.19, 702.12 | no `ZoneMove`, so not in "destroyed this way" |
| Before-phase read ("the power it had") | 608.2h | `GET` on a member reads the LKI record of the slot's previous incarnation; the `Resolve` frame holds a reference on each such record until it pops (D17) |
| a token's slot freed and reused | 111.7, 400.7 | the leave clears the bit before the slot is free, so reuse never inherits it |
| more than 6 live sets | none | `gx-compile` refuses the card, kind `sets` (no pool card measured needs it) |

</details>

**Order.** Iteration runs in slot order, which is canonical. The rules that ask
for an order make it a decision at the op: cards put into a library together are
ordered by their owner (401.4, a `Choose` of kind `order`) or at random (a
`Shuffle`-style `Chance`), and several spells cast during one resolution go in
the caster's order (608.2g). `TAKE_TOP` reads library order once, when it builds
the set.

**Undo, suspension, fork and blob.** The tail is frame bytes in the store, so
a suspended routine, a fork and an L1 blob all carry it ([D7](00-decisions.md),
[D10](00-decisions.md)). A sweep write under a `Cast` mark (a spell cast during
resolution moves its card to the stack) lies below the mark's `used`, so it saves
its prior word and rollback restores it ([04](04-control-stack.md#decisions), D6).
An L1 blob writes each object set as a CIx bitset, which a fresh store with slots
in CIx order reads unchanged ([12](12-state-blob.md)).

**Budget.** No store bytes move, so D17's four-seat total and its margin stand.
The tail uses control-stack capacity: at k = 2 a resolution's frame is 216 B,
and the staged batch that fits beside it at a replacement choice falls from 223
events to 213 at four seats.

**The bound player.** A "for each player" instruction (`ForEach`, CR 608.2c)
needs no set register: its player is one **seat register** of the routine, the
loop register of `FOR_EACH_SEAT`, so a body reads it like any seat operand. The
engine walks the seats in turn order from the active player (101.4), skips a seat
that has left the game (800.4a), and a body that suspends on a question resumes
at the next seat after the answer (the register is frame state).

![FOR_EACH_SEAT loops its body over seats using NEXT until no seat is left.](img/02-for-each-seat.svg)

| Player set of the card | Seat set of the loop |
|---|---|
| every player; a union with it | `seats::ALL` |
| each opponent; each player other than the controller; an intersection with either | `seats::OPPONENTS` |
| an intersection of one of those with the players whose poison counters pass a comparison with a number | that set, the whole body under an `If` of the comparison for the loop's player; a body that could change a later player's poison counters is refused |
| a player matching any other test; one player; the others than another player | refused `shape:player set <kind>` |

A loop that names its first player (`starting_with`) or runs in a chosen
direction is refused (`shape:for each starting player`, `shape:for each
direction`): the engine starts at the active player. The routine compiler reads
the bound player where an effect names a player (draw, mill, gain and lose life,
damage, and the numbers and conditions they read); a bound player in any other
place keeps its `engine:players` refusal until `routine.rs` resolves it by
register.

### Op catalogue

Every op has one row here and one entry in `gx-prog::op`'s op table; a test
parses this table and fails when the two differ in a name, an opcode, an
operand slot, a read facet or an emitted kind. Opcodes are frozen and
append-only, like 03's event kinds (D5, D24).

![An 8-byte op has an opcode and 2-bit operand modes; the op table row decides whether a slot accepts the mode.](img/02-operand-modes.svg)

The opcode picks the row; the row names each operand's **operand slot**; the
two mode bits per operand say where the value comes from. `modes` bits 0 to 1
are operand a, 2 to 3 b, 4 to 5 c, and bits 6 to 7 are zero. An unused
operand is mode 0 with value 0, so `Op::ZERO` is `RET`.

**Planned (D27, owner 12-06): the op word.** Bits 6 to 7 of `modes` become the **op page**.
The first two bytes are one little-endian u16: bits 0 to 7 the opcode's low byte, 8 to 13
the modes, 14 to 15 the page, so an opcode is 10 bits and a paged opcode is written `0x1A0`
(page 1, low byte 0xA0). Every existing op is page 0 and byte-identical. `Opcode` widens to
`repr(u16)` and `INDEX` to 1,024 entries; the raw `opcode` field is renamed so the
compiler finds every raw read. The decoder stops refusing a nonzero bit 6 or 7. Rejected: an
escape prefix op (a second dispatch per extended op, and every `pc` target and linear scan
shifts), operand `c`'s high byte (no three-operand extended ops), 16-byte ops (doubles routine
memory).

| Mode | Bits | Operand value | Text |
|---|---|---|---|
| register | 0 | register index, below 8 (the `Resolve` frame's 8 registers, [04](04-control-stack.md)) | `r3` |
| immediate | 1 | the u16 itself | `#12` |
| constant | 2 | index into the routine's constant pool (`const_first`) | `k4` |
| context slot | 3 | a context slot number, below 8 | `ctx.self` |

<details>
<summary>Full numbers: deferred groups pending page 3, 8 rows</summary>

| Context slot | # | Holds |
|---|---|---|
| `self` | 0 | the source object of the ability |
| `controller` | 1 | the seat that controls the ability |
| `owner` | 2 | the seat that owns the source |
| `active` | 3 | the active seat |
| `event_a` | 4 | the trigger event's subject: the object that died, entered, attacked or was cast, the source that dealt damage ([event operands](#event-and-object-operands)) |
| `event_b` | 5 | the trigger event's seat: the player an event names ([event operands](#event-and-object-operands)) |
| `event_n` | 6 | the trigger event's amount: damage, life, counters ([event operands](#event-and-object-operands)) |
| `x` | 7 | the value of X (CR 107.3) |

</details>

<details>
<summary>Full numbers: deferred groups pending page 3, 8 rows</summary>

| Slot | Accepts | Meaning |
|---|---|---|
| `dst` | register | a register the op writes |
| `val` | any mode | a number, a seat, a boolean or an ObjRef |
| `obj` | register, context slot | an object or a seat; ObjRefs never sit in an immediate |
| `pc` | immediate | an op index within the routine |
| `routine`, `filter`, `card`, `effect`, `subtype` | immediate | a program table id |
| `zone` | immediate | zone kind code (bits 0 to 7, in [02-signature](#data)'s zone order: library 0, hand 1, battlefield 2, graveyard 3, stack 4, exile 5, command 6), never a store zone number: exec resolves it to the owner's zone of that kind (CR 400.3), so a routine is seat-count free; position code (bits 8 to 15: 0 top, 1 bottom, `0x10` top with the set's cards of a library moved in library order, for `MOVE_SET` only (a mill that fills a set register, CR 701.17a), `0x20` added to either, to exile face down and known to no player (`MOVE_SET` only, CR 406.3), 2 shuffled in, `0x80 \| k` with `k` cards above it, Nth from the top for N = k + 1, or the bottom of a library of `k` cards or fewer, CR 401.7; `0x40 \| r` the same with the number of cards above it in register `r`, for `MOVE` and `MOVE_SET`) |
| `zone?` | immediate, or none | a `zone`, or nothing (mode 0, value 0), written by leaving it out: where the rules put the object (CR 701.6a) |
| `index?` | immediate, or none | an `index`, or nothing (mode 0, value 0). For `TAP`, 1: the permanent's controller taps it, not the routine's (CR 701.26a) |
| `cause`, `counter`, `designation`, `step`, `prop`, `choice`, `index` | immediate | a code from the event payload tables of [03](03-events-journal.md) or a program table |
| `key` | immediate | a trigger's bucket key: event kind (bits 0 to 6), `once` (bit 7), qualifier row (bits 8 to 15) |

</details>

Two rules add to every row's listed reads and emits. An `obj` operand also
reads `INCARNATION`, because the register is resolved first ([01](01-store-identity-zones.md)).
A `dst` operand also emits `FrameSet`, because registers live in the frame
([03](03-events-journal.md), journalled by `Full` only, D17).

`OpInfo::idle` marks the `obj` operands with which an op does nothing once the object has left: it asks neither what
the object last was nor where it went. An op that isn't marked is taken to ask. `gx_prog::spell::only_acts` reads it
([08](08-triggers.md)).

![Op group ranges: nine used groups from 0x00 to 0x9F, free space from 0xA0 to 0xFF.](img/02-opcode-groups.svg)

Each **op group** owns a range; a free opcode inside a range goes to that op
group first, then 0xA0 to 0xFF. The blocks once held at 0xC0 to 0xFF for the
deferred groups of [15](15-everything-in.md) are released to ordinary growth;
the eight groups below are pending page 3 (**planned**, D27: the same low byte,
0x3C0 to 0x3FF; op word, #2779), where each claims its block by amending 15 (D23, D24).

<details>
<summary>Full numbers: deferred groups pending page 3, 8 rows</summary>

| Opcodes (planned) | Pending page 3 for | Ops it will need (from 15) |
|---|---|---|
| 0xC0 to 0xC7 | free (stickers have their three ops, 0xE0 to 0xE2) | |
| 0xC8 to 0xCF | Ante | ante a card (`OwnerChange`) |
| 0xD0 to 0xD7 | Subgames | begin and end a subgame (`SubgameBegin`, `SubgameEnd`) |
| 0xD8 to 0xDF | Planechase | planeswalk, chaos (`ZoneMove`, `TurnFaceUp`, `Act`) |
| 0xE3 to 0xE7 | Archenemy | set in motion, abandon |
| 0xE8 to 0xEF | Contraptions (Attractions have their one op, 0xDF) | assemble, crank |
| 0xF0 to 0xF7 | Conspiracy and hidden agenda | reveal an agenda |
| 0xF8 to 0xFF | Grand Melee, teams, unassigned | marker pass and drop (`MarkerPass`, `MarkerDrop`) |

</details>

Columns: **a**, **b**, **c** give each operand's slot and role; **Reads** lists
store facets and chars fields (D12); **Emits** lists 03's kinds; **Owner** is
the design doc of the op's rules; **Named** cites where the op is first named,
"new" when this catalogue adds it.

Zone ops (`MOVE`, `DESTROY`, `SACRIFICE`, `EXILE`, `DISCARD`) have no `dst`
operand: when the object operand is a register, the op writes the object's new
ObjRef back into it. Outside a batch the op flushes and reads the slot back, so
a move that was replaced or refused leaves the register alone; inside a batch
it writes the slot's next incarnation. `DIV` rounds toward minus infinity
(-7/2 is -4) and `DIV_UP` rounds up (-7/2 is -3) (CR 107.1a). `DEAL_DAMAGE`
stages one `DamageDealt` row, in its own batch or the open one; `act` stages its
results after it in the same batch ([07 "Damage"](07-replacement.md#algorithms)).

<details>
<summary>Every op with its operands, reads and events: 123 rows</summary>

| Op | Code | a | b | c | Reads | Emits | Owner | Named |
|---|---|---|---|---|---|---|---|---|
| `RET` | 0x00 | - | - | - | none | none | [02](#evaluation-model) | new |
| `RETURN` | 0x01 | `val` result | - | - | none | none | [02](#evaluation-model) | new |
| `JUMP` | 0x02 | `pc` | - | - | none | none | [02](#evaluation-model) | new |
| `JUMP_IF` | 0x03 | `val` condition | `pc` | - | none | none | [02](#evaluation-model) | new |
| `JUMP_IF_NOT` | 0x04 | `val` condition | `pc` | - | none | none | [02](#evaluation-model) | [02](#algorithms) |
| `CALL` | 0x05 | `routine` predicate | `val` argument | `dst` result | none | none | [02](#evaluation-model) | new |
| `TEST` | 0x06 | `dst` result | `filter` | `obj` candidate | none | none | [02](#algorithms) | new |
| `FOR_EACH_OBJ` | 0x07 | `dst` object | `filter` | `pc` exit | `ZONE`, `ORDER` | none | [02](#evaluation-model) | [02](#algorithms) |
| `FOR_EACH_SEAT` | 0x08 | `dst` seat | `val` seats | `pc` exit | `SEAT_STATUS`, `TURN` | none | [02](#evaluation-model) | [02](#algorithms) |
| `NEXT` | 0x09 | `pc` loop head | - | - | `ZONE`, `ORDER`, `SEAT_STATUS`, `TURN` | none | [02](#evaluation-model) | [02](#algorithms) |
| `BATCH_OPEN` | 0x0A | - | - | - | none | none | [03](03-events-journal.md) | new |
| `BATCH_CLOSE` | 0x0B | - | - | - | none | none | [03](03-events-journal.md) | new |
| `FOR_EACH_IN` | 0x0C | `dst` object | `set`, plus 0x8000 for a random order | `pc` exit | `ZONE` | none | [02](#set-registers): with 0x8000 each round draws one member with a `Chance` row, takes it out of the set and closes with `JUMP` (a shuffled pile, CR 701.24a; no cost or mana ability holds it, so the static columns do not carry the draw) | new |
| `LOAD` | 0x10 | `dst` | `val` | - | none | none | [02](#evaluation-model) | new |
| `EVENT_LOAD` | 0x11 | `dst` | `index` event field | - | `CONTROL` | none | [07](07-replacement.md) | new |
| `EVENT_STORE` | 0x12 | `index` event field | `val` | - | `CONTROL` | `FrameSet` | [07](07-replacement.md) | new |
| `ADD` | 0x13 | `dst` | `val` | `val` | none | none | [107](../rules/107-108-numbers-cards.md) | new |
| `SUB` | 0x14 | `dst` | `val` | `val` | none | none | [107](../rules/107-108-numbers-cards.md) | new |
| `MUL` | 0x15 | `dst` | `val` | `val` | none | none | [107](../rules/107-108-numbers-cards.md) | new |
| `DIV` | 0x16 | `dst` | `val` | `val` | none | none | [107](../rules/107-108-numbers-cards.md) | new |
| `DIV_UP` | 0x17 | `dst` | `val` | `val` | none | none | [107](../rules/107-108-numbers-cards.md) | new |
| `MIN` | 0x18 | `dst` | `val` | `val` | none | none | [107](../rules/107-108-numbers-cards.md) | new |
| `MAX` | 0x19 | `dst` | `val` | `val` | none | none | [107](../rules/107-108-numbers-cards.md) | new |
| `EQ` | 0x1A | `dst` | `val` | `val` | none | none | [02](#evaluation-model) | new |
| `NE` | 0x1B | `dst` | `val` | `val` | none | none | [02](#evaluation-model) | [02](#algorithms) |
| `LT` | 0x1C | `dst` | `val` | `val` | none | none | [02](#evaluation-model) | new |
| `LE` | 0x1D | `dst` | `val` | `val` | none | none | [02](#evaluation-model) | new |
| `SET_OP` | 0x1E | `set` left, written | `set` right | `index` clear, copy, union, difference, intersection, or the members of `b` the source (5) or the object of register `r` (6 + r) can be attached to, or that can be attached to the latter (22 + r), or on which a counter of kind `k` can be put (0x100 + k) | none | `FrameSet` | [02](#set-registers) | new |
| `SET_ADD` | 0x1F | `set` | `obj` | `index` add or remove | none | `FrameSet` | [02](#set-registers) | new |
| `GET` | 0x20 | `dst` | `obj` | `prop` | `CHARS_BASE`, `CONTROLLER`, `LIFE`, `ATTACH`, `CHARS_COPY`, `CHARS_TYPES`, `CHARS_COLORS`, `CHARS_PT`, `CHARS_CONTROLLER` | none | [02](#data) | new |
| `COUNT` | 0x21 | `dst` | `filter` | - | `ZONE`, `ORDER` | none | [02](#evaluation-model) | [02](#algorithms) |
| `COUNT_COUNTERS` | 0x22 | `dst` | `obj` | `counter` | `COUNTERS`, `SEAT_COUNTERS` | none | [122](../rules/122-123-counters-stickers.md) | new |
| `HAS_SUBTYPE` | 0x23 | `dst` | `obj` | `subtype` | `CHARS_SUBTYPES` | none | [02](#data) | [02](#data) |
| `NAME_SHARES` | 0x24 | `dst` | `obj` | `obj` | `CHARS_NAME` | none | [201](../rules/200-213-parts-of-a-card.md) | [201](../rules/200-213-parts-of-a-card.md) |
| `NAME_DIFFERS` | 0x25 | `dst` | `obj` | `obj` | `CHARS_NAME` | none | [201](../rules/200-213-parts-of-a-card.md) | [201](../rules/200-213-parts-of-a-card.md) |
| `NAMES_DISTINCT` | 0x26 | `dst` | `filter` | - | `ZONE`, `ORDER`, `CHARS_NAME` | none | [201](../rules/200-213-parts-of-a-card.md) | [201](../rules/200-213-parts-of-a-card.md) |
| `BASE_PT` | 0x27 | `dst` | `obj` | `index` power or toughness, or 2: whether it has not left (702.26d) | `CHARS_BASE`, `CHARS_PT` | none | [208](../rules/200-213-parts-of-a-card.md) | [208](../rules/200-213-parts-of-a-card.md) |
| `WAS_SORCERY_TIMING` | 0x28 | `dst` | `obj` | - | `STACK`, `HISTORY` | none | [307](../rules/300-310-card-types.md) | [307](../rules/300-310-card-types.md) |
| `TARGET_COUNT` | 0x29 | `dst` | `obj` stack object | - | `STACK` | none | [115](../rules/115-targets.md) | [115](../rules/115-targets.md) |
| `TARGETS_ANY` | 0x2A | `dst` | `obj` stack object | `filter` | `STACK` | none | [115](../rules/115-targets.md) | [115](../rules/115-targets.md) |
| `TARGETS_ONLY` | 0x2B | `dst` | `obj` stack object | `filter` | `STACK` | none | [115](../rules/115-targets.md) | [115](../rules/115-targets.md) |
| `FOLLOW` | 0x2C | `dst` | `val` the named subject (`#65535` `FOLLOW_SUBJECT`, `#65534` `FOLLOW_SOURCE_GRAVE`, `#65533` `FOLLOW_SOURCE_EXILE`), or a register with a card of a merged permanent: the card behind it (731.3c) | `other` register for the other card (`r0` none) or pc of the two-card copy; of the card behind another, the pc to go on at while there is one | `LKI`, `ZONE`, `LINK` | none | [01](01-store-identity-zones.md) | [glossary](../glossary.md) |
| `GET_TALLY` | 0x2D | `dst` | `obj` seat, or the permanent for a sum of damage | `index` tally id | `TALLY`, `LIFE_TALLY`, `DRAW_TALLY`, `CAST_TALLY` | none | [03](03-events-journal.md) | new |
| `COUNT_SET` | 0x2E | `dst` | `set` | `filter`, 0 for every member | `ZONE` | none | [02](#set-registers) | new |
| `COUNT_DISTINCT` | 0x2F | `dst` | `filter` | `index` property: 0 powers, 1 basic land types, 2 card types, 3 colours, 4 names, 5 mana values, 6 creature types, 7 and 8 the largest group of one name or creature type, 9 colour pairs, 10 kinds of counters; bit 7 leaves the source out ("other") | `ZONE`, `ORDER`, `COUNTERS`, `CHARS_PT`, `CHARS_TYPES`, `CHARS_COLORS`, `CHARS_SUBTYPES` | none | [208](../rules/200-213-parts-of-a-card.md) | new |
| `TARGET` | 0x30 | `dst` | `index` target | - | `STACK`, `ZONE` | none | [115](../rules/115-targets.md) | [02](#algorithms) |
| `CHOOSE_MAY` | 0x31 | `dst` | `obj` chooser; a register may name in bits 28 to 31, as `CHOOSE_HAND`'s word does, the set of what the players before picked (101.4b) | - | `CONTROL` | `ChoiceMade` | [608](../rules/608-resolving.md) | [02](#algorithms) |
| `CHOOSE_OBJ` | 0x32 | `dst` | `filter` | `obj` chooser | `ZONE`, `ORDER`, `CONTROL` | `ChoiceMade` | [04](04-control-stack.md) | new |
| `CHOOSE_SEAT` | 0x33 | `dst` picked seat mask (`1 << seat`) | `val` candidate seat mask | `obj` chooser in bits 0-7, `min` in bits 8-15, `max` in bits 16-23 (255 any number; APNAP all-seats refused) | `SEAT_STATUS`, `CONTROL` | `ChoiceMade` | [04](04-control-stack.md) | new |
| `CHOOSE_NUMBER` | 0x34 | `dst` | `val` most | `obj` chooser | `CONTROL` | `ChoiceMade` | [107](../rules/107-108-numbers-cards.md) | new |
| `CHOOSE_VALUE` | 0x35 | `dst` | `choice` colour, name, type; 3 a number of the range `dst` holds (0 to 250, `ANY_MOST`); 0x10 + r a kind among the counters on what register r holds; 0x20 + r no question, the next kind after `dst` on it | `obj` chooser | `CONTROL` | `ChoiceMade` | [201](../rules/200-213-parts-of-a-card.md) | new |
| `CHOOSE_RANDOM` | 0x36 | `dst` | `filter` | `obj` seat whose hand; or `CHOOSE_HAND`'s word in mode `AMONG`: `dst` is the set register picked from; or in mode `SEATS` a mask of seats: `dst` is the seat picked | `ZONE`, `ORDER`, `RNG` | `Chance`, `FrameSet` | [705](../rules/705-706-coins-and-dice.md) | new |
| `CHOOSE_OBJS` | 0x37 | `dst` seat mask | `filter` | `obj` chooser | `ZONE`, `ORDER`, `CONTROL`, `SEAT_STATUS`, `COUNTERS`, `SEAT_COUNTERS` | `ChoiceMade` | [04](04-control-stack.md) | new |
| `MODE` | 0x3A | `dst` | - | - | `STACK` | none | [05](05-cast-resolve.md) | new |
| `CHOOSE_HAND` | 0x3B | `dst` | `filter` | `obj` chooser | `ZONE`, `ORDER`, `CONTROL` | `ChoiceMade` | [608](../rules/608-resolving.md) | new |
| `MOVE` | 0x40 | `obj` | `zone` | `cause` (bit 10 with a library: every player sees which card moves, so who knew it still does, CR 401.2) | `ZONE`, `ORDER`, `CHARS_BASE` | `ZoneMove` | [400](../rules/400-408-zones.md) | new |
| `PUT_ONTO_BATTLEFIELD` | 0x41 | `obj` | `obj` controller | `index` flags | `ZONE`, `ORDER` | `ZoneMove` | [400](../rules/400-408-zones.md) | new |
| `DESTROY` | 0x42 | `obj` | - | - | `ZONE`, `CHARS_ABILITIES` | `ZoneMove` | [701](../rules/701-moving-cards.md) | [701](../rules/701-moving-cards.md) |
| `SACRIFICE` | 0x43 | `obj` | - | - | `ZONE`, `CHARS_CONTROLLER` | `ZoneMove` | [701](../rules/701-moving-cards.md) | [701](../rules/701-moving-cards.md) |
| `DISCARD` | 0x44 | `obj` card or seat | `val` count (a seat's) | `index` flags (0) | `ZONE`, `ORDER`, `RNG` | `ZoneMove`, `Chance` | [701](../rules/701-moving-cards.md) | [701](../rules/701-moving-cards.md) |
| `MILL` | 0x45 | `obj` seat | `val` count | - | `ZONE`, `ORDER` | `ZoneMove` | [701](../rules/701-moving-cards.md) | [701](../rules/701-moving-cards.md) |
| `EXILE` | 0x46 | `obj` | - | - | `ZONE` | `ZoneMove` | [701](../rules/701-moving-cards.md) | [701](../rules/701-moving-cards.md) |
| `COUNTER` | 0x47 | `obj` | `zone?` | - | `ZONE`, `STACK` | `ZoneMove`, `PopStack` | [701](../rules/701-moving-cards.md) | [701](../rules/701-moving-cards.md) |
| `DRAW` | 0x48 | `obj` seat | `val` count | - | `ZONE`, `ORDER` | `Draw` | [121](../rules/121-drawing.md) | [121](../rules/121-drawing.md) |
| `SHUFFLE` | 0x49 | `obj` seat | - | - | `ORDER`, `RNG` | `Shuffle` | [701](../rules/701-information.md) | new |
| `SEARCH` | 0x4A | `dst` counts, max and min; bit 15 a look's choice among the cards of set register 1 | `filter`, or a pair header (low byte 255, `n` in bits 8 to 10) followed by `n` filter rows: one search for cards that fit together, each pick offered while the picks fit (CR 701.23b); set registers 1 to `n` hold the cards each filter passes; header bits 12 to 14 name the zones searched in one list, library, graveyard and hand (`n` 0: one filter row), and bit 15 makes the graveyard's matches count towards the fewest found (CR 701.23a, 400.2); bit 16: the controller searches those zones of the player in the register `obj` and sees that hand (CR 701.23a, 400.2) | `obj` searcher, or the library's owner with header bit 16 | `ZONE`, `ORDER`, `KNOWN` | `LookAt`, `ChoiceMade` | [701](../rules/701-information.md) | [701](../rules/701-information.md) |
| `SCRY` | 0x4B | `obj` library owner | `val` count | `obj` chooser | `ZONE`, `ORDER`, `KNOWN` | `LookAt`, `ChoiceMade`, `LibraryOrder`, `Conceal` | [701](../rules/701-information.md) | [701](../rules/701-information.md) |
| `SURVEIL` | 0x4C | `obj` seat | `val` count | `index?` register that takes how many stayed on top (CR 701.25a) | `ZONE`, `ORDER`, `KNOWN` | `LookAt`, `ChoiceMade`, `ZoneMove`, `LibraryOrder`, `Conceal` | [701](../rules/701-information.md) | [701](../rules/701-information.md) |
| `REVEAL` | 0x4D | `obj` | `val` seat mask, bits past the game's seats ignored | - | `KNOWN` | `Reveal` | [701](../rules/701-information.md) | new |
| `LOOK_AT` | 0x4E | `obj` | `obj` seat | - | `KNOWN` | `LookAt` | [701](../rules/701-information.md) | new |
| `TAKE_TOP` | 0x4F | `set` written | `obj` library owner | `val` count; bit 15 takes from the bottom; a register value of bit 16 only the card at that depth | `ZONE`, `ORDER` | `FrameSet` | [02](#set-registers) | new |
| `CREATE_TOKEN` | 0x50 | `dst` | `card` | `obj` controller | `ZONE` | `ZoneMove` | [111](../rules/109-111-objects-permanents-tokens.md) | [702](../rules/702-b-triggers.md) |
| `CREATE_TOKEN_COPY` | 0x51 | `dst` | `obj` copied | `obj` controller | `LKI`, `CHARS_BASE`, `CHARS_COPY` | `ZoneMove` | [111](../rules/109-111-objects-permanents-tokens.md) | [111](../rules/109-111-objects-permanents-tokens.md) |
| `CREATE_EMBLEM` | 0x52 | `card` | `obj` seat | - | `ZONE` | `ZoneMove` | [114](../rules/114-emblems.md) | [114](../rules/114-emblems.md) |
| `COPY_STACK_OBJECT` | 0x53 | `dst` | `obj` copied | `obj` controller | `STACK`, `CHARS_COPY` | `CopyStack` | [707](../rules/707-copying.md) | [707](../rules/707-copying.md) |
| `MELD` | 0x54 | `obj` | `obj` | `card` melded | `ZONE`, `PILE` | `ZoneMove` | [712](../rules/712-714-double-faced.md) | [712](../rules/712-714-double-faced.md) |
| `MANIFEST` | 0x55 | `dst` | `obj` seat; high byte, the player whose library it is plus one (0 the seat's own) | `index` manifest or cloak | `ZONE`, `ORDER` | `ZoneMove`, `TurnFaceDown` | [708](../rules/708-face-down.md) | new |
| `MOVE_SET` | 0x56 | `set` moved, then the result | `zone`, positions 3 owner orders and 4 random added (4 built: a library's own cards to its bottom in a random order) | `cause` move, destroy, sacrifice, discard, exile, put (bit 8: keep the members' last-known images, bit 9 with destroy: it can't be regenerated, CR 701.19c; bit 10 as `MOVE`, bit 12: a member that went to another public zone stays in the set, CR 400.7j; bit 13: of a melded or merged permanent the set gathers one card, for a set that is only counted, CR 713.8e, 731.3) | `ZONE`, `ORDER`, `CHARS_BASE`, `CHARS_ABILITIES`, `CHARS_CONTROLLER` | `ZoneMove`, `TurnFaceDown`, `Conceal`, `LibraryOrder`, `LibraryRandomBottom`, `Chance`, `FrameSet` | [400](../rules/400-408-zones.md) | new |
| `PUT_ATTACHED` | 0x57 | `obj` card | `obj` seat it enters under | `obj` host | `ZONE`, `ORDER`, `ATTACH` | `ZoneMove`, `Attach` | [303](../rules/300-310-card-types.md) | new |
| `CAST` | 0x58 | `set` candidates | `index` flags: free, may, copy, any number | `val` mana value cap, `#0xFFFF` none | `ZONE`, `STACK`, `CONTROL` | `ChoiceMade`, `FrameSet`, `PushSpell` | [05](05-cast-resolve.md) | [608](../rules/608-resolving.md) |
| `DRAWN` | 0x59 | `dst` the card the last `DRAW` drew, left dead when that draw was replaced, drew nothing or has not run | - | - | none | none | [121](../rules/121-drawing.md) | [121](../rules/121-drawing.md) |
| `CREATE_TOKEN_COPY_TAPPED` | 0x5A | `dst` | `obj` copied | `obj` controller | `LKI`, `CHARS_BASE`, `CHARS_COPY` | `ZoneMove` | [111](../rules/109-111-objects-permanents-tokens.md) | new |
| `CHANGE_TARGETS` | 0x5B | `obj` stack object whose targets change | - | - | `STACK` | none | [115](../rules/115-targets.md) | new |
| `CREATE_TOKEN_COPY_EXCEPT` | 0x5C | `index` reg, tapped, template | `obj` copied | `obj` controller | `LKI`, `CHARS_BASE`, `CHARS_COPY` | `ZoneMove` | [707](../rules/707-copying.md) | new |
| `CREATE_TOKEN_SIZED` | 0x5D | `index` reg for the token, reg of the size | `card` | `obj` controller | `ZONE` | `ZoneMove` | [111](../rules/109-111-objects-permanents-tokens.md) | new |
| `COPY_STACK_OBJECT_SAME` | 0x5E | `dst` | `obj` copied | `obj` controller | `STACK`, `CHARS_COPY` | `CopyStack` | [707](../rules/707-copying.md) | new |
| `COPY_STACK_OBJECT_TO` | 0x5F | `dst` | `obj` copied | `obj` the one object the copy targets, legal for each target of the spell; else no copy, `dst` dead; the copy's controller is the routine's; a spell that left the stack is copied as it last was (CR 608.2h) | `STACK`, `CHARS_COPY` | `CopyStack`, `StackWord` | [707](../rules/707-copying.md) | new |
| `TAP` | 0x60 | `obj` | `index?` | - | `TAPPED` | `Tap` | [701](../rules/701-choices-and-faces.md) | new |
| `UNTAP` | 0x61 | `obj` | - | - | `TAPPED` | `Untap` | [701](../rules/701-choices-and-faces.md) | new |
| `PHASE_OUT` | 0x62 | `obj` | - | - | `PHASING`, `ATTACH` | `PhaseOut` | [702](../rules/702-b-statics.md) | new |
| `PHASE_ALL` | 0x63 | `obj` seat | - | - | `PHASING`, `ATTACH`, `CONTROLLER` | `PhaseOut`, `PhaseIn` | [703](../rules/703-704-turn-and-state-based-actions.md) | [703](../rules/703-704-turn-and-state-based-actions.md) |
| `TURN_FACE_UP` | 0x64 | `obj` | - | - | `FACE_DOWN` | `TurnFaceUp` | [708](../rules/708-face-down.md) | new |
| `SET_FACE` | 0x65 | `obj` | `index` face-change code | `index` face | `CHARS_BASE`, `PILE` | `SetFace` | [11](11-copy-faces.md) | new |
| `ATTACH_TO` | 0x66 | `obj` | `obj` host | - | `ATTACH`, `ZONE` | `Attach` | [701](../rules/701-counters-and-marks.md) | [702](../rules/702-b-triggers.md) |
| `UNATTACH` | 0x67 | `obj` | - | - | `ATTACH` | `Unattach` | [701](../rules/701-counters-and-marks.md) | new |
| `EXCHANGE_CONTROL` | 0x68 | `obj` | `obj` | - | `CHARS_CONTROLLER`, `TIMESTAMP` | `CeAdd`, `ControlChange` | [701](../rules/701-counters-and-marks.md) | new |
| `DESIGNATE` | 0x69 | `obj` | `designation` | `val` value | `DESIGNATION` | `Designate` | [724](../rules/724-730-control-designations-subgames.md) | new |
| `UNDESIGNATE` | 0x6A | `obj` | `designation` | - | `DESIGNATION` | `Undesignate` | [724](../rules/724-730-control-designations-subgames.md) | new |
| `PHASE_IN` | 0x6B | `obj` | - | - | `PHASING`, `ATTACH` | `PhaseIn` | [702](../rules/702-a-static.md) | new |
| `ADD_COUNTERS` | 0x70 | `obj` | `counter` | `val` count | `COUNTERS`, `SEAT_COUNTERS` | `AddCounters` | [122](../rules/122-123-counters-stickers.md) | new |
| `REMOVE_COUNTERS` | 0x71 | `obj` | `counter` | `val` count | `COUNTERS`, `SEAT_COUNTERS` | `RemoveCounters` | [122](../rules/122-123-counters-stickers.md) | new |
| `MOVE_COUNTERS` | 0x72 | `obj` from | `obj` to | `counter` | `COUNTERS` | `RemoveCounters`, `AddCounters` | [122](../rules/122-123-counters-stickers.md) | [122](../rules/122-123-counters-stickers.md) |
| `GAIN_LIFE` | 0x73 | `obj` seat | `val` amount | - | `LIFE` | `GainLife` | [119](../rules/119-life.md) | [119](../rules/119-life.md) |
| `LOSE_LIFE` | 0x74 | `obj` seat | `val` amount | - | `LIFE` | `LoseLife` | [119](../rules/119-life.md) | [119](../rules/119-life.md) |
| `SET_LIFE` | 0x75 | `obj` seat | `val` total | - | `LIFE` | `GainLife`, `LoseLife` | [119](../rules/119-life.md) | [119](../rules/119-life.md) |
| `EXCHANGE_LIFE` | 0x76 | `obj` seat | `obj` seat, or a permanent | `index?` `op::life_for` (which size, and the register that says whether it was done, CR 701.12g) | `LIFE`, `CHARS_PT` | `GainLife`, `LoseLife` | [119](../rules/119-life.md) | [119](../rules/119-life.md) |
| `PAY_LIFE` | 0x77 | `obj` seat | `val` amount | - | `LIFE` | `LoseLife` | [119](../rules/119-life.md) | [119](../rules/119-life.md) |
| `DEAL_DAMAGE` | 0x78 | `obj` source | `obj` recipient | `val` amount | `DAMAGE`, `LIFE`, `COUNTERS`, `SHIELDS`, `CHARS_TYPES`, `CHARS_ABILITIES` | `MarkDamage`, `LoseLife`, `DamageDealt`, `AddCounters`, `RemoveCounters`, `GainLife`, `ShieldUse`, `Act` | [120](../rules/120-damage.md) | [glossary](../glossary.md) |
| `REMOVE_DAMAGE` | 0x79 | `obj` | `val` amount | - | `DAMAGE` | `ClearDamage` | [701](../rules/701-counters-and-marks.md) | new |
| `ADD_MANA` | 0x7A | `obj` seat | `val` mana word | - | `POOL` | `AddMana` | [106](../rules/106-mana.md) | [106](../rules/106-mana.md) |
| `PAY_COST` | 0x7B | `dst` paid (1) or not (0) | `index` payment number (bit 0) and phase (bit 4: 0 asks, 1 pays) | `filter` offset of the cost entry's words | `POOL`, `TAPPED`, `LIFE`, `ZONE`, `COUNTERS` | `SpendMana`, `Tap`, `Untap`, `LoseLife`, `ZoneMove`, `RemoveCounters`, `ChoiceMade` | [118](../rules/118-costs.md) | [glossary](../glossary.md) |
| `POOL_COUNT` | 0x7C | `dst` | `obj` seat | `val` mana type 0 to 5 (W, U, B, R, G, C), or 6 for every type | `POOL` | - | [106](../rules/106-mana.md) | new |
| `DEAL_DAMAGE_UNPREVENTABLE` | 0x7D | `obj` source | `obj` recipient | `val` amount | `DAMAGE`, `LIFE`, `COUNTERS`, `SHIELDS`, `CHARS_TYPES`, `CHARS_ABILITIES` | `MarkDamage`, `LoseLife`, `DamageDealt`, `AddCounters`, `RemoveCounters`, `GainLife`, `ShieldUse`, `Act` | [120](../rules/120-damage.md) | new |
| `ADD_EFFECT` | 0x80 | `effect` | `obj` affected | `index` duration | `TIMESTAMP`, `CE` | `CeAdd`, `ControlChange` | [611](../rules/611-612-continuous-and-text.md) | new |
| `DELAY` | 0x81 | `routine` | `filter` | `key` | `DELAYED` | `DelayedAdd` | [603](../rules/603-triggered-abilities.md) | [glossary](../glossary.md) |
| `REFLEX` | 0x82 | `routine` | `index?` set register + 1, whose live objects go along as the event group | - | `PENDING` | `TriggerPend` | [603](../rules/603-triggered-abilities.md) | [glossary](../glossary.md) |
| `LINK` | 0x83 | `obj` | `index` linked-ability record | - | `LINK` | `LinkSet` | [607](../rules/607-linked-abilities.md) | new |
| `NOTE` | 0x84 | `index` action id | `obj` | `obj` | none | `Act` | [03](03-events-journal.md) | new |
| `FLIP` | 0x85 | `dst` | `obj` seat | `index?` 1: not called, so nobody wins or loses it | `RNG` | `Chance` | [705](../rules/705-706-coins-and-dice.md) | [glossary](../glossary.md) |
| `ROLL` | 0x86 | `dst` | `val` sides | `obj` seat | `RNG` | `Chance` | [705](../rules/705-706-coins-and-dice.md) | [glossary](../glossary.md) |
| `UNEARTH` | 0x87 | `obj` | - | - | `LINK`, `DELAYED` | `LinkSet`, `DelayedAdd` | [702](../rules/702-a-zone-permissions.md) | new |
| `SHIELD` | 0x88 | `val` recipient (0 = none) | `val` remaining (or chosen source ObjRef for `0x81`/`0x82`) | `index` form (`0x00..=0x7F` body row def index, with bit 10 its first use ends it and bit 11 it covers the next `b` damage only, bits 12 and 13 what ends it, the row's own `expires` code: 0 the turn, 1 its controller's next turn, 3 the combat phase, never 2 (CR 611.2a); `0x80` plain prevention row; `0x81` `ONCE` chosen-source row for recipient `a`; `0x82` `ONCE` chosen-source row for any recipient) | `SHIELDS`, `INCARNATION` | `ShieldAdd` | [614](../rules/614-616-replacement-prevention.md) | new |
| `DEAL_DAMAGE_EXCESS` | 0x89 | `obj` source | `obj` recipient | `val` amount | `DAMAGE`, `LIFE`, `COUNTERS`, `SHIELDS`, `CHARS_TYPES`, `CHARS_ABILITIES`, `CHARS_PT`, `CHARS_CONTROLLER` | `MarkDamage`, `LoseLife`, `DamageDealt`, `AddCounters`, `RemoveCounters`, `GainLife`, `ShieldUse`, `Act` | [120](../rules/120-damage.md) | new |
| `COLLECT_NEXT` | 0x8A | `set` (flags: `0x80` leave added tokens out, `0x40` split them into the next set, `0x38` what is collected) | - | - | - | `FrameSet` | [701](../rules/701-moving-cards.md) | new |
| `FIGHT_EACH` | 0x8B | `set` fighters | `set` others | - | `ZONE`, `DAMAGE`, `LIFE`, `COUNTERS`, `SHIELDS`, `CHARS_TYPES`, `CHARS_ABILITIES`, `CHARS_PT`, `CHARS_CONTROLLER` | `FrameSet`, `MarkDamage`, `LoseLife`, `DamageDealt`, `AddCounters`, `RemoveCounters`, `GainLife`, `ShieldUse`, `Act` | [701](../rules/701-moving-cards.md) | new |
| `HIDEAWAY` | 0x8C | `set` picked cards | `index` link id | - | `ZONE` | `ZoneMove`, `TurnFaceDown`, `LinkSet` | [702](../rules/702-a-triggered.md) | new |
| `HIDDEN` | 0x8D | `index` link id (flag: `0x100` cast only, never a land) | - | - | `LINK`, `ZONE`, `CONTROL`, `SEAT_STATUS`, `TURN` | `ZoneMove` | [702](../rules/702-a-triggered.md) | new |
| `LINKED_SET` | 0x8F | `set` | `index` link id | - | `LINK`, `ZONE`, `INCARNATION` | none | [607](../rules/607-linked-abilities.md) | new |
| `ADD_TURN` | 0x90 | `obj` seat | `index?` 1: the turn has a tag for the delayed trigger that waits for it (603.7a) | - | `TURN_PLAN` | `AddTurn` | [500](../rules/500-505-turn-beginning-main.md) | new |
| `ADD_STEP` | 0x91 | `step` | `obj` seat | - | `TURN`, `TURN_PLAN` | `AddStep` | [500](../rules/500-505-turn-beginning-main.md) | [500](../rules/500-505-turn-beginning-main.md) |
| `SKIP_NEXT` | 0x92 | `obj` seat | `step` | - | `TURN_PLAN` | `SkipNext` | [500](../rules/500-505-turn-beginning-main.md) | new |
| `END_TURN` | 0x93 | - | - | - | `STACK`, `PENDING`, `TURN` | `ZoneMove`, `PopStack`, `TriggerPut` | [725](../rules/724-730-control-designations-subgames.md) | [725](../rules/724-730-control-designations-subgames.md) |
| `END_COMBAT` | 0x94 | - | - | - | `STACK`, `PENDING`, `COMBAT` | `ZoneMove`, `PopStack`, `TriggerPut`, `RemoveFromCombat` | [725](../rules/724-730-control-designations-subgames.md) | [725](../rules/724-730-control-designations-subgames.md) |
| `ENTER_ATTACKING` | 0x95 | `obj` | `obj` attacked | `index?` 1: what the next ops make enters attacking (611.3c), 2: the first opponent if `b` can't be attacked, 4: ends it | `COMBAT`, `ZONE` | `DeclareAttacker` | [508](../rules/507-508-declare-attackers.md) | [508](../rules/507-508-declare-attackers.md) |
| `REMOVE_FROM_COMBAT` | 0x96 | `obj` | - | - | `COMBAT` | `RemoveFromCombat` | [506](../rules/506-combat-phase.md) | new |
| `LOSE_GAME` | 0x97 | `obj` seat | - | - | `SEAT_STATUS` | `SeatLeaves` | [104](../rules/100-105-general.md) | [104](../rules/100-105-general.md) |
| `WIN_GAME` | 0x98 | `obj` seat | - | - | `SEAT_STATUS` | `GameOver` | [104](../rules/100-105-general.md) | new |
| `DRAW_GAME` | 0x99 | - | - | - | `SEAT_STATUS` | `GameOver` | [104](../rules/100-105-general.md) | [104](../rules/100-105-general.md) |
| `RESTART` | 0x9A | - | - | - | `GAME` | `Restart` | [728](../rules/724-730-control-designations-subgames.md) | new |
| `ENTER_BLOCKING` | 0x9B | `obj` | `obj` attacker | `index?` 1: what the next ops of the batch make enters blocking (509.4) | `COMBAT`, `ZONE` | `DeclareBlocker` | [509](../rules/509-declare-blockers.md) | [509](../rules/509-declare-blockers.md) |
| `RESELECT` | 0x9C | `obj` attacker | `val` seat + 1 of the only player offered (and their planeswalkers), 0: every defender; plus 256 when the creature's controller chooses, not the ability's (508.4); 512: the player it attacks now is the only one offered; 1024: it may be left as it is where it attacks nothing any more (506.4c) | - | `COMBAT`, `ZONE`, `CONTROL`, `SEAT_STATUS` | `ReselectAttack`, `Designate`, `ChoiceMade` | [508](../rules/507-508-declare-attackers.md) | new |
| `BECOME_BLOCKED` | 0x9D | `obj` attacker | - | - | `COMBAT` | `DeclareBlocker` | [509](../rules/509-declare-blockers.md) | new |
| `IN_SET` | 0xA0 | `dst` | `set` | `obj` | none | none | [02](#set-registers) | new |
| `TARGET_SHARE` | 0xA1 | `dst` | `index` target | - | `STACK` | none | [05](05-cast-resolve.md) | new |
| `COPY_VALUE` | 0xA3 | `dst` | `obj` | `index` copy-exception template (0: none; CR 707.9) | `LKI`, `CHARS_BASE`, `CHARS_COPY` | none | [707](../rules/707-copying.md) | new |
| `REGENERATE` | 0xA4 | `obj` | `index` shield duration code (0 = this turn) | - | `SHIELDS`, `INCARNATION` | `ShieldAdd` | [701](../rules/701-moving-cards.md) | new |
| `DESTROY_NO_REGEN` | 0xA5 | `obj` | - | - | `ZONE`, `CHARS_ABILITIES` | `ZoneMove` | [701](../rules/701-moving-cards.md) | new |
| `IMPULSE_EXILE` | 0xA6 | `obj` seat | `val` count | `index` bit 0 choose one (only the cards of `s0`, a `SEARCH` look's pick among `TAKE_TOP s1`, get the permission); bit 1 the controller plays, not `seat`; bit 2 face down, shown to the player who may play it alone; bits 3 to 5 the set register plus one that holds the cards taken (a later instruction reads them: a delayed trigger that holds "those cards", CR 603.7c); bits 6 to 13 the routine's permission (`Program::permit_made`) | `ZONE`, `LINK` | `ZoneMove`, `TurnFaceDown`, `Conceal`, `LookAt`, `LinkSet` | [601](../rules/600-601-casting.md) | new |
| `LOOK_ARRANGE` | 0xA7 | `set` looked at | `index` mode | - | `ZONE` | `ZoneMove` | [701](../rules/701-moving-cards.md) | new |
| `ADD_COMBAT` | 0xA9 | `step` (a combat phase, a beginning phase or an upkeep step; bit 0x40: after the current step, else after the current phase), in the high byte the main phase after it (only from a main phase) | `obj` seat | - | `TURN`, `TURN_PLAN` | `AddStep` | [500](../rules/500-505-turn-beginning-main.md) | new |
| `FIGHT` | 0xAA | `obj` | `obj` | - | `ZONE`, `DAMAGE`, `LIFE`, `COUNTERS`, `SHIELDS`, `CHARS_TYPES`, `CHARS_ABILITIES`, `CHARS_PT`, `CHARS_CONTROLLER` | `MarkDamage`, `LoseLife`, `DamageDealt`, `AddCounters`, `RemoveCounters`, `GainLife`, `ShieldUse`, `Act` | [701](../rules/701-moving-cards.md) | new |
| `DIE_EXILE` | 0xAB | `set` | - | - | `ZONE` | `DelayedAdd` | [614](../rules/614-616-replacement-prevention.md) | new |
| `RETURN_END_STEP` | 0xAC | `set` | `index` mode | - | `ZONE`, `DELAYED` | `DelayedAdd` | [603](../rules/603-triggered-abilities.md) | new |
| `CHOOSE_FROM_HAND` | 0xAD | `dst` | `obj` seat | - | `ZONE` | `ChoiceMade` | [701](../rules/701-moving-cards.md) | new |
| `FORETELL` | 0xAE | `obj` | - | - | `ZONE`, `TURN` | `ZoneMove`, `TurnFaceDown`, `LinkSet` | [702](../rules/702-b-zones.md) | new |
| `PLOT` | 0xAF | `obj` | - | - | `ZONE`, `TURN` | `ZoneMove`, `LinkSet` | [702](../rules/702-b-zones.md) | new |
| `VENTURE` | 0xB0 | `obj` seat | `index` quality | - | `ZONE`, `DESIGNATION` | `ZoneMove`, `Designate`, `ChoiceMade` | [701](../rules/701-moving-cards.md) | new |
| `GRANT_RULE` | 0xB1 | `index` kind | `index` n | - | `LINK` | `LinkSet` | [611](../rules/611-612-continuous-and-text.md) | new |
| `ONCE_TAKEN` | 0xB2 | `dst` | `index` ability index | - | `LINK` | none | [603](../rules/603-triggered-abilities.md) | new |
| `ONCE_MARK` | 0xB3 | `index` ability index | - | - | `LINK` | `LinkSet` | [603](../rules/603-triggered-abilities.md) | new |
| `AIRBEND` | 0xB4 | `obj` | `index` the routine's permission its owner gets | - | `ZONE` | `ZoneMove`, `LinkSet` | [701](../rules/701-moving-cards.md) | new |
| `ORDER_COPIES` | 0xB5 | `val` the number of copies the routine just made, the top of the stack | - | - | `STACK` | `StackWord` | [707](../rules/707-copying.md) | new |
| `MAY_PLAY` | 0xB6 | `obj` a card in exile | `index` 8 it has suspend, 16 its owner plotted it this turn, 32 it became foretold this turn | - | `LINK`, `ZONE`, `TURN` | `LinkSet` | [702](../rules/702-a-zone-permissions.md) | new |
| `SOLE_TARGET` | 0xB7 | `dst` | `obj` a stack object, or a spell that left the stack, as the event group holds it (CR 608.2h) | - | `STACK` | none | [115](../rules/115-targets.md) | new |
| `COPY_STACK_OBJECT_EXCEPT` | 0xDC | `index` reg, new targets may be chosen, template | `obj` the spell | `obj` controller | `STACK`, `CHARS_COPY` | `CopyStack`, `StackWord` | [707](../rules/707-copying.md) | new |
| `COPY_CARD` | 0xDD | `set` the cards, then their copies | `val` copies of each | `obj` owner | `ZONE` | `ZoneMove`, `FrameSet` | [707](../rules/707-copying.md) | new |
| `COPY_OF_CARD` | 0xDE | `set` the copy joins | `val` the card number, 0 for none | `obj` owner | `ZONE` | `ZoneMove`, `FrameSet` | [707](../rules/707-copying.md) | new |
| `OPEN_ATTRACTION` | 0xDF | `dst` the top card of the Attraction deck, null with none | `obj` player | - | `ZONE`, `ORDER` | none | [701](../rules/701-choices-and-faces.md) | new |
| `CHOOSE_STICKER` | 0xE0 | `dst` sticker or place | `obj` who chooses, or the object | `val` the kinds, or the sticker | `ZONE`, `ORDER`, `SEAT_COUNTERS`, `STICKERS` | none | [122](../rules/122-123-counters-stickers.md) | new |
| `PUT_STICKER` | 0xE1 | `obj` | `val` sticker | `val` place | `ZONE`, `ORDER`, `SEAT_COUNTERS` | `RemoveCounters`, `StickerPut`, `Act` | [122](../rules/122-123-counters-stickers.md) | new |
| `COUNT_STICKERS` | 0xE2 | `dst` (holds the sticker for its vowels) | `obj` the object, or the player | `index` the measure (`gx_prog::sticker::Measure`) | `ZONE`, `ORDER`, `STICKERS`, `CHARS_CONTROLLER` | none | [122](../rules/122-123-counters-stickers.md) | new |
| `COPY_STACK_OBJECT_FOR` | 0xB8 | `dst` (holds the copy's controller on entry) | `obj` the spell | `obj` its new target | `STACK`, `CHARS_COPY` | `CopyStack`, `StackWord` | [707](../rules/707-copying.md) | new |
| `RESOLVED` | 0xB9 | `dst` (the resolutions this turn, this one included) | `index` ability index | - | `LINK` | `LinkSet` | [603](../rules/603-triggered-abilities.md) | new |
| `ATTACK_NEXT_TURN` | 0xBA | `obj` the seat | `obj` the object it must attack | - | `LINK` | `LinkSet` | [508](../rules/507-508-declare-attackers.md) | new |
| `RUN_WORD` | 0xBB | `set` | `index` the first entry of the run | - | `STACK`, `ZONE` | `FrameSet` | [05](05-cast-resolve.md) | new |
| `RUN_SHARE` | 0xBC | `dst` | `obj` a pick of the run word | `index` the first entry of the run | `STACK` | none | [05](05-cast-resolve.md) | new |
| `MUST_CHANGE_TARGET` | 0xBD | `obj` a stack object with one target | - | - | `STACK` | none | [115](../rules/115-targets.md) | new |
| `HIDE_ANSWER` | 0xBE | `dst` the answer, then 0 | `obj` the seat asked | - | `LINK` | `LinkSet` | [101](../rules/100-105-general.md) | new |
| `REVEAL_ANSWERS` | 0xBF | `index` 0 show, 1 free | - | - | `LINK` | `LinkSet`, `LinkClear` | [101](../rules/100-105-general.md) | new |
| `PERMIT` | 0xC0 | `obj` a card in exile or a graveyard | `obj` the seat | `index` the routine's permission (`Program::permit_made`) | `LINK`, `ZONE`, `TURN` | `LinkSet` | [600](../rules/600-601-casting.md) | new |
| `KEYWORDS_OF` | 0xC1 | `dst` and the next register | `set` the objects | `index` the first operand of the `ADD_EFFECT` that gives them | `ZONE`, `CHARS_ABILITIES` | none | [613](../rules/613-layers.md) | new |

</details>

```mermaid
xychart-beta
  title "Ops per op group"
  x-axis ["control", "register", "query", "choice", "zone", "status", "amount", "effect", "turn", "overflow"]
  y-axis "ops" 0 --> 39
  bar [13, 16, 16, 10, 32, 12, 14, 15, 14, 39]
```

181 ops, against the 120 target of the vocabulary chart below. Every op that
emits an event may suspend, because `act` can push a `Replace` frame
([07](07-replacement.md)); the choice ops suspend on their `Choose` frame.

**Semantics the table cannot show.**

- `RET` ends a routine with result 0; `RETURN` ends it with its operand. A
  predicate routine matches when its result is nonzero.
- `MODE` and `TARGET_SHARE` read the resolving stack object (`ctx.self`)'s
  choice pool run ([05](05-cast-resolve.md)): `MODE` its mode word, bit m set
  for each chosen mode m (601.2b), 0 for a spell with no modes; `TARGET_SHARE`
  target i's announced share of a divided effect (601.2d), 0 when it divides
  nothing. `RUN_SHARE` reads the share of the run-word pick that holds its object,
  the share kept at that pick's entry of the targets run (601.2d, 608.2b).
  The shares of one division are one batch, however a target is written and
  wherever in a list they stand (`gx-compile::routine::divided`, 608.2f).
- `CALL` runs a predicate routine (flag `predicate`, [02-routine](#data)) with
  its own registers, `r0` set to the argument. Effect routines are never called:
  the compiler inlines them, so a suspended routine restarts at one pc.
- `FOR_EACH_OBJ` loads the first object the filter matches, in canonical order
  over the segments its zone bits name, or jumps to its exit when none does.
  `NEXT` reads the loop head's op, loads the next match and jumps back to the
  op after the head; past the last it falls through.
- `BATCH_OPEN` and `BATCH_CLOSE` bracket ops whose events happen at once
  ([D4](00-decisions.md), "destroy all", fight). Inside, ops propose; at the
  close `act` runs its four phases over the whole batch.
- `EVENT_LOAD` and `EVENT_STORE` read and edit the staged event of the
  `Replace` frame, so a replacement routine changes an amount or a destination
  in place ([07](07-replacement.md)).
- `TARGET` re-resolves target *i* and re-tests its filter (CR 608.2b); an
  illegal target leaves the register dead, and every op that reads a dead
  register skips.
- Ops that move cards to a zone always use the owner's zone (CR 400.3), so
  `MOVE` needs no seat; `PUT_ONTO_BATTLEFIELD` names the controller. Its flags
  (`put_flag`) hold, from bit 7, whether the card enters face down (CR 708.3) and, in
  bits 8 to 11, the face-down profile the effect lists.
- `MOVE_COUNTERS` moves counters of kind `c & 0xff` from `a` to `b` in one event
  batch (CR 122.5): high byte `c >> 8` caps how many move (`0` = every counter of
  that kind, `1..=0xEF` = up to that many, `0xF0 + r` (`COUNT_IN`) = as many as register r
  holds, none for 0), doing nothing if either object is
  gone, if they are the same object, or if `a` has none of that kind.
- The counter operand of `ADD_COUNTERS`, `REMOVE_COUNTERS` and `MOVE_COUNTERS` (its low byte)
  is a counter id, or 0xF0 + r (`COUNTER_IN`): the id that register r holds, picked by
  `CHOOSE_VALUE` (CR 608.2d). A register of 0 names no kind and the op does nothing. No counter
  id reaches 0xF0.
- Numbers of counters chosen for several objects wait in set registers until all are known, and then one
  batch puts on or moves them all (CR 608.2d, 608.2f): set `k` holds the objects whose number has bit `k`,
  so six sets keep 0 to 63 for each object and five keep 0 to 31. A larger number to choose is a counted
  stall, `chosen-number` (`gx-compile::routine::counters_on::shared`).
- Each draw is its own event batch (CR 121.2), so `DRAW`, and a `MOVE` that
  shuffles into a library, never sit inside `BATCH_OPEN`; batches do not nest
  ([03](03-events-journal.md)).

**Names folded into the catalogue.** One word per concept (D13): these names
appear elsewhere and mean a catalogue op.

| Name used | Where | Catalogue op | Why |
|---|---|---|---|
| `COPY_SPELL` | [702-b-triggers](../rules/702-b-triggers.md) | `COPY_STACK_OBJECT` | one op copies a spell or an ability (CR 707.10) |
| `ATTACH` (as an op) | [702-b-triggers](../rules/702-b-triggers.md) | `ATTACH_TO` | `ATTACH` is a store facet |
| `GRANT_BLESSING` | [702-b-state](../rules/702-b-state.md) | `DESIGNATE` with the city's blessing designation | a blessing is a designation (CR 702.131) |
| `ENCODE` | [702-b-zones](../rules/702-b-zones.md) | `MOVE`, then `ADD_EFFECT` | the trigger is granted for as long as the card stays in exile (`ce::dur::WHILE_IN_EXILE`, CR 702.99c); no link record |
| "the destroy op", "block-propagation op" | [702-a-static](../rules/702-a-static.md), [702-a-combat-damage](../rules/702-a-combat-damage.md) | `DESTROY`; a `control::combat` step | prose, not names |

**`ADD_EFFECT` operands (built, w7-effect).** `effect` is an immediate: bits 0
to 7 the first part in the running routine's part list, bits 8 to 11 a set
register plus one (0: the scope is the `obj` operand), bit 12 a live scope
(`LIVE_SCOPE`: no locked set and no object, the record's scope is none and its
part's filter, the five tests of `ce::part::Filter`, is read at each walk; a
rules-only effect over a live set, 611.2c). `index` is a `ce::dur`
code. The op emits one `CeAdd`; the control change follows from layer 2
([06 "Records from a resolution"](06-layers.md#records-from-a-resolution)).
`SET_FILTER` is still planned: a routine fills the set with `FOR_EACH_OBJ` and
`SET_ADD`.

### Planned ops

These rows are designed, not built: `gx-prog::op` has none of them (checked 2026-12-22), so they sit
outside the parsed catalogue and move into it, with the bar chart, when their
code lands ([Code impact](#code-impact)). Opcodes come from each op group's free
codes first, then 0xA0 (the catalogue's rule above). Operand slot **`set`** is
new: an immediate set register index, 0 to 5, written `s0` to `s5`.

<details>
<summary>Full numbers: planned ops, 3 rows</summary>

| Op | Code | a | b | c | Reads | Emits | Owner | Named |
|---|---|---|---|---|---|---|---|---|
| `FOR_EACH_MASK` | 0x0D | `dst` seat | `val` seat mask | `pc` exit | `SEAT_STATUS`, `TURN` | none | [02](#set-registers) | new |
| `SET_FILTER` | 0x2F | `set` written | `set` source, or `#all` for every object | `filter` | `ZONE`, `ORDER` | `FrameSet` | [02](#set-registers) | new |
| `CREATE_TOKENS` | none reserved | `set` written | `card` | `val` count | `ZONE` | `ZoneMove` | [111](../rules/109-111-objects-permanents-tokens.md) | new |

</details>

![Ops per op group, planned against built; effect, turn and overflow grew most.](img/02-ops-plan-built.svg)

Hollow dots are the design-time plan (127 ops); filled dots are the op table, 163 ops, counted by `group_chart_counts_the_table` at bbcd2ec47. The table holds 170 ops at dbcbf1548a; the figure is not redrawn. The older note that the table held 120 ops is out of date: effect, turn and overflow grew past the plan.

**Planned semantics.**

- The set-producing ops (`MOVE_SET`, `CREATE_TOKENS`, `TAKE_TOP`,
  `CHOOSE_OBJS`, `SET_FILTER`) write their result into their `set` operand by
  the [collect rule](#set-registers); `MOVE_SET` runs one event batch, so "destroy
  all" stays simultaneous (608.2c, D4). Single-object effects on a set (tap,
  counters, damage) are a `FOR_EACH_IN` loop inside `BATCH_OPEN` and
  `BATCH_CLOSE`.
- `CHOOSE_OBJS` pushes `Choose` with kind objects; each pick sets one bit in the
  destination set (`reg` 8 + i), `DONE` is offered once `min` picks are made,
  and an already picked object is not offered again ([04](04-control-stack.md#algorithms)).
  Bounds above 255 clamp to 255, which no measured card reaches.
- A vote for words is no op of its own (701.38a). The front end gives each word a bound number, 0
  before a `FOR_EACH_SEAT` from the controller, and each voter's choice among the words adds one to
  its number; "the most votes" compares the numbers. A secret vote for a
  word or a player keeps each answer hidden instead (`HIDE_ANSWER`), a word as its number from 1 and
  a player as the bit of the seat, and counts them after the reveal. Not read: an open vote for a
  player, a secret one for an object (701.38b), a tie among three words.
- "Each player other than that one creates" has no op either: that player is kept
  (`Effect::KeepPlayer`), and a loop over every seat makes the tokens of each one who is not
  (`Cond::Kept`), in one batch (608.2h, 101.4). "You and that player each create" is two creations
  in one batch, compiled only when the two can't be one player: a target opponent, or one the
  controller chose among their opponents (111.2, 608.2d).
- The kept players answer three more questions with no op of their own. "Each player who didn't": a
  seat that takes no way out of `If` not paid is kept, in the one register the later step reads, and
  no round of its own is made (608.2h, 101.4). "If that player is you" and "is your opponent": you
  alone are kept first, and the player is asked of that set (102.2, 109.5). "If you're the defending
  player" on an attack: a row test of the source's controller against the player the event's attacker
  attacks (`Cond::OnEvent`, which `trigger::cond` fills from the event's object), and the kept set
  again as the ability resolves (508.5, 603.4).
- "Sacrifices N" by each player a condition holds for is `players::gather`'s own round: the seats are
  asked in turn order and all that was chosen is sacrificed at once (101.4). "Damage to that player
  and each creature they control" is one batch over the seats, with the objects' controller bound to
  the seat of the round (`bound_count`).
- `Expr::Speed(p)` is `GET v, seat, #SPEED`, 0 for a player who has none (702.179f).
- "Flip a coin for each opponent; for each flip you win ..., for each flip you lose ..." is three loops
  over the same players: the first flips and keeps the players of the flips won, the second acts for
  them and the third for the others (`Cond::Not(Kept)`), so no flip has its effect before the last
  coin is flipped (608.2c, 705.2) and the damage is one event (101.4).
- A "you may choose new targets" asks no yes or no: each target can be left as it is (CR 115.7d), and a spell
  without a target leaves nothing to ask (CR 608.2d).
- `CHANGE_TARGETS` is built for one mode, change the targets (115.7a), as 0x5B of the
  catalogue. The full design has more modes: change the targets (115.7a), change a target (115.7b),
  change any targets (115.7c), choose new targets (115.7d, 707.10c), and a fixed
  new target (707.10e). It pushes `Choose` with kind targets, one decision per
  target index, tests only the final set (115.7e), and writes each kept change to
  the targets pool by a `StackWord` event; the division shares keep their target
  index, so they never move (115.7f).
- `CAST` pushes a `Cast` frame above the `Resolve` frame for one candidate at a
  time ([05](05-cast-resolve.md#algorithms)); with flag `may` or several
  candidates it first pushes `Choose` (pick one, or `DONE`). The cast card leaves
  the candidate set by the collect rule's sweep; the op restarts until it is
  done, so several spells go in the caster's order (608.2g).

### Event and object operands

A routine names its trigger's event ("that creature", "that player", "the damage
dealt"), objects an earlier instruction moved ("the card exiled this way") and their
properties ("its power"). Three operand kinds serve all of them: the trigger's
**event words**, **receipts** in registers and set registers, and `GET` with a
last-known fallback. Across all 117 lists (measured at 6ab5603cb), event references appear on 1,028 cards
(the last blocker of 46) and object properties on 556 (the last blocker of 31).
Nothing is added to the store, the frames or the event kinds (D2).

![Event data flows from the trigger batch to the stack object to ctx at resolution, where GET reads chars or a held LKI row.](img/02-event-receipts.svg)

The event words travel with the ability object from its pending row (CR 603.2,
603.3a). Receipts are what the op catalogue already writes: a zone op's new ObjRef
in its register, a set op's collect register ([Set registers](#set-registers)).
`GET` reads `chars` while the object is live and its LKI row when it has gone
(608.2h, 113.7a).

<details>
<summary>Full numbers: every kind and its operand, 12 rows</summary>

| IR kind (cards in the 117 lists) | Means | Operand | Read as | CR |
|---|---|---|---|---|
| `ObjectRef::EventSubject` (257) | the event's object: it died, entered, attacked, became tapped, was cast | `ctx.event_a` | any `obj` operand; a gone object makes the op skip, `GET` reads its LKI | 603.2, 603.10a |
| `PlayerRef::EventSubject` (145) | the event's player | `ctx.event_b` | any seat operand | 603.2 |
| `Expr::EventAmount` (120) | the event's number: damage, life, counters | `ctx.event_n` | any `val` operand | 603.2, 120.3 |
| `ObjectRef::EventDestination` (62) | the new object the subject became | `FOLLOW rD, #65535` (`FOLLOW_SUBJECT`: no register or slot holds the subject) | the resolving trigger's subject LKI `new_ref`, while that object is in its public zone; dead past a hidden zone, a token, a second move, outside a trigger or in a batch of several subjects | 400.7e, 603.6e |
| `ObjectRef::EventStackObject` (18) | the spell a cast trigger heard | `ctx.event_a` (the cast spell is the subject) | other events refuse `shape:event stack object` | 603.2 |
| `ObjectRef::Result` (162) | one object an earlier instruction made or moved | the register the op wrote | After: the op's write-back; Before: read-ahead (below) | 608.2c, 400.7j |
| `ObjectSet::Transition` (298) | the objects an earlier instruction moved | the op's collect register | After: its members; Before: the same bits, for membership and counts | 608.2c, 400.7j |
| `ObjectSet::Observed` (161) | the objects an earlier instruction looked at or revealed | the set the op wrote | `FOR_EACH_IN`, `COUNT_SET`, `SET_OP` | 608.2c |
| `ObjectRef::Query` (124) | the one member of a set | `FOR_EACH_IN rD, sK, exit` with no `NEXT` | a cost's objects refuse `shape:cost object` | 608.2c |
| `ObjectPhase::After` (316), `Before` (186) | which object a receipt names | as `Result` and `Transition` | [Before and after](#before-and-after) | 603.10, 608.2h |
| `Expr::ObjectProperty` (233), `Information::CurrentOrLastKnown` (333) | a property, current or last known | `GET rD, obj, prop` | live `chars`, else a held LKI row | 608.2h, 113.7a |
| `EffectEvaluation::LiveObjects` (233) | a resolution effect whose objects are found while it lasts | `ADD_EFFECT` unlocked | the record's filter, tested at each layer walk | 611.2c |

</details>

<details>
<summary>Full numbers: decisions, 5 rows</summary>

| Question | Chosen | Alternatives | Why |
|---|---|---|---|
| where a trigger's event values wait on the stack | the ability object: its event group (08) for the object, the facts word's `REF_SEAT` for the seat, its second counter cell for the amount, all written by `TriggerPut` | keep the pending row until the ability leaves the stack; a new store pool of event records | 0 new bytes, against 3,864 B (the pending area doubled: 40 waiting and 40 on the stack a seat) or 1,920 B (12 B for each of 160 stack objects); an ability object never has counters, and the cells reset with the slot (D20), as `cast_x` already holds the subject's LKI row (08) |
| how a routine reads them | context slots 4 to 6, filled at each `Resolve` entry | `EVENT_LOAD` indices into a register | an operand reads a context slot with no op; `EVENT_LOAD` stays the `Replace` frame's (07), whose event can still change |
| a Before read of one object | read-ahead: the compiler places the read before the moving op | an LKI row per moved object, held by the `Resolve` frame | exact (D4's phase 2 copies LKI from the same pre-batch `chars`) and free at run time; a hold costs a row, a reference and a lookup per read |
| current or last known | `GET` reads the live object, then the LKI rows the resolving object holds | an LKI row for every object a routine names | 608.2h asks for current information first; two compares find a held row |
| a source or subject that leaves while the ability waits | a holder capture at its `ZoneMove`, only for objects with the `WANTS_LKI` bit | capture at activation or trigger time, always | 113.7a reads the source when the ability resolves; abilities that never read it pay nothing |

</details>

**Event words.** Observe already writes the pending row's `subject` and `amount`;
it adds the event's seat as seat + 1 in reserve bits 0 to 3 (0: none). `TriggerPut`'s
fold, which already hands the row's LKI rows to the ability object (08), puts `amount`
into `counters[1]` and the seat into the facts word (`REF_SEAT`). The subject is not
copied: an ability whose routine reads its object holds it as its event group (08,
"Event group"). `counters[0]` and `counters[2]` stay 0. The `Resolve` handler fills
the context slots from them at every entry, as it fills `ctx.x` from `cast_x`.

![Pending row fields carried through the ability object slot into the Resolve entry.](img/02-pending-row-fields.svg)

A spell or an activated ability gets `ctx.event_a` 0 (no object resolves), `ctx.event_b`
0xFF (past every seat, so seat ops skip) and `ctx.event_n` 0. A look-back trigger's
subject is the old object (603.10a): it never resolves, and `GET` and `FOLLOW` read the
LKI row phase 2 copied. No rule or card puts a counter on an ability on the stack, so
the `AddCounters` fold refuses one.

<details>
<summary>Full numbers: event words per kind, 9 rows</summary>

| Event kind (03) | `subject` | seat | `amount` |
|---|---|---|---|
| `ZoneMove` | `a`, the object that moved (old for a look-back entry) | none | 0 |
| `Tap`, `DeclareBlocker` | `a`, the tapped object or the blocker | none | 0 |
| `DeclareAttacker` | `a`, the attacker | the attacked seat, or the attacked permanent's controller | 0 |
| `CastCommitted` | `a`, the spell (also `EventStackObject`) | its caster | 0 |
| `DamageDealt` | the source or the recipient object, as the row's `DamageSubject` says (w11-dmgtrig) | the recipient, when a player | `c`, the damage |
| `GainLife`, `LoseLife` | none | the seat | `b`, the life |
| `Draw` | `a`, the card drawn | the seat | 0 |
| `AddCounters` | `a`, when an object | the seat, when a player | `c >> 8`, the count |
| `StepBegin` | none | the active seat | 0 |

</details>

<a id="before-and-after"></a>**Before and after, and last-known information**
(CR 603.10, 608.2h, 113.7a). After is the object a move made; Before is the object as
it was. Last-known information covers the object that is gone when the routine reads it.

![How a held LKI row is made: trigger batch copy or holder capture, then read at resolution when the object is not live.](img/02-lki-hold.svg)

- **After** (316): a zone op writes the new ObjRef back into its register, `CREATE_TOKEN`
  writes `dst`, a set op collects ([Set registers](#set-registers)); the rest of the
  effect finds them (400.7j).
- **Before** (186), one object: "its power", "its controller", "if it was a
  creature". The compiler emits the `GET` or `TEST` just before the moving op, into a
  register. This is exact: D4's phase 2 copies LKI from the same pre-batch `chars`, and no
  event happens between the read and the op's batch, whose replacement phase writes
  nothing.
- **Before, a set**: membership and counts read the op's collect register, since a moved
  object keeps its slot ("the number destroyed this way" is `COUNT_SET` after the op). A
  property of each member refuses `shape:before set property` and is counted.
- **Current or last known**: `GET` reads the live object first (it resolves, so it is the
  object the routine named, 400.7). Then it compares the operand with the `old` of the two
  LKI rows the resolving object holds and reads that row's `chars_copy`; otherwise the
  register is dead (608.2b).

**What `GET` serves.** Power, toughness and mana value cover 1,183 of the 1,242
`Expr::ObjectProperty` uses in the pinned face release (34,855 names, this design's
census), all of them current or last known.

![Share of Expr::ObjectProperty uses by property.](img/02-objectproperty.svg)

From a live object `GET` keeps today's `prop` codes: `POWER`, `TOUGHNESS`, `MANA_VALUE`,
`CONTROLLER` (layer 2) and `OWNER`, `LIFE` of a seat (w10-arith), and a spell or
permanent's kick status `KICKS` (7), `KICK_0` (8) and `KICK_1` (9) read from `cast_flags`
bits 0 to 9 (CR 702.33d to 702.33f). From an LKI row it
reads power, toughness and mana value from `chars_copy`, the controller from the record's
pre-batch controller and the owner from its owner. Any other property refuses
`shape:property <name>`; an LKI record holds no counters (122.2), so "the counters it had"
refuses `shape:last-known counters`.

**Holders.** A resolution reads only the LKI rows its stack object holds, so a lookup is
two compares and never a scan of the table.

| Holder | Field | Captured | Built |
|---|---|---|---|
| a triggered ability's subject | `cast_x`, row + 1 | in the trigger's batch (look-back), or when it leaves later | look-back built (08); later: new |
| a triggered ability's source | `cast_flags` bits 0 to 12, row + 1 | in the trigger's batch, or when it leaves later | in the batch built; later: new |
| an activated ability's source | `cast_flags` bits 0 to 12, row + 1 | when it leaves after 602.2a, a sacrifice cost included | new |
| an activated ability's cost-tapped object | `pile` bits 0 to 12, row + 1 | when it leaves the battlefield while the ability waits (`SourceLki` cause bit 1; owner decision 12-15) | built: `act::lki`, `pop_stack` releases; `CopyStack` takes one more |
| a spell | none | a spell's source is the spell | none |

**The host of an ability's source** (CR 301.5, 303.4, 608.2h; built, #6750) takes the
ability's second row when it leaves the battlefield while the ability waits (`SourceLki`
cause bit 2): `pile` of an activated ability, `cast_x` of a triggered one, with `pile`
bit 13 (`HOST_ROW`) set. It is not held when that place already has a paid object's or a
subject's row, nor for an activated ability with a choice word, whose cost may name an
object. `filter_cx::host` reads it; `pop_stack` and `CopyStack` count it with the rest.

**Holder capture** (new). When a battlefield object leaves while an ability object names
it as `stack_source` or as its event subject and holds no row for it, phase 2 copies its
pre-batch `chars` and the `ZoneMove` fold gives that object a reference. Only ability
objects with the `WANTS_LKI` bit (`cast_flags` bit 13, set by `PushAbility` when the
routine reads its source or subject) are tested, so an empty stack costs one length test.
Rows are shared by equal image (01), and 01's ledger already counts six stack objects a
seat whose source has left ([bookkeeping worst cases](01-store-identity-zones.md#bookkeeping-worst-cases)).

**Live objects** (611.2c). `ADD_EFFECT` with a filter scope makes an unlocked
`CeRecord` (`flags` locked clear, `scope` none) whose part filter the layer walk tests at
each refresh, as for a static ability. Only parts that change no characteristic read
their objects live; a part that changes characteristics keeps a locked set, as 611.2c
says, whatever the reading.

**Cost.** Zero new bytes per pending trigger (one reserve byte), per stack object (8 of
its 12 counter-cell bytes) and per resolution (context slots are rebuilt at each entry).
A live `GET` runs exactly as today; only the dead path and the holder capture add work.

<details>
<summary>Full numbers: cost per path, 6 rows</summary>

| Path | Bytes | Instructions | Who pays |
|---|---|---|---|
| observe: event seat | 0 (reserve byte 0) | one byte store in `trigger::record` | every pend |
| `TriggerPut`: event words | 0 (counter cells) | one 8-byte slot save and write, a `COUNTERS` dirty bit on the ability object | every put |
| `Resolve` entry | 0 | two 4-byte slot loads, three context stores, two LKI row ids | triggered abilities only |
| `GET` of a gone object | 0 | two compares and one 48-byte read | the dead path only |
| holder capture | 0 (01's LKI row) | a stack length test per battlefield departure; one compare per `WANTS_LKI` object | a stack holding such an object |
| read-ahead | one register per Before value | the `GET` or `TEST` the routine needs anyway | compile time |

</details>

Recovering it (the review-perf clause), most instructions saved first:

1. Read-ahead instead of held LKI for every Before read: no row, no reference count and
   no lookup at run time (chosen).
2. A routine flag `reads_event` (02-routine `flags`, a free bit) so the `Resolve` entry
   skips the loads for a triggered ability that never reads its event; a layout bit.
3. A store-header count of `WANTS_LKI` stack objects (a header reserve byte) so a
   departure with none tests one byte instead of the stack segment; a layout byte.
4. `COUNTERS` readers that test the zone first (layer 7c, `sba_cand`) so the ability
   object's dirty bit refreshes nothing; no layout change.

**Invariants and verify.**

- An ability object's counter cells are zero unless it is a triggered ability object;
  then cells 0 and 2 are zero and cell 1's bits 16 to 31 are zero.
- Every LKI row an ability object holds has `old` equal to its event subject or its
  `stack_source`; D17's count check (holders equal references) covers activated holders.
- `gx-compile` asserts that no op that emits sits between a read-ahead and its moving op.
- `GET` reads an LKI row only for an operand that does not resolve (608.2h).
- Fork, undo and the L1 blob carry the event words as slot, facts and pool bytes; canonical
  order rewrites the event group's entries of `store.targets`, as it does every object
  reference there ([12](12-state-blob.md)).

<details>
<summary>Full numbers: failure modes, 10 rows</summary>

| Case | CR | Handling |
|---|---|---|
| the subject left and came back | 400.7 | a new object: `ctx.event_a` does not resolve, ops skip, `GET` reads the held LKI row |
| the destination is a hidden zone | 400.7e | `FOLLOW` leaves `dst` dead |
| the new object moved again | 400.7 | its `new_ref` no longer resolves: dead |
| the event's player left the game | 800.4a | the seat is out of the game, so seat ops skip |
| a copy of the triggered ability | 707.10 | `COPY_STACK_OBJECT` copies the counter cells and takes a reference on each held LKI row |
| an amount past 65,535 | 107.1 | saturates, as the pending row does (08) |
| the LKI table is full at a holder capture | 608.2h | capacity stall, counted (D17) |
| a Before property of each member of a set | 608.2h | refused at compile, `shape:before set property` |
| a counter put on an ability object | 122.1 | the `AddCounters` fold refuses it |
| the counters of a gone object | 122.2 | refused at compile, `shape:last-known counters` |

</details>

**Not designed here.** The objects a cost paid ("the sacrificed creature", about 210 names use
`Query` over `CostObjects` in the pinned release) refuse `shape:cost object`: the
`Activate` frame would record the paid object in the choice pool and the ability would
hold its LKI. `EventOther` and `EventOtherPlayer` (31 names) wait for `counters[2]`.
"Exiled with" sets are linked-ability records (607), another family.

<details>
<summary>Full numbers: protected changes this design needs, 9 rows</summary>

| File | Change | Class |
|---|---|---|
| `crates/gx-ir/src/refs.rs` (new) | `Phase { Before, After }` | IR enum |
| `crates/gx-ir/src/filter.rs` | `ObjRef::{Event, EventNew, Receipt(u8, Phase), Only(u8)}`; `PlayerRef::Event`; `ObjSet::Receipt(u8, Phase)` | IR enum |
| `crates/gx-ir/src/value.rs` | `Value::{Event, Property(Prop, ObjRef)}` | IR enum |
| `crates/gx-ir/src/continuous.rs` | `Continuous.live: bool` (611.2c) | IR field |
| `docs/hld/layouts/08-pending.toml` | reserve byte 0 becomes `seat`, seat + 1 (0 none); reserve 4 to 3 B | additive reserve byte |
| `docs/hld/layouts/slot.toml` | notes: on a triggered ability object `counters[1]` the event's amount, `counters[0]` and `counters[2]` 0; `cast_flags` bits 0 to 12 hold an activated ability's source LKI row too, bit 13 `WANTS_LKI` | field meaning by object kind |
| `docs/hld/layouts/02-routine.toml` | `flags` bits 3 `reads_event`, 4 `reads_source` | additive layout bits |
| `docs/hld/spec/events.toml` | `TriggerPut` and `CopyStack` also write `COUNTERS` (the event words); `PushAbility` flag 4 `WANTS_LKI`; `ZoneMove`'s `MOVE` set already holds `LKI` and `STACK` for the holder capture | write-sets and a flag bit |
| `docs/hld/layouts/12-blob-stack.toml` | on a triggered ability, `paid` holds the subject's CIx (low 16 bits), `x` the amount and `reserve` the seat + 1 | field meaning by kind |

</details>

### Code impact

Every change is additive (D23, D24): no record shrinks, no opcode or event kind
moves, and a routine with no set register runs exactly as today. Rows in the
order an implementing agent meets them; w4-cast needs the rows marked **cast**.

<details>
<summary>Code impact by crate and file: 16 rows</summary>

| Crate | File | Change | Needed by |
|---|---|---|---|
| `gx-core` | `src/control/mod.rs` | `frame_size(Resolve, s, k)`: 56 when k = 0, else 64 + k x s/8 (k is already a parameter, used by `Replace`) | **cast** |
| `gx-core` | `src/control/priority.rs` | the `Resolve` push sizes the body from the routine's k and zeroes the tail | **cast** |
| `gx-core` | `src/control/cast.rs`, `src/control/resolve.rs` (stubs today) | a `Cast` frame whose `below` is a `Resolve` frame: no 601.3 timing test, `CastCommitted` pops back to `Resolve` with no `PriorityTo` (608.2g); stage 3 divides (601.2d) | **cast** |
| `gx-core` | `src/control/choose.rs` | `deliver` to `reg` 8 + i sets a bit; kind targets; never offer a picked object | **cast** (targets), sets |
| `gx-core` | `src/exec.rs` | `Regs` gains a borrowed view of the set tail; the 16 planned ops; the collect byte around a set op's `act` | sets |
| `gx-core` | `src/act.rs` | `MOVE_SET` and `CREATE_TOKENS` stage one batch from a set; `LibraryOrder` and `Chance` for positions 3 and 4 | sets |
| `gx-core` | `src/verify.rs` | every set bit names a slot in a zone; the tail is zero when no op collects; recompute a set from the batch and compare | sets |
| `gx-state` | `src/store.rs` (the folds of `ZoneMove`, `Draw`, `Shuffle`, `PushSpell`, `PushAbility`, `PopStack`) | the sweep: find the innermost `Resolve` tail, clear or collect the slot's bit; the same place that clears locked-set bits (06) | sets, **cast** (the cast card leaves its set) |
| `gx-state` | `src/journal.rs` | nothing new: a sweep write below an open mark's `used` saves its prior word by the existing frame-write rule; `verify`'s "bytes below the marking frame do not change" check exempts swept tail words | **cast** |
| `gx-state` | `docs/hld/spec/events.toml`, `tools/gen/events.py` output | event `StackWord` (kind 64), built: a stack object, b value, c pool (targets or choices) and index; for 601.2b, 601.2c, 601.2d, 115.7 and 707.10c alike | **cast** |
| `gx-prog` | `src/op.rs`, `src/op/enc.rs`, `src/op/text.rs` | the 16 opcodes, slot `set`, text `s0` to `s5`; `FREE` starts at 0xA3 | sets |
| `gx-prog` | `tests/op_catalogue.rs`, `tests/op_golden.rs` | the planned rows move into the parsed catalogue and the bar chart; golden opcodes appended | sets |
| `gx-prog` | `src/card.rs` | the routine's `regs` byte: high nibble k, load check k at most 6 | sets |
| `gx-compile` | routine compile | set registers allocated by liveness like scalar ones; more than 6 live refuses, kind `sets` | front end |
| `gx-front` | `ogram` lowering | `ObjectSet::Selected`, `Take`, `Observed`, `Created`, `Union`, `Difference`, `Recorded`, `EarlierObjects::*` to set registers; `TargetSpec.distribute` to stage 3 | front end |
| `gx-blob` | L1 export and import | a `Resolve` tail as k CIx bitsets; a tally register as rows with CIx option codes | blob |

</details>

**Wave 11 lowering families: 9 more, 17 in all.** Every hook a family needs is cut once, as a stub that changes nothing, so a
family edits only its own files. The hooks are the same shape as wave 10's: a front hook that returns
`None` (today's refusal stays), a placeholder IR type, a compile hook that refuses by `engine:<family>`
or adds nothing, a defaulted `Program` method, and an engine hook that is false, zero or nothing.

<details>
<summary>Full numbers: the nine wave 11 families and where each hooks in</summary>

| Family | Front hook (`gx-front` `lower/`) | IR placeholder (`gx-ir`) | Compile (`gx-compile`) | Program and engine (`gx-prog`, `gx-view`, `gx-bench`, `gx-core`) |
|---|---|---|---|---|
| `cycling` | `cycling::ability`, at the `Scoped` arm | `Ability::Scoped` | `cycling::row`; `AbilityRow.zone` | `Ability.zone`, `has_hand_abilities`, `hand_abilities`; `activate/hand.rs` |
| `cda` | `cda::change`, before a change refuses | `Change::Cda` | `cda::part` | `has_cda`, `cda`; `chars/cda.rs` at layers 4, 5, 7a |
| `pay` | `pay::takes`, `effect`, `cond` | `Effect::Pay`, `Cond::Paid` | `routine/pay.rs`; `Row.cost_rows` | `cost_ability`; `exec/pay.rs`, Choose kind `PAY`, `COST_ONLY` |
| `casting` | `casting::ability`, at `Casting`, `CostBranch` | `Ability::Casting` (its `Casting` variants since appended: `Kicker`, `KickerCost` (IR 42: an additional kicker cost with a part that is not mana, CR 702.33a, 118.3, every part paid while casting, CR 601.2h; no lowering yet, so such kickers still refuse `engine:mechanic Kicker`), `ReduceByPower`, `Multikicker`, `FromGraveyardWhileControl`, `Convoke`, `Improvise`, `Delve`; `Kicker`, `Multikicker`, `Convoke`, `Improvise` and `Delve` lowered by `mech.rs`) | `casting::row`; `Row.casting` | `has_casting`, `casting`; `cast/origin.rs`, `cast/convoke.rs` |
| `players` | `players::instruction`, `player`; `players::chosen::rest`, before an instruction that chooses a player | `Effect::ForEachPlayer`, `PlayerRef::Bound`, `KeywordAct::ChosePlayer` (`only`: a condition on each player beside the set, "with the most life or tied for most life") | `routine/players.rs`, `routine/pick_player.rs` | none |
| `mana` | `mana::production`, `restriction` (`mana::only`) | `Effect::AddManaMore` and its `mana::Only` | `routine/mana.rs`, `routine/mana/class.rs` | `has_restricted_mana`; `exec/mana.rs`, `control/admit.rs` |
| `dmgtrig` | `dmgtrig::event` | `TriggerEvent::Damage` | `dmgtrig::row`; `On::Damage` | `trigger/dmgtrig.rs` |
| `discard` | `discard::effect`, `event`, `own_scope` | `Effect::Discard`, `TriggerEvent::Discarded` | `routine/discard.rs`, `discard::row`; `On::Discard` | `exec/discard.rs` |
| `rule` | `rule::change`, before a change refuses | `Change::Rule` | `rule::part` | `has_rules`; `ce/rules.rs`, `combat/rule.rs` |

</details>

### Keyword actions (CR 701)

Each CR 701 keyword action is one op, a routine of ops, a frame, or a cost leg.
The rule map rows stay in the 701 rules docs; this table only names the ops.

<details>
<summary>Every CR 701 keyword action and what it lowers to: 30 rows</summary>

| CR 701 | Action | Lowers to |
|---|---|---|
| 701.3 | attach, unattach | `ATTACH_TO`, `UNATTACH` |
| 701.6 | counter | `COUNTER` |
| 701.7 | create a token | `CREATE_TOKEN` |
| 701.8 | destroy | `DESTROY` |
| 701.9 | discard | `DISCARD seat, n, #0` for a player (the discarding player picks `min(n, hand)` cards through a `HAND` `Choose` frame, or the whole hand goes with no choice); `DISCARD o, #0, #0` for one card; `#1` is every player and `#2` every opponent; at random is the same op with 4 added to its flag: one `Chance` row (`Purpose::Pick`) for each card, among those left in that hand, in turn order (101.4), nothing drawn when the whole hand goes, and one batch |
| 701.10, 701.11 | double, triple | `GET`, `MUL`, then the op of the quantity |
| 701.12 | exchange | `EXCHANGE_CONTROL`, `EXCHANGE_LIFE`; zones as `MOVE` pairs in one event batch |
| 701.13 | exile | `EXILE` |
| 701.14 | fight | two `DEAL_DAMAGE` between `BATCH_OPEN` and `BATCH_CLOSE` |
| 701.15, 701.35, 701.43, 701.54, 701.64 | goad, detain, exert, the Ring tempts you, harness | `DESIGNATE` |
| 701.60 | suspect; its end | `ADD_EFFECT` of two parts marked suspect (menace, can't block) while the object stays on the battlefield, one record per object; `UNDESIGNATE o, OBJ_SUSPECT` |
| 701.17 | mill | `MILL` |
| 701.19 | regenerate | `ADD_EFFECT` of a regeneration shield |
| 701.20 | reveal | `REVEAL` |
| 701.21 | sacrifice | `SACRIFICE` |
| 701.22, 701.29 | scry, fateseal | `SCRY` |
| 701.23 | search | `SEARCH` |
| 701.24 | shuffle | `SHUFFLE` |
| 701.25 | surveil | `SURVEIL` |
| 701.26 | tap, untap | `TAP`, `UNTAP` |
| 701.27, 701.28 | transform, convert | `SET_FACE` |
| 701.40, 701.58 | manifest, cloak | `MANIFEST`; face up by `TURN_FACE_UP` |
| 701.42 | meld | `MELD` |
| 701.49 | venture | `VENTURE` ([Dungeons](#dungeons)) |
| 701.65 | airbend | `EXILE`, then `ADD_EFFECT` of a cast permission |
| 701.69 | heal | `REMOVE_DAMAGE` |
| 701.4, 701.16, 701.30, 701.34, 701.36, 701.37, 701.39, 701.41, 701.44, 701.46, 701.47, 701.48, 701.50, 701.53, 701.56, 701.57, 701.61, 701.62, 701.63, 701.66, 701.68, 701.70, 701.71 | behold, investigate, clash, proliferate, populate, monstrosity, bolster, support, explore, adapt, amass, learn, connive, incubate, time travel, discover, forage, manifest dread, endure, earthbend, blight, recruit, empower | a `gx-compile::keyword` routine of the ops above |
| 701.2, 701.5, 701.18, 701.55 | activate, cast, play, villainous choice | frames of [04](04-control-stack.md) and [05](05-cast-resolve.md); a cast or play during resolution is the `CAST` op, which pushes the `Cast` frame (608.2g) |
| 701.38 | vote | a `FOR_EACH_SEAT` from the controller whose choices add to one bound number a word ([Planned ops](#planned-ops)) |
| 701.59, 701.67 | collect evidence, waterbend | `PAY_COST` cost legs ([05](05-cast-resolve.md)) |
| 701.51, 701.52 | open an Attraction, roll to visit | `OPEN_ATTRACTION`, then `PUT_ONTO_BATTLEFIELD`; `ROLL`, then the act of a roll to visit |
| 701.31 | planeswalk, chaos ensues, roll the planar die | no op: no game is a Planechase game, so each lowers to no effect, a "you may" of nothing else is not asked, and a replacement of one is no ability (`gx-front::lower::keyword_act::planechase`) |
| 701.32, 701.33, 701.45 | set in motion, abandon, assemble | deferred blocks 0xD8 to 0xEF |

</details>

### Dungeons

A dungeon is a card of type Dungeon whose room graph is program data,
`Program::dungeons` (`gx-prog::dungeon`): per room, the mask of the later rooms its
arrows lead to (at most 16 rooms, 4 arrows), and whether a venture may begin it only by naming
it (`Dungeon::named`, CR 701.49d). `VENTURE seat, quality`: `quality` 0 offers the dungeons not
named, 1 only the named ones. A seat's marker is the seat facts `DUNGEON` (card id plus
one, 0 for none) and `ROOM`, written by `Designate`; the dungeon is a command-zone
object of its venturer (CR 309.2b), made as an emblem is, and no emblem.
A choice (a dungeon, an arrow) is asked only among two or more, through the `OPTION`
choice. A dungeon face's trigger `i` is room `i`'s ability (`Program::trigger`): phase 4
of a batch holding a `Designate` of `ROOM` pends it for the seat that moved, as a compiled
triggered ability with the dungeon object as its source (`gx-core::trigger::room`), only
where the dungeon functions (`gx-view::emblem::functions`, the command zone). A dungeon
on its bottom room with no ability of it pending or stacked is removed by 704.5t
(`gx-core::control::sba`, [09](09-sba.md)); a venture from the bottom room completes it as
well. Both add one to the seat fact `DUNGEONS_DONE`.

Actions with an opening hand (CR 103.6; `gx-front::lower::opening`): "you may begin the game with it
on the battlefield" and "you may reveal this card from your opening hand" are one `Triggered` ability of
`TriggerEvent::OpeningHand { reveal }`, compiled to a trigger row of `On::OpeningHand(0 | 1)` that no
event wakes: `control::game::opening` reads it. The body of the first is empty; that of the second is
what the reveal does at once, delayed triggers alone (`engine:opening hand body` for any other). A card
that acts with something else than itself stays refused as `Ability::OpeningHand`.

Real dungeon cards (`gx-front::lower::dungeon`, `gx-compile::dungeon`): a dungeon has no legality
in any tracked format, so the census pool never holds one; `lower::dungeon::cards` reads the
release's Dungeon faces and judges each as a face is judged. A dungeon whose room does not lower
is left out whole, named in `Dungeons::left_out` with the kinds that refused it. A room is a
`Triggered` ability of `TriggerEvent::Room { name, leads_to }` (a lane, `lanes/dungeon.rs`); the
compile gives the face one trigger row per room, in order, of `On::Room` (an inert row: the
engine pends a room's ability itself, above) and `Row::dungeon`, the mask of each room's arrows,
by room name. A face holds at most twelve rooms (`spell::MAX_TRIGGERS`, one trigger each: the
routine id of a trigger is `gx-bench::real::windows::trigger_routine`, eight to a row in the
trigger window and the rest in a second one), so the initiative's dungeon, which has ten, no
longer refuses for its count of rooms (`engine:triggers per face`); every arrow leads to a later room (`gx_prog::dungeon::Dungeon::new`); anything else refuses by
name. `RealBook::dungeons` lists the rows that hold a graph, the card id the row's. "Venture into
the dungeon" is `Effect::Venture(player)`, compiled to `VENTURE player, #0`. The release's flag for
a dungeon begun only by name (`Unique` of `VentureOnlyByName`) lowers to `Keyword::VentureOnlyByName`
(a face of the `double_faced_token` layout is judged when it is a dungeon) and compiles to
`Row::dungeon_named`; `RealBook::dungeons` does not read it yet (`gx-bench::real::rows_of::dungeons`
needs `.only_by_name()` for a row with `dungeon_named`, a protected file), so no real dungeon is
`named` in a program. The release's initiative dungeon is still left out whole: its last room reveals
cards from the top of the library and puts one onto the battlefield, a shape not lowered. The initiative's two
ventures (CR 727.2: at its holder's upkeep, and whenever a player takes it, including again, CR 727.5)
are one sourceless inherent ability, `INITIATIVE_VENTURE` (`gx-core::trigger::initiative`, routine
`VENTURE ctx.controller, #1`); a program with no named dungeon pends nothing. "Take the initiative"
is `Effect::TakeInitiative(player)`, compiled to `DESIGNATE player, #1, #0`. The completed-dungeon
conditions are a later part of #3495.

### Read-sets and write-sets

| Element | Reads (facets) | Writes (facets) |
|---|---|---|
| filter signature clause | chars fields of its bits (`CHARS_TYPES`, `CHARS_COLORS`, `CHARS_ABILITIES`, `CHARS_CONTROLLER`) and store facets (`CHARS_BASE` for the owner, `ZONE`, `TAPPED`, `PHASING`, `FACE_DOWN`, `COMBAT`) | none |
| filter context patch | `SRC_CONTROLLER`, `SRC_SELF` | none |
| residual atoms | chars fields `CHARS_PT`, `CHARS_SUBTYPES`, `CHARS_NAME`; store facets `COUNTERS`, `DAMAGE`, `ATTACH`, `HISTORY`, `STACK` (targets) as the atom needs | none |
| routine | `reads` and `chars_reads`: the union of its ops' reads | the union of the write-sets of the kinds in `events`; a layer part also `chars_writes` |
| compile and link | IR files | program bytes (build time only) |

### Incremental behaviour

![Memo entry states Clean, Stale and Gone and the events that move between them.](img/02-entry-clean-stale.svg)

An entry goes stale when `emit` writes a facet in its `self_reads` for that
object, when `derive` reports a change to a field in its `chars_reads`, or when
a facet in its `ctx_reads` gets a new generation. Filters are what views cache:
`trig_index`, `sba_cand` and `cast_cand` keep (filter, object) results and
refresh one only when its `self_reads` meet the object's dirty bits, its
`chars_reads` meet the slot's changed fields, or its `ctx_reads` meet the dirty
facet generations. The program itself never changes, so a filter's read-sets are
constants the views read once at game start.

### Cost and allocation

<details>
<summary>Full numbers: cost and allocation, 6 rows</summary>

| Work | Cost per transition |
|---|---|
| filter test, signature only | 1 load of 16 B, about 6 instructions per clause |
| register read of an ObjRef | 1 load of 4 B plus the resolve compare |
| filter test, residual | plus one routine run, usually 1 to 4 ops |
| op dispatch | 1 load of 8 B, one indirect branch |
| keyword | no run-time cost beyond the abilities and checks it expanded into |
| compile, link | none at run time; link of a 4-seat game is measured at G0 |

</details>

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

The tests that read the pinned release (the census floors, the real-card games
and sessions) find it through `gx_front::ogram::default_dir` in order:
`GX_ORACLE_DIR` when set (Cargo, developer shells and tools; never masked by
later fallbacks), else `GX_ORACLE_RUNFILE` resolved under `TEST_SRCDIR` (or
`RUNFILES_DIR`) and taken as its parent directory, else `.cards/oracle-grammar/`
at the workspace root. Under Bazel, the `oracle_grammar` repository rule
(`tools/build/oracle.bzl`, instantiated as `@oracle_grammar` in `MODULE.bazel`)
reads the pins from `tools/build/oracle_pins.txt`, a stamp derived from
`crates/gx-front/src/ogram.rs`, and watches only the stamp and the release
files (so editing a non-pin line of `ogram.rs` refetches nothing). It looks up
the release in order (`GX_ORACLE_DIR` via `--repo_env=GX_ORACLE_DIR=<abs>`, else
`$HOME/.cache/gaussian/oracle-grammar/<TAG>`), verifies
every pinned file's SHA-256 and the manifest/schema pins at fetch time (a
mismatch is a build error), and symlinks the release files into
`@oracle_grammar//:release` so a test's cache key holds the data. Tests declared
with `gx_tests(..., card_data = [...], oracle = ORACLE)` (the `ORACLE` struct
comes from `tools/build/card_data.bzl`, which is the only load that puts the
repository in a crate's analysis) receive `@oracle_grammar//:release`,
`GX_ORACLE_RUNFILE` and the `card-data` tag, so `--test_tag_filters=-card-data`
drops them at test-selection time. With `GX_ORACLE_REQUIRE` set to anything but
empty or `0` (via `--repo_env` in Bazel or in the test environment under Cargo),
a missing release fails with `ogram::ABSENT` instead of skipping; without it,
`@oracle_grammar//:release` is empty and card-data tests skip and say so.
Derived caches (`lowered-*.jsonl`, `lowered-*.idx`, `verdicts-*.tsv`) stay
beside the release for `GX_ORACLE_DIR` and the Cargo workspace path; when the
release comes from `GX_ORACLE_RUNFILE` (a read-only Bazel runfiles tree) and
`TEST_TMPDIR` is set, they are routed to `TEST_TMPDIR` for that test binary's
run. The crates whose tests read the release — `gx-front`, `gx-bench`, `gx-compile`,
`gx-server`, `gx-web`, `gx-policy` and `gx-encode` — declare their card-data
tests, and `tools/gate.sh` passes the release to the rule with
`--repo_env=GX_ORACLE_DIR=<abs>` and `--repo_env=GX_ORACLE_REQUIRE=1`, never to
the tests with `--test_env`; `gx-client` is the one crate still to migrate.

The census runs once per release and lowering, not once per test binary.
`gx-census --release DIR --out DIR` (`crates/gx-front/src/bin/gx-census.rs`)
lowers the whole pool (every snapshot card with a `legal`, `restricted` or
`banned` status in any of the seven tracked paper formats, `ogram::LEGALITY_FORMATS`,
per D23) and writes `lowered.jsonl`, `lowered.idx`, `verdicts.tsv`
and `key.txt` under fixed names (`gx_front::lower::census_out`), and the
`census_table` `genrule` (`tools/build/card_data.bzl`, defined only when the
release is present, and only in `gx-front`: every crate's tests point at
`//crates/gx-front:census_table`) runs it once per (release digest, `gx-front` sources):
Bazel keys the action on its inputs, which are the release's five files and the
census binary, so no key is made by hand and a changed lowering rebuilds the
table. A test named in `gx_tests(census_data = [...])` takes those four files as
data and `GX_CENSUS_RUNFILE` pointing at `key.txt`. The cache path prefers the
shared census when `key.txt` holds this lowering's `lower::cache::key`, so a
census made at another key is ignored and the test derives its own into
`TEST_TMPDIR` as before; under `GX_ORACLE_REQUIRE` a stale census panics naming
both keys, since a stale table under the gate is an error, not a silent
re-derive. Nothing writes into the shared census: its directory is read-only
runfiles, where the cache writes ignore their failure.

A release that is not the pin (release day and its rehearsal) runs through
`gx-census --unpinned --release DIR --out DIR`, with no source edit.
`Release::open_unpinned` (`ogram/unpinned.rs`; `pub`, called by nothing else)
checks the directory against its own `SHA256SUMS` (the manifest, faces and
source hashes, and that the manifest names the same ones) and the schema
version of the manifest and the schema file against `SCHEMA_VERSION`, and skips
the tag and hash pins; a different schema version needs the front end adapted
first. The binary prints `gx-census: UNPINNED release <tag>` on stderr and
writes `key.txt` as `UNPINNED <tag> <key>`, which is never a lowering's key, so
no reader takes the output for the shared census. `--pool-ids FILE` (one
Oracle id per line; only with `--unpinned`) names the pool, since a card before
its release is legal in no format and the legality rule would drop it. A named
pool's tables are held in the process memo under the directory and a digest of
its ids, and never read from or written to the caches beside the release or the
shared census, which hold the rule's pool only, so a later run of that pool never
reads a restricted table (#6199). Every crate whose
lowering tests read the table names them in `census_data` — `gx-front`,
`gx-bench`, `gx-compile`, `gx-server`, `gx-web`, `gx-policy` and `gx-encode` —
and `tools/build/tests/census_data_test.py` keeps those BUILD lists honest: a
test whose sources call the cache's readers (`lower::cached`,
`lower::verdicts`, `Index::open`, and the `gx-bench` and `gx-server` loaders
that reach them) must be listed, a listed test must also be a card-data test,
and no crate but `gx-front` may declare a `census_table` of its own. `gx-client`'s
card-data tests are the ones still to migrate.

### Failure modes

<details>
<summary>Full numbers: failure modes</summary>

| Case | CR | Handling |
|---|---|---|
| oracle-grammar refuses the text (lexical, limit, no parse, binding) | none | card not in the pool; `refusals.tsv` row with the refusal kind |
| the IR holds an upstream `Named` (unreduced) form | none | `gx-front::ogram` refuses the card, kind `unreduced` |
| two or more readings differ in `gx-ir` and no selection entry exists | none | refuse, kind `ambiguous`; the selection file needs a CR or ruling cite |
| a `unique` face's readings hold one card and differ only in their notes (the mana cost slot a hybrid reminder names) | none | one reading (`gx-front::ogram::FaceRec::of_with`); readings whose cards differ keep `Status::unique` |
| the face release schema is not the one `ogram` lowers | none | build fails; `ogram` matches one schema version exactly |
| an IR construct has no op pattern | none | refuse, kind `no-lowering`, naming the IR variant |
| a filter's DNF exceeds 4 clauses | none | refuse, `compile:filter clauses` (a subtype list is one atom, not a clause per subtype) |
| an object carries more than 8 subtypes | 205.3 | a face with more than six refuses its card at compile (`engine:subtype count`); a layer-4 change past the entry's eight cells is a capacity stall, counted (#1994) |
| a keyword has no contract row | 702 | refuse the card, kind `keyword` |
| a trigger reads its event group on an event with no object subject (draw, life, step, manifest dread, ring), or on a batch of damage or damage grouped by its sources | none | refuse, `engine:event group without a batch of objects` |
| a keyword grant whose keyword has no signature bit (trample over planeswalkers, equip, fortify, enchant, morph, disguise) | none | refuse, `engine:keyword bit`: the grant would do nothing |

</details>

## Worked example: one card to bytes

One invented card follows the path above, stage by stage. The sizes are the
layout TOMLs' (`docs/hld/layouts/02-*.toml`); counts of the card are by hand.

> **Fenmoor Lantern-Keeper** {2}{U}, Creature, Spirit, 2/2.
> Flying. Whenever another creature you control dies, you may draw a card.

<details>
<summary>Full numbers: the card at each stage, 8 rows</summary>

| Stage | What the card is there |
|---|---|
| reading | one reading (a creature face, flying, one triggered ability), so no selection entry |
| `gx-ir` | a face; keyword `Flying`; `Triggered { event: dies, body: May(Draw 1) }` with the subject filter `another creature you control` |
| keyword expansion | flying is signature bit 80 on the face and the `evasion_allows` test in `control::combat::block` (CR 509.1b); no ability row |
| trigger key | `trig_kind` `ZoneMove`, `trig_qual` the qualifier row `{Die}` |
| filter | one clause (creature bit; controller bit with patch `CTRL_EQ`) and one atom `SOURCE` (not the source); `chars_reads` {`CHARS_TYPES`, `CHARS_CONTROLLER`}, `self_reads` {`ZONE`}, `ctx_reads` {`SRC_CONTROLLER`, `SRC_SELF`} |
| effect routine | `CHOOSE_MAY r0, ctx.controller`; `JUMP_IF_NOT r0, 3`; `DRAW ctx.controller, #1`; `RET` |
| link | the card joins the game's program beside the flying template and the name table |
| run time | a creature dies: `act` probes the `{Die}` bucket, tests the filter, emits `TriggerPend` |

</details>

<details>
<summary>Full numbers: the card's records, 8 rows</summary>

| Record | Size | Count | Bytes |
|---|---:|---:|---:|
| card definition | 16 B | 1 | 16 |
| face | 48 B | 1 | 48 |
| ability record | 24 B | 1 | 24 |
| filter record (layout form) | 24 B | 1 | 24 |
| clause | 32 B | 1 | 32 |
| routine header | 40 B | 1 | 40 |
| ops | 8 B | 4 | 32 |
| **total** | | | **216** |

The total leaves out the qualifier row and constant pools, which are shared, and it
counts the layout's 24 B filter record: as built, a filter is the inline
`gx_prog::filter::Filter` ([below](#worked-example-lowering-a-filter)), not a table row.
The "typical card" figure of about 620 B above is the design's estimate, not this card's.

</details>

## Worked example: lowering a filter

"target creature an opponent controls with power 3 or less" passes through three steps
before the engine tests it: the parser's form, the lowering into the IR filter, and the
compile into the record. The values below were printed on main (0d7724f32) by a throwaway
test that parsed the JSON with `gx_front::json`, lowered it with
`gx_front::lower::filter::filter` and compiled it with `gx_compile::filter::compile` at
`Site::SpellTarget`; the parser itself was not run, the JSON is written in its shape.

![One phrase, five stages: the text ends as one clause and one atom, tested as a masked compare and a power check.](img/02-lowering-pipeline.svg)

![Each stage refuses what it cannot carry, so the engine never meets a filter that does not fit.](img/02-lowering-decisions.svg)

| Step | What it decides | The example |
|---|---|---|
| parse (JSON `{kind, args}` tree) | nothing about bits or seats: the sentence as a tree | `AllOf` of `CardType Creature`, `ControlledBy (OpponentsOf AbilityController)` and `Property Power (Compare LessOrEqual (Constant 3))` |
| lower (`gx-front`, `lower/filter.rs`, `filter()`) | names the meaning, once per node; never counts clauses; an unknown kind, shape or name is a refusal, not a guess | `AllOf([Type(Creature), Controller(Opponent), Compare(Power, Le, Fixed(3))])` |
| compile (`gx-compile`, `filter.rs`) | negation normal form, disjunctive form, one clause per conjunction; a literal becomes signature bits, a context patch or a residual atom | clause 0: mask 8, want 8, patch 2 (`CTRL_NE`); atom 0: kind 1 (`POWER`), cmp 3 (`LE`), value 3, clauses `0b1`; `n` = 1, `atoms_n` = 1; `chars_reads` 392, `ctx_reads` 32 |

Some lowering arms decide more than a rename: a colour-count test becomes the colour atoms,
"owned by every player" becomes `Any` (every object has an owner, CR 108.3), and a zone with
a player scope becomes a zone clause and an owner clause. A pure type union ("creature or
artifact") is peeled off a target before compile into the target's type mask (`peel_types`).
Compile drops contradictory conjunctions, merges clauses that differ in one bit, drops
subsumed ones, and numbers subtypes per program (`Subtypes`), so the record holds an id,
never a name. The record is `Copy`, holds no reference, and measures 320 B
(`size_of_val`, release build, measured at 0d7724f32; 48 B a clause, 6 B an atom, 16 B an operand)
whether it uses one clause or four. Its routine-constant encoding is one count word, nine
words a clause and two an atom: 12 words for this filter.

<details>
<summary>Full table: what each stage refuses, 6 rows</summary>

| Stage | Refusal | Example |
|---|---|---|
| lower, unknown kind | `ObjectFilter::<kind>` | a node kind with no arm yet |
| lower, known kind, unknown shape | `shape:<reason>` | a relation other than you or an opponent: `shape:relation` |
| lower, unknown name | `CardType::<n>`, `SubType::<tag>` | a land-subtype test: `SubType::Land` |
| compile, unbuilt literal | `engine:...` | a number that is a count or a property at a site that does not fill it: `engine:filter number` |
| compile, over capacity | `compile:filter clauses`, `atoms`, `patches` | more than four clauses |
| compile, X at a spell target | `engine:filter number` | `power <= X` through plain `compile`: refused here and compiled by the layout's X-target path (`layout/parts/xtarget.rs`) and by `compile_x` for a routine's filter |

</details>

Checked at 0d7724f32: `Compare(Power, Le, X)` at `Site::SpellTarget` answers
`engine:filter number` and at `Site::Routine` through `compile_x` compiles to one atom; a
five-subtype union compiles to one clause and one `SUBTYPE_IN` atom over five ids.

### Where a filter is tested

One value serves every site; each asks with a different clock.

| Site | What it asks | Where (under `crates/`) |
|---|---|---|
| targeting (CR 115.1, 601.2c, 608.2b) | may this object be chosen, and is it still legal on resolution | `gx-core/src/target.rs` (`legal_chars`) |
| castability | does each target spec have a legal candidate before payment | `gx-core/src/control/cast/candidates.rs` (`targets_feasible`) |
| scans, counts, triggers | which objects a search, choice or for-each reaches; does an event subject or an intervening condition qualify | `gx-core/src/exec/{each,query,choice}.rs`, `gx-core/src/trigger/{program,cond}.rs` |
| statics and layers (CR 611.3a, 613) | which objects a continuous effect applies to, on every walk | `gx-view/src/chars/scope.rs` |
| costs, blocking, protection | may this be sacrificed or discarded, may this creature block, does this quality protect | `gx-core/src/control/cast/costs.rs`, `gx-core/src/control/combat/checks.rs`, `gx-view/src/chars/protect.rs` |

A static's scope runs five cheap tests first (the source only, the attached object, card
types, the controller relation, "other") and a program filter only for what they cannot say;
with no filtered static in the game the walk never asks the program for one. A static
power or toughness amount ("+1/+1 for each Elf you control") does not use a filter: it packs
types, relation, subtype and zone into one `u64` the layer walk counts (`gx-compile/src/count.rs`).
An `ObjSet` lowers in `lower/filter.rs` (`set`); a union of sets counts as a sum only when
every arm names a different zone, otherwise it refuses as `shape:count union`.

### The filter record as built

A filter is one `gx_prog::filter::Filter`, held inline by the program
object that owns it and written into a routine's constant pool as words
(`Filter::encode`, `codec.rs`); `decode` derives the read-sets again, so they
are never stored. Fields, in order:

<details>
<summary>Full numbers: the filter record's fields, 6 rows</summary>

| Field | Capacity | What it holds |
|---|---|---|
| `clauses`, `n` | 4 | per clause a 128-bit signature `mask` and `want`, and a `patch` (below); a candidate passes a clause when `sig & mask == want` after the patch |
| `atoms`, `atoms_n` | 4 | residual predicates `kind cmp value`, each with a bit set of the clauses it applies to (no clause: every atom runs) |
| `needs` | 16 bits | the facts a tester fills before it runs the filter (event group, commander, defender, subtypes, chosen choice, attached, source card, protector, X, computed operands, earlier targets, damage seats, counters); computed once by `with_reads` and `decode`, so each `reads_*` question is one bit test |
| `chars_reads`, `self_reads`, `ctx_reads` | masks | the `chars` fields and the store facets of the candidate and of the context the filter reads (D12) |
| `subs`, `subs_n` | 24 ids | subtype ids; one `SUBTYPE_IN` atom names a run of them (`start`, `len`), so "Elf or Goblin or ..." is one atom, not one per subtype (CR 205.3) |
| `ops`, `ops_n` | 2 | value operands (below) |

</details>

**Patches.** A clause's `patch` is one of nine kinds: none, controller is the
context's controller or another seat, owner is or is not, and the four
combined controller-and-owner forms 5 to 8 ("you own and control", CR 108.3,
109.4). A clause holds one patch, so a clause cannot ask two different
controller relations.

**Operands.** An atom whose `cmp` carries `OPND0` or `OPND1` compares with the
operand's value plus its constant. An operand is one of `X` (the announced X,
CR 107.3a, 601.2b), `REG` (a routine register, CR 608.2h), `COUNT`, `PROP_OF`
(power, toughness or mana value of the source, a target or the attached
object), `LIFE`, `MOST` (the greatest value over a set), `SUM_GROUP` (the
total over a trigger's event group, CR 603.2c), `EVENT_AMOUNT` (the amount of the
event that triggered the ability, read by its targets alone: "that much" and, for the
source's own enters trigger, the X it was cast with, CR 603.2, 107.3m), `TALLY` (the controller's life
gained or lost this turn, CR 500.4), `MANA_SPENT` (the mana, or the colours
of it, spent to cast the source, CR 601.2h; `Program::has_mana_spent` is then
true) and `COUNTERS_OF` (counters of a kind or any kind on the source, CR 122.1,
read at targets, trigger subjects and once-each-turn play permissions). The site that tests the filter
evaluates the operand once into the `FilterCx`, then scans: the value never
depends on the candidate. Another target is an atom (`TARGET_REF`, an earlier
target's index below four; CR 115.3) read against `FilterCx::targets`.

**Counters.** A `COUNTERS` atom packs a counter-pool id or "any kind" with a
threshold and takes every comparison (CR 122.1); a static scope that reads it
re-walks a slot whose counters changed (`AT_SCOPE`, `gx-compile`
`filter/counters.rs`).
The kind is a `Counter` of the IR; `routine::counter::of` gives every kind its
number. A name that few cards use is `Counter::Rare`, a line of
`gx_ir::effect::RARE_COUNTERS` with no number of its own: a program gives the
names its cards use the places of `RARE_PLACES` in the order of the names
(`Program::rare_counters`), and an eleventh name refuses the program.

**Where a filter is tested** is the preceding section; which sites read which
operands is `AT_TARGET`, `AT_ROUTINE` and `AT_SCOPE` in `gx-compile`.

### Side tables

What only a few cards need stands beside the packed records in a side table
(`gx-prog::side`), a sorted vector of `u32` keys with its rows, read by binary search
(`gx-bench::real::side`). `Program::side_flags` has one bit for each table that has a
row, computed when the program is built, so a program without such a card pays one
test. There is one `Program` method for each kind of row, not one for each table:

<details>
<summary>Full numbers: the side tables, 6 rows</summary>

| Table | Method | Key (`side::key(a, b, c)`) | Row |
|---|---|---|---|
| `PART` | `side_filter` (`part_filter`) | static routine, part, 0 | the filter of a static's scope (CR 611.3a) |
| `SHIELD_ROW` | `side_filter` | creating routine, 0, row | a filter of a replacement or prevention effect a resolution makes (CR 611.2, 614.1, 615.1) |
| `TRIGGER_OTHER` | `side_filter` | trigger routine, 0, 0 | the filter over the other object of the event (CR 603.2); no card yet |
| `CAST_EXTRA` | `cast_extra` | card row, 0, record | a cost record's number (a condition is 1 or 0) and further parts (CR 601.2b, 601.2f); numbers so far ([05](05-cast-resolve.md#total-cost-6012f)) |
| `PICK_RULES` | `pick_rules` | routine, 0, 0 | who chooses which targets, or that chance does (CR 601.2c, 603.3d) |
| `PERMIT` | `permit_printed`, `permit_made`, then `permit` | card row, 0, record; or creating routine, 0, index | a permission to play (CR 601.3); no card yet |

</details>

Each table is filled by its own file in `gx-bench/src/real/side/`. Two rows of one key
are an error when the program is built. `PERMIT` has two key spaces, since a spell's
routine id is its card row; both answer a row's index, which a mark in play keeps, so
the table holds at most 4,096 rows.

### Filter capacity: built and open

The record's limits (four clauses, four atoms, one controller-or-owner patch per clause) made
nine refusal strings grow around five missing capabilities: computed right-hand sides,
record capacity, static-scope liveness, the Aura's restriction and an earlier target. The
plan removed the cause, not the symptoms, in lanes FILT-1 to FILT-14. Status at 826b0570e:

<details>
<summary>Full numbers: filter lanes, built and open, 12 rows</summary>

| Lane | What | State |
|---|---|---|
| FILT-1 | subtype list as one atom over a 24-id pool; combined controller-and-owner patches 5 to 8; one `needs` word replacing five per-call loops | built (#2168) |
| FILT-2 | static scopes read tapped, the commander mark and final power or toughness (a rules-layer part applies after every other effect, CR 613.11) | built (#2092) |
| FILT-3, FILT-4 | an atom's right side is a constant plus operand 0 or 1 (X, a register, a count, a source property, a life total, a greatest value, an event-group total); one prepared context per scan | built (#2168) |
| FILT-5 to FILT-8 | X in a target filter with a castability mask over X, computed reads at targets and blocks, a routine's computed right side in a register, "another target" as an atom | built (#2194) |
| FILT-9 | the Aura's restriction as a whole filter, tested at targeting, on entering without being cast and by the state-based action (CR 702.5a, 303.4a, 303.4f, 704.5m) | built (#3163) |
| FILT-13 | counter filters for +1/+1, -1/-1, any kind and every comparison (CR 122.1) | built (#2455) |
| FILT-14 | a static scope over counters ("each creature you control with a +1/+1 counter") re-walks a slot whose counters changed | built (`AT_SCOPE`, the scope walk in `gx-view`) |
| FILT-12 | "as long as you control a [filter]": a static gate over a whole filter, counted by the layer walk (CR 611.3a, 613.8) | partly built: `StaticCond::ControlsWhere` (#2166, opponents #4745); open: `engine:static controls where reads` |
| FILT-10 | a static scope that reaches graveyard cards and the stack | built for the stack and a graveyard: a scope over `Zone::Stack` or `Zone::Graveyard` compiles to a program filter that names its zone (`statics::scope`), and the layer walk tests the zone that filter names (`Filter::reads_zone`; `chars::scope::filtered`) instead of the battlefield's, with the stack and every graveyard in the reach of an entry that comes or goes (`ce::delta`); 5 cards newly compile at release s240 (Part of #2375); open: `engine:static filter zone` 2 (a scope over every graveyard that removes abilities, and one over a library) and `engine:static yard filter` 1 (a union of supertypes and subtypes) |
| FILT-11 | this section: the record as built (the 24-byte program-table form was never implemented) | built (this section) |
| FILT-6b | a trigger's target filter against the total over its event group (CR 603.2c, 603.10a): the `SUM_GROUP` operand, compiled at `Site::TriggerTarget` only, filled from the stack object's group (a member that has left is read as it last existed); the pending check skips it, as it skips the event's player | built (Part of #2375); 5 cards newly compile at release s240 |
| FILT-5b | X in a cost leg's filter ("sacrifice an artifact with mana value X", "discard a card with mana value X", "exile a card with mana value X"): `Site::Cost` compiles X for a leg of one object, at an activated ability's cost, a spell's required additional cost and an alternative cost; the announced X is read by the leg's test (`Ctx::cost_x`, set for the cost stage; `activate::costs::pick`, `cast::costs`), and the announcement offers only the X some object can pay with (`xcost::legs_window`, `feasible::x::leg_window`), as for a target; castability asks for some X, and an alternative cost replaces `{X}` in the mana cost (CR 107.3a, 118.9, 601.2b, 602.2b) | built (Part of #2375); open: a cast during a resolution (`routine::pay` refuses an X-reading leg), a kicker leg, a leg of more than one object |
| FILT-6c | a target filter against an earlier result: the `TALLY` operand (life gained or lost this turn) and the `MANA_SPENT` operand (mana or colours spent to cast the source), read once as the targets are chosen and again as legality is rechecked (CR 608.2h) | built (Part of #2375); 6 cards newly compile at release s240; open: a count of modified creatures (the count walk has no attachment state) |
| FILT-8b | "another target" in a routine filter and joint castability for modal and divided spells | open |

</details>

Cards whose first refusal is a filter reason, `cargo test --release -p gx-compile --test tests -- --exact census::census_ratchet`
over <!--num census.cards-->32,731<!--/num--> pool cards, measured at 826b0570e with release
`faces-oracle-20261126100203-s240-g0.22.0-r4` (32,722 cards, 22,155 lowered, 21,453 compiled):
`engine:filter number` 39, `engine:counter filter site` 13, `engine:static controls where reads` 9,
`engine:filter same object` 9 (atom 3, site 6), `engine:static filter zone` 7 and `engine:static yard filter` 7.
`engine:enchant filter` is gone from the list (FILT-9). Each count is an upper bound, because a
card reports only its first refusal. Earlier measurements (0d7724f32: 69 cards of 120 at 2c8ba9840) used an
older release and are not comparable. `compile:filter clauses` is at 1 card; `patches`, `atoms` and the static
`tapped`, `commander` and `compare` reasons are at 0.

Open design points: a static scope that compares power or toughness inside layers 1 to 7 is a
dependency question (CR 613.8) that no refused card needs, so it stays refused; whether the
count and greatest operands cost enough in real decks to need a listing memo is for the
lanes' own bench rows (`legal@8`, `derive_dirty1@8`, `real_cmdr_game@4`) to say. A filter atom
for "targets any" is not built and each such atom needs an IR variant and an owner decision.
`engine:filter number` is refused where an operand has no query yet: the refusals live in
`filter/operand*.rs`, `routine/operand.rs` and `layout/parts/xtarget.rs` of `gx-compile`.

## How the reference engines do it

![One-shot effect kinds per front end, gaussian highlighted.](img/02-effect-vocab.svg)

![Object predicate kinds per front end.](img/02-filter-vocab.svg)

Counts are enum variants or branches at the pins: gorge
[`APICode`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/cards/compiled_codes.go#L49),
oracle-grammar
[`Operation`](https://github.com/mtg-by-numbers/oracle-grammar/blob/01b266842c790f9f19c784d6f63dc0a997ee3a53/crates/oracle-ir/src/ir/program.rs#L117)
and
[`ObjectFilter`](https://github.com/mtg-by-numbers/oracle-grammar/blob/01b266842c790f9f19c784d6f63dc0a997ee3a53/crates/oracle-ir/src/ir/objects.rs#L488),
Forge
[`ApiType`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/ability/ApiType.java#L15)
and the `property.equals` or `startsWith` branches of
[`CardProperty`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/card/CardProperty.java#L42),
phase.rs
[`Effect`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/phase-ast/src/types/ability.rs#L22088)
and
[`TargetFilter`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/phase-ast/src/types/ability.rs#L8198).
gaussian's 120 is a target, not a count. A larger vocabulary is not better: the
op set must be small enough that `verify` and the scenarios cover every op.

![How four engines get from card text to behaviour: gorge, Forge, XMage and phase.rs.](img/02-other-engines.svg)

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
| oracle-grammar | [`Refusal`](https://github.com/mtg-by-numbers/oracle-grammar/blob/01b266842c790f9f19c784d6f63dc0a997ee3a53/src/engine.rs#L187), [`Parsed`](https://github.com/mtg-by-numbers/oracle-grammar/blob/01b266842c790f9f19c784d6f63dc0a997ee3a53/src/engine.rs#L222), [`UnifiedCard`](https://github.com/mtg-by-numbers/oracle-grammar/blob/01b266842c790f9f19c784d6f63dc0a997ee3a53/crates/oracle-ir/src/ir/cards.rs#L8) | An EBNF grammar with one meaning per production. Every distinct reading is returned, refusals are explicit, the IR is versioned and frozen per schema, and the grammar prints IR back to Oracle text. | our front end | Not a rules engine, by its own scope ([SPEC](https://github.com/mtg-by-numbers/oracle-grammar/blob/01b266842c790f9f19c784d6f63dc0a997ee3a53/SPEC.md#L8)); it gives us the reading, we own the execution. |

How each engine holds a set built during one resolution ("the cards exiled
this way"):

| Engine | Where | Approach | Verdict | Evidence |
|---|---|---|---|---|
| gorge | [`Object.Remembered`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/state/object.go#L1255), [`Target`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/state/object.go#L25) | a growing slice of `Target` on the stack object, carried from trigger to resolution; division is a second slice beside it (`Division`, two lines above) | partial | `Target` holds a stable `ObjID` with no incarnation, so CR 400.7 needs the `RememberedStackBase` length cut beside it; the slice allocates. |
| Forge | [`Card.addRemembered`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/card/Card.java#L1235) | an insertion-ordered set of objects on the host card, filled by `RememberObjects` and read by `Defined$ Remembered` | partial | One set per card, not per receipt, so a second receipt in the same ability shares or clears it; stale members depend on each effect cleaning up. |
| XMage | [`FixedTargets`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/target/targetpointer/FixedTargets.java#L21) | a list of `MageObjectReference` (id and zone-change counter) handed to the next effect as its target pointer | correct for 400.7 | The counter makes a moved member stale, as our incarnation does; each list is a Java allocation, and one effect sees one list. |
| phase.rs | not read at the pin | | not established | |

## What we take and what we avoid

- Take from XMage: a set member is an object, not a card, so a move makes it
  stale (`FixedTargets`); we get the same from the incarnation sweep without a
  list.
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

<details>
<summary>Full numbers: scenarios, 12 rows</summary>

| Scenario | Proves |
|---|---|
| "Another creature you control dies" trigger: compiled filter is one clause and one residual op; the trigger fires for a second creature, not for itself | filter compile, 113.3c, read-sets |
| A creature gains cycling from an effect; it can cycle from the hand only while the effect applies to it there | keyword templates, 113.6, 702.29 |
| Two cycling instances on one card: two activated abilities, either usable | 113.2c, keyword `independent` |
| Two flying instances: one flying | keyword `redundant` |
| Planned: an invented "tap: add one mana, then mill a card" ability compiles with the mana-ability bit clear and uses the stack; "tap: add one mana, then reveal the top card of your library" keeps it | mana-ability bit, 605.1a |
| A split card off the stack: mana value is the sum; on the stack, the half cast | face table, 202.3d |
| A card whose readings differ and have no selection entry is refused and listed | front refusal, multiple readings |
| Ward triggers when an opponent's ability targets the permanent, not when its controller's does | keyword expansion to a triggered ability, 702.21 |
| Planned: destroy all creatures, one regenerates; "for each creature destroyed this way" counts the others and reads each one's LKI controller | `MOVE_SET` collect, 701.19, 400.7j, 608.2h |
| Planned: exile the top three cards, choose two of them, then a third op moves one chosen card; the other set no longer holds it | `CHOOSE_OBJS`, the sweep, 400.7 |
| Planned: fork and export an L1 blob while `CHOOSE_OBJS` waits on its second pick; both resume with the same set | set tail in the store, D10 |
| Planned: a cast during resolution rolls back; the exiled set holds the card again | sweep under a `Cast` mark, 734, 608.2g |

</details>
