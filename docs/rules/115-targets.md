# CR 115 Targets

A target is a slot in an ability record's target table: a filter, a count
range and a uniqueness group, compiled from the IR's "target" phrases. The
`Cast` and `Activate` frames fill the slots (CR 601.2c), `gx-core::target`
tests legality with the slot's filter, and `Resolve` re-tests at CR 608.2b
through the stored ObjRefs, so a target that changed zones fails because its
incarnation moved. Mechanisms:
[IR, program and filters](../hld/02-ir-program-filters.md),
[casting and resolving](../hld/05-cast-resolve.md). Terms: [glossary](../glossary.md).

## Mechanism

![Flow for CR 115 from IR target phrase to new targets chosen: 7 boxes, coloured steps, decisions and stores.](img/115-targets-1.svg)

A target slot holds a filter id, min, max, group and flags, and the `Cast` or
`Activate` frame asks one `Choose` per slot. `gx-core::target` tests the filter plus
hexproof, shroud and protection, not itself (115.5) and unique within its word
(115.3); targets are stored as ObjRef or seat. On resolution `TARGET` i re-tests and
a stale ObjRef is illegal (608.2b); changing or choosing new targets (115.7) is a
`Choose` over the final sets.

| Facet | Read | Written |
|---|---|---|
| the slot filter's `self_reads` (types, zone, controller, abilities) | at choice and at resolution | no |
| `STACK` targets of the stack object | by "spell that targets" filters (115.9) | at choice, at 115.7 changes |

