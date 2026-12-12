# CR 507 to 508 Beginning of Combat and Declare Attackers

Declaring attackers is the `DeclareAttackers` frame: one `Choose` per
candidate creature in slot order, whose options are only the targets that
keep the declaration extendable to the requirement maximum. Attack costs are
paid through the same cost and mana code as casting. Design:
[combat](../hld/10-combat.md); triggers: [triggered abilities](../hld/08-triggers.md).
Terms: [glossary](../glossary.md).

## Mechanism

![Flow for CR 507 from ChooseDefender to Commit: 7 boxes, coloured steps, decisions and stores.](img/507-508-declare-attackers-1.svg)

A multiplayer game first chooses the defender (507.1); candidates come in slot
order (508.1a) and each action declares one attacker, a target, or finishes
(508.1b-d, [D16](../hld/00-decisions.md)), with bands announced when any chosen
creature has banding (508.1e). Optional costs lock the total (508.1g-h) and are paid
in a mana window (508.1i-j); the commit is one event batch of `Tap` and one
`DeclareAttacker` per creature, then triggers (508.1f, k, m).

| Facet | Read | Written |
|---|---|---|
| `CHARS_TYPES`, `CHARS_ABILITIES` (haste, vigilance, banding, defender) | yes, through signatures | no |
| `TAPPED`, `CONTROL_SINCE`, `CONTROLLER` | yes | `Tap` writes `TAPPED` |
| `COMBAT` | yes | `DeclareAttacker` |
| `HISTORY` (seats attacked this turn) | yes | `DeclareAttacker` |

