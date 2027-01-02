# Combat

Combat is five step frames under one `Turn` frame, plus a `CombatDamage` frame
that runs once or twice. Declarations are **legal by construction**: a seat
declares one creature per action ([D16](00-decisions.md)), each action is one
`DeclareAttacker` or `DeclareBlocker` event written to the combatant table, and
exec offers an option only when some completion of the declaration still obeys
every restriction and the maximum number of requirements (CR 508.1d, 509.1c).
The maximum comes from a min-cost flow whose nodes and arcs live in `Scratch`
([D2](00-decisions.md)), never from listing declarations.

Damage leaves the frame as one event batch per damage step ([CR
120](../rules/120-damage.md)). Terms: [glossary](../glossary.md).

## Rules designed here

<details>
<summary>Full numbers: rules designed here, 7 rows</summary>

| CR | What this doc designs | Rules doc |
|---|---|---|
| 506.1 to 506.8g | combat phase steps, who attacks whom, removal from combat, "alone", "had to attack", combat timing permissions | [506-combat-phase.md](../rules/506-combat-phase.md) |
| 507.1, 507.2 | choosing the defending player | [507-508-declare-attackers.md](../rules/507-508-declare-attackers.md) |
| 508.1 to 508.8 | declaring attackers, attack costs, entering attacking, reselecting | [507-508-declare-attackers.md](../rules/507-508-declare-attackers.md) |
| 509.1 to 509.4b | declaring blockers, block costs, block triggers, entering blocking | [509-declare-blockers.md](../rules/509-declare-blockers.md) |
| 510.1 to 511.3 | damage assignment, first and double strike, end of combat | [510-511-combat-damage.md](../rules/510-511-combat-damage.md) |
| 702.2, 702.4, 702.7, 702.19, 702.22 | deathtouch lethal, the two damage steps, trample, banding | [702-a-combat-damage.md](../rules/702-a-combat-damage.md) |
| 702.3, 702.9, 702.13, 702.14, 702.17, 702.28, 702.31, 702.36 | evasion and declaration restrictions as checks | [702-a-evasion.md](../rules/702-a-evasion.md) |

</details>

## HLD

### Context

![How the combat frames use the solver, choose, act and the combatant table](img/10-combat-context.svg)

Combat owns no view. Its canonical state is the combatant table in the store;
its inputs are read at fixed points (the start of a declaration and the start
of each damage step), so caching them would cost more than recomputing them
once. The solver's graph is working memory in the caller's `Scratch`.

### Flow

![The DeclareAttackers frame from push to the Priority frame](img/10-combat-attackers-flow.svg)

The frame opens an event batch and an undo mark at CR 508.1a
([D6](00-decisions.md)), so a cost that cannot be paid rolls the whole
declaration back. Each action declares one creature and its target (508.1b);
a whole-board form from a client arrives as one `apply_run`. Finishing taps
the attackers (508.1f), pays costs (508.1g to 508.1j), and closes the batch, so
attack triggers are observed once, with every attacker known (508.1m, 508.2).
`DeclareBlockers` mirrors this per defending player in APNAP order (CR 509).

A chosen creature gets its combat row and status bit as it is chosen, but it is attacking
or blocking only once the whole cost is paid (508.1k, 509.1g). Nothing more is stored for
that: a frame at its payment stages (`MANA`, `PAY`) says that its creatures do not count
yet (`gx_state::event::emit::unpaid`), and `chars`, `ce` and the static filters read the
status through it (`Facts::status`). The frame is no facet, so the slots in combat are set
dirty where the answer changes: as the payment begins, as it ends, and in a rollback
across either. The offer of one more attack or block asks about the payment too, so where
something reads a combat status the creatures chosen before are out of combat for that
question, by events under an undo mark (`combat::afford::unpaid`). The frame stays as it
is there: its stage is part of the control facet, whose generation is the decision's tag.
Taking them out and back costs two refreshes of the views, so a listing does it once: it
keeps its attacks and asks about all their costs together (`combat::afford::offers`), and
it counts once what mana the blocks could be paid with (`combat::afford::Blocks`).

