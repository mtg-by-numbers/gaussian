# CR 120 Damage

Damage is one op, `DEAL_DAMAGE`, that runs CR 120.4's four parts in order:
redirect, replace and prevent, turn into results, then the damage event. Each
part's output is an event made through `act`, so replacement, triggers and
state-based actions see damage the same way whatever dealt it. Mechanisms:
[replacement and prevention](../hld/07-replacement.md),
[triggered abilities](../hld/08-triggers.md),
[state-based actions](../hld/09-sba.md). Terms: [glossary](../glossary.md).

## Mechanism

![Flow for CR 120 from DEAL_DAMAGE op to trig_index: 9 boxes, coloured steps, decisions and stores.](img/120-damage-1.svg)

The four parts are CR 120.4a to 120.4d. Every result is an event made through
`act` ([D4](../hld/00-decisions.md)), so each result meets its own replacements
(120.4c); zero damage emits nothing and triggers nothing (120.8). The excess
split of `DEAL_DAMAGE_EXCESS` reads the damage already marked on the recipient
(`MarkDamage`) and the source's deathtouch (CR 702.2b), so one point from a
deathtouch source is lethal and the rest is excess (120.4a).

<details>
<summary>Full numbers: mechanism, 8 rows</summary>

| Recipient or source | Condition | Result event | CR |
|---|---|---|---|
| player | no infect | `LoseLife` | 120.3a |
| player | infect | `AddCounters` poison (`SEAT_COUNTERS`) | 120.3b |
| planeswalker | always | `RemoveCounters` loyalty | 120.3c |
| creature | wither or infect | `AddCounters` -1/-1 | 120.3d |
| creature | otherwise | `MarkDamage` | 120.3e |
| battle | always | `RemoveCounters` defense | 120.3h |
| source | lifelink | `GainLife` for its controller | 120.3f |
| source | toxic, combat damage to a player | `AddCounters` poison, total toxic | 120.3g |

</details>

A planeswalker that is also a creature takes both the loyalty and the creature
result (120.3c and 120.3e both apply). The source's abilities are read from
`chars` when the damage is dealt, or from its LKI if it has left its zone
(CR 608.2h).

![Sequence of calls for CR 120 between CombatDamage frame, act, repl_index, store, trig_index.](img/120-damage-2.svg)

Combat damage, and any effect that deals damage to several recipients at once,
is one event batch run in D4's four phases: replacements over the whole event batch,
look-back triggers against the pre-batch `trig_index` and `chars`, `emit`, then
after-write triggers. CR 120.9 ("the damage dealt" by the named sources) and
CR 120.10 (excess damage) read the event batch, never a running total.

<details>
<summary>Full numbers: mechanism, 6 rows</summary>

| Facet | Read | Written |
|---|---|---|
| `CHARS_ABILITIES` keyword bits (infect, wither, lifelink, deathtouch, toxic) of the source | yes, through the source's signature | no |
| `CHARS_TYPES` of the recipient | yes | no |
| `DAMAGE`, `DEATHTOUCHED` | no | `MarkDamage` |
| `COUNTERS` | no | poison, -1/-1, loyalty, defense |
| `LIFE` | no | `LoseLife`, `GainLife` |
| `PENDING` trigger records | no | observe, after `DamageDealt` |

</details>

