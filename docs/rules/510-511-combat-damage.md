# CR 510 to 511 Combat Damage and End of Combat

Combat damage is the `CombatDamage` frame: it picks this step's
participants from the first-strike snapshot, asks for divisions only where a
choice exists, and hands every assignment to one `DEAL_DAMAGE` as one event batch.
The end of combat clears the `COMBAT` facet with one event. Design:
[combat](../hld/10-combat.md); damage: [CR 120](120-damage.md). Terms:
[glossary](../glossary.md).

## Mechanism

![Sequence of calls for CR 510 between Step, CombatDamage frame, control::choose, DEAL_DAMAGE, Sba frame.](img/510-511-combat-damage-1.svg)

A first-strike damage step runs only when the first-strike snapshot is not empty
(510.4). Each creature assigns damage equal to its power; zero or less assigns
nothing (510.1a). One recipient and no trample needs no choice (510.1b to
510.1d); otherwise the seat chooses, with lethal damage first for trample
(702.19b). Every assignment is dealt as one event batch (510.2), then triggers
and priority follow (510.3, 510.3a).

| Facet | Read | Written |
|---|---|---|
| `COMBAT`, `first_strike_snap` | yes | snapshot at the first step |
| `CHARS_PT`, `CHARS_ABILITIES` (first strike, double strike, trample, deathtouch, banding) | yes | no |
| `DAMAGE` (for lethal, 702.19b) | yes | through `DEAL_DAMAGE` |
| `COMBAT` at end of combat | no | `StepEnd` (end of combat) |

