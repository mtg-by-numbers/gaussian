# CR 106 Mana

Mana lives in each seat's `ManaPool` in the store as **mana units**: a type
(one of six), a restriction class and an optional rider. `AddMana` and
`SpendMana` are the only events that change the pool, and the same unit type
feeds the `mana_potential` view, so what a seat is told it can afford and what
it can spend never disagree. Mechanism:
[casting, activating and resolving](../hld/05-cast-resolve.md). Terms:
[glossary](../glossary.md).

## Mechanism

![Flow for CR 106 from mana ability to repl_index: 6 boxes, coloured steps, decisions and stores.](img/106-mana-1.svg)

`AddMana` carries each unit's type, restriction class and rider, and the pool counts
units by type and class; `mana_potential` keeps a histogram of it. `SpendMana`
names the cost's accept mask and admitted classes, pools empty as each step ends
(500.4), and extra mana from a replacement keeps the restriction (106.6a).

| Facet | Read | Written |
|---|---|---|
| `POOL` | `mana_potential`, payment | `AddMana`, `SpendMana`, `EmptyPool` |
| `TAPPED`, `ZONE`, `CHARS_ABILITIES` of sources | `mana_potential` source entries | `Tap` (106.12) |

Cost per transition: one histogram cell per unit added or spent; a pool has
24 counters (6 types by 4 classes) and 4 rider slots. No allocation.

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 106 | Group title | none | `definition` | none |
| 106.1 | Mana is the resource that pays costs; a count of mana of one chosen type | `gx-core::mana`; `gx-front::lower::mana` `Repeat` (a count made once); a choice of type in a mana ability is one ability per type (`gx-compile::routine::mana_choices`, `layout::mana_split`), a restricted one of any colour (`Mana::Any`) too (`mana_choices::any_colour`; `scenarios/106/a-real-dragon-creature-mana-pays-no-kindred-spell.scn`), anywhere else (a spell, a trigger, an ability with a target or that draws) one `CHOOSE_VALUE` of one option per type on resolution, then that type's `ADD_MANA` (`gx-compile::routine::flow::mana_pick`, CR 608.2d; crate test `mana_choice_resolution`); one limited to the commander's identity outside a mana ability refuses `engine:mana choice outside an ability`; two or three mana of different colours is `Effect::AddManaDifferent`, picked lowest first with each later pick above the last (`gx-compile::routine::mana::different`), so no colour repeats, a mana ability too, and the potential credits it as units of disjoint colours (`gx-core` `potential::each::Distinct`, counted in `mana_approx`; `scenarios/605/a-real-artifact-adds-two-mana-of-different-colours.scn`, wrong compile `DifferentColoursMayRepeat`) | `definition` | follows; gx n/a |
| 106.1a | Five colours of mana | `gx-prog::table` mana types | `table` | follows; gx follows |
| 106.1b | Six types of mana, colourless included | `gx-prog::table` mana types (3-bit type) | `table` | follows; gx follows |
| 106.2 | Mana symbols represent mana and costs | `gx-ir::cost` pip kinds | `front` | follows; gx n/a |
| 106.3 | Mana is produced by mana abilities and other effects | `gx-core::exec` `ADD_MANA` op (`scenarios/106/an-effect-and-a-mana-ability-each-produce-mana.scn`, `ManaProducedNowhere`; the mana goes to the player the effect names, from a spell at four seats and from a targeted ability that uses the stack: `scenarios/106/an-effect-adds-mana-to-the-player-it-names.scn`, `scenarios/106/a-targeted-ability-adds-its-mana-as-it-resolves.scn`, `EffectManaToController`) | `op` | follows; gx follows |
| 106.4 | Added mana goes to the pool; pools empty between steps | `gx-core::mana` pool; `EmptyPool` from `control::step` | `event` | follows; gx follows |
| 106.4a | Mana left after paying a cost is announced | `gx-core::control::cast` stage 7 reports the pool in its decision | `decision` | follows; gx n/a: `scenarios/unobservable.txt` (D-PB3) |
| 106.4b | Mana in the pool is announced on passing priority | `gx-core::control::priority` pass decision shows the pool | `decision` | follows; gx n/a: `scenarios/unobservable.txt` (D-PB3) |
| 106.5 | Mana of an undefined type is not produced | `ADD_MANA` with an empty type set adds nothing (`scenarios/106/an-undefined-mana-type-produces-nothing.scn`, `EmptyManaProducesOne`) | `op` | partial: a mana ability under an unevaluated condition adds nothing |
| 106.6 | Spending restrictions and riders on produced mana | `gx-core::mana` restriction class and rider on each unit; `gx-view::mana_potential` per class; `gx-core::control::activate::potential` and `gx-core::control::cast::autopay` read each ability's own class, one unit per class; `gx-compile::routine::mana` writes the class into the `ADD_MANA` constant | `check` | partial: restricted units pay by class, and one judge says which classes pay (`control::admit::masks`): card-type pairs are structural (classes 1 to 63), any other restriction is a row of the program's table `gx-prog::mana_only` (class `64 + k`, 64 rows): a filter of the spells, a filter of the sources of abilities, whether those may be off the battlefield, and the other costs; "can't be spent to cast ..." is the same row over every spell but those. The front lowers every restriction to one `gx_ir::mana::Only`, and `gx-compile` `routine::mana::class` writes the row. A spell is read as it is on the stack, or as it would be there (its colours after layer 5, its subtypes after layer 4, the zone it is cast from), a source as it is now. Proven with real cards by `scenarios/106/a-real-*-mana-pays-*.scn` (unions of subtypes, legendary, colour and mana value, {X} in the cost, the commander, an owner, spells from a graveyard, from exile or from anywhere but the hand, abilities of permanents and of cards of any zone) and `scenarios/106/mana-for-*-spells-pays-a-*-spell-only.scn`, a prohibition by `scenarios/106/mana-barred-from-nonartifact-spells-*.scn`, a fixed colour with a card-type restriction by `scenarios/106/a-real-red-mana-pays-only-a-creature-spell.scn`; two or three mana of different colours with a restriction is `Effect::AddManaDifferentMore` (`scenarios/106/a-real-land-adds-two-different-colours-only-for-a-planeswalker-spell.scn`; the potential does not yet credit such picks behind a mana cost, so the scenario pays that cost from the pool). A cost that a card names (foretell, a face turned up, a door, equip, a Class level, a power-up, disturb, a cost with {C}) is a bit of the row (`mana_only::cost`); such a cost with hybrid symbols has the same judge (`activate::flex::pays`, engine point `hybrid-cost-is-an-abilitys`); and a counted production or a choice of one type is restricted like a fixed one (`Effect::AddManaOnly`). Refused: the {X} part of a cost and a cumulative upkeep as `engine:mana restriction`, a program with a 65th wording as `compile:mana subtypes`, a rider on spending as `shape:mana when spent`, a choice for each unit as `shape:mana each unit`; mana limited to creature spells of the type its source chose is a unit whose class byte is that type's rank (`mana::OF_TYPE`, `Program::creature_rank`), admitted by `mana::typed::admits` from five rank places and three kind bits of the payment mask (bits 90 to 127), proven on a hand-built stand-in card by `scenarios/106/mana-of-*-chosen-type*.scn`; other wordings of such mana (any spell of the type or an ability of any source of it, a creature spell that can't be countered then, a creature spell of the type or a legendary one) are at most three rows of `Program::typed_mana`, which the unit's attributes name (`mana::typed_row`) and two bits a row of the payment mask answer (`scenarios/106/mana-for-*-chosen-type*.scn`), a fourth in one program refuses `compile:mana chosen type`; the front lowers a creature spell of the chosen type, maybe with an ability of a creature of it, like any other filter, the compile writes the `OF_TYPE` word and refuses a face with no creature-type choice as it enters; `RealBook` ranks the creature types the program names (first 126; the types it does not name share the last rank, which a changeling alone has, and a named type past the 126th stalls; `a_real_cards_chosen_type_mana_reaches_a_plain_real_book`) |
| 106.6a | Extra mana from a replacement keeps the restrictions; a restriction names the spells and abilities it admits | `gx-core::replace` copies class and rider to the added units; `gx-core::control::admit::masks` reads what the class's row admits, spells and abilities apart | `index` | partial: same row |
| 106.7 | Mana a permanent "could produce" | `gx-view::mana_potential` source producible mask, read by the op | `view` | one ability per type behind a `COULD_PRODUCE` leg, and a twin that adds none (`COULD_NONE`, `gx-compile::layout::split`) that holds only while no type can be produced: the activation is legal and adds no mana (`gx-core::control::activate::costs::could`); a face with no row to spare does without the twin |
| 106.8 | Adding hybrid mana: the player chooses a half | `ADD_MANA` with a `control::choose` type choice | `decision` | unknown: not reached; gx not-impl: an added hybrid symbol refuses `shape:mana colour` (`gx-front::lower::mana::amount` admits W, U, B, R, G, C only) |
| 106.9 | Adding Phyrexian mana adds its colour | `gx-compile::routine` lowers to a coloured `ADD_MANA` | `compile` | unknown: not reached; gx not-impl: an added Phyrexian symbol refuses `shape:mana colour` (`gx-front::lower::mana::amount`) |
| 106.10 | Adding generic mana adds colourless | `gx-compile::routine` lowers to colourless | `compile` | unknown: not reached; gx not-impl: an added generic symbol refuses `shape:mana colour` (`gx-front::lower::mana::amount`); colourless `{C}` lowers |
| 106.11 | Adding snow mana adds colourless | `gx-compile::routine` lowers to colourless | `compile` | unknown: not reached; gx not-impl: an added snow symbol refuses `shape:mana colour` (`gx-front::lower::mana::amount`) |
| 106.12 | Tapping a permanent for mana defined | `gx-state::event` `Tap` with the for-mana flag | `event` | follows; gx partial (106.12 partial) |
| 106.12a | "Tapped for mana" triggers | `gx-front::lower::ability::event` lowers `EventSpec::TappedForManaOf` with the `ManaProduceC` term to `TriggerEvent::TappedForMana`; `gx-compile::layout` gives it an `On::Tapped` row marked `this::FOR_MANA`, which `gx-view::trig_index` keys in the `Tap` bucket with the mana type it hears as its qualifier; `gx-core::control::activate::mana_trigger` runs every row that hears the tap, in index order, at once when a mana ability with `{T}` in its cost finishes adding that type (605.1b, 605.4a, 603.2); `gx-core::control::activate::potential` counts one more unit of that type per tapping source and hearing row through the same `mana_trigger::hears` test (seat, subject, type) | `index` | unknown: not reached; gx follows: colourless only; a term for a colour or for any type refuses `shape:tapped for mana kind`, and a trigger the tap cannot hear (`ObjectEvent::TappedForMana`, `PlayerEvent::TapsForMana`, `EventSpec::ManaAdded`) refuses by kind (`crates/gx-front/tests/tapped_for_mana.rs`, `crates/gx-compile/tests/tapped_for_mana_trigger.rs`) |
| 106.12b | "Tapped for mana" replacements | `gx-core::replace` on `AddMana` from a for-mana tap | `index` | unknown: not reached; gx not-impl: "tapped for mana" replacements are not lowered (a replacement wrapping the event refuses by kind) |
| 106.13 | Losing unspent mana that another player then adds | `EmptyPool` returns the removed units; `AddMana` adds them, classes kept | `event` | unknown: not reached; gx not-impl: no effect loses one seat's unspent mana into another's pool |

