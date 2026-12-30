# CR 107 to 108 Numbers and symbols, cards

Numbers are integers in fixed-width store fields; symbols are compiled once into
program tables (mana symbols to cost cells, chapter and level symbols to
abilities), so exec never parses a symbol. X is a register: chosen in the `Cast`
or `Activate` frame, held on the stack object as `cast_x` (a mana ability never
becomes one, so it holds X in its activation frame's cost plan, CR 605.3b),
carried to the permanent by the zone move's carry table, and 0 anywhere else.
Ownership and control are slot fields. Mechanisms:
[IR, program and filters](../hld/02-ir-program-filters.md),
[casting and resolving](../hld/05-cast-resolve.md),
[store, identity and zones](../hld/01-store-identity-zones.md).
Terms: [glossary](../glossary.md).

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 107 | Group title | none | `definition` | none |
| 107.1-107.1b | Integers only; no negatives in choices; a computed number (`Expr`: product, sum, difference, quotient rounded as stated, greatest or total of a characteristic, count of players, life total) is integer arithmetic, a quotient rounds down unless the text says up (107.1a, `scenarios/107/x-is-zero-off-the-stack-and-chosen-on-cast.scn`, `QuotientRoundsUp`) and a negative result in an amount is 0 (107.1b) | `gx-state::store` integer fields; `gx-ir::arith`, `gx-front::lower::arith`, `gx-compile::routine::arith` (`MUL`, `ADD`, `SUB` then `MAX #0`, `DIV`, `DIV_UP`) | `table` | follows; gx follows |
| 107.1c | "Any number" may be a positive number or zero | `gx-core::control::choose` the per-candidate yes or no choice, so declining every candidate is zero; producer `gx-front::lower::tokens` (proliferate: "choose any number of permanents and players") then `gx-compile::routine::proliferate` | `frame` | follows; gx follows: `gx-front::lower::tokens` lowers proliferate and `gx-core::control::choose` takes one or none of the candidates; scenarios `any-number-may-be-a-positive-number-or-zero` |
| 107.2 | A number that can't be determined is 0 | `gx-core::exec` value ops yield 0 on an unresolvable operand (scenario `a-number-that-cannot-be-determined-is-zero`, engine point `UndeterminedCountIsOne`, `rules_scn_107_115b`); a division the routine cannot take (divisor 0) gives 0 by the guard `gx-compile::routine::arith` emits (`EQ`, `JUMP_IF`), never a `DivideByZero` stall; an empty set's greatest or total is 0 | `op` | unknown: not reached; gx follows (1 scn) |
| 107.3-107.3e | X: announced while casting or activating, in costs and special-action costs | `gx-core::control::cast`, `control::activate` X decision (601.2b; `scenarios/107/x-is-zero-off-the-stack-and-chosen-on-cast.scn`, `XAnnouncementReadAsZero`); a filter compare against X ("target creature with power X or less", a search for mana value X or less) is a `gx_prog::filter::cmp::X` atom reading `FilterCx::x`, filled from the stack object's `cast_x` by `gx-core::target` and from `ctx.x` by the routine ops; before the announcement such an atom holds (`X_UNANNOUNCED`) (`scenarios/107/a-target-filter-reads-the-announced-x.scn`, `XReadAsZero`) | `frame` | follows; a cast trigger keeps the X of the spell it is about, taken as the spell is cast (107.3e; `Expr::CastSpellX`, `this::SPELL_X`; `scenarios/107/a-real-copied-cast-trigger-keeps-its-x.scn`); an X that the text defines is that number (107.3c; `scenarios/702/a-real-exile-until-as-many-permanent-cards-as-the-creature-mutated-puts-them.scn`); gx partial: no scenario cites 107.3d |
| 107.3f | X defined by the text | `gx-compile::routine` value expression; "tap X untapped" chosen as it resolves (`gx-compile::routine::m1z_9`): scenario `x-in-resolving-text-is-chosen-as-it-resolves`, mutant `ChosenXNotCounted` (`cr_compile_d`) | `compile` | follows; gx follows |
| 107.3g | X is 0 for a card not on the stack | `gx-view::chars` mana value | `view` | follows; gx follows |
| 107.3h | Paying a mana cost with X as an effect directs | `gx-core::cost` | `op` | follows; gx not-impl: no scenario cites it |
| 107.3i-107.3j | Every X on an object is the same; a granted ability's X is its own or 0 | `gx-compile::routine` X register per ability (`scenarios/107/x-is-zero-off-the-stack-and-chosen-on-cast.scn`, `XReadsZero`) | `compile` | follows; gx partial: no scenario cites 107.3j |
| 107.3k | X in an activation cost | `gx-core::control::activate`: the cost's `{X}` symbols are one `leg::X_MANA`, X announced at stage 10 before any hybrid symbol (0 to the largest the activator can pay), written as the ability's `cast_x` and added once per symbol to the locked total (`gx-core::control::activate::xcost`; `scenarios/107/x-in-an-activated-cost-is-announced-and-paid.scn`, `ActivatedXDropped`); a mana ability's `{X}` refuses `engine:activated X` | `frame` | follows; gx follows |
| 107.3m-107.3n | Enters and delayed triggers read the X that was paid | `gx-state::zone` carry table keeps `cast_x`; delayed trigger record copies it | `event` | follows; gx partial: no scenario cites 107.3n |
| 107.3p | Y follows X | `gx-compile::routine` | `compile` | follows; gx not-impl: no scenario cites it |
| 107.4-107.4d | Mana symbols, generic, colourless, zero | `gx-prog::table` cost cells; the title 107.4 is cited by scenario `mana-symbols-are-paid-by-their-own-kind-of-mana`, killed by `AnyManaPaysColour`, `ColourNotGeneric` and `ColourPaysColourless` (`cr_1a`); the title stays partial while 107.4g has no scenario | `table` | follows; gx partial (107.4 partial) |
| 107.4e-107.4h | Hybrid, Phyrexian, {H}, snow | `gx-core::mana` payment alternatives; in a spell's cost the `Cast` frame's announcement (`gx-core::control::cast::flex`), in an activated cost one `leg::FLEX_PIP` per symbol announced at the `Activate` frame's stage 10 and added to the locked total, a life option paid in the cost stage (`gx-core::control::activate::flex`, CR 602.2b; `scenarios/107/a-hybrid-or-phyrexian-symbol-in-an-activated-cost-is-announced.scn`, `FlexSymbolDropped`); an option is offered only while some assignment of the symbols after it, with the announced X and the rest of the cost, pays (CR 601.2h; `scenarios/107/a-hybrid-option-the-rest-cannot-pay-is-not-offered.scn`, `HybridSymbolOneColour`), the `Cast` frame's own announcement offers an option only while some assignment of the symbols after it, with the announced X and the rest of the cost, pays (`scenarios/107/a-hybrid-option-the-pool-cannot-pay-is-not-announced-for-a-spell.scn`, `CastFlexOptionUnfiltered`); a real card table serves its cards' symbols (`gx-bench::real` `Program::flex_pips`), so a spell costing only a hybrid symbol is not listed without mana (`scenarios/107/a-real-spell-costing-only-a-hybrid-symbol-needs-that-mana.scn`, `RealFlexPipsUnread`); a cost paid in place of the mana cost (flashback, evoke, warp, mayhem, sneak) has the symbols of its casting record announced instead (`gx-core::control::cast::flex::symbols`; `scenarios/702/a-real-evoke-cost-of-two-hybrid-symbols-is-paid-with-one-mana-of-each-colour-9e3303aa.scn`, `OtherCostSymbolsUnread`); a mana ability's or a special action's symbols are refused by name (`engine:flex pip in ability cost`); a snow pip `{S}` takes only snow mana (`gx-core::mana::accepts`, CR 107.4h; `scenarios/107/a-snow-symbol-needs-mana-from-a-snow-source.scn`, `AnyManaPaysSnow`) | `op` | follows; gx partial: no scenario cites 107.4g |
| 107.5 | Tap symbol | `gx-core::cost`; a creature taken this turn cannot pay `{T}` and a permanent tapped by its cost cannot pay it again (`scenarios/107/a-creature-taken-this-turn-cannot-pay-tap.scn`, `TappedTapsAgain`, `SicknessIgnored`) | `op` | follows; gx follows |
| 107.6 | Untap symbol: `{Q}` untaps the source as a cost | `gx-compile::layout::parts` `untap_leg` (`spell_legs::UNTAP_SELF`; refused with `{T}` or in a mana ability); `gx-core::control::activate::costs::untap` (payable only while tapped and, for a creature, not summoning sick (302.6), paid through an `Untap` event; `scenarios/107/an-untap-cost-needs-a-tapped-source.scn`, `UntapCostDropped`; `{Q}` is offered again only once a `{T}` cost has tapped the source: `scenarios/107/an-untap-cost-is-paid-again-only-after-the-source-taps.scn`) | `op` | follows; gx follows (2 scn) |
| 107.7 | Loyalty symbols | `gx-core::cost`; scenario `a-loyalty-symbol-adds-removes-or-leaves-loyalty-counters`, mutant `LoyaltyCostDropped` (`cr_60`) | `op` | follows; gx follows |
| 107.8-107.8b | Level symbols | `gx-compile::keyword` level-up statics | `compile` | unknown: not in pools; gx not-impl: no scenario cites them |
| 107.9-107.10 | Tombstone and type icons (no rules meaning) | none | `definition` | unknown |
| 107.11-107.12 | Planeswalker and chaos die faces | `gx-state::rng` planar die | `op` | unknown |
| 107.13 | Colour indicator | `gx-prog::card` face colour | `table` | unknown; gx partial: the engine colours a face by its indicator (scenario `a-colour-indicator-gives-its-colour`); the card front end refuses a printed indicator `ColorIndicator` (`gx-front::lower` `characteristics`) |
| 107.14 | Energy symbol | `gx-state::store` seat energy count; getting energy is a seat-counter placement (`Effect::PutPlayerCounters` of `Counter::Energy`, lowered by `gx-front::lower::keyword_act`, compiled by `gx-compile::routine::counter::add_player_counters`, so a counter replacement sees it, CR 122.1; scenarios `a-real-card-gains-the-energy-it-names`, `a-doubler-sees-the-energy-a-player-gets`, `a-real-counterspell-gives-energy-for-the-mana-value-it-countered`, engine point `EnergyGainIsOne`); paying it as an activated cost is `CostPart::PayEnergy`, compiled to `spell_legs::PAY_ENERGY` (`gx-compile::layout::parts::legs`) and paid in the cost stage by one `RemoveCounters` row (`gx-core::control::activate::costs::energy`); several legs sum, a payer holding less is not offered the ability (scenarios `a-real-energy-cost-takes-the-energy-it-names`, `an-energy-cost-is-not-offered-without-the-energy`, `a-real-land-pays-energy-for-mana-of-any-colour`, `an-energy-land-is-the-only-source-of-a-spells-colour`, `two-energy-lands-with-one-energy-make-one-mana`, `two-energy-lands-with-two-energy-make-two-mana`, `an-energy-ability-leaves-the-energy-its-own-mana-needs`, `an-energy-ability-is-offered-with-the-energy-its-own-mana-needs` (the potential counts an energy-cost mana ability against one energy budget beside the life budget, and an ability's own energy is taken from that budget before its mana is counted, `gx-core::control::activate::potential::energy`, `afford`), engine points `ManaEnergyBudgetIgnored`, `AbilityEnergyNotReserved`, `EnergyCostOfferedShort`, `EnergyCostTakesOne`, `EnergyCostPaysNothing`); undo returns the counters (`gx-view` `rollback_catalogue`, `gx-core` `fx8_costs`). Paid as an instruction resolves, the same leg is in the payment's entry (`gx-compile::routine::pay`, `Effect::Pay`, `Effect::PayMust`, "unless you pay" as `Cond::Paid` negated) and is taken by the same `gx-core` code (scenarios `a-real-optional-energy-payment-takes-what-it-names`, `an-optional-energy-payment-is-not-asked-without-the-energy`, `a-real-payment-of-any-amount-of-energy-deals-that-much`, `a-real-payment-of-any-amount-of-energy-feeds-its-reflexive-trigger`; engine test `gx-core` `energy_pay`, which also puts the counters back when the payment's mana cannot be made); "pay any amount of {E}" is `CostPart::PayEnergyAnyAmount`, one counter a unit of one number the payer picks from none up to the count held (`routine::pay_any`, bounded by `exec::pay` through `cost_only::energy_most`), which a later instruction reads as `Expr::Performed`, engine point `EnergyAnyPaysOne`, wrong compile `PayAnyPerformedIsFlag`; "pay one or more {E}" is `CostPart::PayEnergyOneOrMore`, the same pick from 1 with an answer of its own to decline (`routine::pay_any::PAY_SOME`; scenarios `a-real-payment-of-one-or-more-energy-offers-no-zero`, `a-real-payment-of-any-amount-of-energy-offers-zero`), wrong compile `EnergySomeIsAny`; "whenever you get energy" is `TriggerEvent::GetsEnergy`, compiled to `On::GetsEnergy` and keyed in `gx-view::trig_index` on the `AddCounters` row of the energy seat counter; the row is tested in `gx-core::trigger::program::energy` (a seat counter row names no object, so an object's counter of the same id is not heard; the counters one instruction gives are one occurrence; a payment is a removal and is never heard) (scenarios `a-real-creature-hears-the-energy-its-controller-gets`, `an-energy-cost-is-not-getting-energy`, `a-loyalty-counter-is-not-an-energy-counter`; engine point `EnergyTriggerHearsObjectCounter`; engine test `gx-core` `energy_trigger`, which also rolls the gain and its pending row back byte-equal); the walk that adds what "tapped for mana" triggers give takes an ability's own energy out of what an energy mana ability may spend too (scenario `an-energy-ability-leaves-the-energy-a-tap-trigger-would-count`, engine point `EnergyBonusNotReserved`); a replacement of the energy a player gets ("twice that many") is `Repl::GetEnergyTimes`, compiled to an `AddCounters` entry with the `repl_index::energy` qualifier (`gx-core::replace::qual` tests a seat counter row of the energy id, so another seat counter or an object's counter is not doubled) (scenarios `a-real-doubler-of-energy-doubles-only-the-energy-its-controller-gets`, `an-energy-doubler-does-not-double-an-opponents-energy`, engine point `EnergyReplHearsAnySeatCounter`); a player-action cost whose body pays any amount of {E} is `CostPart::PayEnergyAnyAmount` too, and "one or more {E}" never is (`gx-front::lower::pay`); "that much" of the energy gotten and "paid or lost energy this turn" are not lowered yet (#4986) | `table` | follows; gx follows |
| 107.15-107.15b | Saga chapter symbols | `gx-compile::keyword` chapter triggers | `compile` | follows; gx not-impl: no scenario cites them |
| 107.16-107.16a | Class level bars | `gx-compile::keyword` level abilities | `compile` | follows; gx follows (1 scn): `scenarios/107/a-class-ability-works-at-its-level-and-every-level-above.scn` |
| 107.17-107.17a | Ticket symbol and cost | `gx-core::cost` ticket counters in `SEAT_COUNTERS`; plan: [15](../hld/15-everything-in.md) | `deferred` | n/a |
| 107.18 | Pawprint modes | `gx-front::lower::modal` writes each mode as the copies its weight fits under the budget (`ModalWeighted`: `weights`, `same`); `gx-compile::layout::parts` fills `Row::mode_extra` and the budget; the mode stage sums the weights (`scenarios/700/a-budget-bounds-the-weights-of-the-chosen-modes.scn`, `scenarios/107/a-repeated-mode-is-offered-after-the-copy-before-it.scn`, `gx-front/tests/modes_weighted.rs`) | `compile` | follows; gx follows (no real card in the census pool yet) |
| 108 | Group title | none | `definition` | none |
| 108.1 | Oracle wording governs | `gx-front::ogram` | `front` | n/a |
| 108.2-108.2b | "Card" means a card; tokens are not cards | `gx-front::lower::filter` lowers the release's "not a token" test of "card"; `gx-compile::filter` card predicate (token status bit clear); gx follows 108.2b: scenario `a-token-is-not-a-card-for-card-text` against wrong compile `TokenFilterReadsSpell` | `compile` | partial: 108.2 follows (scenario `a-token-is-not-a-card-for-card-text`); 108.2a and 108.2b open |
| 108.3-108.3b | The owner of a card | `gx-state::store` slot `owner` | `table` | follows; gx partial (108.3 partial, 108.3b partial) |
| 108.4-108.4a | Cards without a controller; asking for one gives the owner | `gx-state::store` slot `controller` valid on battlefield and stack; reads fall back to `owner` | `table` | follows; gx follows (1 scn): `scenarios/108/a-card-off-the-battlefield-uses-its-owner-as-controller.scn` |
| 108.5 | Nontraditional cards start in the command zone | `gx-core::control::game` | `frame` | n/a |
| 108.6 | See section 2 | none | `definition` | n/a |

## Cards behind the open rows

Measured at 287dd6484 (`tools/cover/cover.py`, release faces-oracle-20261126100203-s240-g0.22.0-r4), by Oracle id, one count per card over its faces; the text patterns are approximate (107.3c's also catches every "where X is" tail). No name is kept here. A row with no compiled card has no real-card scenario.

<details>
<summary>Full numbers: cards behind 8 rows</summary>

| Subject | Cards | compiled | lowered | not lowered | not in the table |
|---|---|---|---|---|---|
| X defined by the text (107.3c) | 1337 | 504 | 41 | 642 | 150 |
| X in a special action's cost (107.3d) | 9 | 0 | 0 | 9 | 0 |
| reads another object's X (107.3e) | 4 | 0 | 0 | 4 | 0 |
| pays another object's mana cost (107.3h) | 20 | 0 | 0 | 17 | 3 |
| X in a granted ability (107.3j) | 4 | 1 | 0 | 3 | 0 |
| delayed trigger using the spell's X (107.3n) | 3 | 0 | 0 | 3 | 0 |
| Y (107.3p) | 14 | 1 | 0 | 9 | 4 |
| colourless Phyrexian symbol (107.4g) | 8 | 2 | 0 | 3 | 3 |

</details>

107.3n also needs a place for X in the delayed trigger's stored record, which is a stored field and needs the owner.

## How the reference engines do it

![CR 107 and 108: rule ids each engine's source names: gorge rows 60, phase.rs cites 33, XMage cites 13, Forge cites 4.](img/107-108-numbers-cards-1.svg)

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | coverage rows | follows 43 of 62, unknown 9, n/a the rest | X and mana symbols follow; level, tombstone, die and indicator ids never reached. |
| Forge | [`AbilityUtils` X](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/ability/AbilityUtils.java#L1633), [`GameEntity.addCounter`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameEntity.java#L338) | 107.3i, 107.3m and 107.1b correct; others not established | A copied ability on another card reads X as 0; an enters trigger reads the X paid for the spell unless the permanent is no longer linked to that cast. Adding zero or fewer counters does nothing. Its comment still cites 107.3k for the enters rule, which is 107.3m at this CR. |
| XMage | [`AbilityImpl.activate`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/AbilityImpl.java#L358) | 107.3a correct; others not established | X is announced before Phyrexian choices, in 601.2b order. |
| phase.rs | cites 33 ids | not established | No behaviour read for this doc. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 9 rows</summary>

| Scenario | Proves |
|---|---|
| A creature cast with X = 3 has mana value 3 on the stack and its base value with X = 0 in a graveyard | 107.3g |
| An enters trigger "with X +1/+1 counters" reads the X paid | 107.3m |
| A copy of an X creature made by another effect enters with X = 0 | 107.3i, 107.3m |
| "Put -2 +1/+1 counters": nothing happens | 107.1b |
| Paying a Phyrexian cost with 2 life | 107.4f |
| An activated cost's hybrid symbols are announced white or blue, and its Phyrexian symbol paid with 2 life | 107.4e, 107.4f |
| A hybrid option that leaves the rest of the cost unpayable is not offered, for either symbol or beside an announced X | 107.4e, 107.4f, 107.3k |
| A real spell costing only a hybrid symbol is not listed with no mana | 107.4e |
| A real two-colour filter land's hybrid cost is paid by either half, so a red source beside it pays a spell of two black | 107.4e, 601.2g |
| A spell's hybrid option the pool cannot pay is not announced | 107.4e |
| Red, green and green pay {1}{R}{G} but not {R}{R} or {1}{R}{C} | 107.4 |
| Each of the three loyalty symbols (+2, 0, -2) adds, leaves or removes loyalty counters as the ability is activated | 107.7 |
| X in an activated cost is announced from 0 to what can be paid, paid once per {X}, and read on resolution | 107.3k |
| A card the opponent controls on the battlefield returns to its owner's hand | 108.3, 108.4 |
| A real instant that says "you get two energy" puts two on its controller and no one else | 107.14 |
| Under a counter doubler the same gain is four | 107.14 |
| A real counterspell gives energy equal to the mana value of the spell it countered | 107.14 |
| A real artifact creature's "pay three energy" takes three of five, and is not offered with two left | 107.14 |
| An ability costing two energy is not offered with one counter and is offered with two | 107.14, 118.3, 602.2b |
| A real land's "tap, pay one energy: add one mana" takes the counter and adds the mana | 107.14, 605.3b |
| An ability that costs energy and coloured mana, whose only source of the colour is an energy land, is not offered with only its own energy, and is offered with the land's one more | 107.14, 118.10 |
| "You may pay two energy. If you do, ..." as a real trigger resolves asks, takes the two and does the rest; with one counter it asks nothing | 107.14, 118.12 |
| "Pay one or more energy. When you do, ..." puts the reflexive trigger with the amount paid; the amounts start at 1, and declining pays none and puts no trigger | 107.14, 118.12 |
| "Pay any amount of energy" is one pick from 0 up to the count held, and the damage that follows is the number paid | 107.14, 107.1c, 608.2c |
| A real creature that gets +2/+2 whenever its controller gets energy hears two counters once, and another player's copy of it hears nothing | 107.14, 603.2 |
| Paying energy as a cost is no getting of energy | 107.14, 603.2 |
| A loyalty counter put on a planeswalker is not an energy counter | 107.14, 122.1 |

</details>