Cost per transition: O(combatants) to collect, one `Choose` per split, one
`DEAL_DAMAGE` (CR 120 cost). The assignments live inline in the `CombatDamage`
frame, since a `Choose` may suspend between them; the event batch is staged in
`Scratch` ([D2](../hld/00-decisions.md), [D7](../hld/00-decisions.md)). No allocation.

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 510 | Group title | none | `definition` | none |
| 510.1 | Active player assigns attackers' damage, then defending players blockers'; no stack | `CombatDamage` frame: attackers in slot order, then defending players in APNAP order | `frame` | follows; gx follows (1 scn): `scenarios/510/an-unblocked-attacker-hits-the-seat-it-attacks.scn` |
| 510.1a | Assign damage equal to power; 0 or less assigns nothing | `CombatDamage` reads `chars` power; skips power <= 0 | `frame` | follows; gx follows |
| 510.1b | Unblocked: to what it attacks; attacking nothing assigns nothing | `CombatDamage` reads `Combatant.target` | `frame` | follows; gx follows (1 scn): `scenarios/510/an-unblocked-attacker-hits-the-seat-it-attacks.scn` |
| 510.1c | Blocked: to its blockers; none left assigns nothing; one gets all; several divided as chosen | `gx-core::control::combat` (its `assign`): a `Choose` (kind `DAMAGE`) of 0 to the power left for each blocker but the last, the last the rest | `decision` | partial: D5: trample assignment automatic; the first of two blockers may get 0 (`510/an-attacker-may-assign-nothing-to-its-first-blocker.scn`); "as though it weren't blocked" is one yes or no first (`assign::as_unblocked`, `609/a-real-blocked-creature-deals-its-damage-to-the-player-as-though-unblocked.scn`) |
| 510.1d | Blocking: to the attackers it blocks, divided as chosen when several | per-recipient amount `Choose` when blocked attackers > 1 | `decision` | follows; gx follows |
| 510.1e | The total assignment is checked; illegal assignment is reversed | bounded remainders make every assignment legal; `verify` rechecks the total | `check` | follows; gx n/a: `scenarios/unobservable.txt` (D-PB3) |
| 510.2 | All assigned combat damage is dealt at once; no priority in between | one `DEAL_DAMAGE` with one event-batch id (CR 120.4); one `DamageDealt` row per source and recipient, so one damage trigger each, or one per recipient for a trigger grouped by recipient (`trigger::dmgtrig`); a filter that asks whose controller was dealt combat damage by the ability's source this turn (CR 120.2a) is `Filter::DealtDamageToControllerBySource`, lowered by `gx-front::lower::lanes::m1_s7` from `ControlledBy` of a matching player set over an event-history count (this turn, occurrences, at least one; a combat window refuses), compiled by `gx-compile::filter` to the `DEALT_TO_CONTROLLER` atom of `gx-prog::filter`, which tests the candidate's controller seat against the source's per-turn seat mask (`gx-core::marks::damage_seats`, filled into `FilterCx::mark` by `gx-core::target::mark_of` only for a filter that reads it; a static's scope refuses it); a blocker dealt lethal damage still deals its own, at two seats and against three defending seats (`scenarios/510/a-blocker-dealt-lethal-damage-still-deals-its-own.scn`, `scenarios/510/combat-damage-against-three-seats-is-dealt-at-once.scn`, mutant `DamageOneAtATime`); a creature that dealt combat damage to "you" this turn is `Filter::DealtDamageToPlayer { combat: true }`, read from its own `DAMAGE_SEAT` row (`scenarios/510/a-real-trigger-sacrifices-only-a-creature-that-dealt-combat-damage-to-you.scn`, mutants `CombatSeatsReadAny`, `PlayerDamageCombatDropped`); a damage trigger to "a player who controls more [permanents] than you" lowers in `gx-front::lower::dmgtrig::matching` to damage to any player with a leading `Intervening(OnEvent(Compare))` of that player's count against the controller's (the loop's player read as the event's), compiled to `cond::COUNT_VS_EVENT` and tested as the damage is dealt (scenarios `a-real-combat-damage-trigger-needs-the-damaged-player-to-control-more-lands` and `a-real-combat-damage-trigger-to-a-player-with-no-more-lands-does-not-trigger`) | `op` | partial: D14: replacement-order ask splits the pass with SBAs between |
| 510.3 | Active player gets priority | `gx-core::control::priority` after the frame pops | `frame` | follows; gx follows |
| 510.3a | Damage and state-based action triggers go on the stack first | `Sba` frame, then `TriggerOrder`, then `Priority` | `frame` | follows; gx follows |
| 510.4 | First or double strike at step start: a first damage step for them, then a second for the rest and double strikers | `CombatHeader.first_strike_snap`; `Step` pushes two `CombatDamage` frames; a first-strike blocker, a first striker beside a double striker, and the first step against one seat of two (`scenarios/510/a-first-strike-blocker-deals-its-damage-first.scn`, `scenarios/510/a-first-striker-and-a-double-striker-share-the-first-step.scn`, `scenarios/510/only-first-strikers-deal-damage-in-the-first-step.scn`, mutant `NoFirstStrike`); the second step stays in its combat while an added combat phase waits (`scenarios/510/a-first-strike-attacker-keeps-the-regular-damage-step-when-a-combat-is-added.scn`, mutant `AddedStepJoinsTheWaitingPhase`) | `frame` | partial: D7: one gorge step; StepChange does not name the first-strike step,... |
| 511 | Group title | none | `definition` | none |
| 511.1 | End of combat has no turn-based action; priority | `gx-core::control::step` end of combat step | `frame` | follows; gx follows |
| 511.2 | "At end of combat" triggers; "until end of combat" ends with the phase | step-begin event for triggers; `ce` duration `EndOfCombat` expires at `StepEnd` of end of combat | `event` | partial: continuous effects follow; UntilEndOfCombat delayed triggers still... |
| 511.3 | All combatants removed from combat as the step ends; postcombat main follows | `StepEnd` (end of combat) clears `COMBAT` | `event` | follows; gx follows |

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`damageStep`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/combat.go#L2309), [`actsThisDamageStep`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/combat.go#L2222) | 510.4 partial; 510.1c partial; others correct | Coverage: 9 of 15 follow, 4 partial. Assignments are computed against the pre-step state and applied together. Trample's excess goes to the player automatically (510.1c note), and the two damage steps share one gorge step value (510.4 note). |
| Forge | [`Combat.assignAttackersDamage`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/combat/Combat.java#L761), [`dealAssignedDamage`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/combat/Combat.java#L928) | 510.1, 510.2, 510.4 correct | Damage goes into one damage table that is dealt in a single call. A blocked attacker with no blockers left assigns nothing unless it tramples. An optional legacy ordering of blockers survives behind a flag. |
| XMage | [`CombatDamageStep.beginStep`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/turn/CombatDamageStep.java#L54), [`CombatGroup.dealsDamageThisStep`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/combat/CombatGroup.java#L234) | 510.2, 510.4 correct | All groups assign, then all apply, then the simultaneous damage batch fires before state-based actions. The first damage step is skipped when no combatant has first or double strike. |
| phase.rs | [`resolve_combat_damage`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/combat_damage.rs#L118), [`deals_in_substep`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/combat_damage.rs#L479) | 510.4 correct; others not established | The first-strike participants are fixed once and stored; the regular sub-step admits creatures outside that set and current double strikers. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 7 rows</summary>

| Scenario | Proves |
|---|---|
| Blocked 0-power attacker: no damage event at all | 510.1a |
| Two blocked attackers: one divides 5 among a 2/2 and a 4/4 as 1 and 4 (the 2/2 lives), the other's blocker left and it deals nothing (`510/blocked-attackers-divide-as-chosen.scn`) | 510.1c |
| Blocker blocking two attackers divides its damage | 510.1d |
| Lifelink attacker and blocker: two life gains in one event batch | 510.2, 702.15e |
| First striker kills its blocker; the blocker deals no damage | 510.4 |
| "Until end of combat" pump ends before the postcombat main phase | 511.2 |
| A creature that left and returned during combat is not a combatant at end of combat | 511.3 |

</details>