## Cards behind the open rows

Measured at 287dd6484 (`tools/cover/cover.py`, release faces-oracle-20261126100203-s240-g0.22.0-r4), by Oracle id, one count per card over its faces; the text patterns are approximate, so a count is a guide and no ledger. No name is kept here. A row with no compiled card is shown on no scenario until the engine part exists (CR 106.8, 106.9, 106.11, 106.12b, 106.13); one with a compiled card has one that the scenario words cannot yet play (106.10).

<details>
<summary>Full numbers: cards behind 4 rows</summary>

| Subject | Cards | compiled | lowered | not lowered | not in the table |
|---|---|---|---|---|---|
| Hybrid, Phyrexian or snow symbol in "add" (106.8, 106.9, 106.11) | 1 | 0 | 0 | 1 | 0 |
| Generic symbol in "add" (106.10) | 1 | 1 | 0 | 0 | 0 |
| A replacement of what a tapped permanent makes (106.12b) | 9 | 0 | 0 | 8 | 1 |
| One player's unspent mana given to another (106.13) | 16 | 0 | 0 | 14 | 2 |

</details>

The one compiled card of 106.10 adds `{2}` only behind a ticket-counter cost, which the scenario words do not have (no scenario plays a ticket symbol), so its wrong engine (the generic symbol read as coloured, in `gx-compile`) is left until they do.

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`castWindowProbeUnits`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/cast_window.go#L289) | partial | 8 follows, 3 partial, 9 unknown. The LOUD 106.6 row: a potential action is now priced only on mana it may spend, after a gap where it was not. |
| Forge | [`ManaPool` spend check](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/mana/ManaPool.java#L233) | 106.6 partial | Each `Mana` carries its restrictions and `meetsManaRestrictions` is tested when it is spent; affordability is a separate test payment (see the core topic). |
| XMage | [`ConditionalMana.apply`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/ConditionalMana.java#L77) | 106.6 partial | Restricted mana is a separate class whose `apply` tests the ability being paid; `getManaAvailable` keeps it but, by its own comment, the conditions are lost in the totals. |
| phase.rs | [`can_pay_for_spell`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/mana_payment.rs#L1061) | not established | Passes a spend-permission context into the selector, so restrictions reach affordability; 12 citations, behaviour not traced further. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 9 rows</summary>

| Scenario | Proves |
|---|---|
| Mana that can be spent only on creature spells pays a creature, is refused for an instant | 106.6 |
| A doubling replacement on restricted mana: both units keep the restriction | 106.6a |
| A land that adds one mana of any type a land you control could produce, with only a Plains and a Wastes | 106.7 |
| The same land with no land beside it: the ability that adds nothing is offered and taps it; with a Plains beside it, only the one for {W} (four seats) | 106.7 |
| Unspent mana empties at the end of the step | 106.4, 500.4 |
| An artifact's "whenever you tap a permanent for {C}, add an additional {C}": the {C} is in the potential, arrives at once, and a tap for {G} or by an opponent adds nothing | 106.12a, 605.1b, 605.4a |
| "One mana of any type that land produced": a land for {R} or {G} makes {R}{R} or {G}{G}, never {R}{G}; one that makes both adds the one its player picks | 106.12a, 601.2g |
| Two such permanents both fire for one tap, and a row that hears only an opponent's tap adds nothing to its controller's potential | 106.12a, 605.4a |
| The same artifact in a payment: one {C} land alone pays a {2} spell | 106.12a, 601.2g |

</details>
| Adding `{W/U}`: the seat chooses white or blue | 106.8 |
