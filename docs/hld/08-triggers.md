# Triggered abilities

Triggers are found by the observe step of `act`, matched against `trig_index` before and after the batch is written. An event no ability listens to costs one AND.

A trigger is found by the observe step of `act`, which runs as phases 2 and 4 of
03's [batch contract](03-events-journal.md#event-batches)
([D4](00-decisions.md)): look-back entries are matched for every member of an
event batch against the pre-batch `trig_index` and `chars` before any member is
written (CR 603.10a), and the other entries after every member is written.
`trig_index`, a view in `derived`, has one bucket per 03 bucket key (kind,
qualifier; `ZoneMove` split by zone-move class) and a u128 kind mask; an event
no ability listens to costs one AND. A match is tested by signature against the
event's subject, or against its pre-batch `chars` for look-back triggers, and
becomes a row in the store's pending area.

`control::trigger` puts pending triggers on the stack in APNAP order, with a
`TriggerOrder` frame for each player who has two or more. Delayed records and
trigger records are canonical, so they live in the store
([D1](00-decisions.md)); the index is rebuilt from them.

## Rules designed here

- CR 603 in full: trigger conditions, the pending area, placement (603.3),
  intervening "if" (603.4), zone-change triggers and look-back (603.6, 603.10),
  delayed (603.7), state (603.8), reflexive (603.12) triggers.
- CR 700.1 (events, and simultaneous events as one event batch), 704.1a, 703.1a
  (abilities that watch for steps or states are triggers, not actions).
- Rule docs that point here: [603](../rules/603-triggered-abilities.md),
  [700](../rules/700-general.md), [703 to 704](../rules/703-704-turn-and-state-based-actions.md),
  [120](../rules/120-damage.md) (120.9 and 120.10 batch reads).

## HLD

### Context

![How observe fills the pending area and control::trigger orders and stacks triggers](img/08-trig-context.svg)

`gx-core::trigger` owns the observe step; `gx-core::control::trigger` owns
placement; `gx-view` derives `trig_index` from the program, the objects and
the delayed records. Only `act` and the resolving routine (reflexive triggers)
write the pending area.

### Flow

![The four phases of a batch: replace, observe look-back, emit, observe others](img/08-trig-flow.svg)

Look-back entries see the index and `chars` as they stood before the batch,
because phase 1 writes nothing and phase 2 runs before the first emit
(CR 603.10a, 704.8). Phase 3 emits every member, then one `TriggerPend` per
phase-2 match, whose LKI the member's `ZoneMove` fold copied from phase 2.
Phase 4 matches the other entries against the new state. A single event is a
batch of one; the `Sba` frame, combat and simultaneous ops propose a larger
batch.

**Per-event cost.** The observe step is one generation compare, one AND of the
kind bit against `trig_index.kinds` (and of the zone-move class against `zq`)
and one branch: about 4 instructions for an event nothing listens to, the same
as the replacement probe of [07](07-replacement.md). Each phase pulls the
index once per batch, one compare when it is already current. With k candidates the step
adds k signature tests and the residual ops of those that pass.