Triggers fire at the end of the declare frames, from the closing batch
([03](03-events-journal.md#event-batches), phase 4). Exalted (702.83) is a
`DeclareAttacker` entry with a batch test: exactly one attacker declared in
the batch (attacks alone, 506.5), once per instance. Frenzy (702.68) is an
`Act{BlockersDeclared}` entry: the `DeclareBlockers` frame's closing batch
carries one `Act{BlockersDeclared}` per defending seat, and the entry fires
when its source's combatant row has no block pair (509.1h).

A `DeclareAttacker` or `DeclareBlocker` with the `entered` flag (508.4, 509.4)
writes `COMBAT` but is never "declared": attack, block and exalted entries skip
it (508.3a, 509.3a). The step frame then pushes `CombatDamage` for the
first-strike step if any combatant has first or double strike, then for the
regular step (510.4).

### Decisions

<details>
<summary>Full numbers: decisions, 7 rows</summary>

| Decision | Chosen | Alternatives | Why (refs) |
|---|---|---|---|
| Declaration shape | One `Choose` per candidate creature, slot order, with a *finish* option; one `DeclareAttacker` or `DeclareBlocker` event per action, into the combatant table | One decision listing every declaration; one pair list validated at submit (gorge, Forge, XMage) | Declarations are exponential in creatures. Validate-at-submit lets a seat build an illegal declaration (CR 508.1, 509.1 then reverse it per CR 734); offering only extendable options makes every action legal, which search and scenarios need. [D16](00-decisions.md). |
| Finding the requirement maximum | Min-cost flow over the pair graph in `Scratch`; branch only on attackers with a minimum blocker count; checks the solver cannot model are refused at compile | Bounded branch-and-bound (gorge), exhaustive search with memo (phase.rs), local per-creature tests (Forge, XMage blocks) | Flow is exact and polynomial for capacities and covering rewards, which is nearly every printed requirement. A node budget that gives up early answers the wrong maximum silently. |
| Requirements that need a cost | Not counted as "able" for M; still legal to declare | Count them (would force payment) | CR 508.1d and 509.1c: a player is never required to pay a cost to satisfy a requirement. |
| Removal from combat | a combatant's `ZoneMove` or `ControlChange` clears its combat status in its own fold (03); a `RemoveFromCombat` event only for explicit removals: an effect's op, type loss (the combat check below), `PhaseOut`, the regeneration routine | Lazy checks at damage time (gorge partly); derive emitting it | CR 506.4 removes immediately; a view never writes, so only folds, `act` and ops clear it. A zone move or control change already resets the slot, so a second event would only duplicate that write. |
| First strike participants | an `fs_snap` bit in each combatant row, set as the first damage step begins | Re-read keywords at each step (wrong for 702.7c), "dealt first-strike damage" list (Forge) | CR 510.4 names the state as the first step began, plus current double strike; a row bit scales with the table at any seat count. |
| Damage assignment shape | Sequential `Choose` of an amount per recipient, bounded by legal remainders | One decision per division (C(P+k-1, k-1) actions) | Each decision has at most P+1 actions; trample's lethal-first rule (702.19b) is a bound on the remainder, so 510.1e cannot fail. |
| Batch | Every assignment of one damage step goes into one event batch of `DamageDealt` events | One batch per creature | CR 510.2 simultaneity; 120.9 and 120.10 read the batch. |

</details>

## LLD

### Data

![CombatHeader, 20 bytes at four seats](img/10-combat-header.svg)

The combat header is 16 bytes plus N seat masks: `attacked_seats` holds one
seat mask per seat, so it is 20 bytes at four seats and 24 at eight. The spec
above is the four-seat form; the store sizes the region 16 + N.

![Combatant, 16 bytes](img/10-combatant.svg)

![BlockPair, 4 bytes](img/10-block-pair.svg)

An attacker's row keeps its defending player (`defending`, seat + 1; CR 508.5): the seat it
attacks, or who controlled the planeswalker or protected the battle when it was declared, entered
attacking (508.4) or was moved (508.7a). Nothing else writes it. When the attacked permanent leaves
combat or changes hands, the creature goes on attacking nothing (506.4c), and that player is still
its defending player: abilities name them, trample over planeswalkers assigns to them (702.19e),
and they are who may block it (our reading of 506.4c, "it may be blocked", with 802.4a). A
creature put onto the battlefield blocking has no such exception (506.3e). A seat that left the
game is no player (800.4a). `combat::defended::defending_player` is the one reader; for an ability
whose attacker attacks no more it reads what the ability keeps ([08](08-triggers.md#algorithms)).

Every width scales with the seat count S
([01](01-store-identity-zones.md#byte-ledger) gives S and every row's bytes).
The combatant table holds S/4 rows and as many block pairs; row indexes are u16.
A combatant or block pair past S/4 is a capacity stall, counted, never a silent
drop; G0 measures the largest token combat in the corpus against it. An attacker that
leaves combat leaves a *left row* at the END of the table: the creature and the player it
was attacking, still its defending player (508.5). The header's count is that of the
combatants alone, and every other field of a left row is 0, so no reader takes it for a
combatant. Where the two ends meet a combatant takes the place of the oldest left row: left
rows never cause a stall. They go as the combat phase ends, early or not, and with the
attacking or the defending player who leaves the game (800.4a). An object's
combat role is the attacking and blocking bits of its slot status; its row is
found by a scan of the live rows, which number a few dozen in a typical combat.
An attacked planeswalker or battle has its own `ATTACKED` row, written by the
`DeclareAttacker` fold that targets it (one row however many attackers it
has; none when the object already has a row), so the combat check can see it
stop being one (506.4, 508.1b); damage reaches an attacked object only while
that row is in combat (506.4c). A battle's protector is stored per slot in
`Slot.cmdr` bits 2-5 (`designation::PROTECTOR`, CR 310.9): its protector cannot
attack it, any other player for whom the protector is a defending player may
attack it (including a Siege's own controller, CR 310.9b), and the protector
alone is the defending player who blocks for it (CR 310.9c, 310.9d). The
`DeclareBlocker` fold refuses a second pair of one
blocker with one attacker (509.1a). The table is cleared when the combat
phase ends (CR 511.3). Exceeding a capacity
is a counted capacity stall, never a silent drop.

The three combat frames (04's frame table rows):

![DeclareAttackers frame, 32 bytes](img/10-frame-attackers.svg)

![DeclareBlockers frame, 32 bytes](img/10-frame-blockers.svg)

![CombatDamage frame, 24 bytes](img/10-frame-damage.svg)

A `CombatDamage` frame begun with P block pairs carries, after its record,
one `u16` per pair padded to 8 bytes (none when P is 0): the amount the
attacking seat chose for that pair's blocker, plus one, 0 while unchosen
(`control::combat::assign`). The amounts wait there while the step's
`Choose` decisions are answered, so every assignment is still one batch.

Solver working memory, in `Scratch`:

![Flow node, 12 bytes](img/10-flow-node.svg)

![Flow arc, 12 bytes](img/10-flow-arc.svg)

The graph has at most S nodes and 8S arcs (01's `Scratch` rows give the
bytes). `Scratch` is per thread, owned by the caller of `step()`,
never forked ([D2](00-decisions.md)).

### Algorithms

**Checks.** `gx-compile::keyword` and `gx-compile::routine` turn every combat
restriction, requirement and cost into a check record of one of these kinds, and
`gx-compile::combat` turns a card's `Rule::DeclareCost` into an
`AttackCost` / `BlockCost` record of the face's `Row::combat` (CR 508.1g-h, 509.1d):
its scope and its two filters say which declarations it is for (the source, its host or a
set attacks, whom it attacks, which attackers are blocked), its pips and `each` × `times`
what is paid. `combat::checks::costs` is the one reader: it reads the number once, as the
active checks are collected, and says apart "nothing is asked" and "{0} is asked"
(CR 118.5). `gx-compile::combat` turns a `Change::BlockedBy` into a `CantBeBlockedBy` record (CR 509.1b): the one
restriction whose filter has no `chars` bit left to hold. A `Change::MaxBlockers`
("can't be blocked by more than N creatures", CR 509.1b) is a `MaxBlockers` record
with N in its first pip byte.
A static "is goaded" (`Rule::Goad` of a static, CR 701.15b) is two rows: the part
`MUST_ATTACK`, and a `GoadedBySource` record (kind 11) over the same scope, which
`combat::checks::goads` reads beside the goads of effect records: the goader is the
controller of the check's source now, one goad for each player however many statics
or effects of theirs hold (CR 701.15d), and it ends with the static. It is the one
reader: `combat::require::pref` asks it for requirements, and a trigger's filter asks
it "is this creature goaded" (`atom::GOADED`, `defender::GOADED`), of an attacker or
the source of combat damage only. Last known information does not keep the answer, so
the compiler refuses the question everywhere else.
A check's `flags` carry a game-state condition (CR 611.3a): `SOURCE_UNTAPPED`
(CR 110.5) and `SOURCE_ATTACKING` (CR 506.4) are read by `combat::checks` when it
collects the checks at a declaration step, and a check whose condition fails is
not collected at all, so it neither forbids, requires nor charges.

<details>
<summary>Full numbers: algorithms, 12 rows</summary>

| Kind | Scope | Example rules | Solver model |
|---|---|---|---|
| `AttackForbid(subject, target filter)` | pair | defender (702.3), "can't attack you" | edge removed |
| `BlockForbid(attacker, blocker filter)` | pair | flying, fear, shadow, landwalk (702.9 etc.) | edge removed |
| `AttackRequire(subject, target filter)` | creature | "attacks each combat if able", goad | reward on the creature's edges to matching targets |
| `BlockRequire(blocker, attacker filter)` | creature | "blocks each combat if able", lure (all able creatures block it) | reward on the blocker's edges |
| `BeBlockedRequire(attacker, min)` | attacker | "must be blocked if able" | reward on the first unit (or the first `min` units) into the attacker |
| `BlockerBound(attacker, min, max)` | attacker | menace (702.111), "can't be blocked by more than one" | arc capacity `max`; `min` handled by the branch |
| `BlockCapacity(blocker, n)` | blocker | "can block an additional creature"; "... for each Equipment attached to it" (509.1a) | source arc capacity `n`; a counted `n` (`BlockExtra` with `times` 1) is counted once, as the checks are collected |
| `Despite(who, what)` | pair | "creatures with swampwalk can be blocked as though they didn't have swampwalk"; "can block creatures with shadow as though it had shadow", "as though they didn't have shadow"; "tapped creatures you control can block as though they were untapped" (609.4, 702.28b) | tapped: only the creature's being tapped is passed over (`block::pairs::blocker_ready`); landwalk: asked only when it bars the block, and passed over; shadow: asked whenever the attacker has it, since a blocker with shadow can't block an attacker read as having none; every other bar stays |
| `CantAttackUnless(who, player)` | pair | "can't attack unless defending player is poisoned", "... unless you control more creatures than defending player", "can't block unless ... than attacking player" (508.1c, 509.1b) | what the player is is asked as of a target player (`target::quality`), of the defending player for an attack and of the active player for a block; edge removed when they are not |
| `CantAttackUnless(who, player)` with `DEFENDER_CONTROLS` and `PLAYER_ONLY` | pair | "can't attack a player it has already attacked this turn": such a player, and not their planeswalkers (508.1b, 508.1c, 508.6) |
| `Company(role, who, least, most, by)` | declaration | "can't attack alone", "can only attack alone" (506.5), "no more than two creatures can block" | the whole declaration judged as one set: see "Company" |
| `AttackCost`, `BlockCost` | pair | propaganda-style taxes (508.1g-j, 509.1d-f) | legal edge; no reward until the seat chooses to pay it, then a free edge with its reward |
| `CantBeBlockedBy(who, by)` | pair | "can't be blocked by ...", also "... by creatures the monarch controls", "... as long as defending player controls an artifact land"; "can't block creatures with power greater than this creature's" (509.1b) | edge removed when the scope covers the attacker, its `who` it passes and its `by` the blocker; a `by` that asks a player (`Check::asks_player`) is asked of the player who controls the blocker, with the flag `UNLESS` the edge is removed when they are not so; a number of the source, or of the object it is attached to (`operand::kind::HOST`), is read as blockers are declared, and a source attached to nothing gives no match |
| `AttackHostController(who)` | creature | "all creatures attack enchanted creature's controller"; "attacks an opponent with the most life among your opponents" (508.1d) | reward on the edges to the host's controller, or, when its `by` asks a player, to each player who is so |
| `CantAttackYou(who)` | pair | "can't attack you", "... planeswalkers you control", "... planeswalkers of a subtype you control" (508.1c) | the edges to the check's controller, or (`PERMANENTS`) to those of their permanents that pass `by`, are out; `who` may read the choice made for the source |
| `MaxBlockers(who, n)` | attacker | "can't be blocked by more than N creatures" (509.1b) | a block is offered only while the declared blockers of the attacker are below the least `n` of the checks that cover it and whose `who` it passes; a menace attacker with no blocker yet needs room for two (702.111b), so both together make it unblockable |
| `AttackNearest` (21) | global, a creature filter | 508.1c, 802.3a: only the next living opponent on the side the source chose, and their planeswalkers, can be attacked | the edges to every other defender are out |
| `AttackDespite(who, what)` (23) | pair | "can attack as though it had haste", "... any player other than you as though they had haste", "can attack players who attacked you during their last turn as though it didn't have defender" (302.6, 609.4, 702.3b) | the creature is a candidate, and only the edges to the players its `who` names are in (`OR_PLANESWALKERS`: with their planeswalkers); a player's own last turn is `span::OWN_LAST_TURN` over the mask of whom they attacked |
| `OnlyTheseAttack` (26) | global, of an effect | "only the chosen creatures can attack during that combat phase", "only creatures in the pile of their choice can attack this turn" (508.1c) | every creature that is not in the set the effect locked has no edges; a set that is empty, or whose creature left (400.7), still bars all others, so such a record is never taken back as empty; of two, a creature must be in both |

</details>

The rows are the solver's models. The check kinds the program carries are
`gx_prog::combat::Kind`, and their names differ from these.

**Landwalk** (built, w7-mech; extended for layer-6 grants and non-basic
variants, CR 702.14a, 702.14b, 702.14c, 613.1f). Landwalk is a `BlockForbid`
whose blocker side is the defending player: a landwalk byte packs basic land
types (Plains, Island, Swamp, Mountain, Forest) in bits 0 to 4 and a non-basic
variant code in bits 5 to 7 (1 nonbasic, 2 legendary, 3 snow, 4 Desert, 5 snow
forest, 6 snow swamp, 7 artifact). Printed landwalk sits in `Face::landwalk`
beside `kw::LANDWALK` (read when the attacker has not lost all abilities,
613.1f), and layer-6 grants ride in `Op::AddKeywords` (`LANDWALK_ARG`, bits 48
to 55) and are recorded in `chars_spill` (`chars_spill_kind::GRANTED_LANDWALK`,
surviving an earlier `RemoveAll` per 113.10c and revoked by a later
`RemoveAll` or `RemoveKeywords(LANDWALK)`). `combat::block::can_block` refuses
every blocker of an attacker whose printed or granted landwalk matches a
phased-in land the defending player controls. The lands' types, supertypes and
subtypes are read from `chars` (205.3, 205.4, 613.1d), so type-changing effects
count. Not built: dynamic chosen-land-type and shared-land-type landwalk
(refused `engine:landwalk variant`).

![The landwalk check in blocker legality](img/10-combat-landwalk.svg)

A check kind outside this table makes `gx-compile` refuse the card by name.
These are the kinds behind the named checks of the keyword expansion
contract in [IR, program and filters](02-ir-program-filters.md): flying's
`BLOCK_EVASION_FLYING` is a `BlockForbid` whose blocker clause is a signature
test on the flying and reach bits. The solver reads signatures from `chars`
in `derived`; it caches nothing there.

Protection from a quality (CR 702.16f) is the same pair test: the attacker's
protection byte holds colours and everything inline, and bit 6
(`PROTECTION_FILTERED`) adds the printed filters `Program::protection_filters`
serves, read by `gx_view::chars::protected_from` against the blocker's entry
on a cold path, so a block pays one bit test while the bit is clear.
Targeting, damage prevention and attachment call the same helper.

**Requirement maximum (CR 508.1d, 509.1c).**

![How the solver computes M from requirements: reward arcs, min-cost flow, 2^k cases](img/10-combat-requirements.svg)

The graph runs from a source to each blocker (capacity n), from blocker to
attacker for each legal pair, and from each attacker to the sink (capacity max).
With no requirement, every locally legal option is extendable except under
menace and count bounds.

Rewards are cost -k on an arc that obeys k requirement units at once (a blocker
under "blocks each combat if able" and "must block this creature" blocking that
creature weighs 2), so the flow's cost counts requirements, not arcs; each
attacker with a minimum blocker count that a reward touches gets two cases, 0 or
at least `min`; successive shortest paths stop at the first non-negative path,
and M is minus the best cost over the cases.

```text
extendable(prefix, option):
  T = taxed edges the seat has chosen to pay in prefix and option
  fix every decided creature's edges to its chosen value, and option for this one
  M_T = the maximum with T's edges free and rewarded, other taxed edges unrewarded
  run the maximum with the fixed edges as lower bounds, same rewards
  true iff it reaches M_T by a set that the company checks allow
```

The seat is never required to pay a tax (508.1d, 509.1c), so M, with no tax
paid, is the bar for a declaration that pays none. Once the seat chooses to
pay the tax on an edge that obeys requirements, that edge counts toward the
maximum like a free one: without it, attacking a Ghostly Prison player with a
goaded creature would score below the bar and be falsely rejected. The
witness completion pays no further tax; a completion that pays another is the
seat's next choice and is tested when offered. M_T reuses the frame's cached
optimum when T is empty.

Cost: with no requirement (most combats) the solver never runs; with
requirements, a flow is O(F * E) with F at most the number of requirement
units, usually under 10. The branch is 2^k with k almost always 0 or 1. Each
option of each `Choose` costs one flow; the frame caches the unconstrained
optimum and skips options whose edge is already in it.

**Attacks** use the same model with targets in place of attackers (seats,
planeswalkers, battles). Without a company check the creatures are
independent, and an option is extendable iff it obeys as many of that
creature's requirements as its best option does: O(1) per option.

**Company (CR 506.5, 508.1c, 509.1b).** "Can't attack alone", "can't block unless at least two
other creatures block", "can only attack alone" and "no more than two creatures can attack" are one
check kind, `Kind::Company`. It says of a creature how many others must be declared with it (`least`,
counting those that pass `by`) and how many may be (`most`: none, one, or no limit). A limit of two
on everybody is "at most one other" on every creature. `checks::company` reads the checks into a
`Company`, whose `legal(set)` is the one test of a whole declaration, for attackers and blockers.

- Creatures put onto the battlefield attacking or blocking are in no set (CR 508.4c, 509.4), and the
  blockers of another defending player neither (CR 802.4b). Whom each attacker attacks does not matter.
- *Attackers* (`combat::company`): an attack is listed only if later creatures can complete the
  declaration to a legal set that obeys as many requirements as any legal declaration (CR 508.1d).
  `DONE` is listed when the declared set is such a one. The best set with a limited creature has at most
  two members, and all of those are tried. The best set without one is all creatures less those that
  lack company, taken away until none is left.
- *A player who attacks with at least one creature if able* (`combat::with_one`, `ATTACKS_WITH_ONE`; CR
  508.1d, 802.3a) has a requirement that no one creature has. Such a rule is counted the same way, beside those
  of the creatures: once if anybody is attacked, or if its controller or a planeswalker of theirs is. A
  creature may give up some of its own requirements for one of these. The best of all ways to send the
  creatures to the named players is found by the set of players attacked so far.
- *Blockers* (`solver::company`): the flow gives the best blocks without the check. If their set is
  not legal, the question is split at a creature with too few or too many others: it does not block,
  or it does and one of those that may join it does too. A part whose bound is no better than the best
  legal answer is left out.
- A creature that can attack or block only for a cost counts as company if its cost can be paid beside
  the others'. Two creatures that would tap for mana may each be payable but not both. Then the
  declaration can't be completed and is taken back whole (CR 734.1). The frame counts how often (two
  bits of `flags`). After the third time company with a cost is not counted, so the declaration ends
  whoever answers.

A program without such a check pays one flag test for each list.

#### Combat check (CR 506.4)

While the combatant table is not empty, `act` ends every event batch whose
write-set meets `CE`, `CONTROLLER` or `CHARS_BASE` (the inputs of types and
control) by pulling `chars` for each combatant row. A creature that stopped
being a creature, or an attacked planeswalker or battle that stopped being one,
gets a `RemoveFromCombat` in the same `act` (506.4, 506.4d, 506.4e). A
combatant's `PhaseOut` gets one directly; its `ZoneMove` or `ControlChange`
needs none, since that event's fold clears its combatant row and status bits.
An attacked planeswalker or battle that also blocks and stops being a creature
stays attacked (506.4d): instead of a removal it gets a
`StopBlock`, which clears its block pairs and `BLOCKING` status, so the
attackers it blocked stay blocked and assign it no damage (509.1h, 510.1c).
Outside combat the check costs one compare.

The check runs after the batch's replacement, look-back and after-write phases,
so inside one batch a permanent that just stopped being a creature still reads
as attacking. No card in the pool observes the window: at the census pin, no
lowered ability pairs a card-type change (`SetCardTypes`, `ReplaceCardTypes`,
`AddCardType`, `CopyOf`) with a filter that reads `Attacking`,
`AttackingPlayer` or `SourceAttacking` in that batch (the one hit, a copy of a
target attacker, reads attacking only to choose its target). The window is
safe; rerun the census (`gx-census --release DIR --out .spike/census`) and
search `lowered.jsonl` for that pairing when the pool or a type change grows.

`act` commits a batch, then, while the
combatant table is not empty and some row of the batch may write `CE`,
`CONTROLLER` or `CHARS_BASE`, pulls `chars` and emits a `RemoveFromCombat`
per leaver in the same batch id (rows straight to `emit`: no replacement or
trigger hears `RemoveFromCombat` today). A blocker also leaves when its
controller is no longer the seat it defends, read from its first block
pair's attacker (the seat it attacks, or the controller of the permanent it
attacks): a control change between two defending seats removes it (506.4)
even when layer 2 makes it without a `ControlChange` row. The frame check
before damage stays as a second line.

**Damage assignment (CR 510.1).**

![The CombatDamage frame from first-strike snapshot to the damage batch](img/10-combat-damage-flow.svg)

The first step takes rows with `fs_snap` set; the regular step takes rows
without it, plus rows with double strike now (510.4). A blocked attacker's
blockers are taken in block-pair order, one amount each, as a `Choose` of
kind `DAMAGE` that the attacking creature's controller answers with
`CHOOSE | n`, n from the bound `lo` to `hi`, ascending (at most P+1
options). A blocker whose bounds leave one amount takes it with no decision,
so a decision is posed only where there is a real choice: two or more live
blockers, or a trampler with power above lethal. The bounds
(`control::combat::assign`):

- no trample (510.1c; the pinned rules have no damage assignment order): 0
  to what is left; the last blocker takes the rest;
- trample with a live recipient (702.19b): 0 to what is left for each
  blocker but the last; once a blocker has less than lethal nothing may pass
  the blockers and the last takes the rest; while each earlier blocker has
  lethal, the last takes from its lethal (or what is left, if less) to what
  is left, and the rest goes to the player, planeswalker or battle attacked;
  with no live blocker all of it goes there (702.19d). A blocker's lethal
  is its toughness less the damage marked on it and the damage other
  attackers assign it in the same step (510.1c, `assign::same_step`). The
  attacking player announces every division at once (510.1), so a blocked
  trampler with a blocker that blocks another attacker too is asked after
  every other row (`same_step::late`): its lethal counts each row asked
  before it at its settled amount, and a row asked after it (another such
  trampler, later in row order) only when that row takes no choice; a later
  trampler's choice counts 0, which only ever asks more of the trampler;
- trample whose attacked planeswalker or battle has left combat (506.4c,
  702.19f): as no trample, so no damage is dropped.
- trample over planeswalkers (702.19c; printed ability) at a live
  planeswalker of loyalty L whose controller is live: once the blockers'
  amounts are settled (an unblocked attacker has none), the damage left is
  one more amount, the planeswalker's, from L (lethal first) to all that is
  left, posed only when that is more than L; the rest goes to its controller.
  It waits in the damage frame's tail, one `u16` per combat row after the
  block pairs' amounts. With no live controller the planeswalker takes it all.

"You may have it assign its combat damage as though it weren't blocked" (510.1c, 609.4) is the
check `AssignAsUnblocked`, of a static or an effect, read as the damage is assigned
(`assign::as_unblocked`). Its controller, or the defending player while a creature with banding
blocks it (702.22j), is asked once, yes or no, before the amounts of the blocked attacker; with a
yes the attacker is walked as an unblocked one, and gives no blocker a share that counts for
another attacker. The answer waits in the attacker's own tail amount until the
planeswalker's share, asked after it, takes that place. A rule that is no choice asks nothing.

The decision's default, the answer of a seat that never answers otherwise,
is the division before the choice existed: lethal to each blocker in block
order, the rest to the last, a trampler's excess to what it attacks (a
planeswalker's loyalty, then its controller). All
assignments form one event batch (510.2); the step frame then runs the
`Sba` frame, triggers and priority (510.3). In the damage results stage
(`act::damage_results`), combat damage dealt to a player by a creature with
toxic (`kw::TOXIC`) also stages poison counters equal to its total toxic
value: the printed value (`Face::toxic`) plus each layer-6 grant that reaches
it, replayed in walk order at the event (CR 702.164a-c, 613.1f, 120.3g; see
[06-layers](06-layers.md)). Trample over planeswalkers
(702.19c, 702.19e) is a face flag and not a keyword bit; the assignment reads it
(`gx-core::control::combat::assign`).

Lethal for an assignment reads `chars` toughness and the `DAMAGE` facet; a
deathtouch source needs 1 (702.2c). The running total of this step's earlier
assignments to that creature (702.19b) is always 0 today: a creature blocks
at most one attacker unless a `BlockExtra` check lets it block an additional creature (509.1a; `BlockCapacity` is not yet in the solver: the extra pairs are offered after the requirement solve, which reads only creatures not yet blocking; damage still assigns a blocker's damage once, 510.1d). In damage, blockers blocking several attackers divide their damage across
their live attackers (510.1d), and banding (702.22j, k) changes which seat
answers the `Choose`.

**Banding in declare attackers (CR 508.1e, 702.22c, 702.22d).** After `DONE` and
before the tap (508.1f) the `DeclareAttackers` frame has a `BAND` stage
(`combat::band`), asked of the attacking seat as `Choose` one
answer at a time, per leader: the lowest-row unbanded attacker with banding that
has a possible bandmate (another unbanded attacker on the same target), from a
cursor on. The list is `CHOOSE 0`, done (no more members; the cursor passes the
leader and a band it opened closes), and each possible bandmate: an unbanded
attacker on the leader's target that has banding, or that has none while the band
holds none without. An answer `CHOOSE n` names the attacker of combatant row
`n - 1`; the first pick opens a band (id 1 to 15) with the leader and the pick,
then the list is posed again without the pick. Each join is one
`BandJoin` event (`a` the attacker, `b` the id; owner decision 12-15, a kind of
its own) that writes the row's `band`. The open band and the cursor are two bytes
of the frame's reserve. "Bands with other" has no
bit and is not built; plain banding lowers to `Keyword::Banding` (`kw::BANDING`). A removed attacker's row goes, band and all (702.22f).

**Banding in declare blockers (CR 702.22h, 702.22i).**

![Banding: a blocker declared on a member node spreads to bandmates](img/10-combat-banding.svg)

Each member of an attacking band stays its own attacker node in the pair graph,
with its own evasion and its own blocker bounds: a blocker has an arc to a
member only when it may legally block that member, and a bound such as menace
(at least two) or "can't be blocked by more than one creature" counts only the
blockers declared on that member, because CR 509.1b and 509.1c apply
restrictions to the creature blockers are declared on, not to bandmates that
become blocked through it.

The block listing offers a first `BLOCK` of a menace attacker not yet blocked
by the seat only when the seat has at least two creatures that can legally
block it now (509.1b, 702.111b), and once one blocks it, offers only blocks of
that attacker until a second is declared; with none left the frame is an
error, never a finished seat.

A menace creature banded with a vanilla one can be blocked by one creature
declared on the vanilla member. During declaration a `DeclareBlocker` writes
only the declared pair.

When the seat finishes and the declaration is legal, one event batch spreads it
(702.22h, 509.1h): for each declared pair on a band member, a block pair for
every bandmate and the blocked flag on each. An effect that makes one member
blocked makes the whole band blocked (702.22i) by the same spread. The arc's
reward is the requirement units obeyed by blocking that member.

**Rules effects (CR 613.11, 508.1c, 509.1b).** "Can't attack", "can't block"
and "can't be blocked" are rule parts of the layer walk's last sweep: each
sets one bit of the object's `chars` flags, so the declare frames read a bit,
not a static list. A program with no such part (`Program::has_rules` false)
reads nothing.

![How restriction effects reach the attack and block candidates](img/10-combat-restrictions.svg)

Attack requirements (`MUST_ATTACK` rule bit and goad, 508.1d), block
requirements (`BlockRequire`, `BeBlockedRequire`, `LureRequire` through
`combat::solver`, 509.1c), and per-creature attack/block mana costs
(`AttackCost`, `BlockCost` through `combat::checks` and `combat::pay`,
508.1a, 508.1g-508.1j, 509.1d-509.1f) are built. An attack is offered when the
one total for all chosen creatures can be paid once they are tapped (508.1f,
508.1h): such a creature gives no `{T}` mana and no other cost taps it, but its
mana abilities with no `{T}` count, and so does a mana ability that sacrifices
it (508.1i, 508.1k). The packed payment search answers that, in one place
(`combat::afford::asked`, [05](05-cast-resolve.md#packed-rows)): yes offers the attack, no
leaves it out. It is asked with the chosen creatures and the next one tapped, by their `Tap`
events under an undo mark; what plain sources surely pay is seen before that, without a
search. The window's way out (734.1) and the blocks ask the same function. Where the search
stops at a limit or does not hold the board, and where a replacement effect watches taps
(614.1), the payment judge and the count still answer, as the rest of this section says.
The board the judge reads is the one the cost is paid on. When something on it reads whether one of these creatures is tapped (a condition,
a filter, a prohibition), that creature is tapped for the question: its `Tap` event
goes through `emit` under an undo mark, which is rolled back before the list goes on
(`afford::tapped`), so nothing that counts events, no log and no random draw sees it.
So a mana ability that its tap turns on or off, or a cost that takes a tapped or an
untapped creature, is read as it will be (602.5b, 611.3a). The set of the others says
enough, and no event is made for them. An effect on tapped or untapped creatures
reads nothing when no payment asks for what it gives, toughness or flying say
(`afford::heeds`). A size that counts untapped permanents reads the taps of those that
the count can include, by controller and card type, and none when only its own source
has that size and the taps leave it on the same side of every number that is asked for.
When the judge does not know either, when no mark is free, and when a
replacement effect watches taps (614.1), the mana there could be is counted
instead (`activate::bar::pays_tapped`): with the chosen creatures, then without
them, since an ability of theirs that taps others need not be used (605.3a).

A source that is off once the attackers are tapped is the hard case. The count on that
board leaves it out, and its no stands only when paying can turn nothing on
(`question::steady::stays_off`): what a tap or a sacrifice changes can only end, and
what ends only gave something, as a bonus that lasts while its source is untapped, or is a
size that counts untapped permanents. A source that adds as much mana as it has power
adds no more then. Else a land tapped for mana may turn the source on, and an attack is
offered when one of three counts pays for it: the one on that board, the one on the board
before the taps, and the one with every plain source tapped for its mana first
(`afford::first`: a permanent that costs `{T}` alone and only adds printed mana), whose taps
can turn on what pays the rest (605.3a). An offer can still be wrong there, and an attack
that needs just some of the plain sources tapped first is not counted.

A block is offered by the same check, one total for all of the seat's blockers
(509.1d, 509.1e): nothing taps for it, so a blocker may still be tapped for the cost. When
the answer is not known, the plain sources are tapped first here too.

Another player may choose the blocks (`player_rule::kind::DECIDES_BLOCKS`, an effect only;
the newest one stands, `control::player_rules::decides_blocks`). The `DeclareBlockers`
decision is then that player's, over the same list; the creatures' controller still pays, so
a declaration that costs something stops at stage 6 (`block::pc::ASK`): the controller pays,
or refuses and the chooser declares anew (509.1d). After the third refusal of a seat only
blocks without a cost are offered, so refusing never keeps the others from being declared.
When the chooser leaves the game, the declaration starts again under the next one.

Myriad (702.116a, 702.116b) is one `On::Attacks` row per instance
(`gx-compile::mech::myriad`): the controller's `CHOOSE_MAY` for each opponent
but the defending player in turn order, then one batch of
`CREATE_TOKEN_COPY_TAPPED`, each token `ENTER_ATTACKING` its seat (never
declared, 508.4), then, if any token was made, one once-only delayed record of
the engine routine `MYRIAD_EXILE` at the end of combat step (603.7a) holding all
of that resolution's tokens: one delayed trigger, whose resolution exiles them
together (702.116a). Two instances (702.116b) make two. The token
attacks the player; a planeswalker the opponent controls is not offered.

A token that enters attacking (`Effect::TokensEnter` with `EnterState::Attacking`,
`gx-compile::routine::tokens`, 508.4, 506.3) is collected (`COLLECT_NEXT`), then
each token is `ENTER_ATTACKING` what its source attacks (`GET #ATTACKED`, dead
for an enchantment), again at the first live opponent of the ability's controller,
then at that controller (the token's own controller may be that opponent), and
`RESELECT`ed by the token's controller. Inside
a for-each-opponent loop it is `ENTER_ATTACKING` at the loop's seat, with no
choice. The token is never declared; one that may not attack only enters. One
token for each opponent (`players::attacking`) is made in one batch: the seats
are pushed on a base-16 list, one `CREATE_TOKEN` per digit between `BATCH_OPEN`
and `BATCH_CLOSE` (603.2c), then each collected token is `ENTER_ATTACKING` the
seat of the same digit. "That player or a planeswalker they control"
(`EnterState::AttackingOrWalker`) adds `RESELECT token, seat + 1`: the
second operand of `RESELECT` narrows the defenders offered to that seat and the
planeswalkers it controls (0: every defender; 256 added: the creature's
controller chooses, not the ability's), so one defender is no question
(508.4, 508.7, 101.3). A player the triggering event names lowers to
`ENTER_ATTACKING` at `ctx.event_a`, with no choice.

Tokens made in an open batch ("for each creature attacking you, create a token that's blocking it", 509.4) are not
there before the batch closes: `ENTER_BLOCKING -, attacker, #1` in front of the creation marks what the batch puts
onto the battlefield (`act::joins`), and each is put onto the block as it enters, by the rows the plain op stages.

What enters attacking is an attacking creature as it enters, so "attacking creatures get +1/+0" applies to
it before anything asks what entered (508.4, 611.3c). So an `ENTER_ATTACKING` with a third operand
(`gx-prog::op::next_attack`) stands in front of the creation or the put: until the next op of its kind, it
says what the objects of the coming batches attack. The run stages a marker row behind the moves it covers
(`gx-core::act::joins`; no event, never emitted), and the commit declares each permanent they brought onto
that attack after the batch's rows are written and before its triggers are matched. The ops above then settle
whom it attacks, and do nothing for a creature that already attacks as they say. A *replacement effect* that makes
what a player controls enter tapped and attacking (`gx-prog::repl::routine::ATTACKING`, 614.1a) stages the marker itself
(`act::joins::arrive`), only in that player's combat and only where no effect says already what the creature attacks;
else it enters tapped alone. Its flag bit 4 says that the defender is not chosen yet: the batch waits, and the
controller is asked for each such object among the defenders of a reselection before it enters
(`control::replace::entry::attacks`). The answer clears the bit; the commit refuses a marker that still has it. A sneaked spell (702.190b) stages
the marker in its own proposal. Limits: before `RESELECT` the creature attacks the first defender it may, so
a text that asks *whom* the entering creature attacks sees that one; and a run that stops for a choice of the
entering object (`Exec::arriving` is not saved) puts it onto the attack after it has entered, as before. What a replacement adds to a creation (614.1a) is
covered as well; for myriad its player is chosen once it is there.

### Read-sets and write-sets

<details>
<summary>Full numbers: read-sets and write-sets, 9 rows</summary>

| Element | Reads (facets) | Writes (facets) |
|---|---|---|
| `DeclareAttackers` candidate scan | `ZONE`, `CONTROLLER`, `TAPPED`, `CHARS_TYPES`, `CHARS_ABILITIES` (haste), the summoning-sick status bit (CR 302.6) | none |
| solver pair graph | signatures (`CHARS_*`), `CONTROLLER`, `COUNTERS` (only via residual ops), `ce` checks | none (`Scratch`) |
| `DeclareAttacker` event | | `COMBAT` |
| `DeclareBlocker` event | | `COMBAT` |
| `RemoveFromCombat` event | | `COMBAT` |
| `ZoneMove`, `ControlChange` of a combatant | | `COMBAT` (in their own folds, 03) |
| combat check in `act` | `COMBAT`, `CHARS_TYPES` | `COMBAT` (through `RemoveFromCombat`) |
| `CombatDamage` frame | `COMBAT`, `CHARS_PT`, `CHARS_ABILITIES`, `DAMAGE` | `CONTROL` (its registers), `COMBAT` (`fs_snap`), then the damage events' write-sets |
| end of combat (511.3) | | `COMBAT` (through `RemoveFromCombat`) |

</details>

`COMBAT` is a new facet (see the [glossary](../glossary.md)): the combat header, the
combatant rows, the block pairs, and each slot's attacking and blocking status
bits. `DeclareAttacker`, `DeclareBlocker` and `RemoveFromCombat` write it, and
so do `ZoneMove` and `ControlChange`, whose folds clear the object's combat
status (CR 506.4, [03](03-events-journal.md)). `RemoveFromCombat` is only for
explicit removals: an effect, type loss, phasing, regeneration, and the end of
combat (511.3).

### Incremental behaviour

![Life of a combatant: candidate, attacking, blocked, unblocked, removed](img/10-combat-life.svg)

A creature put onto the battlefield attacking enters attacking (508.4) and is
unblocked when it entered late (508.4d); a blocked attacker stays blocked
when its blockers leave (509.1h). Combat rows are rewritten only by combat
events and by the `ZoneMove` and `ControlChange` folds, which also reach
*Removed*; no view writes them.

### Cost and allocation

| Work | Typical | Worst |
|---|---|---|
| attack candidates scan | 1 mask test per battlefield object | S |
| solver runs per declaration | 0 (no requirements) | one per offered option |
| combat check per batch | 1 compare outside combat | one `chars` pull per combatant row |
| damage step | one damage batch, one `repl_index` probe per pair (CR 120) | S/4 assignments |
| decisions per combat | attackers + blockers + split assignments | the same, never a product |

Landwalk costs, per declaration check, one load of the program fact
`has_landwalk` (false in a game with no landwalk face, so nothing more); with
it, one pass over the attacking rows for `kw::LANDWALK` (`any_landwalker`),
before any land is read, and only when an attacker of the defending seat has it,
one 5-bit mask of the defending seat's
basic land types built inside the blocker pass over the battlefield's `chars`
entries, plus per pair one keyword bit test (and for a landwalker one face
read and bitmask test).

No allocation. The solver's graph lives in `Scratch` (at most S nodes and 8S
arcs; a larger pair set uses the same arrays in passes over attacker blocks).
`gx-core` stays `no_std` without `alloc`.

### Invariants and verify

- Every `Combatant.obj` resolves (its incarnation matches) or its row is gone.
- A slot's attacking or blocking bit is set iff a live row names it.
- A blocker's pairs name only attackers attacking its controller, a
  planeswalker that player controls or a battle that player protects (509.1a).
- `verify` recomputes, from the store alone: the attack and block legality of
  the committed declaration, M, and the blocked and unblocked flags; any
  difference fails the transition.
- A scenario mode cross-checks M against exhaustive enumeration on boards
  with at most 8 creatures a side.

### Failure modes

<details>
<summary>Full numbers: failure modes, 10 rows</summary>

| Case | CR | Handling |
|---|---|---|
| Attacked planeswalker leaves or changes hands | 506.4c, 508.5, 510.1b | its `ATTACKED` row goes; the creature stays attacking and keeps its defending player, who can block it; it deals no damage if unblocked |
| All blockers removed | 509.1h, 510.1c | attacker stays blocked, assigns nothing (trample: to its target, 702.19d) |
| Creature enters attacking a gone player | 506.3c, 508.4a-b | enters, no combatant row |
| Creature enters attacking under a non-attacking player | 506.3b | enters, no combatant row |
| Battle would become a combatant | 506.3f, 506.3g | that part does nothing |
| Requirement only obeyable by paying | 508.1d, 509.1c | not counted in M; counted in M_T once the seat pays it |
| A blocker blocks one member of an attacking band | 702.22h, 702.22i, 509.1b | the declared pair is checked against that member's bounds only; block pairs and blocked flags spread to every member in one event batch after the declaration |
| Attack cost cannot be paid after finishing | 508.1h, 734 | rollback to the frame's undo mark |
| No attackers at all | 508.8 | Step frame skips declare blockers and combat damage |
| Combatant table full | none | capacity stall, counted |

</details>

## How the reference engines do it

![gorge status by combat rule group, bar length the size of the group.](img/10-gorge-cr506-511.svg)

The groups hold 30, 3, 39, 24, 11 and 4 ids; 21, 1, 25, 17, 7 and 2 follow.

How each engine finds a legal block declaration:

![How four engines check a block declaration against requirements](img/10-combat-engines.svg)

gorge's `blockRequiredSearch` stops at a node budget; Forge's
`validateBlocks` and XMage's `checkBlockRequirementsAfter` test each creature
alone (XMage warns a human and auto-fixes the AI); phase.rs's
`BlockDeclarationConstraints` searches exactly with memoized upper bounds and
replaces an invalid proposal by a witness.

| Engine | Where | Approach | Verdict | Evidence |
|---|---|---|---|---|
| gorge | [`validateBlockers`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/combat.go#L996), [`blockRequiredCore`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/decision/block_required.go#L36), [`blockSearchBudget`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/decision/block_required.go#L10) | Offers (blocker, attacker) pairs, then a whole-team search for the most requirement units; a submit below that quota is rejected. | blocks partial; attacks partial; damage correct | The block search stops at a node budget and then accepts the best team found, so on a large board the maximum can be too low. Attacks use an ascending-price greedy that counts creatures, not requirements ([`RequiredQuota`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/decision/required.go#L311); coverage 508.1d partial). The regular damage step excludes the recorded first strikers and admits current double strikers ([`actsThisDamageStep`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/combat.go#L2222)), as 510.4 requires. Coverage: 73 of 111 ids follow, 26 partial. |
| Forge | [`CombatUtil.validateBlocks`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/combat/CombatUtil.java#L638), [`AttackConstraints.getLegalAttackers`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/combat/AttackConstraints.java#L77), [`Combat.dealDamageThisPhase`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/combat/Combat.java#L906) | Blocks: each creature with a must-block duty is tested on its own, with a greedy count of spare blockers for menace-like minimums. Attacks: enumerates attack maps from the requirement list and keeps the one with the fewest violations. | blocks partial; attacks correct; damage correct | The block test never compares against a global maximum, so a declaration that trades one requirement for another can be rejected or accepted wrongly. The attack side compares the declaration's violation count with the best found ([`validateAttackers`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/combat/CombatUtil.java#L83)), which is 508.1d's test. The regular step admits double strikers and anyone not recorded as a first striker. |
| XMage | [`Combat.checkBlockRequirementsAfter`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/combat/Combat.java#L915), [`Combat.checkAttackRequirements`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/combat/Combat.java#L474), [`CombatGroup.dealsDamageThisStep`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/combat/CombatGroup.java#L234) | Per-creature requirement tests after the player declares; a human is warned and asked again, the AI's declaration is patched by taking the first potential blocker. | blocks partial; attacks partial; damage correct | No global maximum is computed; the source itself marks the multi-requirement cases as TODO. The first-strike watcher records creatures as they deal first-step damage and the regular step admits the rest plus double strikers ([`CombatDamageStep`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/turn/CombatDamageStep.java#L47)). |
| phase.rs | [`BlockDeclarationConstraints`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/combat.rs#L2822), [`best_free_declaration`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/combat.rs#L3085), [`combat_first_strike_participants`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/combat_damage.rs#L458) | Exact search over each blocker's capacity-bounded choices, pruned by memoized upper bounds; the score is the most requirements obeyable without paying a tax. | blocks correct; damage correct | The maximum is exact and tax-free, matching 509.1c, but the search is exponential in blockers with no bound and keeps its memo in a `HashMap`. First-strike participants are snapshotted once and stored in the combat state ([combat_damage.rs#L158](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/combat_damage.rs#L158)), as 510.4 says. |

Removal from combat, for comparison: Forge
[`Combat.removeFromCombat`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/combat/Combat.java#L602)
and
[`removeAbsentCombatants`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/combat/Combat.java#L641)
sweep for absent cards; XMage
[`Combat.removeFromCombat`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/combat/Combat.java#L1619)
and phase.rs
[`prune_object_from_combat`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/combat.rs#L801)
are called from the zone-change and control paths. gorge keeps an attacked
planeswalker attacked after a control change or type loss (coverage 506.4
partial).

## What we take and what we avoid

- Take phase.rs's statement of the problem: one exact, tax-free maximum shared
  by the validator and every generated declaration. Avoid its exponential
  search and hash map: the flow model is exact for every check kind we accept.
- Take gorge's single oracle of declarability (the offer list and the
  validator read the same predicate). Avoid its node budget, which turns a
  hard board into a wrong answer.
- Take Forge's violation-count comparison for attacks. Avoid local
  per-blocker tests (Forge, XMage), which cannot see trade-offs between
  requirements.
- Take XMage's and phase.rs's first-strike bookkeeping as state, not as a
  keyword re-read. Avoid Forge's optional legacy damage-assignment order,
  which the current CR no longer has.

## Scenarios

<details>
<summary>Full numbers: scenarios, 15 rows</summary>

| Scenario | Proves |
|---|---|
| Two lure attackers, one blocker able to block both: declaring it on either is legal, declaring nothing is not | 509.1c |
| "Must be blocked if able" menace attacker, two possible blockers, one also bound to block another attacker: M counts the better trade | 509.1c, 702.111b |
| Requirement obeyable only by paying a block tax: not blocking is legal | 509.1c, 509.1d |
| "Attacks each combat if able" creature with a Propaganda tax: not attacking is legal | 508.1d |
| Goaded creature, the only other opponent has Ghostly Prison: attacking that opponent and paying is legal, and not attacking is legal | 508.1d, M_T |
| Blocker under "blocks each combat if able" and "must block this creature": blocking that creature obeys both, beating a declaration that obeys one elsewhere | 509.1c, weight k |
| Blocker declared on one creature of a three-creature attacking band: all three are blocked by it | 702.22h |
| A menace creature bands with a vanilla creature: one blocker declared on the vanilla member is legal, and both become blocked | 702.22h, 702.111b, 509.1b |
| Goaded creature, two opponents, one is the goader: only the other is offered while able | 508.1d, 701.15 |
| First striker gains double strike after the first step; a regular creature gains first strike after it | 510.4, 702.4d, 702.7c |
| Attacked planeswalker becomes an artifact: removed from combat; its attacker stays attacking, unblocked, deals no damage | 506.4, 506.4c, 510.1b |
| Trample 5 into a 2-toughness blocker with 1 damage marked: at most 4 to the player | 702.19b |
| A 2/2 and a 3/3 trampler blocked by one 0/4, in either row order: 2 on the blocker and 1 to the player is legal | 702.19b, 510.1c |
| Blocked trampler whose blocker died: all damage to the player | 702.19d |
| Creature put onto the battlefield attacking in the combat damage step: unblocked, deals no damage that step | 506.3d, 508.4d |
| Ten attackers, ten blockers, no requirements: zero solver runs | cost |

</details>
