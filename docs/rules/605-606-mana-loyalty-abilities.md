# CR 605 Mana Abilities and CR 606 Loyalty Abilities

A mana ability is an `Activate` frame with the `no_stack` flag: it pays its cost
and runs its routine inside the frame, with no priority and no `Resolve` frame
(605.3b). Compile flags an ability as a mana ability from the IR (no target,
could add mana, not a loyalty ability, and neither its cost nor its effect moves
a card to or from a library), so the test is never made at run time. The library
test reads the ability's own cost and effect only: replacement effects from
other objects are ignored, its own self-replacement effects count (605.1a).

An ability that fails the test is an ordinary activated ability: it uses the
stack and is activated only with priority (602.2). Loyalty abilities are
activated abilities whose cost part is an `AddCounters` or `RemoveCounters` of
loyalty, with a once-per-turn filter on `ACT_LOG`. Mechanism: [casting,
activating and resolving](../hld/05-cast-resolve.md). Terms:
[glossary](../glossary.md).

## Mechanism

![Flow for CR 605 from ability in the IR to normal pending trigger: 13 boxes, coloured steps, decisions and stores.](img/605-606-mana-loyalty-abilities-1.svg)

A mana ability is activated with priority, in `Cast` stage 6, or by `PAY_COST`
during `Resolve`; its routine (`AddMana` and the rest) runs with no stack, and the
caller frame resumes with the same decision refreshed. A `Tap` for mana that matches
a triggered mana ability in `trig_index` (605.1b) runs it at once, with no stack
(605.4a).

| Facet | Read | Written |
|---|---|---|
| `CHARS_ABILITIES` mana-ability bit | `mana_potential`, `legal` | none |
| `TAPPED`, `POOL` | cost, `mana_potential` | `Tap`, `AddMana` |
| `COUNTERS` loyalty, `ACT_LOG` | loyalty filters 606.3, 606.6 | `AddCounters`, `RemoveCounters`, `Tally` (activation count) |

Compile sets the bit once per ability, with four tests over the IR:

![Flow for CR 605 from targets? to bit clear: 6 boxes, coloured steps, decisions and stores.](img/605-606-mana-loyalty-abilities-2.svg)