The scope's example: "Whenever another creature you control dies, each opponent
loses 1 life" is entry `{kind ZoneMove, zone-move class Die, subject filter
F12, look-back}`. The observe tests F12's signature mask
(creature type bit) and residual ops (controller equals the source's
controller, subject is not the source) against the dying creature's pre-batch `chars`.

### Decisions

<details>
<summary>Full numbers: decisions, 10 rows</summary>

| Decision | Chosen | Alternatives | Why (refs) |
|---|---|---|---|
| Who observes | `act`, in phases 2 and 4 of the batch contract, never `emit` itself | probe inside `emit`; observe after each member's emit | [D4](00-decisions.md): `emit` only journals and writes |
| Finding candidates | `trig_index` bucket per 03 bucket key (kind, qualifier), u128 kind mask | scan every trigger per event (Forge, XMage); rebuild after layers (phase.rs) | an empty bucket is one AND; CR 603.2 needs only abilities that exist at the event |
| Look back in time | observe look-back entries for the whole batch before its first emit; filters read the pre-batch `chars`, which phase 3 copies into LKI | clone the whole state before the event (gorge); keep a battlefield snapshot (Forge) | CR 603.10a; no copy of the store |
| Batches | phase 2 for every member before any emit, phase 4 for every member after the last | one observe per member as it moves | CR 603.10a, 704.8: one look-back state for a simultaneous event |
| Pending area | fixed rows in the store, in emit order | a heap list | fork is a `memcpy`; deterministic order |
| Delayed triggers and trigger records | store records (`DelayedAdd`, `DelayedEnd`; trigger records written by `TriggerPend`) | entries only in the index | [D1](00-decisions.md): `verify` rebuild and undo must not lose them |
| Placement | `control::trigger` after the `Sba` frame, APNAP, `TriggerOrder` decision per seat with two or more | auto-order | CR 603.3b, 117.5 |
| Intervening "if" | the condition routine runs at observe and again when the Resolve frame starts | once | CR 603.4 |
| State triggers | entries keyed by a `state` flag, evaluated when the `Sba` frame is idle and after each batch (`act::commit`) while a `state` entry is live | a scan at every check (XMage) | CR 603.8 |
| Reflexive triggers | the resolving routine emits `TriggerPend` directly | an index entry | CR 603.12: the trigger event is in the same resolution |

</details>

## LLD

### Data

Store records (canonical):

![Pending trigger, 24 bytes](img/08-pending.svg)

![Delayed trigger, 24 bytes](img/08-delayed.svg)

![Trigger record, 8 bytes](img/08-trig-mark.svg)

Derived record:

![TrigEntry, 16 bytes](img/08-trig-entry.svg)

Every width scales with the slot count S (640 slots at four seats, 1,280 at
eight).

<details>
<summary>Full numbers: data, 11 rows</summary>

| Part | Lives in | Element | Count at four seats | at eight |
|---|---|---|---|---|
| pending area | store | pending row, 24 B | 215 (`store::pending_rows`: the board wipe of [01](01-store-identity-zones.md#bookkeeping-worst-cases) needs 160, 40 a seat; the rest is what D17 leaves) | 320 |
| delayed records | store | delayed record, 24 B | 40 | 80 |
| trigger records | store | trigger record, 8 B | 80 | 160 |
| `trig_index.entries` | derived | `TrigEntry`, 16 B | E = 320 | E = 640 |
| `trig_index.live` | derived | E bits | 1 | 1 |
| `trig_index.bucket` | derived | E bits | 128 dense bucket ids, one per bucket key in use (03) | 128 |
| `trig_index.kinds` | derived | u128 | 1 | 1 |
| `trig_index.zq` | derived | u16, zone-move classes | 1 | 1 |
| `trig_index.by_object` | derived | u16, `0xFFFF` = none | 640 | 1,280 |
| `trig_index.next` | derived | u16, `0xFFFF` = end | E | E |
| `trig_index.state` | derived | u16, live entries with the `state` flag | 1 | 1 |
| `trig_index.state_seen` | derived | u32, the state-check stamp | 1 | 1 |

</details>

The `trig_index` parts sum to 12,224 B at four seats and 24,424 B at eight, its
row of [01](01-store-identity-zones.md#byte-ledger)'s ledger. The build keeps
`state`, so the state-trigger hook before each priority (CR 603.8) reads one
word and returns when it is 0, with no scan of the live set. Its 2 B and the
4 B of `state_seen` (the stamp below) come out of the padding row after the
region (4 B to 0), so `derived` keeps its size.

`by_object` is u16 with `0xFFFF` as the sentinel, so no entry id collides with
it at any seat count. Generations and dirty bits for the index sit in
`derived`. The `TriggerOrder` frame holds no row: the order is read from the pending area
each time.

Bucket keys are 03's (kind, qualifier) pairs ([D5](00-decisions.md)): `ZoneMove`
by zone-move class ("dies" is `Die`, "enters" is `Enter`, "leaves the
battlefield" is `Die` and the four `Leave*` classes, `LeaveOther` included),
with the entry's qualifier row testing cause and zones after the bucket, `Draw`,
`DamageDealt`, `GainLife`, `LoseLife`, `AddCounters`, `Tap`, `CastCommitted` (cast, 601.2i),
`PushAbility` (activate), `TurnBegin`, `StepBegin` with a step id,
`DeclareAttacker`, `DeclareBlocker`, `RemoveFromCombat`, `ControlChange`,
`PhaseOut`, `Unattach`, `SeatLeaves`. State triggers carry the `state` flag and
no kind. Combat triggers fire at the end of the declare frames, when their batch
closes ([10](10-combat.md)): exalted on `DeclareAttacker` with an attacks-alone
batch test, frenzy on `Act{BlockersDeclared}`; an event with the `entered` flag
(508.4, 509.4) never matches an "attacks" or "blocks" entry.

**Targets of compiled triggers.**
A compiled trigger's targets are chosen as it is put on the stack (603.3d):
before the put, a row whose trigger has a target with no legal candidate
is dropped unplaced (`TriggerPut` with `DROP`), which leaves the store as
removing it from the stack would. After the put the `TriggerOrder` frame's
pc is 0x100 plus the target being chosen, one `Choose` decision of the
controller per target (topic `Target`); the stack object is the top of the
stack, so the frame stays its header. A target stage tests the current
target for a candidate each time it is entered: when a seat left meanwhile
(800.4a) and none remains, the ability is removed from the stack (`PopStack`,
which frees the targets already chosen) and the frame goes back to ordering,
all or nothing under an open mark; a decision with no action is never posed. Each answer is a `StackWord` like a
spell's target, and `Resolve` rechecks them (608.2b). Cost: one program
lookup per placed row; nothing per event.

**Compiled triggered abilities.** A triggered
ability compiled from card text is a program row
(`gx_prog::spell::Trigger`, served by `Program::trigger` and
`Program::trigger_by_routine`): its event (`On`: enters, dies, leaves,
leaves to exile or hand, to a graveyard from anywhere, a step's
beginning, attacks, blocks, becomes tapped, cast, draw, gain or lose
life), a player relation (any, you, an opponent), an object relation
(any, the source itself, another object) and a compiled filter on the
event's object, and its effect routine. The build maps `On` to the
bucket key: the zone changes to `ZoneMove` and their classes ("leaves the
battlefield" is `Die` and every `Leave*` class), the rest to `StepBegin`
with the step id, `DeclareAttacker`, `DeclareBlocker`, `Tap`, `CastCommitted`
(a spell becomes cast at 601.2i, after its targets, X and costs; a rolled-back
proposal and a spell copy, 707.10, emit none, so neither triggers),
`Draw`, `GainLife` and `LoseLife`. "A card leaves a graveyard" also hears `PushSpell`:
a card that is cast leaves at 601.2a, before costs are paid, so a source sacrificed for
that cast has triggered already; a cast taken back takes the pending row back with it.
A zone change out of the battlefield
sets the look-back flag (CR 603.10a), so a "dies" trigger reads the
pre-batch `chars`; an "enters" trigger is matched in phase 4 against the
object on the battlefield (CR 603.6a). The entry's `ability` is the
trigger's effect routine (below `0x8000`, whose bit names a delayed or
reflexive record), its subject-filter word carries the `PROGRAM` bit, and
the observe step tests a program entry with the row: a player event's
seat against the player relation, else the object relation, the object's
controller and the compiled filter on its `chars`. The stack object names
the routine, so the `Resolve` frame runs it like an activated ability's.
`Features::triggers` is a flag the program keeps: a game whose program
has no triggered ability never asks for a row in the rebuild or the quiet
test. Not yet compiled: intervening "if" conditions the trigger row
cannot fold (below), limits on a trigger ("only once each turn"),
triggered mana abilities, and the event's object or amount as a value in
the effect (a damage event's amount, "that much", is the exception:
`gx-front::lower::dmgtrig`).

**Granted triggered abilities.** A layer-6 effect can give an object a
triggered ability (CR 113.10, 613.1f), and that ability belongs to the object
that has it, not to the effect's source (CR 603.3a): the `chars` walk records
each grant in the `chars` spill chain
([06](06-layers.md#granted-abilities)), and the rebuild reads that chain per
slot — after the emblem and phased-out tests (CR 702.26b) but **before** the
face-down, `LOST_ALL` and ability-face skips, which strip the slot's printed
rows only (CR 708.2 keeps a face-down permanent's grants). Each routine is
served by `Program::trigger_by_routine`, never by the granting card's own
`trigger` rows, and its entry's source is the slot's own `ObjRef`, so the
object's controller controls the trigger (CR 603.3a) and a subject reading
`SELF` means that object. The quiet test counts a slot with a granted chain as
a source, so a slot that gained or lost a list is always rebuilt. Cost: one
header word per rebuild, and nothing per slot in a game with no grant. A
granted "dies" or "leaves the battlefield" trigger looks back (CR 603.10a)
through the pre-batch index like a printed one, and pends under the
creature's controller; `gx-core/tests/granted_leaves_trigger.rs` proves it.

**Built-in keyword triggered abilities.** Exalted (CR 702.83a), flanking
(CR 702.25a) and ward (CR 702.21a) are served by the engine rather than
compiled: each is one ability code registered in `gx_core::marks::routine`
and re-exported by `gx_core::trigger::keyword` - `EXALTED_PUMP` `0x7F34`,
`FLANKING_DEBUFF` `0x7F35`, `WARD_BASE` `0x7E00` with the mana cost packed
into its low byte, and `WARD_LIFE_BASE` `0x7D00` with the life amount
there, or with bit 7 set and an index into `Program::ward_parts` (a cost of other
parts: a discard, a sacrifice, mana and life together). Each one's source is the permanent with the keyword (CR 113.7,
603.3a); the object it affects (exalted's lone attacker, flanking's blocker,
ward's targeting spell or ability) rides as a one-member event group, as a
delayed trigger's named object does, so its routine reads it as
`ctx.event_a` (#3819). When that spell or ability is countered while the ward
trigger waits, `GroupLki` keeps it as it last was (`act::lki::group`: a spell's
`ZoneMove`, an ability's `PopStack` of cause `Counter`), so a second ward still asks its last
known controller to pay (CR 118.12a, 608.2h). A `PhaseOut` does the same for a permanent a waiting trigger
is about: while it is phased out it is treated as though it did not exist (CR 702.26b), so `act::lki::here`
sends every reader to that row. It is the same object still: phased in again, it is read as it is (CR 702.26d).
The source of an ability, what its cost named and what the source is attached to are kept the same way
(`SourceLki`, `PendingLki`). The image goes to no zone (`Lki.to` is `Lki.from`, `new_ref` 0;
`emit::phased_image`), and a later departure's image takes its place (`emit::image_renewed`).
When a batch takes away more than 24 such sources, or more than 64 objects of waiting groups, those past that are
captured and told to their abilities one at a time before the batch's rows run (`act::lki::rest`,
`act::lki::group::emit_rest`; CR 113.7a, 603.2c); only the `Lki` rows themselves bound them. An
ability that does nothing but act on those objects (`gx_prog::spell::only_acts`: damage, a destroy, a tap) is told
nothing in such a batch and needs no row, so any number of them may leave. The designations' inherent triggers (the monarch's end-step draw and
its combat-damage steal, the initiative's steal) and the rad counters' mill
(CR 122.1i, `RAD_MILL` `0x7F37`) are sourceless ones: `is_inherent` lists
them, and the rad one resolves from the store (`gx-core::control::rad`)
because its effect reads what it milled, which no stub table can. `marks` is the one place an inherent routine id is written as a
number (D-ARCH1), and no two of its ids or blocks overlap. Those codes live in the engine's own region,
`ENGINE_BASE` `0x7C00..=0x7FFF`, which is reserved (D-1459-29): the
real-card program's four windows all end below it - spells are card ids,
statics `0x0800` (5,120 of them), abilities `0x2C00`, triggers `0x4C00`, 8 ids per card
over at most 1,023 cards, so the last is `0x6BFF`; a face's abilities 8 to 11
(`spell::MAX_ABILITIES` is 12) have 4 ids per card from `0x1C00`; a face's triggers 8 to 11
(`spell::MAX_TRIGGERS` is 12; the owner's decision 12-15, #3495) have 4 ids per
card from `0x6C00` (the last is `0x7BFB`). `gx-bench::real::windows`
(`trigger_routine`, `trigger_split`, `ability_routine`, `ability_split`) is the one place the packing is written, so
every id of a face of up to eight triggers is where it was. That is the rule, not a
coincidence: `exec::pay` and the cost-only frame ask
`ward_cost_ability` before `Program::cost_ability`, so a keyword code that
sat in a routine window would make a card's own trigger pay ward's cost
(CR 118.12) or nothing, and then resolve as ward's counter instead of its
own effect (CR 608.2c). A link-time assertion in `gx-bench::real`
(`RealBook`) ties the windows below `ENGINE_BASE` and the codes above it,
and `gx-bench`'s `keyword_routine_window` test holds the two id spaces
apart.

**The trigger-time condition** (CR 603.4, 603.2; w7-flow).
`Program::trigger_cond(routine)` gives a compiled trigger's intervening
"if", or its event's own condition, as a `gx_prog::spell::Cond`:

<details>
<summary>Full numbers: condition kinds, 9 rows</summary>

| kind | holds when |
|---|---|
| `NONE` | always |
| `COUNT` | the objects passing its filter (on `chars`, phased-out left out) compare with its value |
| `EVENT_COUNT` | as `COUNT`, with the seat the event names (a step names the active seat) as the filter's "you": "if that player has two or fewer cards in hand" (CR 603.4, 108.3) |
| `COUNT_VS_EVENT` | the filter (with "you") counted for the event's seat and for the controller; `cmp` compares the first with the second: "if that player controls more creatures than you" (CR 603.4, 603.2) |
| `COUNT_VS_DEFENDING` | as `COUNT_VS_EVENT` with the source's defending player (CR 506.2) in the event seat's place: "if defending player controls more lands than you"; fails while the source is no attacker |
| `COUNT_VS_COUNTERS` | the objects passing the filter compare by `cmp` with the number of counters of the kind `value` on the source (CR 122.1): "if the number of attacking creatures is greater than the number of quest counters on it" |
| `SOURCE` | the source passes its filter |
| `RING_BEARER` | the source is on the battlefield under the ability's controller and is the Ring-bearer (CR 701.54e) |
| `ATTACHED` | the object the source is attached to now passes the filter (CR 301.5, 303.4) |
| `KICKED` | the source's spell was kicked at least once (CR 702.33d); with a non-zero value, kicked with a kicker whose kick bit is in that mask (CR 702.33f), read from the live slot's kick bits |
| `TALLY_NTH` | the this-turn tally whose id its filter slot carries, counted after the event, equals its value, read in the event's player's row (the controller's for a life gain): the cards drawn this turn (CR 121.2, one per card, the later draws of one batch taken off, so the card that makes the count fires it), the spells cast (CR 601.2i; all, noncreature, or instant and sorcery, each its own tally) and the life gained or lost this turn (CR 119.9, 119.3, points, so `1` — "the first time" — holds when the tally is the event's own amount, the later ones of its batch taken off), or the count of a watch over batches (`Watch::batches`, CR 603.2c, read in the controller's row: "whenever you discard one or more cards for the first time each turn"); `tally::YOUR_TURN` asks that the controller is the active player and `tally::EVENT_TURN` that the event's player is (CR 102.1), and `tally::EVERY_SEAT` reads the sum of every seat's row ("the first noncreature spell of a turn", whoever casts it, CR 601.2i); "the Nth time each turn", built by `spell::tally_nth` |
| `OBJ_TURN_NTH` | the event object's per-turn count under the link id its filter slot carries (0 when absent), read after the event, compares by `cmp` with its value (CR 603.2); built by `spell::obj_turn_nth`. `spell::first_time` asks that a bit of `DONE_THIS_TURN` (`0x7E93`) is not noted on it: the first time that permanent became tapped (bit 0), or that a counter of any kind, a +1/+1 counter or a charge counter was put on it (bits 2 to 4, CR 122.6), this turn. `trigger::tapped::mark` notes them once the batch is heard, only in a program with `rare::FIRST_TAP` or `rare::FIRST_COUNTER`. Bit 1 is "can't be regenerated" (CR 701.19c) |
| `COUNTER_NTH` | the put takes the counters of the event's kind on the event's object from below its value to its value or more (CR 122.7): "when the fourth plan counter is put on this" |
| `OPPONENTS` | the number of the controller's opponents still in the game (seats not in the header's left mask) compares with its value (CR 102.2, 102.3, 800.4a): "unless you have two or more opponents" |
| `TESTED` | the condition the trigger's own routine starts with: the row runs those ops (`gx-core::trigger::cond::tested`) on the state right after the event, writing nothing. The general one, for a condition no other kind asks |
| `CAUSED` | a spell or ability causes the event ([below](#what-causes-an-event)): one of any player's, the controller's or an opponent's, or one its event's player controls (`CAUSED_BY`), and with `CAUSED_IS` a spell its filter passes ("a white instant or sorcery spell causes you to gain life") |
| `LATER_DRAW` | the draw is not the first card its player draws in their own draw step (CR 504.1, 121.2): each card of an instruction is a draw of its own, a replaced draw is none, and a draw made before the source came counts. `NE` asks the opposite |
| `DAMAGED_DEFENDER` | the damage was dealt to the defending player of the source, or of the object it is attached to (CR 506.2, 508.5): "deals combat damage to defending player", where a redirected part may go to somebody else |

</details>

### What causes an event

A row that asks for a cause is tested as the event occurs, and not again as the ability resolves. `control::cause` reads
the control stack for it, so nothing is stored; a discard's replacement asks the same place (CR 614.1a). So
does a rule that some spells and abilities "can't cause you to" sacrifice, discard or exile (CR 101.2, 614.17): a row of
the can't class under a `CAUSED` condition ([07](07-replacement.md)), which every choice that offers such a move asks too.
A cost is caused by the spell or ability that has it: a payment asked about before that has a frame says so on the
event (`emit::OWN_COST`), and only a cost that an instruction makes has the cause of the instruction.

- The innermost of these is the cause: the spell or ability that resolves; the spell being cast or the ability being
  activated, for what its costs do (CR 601.2h, 602.2b); a mana ability, which has no object on the stack (CR 605.3b).
- A cost that an instruction asks for ("unless you discard a card", CR 118.12) belongs to the spell or ability that
  resolves.
- Combat damage and other turn-based actions, state-based actions and special actions are caused by none.
- A replacement effect changes an event and not its cause (CR 614.6). There are two exceptions, for what the effect itself
  does: a routine in place of a draw, and "shuffle it into its owner's library instead", are caused by the ability of the
  permanent or card that says so.
- A triggered ability of a spell or card is an ability, not the spell: "a white spell" does not mean it.

`gx_prog::spell::tested::runs` is the one list of ops a `TESTED` row may hold, read by the
compiler (`gx-compile::layout::tested`), which refuses a condition with any other by the op's
name, and by the engine. A look-back trigger, and "that player" of an attack or a damage event,
refuse: the row could not read what the ability reads as it resolves.

A state trigger (CR 603.8) with any state but counters on its source or a count of objects is a
`TESTED` row too: its routine holds the state's ops first, then those of its own "if", and jumps
over the state's as it resolves, for only the "if" is asked again (603.4). There is no event, so
"that player" refuses. `TEST` reads the ability's own source; a count of the chosen colour, with
none chosen, has no value and holds nothing (607.5a).

The program entry's subject test calls `trigger::cond::holds` last, with
the ability's controller, its source and the event (a `TALLY_NTH` reads the
event's amount); false, the ability does not trigger.
A look-back event counts the pre-batch state (603.10a). An intervening "if"
is also the routine's first test, so it is checked again on resolution
(608.2a); an event's own condition is not.

**Per-object this-turn counts** (CR 603.2, 508.1, 508.4, 400.7, 514.2). A
per-object this-turn count lives in the store's links pool under a per-turn
link id (`marks::link::PER_TURN`, freed by the turn sweep when the next turn
begins) with the object's incarnation-exact `ObjRef` as owner (so a zone
change starts a new object at 0). `marks::link::ATTACKS_TURN` (read and written
through `marks::attacks` alone) holds in bits 4 to 15 which watches of attackers
have counted the creature this turn (`gx_prog::spell::tally::attack_flag`: the
watches whose filter may pass it at one attack and not at another, at most 12 in a
program; a 13th is refused as the program is linked, CR 508.1a), and in bits 0 to 3 how
many times a creature was declared as an attacker this turn (stopping at 15), staged in the
declaration's batch (`control::combat::attack_count`, skipping put-attacking
entries and reselects). A `cond::OBJ_TURN_NTH` row carries the link id in
its filter slot (`spell::obj_turn_nth`) and compares the event object's
count (0 when absent) against `value` (`trigger::cond::turn_count`).
`gx-compile` has no `gx-core` edge, so the id is restated as
`gx_prog::spell::ATTACKS_TURN`, which the `marks_registry` test pins to
`marks::link::ATTACKS_TURN`; a link id is read by `Cond::link_id`, never `Cond::tally_id`, whose
ids a program link may rewrite as a watch's (a link id carries those bits).
"The first time this creature attacks each turn" (`NthEachTurn(Attacks(this), 1)`)
compiles to this row, never to the once-each-turn mark (CR 603.2h: an attack
before the source arrived, or one that did not trigger, still counts); with
the intervening "if" the attacked player has the most life
(`Cond::DefenderHasMostLife`, CR 702.105a) the trigger row is `ALL_OF` of the
two tests when the attack is declared, and the routine tests the "if" again as
it resolves (CR 603.4).

Cost: one condition lookup and one kind compare per program entry whose
subject passed; a count reads every slot once.

**Event words**, designed in 02
["Event and object operands"](02-ir-program-filters.md#event-and-object-operands):

| Step | Subject | Seat | Amount |
|---|---|---|---|
| observe writes the pending row | `subject`, and the event group when the routine reads the object | reserve bits 0 to 3, seat + 1 | `amount` |
| `TriggerPut` carries them, beside the LKI rows | the event group only (below): the ability object holds no copy of `subject` | the facts word's `REF_SEAT`, seat + 1 | `counters[1]` bits 0 to 15 |
| the `Resolve` entry reads them | `ex.group`; its first member is `ctx.event_a` when the group is `named` | `ctx.event_b` | `ctx.event_n` |

A mill of more cards than one batch holds is one event of several batches with one id (701.17a, 603.2c).
The trigger pends with the first batch's cards as its event group. For each later batch a `TriggerPut` with the cause
`MORE` adds the number of its cards that the trigger is about (`b`) to `amount` of the row (`c`), which goes on
waiting, and a count of the group adds that amount. An ability that looks at each card knows the group alone.

No byte is added to the pending row or the store. `counters[1]` of an ability is
no counter (CR 122.1): an ability holds none, so `COUNT_COUNTERS` and
`MOVE_COUNTERS` do not read it (`gx-core::exec::counters`).

**What goes along with a reflexive trigger** (CR 603.12, 608.2c). `REFLEX`'s second operand, a set
register + 1, names the objects the instruction before it moved or made: the live ones become the event
group of the pending row, as a delayed trigger's held objects do, so the row and its save keep their
form. Without the operand the group is the one object of the first trigger's event. A member that leaves
its zone while the trigger waits, by a move or as it is cast, leaves its last-known row in the group
(CR 608.2h).

**Defending player** (CR 508.5, 508.5a). A trigger of an attack, of a block or of combat damage
keeps who its attacker's defending player was: reserve bits 4 to 7 of the pending row, seat + 1,
which `TriggerPut` moves to the ability object's facts word (`ATTACKED_SEAT`, beside `REF_SEAT`).
A reflexive trigger (CR 603.12) takes the one the ability that makes it keeps, else that of its
source's attack. An ability that an attacker's controller activates gets it by `Designate`, a
copy keeps it (CR 707.10), and a move of the attack corrects it on each ability on the stack that
is about that attacker (CR 508.7a; `RESELECT`, one `Designate` each). It is read only when the
attacker attacks no more: until then its own combat row answers (10, "Data"). A target filter
that reads the defending player is judged once the ability is on the stack, as one that reads
"that player" is.

**Event group** (CR 603.2, 603.2c, 603.10a, 608.2h; #597): a "one or more" batch
trigger (`TriggerEvent::Batch`) carries `this::BATCH` (and `this::GROUP` only
when its routine reads `ObjSet::EventGroup`) on `Trigger.this`, which
`trig_index::program_entry` translates into `flags::BATCH` and `flags::GROUP`
on `TrigEntry`. A trigger with no batch word whose routine reads
`ObjSet::EventGroup` carries `this::GROUP` alone (CR 603.2, 608.2c): the group
holds the one object the event names, staged by the same `pend` path, so a
single-event trigger reads its object without a "one or more" word. A batch
trigger that never reads its event group (`flags::GROUP`
clear) fires once per batch without collecting members or allocating pool words.
A group-reading batch trigger (`flags::GROUP` set) collects distinct matching
objects in the batch, at most `stack_word::MAX_GROUP` (320) for one trigger; a larger
group is a counted stall (`Capacity::Pool`), never a short group (#6998). Each
leader's group is sized on its own: the attackers of one player take no room from
those of another (CR 508.3b).

| Step | Where the handle lives | LKI |
|---|---|---|
| observe (`trigger::pend`) | `TriggerPend` payload (`pend::GROUP`, optional `pend::GROUP_LKI`) carries the `1..=320` member `ObjRef`s and, when any member departed, pre-batch LKI images | one `Lki` row per distinct departed member (`lki_ref` refcounted, shared across triggers via `lki_row_by_old`) |
| pending row (`08-pending.toml`) | `group_at: u16` (offset 20..22, packed `stack_word::at(first, count)` into `store.targets`; more than 32 members take the long form of the word, bit 10 set, whose run starts at a multiple of 16); `pflag::GROUP_LKI` marks held LKI | released on `TriggerPut(DROP)` |
| stack ability (no `slot.toml` change) | `TriggerPut(PUT)` stores a 1-word tagged handle (`GROUP_TAG \| GROUP_LKI_BIT? \| group_at`) in `store.choices` (`Slot.choice_at`), beside a modal ability's mode word. A group of one object with no mode word takes no word there: `choice_at` itself names the entry of `store.targets` and holds the two flags (`stack_word::lone`: bits 10 and 13 to 15 set, bits 0 to 9 the entry, bit 11 `GROUP_LKI_BIT`, bit 12 `GROUP_NAMED_BIT`; #6576), and `stack_word::run` gives no run for it. `ability_tag_run` reads both forms, and so does everything that asks it. If the source leaves while on the stack, `act::lki` gives the ability a reference on the source's shared `Lki` row (`SourceLki`, `cast_flags` bits 0-12) and the group word stays a one-word run. `CopyStack` deep-copies the `targets` run and increments LKI refcounts. | released on `PopStack` |
| `Resolve` frame (`control::resolve`, `exec::each`) | `ex.group = ability_group(slots, choices, si)` | `Filter::EVENT_GROUP` (`atom::EVENT_GROUP`) iterates `targets[first..first + count]` directly; `GET` on departed members reads held LKI (even after tokens cease and slots are reused) |

**The event's other object.** An event may name a second object (the spell that a creature became
the target of). It is the last entry of the same run and no member of the group: bit 8 of the
pending row's reserve says that the run ends with one, bit 18 of the ability's group word
(`GROUP_OTHER_BIT`) after the put, which always takes a word of its own. `Pending::members_at` and
`ability_group` give the members alone, so a reader of the group never sees it;
`trigger::other_object` gives the object. `trigger::group::event_other` says which events have one: a
target or an activated ability (the spell or ability) and damage (its source, "that source's
controller"). An object that left is what it last was (CR 608.2h): one that was gone at the event
already, as a creature sacrificed to deal the damage, takes the image that the ability that resolves
keeps of it (`trigger::image::gone_image`).

No byte is added to `slot.toml` or `Matches` (continuation matches reuse bit 7
of `Match.ctl`). `derived::narrow` drops `facet::STACK` from `TriggerPend`
when no event group is attached, keeping `chars` fresh on ordinary triggers.

### Algorithms

**Observe** (in `act`: phase 2 before the batch's first emit, phase 4 after its last):

```text
observe(batch, phase):                        # phase = LOOK_BACK (2), then OTHERS (4)
  trig_index.pull(); chars.pull()             # phase 2: still the pre-batch state
  for E in batch:
    if trig_index.kinds & bit(kind(E)) == 0: continue          # u128
    q = zone_move_class(E)                                     # NONE unless ZoneMove (03)
    if q != NONE and trig_index.zq & bit(q) == 0: continue
    c = trig_index.bucket[BUCKET[kind(E), q]] & trig_index.live
    c &= (phase == LOOK_BACK) ? look_back_mask : ~look_back_mask
    for e in bits(c):                           # ascending entry id: deterministic
      if !qual_test(e.qualifier, E): continue   # cause, from and to zone masks
      s = subject(E); v = chars(s)              # phase 2 reads pre-batch chars
      if !sig_test(v, e.subject_filter): continue         # (sig & mask) == want
      if residual ops of the filter fail on v: continue
      if e.batch and pending holds (e.source, e.ability, batch): continue   # 603.2c
      if e.once_each_turn and uses(e, turn) > instance(e): continue         # 603.2h
      if e.condition and !run(e.condition): continue      # intervening if (603.4)
      match(e, E, controller at event, regs(E))           # phase 2: to Scratch; phase 4: emit TriggerPend
      if e.delayed and e.once: DelayedEnd(e.row)          # 603.7b, emitted in phase 3 or 4