Cost per transition: one option list per candidate, each option one O(1)
extendability test when no count or alone check is active, otherwise one flow.
No allocation.

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 507 | Group title | none | `definition` | none |
| 507.1 | Active player chooses the defending player when opponents do not all defend | `DeclareAttackers` prelude `Choose` (skipped under attack-multiple-players) | `decision` | n/a: gorge: every opponent is a defending player (no choice) |
| 507.2 | Active player gets priority | `gx-core::control::priority` | `frame` | follows |
| 508 | Group title | none | `definition` | none |
| 508.1 | Declaring attackers is a turn-based action in ordered steps; illegal declarations are reversed | `DeclareAttackers` frame (legal by construction; unpayable attack costs roll back to the 508.1a undo mark) | `frame` | follows |
| 508.1a | Choose attackers: untapped, not battles, haste or continuous control | `DeclareAttackers` candidate filter: signature mask plus `CONTROL_SINCE`; opens the 508.1a undo mark when an attack cost is active | `filter` | follows |
| 508.1b | Announce the player, planeswalker or battle each attacks | per-creature `Choose` options, one per legal target; a filter's "attacking you" is `Filter::AttackingPlayer` (`atom::ATTACKING_SEAT`, `Filter::reads_defender`), a *seat* target in the attacker's combat-table row — a planeswalker or battle attacked is no player — read by `gx_core::control::combat::defender_code` where the candidate is built — lowered by `gx-front::lower::lanes::m1_t8` from the release's `ObjectFilter::AttackingDefender`, and compiled by `gx-compile::filter` (scenario word `where attacking-you`) | `decision` | follows |
| 508.1c | Restrictions must be obeyed | `AttackForbid`, `CountBound`, `Alone` checks in the solver; "can't attack" is a `chars` rule bit (w11-rule); "can't ... unless" checked at declaration on finished characteristics, gated on zone list, `self_only`, and level/solved flags with one battlefield-segment read per `(controller, n)` per declaration: `gx-core::control::combat::rule::unless` | `check` | partial: per-source "can't attack a player it already attacked this turn"... |
| 508.1d | Obey the maximum number of requirements without paying costs | `combat::require` and `combat::checks`: a `chars` rule bit per "attacks if able" requirement; tax-free targets set the bar (`DONE` waits for a tax-free requirement, never a taxed one); a candidate whose own cost is zero is still dropped when its tap (508.1f) would leave the already-declared attackers' costs (508.1h) unpayable | `check` | follows |
| 508.1e | Announce bands | `Choose` after targets when any chosen creature has banding (702.22c) | `decision` | not-impl: LOUD: banding unregistered; gx not-impl: no scenario cites it |
| 508.1f | Tap the chosen creatures (not a cost) | `DeclareAttackers` emits `Tap` for creatures without vigilance; a tapped mana source is out of the supply the locked attack cost is paid from (508.1h), so the declaration of one that would tap is tested against the supply without it | `event` | follows |
| 508.1g | Choose optional attack costs | `combat::checks` `AttackCost` checks read via `Program::combat_checks`; a card's tax ("can't attack you unless its controller pays") is `gx-ir::rule::AttackTax` from `gx-front::lower::rule`, one check from `gx-compile::combat` in `Row::combat`, served by `RealBook` (mandatory attack costs built; optional choices not yet built); a tax gated on its source ("as long as this is untapped", CR 611.3a) carries `gx_prog::combat::flags`, and a check whose condition fails at the declaration is not collected | `decision` | follows |
| 508.1h | Total cost to attack is locked in | `DeclareAttackers` `TOTAL` stage locks summed `AttackCost` pips into the frame plan; a check's scope says which defences it covers: `AttackingYou`, or `AttackingYouOrYours` (the seat and the planeswalkers it controls), tested against the attacker's target; the payability test leaves out every declared non-vigilance mana attacker, not only the first two, as a slot bitmask | `op` | follows |
| 508.1i | Mana abilities may be activated | `DeclareAttackers` `MANA` stage (`combat::pay`) mana window, as in casting | `frame` | follows |
| 508.1j | Pay all costs; no partial payment | `DeclareAttackers` `PAY` stage (`gx-core::mana` payment; failure rolls back to the 508.1a undo mark) | `op` | follows |
| 508.1k | Chosen creatures become attacking creatures | `DeclareAttacker` event writes combatant rows | `event` | follows |
| 508.1m | Attack triggers trigger | `DeclareAttacker` event matched by `gx-core::trigger` with `gx-view::trig_index` | `index` | follows |
| 508.2 | Active player gets priority | `gx-core::control::priority` | `frame` | follows |
| 508.2a | Attack triggers only at declaration, not on later characteristic changes | `gx-core::trigger` with `gx-view::trig_index` matches the event, never the `COMBAT` state | `index` | follows |
| 508.2b | Declaration triggers go on the stack before priority, any order of triggering | `gx-core::control::trigger` before the `Priority` push | `frame` | follows |
| 508.3 | Attack trigger conditions vary | `gx-ir::ability` trigger conditions over `DeclareAttacker` | `front` | follows |
| 508.3a | "Whenever [a creature] attacks [target]"; not when entering attacking | trigger filter on the declared pair: the attacker filter is the row's, and "you" or "you or a planeswalker you control" is the row's `seat::DEFENDER`/`seat::WALKERS` bits tested against the declaration's target (`gx-core::trigger::attack`, lowered by `gx-front::lower::atkdef`); an entered `DeclareAttacker` carries the entered flag, which the filter excludes | `index` | follows |
| 508.3b | "Whenever [a player or permanent] is attacked" | `gx-core::trigger::attack` `first` on the declaration's `seat::DEFENDER` and `seat::FIRST` bits: the first creature declared against the controller this combat, once (each declaration is its own event batch) | `index` | follows |
| 508.3c-508.3d | "Whenever [a player] attacks (with a creature)" | the `seat::YOU` relation on the attacker's controller, and `gx-core::trigger::attack` `first` on the `seat::FIRST` bit for "whenever you attack": the first creature the controller declares this combat, once; "whenever you attack with two or more creatures" and "whenever another player attacks with two or more creatures" are `TriggerEvent::AttacksWith` (lowered by `gx-front::lower::lanes::m1_z14`), compiled by `gx-compile::layout::atkwith` to the attack row with the attacking player's relation and a trigger-time `cond::COUNT` of the attacking creatures equal to the minimum, so the declaration triggers it once; "whenever one or more creatures you control attack" (any attacking player, the attackers' own filter, minimum one) lowers in `gx-front::lower::lanes::m1p_combat`; a real card's "whenever you attack" (the release's player attack event) lowers to the same `TriggerEvent::AttacksWith` with any attacker and a minimum of one (`gx-front::lower::lanes::m1p_raid`; scenarios `whenever-you-attack-on-a-real-card-triggers-once`, mutant `PlayerAttacksPerAttacker`, and `whenever-you-attack-on-a-real-card-ignores-another-players-attack`, mutant `PlayerAttacksAnyPlayer`) | `index` | follows |
| 508.3e | "Whenever [a player] attacks [another player]" | `gx-core::trigger::attack` `first` on the `seat::EACH_PLAYER` bit: once for each player attacked, only when the declaration's target is a seat (an attack on a planeswalker or battle is not one) | `index` | follows |
| 508.3f | "Attacks and isn't blocked" triggers in declare blockers | `gx-core::control::combat` `block` `pc::SENT` stages one `Act` of cause `act_kind::BLOCKERS_DECLARED` per live attacking row once the last defending seat finishes, after the `DeclareBlocker` batches and before the step's priority (508.2b, 509.2a); `gx-view::trig_index` maps `On::Unblocked` to it and `gx-core::trigger::program` takes an attacker only with `c` 0 and no blocked mark (`scenarios/508/an-unblocked-attacker-triggers-after-blockers-are-declared.scn`) | `index` | partial: through a scenario word only; no gx-front lowering or compile path emits `On::Unblocked`, so no card reaches it (#2152) |
| 508.4 | Entering attacking: controller chooses what it attacks, or the effect says | `gx-state::zone` enter-attacking path with a `Choose` over legal targets; the entered `DeclareAttacker` row never sets the header's `attacked_seats`, so its controller did not attack this turn ("raid", scenario `a-creature-put-onto-the-attack-is-no-attack-this-turn`, mutant `AttackedSeatsCountEntered`) | `decision` | partial: enters tapped only when its text says so; the controller does not... |
| 508.4a | Named player gone or permanent gone: enters, not attacking | enter-attacking path target resolve (`ObjRef` stale or seat left) | `check` | follows |
| 508.4b | Effect stating a creature is attacking a gone target: does not attack | `ENTER_ATTACKING` op target resolve | `check` | follows |
| 508.4c | Entering attacking ignores declaration requirements and restrictions | enter-attacking path does not call the solver | `op` | follows |
| 508.4d | Entering attacking after declare attackers: unblocked | an entered `DeclareAttacker` sets `forced_unblocked` when blockers are declared | `event` | follows |
| 508.4e | Several effects putting a creature onto the battlefield attacking: each one's choice of what it attacks still holds, whatever the order they apply in (new at the 2026-11-06 pin) | `gx-core::exec` `ENTER_ATTACKING` leaves an already-attacking creature's attacker row alone, so the first applied effect's defender holds (`scenarios/508/two-enter-attacking-effects-keep-their-own-choice.scn`) | `check` | unknown: not located; gx follows: the chosen defender stands |
| 508.5 | "Defending player" of an attacker is the player it attacks or that player's permanent's controller | `gx-ir::value` `DefendingPlayer(obj)` reads `Combatant.target`; `gx-core::exec::attacked_by` reads each attacker's own combat row (`each-attacker-has-its-own-defending-player`, engine point `AttackedIsFirstAttackersTarget`, `r5_choose`); `gx-core::control::combat::defended::defending_of_stack` (called by `filter_cx::prepare` and `exec::each::get` for `prop::DEFENDING`) reads the live combat row first (508.7) and falls back to the saved `defender + 1` in `counters_1` on a compiled `On::Attacks` trigger when that seat is still in the game (113.7a, 800.4a; scenarios `an-attack-trigger-keeps-its-defending-player-when-the-attacker-dies`, `an-attack-triggers-defending-player-target-stays-legal-after-removal`, `a-blocker-count-trigger-does-not-read-its-count-as-a-defending-player`; engine point `defending-fallback-ignores-on-attacks`, `EngDefendingFallback`) | `op` | partial: triggers bind attacked seat (Attacking survives removal); non-trigger...; gx follows: an attacking creature's own ability reads the player it attacks, and an attack trigger keeps that defending player when the attacker dies or is removed from combat (M1DB-6) |
| 508.5a | Multiplayer: one defending player per attacker | `gx-core::exec::attacked_by` reads the attack target of that attacker's own combat row, per attacker; engine point `AttackedIsFirstAttackersTarget` (group `R5Choose`) | `op` | follows; gx follows: producer `gx-compile::routine::m1z_10` (`Damage { to: AttackedBy(Source) }` emits `GET ctx.self, #ATTACKED`); scenario `each-attacker-has-its-own-defending-player` (four seats; two attackers on two seats each take life from their own attacked seat, the fourth seat none); the "controller chooses among several defending players" sentence is not observable here (an attacker has one target, 508.1b) |
| 508.6 | "Attacking a player" and "attacked a player" | `COMBAT` for attacking; `attacked_seats_turn` history for attacked; scenarios `attacking-you-is-the-seat-not-any-attacker` (mutant `AttackingAnywhere`), `a-creature-that-attacked-you-still-did-after-it-left-combat` (mutants `AttackedUsesCurrentTarget`, `AttackedClearedOnRemoval`) | `filter` | follows |
| 508.7 | Reselecting what a creature attacks | `gx-core::exec::reselect` `RESELECT creature` (`control::combat::reselect` lists the defenders): its controller chooses among them and one `ReselectAttack` event rewrites the attacker row's `target` (`scenarios/508/a-reselected-attacker-attacks-the-new-defender-but-did-not-attack-again.scn`) | `op` | partial: a real card now lowers and compiles to `RESELECT` (Oracle id eaffdf95, through `gx-front::lower::lanes::m1_z8` and `gx-compile::routine::m1z_8`), but no registered mutant reaches gx-core exec (MUT-ENG-1); the breaks are hand-checked |
| 508.7a | Not removed, not attacking again; still counts as attacking the first target | the `ReselectAttack` fold rewrites only `Combatant.target`; `declared_target`, `attacked_seats` and the history tallies stay, no `DeclareAttacker` row is staged, so no attack trigger sees it (`scenarios/508/a-reselected-attacker-attacks-the-new-defender-but-did-not-attack-again.scn`); the declared player is kept for the combat in the facts word (`facts::ATTACKED_SEAT`, written by the declaration batch of `gx-core::control::combat::attack` `tap`, cleared as the next combat phase begins, read by `gx-core::control::combat::declared`) and read by the `ATTACKED_CONTROLLER_THIS_COMBAT` filter atom (`scenarios/508/a-creature-that-attacked-you-still-did-after-it-left-combat.scn`, `gx-core/tests/declared_defender.rs`); the release's "attacked you this combat" filter (`Condition` of an `Attack` event history, window `ThisCombat`, at least one) lowers to it in `gx-front::lower::lanes::m1_z12` and compiles in `gx-compile` (`gx-front/tests/attack_history.rs`, `gx-compile/tests/attack_history.rs`); a count of the attackers that did not attack the controller reads the declared seat, not the live target (`scenarios/508/another-player-attacks-with-two-and-none-attacked-you.scn`, `AttackedUsesCurrentTarget`); the real card that asks it still refuses at its counted attack-batch trigger (`shape:batch count`, see 603.2c) | `event` | follows |
| 508.7b | Reselection ignores requirements and restrictions | `gx-core::exec::reselect` checks none of the declaration's requirements, restrictions or costs for the new defender (`scenarios/508/a-reselection-ignores-an-attack-restriction.scn`: a creature under "can't attack" is still reselected; mutant (engine point in `gx-core::exec` `RESELECT`): `reselect-checks-restrictions`) | `op` | partial: a real card now lowers and compiles to `RESELECT` (Oracle id eaffdf95, through `gx-front::lower::lanes::m1_z8` and `gx-compile::routine::m1z_8`), but no registered mutant reaches gx-core exec (MUT-ENG-1); the breaks are hand-checked |
| 508.7c-508.7e | Reselected target must be an opponent's, the chosen defender's, within range of influence | `control::combat::reselect::defenders`: every opponent still in the game, each planeswalker such an opponent controls and each battle such an opponent protects, never the attacking seat or its permanents, never a seat that left (`scenarios/508/a-reselect-cannot-name-the-controller-or-a-defender-out-of-range.scn`). 508.7d: gaussian plays every multiplayer game with the attack-multiple-players option (CR 802.2), so the one-defending-player filter never applies. 508.7e: Commander has no range of influence (CR 801 is not in use), every opponent is in range; 508.7c mutant (engine point in `control::combat::reselect::defenders`): `reselect-offers-attacking-seat`, killed by `a-reselect-cannot-name-the-controller-or-a-defender-out-of-range` and `a-reselected-attacker-attacks-the-new-defender-but-did-not-attack-again` | `filter` | partial: a real card now lowers and compiles to `RESELECT` (Oracle id eaffdf95, through `gx-front::lower::lanes::m1_z8` and `gx-compile::routine::m1z_8`), but no registered mutant reaches gx-core exec (MUT-ENG-1); the breaks are hand-checked |
| 508.8 | No attackers: skip declare blockers and combat damage | `gx-core::control::step` reads `CombatHeader.n_combatants` after declare attackers | `frame` | partial: D8: creatures put onto battlefield attacking don't stop the skip |

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`askAttackers`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/combat.go#L64), [`validateAttackDeclarationChosen`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/combat.go#L902), [`RequiredQuota`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/decision/required.go#L311) | 508.1d partial; 508.7 partial; others mostly correct | Coverage: 26 of 42 follow, 12 partial. The attack quota counts required creatures by an ascending-price greedy, not requirement units (508.1d note). Banding is unregistered (508.1e). Planeswalker reselection is absent (508.7). |
| Forge | [`AttackConstraints.getLegalAttackers`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/combat/AttackConstraints.java#L77), [`CombatUtil.validateAttackers`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/combat/CombatUtil.java#L83) | 508.1c-d correct | Enumerates attack maps built from the sorted requirement list, counts violations of each and accepts a declaration with no more violations than the best map. "Only alone" creatures are tried as one-creature attacks first. |
| XMage | [`Combat.checkAttackRequirements`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/combat/Combat.java#L474), [`checkAttackRestrictions`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/combat/Combat.java#L599) | 508.1d partial | Forces each required creature to attack a forced defender in turn; a requirement on a player who has left returns early from the whole check, which its own comment flags as a bug. |
| phase.rs | [`validate_attackers`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/combat.rs#L1751), [`AttackDeclarationConstraints`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/combat.rs#L5315) | not established | The attack side mirrors the block-side exact model (see [combat](../hld/10-combat.md#how-the-reference-engines-do-it)); its search was not read for this doc. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 22 rows</summary>

| Scenario | Proves |
|---|---|
| Summoning-sick creature without haste is not offered | 508.1a |
| "Attacks each combat if able" plus "can't attack alone", no other creature able: not attacking is legal | 508.1c, 508.1d |
| Two "attacks if able" creatures and "no more than one creature can attack": either alone is legal, none is not | 508.1d |
| Attack tax of {2} per creature, three requirements, two mana: declaring none is legal | 508.1d, 508.1h |
| Attack tax of {1} on "you or planeswalkers you control": the taxed seat and its planeswalker are not offered, another seat is | 508.1g, 508.1h |
| Vigilance attacker is not tapped; others are tapped before attack triggers resolve | 508.1f, 508.2b |
| "Whenever a player attacks you" does not trigger for a creature put onto the battlefield attacking | 508.3e |
| "Attacks and isn't blocked" fires at the declaration of blockers, for each unblocked attacker, and not for one whose blocker left combat | 508.3f, 509.3g |
| "Whenever a creature attacks you or a planeswalker you control": two creatures on the second seat trigger each wording twice, a third seat's attacker none, and the second seat's planeswalker only the wording that names one | 508.3a, 603.2 |
| "Whenever you attack" triggers once per combat: the first seat's watcher fires for the first of two creatures it declares against two different players, and a third seat's watcher of the same wording never fires | 508.3d |
| "Whenever you attack with two or more creatures" (a real card): three attackers trigger it once, one attacker never | 508.3d |
| "Whenever another player attacks with two or more creatures" (the same card): the attacking player's two attackers trigger it once and they draw; the controller's own-attack wording does not hear it; one of the two at the controller and nothing is drawn | 508.3d |
| "Whenever one or more creatures you control attack" (a real card): two attackers at two players trigger it once, and it counts both | 508.3d |
| "Whenever you're attacked" triggers once for each attacked player: two creatures on the second seat fire its watcher once, a third seat's attacker once, and an un-attacked seat's watcher never | 508.3b |
| "Whenever you attack a player" triggers once for each player attacked: two creatures on one player and one on another fire the watcher twice | 508.3e |
| Ninjutsu creature enters attacking the planeswalker its returned creature attacked | 508.4 |
| Creature enters attacking a player who left: enters, not attacking | 508.4a |
| A second "enters attacking" effect naming another player leaves the first defender, so combat damage goes there | 508.4e |
| A reselected attacker attacks the new defender and did not attack again: its attack watchers fire once and its combat damage goes to the new defender | 508.7a |
| The attacking seat and a seat that left are never offered as the new defender | 508.7c |
| A creature declared against a player still attacked that player after it is removed from combat; the next combat clears it | 508.7a |
| A watcher counts the attackers that attacked its controller this combat as declared: none draws for the attacking player, and one that was reselected away still counts | 508.7a |
| No attackers: the game goes from declare attackers to end of combat | 508.8 |
| "Attacking you" is the seat the creature attacks: three creatures attack the caster, one another seat, one the caster's planeswalker, and only the three are | 508.1b |
| An attack trigger keeps its defending player when the attacker dies before resolution: only the defending player's tapped creature untaps | 508.5, 113.7a |
| An attack trigger targeting a creature defending player controls keeps its target legal when the attacker is removed from combat before resolution | 508.5, 608.2b |
| A blocker-count trigger with no live attacker does not read its blocker count minus 1 as a defending player | 508.5, 509.3e |

</details>