Cost per transition: one filter test per candidate at choice time, one per
chosen target at resolution. The target list is a fixed array in the stack
object's record (up to 16 ObjRefs; more is a counted capacity limit).

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 115 | Group title | none | `definition` | none |
| 115.1 | Some spells and abilities need targets, chosen as they are put on the stack | `gx-compile::routine` target slots (a spell target: status bit 11); `gx-core::control::cast`; a target filter comparing with a computed value is an operand read when the candidates are listed, at castability and at the recheck (`gx_compile::filter::operand_read`, `gx-core::filter_cx::read`); "can't be the target of" some spells and abilities is a rule of a permanent about others, a graveyard's cards included (`player_rule::kind::TARGET_BAN`, asked at the one place that says what is legal, `gx-core::target`, `rare::TARGET_BAN` gates it; scenarios `a-real-creature-that-red-sources-cant-target-is-open-to-other-ones`, `a-real-card-in-any-graveyard-cant-be-a-target-while-the-rule-lasts`, `real-new-targets-of-a-spell-and-of-its-copy-obey-a-target-ban`) | `frame` | partial: depth-2 and deeper chain targets are asked at resolution; a trigger target filter reading its event group's total is refused |
| 115.1a | Targeted instants and sorceries | `gx-front::ogram` target phrase to `gx-ir::filter` target | `front` | follows; gx follows |
| 115.1b | Auras target through enchant | `gx-compile::keyword` enchant row: a target slot on the Aura spell | `compile` | follows; gx follows |
| 115.1c | Targeted activated abilities | `gx-compile::routine` target slots on the ability | `compile` | follows; gx follows |
| 115.1d | Targeted triggered abilities | `gx-core::control::trigger` chooses targets as it puts the trigger on the stack | `frame` | follows; gx follows |
| 115.1e | Keywords that are targeted abilities or targeted casts | `gx-compile::keyword` contract rows (equip, modular, mutate) | `compile` | follows; gx follows |
| 115.2 | Only permanents are legal targets unless stated | `gx-compile::filter` default zone atom = battlefield | `filter` | follows; gx follows |
| 115.3 | No repeated target for one instance of the word; several words may share. "Another target" excludes an earlier one | `gx-core::target` uniqueness group per slot; a divided spell's targets are one instance, so `control::cast::candidates::feasible::joint::listed` leaves an earlier target out of a later list, `answer_repeats` makes `cast::resume` refuse a repeat the list never offered, and `joint::distinct` (through `modes::feasible`) makes a divided spell with fewer distinct legal targets than targets not castable; `gx-compile::filter::relation` emits `TARGET_REF` for `Not(SameObject(Target(i)))` in a later target's filter (an earlier target of the first four only), read from the stack object by `gx-core::filter_cx::targets`, judged in castability by `control::cast::candidates::feasible::joint`; a copy's new targets keep it for one word of several places (a later place may not keep the object an earlier place of the word took: `joint::word_repeats`, the `WordPlace` mark, #6534; `scenarios/707/a-real-copys-second-place-may-not-keep-the-creature-its-first-place-took.scn`), while a second word "another target" keeps its own reading (`scenarios/707/a-real-copys-another-target-may-keep-the-creature-the-first-target-took.scn`) | `check` | partial: spell, ability and trigger targets follow (a real producer: the lowering of "another target" in a later target's filter compiles for those cards); a routine's filter that names a target still refuses `engine:filter same object site` (one card; no registers are read back into the filter yet), and a modal spell's castability is the plain scan (follow-up FILT-8b) |
| 115.4 | "Any target" and similar | `gx-ir::filter` any-target union (creature, player, planeswalker, battle) | `front` | follows; gx follows |
| 115.5 | A spell or ability is not its own target | `gx-core::target` self check | `check` | follows; gx follows: `scenarios/115/a-spell-is-not-its-own-target.scn` (a spell is never offered as its own target; an ability may target its own source) |
| 115.6 | Zero targets allowed still means the spell targets | `gx-compile::routine` slot min 0; the targets-required flag stays; `gx-core::control::cast::candidates` allows an optional target with no candidate (scenario `a-spell-allowing-zero-targets-is-targeted-only-when-one-is-chosen`, engine point `ZeroTargetsNotAllowed`, `rules_scn_107_115b`) | `compile` | follows; gx follows |
| 115.7 | Changing targets or choosing new targets | `gx-core::control::choose` retarget decision | `decision` | partial: "a single target" counts the whole chain; a redirect changes the root |
| 115.7a | "Change the targets": each only to another legal target | `CHANGE_TARGETS` (`gx-core::exec::faces`) asks the `Cast` frame for the 601.2c target decisions over the spell's own run (`gx-core::control::cast::resolving`), so `gx-core::target` offers only objects the spell may target; scenario `a-changed-target-is-chosen-only-among-legal-targets`, engine points `ChangeTargetsIgnored` and `RetargetOffersShroud` (`eng_retarget`) | `decision` | partial: as 115.7; gx partial: the current target stays among the candidates (1 scn); `Operation::Retarget` lowers to it (`Effect::ChangeTargets`; scenario `a-real-effect-changes-the-target-of-a-spell`); "change the target of a spell with a single target" waits on the `OnStack` single-target filter |
| 115.7b | "Change a target": one of them | `gx-core::control::choose` | `decision` | partial: as 115.7; gx not-impl: no scenario cites it |
| 115.7c | "Change any targets": any number of them | `gx-core::control::choose` | `decision` | partial: as 115.7; gx partial (scenario `changing-targets-of-a-spliced-spell-may-change-one-and-leave-another`: one target of two is changed); still lacks a proof that no target, or every one, is changed |
| 115.7d | "Choose new targets": may keep any, then legality as a whole | `gx-core::control::choose` over the copy's run (`gx-core::control::cast::resolving`; scenario `choosing-new-targets-for-a-copy-may-keep-the-original-target`, engine points `NewTargetsSkipped` and `NewTargetsRejectStale`, `rules_scn_107_115b`) | `decision` | partial: as 115.7; gx partial: a copy's controller may keep the copied target when choosing new targets (1 scn); new targets for a spell on the stack may leave a target that is illegal as they are chosen (`new-targets-may-leave-a-target-that-became-illegal`, `new-targets-change-one-and-leave-an-illegal-other`); a copy's place whose target is gone may take a spare legal target even when the word has fewer legal targets than places (#6521, #6534: see 707.10c); new targets "from a single graveyard" are offered only from one that also has a card for every later place whose card still stands, and a place whose card is of another graveyard than the new first one has to change (`cast::shared`, `a-real-copys-new-first-graveyard-card-needs-one-for-every-later-place`); no change-the-target effect is lowered |
| 115.7e | Only the final set of targets is checked | `gx-core::target` legality over the final set | `check` | partial: as 115.7; gx follows: scenario only-the-final-set-of-changed-targets-is-checked (a swap of two targets that is legal only as a pair); the rest of 115.7 is not proved |
| 115.7f | Divided or distributed effects keep their division when retargeted | a new-targets frame skips the divide stage (`gx-core::control::cast::modes`); scenario `new-targets-for-a-divided-spell-keep-its-division`, engine point `NewTargetsDivideAgain` | `decision` | partial: as 115.7; gx follows: new targets keep the division, of a spell and of its copy; a divided ability is not proved |
| 115.8 | Modal spells: each mode's targets; retargeting keeps the mode | `gx-core::control::choose` over the chosen modes' slots; `gx-core::control::cast::resolving` keeps a modal copy's mode when choosing new targets (scenario `a-modal-spell-targets-only-its-chosen-mode-and-retargeting-keeps-it`, engine point `NewTargetsAsksMode`, `rules_scn_107_115b`) | `decision` | unknown: not reached; gx partial: a copy's new targets keep its copied modes (`gx-core::control::cast::resolving`, 707.10c); no change-the-target effect is lowered |
| 115.9 | Objects that check what another spell targets | `gx-compile::filter` residual atoms over `STACK` targets | `filter` | follows: the query op runs (`exec/query.rs`); gx partial (115.9 partial) |
| 115.9a | "With N targets" counts every choice | residual atom `TARGET_COUNT` | `filter` | follows: the query op runs (`exec/query.rs`); gx follows |
| 115.9b | "That targets X" checks the targets' current state | residual atom `TARGETS_ANY` with a filter on resolved ObjRefs; a cast trigger's "a spell that targets an opponent or a creature an opponent controls" fills it as the spell becomes cast (`gx-core::trigger::program`; mutant `CastTargetsUnread`); a cast trigger's "a spell that targets this creature" (heroic) is the cast row's trigger-time `cond::SPELL_TARGETS` over the spell's chosen targets (`gx-core::trigger::cond::targets`), producer `gx-front::lower::lanes::sb_trig` and `gx-compile::layout::targeting` (`scenarios/601/a-real-heroic-creature-hears-only-spells-that-target-it.scn`); "targets only a single" is `TriggerEvent::CastTargetingOnly`, the same row with `value` `cond::ONLY_TARGET` (every target is one object, and it passes; `scenarios/707/a-real-cast-trigger-hears-only-a-spell-with-one-target.scn`) | `filter` | follows: the query op runs (`exec/query.rs`); gx partial (115.9b partial) |
| 115.9c | "That targets only X" checks distinct targets | residual atom `TARGETS_ONLY` | `filter` | follows: the query op runs (`exec/query.rs`); gx partial (115.9c partial) |
| 115.10 | Affecting without targeting; untargeted choices happen at resolution | `gx-core::control::resolve` choices inside the routine | `frame` | follows: affect without targeting; gx partial (115.10 partial) |
| 115.10a | Being affected is not being targeted | `gx-ir::effect` keeps targeted and untargeted references as different nodes | `front` | follows; gx follows (1 scn): `scenarios/115/an-untargeted-spell-affects-a-shroud-creature.scn` |
| 115.10b | "You" is not a target | `gx-ir::value` controller reference | `front` | follows; gx partial (115.10b partial) |

