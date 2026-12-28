# Decision API: one contract over the core's steps

**Status: proposed (owner decisions 12-07), not built.** The reference engine's decision shapes become
gaussian's outward contract: the wire protocol, the single-question view bots and search use, and the
cross-engine parity encoding. The core keeps its one-legal-step-at-a-time frames underneath, and a thin
**codec** turns one contract answer into core steps applied as one transaction.

![Today three decision shapes and two adapters that re-derive rules; proposed one decision contract with a codec per engine.](img/27-three-shapes.svg)

Terms: [glossary](../glossary.md); words this page needs that the glossary lacks are proposed at
[the end](#proposed-glossary-rows). Decisions [D1 to D31](00-decisions.md) win over this page; the two this
page would change are worded for approval in [Proposed decision changes](#proposed-decision-changes).

| At a glance | |
|---|---|
| Contract | the reference engine's native shapes: a decision lists options that name their objects, with `min`, `max` and bounds as data; an answer is one set, order or mapping |
| Combat | the engine offers an attack map and a block map; the client returns the whole declaration; the codec replays it through the existing flow and commits or refuses it whole |
| Sets | one pick list (`CHOOSE_OBJS` and `DONE`) with explicit `min` and `max`, never a per-object yes or no |
| One path | clients, bots and search all submit one answer per native decision; the single-question view is a group of substeps committed as that one answer |
| Parity | the canonical encoding is the contract's shapes; the adapters shrink to codecs |

## Rules designed here

None. This page homes no rule id: combat declarations are designed in [10](10-combat.md), choices in
[04](04-control-stack.md), the wire in [17](17-wire-protocol.md). It fixes how a decision and its answer
cross the engine's edge.

## HLD

### Why: three shapes today

A declaration of attackers has three shapes in the tree at the base `f7f7f1480`, and each pair of shapes
needs a translator that knows rules:

| Shape | Where | One answer is |
|---|---|---|
| core steps | `DeclareAttackers` poses `ATTACK(slot, target)` for every candidate at or after a cursor, then `DONE` ([`attack.rs`](../../crates/gx-core/src/control/combat/attack.rs) lines 5 to 13); `DeclareBlockers` poses every `BLOCK(slot, row)` ([`block.rs`](../../crates/gx-core/src/control/combat/block.rs) lines 5 to 10) | one pair, legal by construction |
| `gx-web` translation | the reference client picks a set of pairs from the first listing; [`ask.rs`](../../crates/gx-web/src/ask.rs) `Pending::answer` (lines 57 to 90) turns indexes into ids; [`posed.rs`](../../crates/gx-server/src/posed.rs) `declaration_order` (lines 57 to 79) sorts them; [`Session::answer_chain`](../../crates/gx-server/src/session.rs) (lines 460 to 512) applies them under one snapshot | a pair set, refused as "option N is not listed" |
| xengine canonical | one creature at a time in ascending ref with a final `NO_ATTACK` or `NO_BLOCK` ([`canon.rs`](../../crates/gx-oracle/src/canon.rs) grain rule 4, lines 127 to 131) | one creature's pair or none |

The third shape re-derives rules outside the engine. The canonical blocker loop re-implements the menace
second-blocker test ([`canon_decisions.rs`](../../crates/gx-bench/examples/xengine/canon_decisions.rs)
lines 201 to 225) and has its own unencodable class when the engine withholds `DONE`; the attacker loop
re-prices attack taxes (`AttackTaxState`, `marginal_tax`,
[`canon_attackers.rs`](../../crates/gx-bench/examples/xengine/canon_attackers.rs) lines 44 and 291).

The 12-06 parity re-evaluation found adapter errors, not rules errors, among its new classes:

- **#3116** a resolution "you may" was yes or no on one side and a one-option pick with `DONE` on the other (307 first differences; fixed in the overlay, #3135, #3157).
- **#3119** a cost pick whose candidates must all be taken was elided by one side only (179; fixed in `canon_may.rs`, #3154).
- **#3121** the adapter priced an "as long as this is untapped" attack tax while its source was tapped (74; fixed in `canon_attackers.rs`, #3141).
- **#3117** "any number of" was a per-object yes or no naming no object (130); the owner ruled it a defect in the engine, fixed by lowering to one pick list (#3153).

On the four-seat Commander lists about 44% of games were excluded before any difference, the largest gap of
the run. The exclusion kinds are in [Parity](#parity), each with whether this change removes it.

### Context

![Mapping to steps is lossless; steps lift to a mapping only when every step names its object.](img/27-codec-directions.svg)

Three layers, one direction of authority:

1. **Core frames** stay as they are: one extendable option per step (D16 as scoped below), the flow in
   `Scratch` for the requirement maximum, the undo mark (D6) for rollback.
2. **The decision contract** is what every client sees and what parity compares.
3. **A codec per engine** maps the contract to that engine's own decisions and back.

### The contract

A decision in the contract is the reference engine's
[`Decision`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/decision/decision.go#L716):
a kind, options that name their objects, `min` and `max`, and rule inputs as data (exclusivity groups,
budgets, per-option bounds). An answer is its
[`Intent`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/decision/decision.go#L1416):
option indexes, plus a second order for an arrangement. The engine checks the whole answer and refuses it
with a reason that names the broken rule, as gorge's
[`Validate`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/decision/decision.go#L1466)
does.

Every gorge kind ([`decision.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/decision/decision.go#L14),
thirteen kinds) against gaussian's frames:

<!-- main-table -->
| Kind | gorge shape | gaussian frame | One answer applies as | Gap |
|---|---|---|---|---|
| `priority` | one option of the window | `Priority` (`DecisionKind::Priority`) | one step | the payment-plan and announce members of an intent are not read (17 "Mapping") |
| `attackers` | (attacker, defender) pairs, one group per attacker, `required`, alone and cost facts; any subset | `DeclareAttackers` | the codec replays the pairs in slot order, then `DONE`, under the 508.1a mark | gaussian publishes no map today; [Combat](#combat-in-full) |
| `blockers` | (blocker, attacker) pairs, one group per blocker, `min_blockers`, `max_blockers`, costs | `DeclareBlockers`, per defending seat in APNAP order | the pairs by attacker row then blocker slot, then `DONE`, under the 509.1a mark | "block an additional creature": a `BlockExtra` check offers the next attacker after the first pair, outside the requirement solver ([10](10-combat.md) "Data") |
| `target` | `min` to `max` targets, set properties | `Cast`, `Activate`, `TriggerOrder` at their target stage (topic `Target`) | one step per target, then `DONE` | a division total rides `divide_total` in gorge; gaussian asks it after, topic `Announce` |
| `modes` | `min` to `max` modes, `repeatable` | `Cast` announce, `Choose` kind `MODAL` | one step per mode | none known |
| `trigger_order` | a permutation | `TriggerOrder` | one row per step, the last implied ([17](17-wire-protocol.md) "Board facts") | none |
| `trigger_optional` | yes or no | `Choose` kind `YES_NO` or `FLOW` | one step | INFERRED: gaussian may ask at resolution where gorge asks as the trigger is put; not checked |
| `commander_zone` | two options, the owner answers | `Sba` frame (topic `StateBased`) and the replacement offer | one step | none |
| `choose` | one list pick; the option kind says what (`x`, `sacrifice`, `discard`, `search`, `dig`, `keep`, `division`, ...) | `Choose` kinds `HAND`, `PERMANENT`, `OBJECT`, `LIBRARY`, `SET`, `NAME`, `TYPE`, `COLOUR`, `WORD`, `OPTION`, `DAMAGE`, `PAY` ([`kind.rs`](../../crates/gx-core/src/control/choose/kind.rs)) | one step per pick, then `DONE` | pick bounds are sentinels in the count word ([Pick lists](#pick-lists)); gorge's `division` lists compositions, gaussian asks amounts |
| `replacement` | one of the applicable | `Replace` (topic `Replacement`, CR 616.1) | one step | none |
| `arrange` | an ordered subset and the rest's order | `Choose` kind `LIBRARY` (scry, surveil) | one step per card, then per position | gaussian has no one-answer arrangement yet |
| `mulligan` | keep or mulligan, then the bottom set | `Game` frame's mulligan round and a `Choose` for the bottom ([`game.rs`](../../crates/gx-core/src/control/game.rs) lines 11 and 12) | one step, then one pick list | none |
| `starting_player` | one living seat | the `start_choice` of a session's setup (17) | one step | none |

Two gaussian asks have no gorge kind: `Choose` kind `PLAYER` (a departed chooser's choice passes on, CR
800.4g) and the 508.1i and 509.1e mana windows of combat costs (INFERRED: gorge settles combat costs inside
the declaration; not read for this page). Both map to a `choose` with their own option kind.

### Codecs

A codec is the only code that knows an engine's own decision shapes. Its two directions:

| Direction | Works when | Why |
|---|---|---|
| contract to steps | always | a stepping engine replays a mapping as steps in a canonical order; each step names its pair, so nothing is lost |
| steps to contract | only when every step names its object | a run of yes-or-no steps that name no object (the #3117 shape) cannot be lifted to a set, so it is banned at the source ([Pick lists](#pick-lists)) |

For gaussian, a stepping engine, the codec replays a submitted mapping as steps inside the declaration's
undo mark ([D6](00-decisions.md)). A refused step rolls the whole declaration back to that mark and returns
one refusal; a committed one ends in the frame's closing batch. For the reference engine, which takes a
whole form, the codec is close to a pass-through: it maps ids and refs.

Which reference engines step and which take a whole declaration at submit, read at their pins:

| Engine | Declaration | Evidence |
|---|---|---|
| gorge | whole form at submit | one `attackers` decision with every pair, `Min` 0 ([`combat.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/combat.go#L64), the ask at line 307); the intent is checked whole ([`validateAttackers`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/combat.go#L651), [`validateBlockers`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/combat.go#L996)) |
| Forge | whole form at submit | the controller returns a whole combat ([`declareAttackers`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-gui/src/main/java/forge/player/PlayerControllerHuman.java#L1508)); the phase handler validates it and asks again when it is invalid ([`PhaseHandler`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/phase/PhaseHandler.java#L547)); a block form is checked on OK and the error text is shown ([`InputBlock`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-gui/src/main/java/forge/gamemodes/match/input/InputBlock.java#L102)) |
| XMage | steps, checked whole at the end | each click declares one attacker into the combat at once ([`HumanPlayer`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage.Server.Plugins/Mage.Player.Human/src/mage/player/human/HumanPlayer.java#L1868), lines 1868 and 1873; OK at line 1879); the restrictions are checked after and the player asked again while they fail ([`Combat.selectAttackers`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/combat/Combat.java#L261), the loop at line 281; blocks, three checks from [line 716](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/combat/Combat.java#L716)) |
| phase.rs | whole proposal | an invalid proposal is replaced by a witness (10 "How the reference engines do it"; not re-read for this page) |

XMage's test framework scripts the same steps: a test queues one player action per attacker or blocker for
a turn and step ([`CardTestPlayerAPIImpl`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage.Tests/src/test/java/org/mage/test/serverside/base/impl/CardTestPlayerAPIImpl.java#L2231),
lines 2231 to 2268), and the test player declares each queued attacker in turn
([`TestPlayer.selectAttackers`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage.Tests/src/test/java/org/mage/test/player/TestPlayer.java#L1923)).
The phrase "scripted actions" does not occur in the test framework's player and base directories, the
combat package or the human player at the pin; these queued player actions are the nearest match.

### Combat in full

![The combat map flow: the engine publishes the map, the client attaches relations and submits one mapping, the codec replays it under the undo mark, and the frame commits it in one batch or refuses it with a reason.](img/27-combat-map-flow.svg)

**The attack map** lists, for each creature the attacking seat may declare (CR 508.1a), every player,
planeswalker and battle it may attack (508.1b, 506.2), after the restrictions (508.1c). **The block map**
lists, for each attacker attacking the seat, a planeswalker it controls or a battle it protects, every
creature that may block it (509.1a, 509.1b). Both are pair sets: the attack map is grouped by attacker, the
block map by blocker on the wire (gorge's `group`) and by attacker for the person (the owner's model).

**Restrictions and requirements are data.** Each pair carries what the check records of
[10](10-combat.md) "Algorithms" make of it, so a client that knows no rules can still build a legal form:

<details>
<summary>Full numbers: facts each pair or decision carries, 8 rows</summary>

| Fact | From (10's check kind) | gorge field |
|---|---|---|
| the pair is legal alone | `AttackForbid`, `BlockForbid`, `CantBeBlockedBy`, landwalk, protection | the option exists |
| the creature must attack or block if able | `AttackRequire`, goad, `BlockRequire`, lure (508.1d, 509.1c) | `required` |
| blocker bounds of the attacker | `BlockerBound`, menace (702.111b), `MaxBlockers` | `min_blockers`, `max_blockers` |
| a blocker may block more than one | `BlockCapacity` | `groupLimits` for its group |
| at most N attack or block | `Company` (most) | `groupLimit` or a per-defender cap |
| can't attack or block alone, or only alone | `Company` (506.5) | `alone_restricted`, `alone_only`, `companion_need` |
| the pair's cost | `AttackCost`, `BlockCost` (508.1g, 508.1h, 509.1d) | `value` under `maxSum`, `cost_life`, `cost_taps`, `cost_phyrexian` |
| the requirement maximum `M` | the flow (508.1d, 509.1c) | none in gorge; proposed `required_units` on the decision |

</details>

**Validation is the existing flow.** The codec sorts the mapping into the frame's order (attacks by slot,
which the cursor needs; blocks by attacker row, then blocker slot, as `declaration_order` does) and applies
one step per pair. A step is taken only while it is **extendable**: some completion still obeys every
restriction and reaches `M` ([10](10-combat.md) "Requirement maximum"). A legal declaration is its own
witness for each of its prefixes, so a legal mapping never fails a step, in any order the frame accepts.
`DONE` is listed only when the declaration reaches `M`, so the last check is the requirement maximum of CR
509.1c.

**A refusal names the rule.** Today a bad pair half-way is refused as "option N is not listed"
([`session.rs`](../../crates/gx-server/src/session.rs) lines 105 to 108, 133). The codec asks the core why:
a proposed `combat::why` returns the check kind and its source slot for a pair the listing withheld, or the
requirement left unobeyed when `DONE` is withheld. gorge already words its refusals this way (blocker bounds,
alone, requirement closure, in `Validate`).

<details>
<summary>Full numbers: refusal reasons, 7 rows</summary>

| Reason | When | CR |
|---|---|---|
| `forbidden: <kind> from <source>` | a restriction check removes the pair | 508.1c, 509.1b |
| `alone: <creature>` | the declaration leaves a creature alone that may not be | 506.5 |
| `count: at most N` | a count bound is passed | 508.1c, 509.1b |
| `blockers: <attacker> needs N to M` | menace or a blocker bound | 509.1b, 702.111b |
| `requirement: <creature> must <attack or block>` | `DONE` withheld: an obeyable requirement is left out | 508.1d, 509.1c |
| `cost unpaid: <total>` | the locked total cannot be paid | 508.1h, 508.1j, 509.1d, 509.1f |
| `twice: <creature>` | one creature named against two defenders, or one pair twice | 508.1a, 509.1a |

</details>

**Costs to attack and block.** The pair's cost is published with the map. After the last pair the frame
locks the total (`pc::TOTAL`, CR 508.1h, 509.1d), offers the mana window (508.1i, 509.1e) as its own
decision of the same transaction, and pays or rolls back to the mark (508.1j, 509.1f, 734). Today the frame
opens its 508.1a mark only when an attack cost is active
([`attack.rs`](../../crates/gx-core/src/control/combat/attack.rs) lines 126 to 131); the codec needs it
open for every declaration it replays, so the frame opens it always (slice 6). Optional costs to attack
(508.1g) are not built in gaussian; gorge asks exert one creature at a time after the declaration.

**Atomic application and trigger timing.** Where the frames observe a declaration today:

| Row | Observed | Whole declaration seen |
|---|---|---|
| `DeclareAttacker` | written at each step, observed together at `pc::OBSERVE` once costs are paid ([`attack.rs`](../../crates/gx-core/src/control/combat/attack.rs) lines 630 to 684; 508.1k, 508.1m, 508.2a) | yes, "attacks alone" (506.5) included |
| `BLOCKERS_DECLARED` | one batch after the last defending seat ([`send.rs`](../../crates/gx-core/src/control/combat/block/send.rs); 509.1i, 509.3) | yes |
| `DeclareBlocker` | written at each step, observed together in `send.rs`'s closing batch once every defending seat has declared and paid ([`block.rs`](../../crates/gx-core/src/control/combat/block.rs), [`send.rs`](../../crates/gx-core/src/control/combat/block/send.rs); 509.1i, 509.2a, 509.3) | yes |

The scenario mutant `attack-trigger-per-attacker`
([`eng_attack_batch.rs`](../../crates/gx-scenario/src/run/engine/mutant/eng_attack_batch.rs)) observes per
attacker, for the scenarios to catch. A creature put onto the battlefield attacking or blocking is never
part of a declaration (508.4, 509.4); priority follows the batch (508.2, 509.2).

**Damage assignment.** The pinned rules have no damage assignment order (510.1c). gaussian asks one amount per
blocker, bounded so lethal-first trample (702.19b) cannot fail ([10](10-combat.md) "Damage assignment").
gorge lists every composition as one option, up to 128, and assigns the rest itself
([`maxDivisionOptions`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/combat.go#L1779)).
The contract's shape is one vector of amounts per attacker, checked by `control::combat::assign`'s bounds
and applied as the amount steps in one transaction; every assignment of the step stays one batch (510.2).

### Pick lists

A choice over a set of objects is one pick list: the options name the candidates, the answer is the chosen
set, `min` and `max` are numbers. One optional thing follows SpellBench (owner 12-07): a yes or no that names
its source object and its purpose (`choose_boolean`), with an optional cost as `optional_cost` and an offered
cast as `optional_cast`, never a one-option pick list (#3116). The same holds for modes (`min` to `max` modes, 601.2b), payments (the mana window's sources, then
`DONE` once the locked total is paid, 601.2g), trigger order (one permutation, 603.3b, D15) and "you may"
over a set ("any number of", 608.2d, 701.21a).

`CHOOSE_OBJS` carries its bounds today as a count word above the seat byte: 0 is the mixed permanents and
players choice, `n` is up to `n` permanents
([`objs.rs`](../../crates/gx-core/src/exec/choice/objs.rs) lines 63 to 68), and 255 stands for "any number"
([`sacrifice_any.rs`](../../crates/gx-compile/src/routine/sacrifice_any.rs) lines 90 to 93). The open
#3152 adds 254 as a source pick of exactly one, renumbered after the two first collided. The contract
carries `min` and `max` as plain numbers instead: the word becomes `min` and `max` bytes and a mode bit, the
engine clamps `max` to the candidates when it poses the choice (609.3), and no value means anything but a
count (slice 2).

A per-object yes or no that names no object cannot be lifted to a set, so a lowering that would make one
is refused at compile (slice 3): a `CHOOSE_MAY` inside a `FOR_EACH_OBJ` loop over the candidates, the shape
#3153 removed from three routines. The same refusal covers a `FOR_EACH_IN` loop over a set register (#6266),
except a loop over one object each (a one-card `TAKE_TOP` into the set on every way in, or a body with no
`NEXT` back to the head) and the single pile pick between two sets (700.3).

### The single-question view

![One native decision asked as a group of substeps, each naming its object, committed as one answer through the codec.](img/27-question-groups.svg)

Bots, search and parity step through decisions one question at a time. The view is SpellBench v2's: one
candidate per step, each step naming its object, and one native decision asked as a **group** of substeps
([`spellbench-v2.md`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/api/spellbench-v2.md#L645),
"Groups: one decision, many picks"). A block declaration is one group with one `declare_block` substep per
creature, naming the blocker and an attacker or none (lines 699 and 700). While a group is open no other
seat is asked, and the group commits as one answer through the codec, so attack triggers stay atomic.

The reference engine is form-based natively and SpellBench is its codec down to single questions: its
combat transaction finds each substep's candidates by testing completions of the prefix against clones,
under a budget of 32 nodes
([`mapping/combat.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/server/spellbench/mapping/combat.go#L59),
the budgets at lines 116 and 140). gaussian's frames already answer that question exactly: a substep's
candidates are the extendable options, from the flow, with no budget.

The per-blocker "none" stays as a substep of the view, since it names its blocker and lifts. What goes is
the per-creature record in the compared encoding: parity compares the group's committed mapping.

<details>
<summary>Full numbers: gaussian decisions as SpellBench v2 kinds, 21 rows</summary>

| gaussian decision | SpellBench kind | Note |
|---|---|---|
| `Priority`: pass, land, cast, activate, special action | `pass`, `play_land`, `cast_spell`, `activate_ability`, `special_action` | `activate_mana_ability` only with manual mana |
| `Mulligan` | `mulligan` | the bottom set is `order_pick`, purpose `mulligan_bottom` |
| `DeclareAttackers` | `declare_attack`, one group | defender null for a creature that stays home |
| `DeclareBlockers` | `declare_block`, one group per defending seat | a blocker with capacity repeats |
| `TriggerOrder` | `order_pick`, one group | the last position implied |
| `Choose`, topic `Target` | `choose_target`, `finish_target_selection` | |
| `Choose`, topic `Announce`: X | `choose_number` | |
| `Choose`, topic `Announce`: mode | `choose_spell_mode` | |
| `Choose`, topic `Announce`: a divided share (601.2d) | `distribute` | gorge's engine never asks it |
| `Choose`, topic `Mana` (601.2g, 508.1i, 509.1e) | `activate_mana_ability` | no kind closes the window; gap |
| `Choose` kinds `HAND`, `PERMANENT`, `OBJECT`, `LIBRARY` (search), `SET` | `select_object`, `finish_selection` | a cost pick is `choose_cost_target` |
| `Choose` kind `OBJECT` with the mixed bit | `select_object` | the choice is a player or an object |
| `Choose` kinds `YES_NO`, `FLOW` | `choose_boolean`; a cast offered at resolution is `optional_cast` | |
| `Choose` kind `PAY` (an "unless" payment, 118.12), a kicker ask | `optional_cost` | |
| `Choose` kinds `MODAL`, `OPTION`, `WORD` | `choose_option` | |
| `Choose` kinds `NAME`, `TYPE` | `choose_name` | type with its purpose |
| `Choose` kind `COLOUR` | `choose_color` | |
| `Choose` kind `LIBRARY` (scry, surveil) | `arrange_card`, then `order_pick` | |
| `Choose` kind `DAMAGE` (510.1c) | `distribute` | the host answers it in SpellBench; below |
| `Replace` (616.1) | `choose_replacement` | |
| `Choose` kind `PLAYER` (800.4g), the starting player | none; `choose_starting_player` | the pass-on has no kind: gap |

</details>

Gaps both ways. gaussian has no `choose_pile`, `choose_cast_method` or `choose_cost_option` asks (gorge's
engine asks none of them either). SpellBench has no kind for gaussian's pass-on choice (800.4g), none that
closes a mana window, and only two seats
([line 942](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/api/spellbench-v2.md#L942)),
so a four-seat table needs seat refs past `p1`.

**The host divides combat damage** in SpellBench: lethal to each blocker in the engine's order and the rest
to the last ([line 936](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/api/spellbench-v2.md#L936)).
gaussian should not follow it in the engine or the contract: 510.1c leaves the division to the attacking
player, and a trampler's excess is a real choice. Its default answer is already that division
([10](10-combat.md), "Damage assignment"), so a parity run against a SpellBench host answers `DAMAGE` with
the default and counts it as elided.

### Search and bots: one submission path

Every seat submits the same thing: a client, a bot policy and a search seat each submit one answer per
native decision, and the engine checks it in one transaction. There is no second path for bots.

Search builds that answer inside its own tree by walking the group's substeps, whose candidates are the
flow's extendable options. That keeps branching small (one creature's few targets, not every subset) and
keeps illegal prefixes out of the tree. Whether search should step through substeps or sample whole forms
is a measurement, not a decision (slice 14).

The risk of stepping: the tree's shape depends on the order the substeps are asked in. A search that stops
early explores the first creatures in slot order more than the last, and a prior learned per substep sees
the earlier picks but not the later ones. The order is fixed (canonical), so results reproduce; whether it
biases play is what slice 14 measures.

### Parity

The canonical encoding becomes the contract's shapes. A decision record carries the contract's option set
(the attack map, the pick list with `min` and `max`); the answer record carries the committed set, order or
mapping, once per group. Engines that split a choice differently then compare equal, so the split stops
producing false mismatches.

The adapters shrink to codecs. On gaussian's side `canon_attackers.rs` and the combat half of
`canon_decisions.rs` give way to publishing the map, since the engine prices taxes and tests menace; forced
picks are elided by `min` = `max` = the candidate count, not by `forced_pick`
([`canon_may.rs`](../../crates/gx-bench/examples/xengine/canon_may.rs) line 109). On the reference engine's
side the overlay passes its native decision through, mapping ids to refs.

<details>
<summary>Full numbers: exclusion kinds of the 12-06 four-seat run, 13 rows</summary>

| Exclusion (count) | Side | Removed by this change |
|---|---|---|
| unsupported plain choose (660) | gaussian | yes: every `Choose` kind has a contract shape |
| trigger source has no ref (481) | gaussian | no: a ref problem, not a shape |
| mana plan fallback, best (406) and candidates (264) | gaussian | no: payment (grain rule 2) |
| unsupported cast announce (377) | gaussian | yes: announcements are contract kinds |
| mana plan unpayable (147) | gaussian | no |
| gift decline (369) | reference | yes: a `choose` the overlay passes through |
| read-ahead (347) | reference | yes |
| improvise generic (237) | reference | yes |
| proliferate (122) | reference | yes: the mixed pick list |
| behold cost (112) | reference | yes |
| order (94) | reference | yes: one permutation |
| destination (75) | reference | yes |
| reference engine random draws (296) | reference | no: chance |

</details>

### Decisions

<details>
<summary>Full numbers: decisions with alternatives, 6 rows</summary>

| Decision | Chosen | Alternatives | Why |
|---|---|---|---|
| Outward shape | the reference engine's native decision shapes | gaussian's steps on the wire; a new neutral shape | its client already plays gaussian; one contract for wire and parity |
| Validation | replay through the frames under the undo mark | a second, whole-form validator | one oracle of legality; the flow is exact ([10](10-combat.md)) |
| Rollback | the frame's 508.1a or 509.1a undo mark | the session's store copy only | D6: one rollback mechanism; the copy stays for a failed record append |
| Single-question view | SpellBench v2 groups | the xengine per-creature records | already specified, engine-neutral, each step names its object |
| Search's path | the same answer, built by substeps in its tree | a direct step path into the frames | one path for every seat; branching from the flow |
| Pick bounds | `min` and `max` bytes | sentinel counts 255 and 254 | a sentinel collided once (#3152) |

</details>

## LLD

### Data and read-sets

No store record changes. The map and the refusal reason are computed into the legal list buffer and
`Scratch` (D2); the frames' `mark` fields already exist (`FrameAttackers.mark`, `FrameBlockers.mark`).

| Element | Reads | Writes |
|---|---|---|
| `combat::map` | the candidate scan and pair tests of today's listing, `chars`, the check records | none (`Scratch`) |
| `combat::why` | as `combat::map`, plus one flow run | none (`Scratch`) |
| codec replay | the mapping | the steps' own writes (`COMBAT`, then the closing batch) |

### Cost and allocation

| Work | Typical | Worst |
|---|---|---|
| publish the map | one listing at the empty prefix, without the requirement cut | the same, once per declaration |
| replay a mapping | one listing per pair, as today's multi-id answer pays | one flow per pair with requirements |
| explain a refusal | nothing on success | one flow and one check scan |

The core side allocates nothing. The session's mapping buffer is an edge allocation, as the id lists of
`answer_chain` are today.

### Failure modes

<details>
<summary>Full numbers: failure modes, 6 rows</summary>

| Case | Handling |
|---|---|
| a pair the map did not list | refused before any step, `forbidden` with its check |
| a creature named twice | refused before any step, `twice` |
| a legal-looking set that misses `M` | `DONE` withheld at the end; rollback, `requirement` |
| costs unpayable after the pairs | rollback to the mark (508.1j, 734), `cost unpaid` |
| a stale tag | refused, nothing changes (as today) |
| a bot answer outside the group's substeps | refused by the session like any seat's |

</details>

## Proposed decision changes

PROPOSED, for owner approval; [00-decisions](00-decisions.md) is unchanged until approved.

- **D16 (proposed wording).** The core declares combat one extendable pair per step, legal by
  construction ([10](10-combat.md)). Every seat (a client, a bot, a search) submits a whole declaration
  as one mapping, attacker to defender or blocker to attackers; the engine's codec replays it as core
  steps inside the declaration's undo mark and commits it in one transaction, so declaration triggers see
  every attacker or blocker (CR 508.1m, 509.1i), or rolls it back and returns one refusal naming the
  restriction, requirement or cost it breaks.
- **D22 (proposed wording).** The outward API and cross-engine parity share one decision contract: the
  reference engine's native decision shapes, where a decision lists options that name their objects, with
  `min`, `max` and rule inputs as data, and an answer is one set, order or mapping. Each engine sits
  behind a thin codec; a stepping engine's codec replays an answer as steps and lifts steps only when each
  names its object. Intents between sync points are contract answers. A choice that cannot be lifted (a
  per-object yes or no that names no object) is refused at compile. This replaces the per-engine adapter
  that translates intents.

## Slices

Each is one pull request under 750 changed lines, in order; none adds an event kind or a store field.

<details>
<summary>Full numbers: slices, 14 rows</summary>

| # | Slice | Protected paths | Tests and scenarios it adds |
|---|---|---|---|
| 1 | this page, its figures, the glossary rows, nav and module map rows | `docs/glossary.md` | `check.py`, site build |
| 2 | `CHOOSE_OBJS` and `CHOOSE_HAND` bounds as `min` and `max` bytes plus a mode bit, no sentinel counts; `decision` gains `min`, `max` | none (`wire.txt` golden is re-blessed) | compile tests for any number, up to N, exactly one; `wire_golden` |
| 3 | refuse at compile a per-object yes or no inside an object loop | none | a `gx-compile` census test that fails on the #3117 shape |
| 4 | `combat::map`: every locally legal pair with its facts, no requirement cut | none | the map holds every extendable option at the empty prefix, on the 15 combat scenarios of 10 |
| 5 | `combat::why`: the check or requirement behind a withheld option | none | one case per check kind of 10 "Algorithms" |
| 6 | the declare frames open their undo mark at the first decision always | none | rollback restores the store after an unpayable tax; bench rows unchanged (`--group bench`) |
| 7 | the block frame observes `DeclareBlocker` in its closing batch, as attacks do | none | a "whenever this blocks" trigger sees every blocker; a mutant that observes per blocker is killed |
| 8 | `gx-server` codec: `Session::declare` takes one mapping; refusals carry reasons | none | session tests per refusal reason; the attack-trigger mutant still killed |
| 9 | the `decision` line carries the maps; `gx-web` passes the attack and block options through | none | `web_game.rs`, `web_cmdr.rs` with a menace and a goad board |
| 10 | damage division as one vector of amounts | none | a trampler over two blockers; default equals the old division |
| 11 | arrangement and any-number as one answer on the wire | none | scry and surveil as one ordered partition |
| 12 | the single-question view in `gx-oracle::canon`: groups and substeps; policies answer substeps | none | `botkit` alone equals series; replay equals |
| 13 | parity records per group commit; delete the per-creature combat records, tax re-pricing and `forced_pick` | none (`crates/gx-bench/examples` is benched, not protected) | parity goldens re-made; `test_parity.py`; the 12-06 four-seat rerun |
| 14 | measure search stepping substeps against sampling whole forms | none | report only, a paired arm |

</details>

## Scenarios

<details>
<summary>Full numbers: scenarios, 8 rows</summary>

| Scenario | Proves |
|---|---|
| a goaded creature left out of a mapping that could include it | refused, `requirement`; nothing declared (508.1d) |
| one blocker on a menace attacker | refused, `blockers` (702.111b) |
| a creature that can't attack alone, submitted alone | refused, `alone` (506.5) |
| a taxed attack whose total cannot be paid | rolled back to the mark, `cost unpaid` (508.1j) |
| two attackers and an "attacks alone" trigger | does not trigger; one closing batch (506.5, 508.1m) |
| the same mapping in any order | the same committed declaration |
| "sacrifice any number" | one pick list with `min` 0, no yes or no (701.21a) |
| a group abandoned half-way by a bot | nothing applied; the next answer starts the group again |

</details>

## Decided

The owner approved every open question on 12-07; the first one changed to SpellBench's shapes.

- Single "you may" on the wire (owner 12-07: "follow spellbench"): SpellBench's shapes, `choose_boolean`
  with its `source` and `purpose`, `optional_cost` and `optional_cast`; the gorge codec maps gorge's one-option
  pick to them.
- The per-blocker "none" substep stays in the single-question view: it names its object; only the compared
  per-creature record goes.
- Damage division: the controller divides, in the engine and the contract; the default division is used only in a
  parity run against a SpellBench host, which divides itself.
- Rollback: the frame's undo mark (D6); the session's store copy stays only for a failed record append.
- The decision publishes its requirement units as `required_units`; the gorge codec drops it.
- The single-question view's seat refs extend past `p1` for four seats, as gaussian-side vocabulary.

## Proposed glossary rows

<details>
<summary>Full numbers: proposed glossary rows, 6 rows</summary>

| Word | Meaning |
|---|---|
| **decision contract** | The decision shapes every client sees and parity compares: options that name their objects, `min`, `max`, rule inputs as data; an answer is one set, order or mapping. |
| **codec** | The code that maps the decision contract to one engine's own decisions and back. |
| **attack map**, **block map** | The legal (attacker, defender) and (blocker, attacker) pairs of a declaration, with their facts. |
| **pick list** | One choice of a set of objects: the candidates as options, the chosen set as the answer. |
| **question group** | One native decision asked as substeps, each naming its object, committed as one answer. |
| **substep** | One single-candidate question inside a question group. |

</details>

## References

- gorge at `28d54c578e`: [`decision.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/decision/decision.go#L14), [`combat.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/combat.go#L64), [`protocol.ts`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/web/src/protocol.ts#L1544), [SpellBench v2](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/api/spellbench-v2.md#L633).
- The 12-06 parity re-evaluation and issues #3116, #3117, #3119, #3121; fixes #3135, #3141, #3153, #3154, #3157.
- `apply_run`, named in D16 and 04, is not built as a function at the base: `control/priority.rs` names it in its module doc only, and `Session::answer_chain` is the transaction that exists.
