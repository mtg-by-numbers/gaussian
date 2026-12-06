# CR 600 General and CR 601 Casting Spells

Casting is the `Cast` frame in `gx-core::control::cast`: ten resumable
stages for 601.2a to 601.2i (and the alternative cost's tap part), each
offering only options that keep a completion reachable (the no-dead-end rule),
tested against `mana_potential` and `cast_cand`. The frame opens the undo mark at 601.2a and closes it at
`CastCommitted`; an illegal proposal rolls back to that one mark
([D6](../hld/00-decisions.md)). The design, its data and its costs are in
[casting, activating and resolving](../hld/05-cast-resolve.md). Terms:
[glossary](../glossary.md).

## Why gorge's partial rows cannot recur here

| gorge row | Gap | What prevents it in gaussian |
|---|---|---|
| 601.2d partial | division counted only for damage at cast | division is a stage (3) of the frame for every divided effect, from the IR's `divide` operand; no per-effect path |
| 601.2g partial | window opens only when the pool is short; no manual mana; probe tries every split of a filter fee | the mana window is always a decision; filter lands are coupled sources in a bounded exact layer, not a split search |
| 601.2h partial | objects chosen after the mana window; autopay sources | stage 7 pays parts in 601.2h order; object legs are tested jointly with mana sources before stage 6 offers anything |
| 601.3 partial | prohibition sources registered in two routes | one prohibition check, in `cast_cand`, read by `legal` and by stage 4 |
| 601.5 partial | target-bound costs deferred | target-bound cost parts are in the cost plan, priced at stage 5 after targets, as 601.2f orders |

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 600 | Group title: spells, abilities and effects | none | `definition` | none |
| 601 | Group title | none | `definition` | none |
| 601.1 | "Playing" a spell is now "casting" | none | `definition` | n/a |
| 601.1a | "Playing a card": play a land or cast a spell | `gx-ir::effect` play lowers to land play or cast | `front` | n/a |
| 601.2 | Casting: stack, then costs; the steps in order | `gx-core::control::cast` | `frame` | follows: step machine |
| 601.2a | Propose: move to the stack, become the top object | `control::cast` stage 0, `PushSpell` with the proposal flag | `frame` | follows |
| 601.2b | Modes, splice, alternative and additional costs, X, hybrid and Phyrexian splits | `control::cast` stage 1 via `control::choose`; the cast-as mode of the operand names the way (flashback, `cast::origin`); the alternative-cost question is `cast::origin::{announce, alt_list, alt_answer}`; the way a required additional cost is paid, a sacrifice or mana, is `cast::required_cost::{announce, list, answer}` on real cards (`flag::CHOICE`, `gx-compile::routine::m1p_addcost`) | `frame` | follows 1 of 2; partial 601.2b: another choice in an additional cost (a discard or more than two ways) is refused at compile (`engine:additional cost choice`) |
| 601.2c | Targets announced | `control::cast` stage 2; `gx-core::target`; a target filter that reads the announced X is offered only at an X that leaves a candidate: `candidates::feasible::x` (mask by `pf::x_mask`), listed through `cast::announce` and `activate::xcost` (`scenarios/601/an-x-target-spell-offers-only-x-with-a-target.scn`, `scenarios/602/an-x-target-ability-offers-only-x-with-a-target.scn`); producer: `layout::parts::target` at `fills::TARGET` for a spell and an activated ability with an `{X}` cost; a triggered ability's, a modal spell's and a cost leg's X-reading filter still refuse `engine:filter number` (follow-up FILT-5b); a variable number of targets ("up to N target", N at most 4): each place of the word is one optional target, `DONE` leaves it and the rest of the word unchosen, and no object is chosen twice for the word (`candidates::upto`, read by the cast, activation and trigger target stages; an unchosen target is a dead register and a resolution with none chosen is no 608.2b removal), producer `gx-front::lower::lanes::m1_t4` and `layout::upto` (`scenarios/601/a-real-up-to-two-targets-word-chooses-each-object-once.scn`, `scenarios/601/a-real-up-to-two-targets-word-may-choose-none.scn`); "up to N other targets" after one required target continues that target's word, so none of it repeats the first object or player (`m1_t4`, `scenarios/601/a-real-up-to-two-other-targets-word-never-repeats-the-first.scn`, `scenarios/601/a-real-up-to-two-other-targets-word-may-choose-none.scn`; "any other target" on a single required target still refuses `SelectionConstraint::DifferentFromTarget`, follow-up M1P-16b); the chosen targets are read by a cast trigger that asks what the spell targets (`gx-core::trigger::cond::targets`, `scenarios/601/a-real-heroic-creature-hears-only-spells-that-target-it.scn`) | `frame` | follows |
| 601.2d | Division of an effect among targets | `control::cast` stage 3 | `frame` | partial: damage only |
| 601.2e | Legality check; illegal returns to before the proposal | `control::cast` stage 4, roll back to the undo mark (D6) | `check` | follows |
| 601.2f | Total cost determined and locked | `gx-core::cost` total, stage 5, with the spell cost statics `gx-core::control::cast::costmods` collects (including `per_counter` scaling by counters on the source permanent, and a filter that reads the source's chosen creature type, 607.2: `scenarios/601/a-cost-reduction-reads-the-type-its-source-chose.scn`); the base of a flashback cast is `cast::origin::base`; a spell's own counted reduction (per permanent of a type or subtype, 702.41a, or per point of total power) in `gx-core::control::cast::affinity`, which also takes a spell's own reduction under a battlefield-count condition ("costs {1} less if you control a Wizard", `gx-compile::routine::m1p_costred`: `scenarios/601/a-spell-costs-less-while-you-control-a-subtype.scn`) and never counts the card cast in a graveyard count, listed from there (601.2a: `scenarios/601/a-graveyard-count-reduction-cast-from-the-graveyard-skips-itself.scn`); a spell's own reduction read from its one chosen target ("costs {3} less if it targets a tapped creature", producer front `lanes/m1p_costred` and `gx-compile::routine::m1p_costred`, flag `TARGETS_MATCH`; a spell with another number of target slots refuses `engine:targets match slots`) in `gx-core::control::cast::origin::target_match`: stage 5 reads the chosen target, the listing any legal target (`scenarios/601/a-reduction-read-from-the-chosen-target.scn`), and the target decision offers only the targets that keep a cost route payable, in `gx-core::control::cast::target_pay` (`scenarios/601/a-target-stage-offers-only-targets-that-keep-the-cast-payable.scn`; a cast with X, an additional or alternative cost or a commander tax keeps the rollback at stage 5) | `op` | follows 1 of 2; partial 601.2f: stage 5 locks `origin::base` and the spell's own constant reduction (`origin::self_reduction`) and mana-only additional cost (`Spell.additional`); a counted reduction and an additional cost that is not mana are refused; a power-sum reduction counts a noncreature as 0: `scenarios/601/reduce-by-power-counts-no-noncreature.scn` |
| 601.2g | Mana abilities may be activated | `control::cast` stage 6 mana window; flexible units are bucketed (`gx-core::mana::Flex`, `control::activate::potential`); a conditional mana ability counts the arm its own predicate proves (`control::activate::potential::branch`, `crates/gx-core/tests/mana_potential_branch.rs`); multi-unit and unequal alternatives are bucketed and solved in `gx-core::mana::multi`, an alternative of several units of any one type with one pick of type per source (`ONE_TYPE`) | `decision` | partial: window gated, no manual mana |
| 601.2h | Total cost paid, random and library parts last | `control::cast` stage 7, `PAY_COST`; a required sacrifice or discard and a kick sacrifice are paid after the mana (`cast::costs::after_pay`); an alternative cost's tap part, paid before it, lists only permanents that leave the total payable (`cast::costs::list`) | `op` | partial: object choice order |
| 601.2i | "As cast" effects apply; the spell becomes cast | `control::cast` stage 8, `CastCommitted` event | `event` | follows |
| 601.3 | Casting needs permission and no prohibition; a static ability of a card in a graveyard may grant one there (CR 113.6), and a resolving ability may grant one for the turn | `gx-front::lower::yard_cast` lowers the card's own static to `gx-ir::casting::Casting::FromGraveyardWhileControl` and `gx-compile::casting` writes the record's `yard_subtype`; `gx-view::cast_cand` permission and prohibition bits; `gx-core::control::cast::origin::yard` offers and `holds` the permission a graveyard card's static grants, at the card's own mana cost, while its controller controls a permanent of the subtype it names (CR 604.1). A resolving ability's "{T}: you may cast target card from your graveyard this turn" lowers (`gx-front::lower::lanes::m1_t7`) to `gx-ir::effect::Effect::MayCastThisTurn`, compiles (`gx-compile::routine::cast_permit`) to the `MAY_CAST` op, which marks the card for its controller (`gx-core::marks::link::CAST_THIS_TURN`); `gx-core::control::cast::origin::turn_permit` offers that card to that seat at its own mana cost with its normal timing, until any turn begins (CR 514.2) or the card becomes a new object (CR 400.7); "exile the top N cards of your library; you may play them until ..." lowers (`gx-front::lower::lanes::m1p_impulse`) to `gx-ir::library::Library::ExilePlayable` and compiles (`gx-compile::routine::m1p_impulse`) to the `IMPULSE_EXILE` op, which marks each exiled card for its controller (`gx-core::marks::link::EXILE_PERMIT`); `gx-core::control::cast::origin::exile_permit` offers it as a cast at its own mana cost with its normal timing until its window ends (this turn, the end of the seat's next turn, or its next end step, ended by the turn sweep; CR 611.2a, 513.1) or it becomes a new object (CR 400.7), scenario `exiled-cards-playable-until-a-window-ends`; a `CastingRule::Require` of the caster's turns begun being `1..=m` lowers (`gx-front::lower::lanes::m1_s10`) to `gx-ir::casting::Casting::OnlyAfterTurn(1 + m)`, `gx-compile::casting` writes its `min_turns`, and `gx-core::control::cast::castable` refuses the cast until `seat_facts[seat].turns_taken` reaches it (CR 601.3, 117.1a). A static play permission over its controller (CR 601.3, 118.9, 305.2, 205.2a) lowers (`gx-front::lower::lanes::m1p_permit`) to `gx-ir::change::Change::{PlayFromTop, CastFromHandFree, PlayFromGraveyardPerType}`, compiles (`gx-compile::routine::m1p_permit`) to a player rule (`PLAY_FROM_TOP`, `CAST_FROM_HAND_FREE`, `PLAY_FROM_GRAVE_PER_TYPE`), and `gx-core::control::cast::origin::top_permit` offers the library's top card (cast-as mode 13), a hand card for free (14) and a graveyard permanent card once per permanent type each turn (15, the type in the operand's face nibble; the allowance is a per-turn link row `marks::link::PERMIT_TYPES` on the granting permanent), with the printed cast's timing; a land from the top or the graveyard is the turn's land play (`scenarios/601/cast-creatures-from-the-top-of-your-library.scn`, `scenarios/601/a-land-and-a-spell-of-each-type-from-your-graveyard.scn`) | `view`, `op` | partial: two registration routes, and this-turn a permission with no terms; a static permission is offered for a card of one face only (a modal, split or adventure card on top or in the graveyard is not), and its listing counts only the permission's own sources |
| 601.3a | Look-ahead past a prohibition through proposal choices | `gx-view::cast_cand` per-option feasibility | `view` | follows |
| 601.3b | Look-ahead for "as though it had flash" with qualities | `gx-view::cast_cand` timing per option | `view` | unknown; gx partial: `gx-core::control::cast::flash` tests the printed face only, not per-option qualities |
| 601.3c | Flash only with an alternative or additional cost | a card's own "as though it had flash if you pay {N} more" lowers (`gx-front::lower::casting`) to `gx-ir::casting::Casting::FlashFor`, compiles (`gx-compile::casting`) to a `FLASH_FOR` casting record; `gx-core::control::cast::flash_for` lists the card outside the sorcery-timing window only when the total with the surcharge is payable, marks the cast's frame as it begins, and stage `TOTAL` (and the X bound) adds the surcharge only for such a cast (`scenarios/601/a-flash-permission-for-more-is-paid-only-when-used.scn`) | `view`, `compile` | follows; gx follows (1 scn) |
| 601.3d | Flash only when conditions are met | `gx-view::cast_cand` condition filter | `filter` | unknown; gx partial: flash grants filter on the printed face; extra "only if" conditions are not evaluated |
| 601.3e | Alternative characteristics decide castability | `gx-view::cast_cand` reads the face or alternative from `chars`; a "you may cast ... as though they had flash" static lowers (`gx-front::lower::player_rule`) to `gx-ir::change::Change::FlashFor`, compiles (`gx-compile::player_rule`) to the face's `FLASH_FOR` row, and `gx-core::control::cast`'s timing test reads it when the sorcery timing would forbid the cast | `view`, `compile` | partial: the printed face's characteristics only, so an alternative (a morph, a prototype) is not read; the flash permission of `scenarios/601/cast-creature-spells-as-though-they-had-flash.scn` follows, and reaches a flashback cast from the graveyard too (`cast::origin` asks the same `Listing::sorcery_ok` as the hand cast: `scenarios/601/a-flash-permission-reaches-a-flashback-cast.scn`) |
| 601.3f | Casting from face-down exiled cards | `gx-view::cast_cand` with `seat_view` look permission | `view` | unknown; gx not-impl: no cast permission found that reads a face-down exiled card |
| 601.4 | Proposal options gated by earlier choices | `control::cast` stage 1 option order: an unkicked cast announces no kicked-only target (`gx-core::control::cast::announce`); scenario `an-unkicked-spell-announces-no-kicked-only-target`, mutant `UnkickedAnnouncesKickedTarget` | `decision` | follows; gx follows: producer `gx-compile::layout::parts` (a `TargetKind::KickedOnly` target marked kicked-only, CR 702.33g) |
| 601.5 | Target and division options gated by earlier choices | `control::cast` stages 2 and 3 | `decision` | partial: target-bound costs deferred |
| 601.6 | Permission lost after the proposal: illegal | `control::cast` stage 4, roll back to the undo mark (D6) | `check` | follows |
| 601.6a | Conditional flash keeps working once begun | none built: `as_flash` is named only in comments; no cast stage re-reads or keeps a conditional flash permission | `frame` | follows; gx unbuilt: no as-flash frame flag |
| 601.7 | An opponent makes a casting choice | `gx-core::control::choose` chooser register | `decision` | follows |
| 601.7a | The caster picks which opponent chooses | `control::choose` | `decision` | follows |
| 601.7b | Caster and another player act at once: caster first | none built: no lowered spell asks its controller and another player to act during its casting | `decision` | unknown; gx unbuilt: no two-player instruction during a cast exists, so there is no order to follow (rules sub-orch run 38) |
| 601.8 | Cost changes do not reach spells already on the stack | `gx-core::cost` total locked in each frame | `check` | follows |

## How the reference engines do it

```mermaid
xychart-beta
  title "CR 601: rule ids (of 28) named or covered"
  x-axis ["gorge rows", "phase.rs cites", "XMage cites", "Forge cites"]
  y-axis "rule ids" 0 --> 28
  bar [27, 18, 9, 3]
```

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`continueCast`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/cast_begin.go#L1073) | partial: 15 follows, 5 partial, 5 unknown | Notes above. |
| Forge | [`playAbility`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/player/PlaySpellAbility.java#L581) | 601.2a partial, 601.2e correct | Charm modes and X are chosen before the move to the stack; failure calls `rollbackAbility` back to the old zone and position ([L700](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/player/PlaySpellAbility.java#L700)). |
| XMage | [`AbilityImpl.activate`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/AbilityImpl.java#L282) | 601.2b partial, 601.2e correct | X announced before modes; on failure `PlayerImpl.cast` restores the whole-state bookmark. |
| phase.rs | [`PendingCast`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/types/game_state.rs#L8823) | not established | Resumable pending-cast record with reductions, snapshots and target constraints; stage order not traced. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 7 rows</summary>

| Scenario | Proves |
|---|---|
| Delve cannot exile the card being cast | 601.2a, 601.2h |
| Kicked mode offered only when kicker was announced | 601.4, 601.2b |
| A divided damage spell: each target gets at least 1 | 601.2d |
| Target an opponent's creature, then a prohibition static appears from a mana ability's trigger: rollback | 601.6, 601.2e |
| "Cast as though it had flash" only by paying an additional cost | 601.3c |
| Cost reduction entering while a spell is on the stack: the spell's paid total does not change | 601.8 |
| Opponent chooses the mode of a spell their opponent casts | 601.7, 601.7a |

</details>