## How the reference engines do it

![CR 115: gorge coverage statuses (27 ids): follows 16, partial 9, unknown 1, no row 1.](img/115-targets-2.svg)

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`target_legal.go#Engine.stackKindAdmits`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/target_legal.go), [`choose_control.go#effChangeTargets`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/effects/choose_control.go) | follows 16 of 26, partial 9, unknown 1 | 115.1 partial: targets of sub-abilities two or more deep are asked at resolution, not at casting. 115.7 to 115.7f partial: "a single target" counts the whole chain. 115.8 and 115.9 not reached. |
| Forge | [`SpellAbility.isTargeting`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/spellability/SpellAbility.java#L2125), [`SpellAbility` unique targets](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/spellability/SpellAbility.java#L1413) | 115.9b partial; 115.3 partial; others not established | "Targets X" walks the whole sub-ability chain, so all targets of a spell count, as 115.9b needs. Uniqueness across words is a script flag (`TargetUnique`), so 115.3 holds only where a script sets it. |
| XMage | [`TargetImpl.addTarget`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/target/TargetImpl.java#L353), [`TargetImpl.isLegal`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/target/TargetImpl.java#L541) | 115.3 correct; resolution recheck correct | Each `Target` keeps a map keyed by id, so one word cannot pick the same object twice; separate `Target` objects may. At resolution a target that phased out or whose zone-change counter moved is illegal, the same idea as our incarnation check. |
| phase.rs | [`retarget_completion.rs`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/retarget_completion.rs#L1), [`targeting.rs`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/targeting.rs#L21) | 115.7d and 115.7e correct by design; others not established | "Choose new targets" searches for a legal final target vector and checks distinctness within a run, which is 115.7e's "only the final set". The search itself was not stress-read. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 13 rows</summary>

| Scenario | Proves |
|---|---|
| "Two target creatures" with one creature: cannot choose it twice | 115.3 |
| "Target creature, then target creature" may pick the same creature for both | 115.3 |
| "Another target creature": the second choice never lists the creature chosen first, and both resolve | 115.3, 601.2c |
| "Another target creature" with one creature on the battlefield: the spell is not offered | 115.3, 601.2c |
| A first target that would leave the second with no candidate is not offered | 115.3, 601.2c |
| A divided spell with two targets and one legal creature is not castable (`a-divided-spell-needs-as-many-distinct-targets-as-it-has`; with two, `a-divided-spells-targets-are-distinct`) | 115.3, 601.2c |
| An activated ability's "another target": the second list omits the first choice; with one creature it is not offered | 115.3, 602.2b |
| A trigger whose second target has no candidate but the first is removed, nothing asked | 115.3, 603.3d |
| A spell that copies itself cannot target itself; its copy can target the original | 115.5 |
| Choose new targets for a spell with two targets; swap them where only the final pair is legal | 115.7d, 115.7e |
| Divided damage keeps its division after "change the target" | 115.7f |
| "Whenever a spell targets only one creature": a spell targeting one creature twice through two words triggers | 115.9c |
| A target that left and returned is illegal at resolution | 115.1, 608.2b |

</details>
