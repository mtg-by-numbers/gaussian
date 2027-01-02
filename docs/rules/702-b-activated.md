# CR 702 (activated group) Activated Keyword Templates

Nine keywords are activated abilities, or rules attached to the activated
ability printed after them. Each compiles to an ordinary activated ability
template run by the `Activate` frame (cost legs, timing, routine) or to an
activation restriction or reduction that `gx-core::legal` and
`gx-core::cost` read. The power-sum cost of crew and saddle is one object
leg kind, shared. Design: [casting and resolving](../hld/05-cast-resolve.md)
(602 activation), [layers](../hld/06-layers.md). Terms:
[glossary](../glossary.md).

## Mechanism

![Flow for CR 702 from keyword in IR to Activate frame: 9 boxes, coloured steps, decisions and stores.](img/702-b-activated-1.svg)

**Power-sum leg.** The leg asks for untapped creatures you control other
than the source with total power at least N. The activator picks the subset
(CR 702.122a "any number"), so `cast_cand` tests it with one sum over the
candidate set's *positive* powers: a negative power is left out of the
subset, which keeps the sum monotone (if the positives fall short, no subset
meets it). The `Choose` frame then takes a subset, and its running total is
signed (a negative pick lowers it); `DONE` is offered once that total
reaches N. A creature that can't crew, or that a replacement keeps untapped,
is filtered out of the candidate set. The creatures tapped are one set whose
total is N or more, so a pick is listed only while that stays reachable
after it: the running total, the pick's power and every other candidate's
positive power sum to N or more. A creature of power 0 or more is always
listed; one of negative power only while the total has that much to spare;
and the leg ends, paid, when the total is reached and no listed pick is
left. Without the rule a 3/3 beside a -1/2 offered the -1/2 after the 3/3
had paid a crew 3: tapping it left the total at 2, the activation rolled
back (CR 734.1), and the priority decision it started from was posed again
over the same store.

| Facet | Read | Written |
|---|---|---|
| `TAPPED`, `CHARS_PT`, `CONTROLLER` of candidates | yes, by the power-sum leg | `Tap` on payment |
| `ACT_LOG`, `HISTORY` (attacked, entered this turn) | yes, by boast, exhaust and power-up | `PushAbility` |
| `COUNTERS` (charge) | yes, by station bands | station's routine |
| `ATTACH`, `DESIGNATION` (saddled) | yes | reconfigure, saddle |

Cost per transition: a power-sum test is one pass over the seat's untapped
creatures, refreshed when `TAPPED` or `CHARS_PT` is dirty. No allocation.

## Keywords

<details>
<summary>Full numbers: keywords, 9 rows</summary>