Cost per transition: one `repl_index` probe per source and recipient pair, then
one per result. Empty indexes cost one mask test. No allocation: the event batch
is staged in `Scratch`, or held inline in the `Replace` frame when a replacement
choice suspends it ([D2](../hld/00-decisions.md), [D7](../hld/00-decisions.md)).

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 120 | Group title | none | `definition` | none |
| 120.1 | What can be dealt damage; the source is the object dealing it | `gx-core::exec` `DEAL_DAMAGE` | `op` | follows; gx follows (1 scn): `scenarios/120/damage-reaches-only-battle-creature-planeswalker-player.scn` |
| 120.1a | Only battles, creatures and planeswalkers take damage | `gx-core::target` recipient check, re-run at 120.4b | `check` | partial: marks damage on other objects |
| 120.2 | Any object can deal damage | `gx-core::exec` `DEAL_DAMAGE`; a target object as the source is `gx_ir::effect::Effect::DamageFrom`, lowered by `gx-front::lower::ability` and compiled by `gx-compile::routine` into that object's target register | `op` | follows; gx follows (2 scn): `scenarios/120/a-noncreature-source-deals-damage.scn` |
| 120.2a | Combat damage equals power, in the combat damage step | `gx-core::control::combat::damage` (one `exec::damage` row per assignment) | `frame` | follows; gx follows |
| 120.2b | A spell or ability names the source of its damage | `gx-compile::routine` source operand: `ctx.self` for the ability itself, the target's register for `gx_ir::effect::Effect::DamageFrom` (one per arm of a recipients union, in one batch: `gx-front::lower::ability::unions`), or for `source: EventSubject` in a trigger body the member of the event group, a loop `gx-compile::routine::damage::by_event_subject` (`gx-front::lower::evsubj`) | `compile` | follows; gx follows (2 scn): `scenarios/120/a-noncreature-source-deals-damage.scn` |
| 120.3 | Results depend on recipient and on source and recipient characteristics | `gx-core::exec` `DEAL_DAMAGE` results stage; `gx_ir::effect::Effect::DamageFrom` names the object whose characteristics apply; a damage trigger tests the source and the recipient, and reads the amount it was dealt as `ctx.event_n` (`trigger::dmgtrig`); damage to "the player or planeswalker it's attacking" is `Recipient::AttackedBy` (`gx-front::lower::lanes::m1_z10`, `gx-compile::routine::m1z_10`: a `GET` of `prop::ATTACKED`, `gx-core::exec::attacked_by`, the attacker's attack target when the ability resolves, then `DEAL_DAMAGE` with the attacker as the source), reading nothing for an attacker removed from combat, a battle or a departed planeswalker, and for an attacker that has left what it was attacking as it left (CR 608.2h, 506.4; scenario `an-attacker-that-left-damages-the-player-it-was-attacking`); per-turn (source, recipient) damage pairs are recorded under `gx-core::marks::link::DAMAGE_PAIR` behind `Program::has_damage_pairs` and read by `Filter::WasDealtDamageBy(Source)` (`atom::WAS_DEALT_DAMAGE_BY_SOURCE`; scenarios `creature-dealt-damage-by-source-this-turn-dies-triggers`, `creature-returned-after-damage-by-source-does-not-trigger`; mutants `DamagePairNeverWritten`, `DamagePairIgnoresSource`, `PairSurvivesTurn`, `PairIgnoresIncarnation`); the points a permanent was dealt this turn are kept on it, apart for each player who controlled a source (`gx-core::act::tally::sums`, `Expr::DealtTo`), and the points a source dealt on the source (`Expr::DealtBy`; wrong engines `eng_damage_sums`) | `op` | follows; gx follows (13 scn): `scenarios/120/a-dying-creature-resets-only-the-creatures-that-damaged-it-this-turn.scn` |
| 120.3a | Player, no infect: loses life | results stage, `LoseLife`; the per-seat `DAMAGE_TAKEN` tally adds each amount dealt to a player and `Cond::OpponentHistory` (lowered by `gx-front::lower::history` from an `ExistsPlayer` over opponents of a this-turn total-amount damage history, compiled by `gx-compile::routine::m1p_history` to a `FOR_EACH_SEAT` of `GET_TALLY`) reads it (`scenarios/120/an-opponent-dealt-seven-damage-in-two-events-enables-the-play.scn`, `the-damage-tally-starts-over-with-the-next-turn.scn`; mutants `OpponentHistoryStrict`, `OpponentHistoryEvery`); a permanent that dealt damage to "you", an opponent or a player this turn is `Filter::DealtDamageToPlayer { players, combat }` (`atom::DEALT_DAMAGE_TO_PLAYER`), read per candidate from its per-turn seat rows: `marks::link::DAMAGE_SEAT` for combat damage and `marks::link::DAMAGE_SEAT_ANY` for any damage, written with its damage row by `act::toxic::seat_records` (the any row only behind `Program::has_damage_pairs`), filled by `facts::fill_damage_pair` (scenarios `a-real-instant-exiles-only-a-creature-that-dealt-damage-to-you-this-turn`, `a-real-end-step-trigger-grows-only-a-creature-that-dealt-damage-to-an-opponent`; mutants `SeatAnyNeverWritten`, `PlayerDamageOpponentAsYou`) | `event` | follows; gx follows |
| 120.3b | Player, infect: poison counters | results stage, `AddCounters` poison | `event` | follows; gx follows |
| 120.3c | Planeswalker: loyalty counters removed | results stage, `RemoveCounters` loyalty | `event` | follows; gx follows |
| 120.3d | Creature, wither or infect: -1/-1 counters, put by the source's controller | results stage, `AddCounters` -1/-1, the row's seat the source's (last) controller (`counters-from-a-real-infect-source-are-put-by-its-controller`, wrong engine `DamageCountersNameNoPutter`) | `event` | follows; gx follows |
| 120.3e | Creature otherwise: damage marked | results stage, `MarkDamage` | `event` | follows; gx follows (1 scn): `scenarios/120/damage-results-by-recipient.scn` |
| 120.3f | Lifelink: controller gains that much life | results stage, `GainLife` | `event` | follows; gx follows |
| 120.3g | Toxic on combat damage to a player: poison equal to total toxic | results stage, `AddCounters` poison | `event` | follows; gx follows (9 scn): `scenarios/702/a-granted-toxic-gives-poison-with-combat-damage.scn` |
| 120.3h | Battle: defense counters removed | results stage, `RemoveCounters` defense | `event` | follows; gx follows (1 scn): `scenarios/310/a-battle-is-attacked-and-loses-defense.scn` |
| 120.4 | The four-part sequence | `gx-core::exec` `DEAL_DAMAGE` part order | `op` | follows; gx follows (damage-to-a-creature-does-not-destroy-it-until-the-check) |
| 120.4a | Excess-damage redirection modifies the event first | `DEAL_DAMAGE_EXCESS` redirect part | `op` | follows; gx follows |
| 120.4b | Replacement and prevention apply; damage triggers see the result | `gx-core::replace` with `gx-view::repl_index` | `index` | follows; gx follows (damage-to-a-creature-does-not-destroy-it-until-the-check) |
| 120.4c | Results are processed, with their own replacements | `gx-core::replace` per result event | `index` | follows; gx follows |
| 120.4d | The damage event occurs | `gx-state::event` `DamageDealt` | `event` | follows; gx follows (damage-to-a-creature-does-not-destroy-it-until-the-check) |
| 120.5 | Damage destroys nothing by itself | `gx-core::control::sba` (704.5g, 704.5h) | `check` | follows; gx follows |
| 120.6 | Marked damage lasts until cleanup; lethal damage defined | `gx-state::store` `DAMAGE` facet; cleared by `control::step` cleanup | `event` | follows; gx follows |
| 120.7 | What counts as a source when a player chooses one | `gx-core::control::choose` source choice filter | `decision` | unknown: not traced; gx partial: `CHOOSE_OBJS` with the source count word poses one pick among permanents, spells on the stack and command-zone objects (`gx-core::control::choose::mixed::begin_source`; scenarios `a-source-of-damage-may-be-a-spell-on-the-stack`, `a-source-of-damage-may-be-an-object-of-the-command-zone`, `a-permanent-chosen-as-a-source-of-damage-is-the-only-one-prevented`); open: no gx-front lowering emits it (queued: r1207-c2), objects referred to by stack objects, waiting effects and delayed triggers are not offered (r1207-c3) |
| 120.8 | Zero damage is not dealt | `DEAL_DAMAGE` after 120.4b: amount 0 emits nothing | `op` | follows; gx follows |
| 120.9 | "The damage dealt" by named sources counts only those sources | `gx-core::trigger` event batch read (`dmgtrig::amount`); lowered by `gx-front::lower::dmgtrig` into `gx-compile::dmgtrig` rows | `index` | unknown: not traced; gx follows: one `DamageDealt` per source (`gx-state::event::emit::objects`), and a damage trigger sums only the matching sources of a recipient's batch (`gx-core::trigger::dmgtrig`); gx follows: `gx-front::lower::dmgtrig` to `gx-compile::dmgtrig`; scenarios a-damage-trigger-reads-only-its-own-sources-damage |
| 120.10 | Excess damage checked after all sources of an event batch | `gx-core::replace::excess` is the one place: on each final `DamageDealt` row it sums the batch's damage to the permanent and takes away what is lethal before the batch (toughness less marked damage, or 1 with a deathtouch source; loyalty; defense; the greatest of its types), and records it in the link row `EXCESS_DAMAGE`, only in a program that reads excess damage (`rare::EXCESS`). A trigger (`this::EXCESS`) hears the batch's own; "is dealt excess damage", by a kind of source or not, noncombat only where the card says so, is the same flag on a damage event of any object (`DamageKind::Excess`, `ExcessNoncombat`; scenarios `a-real-spell-with-more-than-lethal-damage-makes-a-treasure`, `a-real-excess-of-combat-damage-makes-no-treasure`, mutants `AnyDamageIsExcess`, `ExcessOfCombatToo` (`event_facts`)); `Expr::Excess` reads the row before and after its instruction (`gx-compile::routine::excess`), so two resolutions of a turn never add up; engine points `eng_excess`, wrong compiles `excess_compile` | `index` | follows; gx follows: scenarios `excess-damage-is-read-over-the-whole-batch`, `a-real-second-hit-of-the-turn-counts-its-own-excess-damage`, `a-real-hit-with-deathtouch-is-all-excess-but-one`; open: a reflexive trigger on excess damage being dealt has no lowering |

## How the reference engines do it

![CR 120: rule ids (of 25) each engine's source names: gorge rows 25, phase.rs cites 23, Forge cites 6, XMage cites 0.](img/120-damage-3.svg)

Naming a rule is not following it. The chart shows where to look, the verdicts
below say what was found.

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`foldDamage`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/events/apply_combat.go), [`Engine.emit`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/emit.go) | follows 22 of 25, partial 1, unknown 2 | Coverage rows: 120.1a marks damage on objects that are not battles, creatures or planeswalkers; 120.7 and 120.9 never traced. |
| Forge | [`Card` damage results](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/card/Card.java#L6196), [`GameAction.dealDamage`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameAction.java#L2695) | 120.3c, d, e and h correct; others not established | Loyalty and defense removal and the creature branch are separate `if`s, so a planeswalker creature takes both results, as 120.3 requires. Damage is marked only inside the creature branch, so 120.1a holds. The `DamageDone` trigger runs before the results are applied, which matches 120.4b. |
| XMage | [`PermanentImpl.doDamage`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/permanent/PermanentImpl.java#L1157), [`PlayerImpl.doDamage`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/players/PlayerImpl.java#L2399) | 120.3 results correct; simultaneity partial; others not established | Combat damage is marked first and applied later in [`applyDamage`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/permanent/PermanentImpl.java#L1298), so a batch is seen together. Infect and lifelink are checked by ability id on the source ([1241](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/permanent/PermanentImpl.java#L1241), [2443](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/players/PlayerImpl.java#L2443)). The batch exists only for combat. |
| phase.rs | [`effects/deal_damage.rs`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/effects/deal_damage.rs#L28), [`combat_damage.rs`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/combat_damage.rs#L1708) | not established | Cites 23 of the 25 ids, the densest citation of any engine here; no behaviour read for this doc. |

What gaussian takes from them: XMage's mark-then-apply split for an event batch,
extended to every multi-recipient damage effect, not only combat; and
Forge's independent result branches, which make the planeswalker-creature
case fall out of the structure without a special case.

## Scenarios

<details>
<summary>Scenarios that prove these rules</summary>

| Scenario | Proves |
|---|---|
| Lifelink and infect source hits a player: poison, no life loss, controller gains life | 120.3b, 120.3f |
| Animated planeswalker takes 3: three loyalty counters removed and 3 damage marked | 120.3c, 120.3e |
| Prevent all damage from a source with lifelink: no life gained, no damage trigger | 120.4b, 120.8 |
| Two attackers deal combat damage to one creature; "excess damage" trigger counts the event batch total | 120.9, 120.10 |
| Damage to a noncreature artifact from an effect that names it: nothing marked | 120.1a |
| An attacker deals damage to what it attacks when its ability resolves: a player loses life, a planeswalker loses loyalty, an attacker removed from combat first and an attacker of a battle deal none (CR 608.2b: the recipient the words describe does not exist) (`scenarios/506/an-attacker-deals-damage-to-what-it-is-attacking.scn`) | 120.3, 506.3, 508.1b |

</details>
