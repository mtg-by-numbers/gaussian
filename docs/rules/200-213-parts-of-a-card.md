# CR 200 to 213 Parts of a Card

The parts of a card that are characteristics (name, mana cost, colour
indicator, type line, rules text, power and toughness, loyalty, defense) are
fields of a face in the program's face table; `gx-view::chars` starts from
them and applies CR 613. Every other part (illustration, expansion symbol,
flavour and reminder text, collector information) never reaches the program:
`gx-front::ogram` drops it, and its rows are `definition`. Mechanisms:
[IR, program and filters](../hld/02-ir-program-filters.md),
[continuous effects and layers](../hld/06-layers.md),
[copies and faces](../hld/11-copy-faces.md). Terms: [glossary](../glossary.md).

## Mechanism

![Flow for CR 200 from name to gx-view::chars: 14 boxes, coloured steps, decisions and stores.](img/200-213-parts-of-a-card-1.svg)

The printed parts are those of CR 200.1. The name table gives each name a u32 id
with aliases for 201.3; a face holds the mana cost, mana value and colours, the
types, supertypes and subtype span, and P/T with star flags, loyalty and defense.
`gx-front::ogram` keeps abilities and drops reminder text and ability and flavour
words; illustration, expansion symbol, collector information and flavour text never
reach the program, and `gx-view::chars` applies CR 613 from the face.

| Facet | Read | Written |
|---|---|---|
| `CHARS_NAME`, `CHARS_COPY` (mana cost), `CHARS_COLORS`, `CHARS_TYPES`, `CHARS_SUBTYPES`, `CHARS_PT` | by filters and residual ops | by `derive` only (from the face and `ce`) |

