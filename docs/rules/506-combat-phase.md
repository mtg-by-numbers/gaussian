# CR 506 Combat Phase

The combat phase is five `Step` frames, and its state is the combatant table
under the `COMBAT` facet. Who may attack whom is the solver's pair graph;
removal from combat is one event, `RemoveFromCombat`, emitted inside every
event that causes it. Design: [combat](../hld/10-combat.md); step frames:
[turn, priority and the control stack](../hld/04-control-stack.md). Terms:
[glossary](../glossary.md).

## Mechanism

![Flow for CR 506 from ZoneMove to blocked flags unchanged: 11 boxes, coloured steps, decisions and stores.](img/506-combat-phase-1.svg)

A type loss is an attacked planeswalker or battle that lost its type, or a
combatant that stopped being a creature; a protector change also removes a battle.
Clearing the row drops its block pairs; its attackers keep attacking with no
target (506.4c), and blocked flags stay (509.1h).

| Facet | Read | Written |
|---|---|---|
| `COMBAT` | yes | `RemoveFromCombat`, `DeclareAttacker`, `DeclareBlocker`, `StepEnd` (end of combat) |
| `CHARS_TYPES` of combatants | yes, at `derive` | no |
| `CONTROLLER`, `ZONE` | yes | by the causing event |

Cost per transition: removal is O(pairs of that combatant), at most 256. No
allocation.

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 506 | Group title | none | `definition` | none |
| 506.1 | Five steps; blockers and damage skipped with no attackers; a second damage step with first strike | `gx-core::control::step` step list | `frame` | follows; gx follows |
| 506.2 | Attacking player is the active player; who may be attacked in two-player games | `gx-core::control::combat` defender set in `CombatHeader.defending_mask` | `frame` | follows; "the defending player of the source" is the `DEFENDING_PLAYER` filter atom (`gx-core::control::combat::defended::defending_of_source`, scenario `an-attackers-defending-player-is-the-seat-it-attacks.scn`); gx partial (506.2 partial) |
| 506.2a | Multiplayer defending players: all opponents, or one chosen (507.1) | `gx-core::control::game` variant flags, read by `gx-core::control::combat` | `frame` | follows; gx partial (506.2a partial) |
| 506.2b | Shared team turns: attacking and defending teams | `gx-core::control::game` team variant (CR 805), read by `gx-core::control::combat` | `frame` | n/a: shared team turns not offered |
| 506.3 | Only creatures attack or block; only players, planeswalkers, battles are attacked | `gx-core::control::combat` solver pair graph node kinds | `check` | follows; gx follows (3 scn): `scenarios/506/an-attacker-deals-damage-to-what-it-is-attacking.scn` |
| 506.3a | Noncreature put onto the battlefield attacking or blocking is never a combatant | `gx-state::zone` enter-attacking path: no combatant row | `check` | follows; gx follows |
| 506.3b | Entering attacking under a non-attacking player: not attacking | `gx-core::exec` `ENTER_ATTACKING` checks the attacking seat | `check` | follows; gx follows |
| 506.3c | Entering attacking a gone player or permanent: not attacking | `gx-state::zone` enter-attacking path, target resolve | `check` | follows; gx follows |
| 506.3d | Entering attacking after declare attackers: unblocked | `gx-state::event` `DeclareAttacker` with the entered flag sets `forced_unblocked` | `event` | follows; gx follows (1 scn): `scenarios/508/a-creature-put-onto-the-attack-after-blocks-is-unblocked.scn` |
| 506.3e | Entering blocking an attacker not attacking that player: not blocking | `gx-core::exec` `ENTER_BLOCKING` `attacked_seat` checks the attacked seat (a battle's protector, a planeswalker's controller) | `check` | follows; gx follows |
| 506.3f-506.3g | A battle never becomes an attacking or blocking creature | `gx-core::exec` `ENTER_ATTACKING` and `ENTER_BLOCKING` refuse a permanent that is also a battle, so a creature-battle stays on the battlefield in no combat role (`scenarios/506/a-creature-battle-never-enters-attacking-or-blocking.scn`) | `check` | follows: the enter paths never put a battle into combat; gx follows (1 scn): `scenarios/506/a-creature-battle-never-enters-attacking-or-blocking.scn` |
| 506.4 | Removal from combat: leaves, control or protector change, phase out, effect, type loss, regenerate | `gx-state::event` `RemoveFromCombat`, emitted in the event batch of a `ZoneMove`, `ControlChange`, `PhaseOut` or regeneration; the combat check of `act` runs on a batch that writes `PHASING`, so a phased-out combatant leaves in the batch of its `PhaseOut` | `event` | partial: attacked planeswalker stays attacked after control change or type loss |
| 506.4a | Restrictions read only at declaration; later effects do not remove | `gx-core::control::combat` declaration solver; a "can't attack" static that enters afterwards leaves the declared attacker in combat (`scenarios/506/a-declared-attacker-stays-when-a-restriction-appears.scn`) | `check` | follows; gx follows |
| 506.4b | Tapping or untapping a combatant changes nothing | `Tap` write-set excludes `COMBAT` | `event` | follows; gx follows |
| 506.4c | Attacker of a removed planeswalker or battle stays attacking nothing | `RemoveFromCombat` sets attackers' `target` to none and leaves their `defending` seat: who may block them is our reading with 508.5, the player who was defending (`gx-core::control::combat::block::pairs` `attacks`; scenarios `an-attacker-whose-planeswalker-changed-hands-is-not-blocked-by-its-new-controller`, `an-attacker-whose-planeswalker-changed-hands-is-blocked-by-its-old-controller`) | `event` | follows; gx follows |
| 506.4d-506.4e | Blocker-planeswalker and planeswalker-battle double roles leave only when both roles end | `gx-core::control::combat` `leaves_as`: the store keeps one row per object, so a blocking attacked planeswalker has an `ATTACKED` row and the `BLOCKING` status bit for its second role. The row leaves only when the object is neither a planeswalker or battle nor a blocking creature (`BLOCKING`, creature, controller defends); `combat::is` reads such a row as a `BLOCKER` for damage and `recipient` stops treating it as attacked once the type is gone (`scenarios/506/a-planeswalker-creature-blocker-leaves-combat-only-when-it-is-neither.scn`, `scenarios/506/a-creature-planeswalker-blocker-stays-a-blocker-when-it-stops-being-attacked.scn`, `scenarios/506/an-attacked-planeswalker-battle-leaves-combat-only-when-it-is-neither.scn`) | `check` | follows: both orders pass; attackers of a permanent that stops being a planeswalker keep their target row but deal it no damage; gx follows |
| 506.5 | Attacks alone, is attacking alone, blocks alone | "Attacks alone" (a trigger, exalted): `gx-core::control::combat::attack` `observe` counts the declared attackers (skipping `ENTERED`) and calls `gx-core::trigger::keyword::exalted_attacks_alone` when one, and `cond::ATTACKS_ALONE` reads `gx-core::trigger::attack::declared_alone`. "Is attacking alone": `StaticCond::SourceAttackingAlone` (`ObjectState::AttackingAlone` of the source) lowers a "can't be blocked as long as it's attacking alone" static to one `Kind::CantBeBlockedBy` check of its source (`gx-compile::combat::unblockable_alone`, `flags::SOURCE_ATTACKING_ALONE`), and `StaticCond::HostAttackingAlone` (`flags::HOST_ATTACKING_ALONE`, scope `Attached`) to one of its host; `gx-core::control::combat::checks` `attacks_alone` holds when the creature is an attacker and no other creature is, whatever each attacks (`scenarios/506/a-creature-is-not-attacking-alone-while-another-attacks-another-player.scn`, `scenarios/506/an-enchanted-creature-is-not-attacking-alone-while-another-attacks-another-player.scn`, `scenarios/506/a-creature-attacking-a-planeswalker-alone-is-attacking-alone.scn`, `scenarios/506/an-enchanted-creature-attacking-alone-is-not-blocked.scn`, mutants `AloneCountsOneDefender`, `AloneOnlyAtAPlayer`, `AloneIgnoresOthers`, `HostAloneReadsSource`, `CompanyUnread`, `CountsItselfAsCompany`) | `check` | follows; gx follows: a "can't be blocked" of the source or the host reads "is attacking alone"; "can't attack or block alone" and "can only attack alone" are `Kind::Company` checks, judged over the whole declaration (`gx-core::control::combat::checks::company`; `scenarios/506/a-real-creature-that-cannot-attack-alone-attacks-with-another.scn`, `scenarios/506/a-real-creature-that-can-only-attack-alone-attacks-alone.scn`) |
| 506.6 | Attacks a player alone | none: no card that compiles says "attacks a player alone" | `check` | unknown: not reached; gx not-impl: no effect reads it |
| 506.7 | Had to attack: requirement active at declaration | `gx-core::control::combat::attack` `declare` sets `DECLARE_HAD_TO` on the `DeclareAttacker` event when `require::required` holds (a must-attack or attack-a-player effect, goad included) as the attacker is declared; `gx-state::event::emit::combat` stores it as `row_flag::HAD_TO` on `Combatant.flags` (never for an entered row); `gx-core::control::combat::defended::had_to_attack` reads it into `defender::HAD_TO`, which `Filter::HadToAttack` (`atom::HAD_TO_ATTACK`) tests at a trigger subject and a combat damage source (`scenarios/506/a-creature-that-had-to-attack-is-told-from-one-that-chose-to.scn`, mutants `HadToAttackNeverSet`, `HadToAttackByChoice`). Layout change approved by the owner 12-15 (the bit was reserved) | `event` | follows; gx follows (an attack requirement that is only a combat-wide check, `Active::has_attack_reqs`, is not read) |
| 506.8 | Cast or activate only before or after a combat point | `gx-core::control::cast::turn_bound::combat_window_ok` (`Casting::OnlyCombatWindow`, `flag::COMBAT_WINDOW`; `scenarios/506/before-blockers-declared-closes-even-with-no-blockers.scn`, mutant `CastIgnored`; edge: `CombatWindowOpensInMain1`) | `check` | follows; gx follows |
| 506.8a-506.8b | Before or after attackers or blockers are declared means the turn-based action | `gx-core::control::cast::turn_bound::combat_window_ok` reads the turn cursor, not the declaration count (`scenarios/506/before-attackers-declared-closes-even-with-no-attackers.scn`, `scenarios/506/before-blockers-declared-closes-even-with-no-blockers.scn`, mutants `BeforeAtkZero`, `BeforeBlkZero`) | `check` | follows; gx follows |
| 506.8c-506.8d | Several combat phases: "during combat" any; otherwise the first | `gx-core::control::cast::turn_bound::combat_window_ok` reads `CombatHeader.phase_ix` (incremented on `StepBegin(BEGIN_COMBAT)`, cleared on `TurnBegin`): "during combat" opens in any combat phase (`scenarios/506/during-combat-before-blockers-works-in-a-second-combat-phase.scn`, mutant `DuringCombatFirstOnly`), while a bare combat point holds only while `phase_ix <= 1` (`scenarios/506/before-combat-damage-closes-after-the-first-combat-phase.scn`, mutant `FirstCombatLater`) | `check` | follows; gx follows |
| 506.8e | Skipped declare blockers: "only before [combat point]" holds only before declare attackers ends (or precombat main ends if combat is skipped) | `gx-core::control::cast::turn_bound::combat_window_ok` (`scenarios/506/before-blockers-closes-at-end-of-combat-when-blockers-are-skipped.scn`, mutant `BeforeBlkOpenInEndCombat`; combat skipped: `scenarios/506/before-combat-damage-closes-when-the-combat-phase-is-skipped.scn`, mutant `BeforeDmgOpenInMain2`) | `check` | follows; gx follows |
| 506.8f | Skipped declare blockers: "only during combat after blockers are declared" cannot be cast | `gx-core::control::cast::turn_bound::combat_window_ok` (`CombatWindow::DuringCombatAfterBlockers`, `combat_window::DURING_COMBAT_AFTER_BLOCKERS`): open from the declare blockers step on, and only in a combat phase where attackers were declared (CR 508.8), for a spell and for an activated ability (`scenarios/506/a-spell-after-blockers-makes-an-unblocked-attacker-blocked.scn`, `scenarios/506/an-attacker-made-blocked-by-an-ability-after-blockers.scn`, mutants `CastIgnored`, `ActIgnored`); a real card shows the skipped step: `scenarios/506/after-blockers-closes-when-the-declare-blockers-step-is-skipped.scn`, mutant `AfterBlkSkipped` | `check` | deviates 506.8f: D13: after-blockers window admitted in end of...; gx follows (3 scn) |
| 506.8g | Same timing rules for abilities | `gx-core::control::activate::costs::requires` (`ActCond::CombatWindow`, `leg::COMBAT_WINDOW`) shares `combat_window_ok` with spell casting (`scenarios/506/before-attackers-declared-closes-even-with-no-attackers.scn`, `scenarios/506/before-combat-damage-closes-after-the-first-combat-phase.scn`, mutant `ActIgnored`; edge: `BeforeAtkOpenInDeclareStep`) | `check` | follows; gx follows |

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`removeNoncreatureCombatants`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/combat_removal.go), [`apply_zone.go#move`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/events/apply_zone.go) | partial | Coverage: 21 of 30 follow. 506.4 partial: an attacked planeswalker stays attacked after a control change or type loss. 506.8f deviates: an after-blockers window opens in end of combat when blockers were skipped. |
| Forge | [`Combat.removeFromCombat`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/combat/Combat.java#L602), [`removeAbsentCombatants`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/combat/Combat.java#L641) | 506.4 partial; others not established | Removal is a sweep for cards no longer on the battlefield or no longer creatures, run at fixed points, not at the moment of the change. |
| XMage | [`Combat.removeFromCombat`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/combat/Combat.java#L1619), [`checkForRemoveFromCombat`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/combat/Combat.java#L171) | 506.4 partial; others not established | Explicit removal plus a check that drops combatants that stopped being creatures; the attacked-permanent type-loss cases (506.4d, 506.4e) were not found. |
| phase.rs | [`prune_object_from_combat`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/combat.rs#L801), [`type_changed_attacked_permanents`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/combat.rs#L962) | 506.4 correct; others not established | Pruning is called from the zone and control paths, and attacked permanents whose type changed are listed and retired, which covers 506.4's type-loss clauses. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 10 rows</summary>

| Scenario | Proves |
|---|---|
| Attacking creature regenerates: removed from combat, deals no damage | 506.4 |
| Attacked planeswalker changes control: removed; attacker stays attacking, deals no damage unblocked | 506.4, 506.4c |
| Declared attacker stays attacking when a "can't attack" static enters afterwards | 506.4a |
| An attacked planeswalker-creature that blocks stays in combat with only its planeswalker type left, and leaves when it loses that too | 506.4d |
| An attacked planeswalker-battle stays in combat with only its battle type left, and leaves when it loses that too | 506.4e |
| A creature-battle put onto the attack or the block stays on the battlefield in no combat role | 506.3f, 506.3g |
| Tapping a blocker after blocks: still blocks, still deals damage | 506.4b |
| Token put onto the battlefield attacking under an opponent's control: not attacking | 506.3b |
| Second combat phase: "cast only before blockers" spell legal only in the first | 506.8d |
| Blockers skipped: "only after blockers are declared" spell not castable | 506.8f |

</details>
