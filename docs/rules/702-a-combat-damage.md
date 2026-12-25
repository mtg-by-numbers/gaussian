# CR 702 (combat damage group) Keyword Abilities That Change Damage

Eight keywords change how damage is assigned or what it does. Each compiles
to one sig bit (two for trample) and nothing else: the
`CombatDamage` frame and `DEAL_DAMAGE` read the bits, so no keyword in this
group adds a routine, a trigger or a replacement. Banding adds the only
state, a band id per combatant. Design: [combat](../hld/10-combat.md),
[CR 120](120-damage.md), [IR, program and filters](../hld/02-ir-program-filters.md).
Terms: [glossary](../glossary.md).

## Mechanism

![Flow for CR 702 from keyword bits in chars signature: deathtouch, double strike, first strike, lifelink, trample, trample over PW, banding, wither, infect to DEATHTOUCHED flag, then 704.5h: 9 boxes, coloured steps, decisions and stores.](img/702-a-combat-damage-1.svg)

| Facet | Read | Written |
|---|---|---|
| `CHARS_ABILITIES` keyword bits | yes, one mask test each | no |
| `COMBAT` band ids | yes | `DeclareAttacker` |
| `DAMAGE`, `DEATHTOUCHED`, `COUNTERS`, `LIFE` | `DAMAGE` for lethal | by `DEAL_DAMAGE` |

Cost per transition: one mask test per keyword per source; no allocation.

## Keywords

Each *Expands to* entry is written in the columns of the keyword expansion contract in [IR, program and filters](../hld/02-ir-program-filters.md): sig bit, abilities, statics, replacements, checks, cast options, instances (`independent` or `redundant`, CR 113.2c) and events. A check named here as `AttackForbid`, `BlockForbid` or `TargetForbid` is the kind of the contract's named check (for flying, `BLOCK_EVASION_FLYING` is a `BlockForbid`).

<details>
<summary>Full numbers: keywords, 8 rows</summary>