| Keyword | Expands to (`gx-compile::keyword`) | Core topic | Forge `Keyword` | XMage class |
|---|---|---|---|---|
| Outlast (702.107) | activated: cost [cost] + {T}, sorcery timing; effect: one +1/+1 counter | [05 casting](../hld/05-cast-resolve.md) | [`OUTLAST`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L137) | [`OutlastAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/OutlastAbility.java) |
| Crew (702.122) | activated: cost tap other untapped creatures with total power N or more (an object leg with a power sum); effect: layer 4 artifact creature until end of turn; events `Act` (crewed), `Act` (became crewed) | [05 casting](../hld/05-cast-resolve.md), [06 layers](../hld/06-layers.md) | [`CREW`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L44) | [`CrewAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/CrewAbility.java) |
| Boast (702.142) | activation restriction on the following ability: only if this creature attacked this turn, once each turn; event `Act` (boasted) | [05 casting](../hld/05-cast-resolve.md) | none by name | [`BoastAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/BoastAbility.java) |
| Reconfigure (702.151) | two activated abilities, sorcery timing: attach to another creature you control, unattach; a layer 4 static: not a creature while attached | [05 casting](../hld/05-cast-resolve.md), [06 layers](../hld/06-layers.md) | [`RECONFIGURE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L159) | [`ReconfigureAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/ReconfigureAbility.java) |
| Craft (702.167) | activated: cost [cost] + exile this permanent + exile the materials (battlefield or graveyard), sorcery timing; effect: return it transformed; a linked-ability record to the exiled materials | [05 casting](../hld/05-cast-resolve.md), [11 copies and faces](../hld/11-copy-faces.md) | [`CRAFT`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L43) | [`CraftAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/CraftAbility.java) |
| Saddle (702.171) | activated: cost tap other untapped creatures with total power N or more, sorcery timing; effect: `Designate` saddled until end of turn | [05 casting](../hld/05-cast-resolve.md) | [`SADDLE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L167) | [`SaddleAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/SaddleAbility.java) |
| Exhaust (702.177) | activation restriction on the following ability: once per object (`ACT_LOG` without a turn reset) | [05 casting](../hld/05-cast-resolve.md) | none by name | [`ExhaustAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/ExhaustAbility.java) |
| Station (702.184) | activated: cost tap another untapped creature you control, sorcery timing; effect: charge counters equal to its power; station symbols are statics gated on the charge count | [05 casting](../hld/05-cast-resolve.md), [11 copies and faces](../hld/11-copy-faces.md) | [`STATION`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L184) | [`StationAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/StationAbility.java) |
| Power-up (702.193) | cost reduction on the following ability while the permanent entered this turn: its mana cost, by type | [05 casting](../hld/05-cast-resolve.md) | none by name | [`PowerUpAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/PowerUpAbility.java) |

</details>

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 702.107 | Outlast: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx follows (outlast-puts-a-counter-at-sorcery-speed) |
| 702.107a | Outlast: [cost], {T}: a +1/+1 counter, sorcery timing | `gx-core::control::activate` activated ability | `frame` | follows; gx follows (1 scn) |
| 702.122 | Crew: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx unbuilt |
| 702.122a | Crew N: tap other creatures with total power N; becomes an artifact creature | `gx-front::lower::ability::tapcost` lowers the cost (a `Constrained` total-power tap) to `CostPart::TapPower`, `gx-compile::layout::parts` compiles it to `leg::TAP_POWER`, and `gx-core::control::activate::costs::tap` pays it: any number of untapped creatures other than the source, some subset whose total power is N or more, `DONE` once a signed running total reaches it, and a pick listed only while some set of the creatures still untapped brings the total to N after it, so a negative power is never tapped into a total that falls short (CR 107.1b; `crates/gx-core/tests/tap_legs.rs`); crew is an ordinary activated ability (`ActivationOrigin::Crew`), and its body is the type-adding continuous effect (CR 613.1d); "crews Vehicles as though its power were 2 greater" is `Rule::CrewBonus`, player rule kind `TAPS_AS` with `GREATER`, which `player_rules::tapped_power` adds to that creature's power in the same total, for a Vehicle only (CR 609.4) (`scenarios/702/a-real-pilot-token-crews-as-though-its-power-were-two-greater.scn`, mutant `CrewBonusIgnored`) | `frame` | follows; gx follows (4 scn); "using its toughness" is the same kind without `GREATER` (`scenarios/702/a-real-creature-crews-with-its-toughness-and-saddles-with-its-power.scn`) |
| 702.122b-702.122c | Crew: "crews" and "crewed by" | `gx-core::control::activate::costs::power` notes each creature tapped as a `CREWED` link row (one for each pair, per turn), read by the `CREWED` filter atom (`gx-core::facts`); an ability that hears it: one `Act` for each creature in the batch of the taps (`gx-core::act::acts_on`) | `event` | follows; gx follows (9 scn): `scenarios/702/two-real-creatures-that-crew-together-each-trigger.scn`, `scenarios/702/a-real-vehicle-attacks-and-a-creature-of-any-of-its-crews-returns.scn`, `scenarios/702/a-real-vehicle-exiles-its-crew-until-the-end-step.scn`, `scenarios/702/a-real-creature-that-left-and-came-back-did-not-crew.scn`, `scenarios/702/a-real-creature-pays-for-a-combat-only-when-a-vehicle-it-crewed-attacks.scn`, `scenarios/702/a-real-mount-is-saddled-then-a-crewed-vehicle-and-tells-the-two-apart.scn`, `scenarios/702/a-real-copy-of-a-crewed-vehicle-was-crewed-by-nobody.scn`, `scenarios/702/a-real-cost-of-total-power-that-is-not-crew-crews-nothing.scn`, `scenarios/702/a-real-cost-of-total-power-that-is-not-crew-takes-no-crewing-bonus.scn` |
| 702.122d | Crew: "can't crew Vehicles" | object leg filter excludes that restriction bit | `filter` | follows; gx unbuilt |
| 702.122e | Crew: "becomes crewed" means a crew ability resolves | `gx-front` ends a crew ability's body with `KeywordAct::BecomeCrewed`, `gx-compile::routine::keyword_act` emits `DESIGNATE obj, OBJ_CREWED`, `gx-core::exec::status` stages `Act(CREWED)` and `TriggerEvent::Crewed` (`On::Crewed`) hears it (`scenarios/702/a-real-vehicle-becomes-crewed-when-its-crew-ability-resolves.scn`, mutant `CrewedNotHeard`) | `event` | follows; gx follows (1 scn) |
| 702.142 | Boast: group title | `gx-front::lower::ability` lowers `ActivatedKeyword::Boast` into `ActCond::Boast` + `once_each_turn` (`gx-compile::layout::parts::act_cond`, `gx-core::control::activate::costs`) | `compile` | follows; gx partial (702.142b, what "boasts" means, is unbuilt; 702.142a follows, a-real-boast-creature-activates-only-after-attacking-once-per-turn) |
| 702.142a | Boast: activate only if it attacked this turn and only once each turn | `gx-front::lower::ability::limits` lowers `keyword: "Boast"` (`once_each_turn: true`, `once: false`, `sorcery: false`, `activators: null`, `condition: null`, `modifiers: []`) to `ActCond::Boast` + `once_each_turn`; `gx-compile::layout::parts::act_cond` compiles it to `leg::REQUIRES_CONTROL` with `leg::SOURCE_MATCHES \| leg::BOAST` over `Filter::AttackedThisTurn` alongside `leg::ONCE_PER_TURN`; `gx-core::control::activate::costs::requires` tests the source's `ATTACKED_THIS_TURN` fact (CR 508.6, 400.7, 514.2) and `costs` enforces once each turn (CR 602.5b); scenario `a-real-boast-creature-activates-only-after-attacking-once-per-turn`, mutants `BoastAttackGateDropped` (`cr_compile_kw2b`) and `OncePerTurnDropped` (`cr_60`) | `check` | follows; gx follows (1 scn) |
| 702.142b | Boast: "boasts" means activating a boast ability | `gx-state::event` `PushAbility` with the boast tag | `event` | follows; gx follows (1 scn): `scenarios/702/a-real-boast-cost-reduction-leaves-other-abilities-alone.scn` |
| 702.151 | Reconfigure: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx unbuilt |
| 702.151a | Reconfigure: attach or unattach, sorcery timing | `gx-core::control::activate` activated ability pair; `ATTACH_TO` op | `frame` | follows; gx follows (2 scn): `scenarios/702/a-real-reconfigure-equipment-attaches-and-is-not-a-creature-while-attached.scn` |
| 702.151b | Reconfigure: not a creature while attached | `gx-view::ce` layer 4 entry gated on `ATTACH` | `view` | follows; gx follows (1 scn): `scenarios/702/a-real-reconfigure-equipment-attaches-and-is-not-a-creature-while-attached.scn` |
| 702.167 | Craft: group title | `gx-compile::keyword` keyword row | `compile` | partial: craft with one, exactly N or "N or more" materials of one kind lowers (`gx-front::lower::lanes::craft`), any other material form refuses by shape; gx follows (3 scn): `scenarios/702/a-real-craft-exiles-itself-and-an-artifact-you-control-and-returns-transformed.scn` |
| 702.167a | Craft with materials: exile it and the materials, return it transformed | `gx-core::control::activate` activated ability with exile legs; `SetFace` (transform) on return; "while you're activating a craft ability" is `cond::CRAFTING`, read of the ability being activated (`gx-core::control::cause::crafting`; mutant `CraftingIsAnyActivation`) | `frame` | partial: the `CRAFT_EXILE` leg exiles the materials, the self-exile leg the source and the body returns the card transformed (`gx-core::control::activate::costs`); sorcery timing only; "N or more" is a number announced with the activation, no more than the mana leaves (`gx-core::control::activate::xcost`); gx follows (4 scn): `scenarios/702/a-real-craft-announces-no-more-dinosaurs-than-its-mana-leaves.scn`, `scenarios/702/a-real-craft-with-four-or-more-is-not-offered-with-three.scn`, `scenarios/702/a-real-craft-exiles-itself-and-an-artifact-you-control-and-returns-transformed.scn`, `scenarios/702/a-real-craft-is-not-offered-without-a-material-or-off-sorcery-timing.scn` |
| 702.167b | Craft: a type without "card" means a permanent or a card in the graveyard | `gx-compile::filter` material filter over two zones | `compile` | partial: `gx-compile::layout::parts::craft_leg` compiles one filter over the activator's battlefield and graveyard; gx follows (1 scn): `scenarios/702/a-real-craft-takes-its-material-from-your-graveyard.scn` |
| 702.167c | Craft: the exiled cards used to craft it | linked-ability record (`LinkSet`) of each material, tagged to what the source becomes in exile and carried with it as it returns (`gx-core::control::cast::cost_link`; `scenarios/702/a-real-golem-gains-the-mana-value-of-the-card-it-was-crafted-with-and-no-other.scn`) | `table` | partial: the back face counts the materials, adds up their power, reads their keywords or picks one at random; the mana by their colours is not built; gx follows (3 scn): `scenarios/702/a-real-dinosaur-has-the-power-of-all-that-was-exiled-to-craft-it.scn`, `scenarios/702/a-real-skeleton-has-the-size-and-the-keywords-of-what-was-exiled-to-craft-it.scn`, `scenarios/702/a-real-artifact-casts-one-of-the-spells-exiled-to-craft-it-at-random.scn` |
| 702.171 | Saddle: group title | `gx-compile::keyword` keyword row | `compile` | none; gx n/a: group title |
| 702.171a | Saddle N: tap other creatures with total power N, sorcery timing; saddled until end of turn | `gx-front::lower::ability::tapcost` (`CostPart::TapPower` with `saddle`), the `TAP_POWER_SADDLE` leg of `gx-core::control::activate::costs::power` | `frame` | follows; gx follows (3 scn): `scenarios/702/a-real-saddle-ability-is-offered-only-at-sorcery-timing.scn`, `scenarios/702/a-real-crewing-bonus-does-not-count-to-saddle.scn`, `scenarios/702/a-real-mount-saddled-by-one-that-just-entered-gets-a-counter.scn`; "as though its power were 2 greater" (`Rule::SaddleBonus`, `scenarios/702/a-real-pilot-saddles-as-though-its-power-were-two-greater.scn`) and "using its toughness" as for crew, for a Mount only (`scenarios/702/a-real-mount-that-is-none-any-more-takes-no-bonus.scn`, `scenarios/702/a-real-copy-of-a-creature-that-saddles-with-its-toughness-does-too.scn`) |
| 702.171b | Saddle: the saddled designation | `KeywordAct::Become` (`Designation::Saddled`) compiles to `DESIGNATE`; cleared at cleanup (`gx-core::control::step::ends`); "becomes saddled for the first time each turn" is heard as the designation is put on a permanent that is not saddled (`gx-core::exec::status`; 4 scn, mutant `SaddledAgainIsHeard`) | `event` | follows; gx follows (2 scn): `scenarios/702/a-real-mount-saddled-triggers-as-it-attacks-that-turn-only.scn`, `scenarios/702/a-real-artifact-saddles-a-target-mount.scn` |
| 702.171c | Saddle: "saddles" | as crew, under `SADDLED`: `gx-core::control::activate::costs::power` notes each creature tapped as a `CREWED` link row (one for each pair, per turn), read by the `CREWED` filter atom (`gx-core::facts`); heard as crewing is | `event` | follows; gx follows (6 scn): `scenarios/702/a-real-creature-that-saddles-or-crews-gives-flying.scn`, `scenarios/702/a-real-attack-puts-a-counter-only-on-a-creature-that-saddled-this-mount.scn`, `scenarios/702/a-real-mount-returns-any-number-of-the-creatures-that-saddled-it.scn`, `scenarios/702/a-real-copy-is-crewed-then-saddled-and-tells-the-two-apart.scn`, `scenarios/702/a-real-mount-leaves-and-returns-with-a-creature-that-saddled-it.scn`, `scenarios/702/a-real-mount-that-left-combat-still-sends-a-creature-that-saddled-it.scn` |
| 702.177 | Exhaust: group title | `gx-compile::keyword` keyword row | `compile` | none; gx n/a: group title |
| 702.177a | Exhaust: activate only once | `gx-core::legal` restriction on the object's `ACT_LOG`, lifted by a `Loyalty::ExhaustUnused` rule (`player_rules::loyalty_times`) | `check` | follows; gx follows (2 scn): `scenarios/702/a-real-exhaust-creature-uses-each-ability-once.scn`; as though it had not been activated: `scenarios/702/a-real-creature-lets-its-player-use-one-spent-exhaust-ability-in-each-turn-of-theirs.scn` |
| 702.177b | Exhaust: "haven't activated an exhaust ability this turn" counts begun activations | `gx-core::control::activate::stages` (`exhaust_tally`, watch edge `EXHAUST_BEGUN`), bumped at 602.2a, not at resolution, and for a mana ability as it begins | `event` | unknown: begun-activation exhaust check untraced; gx follows (2 scn): `scenarios/702/a-real-exhaust-mana-ability-begun-takes-back-the-use-of-every-spent-one.scn` |
| 702.184 | Station: group title | `gx-compile::keyword` keyword row | `compile` | partial: a ValidSA$ qualifier after the action kind (`Activated.Station+Spacecraft`) is not read,; gx unbuilt |
| 702.184a | Station: tap another creature, charge counters equal to its power, sorcery timing | `gx-core::control::activate` activated ability with a one-creature leg | `frame` | partial: a ValidSA$ qualifier after the action kind (`Activated.Station+Spacecraft`) is not read,; gx follows (4 scn): `scenarios/702/station-puts-the-tapped-creatures-power-as-charge-counters.scn`; the tapped permanent counts 0 if it is no creature now, and its last power if it left (`a-real-station-counts-no-power-of-a-permanent-that-is-no-creature-now`, `a-real-station-counts-the-last-power-of-a-creature-that-left`) |
| 702.184b | Station: station cards and station symbols | `gx-compile::layout` station bands as statics gated on `COUNTERS` ([11](../hld/11-copy-faces.md)) | `compile` | partial: a ValidSA$ qualifier after the action kind (`Activated.Station+Spacecraft`) is not read,; gx unbuilt |
| 702.184c | Station: statics may count another characteristic | routine operand chosen by a `gx-view::ce` rule-modifying entry | `view` | partial: a ValidSA$ qualifier after the action kind (`Activated.Station+Spacecraft`) is not read,; gx unbuilt |
| 702.193 | Power-up: group title | `gx-compile::layout` (`ActCond::PowerUp`) | `compile` | follows; gx follows (1 scn): `scenarios/702/a-real-power-up-costs-less-the-turn-its-creature-entered.scn` |
| 702.193a | Power-up: cost reduced by its mana cost if it entered this turn | `gx-core::control::activate::costs::reduce` (`leg::LESS_BY_OWN_COST`) reading the facts bit `ENTERED_THIS_TURN`; once by `spell_legs::ONCE_EVER`, and once more for each `Loyalty::PowerUpAgain` rule (`player_rules::loyalty_times`) | `op` | follows; gx follows (4 scn): `scenarios/702/a-real-power-up-works-once-and-again-for-a-permanent-that-returned.scn`; another use by a rule: `scenarios/702/a-real-hero-lets-each-power-up-of-its-side-be-used-twice.scn`; a hybrid symbol in the ability's cost is refused |
| 702.193b | Power-up: reduction by mana type, excess reduces generic | `gx-core::control::activate::costs::reduce` (`own_cost`) | `op` | follows; gx follows (3 scn): `scenarios/702/a-power-up-cost-loses-generic-mana-for-the-colours-it-has-no-more-of.scn` |

## How the reference engines do it

![Activated group: keywords (of 9) each engine names: gorge all ids follow 6, Forge Keyword 6, XMage class 9, phase.rs Keyword 6.](img/702-b-activated-2.svg)

Forge's `Keyword` enum and phase.rs's lack boast, exhaust and power-up;
phase.rs carries them as ability tags matched by its activation trigger
([`AbilityTag::Boast`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/trigger_matchers.rs#L670)), which is how
gaussian treats them too: a rule on the next ability, not an ability.

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`kwCrew`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/cards/kw_crew.go), [`stationAmount`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/station.go), [`kwCraft`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/cards/kw_craft.go) | follows 21 of 32 ids, partial 8, unknown 1 | Station ignores a qualifier on the station action, so a Planet stationed by a tripling effect counts tripled too (702.184); craft supports only some material shapes (702.167); 702.177b untraced. |
| Forge | [crew expansion](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/card/CardFactoryUtil.java#L3706) | crew correct | Crew becomes an animate ability whose cost taps any number of other creatures with a total-power test, making it an artifact creature; tapping is a cost, not {T}, so summoning-sick creatures can crew. |
| XMage | [`CrewAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/CrewAbility.java#L108) | crew correct | A simple activated ability with a type-adding effect and a crew cost that targets any number of "another untapped creature you control" and sums their power; a crew event is fired per tapped creature. |
| phase.rs | [crew tests](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/engine_crew_tests.rs#L414) | not established | Tests cover crewing with toughness instead of power and the absence of sorcery timing; the main crew path was not read. |

What gaussian takes: XMage's crew event per crewing creature (CR 702.122b
"crews" is per creature) and Forge's "tap as a cost, not {T}"; both fall out
of one power-sum leg kind.

## Scenarios

<details>
<summary>Full numbers: scenarios, 11 rows</summary>

| Scenario | Proves |
|---|---|
| A crew leg of 3: two 2/2 creatures pay it, one does not, and the activator may stop once the total is reached | 702.122a |
| A crew leg of 3 beside two -1/1 creatures: the two 2/2s are the subset that pays, and the -1/1s stay untapped | 702.122a |
| A crew leg's running total is signed: -1/1, -1/1, 2/2, 2/2 is 2, so `done` is not offered until a third 2/2 lands | 702.122a |
| A summoning-sick creature crews a Vehicle | 702.122a |
| A creature with "can't crew Vehicles" is not offered as a crew leg | 702.122d |
| "Whenever this Vehicle becomes crewed" triggers once for a crew ability with three creatures tapped | 702.122e |
| Boast activated twice in one turn: second refused | 702.142a |
| Exhaust ability activated, permanent flickered: the new object can activate it again | 702.177a, 400.7 |
| Reconfigured Equipment attached: not a creature; unattached: a creature again | 702.151b |
| Craft with an artifact: the material may be a permanent or an artifact card in the graveyard | 702.167b |
| Power-up on the turn it entered: cost reduced by its mana cost | 702.193a |

</details>