Cost per transition: none for printed parts; they are program constants. Mana
value is computed by `chars` when the object's face, zone or X changes.

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 200 | Group title | none | `definition` | none |
| 200.1 | The parts of a card | `gx-prog::card` face fields | `definition` | n/a |
| 200.2 | Some parts are characteristics | `gx-view::chars` | `view` | follows: characteristics derived per CR 613; gx follows |
| 200.3 | Tokens and copies have only the characteristic parts | `gx-view::chars` copiable values | `view` | follows; gx follows (1 scn): `scenarios/200/a-token-has-the-characteristic-parts.scn` |
| 201 | Group title | none | `definition` | none |
| 201.1 | Where the name is printed | none: printed-card detail, no game effect | `definition` | n/a |
| 201.2 | A name is its English Oracle name | `gx-prog::table` name table from the Oracle snapshot | `table` | follows: English Oracle names; gx follows (1 scn): `scenarios/201/two-copies-share-a-name.scn` |
| 201.2a | Same name: at least one name in common | `gx-core::control::choose::rule` for the objects of a cost; `gx-prog::table::name::shares` over the one or two name ids of each object (a split card's halves, a Room's unlocked doors), asked by the name atoms of a filter, `NAME_SHARES`, the counts of names and the activation conditions | `filter` | follows; gx follows: `scenarios/201/two-copies-share-a-name.scn`, `scenarios/201/a-real-half-cast-has-a-name-of-its-whole-card-in-a-graveyard.scn` |
| 201.2b | Different names: each has a name the others lack; no name counts as no name | residual op `NAMES_DISTINCT`; `gx-core::control::choose::rule` for what a choice or a cost picks | `filter` | follows: names compared by id; face-down by printed name; gx follows |
| 201.2c | One object has a different name from a group | residual op `NAME_DIFFERS` | `filter` | follows; gx follows |
| 201.3 | Interchangeable names | `gx-prog::table` name alias classes | `table` | not-impl; gx not-impl: no scenario cites it |
| 201.3a | Interchangeable names are the same name for every rule | `gx-prog::table` names compare by alias class id | `table` | not-impl; gx not-impl: no scenario cites it |
| 201.3b | Interchangeable names are the same for deck construction | `gx-core::control::game` deck check by alias class | `check` | follows: decklist alias lookup; gx not-impl: no scenario cites it |
| 201.3c | The interchangeable names indicator | none: printed-card detail, no game effect | `definition` | n/a |
| 201.4 | Choosing a card name: an Oracle card name | `gx-core::control::choose` (`choose::kind::NAME`, `CHOOSE_VALUE`, `Program::choosable_names`, `Program::name_count`); the name is kept on the source as a `gx_prog::chosen` row of kind `NAME` and read by `Filter::ChosenName` (scenario a-real-chosen-card-name-is-exiled-from-hand-library-and-graveyard, wrong engine `NameIsTheSources`) | `decision` | follows; gx partial (201.4 partial) |
| 201.4a | Choosing a name with stated characteristics | `gx-core::control::choose::name` lists the codes whose card (`Program::named_face`) the row of `gx_prog::chosen::NAME_RULES` allows; scenario a-real-nonland-card-name-choice-offers-no-land, wrong engine `NameWordsUnread` | `decision` | follows; gx follows |
| 201.4b | Split cards: one half's name | `gx-prog::table` one name entry per half | `table` | follows; gx follows |
| 201.4c | Flip cards: the alternative name may be chosen | `gx-prog::table` name entry per face | `table` | follows; gx follows |
| 201.4d | Back faces of double-faced cards may be named | `gx-prog::table` name entry per face | `table` | follows; gx follows (1 scn): `scenarios/201/every-face-of-a-card-may-be-named.scn` |
| 201.4e | The melded back face may be named | `gx-prog::table` name entry for the melded card | `table` | follows; gx unbuilt (#90): no meld card lowers |
| 201.4f | Alternative names of adventurer, omen and preparation cards may be named (omen and preparation added at the 2026-11-06 pin) | `gx-prog::table` name entry per face | `table` | follows; gx follows (1 scn): `scenarios/201/every-face-of-a-card-may-be-named.scn` |
| 201.4g | Choosing an interchangeable name names its whole class | `gx-core::control::choose` returns the alias class id | `decision` | not-impl; gx not-impl: no scenario cites it |
| 201.5 | Self-reference by name means this object | release-side: the oracle-grammar release resolves a card's own-name references before gaussian reads the card; `gx-front::ogram` reads the resolved self reference as the IR self reference | `front` | follows: self-reference by name = this object; gx partial (201.5 partial) |
| 201.5a | A granted ability naming its granter's source names that source | release-side: the oracle-grammar release resolves a card's own-name references before gaussian reads the card; `gx-front::ogram` takes the granting source from the resolved reference, `gx-compile::keyword` template parameter; a part of the ability's cost that takes that source ("sacrifice" or "unattach" it) finds the giver kept with the ability on the stack (`gx-core::control::activate::costs::grant`; `scenarios/201/a-real-given-ability-sacrifices-the-equipment-that-gave-it-and-no-other.scn`) | `front` | unknown: not settled; gx n/a: naming rule; the release binds a granted ability's own-name reference to its source and the front end reads it at lowering |
| 201.5b | An ability gained by another object: the name means the new object | release-side: the oracle-grammar release resolves a card's own-name references before gaussian reads the card; `gx-compile::routine` self reference is the ability's holder at run time | `compile` | unknown: not settled; gx n/a: naming rule; own-name references reach lowering already bound to the object, no runtime name lookup |
| 201.5c | A shortened name is the full name | release-side: the oracle-grammar release resolves a card's own-name references before gaussian reads the card, shortened names included; `gx-front::ogram` sees only the resolved reference | `front` | unknown: not settled; gx n/a: shortened-name normalisation is done by the release, not by `gx-front` |
| 201.6 | A secondary title bar has no game effect | none: printed-card detail, no game effect | `definition` | follows: flavour name has no game effect; gx n/a |
| 202 | Group title | none | `definition` | none |
| 202.1 | Where the mana cost is printed | `gx-prog::card` face mana cost | `definition` | n/a |
| 202.1a | The mana cost is what is spent to cast it | `gx-core::mana` `pays_cells` (CR 601.2f); scenarios `a-coloured-pip-needs-mana-of-its-colour`, `a-coloured-pip-is-met-by-its-colour-and-generic-by-any`, engine point `TypedPipPaidByAnyMana` | `op` | follows; gx follows |
| 202.1b | Objects with no mana cost | `gx-compile::layout` sets `Face::no_cost` (`layout.rs:634`), distinct from `{0}`, and `gx-core::control::cast` gates casting on it (`cast.rs:265`) | `table` | follows: no mana cost; gx follows |
| 202.2 | Colour comes from the mana cost's symbols | `gx-compile::layout` face colours from the cost (`layout.rs:621`); scenario harness mirrors it in `program/face.rs` | `compile` | follows; gx follows (1 scn): `scenarios/202/colour-comes-from-the-mana-cost.scn` |
| 202.2a | The five colours and their symbols | `gx-compile::layout` face colours from the cost (`layout.rs:621`, WUBRG bits); scenario harness mirrors it in `program/face.rs` | `table` | follows; gx follows (1 scn): `scenarios/202/colour-comes-from-the-mana-cost.scn` |
| 202.2b | No coloured symbol: colourless | `gx-compile::layout` face colours from the cost (`layout.rs:621`, zero bits -> colourless); scenario harness mirrors it in `program/face.rs` | `compile` | follows; gx follows |
| 202.2c | Several colours: multicoloured | `gx-compile::layout` face colours from the cost (`layout.rs:621`, bit 6) and `gx-view::chars` multicoloured signature bit; scenario harness mirrors it in `program/face.rs` | `view` | follows; gx follows (1 scn): `scenarios/202/colour-comes-from-the-mana-cost.scn` |
| 202.2d | Hybrid and Phyrexian symbols give all their colours | `gx-front::lower::ability::mana_cost` lowers the symbols to the cost's flex side-list; `gx-compile::layout::colours::cost_mask` reads them | `compile` | follows; gx follows |
| 202.2e | Colour indicator | `gx-compile::layout` face colours include the indicator | `compile` | follows; gx follows (1 scn): `scenarios/204/a-colour-indicator-gives-its-colour.scn` |
| 202.2f | Effects change colour | `gx-view::chars` layer 5 `SetColors` and `AddColors`; scenario `a-new-colour-replaces-the-old`, mutant `ColourSetKeepsOld` | `view` | follows; gx follows: producer `gx-compile::cda` (`effect_op` and non-CDA static `part` lower colour changes to `SetColors`, `AddColors`) |
| 202.3 | Mana value | `gx-view::chars` mana value | `view` | partial: subrule gaps |
| 202.3a | No mana cost: 0, except DFC back faces and melded permanents | `gx-view::chars` | `view` | follows; gx follows |
| 202.3b | A transforming back face uses its front face's cost | `gx-view::chars::copy` `front_value` reads the front face of the card definition for a spell or permanent whose own back is up, a double-faced token copy with or without exceptions among them (707.8a); a permanent that copies a back face, and a token copy of that one, has 0 (scenarios `a-real-permanent-that-copies-a-back-face-has-mana-value-0`, `a-real-token-copy-with-an-exception-of-a-back-face-keeps-its-front-cost`; mutants `CopiedBackKeepsFrontCost`, `ExceptionLosesFrontFace`) | `view` | follows; gx follows |
| 202.3c | A melded permanent: the sum of its two front faces | `gx-view::chars` reads both pieces' card definitions | `view` | follows; gx unbuilt (#90): no meld card lowers |
| 202.3d | A split card off the stack or fused: combined costs | `gx-view::chars::copy` `layer0` (`copy.rs:34`) reads the face per layout and zone | `view` | follows; gx follows |
| 202.3e | X is 0 off the stack, the announced value on it | `gx-view::chars::base` `stack_mana_value` (`base.rs:79`) adds `cast_x` for spells on the stack | `view` | follows; gx follows |
| 202.3f | Hybrid: the largest component | `gx-front::lower::ability::mana_cost` lowers `{2/c}` to a two-generic pip; `gx-compile::layout::colours::mana_value` precomputes the face mana value | `compile` | follows; gx follows |
| 202.3g | Phyrexian symbols count 1 | `gx-front::lower::ability::mana_cost` lowers the symbol; `gx-compile::layout::colours::mana_value` precomputes the face mana value | `compile` | follows; gx follows |
| 202.4 | Additional costs are not part of the mana cost | `gx-core::cost` keeps additional costs apart from the face's mana cost; `gx-view::chars::base` reads `face.mana_value` without them | `op` | follows; gx follows |
| 203 | Group title | none | `definition` | none |
| 203.1 | The illustration has no game effect | none: printed-card detail, no game effect | `definition` | n/a |
| 204 | Group title | none | `definition` | none |
| 204.1 | What the colour indicator looks like | none: printed-card detail, no game effect | `definition` | n/a |
| 204.2 | The colour indicator gives its colours | `gx-front::lower` lowers a real face's colour indicator to `Ability::ColourIndicator`; `gx-compile::layout` face colours | `compile` | follows; gx follows |
| 205 | Group title | none | `definition` | none |
| 205.1 | The type line holds card types, subtypes and supertypes | `gx-prog::card` face type fields | `definition` | n/a |
| 205.1a | Setting a card type replaces the old; correlated subtypes go with a removed type | `gx-view::chars` layer 4, `gx-view::chars::subtype::apply` (per-kind replacement on `SetSubtypes`) and `retain_fitting` | `view` | partial: a removed type takes its correlated subtypes |
| 205.1b | "Retains" a prior type | `gx-view::ce` layer 4 record flag | `view` | follows; gx follows |
| 205.2 | Card types heading | none | `definition` | n/a |
| 205.2a | The card type list | `gx-prog::table` card types; signature bits 0 to 15 | `table` | follows; gx follows |
| 205.2b | Several card types satisfy each | `gx-compile::filter` type atoms test single bits | `filter` | follows; gx follows (1 scn): `scenarios/205/an-object-with-two-card-types-matches-both-filters.scn` |
| 205.2c | Tokens and copies have card types | `gx-view::chars` | `view` | follows; gx follows (1 scn): `scenarios/205/an-object-with-two-card-types-matches-both-filters.scn` |
| 205.3 | Subtypes heading | none | `definition` | n/a |
| 205.3a | A card can have subtypes | `gx-prog::card` face subtype span; a filter's one-of-these-types list is one `gx-prog::filter::atom::SUBTYPE_IN` run (changeling reads it in `gx-view::chars::subtype`, CR 702.73a) | `table` | follows; gx follows |
| 205.3b | Each word after the dash is a subtype (except creature and plane) | `gx-front::ogram` type line reader | `front` | follows; gx partial (scenario `a-real-search-for-a-goblin-finds-a-creature-card-made-one-in-the-library`: a creature type given to cards is a subtype that a search reads); still lacks a proof that a type line of several words after the dash gives each of them |
| 205.3c | Subtypes correlate to their card types | `gx-prog::table` subtype to subtype-set table; gx follows: scenario `a-land-cannot-gain-a-creature-type` against engine point `SubtypeKindsUnread` | `table` | follows; gx follows |
| 205.3d | An object cannot gain a subtype that does not match its types | `gx-view::chars::subtype::apply` (grants and per-kind `SetSubtypes`) and `retain_fitting` (type changes); scenarios `a-land-cannot-gain-a-creature-type` (grant) and `a-type-change-drops-the-subtypes-that-no-longer-fit` (type change), engine point `SubtypeKindsUnread` | `view` | follows; gx follows |
| 205.3e | Choosing a subtype: one existing subtype of the right kind | `gx-core::control::choose::chosen` over the subtype table; scenario `a-subtype-choice-offers-only-subtypes-of-the-right-kind`, engine point `TypeChoiceOffersAnySubtype` | `decision` | follows for a creature-type choice; partial: "Time Lord" handling; gx follows |
| 205.3f | Obsolete and retroactive subtypes: use Oracle | `gx-front::ogram` reads Oracle type lines only | `front` | follows; gx n/a |
| 205.3g-205.3r | The subtype lists per card type (artifact, enchantment, land, planeswalker, spell, creature, planar, dungeon, battle; none for the rest) | `gx-prog::table` subtype table, one set per card type; "becomes the creature type of your choice" sets the creature types to the id the choice wrote (`CdaChange::SetChosenType`, a `from_regs` layer-4 part, `gx-compile::effects`; scenarios `a-real-becomes-the-creature-type-chosen-replaces-the-printed-types`, `a-real-becomes-the-creature-type-chosen-ends-in-cleanup`; mutants `SetAdds`, `RegisterSwapped`, `NeverEnds`) | `table` | follows for 205.3g to 205.3k; partial for 205.3m; n/a for 205.3n to 205.3r; gx n/a |
| 205.4 | Supertypes heading | none | `definition` | n/a |
| 205.4a | The supertype list | `gx-prog::table` supertypes; signature bits 16 to 23 | `table` | follows; gx follows |
| 205.4b | Supertypes are independent of card type | `gx-view::chars` layer 4 changes them separately | `view` | follows; gx follows (2 scn): `scenarios/205/a-legendary-snow-land-keeps-both-supertypes.scn` |
| 205.4c | Basic land | `gx-compile::filter` atom basic and land | `filter` | follows; gx follows |
| 205.4d | Legendary permanents and the legend rule | `gx-core::control::sba` (704.5j) | `check` | follows; gx follows |
| 205.4e | Legendary instants and sorceries need a legendary creature or planeswalker | `gx-core::control::cast::castable` `castable_card`, `cast::resolving::begin_resolving_face`, `stage::CHECK`; `gx-core::exec::sets` `cast` | `check` | follows; gx follows |
| 205.4f | World permanents and the world rule | `gx-view::sba_cand::world` (704.5k) | `check` | follows; gx partial: see 704.5k (simultaneous entry) |
| 205.4g | Snow permanents | `gx-compile::filter` supertype atom | `filter` | follows; gx follows |
| 205.4h | Ongoing schemes are exempt from the scheme SBA | `gx-core::control::sba` (704.6e) | `check` | n/a |
| 206 | Group title | none | `definition` | none |
| 206.1-206.2 | Expansion symbol and rarity colour | none: printed-card detail, no game effect | `definition` | n/a |
| 206.3 | Old set-symbol checks were errata'd to name lists | `gx-front::ogram` reads the Oracle name lists | `front` | n/a |
| 206.3a-206.3c | The three name lists (Arabian Nights, Antiquities, Homelands) | `gx-prog::table` name sets referenced by the cards' filters | `table` | n/a |
| 206.4 | Any printing may be played | `gx-prog::format` deck checks: any printing; plan: [15](../hld/15-everything-in.md) | `deferred` | n/a |
| 206.5 | The set archive | none: a pointer to a website, no game effect | `definition` | n/a |
| 207 | Group title | none | `definition` | none |
| 207.1 | The text box holds rules text | `gx-front::ogram` | `front` | n/a |
| 207.2 | Italic text has no game function | `gx-front::ogram` drops it | `front` | n/a |
| 207.2a | Reminder text | `gx-front::ogram` drops it (oracle-grammar keeps it for printing only) | `front` | n/a |
| 207.2b | Flavour text | none: printed-card detail, no game effect | `definition` | n/a |
| 207.2c | Ability words have no rules meaning | `gx-front::ogram` drops the word; the IR keeps no label | `front` | n/a |
| 207.2d | Flavour words | `gx-front::ogram` drops the word | `front` | n/a |
| 207.3 | Decorative icons | none: printed-card detail, no game effect | `definition` | n/a |
| 207.4 | The chaos symbol marks a chaos ability | `gx-front::ogram` reads it as the chaos trigger event (CR 311.7) | `front` | n/a |
| 207.5 | Circling symbols (Cryptic Spires) | `gx-core::control::game` pregame colour choice stored on the card | `decision` | unknown: Cryptic Spires circle; gx not-impl: no circled-symbol state or pregame colour choice found in `gx-core::control::game` |
| 208 | Group title | none | `definition` | none |
| 208.1 | Power and toughness numbers | `gx-prog::card` face P/T | `table` | follows; gx follows |
| 208.2 | A star in P/T | `gx-prog::card` star flags | `table` | follows: star P/T via CDA; gx follows (2 scn): `scenarios/208/a-star-power-counts-in-every-zone.scn` |
| 208.2a | A CDA sets the star | `gx-view::chars` layer 7a; a `*/N` card's counted power alone (`CdaChange::SetPowerCount`, `gx-front::lower::cda`, `gx-compile::cda` `Op::SetPowerCount`) keeps the printed toughness (real-card scenario `scenarios/604/a-counted-power-cda-keeps-the-printed-toughness.scn`, compile toggle `CdaPowerCountSetsToughness`); a counted side beside a printed fixed part (`*+1/3`, `*/*+1`) or toughness alone (`2/*`) adds its count to that part (`CdaChange::SetToughnessCount`, `Op::SetToughnessCount`; scenarios `a-counted-power-cda-adds-to-the-printed-fixed-part`, `a-counted-toughness-cda-keeps-the-printed-power`, `a-card-types-cda-counts-types-and-adds-to-toughness`, group `CdaSplit`) | `view` | follows; gx follows (1 scn): `scenarios/604/a-cda-sets-the-base-size.scn` |
| 208.2b | A replacement sets P/T as it enters: an entry that lists sizes makes its controller choose one as it enters, and the chosen size is its base power and toughness (layer 7b) | `gx-core::act::entering` stages the choice as a `CHOSEN_SIZE` mark (`gx-core::control::replace::entry`, `choose::kind::WORD` over two options, CR 614.12a); `gx-view::chars` reads it as the base P/T; `gx-prog::enter` `Entry::sizes` lists them | `event` | partial: no lowering writes an entry size choice (`gx-compile` `enter.rs` `sizes: [None; 2]`); scenario word `enters-as-size` only (`scenarios/208/an-entry-size-choice-sets-the-base-size.scn`) |
| 208.3 | Noncreature permanents have no P/T; off the battlefield a noncreature has P/T only if printed outside its abilities (the abilities clause added at the 2026-11-06 pin) | `gx-view::chars` P/T only when creature | `view` | follows (a noncreature reads no P/T, 208.3a still applies its effects; a power-sum cost reduction counts 0 for a noncreature: `scenarios/601/reduce-by-power-counts-no-noncreature.scn`; a Vehicle that has not been crewed reads no size and is no attacker: `scenarios/208/a-vehicle-without-a-crew-is-no-creature.scn`; an effect that reads the power of a permanent that is no creature now gets 0, `gx-view::chars::size_of`: `scenarios/208/a-real-creature-that-is-no-creature-now-deals-no-damage-by-its-power.scn`, `scenarios/702/a-real-station-counts-no-power-of-a-permanent-that-is-no-creature-now.scn`; the mana it could make by its own power is 0 in the cast listing too: `scenarios/208/a-real-creature-that-is-no-creature-now-makes-no-mana-by-its-power.scn`); gx follows |
| 208.3a | P/T effects on a noncreature apply once it becomes a creature | `gx-view::ce` record kept; `chars` applies it when the creature bit is set | `view` | unknown; gx follows: scenario `a-noncreature-has-no-size-until-it-is-a-creature` (`gx-view::chars` layer 7) |
| 208.4 | Base power and toughness | `gx-view::chars` base P/T after layer 7b | `view` | follows; gx follows (1 scn): `scenarios/613/a-set-then-a-pump-then-a-switch.scn` |
| 208.4a | Setting base P/T | `gx-view::ce` layer 7b | `view` | follows; gx follows (1 scn): `scenarios/613/a-set-then-a-pump-then-a-switch.scn` |
| 208.4b | Checking base P/T | residual op `BASE_PT`: the size after layer 7b, walked for the one object when an effect sets a size (`gx-view::chars::base_size`), nothing stored; a filter's atoms `BASE_POWER`, `BASE_TOUGHNESS`, `POWER_OVER_BASE`: kept by the walk under `rare::BASE_SIZE` | `filter` | follows; gx follows (2 scn): `scenarios/208/base-size-ignores-pumps-and-counters.scn`, `scenarios/208/a-base-power-check-sees-a-set-base-power.scn` |
| 208.5 | No value means 0 | `gx-view::chars` default | `view` | follows; gx follows |
| 209 | Group title | none | `definition` | none |
| 209.1 | Printed loyalty | `gx-prog::card` face loyalty | `table` | follows; gx follows (1 scn): `scenarios/306/a-planeswalker-enters-with-printed-loyalty.scn` |
| 209.2 | Loyalty abilities | `gx-core::control::activate` loyalty timing | `frame` | follows; gx follows |
| 210 | Group title | none | `definition` | none |
| 210.1 | Printed defense | `gx-prog::card` face defense | `table` | follows; gx follows (2 scn): `scenarios/310/a-battle-enters-with-printed-defense.scn` |
| 211 | Group title | none | `definition` | none |
| 211.1 | Vanguard hand modifier | `gx-prog::card` face hand modifier; `gx-core::control::game` | `table` | n/a |
| 212 | Group title | none | `definition` | none |
| 212.1 | Vanguard life modifier | `gx-prog::card` face life modifier; `gx-core::control::game` | `table` | n/a |
| 213 | Group title | none | `definition` | none |
| 213.1-213.1g | Collector number, rarity, promotion, version, set and language codes, artist, legal text | none: printed-card detail, no game effect | `definition` | n/a |

## How the reference engines do it

![CR 200 to 213: gorge statuses (134 ids): follows 72, partial 3, not-impl 3, unknown 5, n/a or no row 51.](img/200-213-parts-of-a-card-2.svg)

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`face.go#cmcFromManaCost`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/cards/face.go), [`types.go#applyTypeEffect`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/chars/types.go), [`universe.go#Universe.Names`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/cards/universe.go) | follows 72 of 120, partial 3, not-impl 3, unknown 5, n/a 37 | Interchangeable names (201.3, 201.3a, 201.4g) and 205.3d not implemented; 201.5a to c unsettled; mana value per layout follows. |
| Forge | [`Card.java:5884`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/card/Card.java#L5884) | not established | Mana value is one `getCMC` per card; per-layout rules live in the card type classes outside `forge-game` and were not read. |
| XMage | [`SubType.canGain`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/constants/SubType.java#L727), [`MageObject` subtype add](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/MageObject.java#L440) | 205.3d correct; others not established | A subtype is added only when its subtype set matches one of the object's current card types (creature types also for kindred). |
| phase.rs | [`layers.rs` subtype correlation](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/layers.rs#L317), [`search.rs` split mana value](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/database/search.rs#L137) | 205.1a and 205.3d correct; 202.3d not established | Removing a card type keeps a subtype only if it still correlates to a remaining type, shared by the layer and token-copy paths. Subtypes are strings; any unknown subtype is treated as a creature type. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 6 rows</summary>

| Scenario | Proves |
|---|---|
| A split card in hand has the mana value of both halves; cast one half and it has that half's | 202.3d |
| A transformed back face has its front face's mana value; a copy of it has 0 | 202.3b |
| An artifact creature stops being a creature: its creature types go, its artifact types stay | 205.1a, 205.3d |
| Name a split card's half for a "name a card" effect; the other half is not named | 201.4b |
| Two objects, one with two names (a split card) and one with one of them: same name | 201.2a |
| A Vehicle with printed P/T that is not a creature has no power for "power 3 or greater" | 208.3 |

</details>