```

Phase 2 also copies the pre-batch `chars` of each departing member to
`Scratch` for its LKI record. Phase 3 emits the members, then one
`TriggerPend` per phase-2 match naming that LKI (603.3a). Nothing of phase 2
waits across a decision: phases 2 to 4 pose none. An ordinary batch's match list sits in
place, as many rows as the eight-seat pending area (`MATCHES_INLINE`,
`gx-core::trigger::matches`); a longer batch runs over a 2,048-row `Spill`
(`MAX_MATCHES`, `with_matches`), and a full list stalls naming its capacity
(`TrigError::Matches(cap)`).

**Damage rows** (CR 603.2, 510.2, 120.3; `gx-core::trigger::dmgtrig`): "whenever
this deals combat damage to a player" is a program row `On::Damage` in the
`DamageDealt` bucket. A `DamageDealt` row is one occurrence of damage from one
source to one recipient, so a batch of combat damage already gives one row per
source and recipient (CR 510.2) and a row triggers once for each. The row's
`seat` byte carries what a damage event adds to the player relation: the
recipient class (player, object or either), the combat bit and which end the row's
`this` and `filter` test. The test costs one read of the row and, for a row with
a filter, one `chars` read.

![Matching one DamageDealt row against a damage trigger](img/08-trig-damage-match.svg)

Three object tests are expressible: the source (any `this` and filter), the
recipient (when the source is untested: "whenever this is dealt damage") and the
recipient with the source fixed to the ability's own ("whenever this deals combat
damage to a creature"). A test on both ends ("whenever a creature you control deals
damage to a planeswalker") makes the row about the source, with the recipient tested as
the pair's other object by the row's condition (`cond::BLOCK_PAIR_OTHER`,
`cond::PAIR_DAMAGE_RECIPIENT`, or `cond::PAIR_DAMAGE_SOLE_TARGET` for a spell's
only target, CR 115.9c); when the body goes on about the damaged object the row is
about the recipient and tests the source that way (`cond::PAIR_DAMAGE_SOURCE`). Both ends
tested on damage grouped by source or recipient refuses `engine:damage object tests`.

Damage grouped by recipient ("whenever this is dealt damage", "whenever one or
more creatures you control deal combat damage to a player": one trigger for
several sources at once) sets `this::PER_RECIPIENT` on the row's `this` byte (the
`seat` byte has no free bit): a later matching row of the batch to a recipient
that already has a leader match is a continuation match (`Match.ctl` bit 7, no
`TriggerPend`), and the leader's pending `amount` is the sum of its group (CR
603.2, 510.2, 120.3). A row about the source that reads its group ("those
creatures", `ObjSet::EventGroup`) also records each later source as a continuation
member of its recipient's leader (`trigger::dmgtrig::member`; one member for a
source seen twice), and `group::collect_members` gives a leader only the
continuations of its own recipient: one batch of combat damage to two players is
two triggers with their own creatures (CR 510.2, 603.2c, 608.2c).

The amount reaches the effect as the pending row's `amount`
(`trigger::record`), copied by `TriggerPut` to the ability object (the event words
above) and read as `ctx.event_n` (`Expr::EventAmount`, "that much"); a body that
names the damaged player or the damaged object needs an event subject and refuses
`ObjectRef::EventSubject`.

**Placement** (`control::trigger`, runs when the `Sba` frame is idle):

![Placing pending triggers by seat in APNAP order](img/08-trig-placement.svg)

Seats are taken from the active seat in turn order (CR 603.3b). Modes and
targets are chosen as the ability goes on the stack (CR 603.3c, 603.3d); a
trigger with no legal target is removed. A modal trigger lists only the modes
whose targets exist; the chosen mode word rides the ability's `choices` run and
`Opcode::Mode` reads it when the ability resolves (CR 700.2b, 700.2c). A trigger
that chooses several modes is asked for one at a time (`control::trigger::modes`),
as many as `Program::mode_pick` of its routine says, or `Program::mode_when` by a condition: each answer adds its bit to the
mode word, so the frame keeps nothing else. With no mode chosen, or when fewer can be
chosen than it must choose, the ability leaves the stack (CR 603.3c). `ModePick::by` says who decides:
the controller, the controller who may name none ("you may choose two"), or a `Chance` row of
`Purpose::Pick` over the modes that can be chosen ("choose one at random"), drawn in the mode stage; under a
`mode_when` each branch has its own. "Choose up to X" is a count read with `CountRead::MODES`: X is read once the
ability is on the stack, and with X 0 it chooses no mode and is removed (CR 603.3c). When each
mode must target a different player, the modes' targets are one word (`Program::up_to_targets`), and a mode is
offered only while the chosen ones and it have a player each (`modes::apart`). Returning to the `Sba` frame closes
the CR 117.5 loop.

**State triggers** (CR 603.8): each `state` entry has a condition routine and
its read-set (`condition::read_set`; a code with none is never gated). One
stamp serves all live `state` entries (`trig_index::state_seen`, the u32 after
the `state` count): the wrapping sum of the generations of the union of their
read-sets, of `PENDING` and `STACK` (where `on_stack` moves), of the `chars`
output and of the view itself. When the `Sba` frame is idle, `control::trigger`
returns at once if the stored stamp equals that sum, and otherwise runs the
condition of each live `state` entry whose trigger record has `on_stack` clear,
then stores the sum (after its pends, so their generations are in it). A zeroed
region never matches, so it re-runs every condition and changes no answer. The same
check runs after each committed batch while the `state` count is not 0 (one word read
without a pull; CR 603.8 has no priority limit): a state true only between two batches of one
resolution pends, and one that no batch ever shows (both moves in one batch) does not. `on_stack`
is set by `TriggerPend` and cleared by `PopStack` of its stack object or by
`TriggerPut` dropping the row, so it triggers once and not again until its
ability leaves the stack.

**Delayed triggers** (CR 603.7): a resolving routine op `DELAY routine,
filter, key` ([02](02-ir-program-filters.md)'s op catalogue; `key` packs the event
kind in bits 0 to 6, `once` in bit 7 and the qualifier row in bits 8 to 15) emits `DelayedAdd`, which writes a delayed record with the creating
ability's controller and source (CR 603.7d, 603.7e). Its `named` ObjRef keeps
naming the object across characteristic changes and fails once the object
changes zones (CR 603.7c by incarnation, CR 400.7).

A delayed trigger with `gx_prog::delayed::PLAYER` keeps a player (CR 603.7c, 608.2h):
the creating routine reads it into a register as the trigger is made, and `DELAY`
writes `Delayed.player`, `seat + 1` (0 for none; no seat, no record, CR 608.2b).
When it fires, the pending row's event player is that seat, which `PlayerRef::Held`
reads as `ctx.event_a`. A kept player who has left is not asked: CR 800.4g would pass the choice on, but that player can draw nothing (CR 800.4a).

A delayed trigger with `gx_prog::delayed::NUMBER` keeps a number (CR 603.7c, 608.2h), such as the mana
value of a spell that is gone by the time the trigger resolves. The creating routine reads it into a register,
`DELAY` writes `Delayed.number`, and the pending row has it as its amount, which the body reads as
`ctx.event_n`. But for a chosen card name (below), only a trigger on a step keeps one, since another event has an amount of its own. A number
above 65,535 fails by name with `ExecError::Staging`.

A card name chosen in the resolution that makes a delayed trigger is gone with the resolving object, so a trigger on
damage by a source of "the chosen name" (CR 201.4, 603.7c) keeps the name's id as this number, and its filter reads it
there (`trigger::dmgtrig`). Its body may not read the amount of the damage. Any other delayed trigger or player effect
that reads a name or creature type chosen in its own resolution is refused by name (`engine:chosen value site`).

A delayed trigger with `gx_prog::delayed::FIRST` is made for the first spell of a name only ("if this is the
first time a spell you control with this spell's name has resolved this game", CR 702.192a). `Delayed.number`
holds the card number of its source, and `DELAY` makes no record while its controller has one with the same routine and
card number. The record has no end, so it is the memory of that first time: the source, a copy or a card, may be long gone.
The body reads the card number as `ctx.event_n`, and `COPY_OF_CARD` copies the card by it.

The step qualifier `gx_prog::delayed::EITHER_MAIN` is "the next main phase" (CR 505.1): the record hears the
beginning of whichever main phase comes first, so a phase that is skipped or added needs no rule of its own.

A compiled card's delayed trigger (`filter == gx_prog::delayed::PROGRAM`) with
`gx_prog::delayed::HELD` owns its own held-object set in the store's links pool
(`gx-core::trigger::held`; CR 603.7c, 400.7): `DELAY` reads the live objects of
the key's set register (`0..=5`, at most `stack_word::MAX_GROUP` = 320; more fails
by name with `ExecError::Staging`), sets `Delayed.flags` bit 4 (`link::HELD`),
and writes one `LinkSet` row (`marks::link::HELD`, `value = delayed_row`, cause
`LINK_BY_VALUE`) per member in the `DelayedAdd` batch. Each resolution owns its
own delayed row and link rows, so two pending triggers of one source never share
objects. When the record fires, `trigger::held::pend` carries only the rows of
its row whose `owner` still resolves to the same object (CR 400.7) as a live
event group with no LKI images (zero live members emits a plain `TriggerPend`).
With `gx_prog::delayed::NAMED` too, the event is about the linked object and the effect about the held ones ("return
this card when that token dies"): the record keeps both, and the held set is the trigger's group.
In a game that remembers tokens that are gone for the choice of a source of damage (`act::gone_token`,
CR 609.7a) the group also lists those of the set, behind its members, and after them one entry that is no
object: slot `0xF000` plus how many they are, incarnation `0xFFFF`. The ability is not about them, and
every reader of its members goes through `trigger::held::group_run`, which leaves them out. They are
left off where the group would be larger than 320 or where the targets and the choices pool would not keep
a free run of 32 beside it, so they stop no game.
With `gx_prog::delayed::KEEP` too, the event object of the creating trigger, when it is gone as `DELAY` runs,
is kept as it last existed (CR 608.2h): `Delayed.named_lki` names the last-known row the resolving trigger holds
and takes one reference, which `DelayedEnd` gives back. `trigger::held::pend` hands the row on as the group's one
member with its image. The compiler sets the bit for a body that makes a token copy of that object.
Such a record has `Delayed.flags` bit 6 set. In every other compiled record `named_lki` is the source (CR 603.7d):
when the spell or permanent whose ability made the record leaves while it waits, and the trigger's body reads its
source (it deals the damage, a value of it is read, or the trigger has a target, CR 702.16b), `act::delayed_source` gives the record the source's
last-known row in the same batch (`DelayedAdd`, `cause` bit 0), so the damage of a red spell is still dealt by a red
source. A source that is gone as `DELAY` runs has its row from the resolving ability. A program without such a body
(`rare::DELAYED_SOURCE`) asks nothing.
When the record ends (fire-once in `trigger::pend`, cleanup expiry in
`control::trigger::expire_delayed`, or controller departure in
`control::leave::pending`), `trigger::held::end_rows` stages `LinkClear` for
every held row of that record in the same batch; a repeating record keeps its
rows.

**Lifetimes.** Each store record has one owner that frees it:

<details>
<summary>Full numbers: algorithms, 9 rows</summary>

| Record | Freed when | Freed by |
|---|---|---|
| pending row | put on the stack or dropped (CR 603.3) | `control::trigger` (`TriggerPut`) |
| pending row | the turn ends with it unplaced (CR 725.1a) | `control::turn` |
| delayed record | a once-only trigger fires (CR 603.7b) | `gx-core::trigger`, in the observe step (`DelayedEnd`) |
| delayed record | its `expires` turn has passed (made until the end of your next turn: the first turn of its controller after `expires`) | `control::turn` at cleanup (`DelayedEnd`) |
| delayed record | its controller leaves the game (CR 800.4a) | `control::game` (`DelayedEnd`) |
| trigger record | its source's ObjRef goes stale (CR 400.7) | the `ZoneMove` fold of the source in `gx-state::emit`, which clears every row naming the old ObjRef |
| trigger record | its ability leaves the stack or its pending row is dropped, holding no `last_turn` (CR 603.8) | the `PopStack` and `TriggerPut` folds in `gx-state::emit`, which clear `on_stack` and free the row |
| trigger record | it holds only `last_turn` (`on_stack` clear) and a new turn begins (CR 603.2h) | the `TurnBegin` fold in `gx-state::emit`, which clears every row with `on_stack` clear |
| LKI held by a row | the row is freed | the LKI reference count ([D17](00-decisions.md)) |

</details>

Both frees happen inside the event's own fold, so the journal carries the
cleared rows and undo restores them. `ZoneMove` and `TurnBegin` therefore
hold `PENDING` in their write-sets ([03](03-events-journal.md), `events.toml`).
The sweep walks the used rows only, a free-mask word at a time, so a game
with no trigger record pays one word test per 32 rows per move and no scan. `TriggerPend` takes the lowest free row.

Each use of a printed once-each-turn ability in a turn is a trigger record of its
own (`trig_records`), with `TrigEntry.row` set to `0xFFFF` (or 1, 2, ... for
duplicate printed instances). A granted once-each-turn trigger instead carries a
per-grant key `(place << 13) | (ts & 0x1FFF)` in `TrigEntry.row` (`place` in
`1..=6`, disjoint from printed rows and `0xFFFF`, sharing one key across the
events of an "or" trigger at the same timestamp) and records its use in the
store's links pool as a per-turn `marks::link::TRIG_ONCE_GRANT` row (`LINK_BY_VALUE`,
owned by the holder's `ObjRef`, value the grant key; CR 113.2c, 602.5c, 613.7).
A second giver arriving after the first leaves, or a giver returning as a new
object (CR 400.7), has a new timestamp and therefore its own fresh use; a giver
that stays (or loses and regains its abilities in the same turn, CR 604.2,
613.7a) keeps its timestamp and stays spent; `TurnBegin`'s `clear_turn_marks`
frees every row next turn.

"This ability triggers only once" (CR 603.2h) is a row with `TriggerRow::once_ever`
(`Program::once_ever`), whose index entry has `flags::ONCE` and no `DELAYED`. As it triggers, its
source gets a `marks::link::TRIG_ONCE_EVER` row (`LINK_BY_VALUE`, value the routine), which lasts as
long as the object does: a copy has its own, a card that comes back has none (CR 400.7), and a
countered trigger has been spent. `trigger::again` makes no extra trigger of it. The table of links
holds 320 rows; with no free one, rows of objects that are gone are taken, and with none of these the
action is refused with a capacity error, so a mark is never the row that is lost.

The record source's slot carries a hint, facts word bit 48 `MARK_SRC`
([01](01-store-identity-zones.md) "Facts word and seat facts"): the fold that
writes a record's source sets it, journalling the slot's facts word first when
the bit is clear. A `ZoneMove` or `PushSpell` of an object whose slot lacks
the bit skips the sweep after one facts-word read, and a sweep that frees
nothing skips its write loop. The bit is never cleared by a sweep: a record
freed while its source stays leaves the bit on a living object, which costs
one walk at that object's next move and then goes with the move (it is not
carried, CR 400.7). Correctness needs only that the bit is never absent while
a record names the slot. It is engine bookkeeping, not a designation: no view
reads it, a change of it owns no facet, and the canonical blob masks it out
([12](12-state-blob.md)).
A row is live only while its source exists and its ability either fired this
turn under "only once each turn" or is a state trigger pending or on the stack.
Filling 80 rows needs 80 such abilities on distinct live objects firing in one
turn; a four-seat Commander game of 100-card singleton decks holds a handful,
so the reachable path is a mass of token copies of one such creature, which is
a counted capacity stall (the row count per game is measured at G0).

**LKI held on the stack** (D17, CR 113.7a, 608.2h). A pending row's two LKI rows pass to its
stack object: `control::trigger` emits `PushAbility`, then `TriggerPut`
naming the new object in `a`; the fold writes the subject's row + 1 into
the object's `cast_x` and the source's row + 1 into `cast_flags` bits 0 to
12 (0 none; a triggered ability object has no X and no cast flags), and
releases nothing. `PopStack` releases them. A drop (`TriggerPut` with `a`
0) releases them as before. Resolution reads a departed source's card from
the LKI it holds, never from a slot that may hold a new object. Cost: two
2-byte slot writes per put and two reference drops per pop, only for
triggered abilities; a game with no triggers never runs either.

**The facts word of a departed object** ([D-ARCH1](00-decisions.md);
CR 400.7, 608.2h). A trigger that resolves after its source left reads the
word its source had: a permanent cast with the gift promised keeps that bit
when it later leaves, so "if the gift was promised" holds at resolution. A
departing object with a nonzero word travels as the kick bits do — beside the
staged 72-byte `Lki` image, never in it: `TriggerPend` sets `pend::SUBJECT_FACTS`
or `pend::SOURCE_FACTS` (and `pend::GROUP_FACTS` for each event-group member
copy), `PendingLki` sets `pending_lki::FACTS`, `GroupLki` sets
`group_lki_cause::FACTS`, and `SourceLki` sets `source_lki_cause::FACTS`, and
four u16 words (the word, low first) follow that image; a payload without the
bit reads as it did. The store keeps the word in one entry of the LKI spill
pool (kind `FACTS`, [06](06-layers.md)), named by the row's copied entry, so
every holder of the row shares it and freeing the row frees it. A source that
was still on the battlefield when its ability went on the stack travels the
same way: `act::lki` stages the image a pending row would get, so the stack
ability and any pending holder of that departure share one row. A live object
needs no copy: a reader takes `facts[slot]` (`gx-core::facts::of` reads the
live word, then the row).

**What a departed attacker was attacking** (CR 608.2h, 113.7a, 508.7a). An
ability that reads the player or permanent its source is attacking (`GET
#ATTACKED`) reads, once the source has left, what it was attacking as it left:
a reselected target counts, and a creature removed from combat first (CR
506.4), or whose attack cost was never paid (CR 508.1k), attacked nothing. The
target plus 1 is kept in the two spare words of the row's `FACTS` entry; an
attacker's facts word is never zero, so the entry is there and the pool gives
out no other. It is written only when such an ability of that object waits as
it leaves (`SourceLki` and `PendingLki`, a cause bit; the fold reads the
combat table) or triggers on its leaving (`TriggerPend`'s `b`, read before the
batch, CR 603.10a), so no other game's bytes change. A zero word, as in a save
made before this, means nothing is known: the reader answers nothing, never
the player the object was declared to attack. A token that enters attacking
(CR 508.4) does not count as a reader, since its text falls back to another
defender and its controller then chooses.