The library test walks the cost parts and the routine's ops for a `ZoneMove`
whose source or destination is a library (draw, mill, search, put on top or
bottom, a library card as a cost). Reveal, look and shuffle move no card, so
they do not clear the bit. Replacements in `repl_index` are never read: the bit
is a fact of the card definition, not of the board (605.1a, changed in the
[rules blog post of 2026-11-19](https://magic.wizards.com/en/news/feature/magic-rules-blog-mana-abilities)
and the [Hobbit update bulletin](https://magic.wizards.com/en/news/announcements/the-hobbit-update-bulletin)).

Cost per transition: a mana ability is a few ops and one `AddMana`; the caller
frame's decision re-reads `cast_cand` for one seat. No allocation.

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 605 | Group title | none | `definition` | none |
| 605.1 | Some activated and triggered abilities are mana abilities | `gx-compile::routine` mana-ability bit | `compile` | n/a |
| 605.1a | Activated mana ability criteria: no target, could add mana, not loyalty, and its own cost and effect move no card to or from a library; only self-replacement effects are considered | `gx-compile::routine` mana-ability bit from the IR, library test over the cost parts and routine ops; `gx-core::control::activate::potential::free` admits an "activate only if ..." leg, a restriction and not a payment (CR 602.5) | `compile` | follows: the library gate and its tests; gx follows |
| 605.1b | Triggered mana ability criteria: no target, triggers from the activation or resolution of a mana ability or from mana being added, and could add mana | `gx-compile::layout` refuses a `TriggerEvent::TappedForMana` row with a target, an intervening "if" or a routine that adds other than the one unit of the mana type it hears, and marks the row `this::FOR_MANA`; a trigger from a non-mana event that adds mana compiles as an ordinary trigger, never a mana ability (`crates/gx-compile/tests/trigger_adds_mana.rs`, M1R-1) | `compile` | follows: the tap-for-mana shape (a mana ability with `{T}` in its cost producing one colourless mana; `crates/gx-compile/tests/tapped_for_mana_trigger.rs`); a trigger on mana being added (`EventSpec::ManaAdded`) and a production of any other type refuse by kind; gx follows |
| 605.2 | Still a mana ability when it can produce nothing | the mana-ability bit is read from the routine's ops, never from the amount added (`gx_prog::spell::mana_bit`, `gx-core::control::activate` `no_stack`); scenario `an-undefined-mana-type-produces-nothing` (an `ADD_MANA` of zero still resolves at once, stack empty), killed by `ManaBitIgnored` | `compile` | partial: the bit is static and proven on a hand-built routine; no gx-front lowering is named as the producer for a real card whose mana ability can add nothing; gx not-impl |
| 605.3 | Activating a mana ability follows 602.2 with exceptions | `gx-core::control::activate` `no_stack` | `frame` | follows; gx follows (4 scn): `scenarios/605/a-mana-ability-leaves-priority-with-its-player.scn` |
| 605.3a | When a mana ability may be activated | `gx-core::legal` lists them at priority, in Cast stage 6, in Activate stage 9 (`control::pay`) and in resolution payments; `control::activate::potential` credits the arm a conditional ability's own predicate proves from the layer walk (`potential::branch::cond`, a `COUNT` over `chars` and the register arithmetic over it), the guaranteed minimum of both arms when no proof is possible, and nothing for an `ADD_MANA` inside a loop (`FOR_EACH_OBJ`, `FOR_EACH_SEAT`, `FOR_EACH_IN`: it may run zero times; `crates/gx-core/tests/loop_mana_potential.rs`, `crates/gx-core/tests/mana_potential_branch.rs`, `crates/gx-core/tests/conditional_mana_potential.rs`); a source of several any-colour abilities carries that proved arm at its amount (`potential::alts`, `crates/gx-core/tests/mana_potential_any_colour.rs`), past `mana::ALTS` keys, alternatives of one amount that share their key but for the type are one alternative of that amount in any one of those types (`mana::multi::ONE_TYPE`, each source picks its own type: `scenarios/605/a-proved-two-of-one-colour-arm-pays-any-one-colour.scn`, `scenarios/605/two-sources-of-two-of-one-colour-each-pick-their-own-colour.scn`), a source of one ability adding several units, each of any colour its controller picks, is that many flexible units of its restriction class (`potential::each`; `scenarios/106/two-mana-in-any-combination-pays-a-spell.scn`, `scenarios/106/two-mana-in-any-combination-pays-an-ability.scn`), two or three mana of different colours (`AddManaDifferent`) is that many units of disjoint colours, narrower than the source and counted in `mana_approx` (`potential::each::Distinct`; `scenarios/605/a-real-artifact-adds-two-mana-of-different-colours.scn`), and any other shape past them is a declared limit (counted in `mana_approx`: the unit count is exact, the colour is the first ability's); automatic payment (`control::cast::autopay`) follows the canonical set rule, takes a lone free `{T}` mana ability the window would pose alone (`autopay::lone`, #6519) and spends life or sacrifices a source only when the rest cannot pay (#6532); a free sacrifice outlet trades a creature that sacrifices itself for mana (`potential::legs::trade`, #6527) | `decision` | partial: window gated |
| 605.3b | No stack; resolves at once | `control::activate` `no_stack` runs the routine inline; a counted production ("add {G} for each Elf you control", `Effect::AddManaCounted`) reads its count then, in the routine that builds the `ADD_MANA` word (`scenarios/605/mana-added-for-each-object-follows-the-count.scn`, `CountedManaAddsOne`, `CountedManaAddsAtLeastOne`; `crates/gx-compile/tests/mana_counted.rs`); the mana potential credits such a source what it would add if it resolved now, the count walked back from the `ADD_MANA` register over the same `chars` the predicate proof reads (`potential::branch::merge_counted`, `branch::cond::counted_word`; `scenarios/605/a-real-counted-mana-source-pays-what-it-counts.scn`), so a cast it pays is listed; a counted number of mana of one colour chosen once (`AddManaCounted` of `Mana::Any`) is one ability per colour in a mana ability (`routine::mana_choices::any_colour`) and each is one alternative of the count's amount in the potential (`potential::alts::counted_const`), so three of one colour pay a three-white spell and not a two-white-one-blue one (`scenarios/605/a-counted-mana-of-one-chosen-colour-pays-each-colour.scn`, `CountedColourFirstOnly`); anywhere else the colour is chosen as the effect resolves (`routine::mana::counted_pick`; `scenarios/106/a-counted-mana-of-one-colour-is-chosen-as-a-trigger-resolves.scn`); a colour chosen for each unit is `AddManaCountedEach` (a loop, `routine::mana::each`; a mana ability refuses it `engine:counted pick in a mana ability`, since its run keeps no register across a pick), a choice among fewer than five once for the count still refuses `shape:mana counted choice`; automatic payment's mechanical rule never activates it (a register amount), so it pays from the mana window or the pool; a mana ability has no stack object, so `ctx.x` reads the activation frame's cost plan `x`, where a cost that sacrifices a permanent for its power records it (`costs::power_x`, CR 400.7j) | `frame` | follows; gx follows |
| 605.3c | Not again until it has resolved | `control::activate` active bit on the ability instance | `check` | follows; gx n/a: `scenarios/unobservable.txt` (D-PB3) |
| 605.4 | Triggered mana abilities follow trigger rules with exceptions | `gx-core::trigger` mana-trigger bit | `index` | follows; gx follows (5 scn): `scenarios/605/a-real-aura-adds-one-mana-of-any-colour-the-tapper-chooses.scn` |
| 605.4a | Triggered mana ability resolves at once after its event | `gx-core::control::activate::mana_trigger` runs each hearing row's routine (`hears`, shared with the mana potential) inside the activating `Activate` frame, before the payment it serves continues, and the `Tap` event never pends it (`crates/gx-core/src/trigger/program.rs`) | `index` | follows: the tap-for-mana shape; a replacement on the mana it adds needs a frame this at-once path has no state for and stalls counted rather than dropping a unit; gx follows |
| 605.5 | Other abilities and spells are not mana abilities; an ability that adds mana but moves a library card is one of them | `gx-compile::routine` bit cleared, and a trigger whose routine adds mana is compiled as an ordinary trigger rather than refused (`crates/gx-compile/tests/trigger_adds_mana.rs`, `crates/gx-bench/tests/real_trigger_mana.rs`, M1R-1) | `compile` | follows; gx partial (605.5 partial) |
| 605.5a | An ability with a target is not a mana ability | `gx-compile::routine` targets clear the bit; a triggered ability that adds mana without a target is no mana ability either, so it compiles as an ordinary trigger (`crates/gx-compile/tests/trigger_adds_mana.rs`, cited here for contrast, M1R-1) | `compile` | follows; gx partial (605.5a partial) |
| 605.5b | A spell is never a mana ability | `gx-compile::routine` | `compile` | follows; gx follows |
| 606 | Group title | none | `definition` | none |
| 606.1 | Loyalty abilities are activated abilities | `gx-ir::ability` loyalty kind; an effect that bars every activation of an object (`Rule::CantActivate`, lowered by `gx-front::lower::rule` from `Prohibit` of `Activate` with the unrestricted filter, CR 602.5) bars its loyalty and mana abilities too (`scenarios/606/a-real-aura-bars-activating-the-enchanted-creatures-abilities.scn`, mutant `ActivateBanIgnored`) | `definition` | n/a |
| 606.2 | A loyalty symbol in the cost makes a loyalty ability | `gx-core::control::activate` loyalty legs (`LOYALTY_ADD`, `LOYALTY_REMOVE`, `LOYALTY_REMOVE_X`); real cards: `gx-front::lower::lanes::m1p_loyalty` lowers the cost to `CostPart::Loyalty` or `CostPart::LoyaltyX`, `gx-compile::routine::m1p_loyalty` emits the leg (`scenarios/606/a-real-planeswalker-pays-plus-and-minus-loyalty-costs.scn`, `scenarios/606/a-real-planeswalker-pays-minus-x-loyalty.scn`) | `compile` | follows; gx follows |
| 606.3 | Main phase, empty stack, once per turn per permanent | `gx-core::control::activate` sorcery timing plus per-permanent turn mark in `links`; real cards carry it on the compiled loyalty leg (`scenarios/606/a-real-planeswalker-activates-one-loyalty-ability-per-turn.scn`); the mark is per permanent, not per controller (`scenarios/606/each-planeswalker-has-its-own-loyalty-activation-each-turn.scn`, mutant `LoyaltyMarkPerController`) | `filter` | follows; gx follows |
| 606.4 | The cost adds or removes loyalty counters | `gx-core::control::activate` loyalty counter cost (`AddCounters`, `RemoveCounters`); a `-X` cost removes the announced X (`gx-core::control::activate::xcost`, `spell_legs::LOYALTY_REMOVE_X`); real cards through `gx-compile::routine::m1p_loyalty` (`scenarios/606/a-real-planeswalker-pays-plus-and-minus-loyalty-costs.scn`, wrong compile `LoyaltyMinusAdds`; `scenarios/606/a-real-planeswalker-pays-minus-x-loyalty.scn`) | `op` | follows; gx follows |
| 606.5 | Several loyalty counter costs in one total cost combine into one | `gx-core::control::activate::costs` sums the `LOYALTY_REMOVE` legs for the payability check, but no card or effect in the engine adds a second loyalty cost to a loyalty ability, so no scenario shows the combination and no wrong engine can fail one; missing: a static effect that adds a loyalty cost (CR 606.5 example shape) in `gx-front` and `gx-compile`, then a four-seat scenario. Id added to the pin by #4806 (the reader skipped a number with no full stop) | `op` | not-impl; gx not-impl |
| 606.6 | A negative cost needs enough loyalty counters | `gx-core::control::activate` loyalty counter payability check; a `-X` cost's announcement offers X up to the counters (`gx-core::control::activate::xcost::loyalty_cap`); real cards: `scenarios/606/a-real-planeswalker-cannot-pay-more-loyalty-than-it-has.scn`, `scenarios/606/a-real-planeswalker-pays-minus-x-loyalty.scn` (engine point `LoyaltyXUncapped`) | `check` | follows; gx follows |

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | coverage rows for 605 and 606; [`IsManaAbilitySA`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/cards/ability_class.go#L47), [`movesLibraryCard`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/cards/ability_class.go#L74) | 605 partial: 10 follows, 2 partial; 605.1a correct; 606 follows | 605.1a: the library-move gate is a script-shape check with tests for the moving carriers; 605.1b: only the tap-for-mana shape, no triggered mana abilities; 605.3a: the window is gated (see 601.2g). |
| Forge | `PlaySpellAbility.playSpellAbilityNoStack`; [`LibraryMovementCostVisitor`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/cost/LibraryMovementCostVisitor.java#L27), [`movesCardToOrFromLibrary`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/ability/SpellAbilityEffect.java#L56) | 605.1a correct; rest not established | A no-stack entry exists ([L574](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/player/PlaySpellAbility.java#L574)); not traced for mana abilities. 605.1a: a cost visitor and a per-effect override answer the library question from the script, ignoring the board. |
| XMage | [`AbilityImpl.activate`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/AbilityImpl.java#L452) | 605.3b partial | An activated mana ability pays its costs inside `activate` and is resolved without the stack; triggered mana is simulated separately in `ManaOptions` for affordability. 605.1a: not established; [`ActivatedManaAbilityImpl`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/mana/ActivatedManaAbilityImpl.java#L139) has no library test, only an undo flag for abilities that reveal library cards. |
| phase.rs | `game/mana_abilities.rs` | not established | 9 citations of 605, 5 of 606. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 9 rows</summary>

| Scenario | Proves |
|---|---|
| An artifact's "whenever you tap a permanent for {C}, add an additional {C}": the extra {C} arrives at once, with nothing on the stack, and a tap for {G} or an opponent's tap adds nothing | 605.1b, 605.4a |
| Two such permanents each add their {C} for one tap (`two-tapped-for-mana-triggers-each-add-mana`) | 603.2, 605.4a |
| The same artifact in a payment: one {C} land alone pays a {2} spell, its tap adding two mana before the payment continues | 605.1b, 605.4a |
| The mana potential counts what a "tapped for mana" trigger adds beside a source whose own amount is counted from the board: once for the tap, whatever the amount, and not for an amount of none (`a-real-counted-source-with-an-extra-mana-trigger-pays-for-a-spell`, `a-real-counted-source-gets-one-extra-mana-however-much-it-makes`, `a-real-land-that-counts-creatures-gets-the-mana-of-its-aura`; controls `a-real-counted-source-alone-makes-only-its-count`, `a-real-counted-source-that-makes-no-mana-triggers-no-extra-mana`) | 605.3b, 605.4a, 601.2g |
| A mana ability with a target is put on the stack | 605.5a |
| An invented artifact whose mana ability sacrifices another creature adds mana equal to its power: the value the cost takes rides the activation frame, and the mana arrives before anyone gets priority | 400.7j, 605.3b |
| Planned: an invented artifact with "tap: add one mana of any colour, then mill a card" is activated only with priority and goes on the stack; it is not offered in `Cast` stage 6 and `mana_potential` does not count it | 605.1a, 605.5 |
| Planned: an invented artifact with "tap: add one mana; return a card from your graveyard to your hand" stays a mana ability when an opponent's invented replacement sends such cards to the top of the library instead: other objects' replacements are not read | 605.1a |
| A land that cannot produce mana now is still a mana ability (no priority after it) | 605.2 |
| Planeswalker with 2 loyalty cannot activate a minus-3 ability | 606.6 |
| Loyalty ability, then the permanent's second loyalty ability the same turn: not offered | 606.3 |

</details>