| Keyword | Expands to (`gx-compile::keyword`) | Forge `Keyword` | XMage class |
|---|---|---|---|
| Deathtouch (702.2) | sig bit; read by `DEAL_DAMAGE` (sets `DEATHTOUCHED`), by lethal in `CombatDamage`, and by the 704.5h check | [`DEATHTOUCH`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L49) | [`DeathtouchAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/DeathtouchAbility.java) |
| Double Strike (702.4) | sig bit, instances `redundant`; read by the first-strike snapshot and the regular-step participant test | [`DOUBLE_STRIKE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L61) | [`DoubleStrikeAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/DoubleStrikeAbility.java) |
| First Strike (702.7) | sig bit, instances `redundant`; read by the first-strike snapshot | [`FIRST_STRIKE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L85) | [`FirstStrikeAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/FirstStrikeAbility.java) |
| Lifelink (702.15) | sig bit, instances `redundant`; read by `DEAL_DAMAGE` (emits `GainLife`) | [`LIFELINK`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L118) | [`LifelinkAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/LifelinkAbility.java) |
| Trample (702.19) | sig bits, instances `redundant` (two: trample, trample over planeswalkers); read by the amount bounds of `CombatDamage` | [`TRAMPLE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L195) | [`TrampleAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/TrampleAbility.java) |
| Banding (702.22) | sig bit and `bands with` quality filter; a band `Choose` at declaration, band ids in the combatant table, a block-propagation op, and an assigner override in `CombatDamage` | [`BANDING`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L23) | [`BandingAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/BandingAbility.java) |
| Wither (702.80) | sig bit, instances `redundant`; read by `DEAL_DAMAGE` (creature result becomes -1/-1 counters) | [`WITHER`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L210) | [`WitherAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/WitherAbility.java) |
| Infect (702.90) | sig bit, instances `redundant`; read by `DEAL_DAMAGE` (player result becomes poison, creature result -1/-1 counters) | [`INFECT`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L110) | [`InfectAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/InfectAbility.java) |

</details>

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 702.2-702.2a | Deathtouch: a static ability | `gx-compile::keyword` sig bit | `compile` | follows; gx follows (1 scn) |
| 702.2b | Deathtouch: creature dealt damage by it is destroyed as a state-based action | `gx-core::control::sba` 704.5h over `DEATHTOUCHED` | `check` | deviates: flag outlives the SBA check (other engines same); gx follows (3 scn) |
| 702.2c | Deathtouch: any nonzero combat assignment is lethal for excess | `CombatDamage` lethal bound | `frame` | follows; gx follows (2 scn) |
| 702.2d-702.2e | Deathtouch: works from any zone; LKI when the source left | `DEAL_DAMAGE` reads the source's `chars` or LKI | `op` | deviates: 702.2d follows; LKI (702.2e) for the resolving object's source and its event-group members; an ability whose choices run holds modes or divided shares keeps no source snapshot (design-839 P1d); gx follows (3 scn) |
| 702.2f | Deathtouch: redundant instances | sig bit, instances `redundant` | `compile` | follows; gx follows (1 scn) |
| 702.4-702.4a | Double strike: a static ability modifying the damage step | `gx-compile::keyword` sig bit | `compile` | follows; gx follows (1 scn) |
| 702.4b | Double strike: two damage steps | `CombatHeader.first_strike_snap`, two `CombatDamage` frames (510.4) | `frame` | follows; gx follows (1 scn) |
| 702.4c-702.4d | Double strike: removed during the first step stops the second; gained after it allows the second | regular-step test reads current double strike | `frame` | follows; gx follows (2 scn) |
| 702.4e | Double strike: redundant instances | sig bit, instances `redundant` | `compile` | follows; gx follows (1 scn) |
| 702.7-702.7a | First strike: a static ability modifying the damage step | `gx-compile::keyword` sig bit | `compile` | follows; gx follows (1 scn) |
| 702.7b-702.7c | First strike: only first and double strikers in the first step; changes after it do not matter | first-strike snapshot (510.4) | `frame` | follows; gx follows (2 scn) |
| 702.7d | First strike: redundant instances | sig bit, instances `redundant` | `compile` | follows; gx follows (1 scn) |
| 702.15-702.15a | Lifelink: a static ability | `gx-compile::keyword` sig bit | `compile` | none; gx follows (1 scn) |
| 702.15b | Lifelink: controller (or owner) gains that much life | `DEAL_DAMAGE` results stage `GainLife` | `op` | none; gx follows (2 scn); gx follows: scenarios `lifelink-and-infect`, `lifelink-source-in-any-zone-gains` |
| 702.15c-702.15d | Lifelink: LKI when the source left; works from any zone | `DEAL_DAMAGE` reads `chars` or LKI | `op` | deviates: 702.15d follows; LKI (702.15c) for the resolving object's source and its event-group members; an ability whose choices run holds modes or divided shares keeps no source snapshot (design-839 P1d); gx follows (3 scn) |
| 702.15e | Lifelink: simultaneous sources give separate life gain events; one source dealing damage to several recipients at once gains once, the total | one `GainLife` per source in the event batch: a later row's gain of the same source is added to the earlier one (`gx-core::replace::lifelink`; `scenarios/702/a-lifelink-source-dealing-damage-to-two-creatures-gains-once.scn`, `LifelinkPerRecipient`) | `event` | follows; gx follows (2 scn) |
| 702.15f | Lifelink: redundant instances | sig bit, instances `redundant` | `compile` | none; gx follows (1 scn); gx follows: scenario `lifelink-twice-gains-once` |
| 702.19-702.19a | Trample: a static ability for attacking creatures' combat damage only | `gx-compile::keyword` sig bit | `compile` | follows; gx follows (3 scn) |
| 702.19b | Trample: lethal to every blocker first, then excess as chosen; lethal counts marked and same-step damage | `gx-core::control::combat` (its `assign`): amount `Choose` bounds (lethal before any damage passes the blockers; none past them once one is short; gaussian has the attacking player choose the excess split, `trample-puts-more-than-lethal-on-its-blocker.scn`, `trample-excess-goes-to-the-attacked-planeswalker.scn`; same-step damage from other attackers to a shared blocker, `assign::same_step`, `a-trampler-counts-an-earlier-attackers-damage-to-their-shared-blocker.scn`, `a-trampler-counts-a-later-attackers-damage-to-their-shared-blocker.scn`; damage already marked on the blocker, `a-trampler-counts-damage-already-marked-on-its-blocker.scn`) | `decision` | partial: excess split is never a choice: all to player; gx follows (4 scn) |
| 702.19c | Trample over planeswalkers: once the planeswalker has lethal, the rest is divided between it, the blockers and its controller as the attacker's controller chooses | `gx-core::control::combat` `assign` (`trample_over_pw`, `walker_share`, `stage_over_pw`): after the blockers' amounts, the planeswalker's amount is one more `Choose` (lethal = loyalty first, default loyalty), the rest to its live controller (`trample-over-planeswalkers-seat-divides-the-excess-with-the-controller.scn`, `trample-over-planeswalkers-seat-divides-what-the-blocker-leaves.scn`) | `decision` | follows; deviates: a reference engine treats it as plain trample; silent; gx follows (3 scn) |
| 702.19d | Trample: blocked with no blockers left assigns as though all were dealt lethal | `CombatDamage` recipient list | `frame` | follows; gx follows (1 scn) |
| 702.19e-702.19f | Trample over planeswalkers: removed planeswalker; without the ability none goes to the player | `gx-core::control::combat` `assign` (`trample_over_pw`, `removed_pw_controller`) | `frame` | follows 1 of 2; deviates 702.19e: a reference engine treats it as plain trample; silent; gx follows (3 scn) |
| 702.19g | Trample: redundant instances | sig bit, instances `redundant` | `compile` | follows; gx follows (1 scn) |
| 702.22-702.22b | Banding and "bands with other": static; losing banding loses both | `gx-compile::keyword` sig bit plus a quality filter | `compile` | none; gx not-impl: no scenario cites them |
| 702.22c-702.22d | Banding: forming attacking bands; all attack the same target | `DeclareAttackers` `BAND` stage (`combat::band`, 508.1e): `Choose` with a same-target check, at most one member without banding | `decision` | none; gx follows: `a-band-takes-creatures-with-banding-and-one-without` (702.22c) and `a-band-attacks-one-target` (702.22d) |
| 702.22e-702.22f | Banding: a band lasts all combat; a removed creature leaves its band | `Combatant.band`; `RemoveFromCombat` clears it | `event` | none; gx not-impl: no scenario cites them |
| 702.22g | Banding: members stay separate permanents | no shared state beyond `Combatant.band` | `table` | none; gx not-impl: no scenario cites it |
| 702.22h-702.22i | Banding: blocking one member blocks the band | `DeclareBlockers` and `DeclareBlocker` add pairs for every member | `event` | none; gx follows: `a-block-on-one-band-member-blocks-the-whole-band` (702.22h) and `an-effect-that-blocks-one-band-member-blocks-the-whole-band` (702.22i) |
| 702.22j-702.22k | Banding: the other player assigns the banded creature's opponents' damage | `gx-core::control::combat` `assign::blocker` (`attacker_assigner`, `blocker_assigner`) | `frame` | none; gx follows: `a-real-banding-blocker-lets-the-defender-assign-attacker-damage` (702.22j) and `a-real-attacking-band-lets-the-attacker-assign-blocker-damage` (702.22k) |
| 702.22m | Banding: redundant instances | sig bit, instances `redundant` | `compile` | none; gx unobservable (`scenarios/unobservable.txt`) |
| 702.80-702.80a | Wither: static ability; damage dealt to a creature by a wither source is put as -1/-1 counters | `gx-compile::keyword` sig bit; `DEAL_DAMAGE` results stage `AddCounters` (120.3d) | `op` | follows (`wither-deals-minus-counters`); gx follows (2 scn) |
| 702.80b | Wither: last known information when the source left its expected zone | `DEAL_DAMAGE` reads source LKI | `op` | follows (`a-sacrificed-wither-source-deals-counters`); gx follows (1 scn) |
| 702.80c | Wither: functions from any zone | `DEAL_DAMAGE` reads `chars` in any zone | `op` | follows (`a-wither-source-in-a-graveyard-deals-counters`); gx follows (1 scn) |
| 702.80d | Wither: redundant instances | sig bit, instances `redundant` | `compile` | follows (`wither-twice-deals-minus-counters`); gx follows (1 scn) |
| 702.90-702.90a | Infect: a static ability | `gx-compile::keyword` sig bit | `compile` | follows; gx follows (1 scn) |
| 702.90b-702.90e | Infect: -1/-1 counters on creatures, poison on players, from any zone, LKI | `DEAL_DAMAGE` results stage (120.3b, 120.3d); the counters on a creature are put by the source's last controller (`counters-from-a-stolen-infect-source-are-put-by-its-last-controller`, wrong engine `DamageCountersNameNoPutter`) | `op` | follows; gx follows (4 scn) |
| 702.90f | Infect: redundant instances | sig bit, instances `redundant` | `compile` | follows; gx follows (1 scn) |

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`lethalDamageNeed`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/combat.go#L2508), [`actsThisDamageStep`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/combat.go#L2222) | mostly correct; trample partial; banding absent | Coverage: 702.19b partial (excess always goes to the player, never a choice), 702.19c and 702.19e deviate (trample over planeswalkers treated as plain trample), banding has no rows. 702.2b deviates: the deathtouch flag outlives the check. |
| Forge | [`Keyword.java`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L195), [`Combat.assignAttackersDamage`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/combat/Combat.java#L761) | first and double strike correct; trample, banding not established | Keywords are enum entries read by name in combat code; the trample-over-planeswalkers variant is a separate keyword string that moves the planeswalker into the blocker list. Banding lets the blockers' controller assign. |
| XMage | [`CombatGroup.dealsDamageThisStep`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/combat/CombatGroup.java#L234), [`CombatGroup.blockerDamage`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/combat/CombatGroup.java#L260) | first and double strike correct; trample partial | Each keyword is an ability class checked by id. The trample division prefills lethal per blocker from `getLethalDamage` and asks for amounts with individual limits. |
| phase.rs | [`deals_in_substep`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/combat_damage.rs#L479), [`assign_trample_over_pw_excess`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/combat_damage.rs#L1164) | first and double strike correct; others not established | Keywords are enum variants on the object; a dedicated function handles trample over planeswalkers. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 9 rows</summary>

| Scenario | Proves |
|---|---|
| Deathtouch trampler 4 power, two 3-toughness blockers: 1 and 2 on them, 1 to the player (`702/trample-deathtouch-assigns-one.scn`) | 702.2c, 702.19b |
| Trampler 6 power, one 2/2 blocker: all 6 on the blocker (`702/trample-puts-more-than-lethal-on-its-blocker.scn`) | 702.19b |
| Trampler 6 power attacking a planeswalker, one 2/2 blocker: 5 on the blocker, 1 on the planeswalker (`702/trample-excess-goes-to-the-attacked-planeswalker.scn`) | 702.19b |
| Double striker loses double strike after the first step: no second hit | 702.4c |
| First striker given double strike after the first step: hits again | 702.4d |
| Two lifelink sources in one event batch: two life gain events | 702.15e |
| One lifelink source damaging two creatures at once: one life gain, one trigger | 702.15e, 119.9 |
| Trample over planeswalkers into a 2-loyalty planeswalker, 5 power, unblocked: 2 to it, 3 to its controller | 702.19c |
| Band of three blocked by one creature: all three blocked; defending player assigns the blocker's damage | 702.22h, 702.22k |
| Infect damage to a player from a source in the graveyard (LKI): poison counters | 702.90e |

</details>
