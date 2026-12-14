# CR 602 Activating Activated Abilities

Activating is the `Cast` frame's procedure run as an `Activate` frame in
`gx-core::control::activate`: stage 0 creates the ability object on the stack
instead of moving a card, and stages 1 to 8 are shared with casting (602.2b).
Use restrictions ("only once each turn", "only as a sorcery") are filters over
the `ACT_LOG` facet and the turn state, read by `cast_cand`. Mechanism:
[casting, activating and resolving](../hld/05-cast-resolve.md). Terms:
[glossary](../glossary.md).

## Mechanism

![Flow for CR 602 from cast_cand entry to Act event: 6 boxes, coloured steps, decisions and stores.](img/602-activating-1.svg)

The restriction filters test the `ACT_LOG` count, timing and summoning sickness
(602.5a). Stage 0 of the `Activate` frame pushes the ability object; stages 1 to 8
run as in `Cast`, and the `Act` event adds one to `ACT_LOG`, keyed by source and
ability instance.

| Facet | Read | Written |
|---|---|---|
| `ACT_LOG` | restriction filters | `Tally` (activation count) at stage 8 |
| `CONTROL_SINCE`, `CHARS_TYPES` | 602.5a filter | none |
| `STACK` | timing | `PushAbility` |

Cost per transition: one filter test per restricted ability in `cast_cand`;
`ACT_LOG` is a fixed table of 64 entries of 4 bytes cleared by the turn frame.

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 602 | Group title | none | `definition` | none |
| 602.1 | Activated ability shape: cost, colon, effect, instructions | `gx-ir::ability` activated | `front` | follows; gx partial (602.1 partial) |
| 602.1a | The activation cost is everything before the colon | `gx-ir::cost` | `front` | follows; gx partial (602.1a partial) |
| 602.1b | Activation instructions after the colon | `gx-ir::ability` restriction list, compiled to filters; "activate only if you control ..." is `gx-prog::spell::leg::REQUIRES_CONTROL`, counted by `gx-core::control::activate::costs::requires` when the ability is offered and passed by at the cost stage; a card's `gx-ir::ability::Limits.cond` (`ActCond::Controls`) lowers in `gx-front::lower::lanes::m1_t2` and `gx-compile::layout::parts::act_cond` compiles the leg; "activate only if your life total is at least N greater than your starting life total" is the same leg with `leg::LIFE_ABOVE_START` set in its `n` (`ActCond::LifeAtLeastAboveStart`, lowered by `gx-front::lower::lanes::m1_l17`, read against the seat's recorded starting life in `requires`; scenario `life-seven-above-starting`) | `compile` | follows; gx follows |
| 602.1c | Only activated abilities are activated | `gx-ir::ability` kind | `definition` | n/a |
| 602.1d | "Playing" an ability is now "activating" | none | `definition` | n/a |
| 602.1e | Changes to how an "activation cost" may be paid | none built: no IR names a change to how an activation cost may be paid (hold brief RS-602-1e) | `op` | unknown: not traced; gx unbuilt: no activation-cost payment change is lowered or read; `gx-core::cost` totals only mana increases and reductions |
| 602.2 | Activating: stack, then costs | `gx-core::control::activate` | `frame` | follows; gx follows |
| 602.2a | Announce; reveal from a hidden zone; the ability goes on the stack | `control::activate` stage 0, `PushAbility`, `Reveal` | `frame` | follows; gx follows |
| 602.2b | The rest follows 601.2b to 601.2i | `control::activate` stages shared with `control::cast`; listed on pool plus potential (`activate::afford`), paid through the shared mana window (stage 9, `control::pay`); a cost that sacrifices another permanent and takes its power as X is `leg::SACRIFICE_OTHER_POWER` (`gx-core::control::activate::costs::power_x`, CR 400.7j, 608.2h), recorded on the activation's stack object, or on the frame's cost plan `x` for a mana ability, which has none (605.3b); a cost that taps permanents is `leg::TAP_UNTAPPED` (`gx-core::control::activate::costs::tap`, CR 302.6, one `Choose` decision per permanent); a cost that taps as many as an X no mana symbol shows is `spell_legs::TAP_UNTAPPED_X` (CR 107.3a, 107.5, 601.2b): X is announced with the other choices, from 0 to what the whole cost leaves of the untapped permanents that pass (`gx-core::control::activate::xcost`, one test for the listing, the announcement and the payment), the cost stage reads the leg as a `leg::TAP_UNTAPPED` of that X, and the mana a source makes for the rest of the cost is not also tapped for the leg (`costs::lost`; `crates/gx-core/tests/tap_x_legs.rs`, `scenarios/602/a-tap-x-cost-taps-as-many-as-the-announced-x.scn`, `XTapCountsTheSource`, `XTapTapsOne`); a cost that sacrifices as many permanents as an announced X is `spell_legs::SACRIFICE_X` (CR 107.3a, 701.21a, `CostPart::SacrificeX`, #2728): announced with the other choices from 0 to the permanents that pass and the cost leaves, and read at the cost stage as a `leg::SACRIFICE` of that X (`gx-core::control::activate::xcost`, `XSacrificeTakesOne`; `scenarios/602/a-sacrifice-x-cost-sacrifices-as-many-as-the-announced-x.scn`, `a-real-ability-sacrifices-x-treasures-for-its-x.scn`; "sacrifice another" X refuses `engine:cost sacrifice X`); X is not capped at 15: a leg of more than 15 objects (the frame's `part` nibble holds 15) counts its picks in the cost plan's `legs[2]` word, which an `Activate` frame leaves unused (`costs::PICKS_AT`; `scenarios/602/a-sacrifice-x-cost-takes-more-than-fifteen-artifacts.scn`, `a-tap-x-cost-taps-more-than-fifteen-artifacts.scn`: X of 17 offered, 18 not); a cost that returns a chosen permanent the activator controls to its owner's hand or exiles it is `leg::MOVE` or `leg::MOVE_EXILE` (`gx-core::control::activate::costs::moved`, CR 118.3, 400.3, 406.2, one `Choose` decision per permanent), a cost that exiles cards from the activator's own graveyard is `spell_legs::EXILE_FROM_GRAVEYARD` (CR 118.3, 406.2; one `Choose` decision per card of that graveyard passing the filter, no controller test since a graveyard card has none; the legs of each zone meet Hall's condition together, `gx-core::control::activate::costs::yard`; `scenarios/602/an-exile-from-graveyard-cost-takes-cards-from-your-graveyard.scn`, `YardExileFromBattlefield`; compiled from `CostPart::Move` of the activator's graveyard to exile, in an activation and in a resolving payment, where a payment by another player takes the payer's own graveyard, `gx-core/tests/pay_by_yard.rs`; any other player's graveyard and other destinations refuse `engine:cost move`), and one that returns the source itself to its owner's hand or exiles it is `spell_legs::MOVE_SELF` or `::MOVE_SELF_EXILE` (no decision; the source is gone before the ability resolves, which reads its last-known information, CR 608.2h); "this ability costs {1} less for each ..." is `leg::REDUCE_EACH`, lowered from a `CostPart::ReduceGenericEach` by `gx-front::lower::lanes::m1_t2`, counted when the total is locked and applied to the generic part only (`gx-core::control::activate::costs::reduce`, CR 601.2f, 118.7); "this ability costs {N} less to activate if an opponent controls K or more ..." is `leg::REDUCE_IF`, lowered from a `CostPart::ReduceGenericIf` by `gx-front::lower::lanes::m1_t3` (called from `m1_t2`'s modifier), tested for each opponent alone when the total is locked (`scenarios/601/an-activation-costs-less-if-one-opponent-controls-two-artifacts.scn`, `ReduceIfIgnored`, `ReduceIfPooled`); the counted filter may name a supertype or its negation ("nonbasic lands"), and a graveyard ability returning its source "with a +1/+1 counter" is `Effect::PutWithCounter` (`gx-front::lower::library`, CR 122.6; scenario `a-graveyard-ability-costs-less-if-an-opponent-controls-four-nonbasic-lands`); a cost that puts or removes counters on the source is `gx-core::control::activate::costs::counters` (CR 118.3, 122.6), unpayable while a remove leg's counters are short; X, then each hybrid or Phyrexian symbol of the mana cost, is announced at stage 10, before the targets (601.2b, `gx-core::control::activate::xcost`, `::flex`), an option of a symbol offered only while some assignment of the symbols after it, with the announced X and the rest of the cost, pays (601.2h, `activate::flex::offers`) | `frame` | follows; gx follows |
| 602.3 | An opponent makes an activation choice | `gx-core::control::choose` chooser register | `decision` | follows; gx not-impl: no scenario cites it |
| 602.3a | The controller picks which opponent | `control::choose` | `decision` | follows; gx not-impl: no scenario cites it |
| 602.3b | Controller and another player act at once: controller first | none built: no lowered ability asks its controller and another player to act during its activation | `decision` | unknown: not traced; gx unbuilt: no two-player instruction during an activation exists, so there is no order to follow (rules sub-orch run 38) |
| 602.4 | Cost changes do not reach abilities on the stack | `gx-core::cost` locked total | `check` | follows; gx follows |
| 602.5 | A prohibited ability cannot be begun | `gx-view::cast_cand` prohibition bits | `view` | follows; gx partial (602.5 partial) |
| 602.5a | Tap and untap abilities of creatures need no summoning sickness | `gx-compile::filter` restriction filter on `CONTROL_SINCE` | `filter` | follows; gx follows |
| 602.5b | Use restrictions keep counting after control changes | `gx-core::control::activate` per-permanent turn mark in `links`, keyed by object, not controller; compiled from card text (`gx-compile::layout::ability_row`); "activate only if you control N or more permanents with the same name" is `leg::REQUIRES_SAME_NAME`, counted by `requires::same_name` over the layered name (a face-down permanent has none, 708.2a), lowered by `gx-front::lower::lanes::m1_r7` and compiled by `layout::parts::act_cond` (`ActCond::SharedName`; scenario `an-ability-activated-only-with-three-lands-of-one-name`); "activate only during your turn" and "only if N or more cards are in your graveyard" / "only if you have no (exactly N) cards in hand" on real cards are `ActCond::YourTurn` and `ActCond::CardsIn` (`gx-front::lower::lanes::m1_t2`), compiled by `layout::parts::act_cond` to `leg::REQUIRES_CONTROL` with `leg::YOUR_TURN` or `leg::CARDS_IN` and tested by `gx-core::control::activate::costs::requires` as the ability is offered "activate only during your upkeep" is `ActCond::YourUpkeep` (`m1_t2`), compiled to `leg::YOUR_TURN` with `leg::YOUR_UPKEEP` and tested with the active seat and the step cursor (scenario `a-real-ability-activated-only-during-your-upkeep`, engine point `upkeep-step-ignored`); "activate only if this is a creature / has power 4 or greater" is `ActCond::SourceMatches` (`m1_t2`), compiled to `leg::REQUIRES_CONTROL` with `leg::SOURCE_MATCHES` and a filter, tested on the source alone by `requires::mode` (scenario `an-ability-activated-only-if-its-source-has-power-four`, engine point `source-matches-ignored`); "activate only if a creature died this turn" / "only if you gained life this turn" is `ActCond::TurnHistory` (`m1_t2`, via `m1p_history::activation`), compiled to `leg::REQUIRES_CONTROL` with `tally::ACT_HISTORY` and the tally id in the filter slot, read by `requires::history` (scenario `an-ability-activated-only-if-a-creature-died-this-turn`, engine point `act-history-ignored`; a spell cast or attacked refuses); (scenarios `a-real-ability-activated-only-during-your-turn`, `a-real-threshold-ability-needs-seven-cards-in-the-graveyard`; the rule-wide mutant `RestrictionDropped` drops the condition through a compile toggle); "any type that a land an opponent controls could produce" is `ActCond::CouldProduce(filter)` on a choice of types, split into one ability per type and compiled by `layout::parts::could` to `spell_legs::COULD_PRODUCE` (`n` the type), tested by `costs::could` as the ability is offered over every permanent the filter names, tapped or not, with the ability that names itself and a land already entered skipped so two such lands facing each other add nothing (CR 106.7; `gx-core` test `activate_could_produce`; the front half is left), "activate only once" is `limits.once` (`gx-front::lower::activators::once`), compiled to `spell_legs::ONCE_EVER` and kept as an object-lifetime `marks::link::ACT_ONCE` row (400.7) by `loyalty::spent` and `loyalty::pay_once_ever` (scenarios `an-only-once-ability-is-not-offered-again-on-a-later-turn` and `an-only-once-ability-stays-spent-across-control-change`, engine point `once-ever-mark-ignored`); "activate only if the total power of your creatures is N or more", "N different powers" and "N cards of a kind in your graveyard" are `ActCond::TotalPower`, `DifferentPowers` and `YardWhere` (lowered in `gx-front::lower::lanes::m1_t2` through the arithmetic reader), the never-paid legs `spell_legs::REQUIRES_POWER_SUM`, `REQUIRES_POWERS` and `REQUIRES_YARD`, tested in `gx-core::control::activate::costs::requires::total` as the ability begins (scenarios `an-ability-activated-only-if-the-total-power-is-eight`, `an-ability-activated-only-with-three-different-powers`, `an-ability-activated-only-if-two-creature-cards-are-in-your-graveyard`, `a-restricted-mana-ability-pays-while-the-total-power-holds`; engine points `power-sum-clamps-negative`, `powers-count-every-object`, `yard-count-ignores-filter`) | `table` | follows; gx follows |
| 602.5c | A restriction on an acquired ability applies per acquiring object | `ACT_LOG` keyed by (object, ability instance id) | `table` | unknown: granted activated abilities not built in `gx-view::ce`; gx partial: `ACT_LOG` keyed per object and ability; an "activate only once" mark of a granted ability is per grant, an `ACT_ONCE_GRANT` row keyed by the granting effect's timestamp and the ability's place among that effect's grants (`costs::grant`; `gx-blob::canon` rewrites the timestamp to its rank, test `grant_canon`; a mana ability keeps the routine's mark; scenarios `two-grants-of-an-only-once-ability-each-keep-their-own-use` and `a-grant-on-a-later-turn-is-a-new-only-once-ability`, engine point `once-ever-grant-key-ignored`); other restrictions of a granted ability share a tally across grantors |
| 602.5d | "Only as a sorcery" | `gx-compile::filter` timing filter | `filter` | follows; gx follows |
| 602.5e | "Only as an instant" | `gx-prog::spell::leg::INSTANT_ONLY`, `gx-core::control::activate::ready_in` (real cards cannot carry the leg until `gx-ir` names the restriction) | `filter` | follows; gx follows |

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | coverage rows for 602 | follows 14 of 20, unknown 3, n/a 2 | 602.5c: granted identity is a script variable name, so two grantors may share one tally. |
| Forge | `playAbility` serves spells and abilities | not established | Same path as casting; 0 citations. |
| XMage | [`AbilityImpl.activate`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/AbilityImpl.java#L282) | 602.2b correct in structure | Spells and abilities share `activate`, so 602.2b's "same as casting" is the code's shape. |
| phase.rs | `casting.rs` activation paths | not established | 13 citations. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 13 rows</summary>

| Scenario | Proves |
|---|---|
| A cost that taps three untapped permanents: the source counts itself, a tapped one cannot pay, a sick creature can | 602.2b |
| A cost that returns an artifact you control to its owner's hand: you choose it, it moves as the cost is paid, an opponent's does not count | 602.2b |
| A cost that exiles a creature you control: you choose it, it is exiled as the cost is paid | 602.2b, 406.2 |
| A cost that exiles two creature cards from your graveyard: three between two graveyards are not enough, with two you choose them and they are exiled as the cost is paid | 602.2b, 406.2 |
| A cost that returns the source itself to its owner's hand: it leaves as the cost is paid, and the ability then resolves on its last-known information | 602.2b, 400.3, 608.2h |
| A cost that exiles the source itself: it is exiled as the cost is paid, before the ability resolves | 602.2b, 406.2 |
| A cost that discards a chosen card and a card at random: both come from one hand, so a hand one card short of the sum is not offered | 602.2b, 601.2h, 701.9b |
| "{T}, remove a page counter: draw" is offered only with the counter, and paying removes it | 602.2b |
| "Activate only once each turn" on a permanent that changes control: still once | 602.5b |
| Two permanents each granting the same restricted ability to one creature: each tallies separately | 602.5c |
| A creature with haste-less tap ability the turn it entered: not offered | 602.5a |
| "Activate only as a sorcery" with a spell on the stack: not offered | 602.5d |
| "Activate only if you control a creature with power 4 or greater": offered only with one of its own, phased in; resolves after the creature leaves | 602.1b, 602.5 |
| "Activate only if you control five or more Gates": four are not enough, the source counts itself | 602.1b, 602.5 |
| "This ability costs {1} less for each other artifact you control": one other is not enough, two are, many leave only the blue pip | 602.2b, 601.2f |

</details>