Not built: a `CeRecord` holds no LKI row, and the
`chars` spill chain is not copied into the store's pool (nothing builds one
yet).

**Player event subject on the stack** (D-M5, CR 603.2, 120.3, 603.10a). For a
non-batch trigger, `trigger::record` (`trigger::player`) stores the player the
event named as `seat + 1` (0 for none or `SEAT_NONE`) in byte 0 of
`Pending.reserve`: the event row's own `seat` for a player event, and for an
object event the controller the object had at the event, read from `chars` as
the batch found it (the pre-batch view in phases 2 and 3, the live one in
phase 4 — CR 603.10a look-back, 608.2h). When `TriggerPut` places the ability
on the stack with `subject_lki == NO_LKI` and byte 0 non-zero, it writes
`reserve & 0xFF` (seat + 1) to the stack object's facts word `REF_SEAT`
(D-ARCH1), leaving `cast_x` 0 (no LKI row), so `PopStack` releases no LKI row
and `CopyStack` carries the seat with the facts word (`COPY_MASK`) without
taking an LKI reference. A subject that departed holds its LKI row in `cast_x`
instead, and that row carries the controller it had then, so `resolve_ctx`
reads the seat from it. Either way `resolve_ctx` places the seat in
`ctx.event_a` when `linked::named` gives nothing, leaving `ctx.x` at 0. A
batch row names no player — it fires once for the whole batch (CR 603.2c) — so
it writes 0, and a compiled body that reads `PlayerRef::EventSubject` on a
batch trigger is refused (`engine:event subject on a batch trigger`). Cost:
one kind match per match, one facts load at put and one at resolve, with none on
a spell or activated ability.

