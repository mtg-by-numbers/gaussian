# CR 118 Costs

A cost is a list of **cost parts** in the IR (mana pips, tap, untap, life,
object legs, counters, energy and the rest), compiled to one `PAY_COST` op per
part. `gx-core::cost` computes the total once (CR 601.2f), and the same parts
are tested for payability by `mana_potential` and the object-leg check before
any option is offered. Resolution-time costs ("if you do", "unless") run the
same op inside a `Resolve` frame. A payment that is not optional (CR 118.12)
is the same two ops with `PAY_MUST` on the ask: the engine pays it without
posing a yes or no, and `Cond::Paid` says whether the cost could be paid.
Mechanism:
[casting, activating and resolving](../hld/05-cast-resolve.md). Terms:
[glossary](../glossary.md).

## Mechanism

![Flow for CR 118 from alternative cost chosen? to PAY_COST per part: 10 boxes, coloured steps, decisions and stores.](img/118-costs-1.svg)

An alternative cost replaces the base (118.9); with none, a card with no mana cost
is unpayable (118.6). Additional costs (118.8) and increases add to the base, and
reductions apply in 118.7a to 118.7g order. An unpayable flag makes the `cast_cand`
verdict no (118.6a); otherwise the total locks in the cost plan (601.2f) and
`PAY_COST` pays each part, checking resources first (118.3).

| Facet | Read | Written |
|---|---|---|
| `CE` cost statics, `chars` of the spell or source | total | none |
| `POOL`, `LIFE`, `TAPPED`, `ZONE`, `COUNTERS`, energy | payability | by the part paid |
| `CONTROL` (cost plan registers) | `PAY_COST` | stage 5 |

Cost per transition: the total is one routine run, a few dozen ops; a
reduction touches the 8-byte pip vector only. No allocation.

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 118 | Group title | none | `definition` | none |
| 118.1 | What a cost is; paying it | `gx-ir::cost` cost parts | `front` | follows; gx follows |
| 118.2 | Mana payment opens the mana window | `gx-core::control::cast` stage 6 | `frame` | follows; gx follows |
| 118.3 | A cost needs the resources to pay it fully | `gx-core::cost` payability check per part (an energy leg needs as many counters as it names, summed over the legs, `gx-core::control::activate::costs::energy`; scenario `an-energy-cost-is-not-offered-without-the-energy`); a hand card a cost takes pays for no mana ability's cost (`control::activate::potential::legs::held`, CR 118.10, #6755; scenario `a-discard-cost-and-a-mana-ability-need-two-hand-cards`) | `check` | follows; gx follows (26 scn): `scenarios/107/an-energy-cost-is-not-offered-without-the-energy.scn` |
| 118.3a | Paying mana removes it from the pool | `gx-core::mana` `SpendMana` | `event` | follows; gx follows |
| 118.3b | Paying life subtracts it | `gx-core::cost` life part, `LoseLife` with the paid flag | `event` | follows; gx follows |
| 118.3c | Activating mana abilities is never mandatory | `gx-core::control::cast` mana window offers pay at once | `decision` | follows; gx follows (1 scn): `scenarios/107/a-zero-symbol-is-a-cost-paid-by-acknowledging-it.scn` |
| 118.4 | Costs with X | `gx-core::cost` X register, `cast_cand` X max; X is fixed when announced and mana added later does not change it, and an X of zero pays only the rest (`scenarios/118/x-is-fixed-when-the-spell-is-cast.scn`, `scenarios/118/an-x-of-zero-pays-only-the-rest-of-the-cost.scn`, `AnnounceIgnored`) | `op` | follows; gx follows |
| 118.5 | Zero costs are paid by acknowledging them | `gx-core::cost` empty part list | `op` | follows; gx follows (1 scn): `scenarios/107/a-zero-symbol-is-a-cost-paid-by-acknowledging-it.scn` |
| 118.5a | A spell costing zero is still cast | `gx-core::control::cast` same stages | `frame` | follows; gx follows (1 scn): `scenarios/118/a-zero-cost-spell-is-cast-and-triggers-cast-abilities.scn` |
| 118.6 | No mana cost means unpayable | `gx-core::control::cast` refuses `Face::no_cost` (`gx-view::ce::part::Face`, `origin::base`, `total`, `resolving`) | `check` | follows; gx follows |
| 118.6a | Increases keep it unpayable; an alternative cost replaces it | `gx-core::control::cast` keeps `Face::no_cost` unpayable under increases and additional costs; `origin` and `flag::FREE` pay an explicit alternative cost | `check` | follows; gx follows |
| 118.7 | Effects change or reduce what a cost needs | `gx-core::control::cast::costmods` collects the battlefield's spell cost statics, `gx-core::cost` reduction stage applies them | `op` | follows; gx follows |
| 118.7a | Generic reductions touch only generic | `gx-core::cost` reduction stage | `op` | follows; gx follows |
| 118.7b | Reduction by a type the cost lacks | `gx-core::cost` reduction stage | `op` | follows; gx follows |
| 118.7c | Coloured reduction beyond the coloured part | `gx-core::cost` reduction stage, fed by `costmods` | `op` | follows; gx follows |
| 118.7d | Colourless reduction beyond the colourless part | `gx-core::cost` reduction stage | `op` | follows; gx follows |
| 118.7e | Hybrid reduction: the payer picks a half | `gx-core::control::choose` at stage 5; scenario `a-reduction-applies-to-the-chosen-half-of-a-hybrid-symbol`, mutant `FlexReductionSkipped` | `decision` | follows; gx follows: `gx-compile::mech` (`flex_pips`) to `gx-core::control::cast::flex` |
| 118.7f | Phyrexian reduction reduces its colour | `gx-core::cost` reduction stage; scenario `a-reduction-applies-to-the-chosen-colour-of-a-phyrexian-symbol`, mutant `FlexReductionSkipped` | `op` | follows; gx follows: `gx-compile::mech` (`flex_pips`) to `gx-core::control::cast::flex` |
| 118.7g | Snow reduction reduces generic | `gx-core::cost` reduction stage | `op` | follows; gx follows |
| 118.8 | Additional costs defined | `gx-ir::cost` additional list; a required additional cost of mana lowers to `Casting::AdditionalMana`, one with a discard or a sacrifice (and at most one mana part) to `Casting::AdditionalCost` (`gx-front::lower::casting`), compiled to a `flag::ADDITIONAL` record whose `alt` leg is paid at stage `COSTS` (`gx-core::control::cast::required_cost`, `cast::costs`) and which keeps the spell out of the listing while it cannot be paid (601.2b, 118.3); one paid one way of two, a sacrifice or mana (`CostPart::OneOf`, the `m1p_addcost` lane), compiles to a `flag::CHOICE` record (`gx-compile::routine::m1p_addcost`): the caster announces the way at stage 1 (`required_cost::{announce, list, answer}`), `TOTAL` adds the mana or `COSTS` pays the sacrifice, and the listing prices the mana when the sacrifice cannot be paid | `front` | follows; gx partial (118.8 partial) |
| 118.8a | Any number of additional costs may apply | `gx-core::cost` cost plan bits | `op` | follows; gx follows |
| 118.8b | Optional additional costs | `gx-core::control::cast` stage 1 choice | `decision` | follows; gx follows (1 scn): `scenarios/702/kicker-optional-additional-cost.scn` |
| 118.8c | "If able" with a mandatory additional cost | none built: no cast-if-able test exists (planned `gx-core::legal` cast-if-able test reading payability); "if able" is read only for attack and block requirements (`gx-core::control::combat`) | `check` | follows; gx unbuilt: no effect requires a player to cast a spell if able |
| 118.8d | Additional costs do not change the mana cost | `gx-view::chars` mana value read from the card, never the cost plan | `view` | follows; gx follows |
| 118.9 | Alternative costs defined | `gx-ir::cost` alternative list; a flashback permission's cost replaces the mana cost in `gx-core::control::cast::origin` (listing); a spell's alternative cost is `gx_ir::casting::Casting::AlternativeCost`, written by `gx-compile::casting` as a `flag::ALTERNATIVE` record, chosen at `gx-core::control::cast::origin::{announce, alt_answer}`, locked by `origin::base`, paid by `cast::costs`, and designated in facts `ALT_COST` by `cast::designate_alt`; a spell whose mana cost cannot be paid is listed at its alternative cost and takes it with no question (`cast::origin::alt_cast`: `scenarios/601/a-spell-payable-only-by-its-alternative-cost-is-listed.scn`, mutants `AltCostNotListed`, `AltPrintedOfferedUnpayable`, `AltListingTapIgnoresMana`); the question is posed only while both ways can be paid, a cast whose alternative cannot be paid takes the printed cost with no question (`cast::origin::alt_cast::announce`: `scenarios/601/the-alternative-cost-is-not-offered-when-it-cannot-be-paid.scn`, mutant `AltOfferedUnpayable`); an alternative cost under a battlefield count (`Casting::If`, `gx-compile::routine::m1p_costred`, an `ALTERNATIVE \| AT_LEAST` record) is offered only while the count holds (`cast::affinity::holds`: `scenarios/601/a-conditional-alternative-cost-counts-the-battlefield.scn`, mutant `AltCostConditionIgnored`) | `front` | follows 1 of 2; a hand card cast for free by a static permission is cast-as mode 14 with its additional costs kept (`gx-core::control::cast::origin::top_permit`, `scenarios/118/cast-spells-from-your-hand-without-paying-their-mana-costs.scn`); partial 118.9: an alternative cost part other than mana or one tap of untapped permanents is refused (`shape:alternative cost parts`); gx partial (118.9 partial) |
| 118.9a | Only one alternative cost per spell | `gx-compile::casting` refuses a second record (`engine:alternative cost`); `gx-core::control::cast::origin` poses no alternative-cost question on a flashback or face-down cast (`gx-core` `alternative_cost_paths`); `gx-core::cost` cost plan `alt` field | `check` | follows; gx partial (118.9a partial) |
| 118.9b | Alternative costs are usually optional | `gx-core::control::cast` stage 1 choice | `decision` | follows; gx follows |
| 118.9c | Alternative costs do not change the mana cost | `gx-view::chars` | `view` | follows; gx follows |
| 118.9d | Additional costs, increases and reductions apply on top of an alternative | `gx-core::cost` total order | `op` | follows; gx follows |
| 118.10 | One payment pays one cost | `gx-core::control::activate::costs` and `gx-core::control::cast::costs`: each part consumes its own units and objects; scenarios `one-creature-cannot-pay-two-sacrifice-costs`, `an-energy-ability-leaves-the-energy-its-own-mana-needs`, `an-energy-ability-leaves-the-energy-a-tap-trigger-would-count`, `an-energy-ability-with-the-energy-for-its-land-is-offered`, engine points `SacrificeCostLeavesObject`, `AbilityEnergyNotReserved`, `EnergyBonusNotReserved` | `check` | unknown: not reached; gx follows |
| 118.11 | A modified payment still counts as paid | `gx-core::control::activate::costs` records the part as paid after replacement (scenario `a-sacrifice-replaced-by-exile-still-pays-the-cost`, engine point `ModifiedPaymentUnpaid`; a sacrificed creature a finality counter exiles instead still pays, `a-sacrifice-exiled-instead-by-a-counter-still-pays`); `gx-core::control::cast::convoke` lowers the locked `PLAN` pip when a tap replacement drops or skips the convoke tap, inline (`answer`) or after a CR 616.1 choice (`resumed`, crate tests `convoke_replaced_tap` and `convoke_mana_edges`) | `index` | unknown: not reached; gx follows |
| 118.12 | "If you do" and "unless" costs at resolution; a payment that is not optional | `gx-front::lower::pay` (`Effect::Pay`, `Effect::PayMust`); `gx-compile::routine::pay` (`line`, `line_must`: `PAY_COST` ask, then pay, `PAY_MUST` on a must ask; the legs: sacrifice, discard, life, energy (`PAY_ENERGY`, scenarios `a-real-required-energy-payment-that-cannot-be-made-returns-the-creature`), counters on the source, graveyard exile, return to hand or exile of a permanent you control, tap of untapped permanents, as the activation's own legs; a hybrid or Phyrexian symbol is a `FLEX_PIP` leg the cost-only frame announces before it pays (118.13b; `{X}`, an any-amount or a per-counter payment beside one refuses `engine:flex pip in resolving payment`), a `Cond::Paid` past an `If` arm that made the payment refuses `compile:payment in a skipped branch` (the arm's register is scratch when it did not run), and a move of a target refuses `engine:cost names a target`; a trigger's "you may [move] target [object]. If you do, [effect]" is not a payment (a cost never targets, CR 601.2c): `gx-front::lower::lanes::m1_movetarget` lowers it to one `Effect::May` of the move and the effect (scenario `a-real-may-exile-of-the-target-gains-life-only-if-done`, mutant `MayMoveEffectAlways`); a later step that reads the object the payment sacrificed or exiled (its power as it last was, whether it was a commander, the card itself, 608.2h, 400.7j) reads the set the payment moved: `gx-front::lower::lanes::paid_reads`, `gx-compile::routine::pay_chosen` (`move_one` captures before it moves), scenarios `a-real-power-of-the-creature-paid-is-its-last-power`, `a-real-creature-paid-returns-from-its-owners-graveyard`, `a-real-sacrifice-that-cannot-be-made-costs-seven-life`, mutants `PaidObjectReadAfterMove`, `MovedCountNeverNone`, `MovedCommanderUnread`; crate test `routine_pay_legs`, engine test `gx-core` `w11_pay` (no scenario: the scenario program serves no synthetic cost abilities); `gx-core::exec::pay` (inside `Resolve`: `max` 0 asks, 1 pays, 2 pays without asking); `gx-core::control::choose::pay`; the cost-only `Activate` frame; "you may tap any number of untapped [permanents] you control" as a trigger resolves, with the count bound for the rest of the body, is `Effect::TapAnyNumber` (`gx-front::lower::lanes::m1_z9`: the optional `PayCost` of "any number" taps, its `If PaymentChosen` and its `BindValue` of the count read as one effect, sound because a count of zero changes nothing the lane admits; `gx-compile::routine::m1z_9`: `CHOOSE_OBJS` (one pick list), `COUNT_SET` into the bound register, a `TAP` of each pick, so a tapped permanent is never offered and a summoning-sick one is, 302.6 applying only to a {T} cost) | `op` | unknown: not reached (scenarios owed: an unpayable cost is not asked, mutant `AskUnpayable`); gx partial (open: 118.12b); the title's own part follows: resolution-time payments (`gx-core::exec::pay`, `control::choose::pay`); scenarios `ward-pay-life-counters-unless-paid`, `ward-counters-unpaid-opponent-spell`; test `w11_pay` `an_unpayable_cost_is_not_asked` |
| 118.12a | "Unless a player pays" | `gx-front::lower::ability::ward` to `gx-compile::mech` (`ward`); another named payer on a real card ("counter target spell unless its controller pays", "unless that player pays") is `Effect::PayBy` (`gx-front::lower::pay`) to `gx-compile::routine::pay::line_by` (the payer's seat in a register, `PAY_PAYER` with its number on both ops) to `gx-core::exec::pay` (that seat is asked and pays); an amount counted as the payment is made ("{X}, where X is ...", "{1} for each ...", "{2} plus an additional {1} for each ...", 107.3c, 608.2h) is `CostPart::ManaCounted` (`gx-front::lower::pay::counted`): the value, at least 0 (107.1b), plus one in the register a scaled payment names, and one `{X}` leg (`routine::pay::line_value`); mutants `CountedPaymentIsOne`, `CountedPaymentOneForEach`, `CountedPaymentDropsFixed`, `CountedPaymentBelowZero`; `gx-core::control::choose` payer decision, then `PAY_COST`; mutant `PayOtherPlayerIsYou` | `decision` | follows; gx follows: `gx-front::lower::ability::ward` to `gx-compile::mech`, `gx-front::lower::pay` to `gx-compile::routine::pay`; scenarios a-payer-may-pay-or-the-effect-happens-unless, a-real-counterspell-asks-the-target-spells-controller-to-pay, a-real-cast-trigger-asks-the-caster-to-pay, a-real-unless-energy-keeps-the-creature-when-paid, a-real-counted-price-is-counted-as-it-is-paid, a-real-counted-price-of-zero-is-still-asked, a-real-counted-price-out-of-reach-counters-the-spell, a-real-counted-price-reads-the-sacrificed-source-as-it-last-was, a-real-counted-price-is-asked-of-the-player-who-cast, a-real-counted-upkeep-price-counts-the-counter-just-put, a-real-fixed-price-joins-the-counted-one, a-real-price-of-two-for-each-is-paid-twice-over, a-real-price-of-a-power-below-zero-is-zero, an-unless-energy-payment-is-not-asked-without-the-energy |
| 118.12b | Search, then act on the found cards, as a cost-like choice | `gx-core::exec` search op with optional follow-up | `op` | unknown: not reached; gx partial: "you may search ...; if you do, [effect]" (the release's optional `PayCost` of a search `PlayerAction` and an `If` on it) lowers to one `Effect::May` over the search, the put, the shuffle and the rest (`gx-front::lower::lanes::pay_by_doing`, `search_action`; test `a_search_payment_is_one_may_over_the_search_and_the_rest`); no scenario: the two real cards with the shape need a base size read from the cards found and a skipped draw step, neither built |
| 118.13 | Pips payable in several ways (hybrid, Phyrexian) | `gx-front::lower::ability` (`FlexPip`) to `gx-compile::mech` (`flex_pips`); `gx-core::cost` pip split | `op` | follows; gx partial (open: 118.13c); the title's own part follows: `gx-front::lower::ability` to `gx-compile::mech`; scenarios a-hybrid-or-phyrexian-symbol-can-be-paid-in-more-than-one-way |
| 118.13a | Split chosen while casting or activating | `gx-core::control::cast` stage 1 (601.2b); scenario `a-hybrid-symbol-is-split-while-casting`, mutant `FlexChoiceIgnored` | `decision` | follows; gx follows: `gx-compile::mech` (`flex_pips`) to `gx-core::control::cast::flex` |
| 118.13b | Split chosen at payment for resolution costs | `gx-compile::routine::pay` (`entry`: `FLEX_PIP` legs); `gx-core::exec::pay` (`begin`: the cost-only frame starts at `ANNOUNCE`), mutant `PayHybridUnasked` | `decision` | follows; gx follows: scenario a-hybrid-symbol-of-a-resolution-cost-is-chosen-just-before-paying |
| 118.13c | Split chosen for special-action costs | `gx-core::legal` special action frame | `decision` | follows; gx follows: scenario a-hybrid-symbol-of-a-special-action-is-chosen-just-before-paying (a disguised permanent turned face up) |
| 118.14 | "Mana of any type can be spent" | `gx-core::mana` accept mask widened to all six | `check` | unknown: not reached; gx not-impl: no "mana of any type can be spent" permission (`gx-core::control::admit` reads restriction classes only) |

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`manaToPay`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/cast_pricing.go) | follows 34 of 40, unknown 5 | 118.10 to 118.12 and 118.14 never reached. |
| Forge | [`CostAdjustment.adjust`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/cost/CostAdjustment.java#L173) | not established | Increases, reductions and offerings applied to a `ManaCostBeingPaid`; order against 118.7 not traced. |
| XMage | [`CardUtil.adjustCost`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/util/CardUtil.java#L335) | 118.7a, 118.7c, 118.7d correct | Coloured and colourless reductions apply to their own part first; with `convertToGeneric` (set by `reduceCost`) the remainder is counted against generic, which is 118.7c and 118.7d. |
| phase.rs | `casting_costs.rs` | not established | 26 citations of 40 ids; not read for this doc. |

## Scenarios

<details>
<summary>Scenarios that prove these rules</summary>

| Scenario | Proves |
|---|---|
| Reduce `{R}` on a spell costing `{1}{U}`: the generic is reduced | 118.7b, 118.7c |
| Alternative cost on a card with no mana cost makes it castable | 118.6a, 118.9 |
| One creature cannot pay two "sacrifice a creature" costs | 118.10 |
| An ability costing {C} and one energy, whose only {C} is an energy land the "tapped for mana" artifact would hear, is not offered with one counter (its own takes it) and is offered with two | 118.10, 107.14 |
| "Unless its controller pays `{2}`": the payer may tap lands | 118.12a, 118.2 |
| "Unless its controller pays {1} for each card in your hand" counts the hand as the spell resolves: a card cast in response is not counted, an empty hand is a price of zero that is still asked, and a price out of reach is not asked | 118.12a, 118.5, 608.2h |
| "Sacrifice this unless you pay two energy" asks a payer holding two or more, takes the counters and keeps the creature; with fewer it asks nothing and the creature is sacrificed | 118.12a, 107.14 |
| "You may sacrifice another creature. If you do, [counters] equal to its power" reads the power with its counters, as it last was; a creature exiled instead of dying was given up all the same | 118.12, 608.2h |
| "Pay two energy. If you can't, return this" with one counter returns it and gives one; with two the payment is made without a question | 118.12, 107.14 |
| Mana of any type pays a `{G}` pip with a blue unit | 118.14 |
| "You may tap any number of untapped Pups" as a trigger resolves taps the ones the controller says yes to, counts them, never offers a tapped one and offers a summoning-sick one (`scenarios/701/tap-any-number-then-gain-by-the-number-tapped.scn`); tapping none binds zero (`scenarios/118/tapping-none-of-them-binds-zero.scn`) | 118.12, 701.26a, 608.2c |

</details>