<details>
<summary>The player each trigger event names</summary>

| `On` | Event row | Player |
|---|---|---|
| `Enter`, `Die`, `Leave`, `LeaveAlive` ("without dying": every class off the battlefield but `Die`, CR 700.4), `ToExile` (its operand holds the zones it hears a move out of; it looks back when they include the battlefield or a graveyard, but not when it hears every zone, CR 603.6c, 603.10a), `LeaveToHand`, `ToGraveyard`, `Discard`, `Unattached` | `ZoneMove`, `Unattach` | the object's controller at the event (a discard's is the discarding player, CR 701.9a) |
| `Attacks`, `Blocks`, `Tapped` | `DeclareAttacker`, `DeclareBlocker`, `Tap` | the object's controller at the event |
| `Transforms`, `TurnedFaceUp` | `SetFace`, `TurnFaceUp` | the permanent's controller; the row's own seat test reads who turned it face up, the event's `seat` (CR 708.7) |
| `Plotted` (CR 702.170a, listed from exile) | `LinkSet` of the plot mark | the card's owner |
| `EntersAttacking` (CR 508.4) | `DeclareAttacker` marked entered; `Attacks` never hears that row (CR 508.3a), and a creature that attacks nothing writes none (CR 508.4a) | the object's controller at the event |
| `Mills` (CR 701.17a) | `ZoneMove` with cause `Mill`, one per card, to any zone a replacement sends it (CR 701.17c); a card put into a graveyard from a library in another way (a surveil, "the rest into your graveyard") is not heard | the card's owner, whose library it was |
| `PlayerBecomesTarget` (CR 115.1) | an `Act` of action `PLAYER_TARGETED` (never written, as `BECOMES_TARGET` is not), one per player a spell or ability targets or is changed to target; the filter of its other object is over that spell or ability, which its pending row keeps as the event's other object ("counter that spell") | the targeted player |
| `Activated` (CR 602.2, 606.1) | an `Act` of action `ACTIVATED` (never written), staged as the activation is complete and only when some program hears it; it names the source, the ability on the stack and its sort: a loyalty ability, or the keyword it is printed as (`gx_prog::spell::ability_sort`, which the program answers for a routine, `Program::ability_sort`). A mana ability makes one only when it has such a keyword, and only a trigger that names the keyword and doesn't leave mana abilities out hears it (CR 605.1a); a trigger that would hear any other is refused. A copy of an ability isn't activated (CR 707.10) | the player who activated it |
| tapped for mana, by a trigger that adds none (CR 106.12a, 605.5a) | the same `Act`, of the sort `TAPPED_FOR_MANA`, staged as the mana ability ends and only when it made mana; a source that its own cost takes is heard as it leaves. The ability waits on the stack; one that adds mana runs at once (605.4a) |
| `Cast` | `CastCommitted` | the spell's controller, which is its caster (CR 601.2a) |
| `Damage` | `DamageDealt` | a player recipient's seat; an object recipient's controller (CR 120.3) |
| `Draw`, `GainLife`, `LoseLife` | the same kind | the row's `seat` |
| `Step` | `StepBegin` | the step's player: the row's `seat` (CR 503) |
| `ManifestDread`, `RingTempts`, `Proliferates` (CR 701.34a, also when nothing was chosen) | `Act` | the row's `seat` |
| `Shuffles` (CR 701.24a) | `Shuffle`, one per time a library is shuffled: two effects that shuffle one library at the same time are two, though the library is shuffled once (CR 701.24f); also a library of one card or none (CR 701.24e), and also when the card to be shuffled in went elsewhere (CR 701.24c) | the player whose library it is |
| `CompletesDungeon` (CR 309.7) | `Designate` of the seat's count of completed dungeons | the seat |
| a batch of any of these | — | none: the row fires once for the batch (CR 603.2c) |

</details>

**The stack object says its kind.** A pending row
from a program entry carries `pflag::PROGRAM`; its `PushAbility` sets the
object's `cast_flags` bit 14 (`push_ability::PROGRAM`). `Resolve` and the
priority frame pick the routine by the object's kind
(`control::resolve::effect_of`): a spell its spell routine, an activated
ability its ability's effect, a compiled trigger its row's effect, and a
stub's trigger (whose `stack_ability` is an index into its source's stub
list) none, so a routine id never reaches another kind's table.

### Read-sets and write-sets

<details>
<summary>Full numbers: read-sets and write-sets, 6 rows</summary>

| Element | Reads (facets) | Writes (facets) |
|---|---|---|
| observe, others | `trig_index` (view); the subject's signature (`CHARS_TYPES`, `CHARS_ABILITIES`, `CONTROLLER`, `ZONE`) and the filter's `ctx_reads`; `PENDING` (trigger records) | `PENDING` (through `TriggerPend`) |
| observe, look-back (phase 2) | `trig_index` and `chars` as of the batch start | the `Scratch` match list; `PENDING`, `LKI`, `DELAYED` in phase 3 (through the members' folds, `TriggerPend`, `DelayedEnd`) |
| condition (CR 603.4) | the routine's read-set | none |
| `control::trigger` | `PENDING`, `TURN` (APNAP), the cast stages' read-sets | `STACK`, `PENDING` (through `TriggerPut`) |
| `DelayedAdd`, `DelayedEnd` | none | `DELAYED` |
| index pull for a slot | `ZONE`, `CHARS_ABILITIES`, `PHASING`, `FACE_DOWN`, `DELAYED` | `trig_index` (view) |

</details>

### Incremental behaviour

![Life of a trigger record: absent, live, pending, on the stack](img/08-trig-life.svg)

Presence depends on the source's zone, abilities, face-down status and
phasing, or on a delayed record. A pull refreshes the entries of a slot whose
dirty bits meet those facets, and the delayed entries when `DELAYED` has a new
generation. **Quiet refresh:** a stale index keeps its bytes when `DELAYED`'s generation equals view word 12
(its value at the last build) and no slot the dirty summary names with a dirty
input, or its owed set names ([03](03-events-journal.md#incremental-behaviour):
a take by another view, or `chars` flipping the slot's `LOST_ALL` flag or
changing its copy value), was a
source then (its per-object head is set) or is one now (on the battlefield,
not phased out or face down, not stripped of its abilities, with a triggered
ability on its ability face). A move of a slot that is not and was not a source costs one test; a
rebuild runs only for a source. It has three forms (`trig_index::rebuild`, #6611), and all
three write the same bytes: **full**, for an index never built or owed a rebuild, scans the
active zones; **slots**, when a slot's inputs moved, relinks only the old sources and the dirty
slots; **delayed**, when only `DELAYED` moved, rewrites only the delayed entries. A game of creatures with no
triggered abilities pays a walk over the dirty summary per zone move, not a
memset and a scan of S. The subject filter runs at observe time, so a subject's change of
controller or type never touches the index.

<a id="ability-face"></a>**Ability face.** The triggered abilities a source lists, and the activated ones
`act_sets` and `Activate` read, are those of one (card, face),
`gx_view::chars::ability_face`: none for a face-down permanent (CR 708.2a);
the copiable values `chars` computed when a copy effect exists (707.2,
613.2a; a face-down copy keeps its profile, 708.10); else the slot's card
and up face, so a transformed or flipped permanent lists its back or flipped
face (712.6d, 710.1a). Whether a copy effect exists is bit 2 of `ce`'s
`SPECIAL` header word, which `ce`'s build writes. Cost: a game with no copy
effect reads only the slot record the walk already holds; with one, one
4-byte `chars` read per listed slot. A face change is a source change with
no scan: `TurnFaceUp`, `TurnFaceDown` and `SetFace` write `CHARS_BASE`, a
`SLOT_INPUTS` facet, and `chars` owes a slot whose copy value changed
(one u32 compare per committed entry), so a copy effect that begins or ends
relinks for that slot.

### Cost and allocation

- One observe per event and phase: one AND and one branch when nothing
  listens; one pull per phase per batch, one compare when current.
- k candidates: k signature tests (2 to 4 instructions), residual ops for those
  that pass, a condition routine for those with an intervening "if".
- Placement: O(pending) plus one decision per seat with two or more triggers.
- Pull: O(entries of each dirty slot), through `by_object` and `next`.
- Allocation: none. A full pending area, delayed table or trigger record table is a
  counted capacity stall with the event that caused it, never a dropped
  trigger. At four seats that is the 216th waiting trigger.

### Invariants and verify

- `verify` rebuilds `trig_index` from every object in every zone and every
  delayed record, and compares `live`, `kinds` and every bucket.
- `verify` also recomputes, for each event batch, the full set of matching
  abilities by scanning every object (pre-batch for look-back kinds) and fails
  if the observe step found a different set. phase.rs checks only for stale
  off-battlefield entries, in debug builds
  ([trigger_index.rs:35](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/trigger_index.rs#L35)).
- `emit` never reads `trig_index`; the look-back observe of a batch finishes
  for every member before the batch's first emit, and the after-write observe
  starts after its last.
- A phase-2 match list or LKI copy in `Scratch` never outlives the step it was
  made in.
- Pending order equals emit order; placement order is a function of the
  pending order, APNAP and the seats' actions only.

### Failure modes

<details>
<summary>Full numbers: failure modes, 9 rows</summary>

| Case | CR | Handling |
|---|---|---|
| A creature and the creature with "whenever another creature dies" die together | 603.10a | phase 2 observes the whole batch against the pre-batch index and `chars` |
| A lord dies with the creatures it pumps | 603.10a, 608.2h | each member's LKI is copied in phase 2, so it shows the pumped values |
| A trigger's source leaves before it goes on the stack | 603.3a, 603.10 | the pending row keeps the source LKI and the controller from the event |
| An event replaced so that it never happens | 603.2g | observe runs only for events `act` emitted |
| Intervening "if" false at resolution | 603.4 | Resolve frame removes the ability, does nothing |
| A state trigger's state still true after it resolves | 603.8 | triggers again at the next idle `Sba` frame |
| A trigger with no legal targets | 603.3d | removed from pending, never on the stack; one whose last candidate leaves with a seat mid-choice is popped from the stack with its chosen targets released |
| "Do this only once each turn" | 603.2h | `last_turn` in the store's trigger record |
| `verify` or undo after a delayed trigger was created | 603.7 | the delayed record is in the store, so the rebuild and the rollback both keep it |

</details>

### A spell that was given cascade (CR 702.85a, 113.10)

"Whenever you cast a spell with cascade" asks what the spell has as it is cast, not only what its face prints. An
ability that gives cascade to a player's spells is itself a cast row that reveals and casts, so the compiler marks it
(`gx_prog::spell::this::GIVES_CASCADE`). A row whose filter asks for cascade and whose spell prints none walks the
candidates of the same cast for a marked row that hears it (`gx-core::trigger::program::given_cascade`): static givers
and delayed "the next spell" givers alike, in any order. A spell that prints cascade, and a row that does not ask,
never walk.

## How the reference engines do it

![One square per gorge rule id over CR 603, coloured by status.](img/08-gorge-cr603.svg)

| Engine | Where | Approach | Verdict | Evidence |
|---|---|---|---|---|
| gorge | [`checkTriggers`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/trigger_match.go#L1027), [`checkTriggersNow`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/trigger_match.go#L1037), [`checkFaceTriggers`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/trigger_match.go#L1431), [`putTriggersOnStack`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/trigger_queue.go#L101), [`trigZoneSkipVerify`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/trigger_zoneskip.go#L68) | walks objects with a per-event-kind compiled interest mask and zone skip masks; for a battlefield departure it builds an observer engine over a pre-departure copy of the game and walks that | partial | Look-back over a whole simultaneous batch follows (603.10a). 603.3b is partial: no state-based check between seats' rounds. 603.10d deviates (Kharn-style controller unread); 603.10e not implemented. The zone-skip masks are verified against the full walk in a test mode. |
| Forge | [`resetActiveTriggers`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/trigger/TriggerHandler.java#L188), [`runWaitingTrigger`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/trigger/TriggerHandler.java#L287), [`canRunTrigger`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/trigger/TriggerHandler.java#L384), [`addAllTriggeredAbilitiesToStack`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/zone/MagicStack.java#L825) | rebuilds a flat list of active triggers with `forEachCardInGame`; each waiting event tests every active trigger's mode, then requirements; look-back triggers are skipped for cards not in the last battlefield state | partial | 603.3b correct: players in turn order from the active player each order their own. 603.8 correct: an `Always` trigger already on the stack does not trigger again. Cost: every event tests every active trigger. |
| XMage | [`checkTriggers`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/TriggeredAbilities.java#L102), [`checkTrigger`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/TriggeredAbilities.java#L220), [`checkStateTriggers`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/TriggeredAbilities.java#L80), [`checkTriggered`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L2343) | every triggered ability is tested per event (`checkEventType` first); leaves-the-battlefield triggers take the source from the battlefield LKI map | partial | 603.4 correct: the intervening "if" is checked at trigger time and at resolution ([L74](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/TriggeredAbilityImpl.java#L74), [L260](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/TriggeredAbilityImpl.java#L260)). 603.3b correct: players from the active player, each picking one at a time. State triggers are scanned in full at every check. |
| phase.rs | [`trigger_index.rs`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/trigger_index.rs#L1), [`keys_from_event`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/trigger_index.rs#L491), [`candidates_for_event`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/trigger_index.rs#L1215), [APNAP rank](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/triggers.rs#L4606) | an event-keyed index of battlefield permanents, rebuilt at the end of layer evaluation with best-effort incremental hooks; candidates outside the battlefield are found by other paths | partial | The index over-approximates by an exhaustive match with no wildcard, which is sound. Its own module comment records an unfound maintenance defect: stale entries are filtered by live zone, and the fix covers only the trigger path. |

Probe work per event, on a board with T triggered abilities among N objects:

| Engine | Work when no trigger matches | Look-back mechanism |
|---|---|---|
| gaussian | 1 AND and 1 branch (plus a pull compare for look-back kinds) | look-back observe before the next pull, LKI records |
| gorge | walk of objects whose interest mask has the kind | an observer over a copy of the game |
| Forge | every active trigger (T) | last battlefield state collection |
| XMage | every triggered ability (T) | LKI map by zone |
| phase.rs | bucket of battlefield permanents, plus other paths | zone-change records |

## What we take and what we avoid

- Take phase.rs's over-approximation rule: an entry may register in more buckets
  than it needs, never fewer; the deriver is an exhaustive match.
- Take gorge's batch look-back and its verify-checked skip masks.
- Take Forge's and XMage's APNAP placement loop as written.
- Avoid copying the game to look back; avoid best-effort maintenance with a
  silent fallback; avoid scanning every trigger per event.

## Scenarios

<details>
<summary>Full numbers: scenarios, 10 rows</summary>

| Scenario | Proves |
|---|---|
| Board wipe kills four creatures and a "whenever another creature you control dies" creature: it triggers three times | 603.10a, 603.2c |
| Wrath of God destroys Blood Artist and three other creatures: one batch; phase 2 matches Blood Artist's look-back entry (it and each other creature dying) against the pre-batch index for all four `ZoneMove`s, so it triggers four times with its LKI as source | 603.10a, 603.6c, 603.3a |
| A "whenever a creature enters" creature enters in the same batch as another creature: phase 4 sees both | 603.6a, 603.2 |
| Two seats each have two upkeep triggers: AP orders and stacks first, NAP second, NAP's resolve first | 603.3b, 101.4 |
| Intervening "if you have 10 or more life" with life dropping before resolution: does nothing | 603.4 |
| "At the beginning of the next end step, return it": the object blinked meanwhile is not returned | 603.7c, 400.7 |
| State trigger "when you control no creatures" with a creature that keeps dying: triggers once per stack exit | 603.8 |
| "When you do" reflexive trigger after a paid optional cost | 603.12 |
| A trigger with only illegal targets is removed and never resolves | 603.3d |
| Damage prevented to 0: "whenever dealt damage" does not trigger | 603.2g, 120.8 |

</details>
