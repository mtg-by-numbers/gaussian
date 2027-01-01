# CR 300 to 310 Card Types

A card type is a signature bit and a row of the type table; the rules each
type brings (timing, where it goes on resolving, intrinsic abilities,
attachment legality, what can be attacked) compile into ordinary ability
records and checks, so no frame branches on a card type it could read from a
table. Mechanisms: [IR, program and filters](../hld/02-ir-program-filters.md),
[casting and resolving](../hld/05-cast-resolve.md),
[state-based actions](../hld/09-sba.md), [combat](../hld/10-combat.md).
Terms: [glossary](../glossary.md).

## Mechanism

![Flow for CR 300 from type table row to sba, combat, target: 9 boxes, coloured steps, decisions and stores.](img/300-310-card-types-1.svg)

Each card type has one row. Timing is sorcery speed or instant (301.1, 304.1), and a
resolving spell goes to the battlefield or the graveyard (301.2, 304.2). Intrinsic
abilities compile into the face: the loyalty entry (306.5b), the defense entry
(310.4b), the Siege trigger (310.12b) and basic land mana (305.6). Checks cover
attach legality (301.5, 301.6, 303.4), what can be attacked (306.6, 310.5) and
state-based actions (306.9, 310.7, 310.8); lands are only played (300.2a, 305.9).

| Facet | Read | Written |
|---|---|---|
| `CHARS_TYPES`, `CHARS_SUBTYPES` | by `cast_cand`, `sba_cand`, combat checks | by `derive` |
| `ATTACH` | attach legality, SBAs | attach op, SBA moves |
| `COUNTERS` loyalty and defense | loyalty and defense values | entry replacement, damage results |
| `DESIGNATION` protector (battle) | combat checks | the protector choice as a battle enters |

Cost per transition: one type-table lookup per type bit set; intrinsic
abilities cost what any ability costs. No allocation.

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 300 | Group title | none | `definition` | none |
| 300.1 | The card types | `gx-prog::table` card types | `table` | follows; gx follows (1 scn): `scenarios/205/an-object-with-two-card-types-matches-both-filters.scn` |
| 300.2 | Several card types combine their rules | `gx-prog::table` rows applied per set bit | `table` | follows; gx follows (1 scn): `scenarios/205/an-object-with-two-card-types-matches-both-filters.scn` |
| 300.2a | Land and another type: played only as a land | `gx-view::cast_cand` excludes casting when the land bit is set | `check` | follows; gx follows (1 scn): `scenarios/205/an-object-with-two-card-types-matches-both-filters.scn` |
| 300.2b | Kindred follows its other type | `gx-prog::table` kindred row has no timing of its own | `table` | follows; gx follows (1 scn): `scenarios/308/a-kindred-spell-is-not-a-creature.scn` |
| 301 | Group title | none | `definition` | none |
| 301.1 | Artifacts: sorcery-speed cast | `gx-core::control::cast` (`Timing::Sorcery` gate, `cast.rs:268`); timing set in `gx-compile::layout` (`layout.rs:637`) | `check` | follows: sorcery-speed cast; gx follows |
| 301.2 | Artifact spells resolve onto the battlefield | `gx-core::control::resolve` permanent spell path | `frame` | follows; gx follows |
| 301.3 | Artifact subtypes | `gx-prog::table` subtype sets | `table` | follows; gx n/a |
| 301.4 | No artifact-specific characteristics | none | `definition` | n/a |
| 301.5 | Equipment attaches only to a creature | `gx-core::exec` attach op legality check; the subtype makes a card an Equipment, with or without equip (`gx-compile::mech::attach_kind`) | `check` | follows; gx follows |
| 301.5a | Equipped creature | `gx-compile::filter` atom attached-to | `filter` | follows; gx follows |
| 301.5b | Equipment enters unattached; equip; illegal attachments | `gx-core::exec::attach` and `gx-compile::keyword` equip row; `gx-core::control::sba` (704.5n) for illegal attachments | `check` | partial: an illegal attach moves, then the SBA unattaches |
| 301.5c | An Equipment creature cannot equip (unless reconfigure); an illegal one becomes unattached | `gx-view::sba_cand::attach`; `gx-core::exec` attach check; `gx-core::control::sba`; an Equipment that would equip one of several tokens it made: `SET_OP` code 5 keeps those it can be attached to, and its controller picks one of two or more (`gx-compile::routine::tokens` `line_and_attach`; scenarios `a-real-equipment-that-makes-a-creature-and-a-noncreature-token-asks-nothing`, `a-real-equipment-lists-only-the-creature-tokens-it-made`, `a-real-equipment-that-changed-hands-asks-its-new-controller-which-token`, `a-real-equipment-that-left-the-battlefield-asks-for-no-token`; mutants `AttachKeepsNoncreature`, `AttachAbilityControllerPicks`) | `check` | partial: `host_fits_face` refuses an Equipment creature as the equip attach and the check; one attached already is unattached by 704.5p; reconfigure not built (`scenarios/301/an-equipment-creature-cannot-equip.scn`) |
| 301.5d | Equipment controller is separate from the creature's | `gx-state::store` `CONTROLLER` per object; a control effect on the host leaves it (`scenarios/301/an-equipment-keeps-its-controller-when-its-creature-changes-hands.scn`) | `table` | follows: attaching never writes the Equipment's controller; gx follows |
| 301.5e | Putting an Equipment onto the battlefield attached to an illegal object | `gx-core::exec` move op enters unattached; `ATTACH_TO` stages nothing unless the host fits (`scenarios/301/an-equipment-put-onto-a-land-enters-unattached.scn`) | `op` | follows: a refused attach leaves it unattached, with no "becomes unattached" trigger; gx follows |
| 301.5f | "Equipped creature" means whatever creature it is attached to | `gx-compile::filter` atom attached-to; a non-Equipment source on a creature host (`scenarios/301/a-static-attached-to-follows-a-non-equipment.scn`) | `filter` | follows; gx follows |
| 301.6 | Fortification attaches only to a land | `gx-core::exec` attach op legality check | `check` | follows; gx follows (1 scn): `scenarios/702/fortify-attaches-to-a-land-at-sorcery-speed.scn` |
| 301.7 | Vehicles and crew | `gx-compile::keyword` crew row (702.122) | `compile` | follows; gx follows |
| 301.7a | Vehicle P/T only while a creature | `gx-view::chars` P/T gated by the creature bit | `view` | follows; gx follows |
| 301.7b | A Vehicle that becomes a creature has its printed P/T | `gx-view::chars` reads the layer-0 face's power and toughness once the creature bit holds (CR 301.7a); `gx-front::lower` keeps a real Vehicle's printed size though it is no creature | `view` | follows: gx follows (2 scn): a Vehicle that a spell makes a creature is its printed 3/3 (`scenarios/301/a-crewed-vehicle-has-its-printed-size.scn`); a real mana Vehicle crewed at end of turn is a noncreature artifact again after cleanup, not a dead 0/0 (`scenarios/702/a-real-vehicle-crewed-is-a-noncreature-next-turn.scn`) |
| 302 | Group title | none | `definition` | none |
| 302.1 | Creatures: sorcery-speed cast | `gx-core::control::cast` (`Timing::Sorcery` gate, `cast.rs:268`); timing set in `gx-compile::layout` (`layout.rs:637`) | `check` | follows; gx follows |
| 302.2 | Creature spells resolve onto the battlefield | `gx-core::control::resolve` | `frame` | follows; gx follows |
| 302.3 | Creature subtypes | `gx-prog::table` | `table` | follows; gx follows |
| 302.4 | Only creatures have P/T | `gx-view::chars` | `view` | partial: as 208.3; gx follows (1 scn: `scenarios/302/only-a-creature-has-power-and-toughness.scn`) |
| 302.4a | Power is combat damage dealt | `gx-core::control::combat` | `frame` | follows; gx follows |
| 302.4b | Toughness is damage needed to destroy | `gx-core::control::sba` (704.5g) | `check` | follows; gx follows |
| 302.4c | P/T: printed, then continuous effects | `gx-view::chars` layer 7 | `view` | follows; gx follows (2 scn): `scenarios/302/a-creatures-power-is-its-combat-damage.scn` |
| 302.5 | Creatures attack and block | `gx-core::control::combat` | `frame` | follows; gx follows |
| 302.6 | Summoning sickness | `gx-view::chars` summoning-sick signature bit; `gx-core::control::activate` and `control::combat` checks; a borrowing that ended while the permanent was phased out: `gx-core::control::follow::while_out`; "controlled since the turn began", asked of the active player's permanents alone, is the same bit (mutant `SinceTurnBeganIsAlways`) | `check` | follows; gx follows |
| 302.7 | Marked damage and lethal damage | `gx-core::control::sba` (704.5g) | `check` | follows; gx follows (1 scn): `scenarios/302/a-creatures-toughness-is-its-lethal-line.scn` |
| 303 | Group title | none | `definition` | none |
| 303.1 | Enchantments: sorcery-speed cast | `gx-core::control::cast` (`Timing::Sorcery` gate, `cast.rs:268`); timing set in `gx-compile::layout` (`layout.rs:637`) | `check` | follows; gx follows |
| 303.2 | Enchantment spells resolve onto the battlefield | `gx-core::control::resolve` | `frame` | follows; gx follows (1 scn): `scenarios/301/an-artifact-spell-resolves-onto-the-battlefield.scn` |
| 303.3 | Enchantment subtypes | `gx-prog::table` | `table` | follows; gx n/a |
| 303.4 | Auras attach to what their enchant ability allows | `gx-compile::keyword` enchant row (702.5); a filter asks in `gx-view::chars::worn` whether an Aura is attached to a permanent (mutant `EnchantedPermanentReadsBare` (`eng_lki_counters`)) | `compile` | follows; gx partial (303.4k unbuilt): scenario `a-real-aura-enters-attached-to-what-it-may-enchant` |
| 303.4a | An Aura spell targets per its enchant ability | `gx-compile::keyword` enchant row: target slot, with a controller patch for "you control" or "an opponent controls" (`gx-compile::mech`, `Program::enchant_controller`; `scenarios/303/an-aura-enchants-only-a-creature-its-controller-controls.scn`) | `compile` | follows; gx follows |
| 303.4b | Enchanted object or player | `gx-compile::filter` atom attached-to | `filter` | follows; gx follows |
| 303.4c | An illegally attached Aura goes to the graveyard | `gx-core::control::sba` (704.5m) | `check` | follows; gx follows |
| 303.4d | An Aura cannot enchant itself; an Aura creature enchants nothing | `gx-view::sba_cand::attach` (704.5p unattaches an attached creature, 704.5m then puts the unattached Aura into the graveyard); an attach effect refuses a host equal to its object (`gx-core::exec::attach`; scenario `an-aura-cannot-enchant-itself`, mutant `AuraAttachesItself` (`lo7_more`)); scenario `an-aura-that-is-also-a-creature-enchants-nothing`, mutant `AuraCreatureEnchants` (`lo7_more`) | `check` | not-impl; gx partial: the Aura-creature half and the self-attach half are proven (the latter through a scenario word, 1 scn); no lowering emits it |
| 303.4e | Aura controller is separate from the enchanted object's | `gx-core::control::follow` moves the `gx-state::store` `CONTROLLER` of each object to its own layer-2 controller (`gather` never reads its host's); scenarios `an-aura-keeps-its-controller-when-its-host-is-stolen` and `an-auras-ability-is-activated-by-the-aura-controller-not-the-hosts` (four seats), mutant `AttachedFollowsHostControl` (`rules_r7`) | `table` | unknown; gx follows: a stolen host leaves its Aura's controller alone, and the Aura's own activated ability is offered to the Aura's controller and not to the host's new one; crate tests `gx-core/tests/fx8_leave.rs`, `departure_walks.rs` cite it |
| 303.4f | An Aura entering without being cast: its controller chooses what it enchants | `gx-core::control::choose` as the Aura enters (not a target): a Role token is created attached to the creature chosen for it (`scenarios/111/a-role-token-is-created-attached-to-a-creature.scn`); a token a spell creates attached to its resolved target (`Effect::TokensEnter` with `EnterState::AttachedTo`, staged by `gx-core::exec::attach`; scenario `a-real-spell-creates-a-role-attached-to-its-target`, mutant `TokenEntersUnattached` (`rules_r7`)); when a replacement doubles that creation each added token is attached to the same object (614.1a, `gx-core::replace::tokens`; `scenarios/614/a-real-aura-token-whose-creation-is-doubled-makes-two-attached-tokens.scn`, mutant `DoubledNotAttached`); an Aura card put onto the battlefield by an effect that names no object: `gx-core::act::entering::aura` stages a pending host `Attach` row and the `Replace` frame's entry stage (`gx-core::control::replace::entry`) asks the player it enters under, offering every permanent of any controller that passes `gx-view::sba_cand::attach::host_fits` (protection stops it, shroud does not), or every player still in the game that `player_host_fits` accepts for an Aura that enchants a player (`a-real-aura-put-onto-the-battlefield-enchants-the-opponent-chosen`, `a-real-aura-put-onto-the-battlefield-enchants-its-own-controller`); real producers: every lowered effect that puts a card onto the battlefield; scenario `an-aura-put-onto-the-battlefield-chooses-what-it-enchants` (four seats), engine point `AuraHostNotChosen` (`rules_r7`); an object that enters as a copy of an Aura (707.5) is asked the same way once its copy choice is answered, with the copied face's enchant restriction and colours (`gx-core::act::entering::copying` stages the host row; scenario `a-card-that-enters-as-a-copy-of-an-aura-is-attached-as-it-enters`, four seats, engine point `AuraCopyHostNotChosen`); a token that is a copy of an Aura token is created with no host row, so it is asked the same way (scenario `a-token-copy-of-a-role-is-attached-to-what-its-controller-chooses`, four seats, engine point `TokenCopyHostNotChosen`) | `decision` | follows; gx follows |
| 303.4g | No legal object to enchant: the Aura stays where it is | `gx-core::act::entering::aura` (staging drops a non-spell Aura card's move onto the battlefield when no permanent passes `gx-view::sba_cand::attach::host_fits` for it, tested under the controller it would enter under; from the stack it goes to its owner's graveyard instead); real producers: every lowered effect that puts a card onto the battlefield; scenario `an-aura-put-onto-the-battlefield-with-nothing-to-enchant-stays-where-it-is` (four seats), mutant `AuraEntersWithNothingToEnchant` (`rules_r7`); a copy of an Aura with nothing to enchant is dropped or sent to the graveyard the same way (scenario `a-card-that-enters-as-a-copy-of-an-aura-with-nothing-to-enchant-goes-to-the-graveyard`, engine point `AuraCopyEntersWithNothingToEnchant`); a card picked from cards looked at or revealed that could not enter goes where the cards not taken go (`gx-compile::routine::m1p_look`, `routine::library::look`, scenarios `a-real-revealed-aura-with-nothing-to-enchant-goes-where-a-card-not-put-goes` and `a-real-aura-looked-at-with-nothing-to-enchant-goes-under-with-the-rest`, mutant `PickedCardNotEnteredStays`) | `op` | follows; gx follows: a token copy that would enter as an Aura with nothing to enchant is not created (scenario `a-real-token-copy-of-an-aura-with-nothing-to-enchant-is-not-created`) |
| 303.4h | A non-Aura put onto the battlefield attached enters unattached | `gx-core::exec::library::put_attached` (`PUT_ATTACHED o, seat, host`: an object whose face is no Aura, Equipment or Fortification gets no `Attach` row); scenario `a-non-aura-put-onto-the-battlefield-attached-enters-unattached`, mutant `PutAttachedNonAttachmentAttaches` (`rules_r7`) | `op` | follows; gx partial: the op is built and proven through a scenario word; no gx-front lowering emits `PUT_ATTACHED` for a printed "put onto the battlefield attached to" clause (the living-weapon token attach is `Effect::CreateTokenAndAttach`, not this path) |
| 303.4i | An Aura put onto the battlefield attached illegally stays put | `gx-core::exec::library::put_attached` (`PUT_ATTACHED o, seat, host`: an Aura whose host is undefined, gone, or fails `gx-core::act::entering::aura::fits` stays where it is, or from the stack goes to its owner's graveyard; an Equipment or Fortification with such a host enters unattached, 301.5e); a resolving Aura spell asks the same in `gx-core::control::resolve::finish` (mutant `AuraSpellHostUnasked` (`rules_r7`)); scenarios `an-aura-put-onto-the-battlefield-attached-to-an-illegal-host-stays-where-it-is` and `an-aura-put-onto-the-battlefield-attached-illegally-from-the-stack-goes-to-the-graveyard`, mutant `PutAttachedAuraIllegalHostEnters` (`rules_r7`) | `op` | follows; gx partial: the op is built and proven through a scenario word; no gx-front lowering emits `PUT_ATTACHED`; a token Aura is not created is unbuilt (no effect creates an Aura token attached) |
| 303.4j | Attaching an Aura illegally: it does not move | `gx-core::exec` attach op legality check first | `check` | follows; gx follows |
| 303.4k | An Aura turned face up and attaching | `gx-core::exec` face-up op with attach check | `op` | n/a; gx not-impl: no scenario cites it |
| 303.4m | "Enchanted" means whatever it is attached to | `gx-compile::filter` atom attached-to; a non-Aura source on a creature or a land host (`scenarios/303/a-static-attached-to-follows-a-non-aura.scn`, `a-static-attached-to-follows-a-non-creature-host.scn`) ; "that creature" in a trigger on a step of the enchanted creature's controller is what the Aura is attached to (`gx-front::lower::lanes::m1_z13`, scenario `a-real-aura-destroys-the-creature-that-stayed-home`) | `filter` | follows; gx follows |
| 303.5 | Saga subtype | `gx-compile::layout` Saga chapters (CR 715) | `compile` | n/a; gx not-impl: no scenario cites it |
| 303.6 | Class subtype | `gx-compile::layout` Class levels (CR 717) | `compile` | n/a; gx not-impl: no scenario cites it |
| 303.7 | Role subtype | `gx-prog::table` | `table` | n/a |
| 303.7a | Several Roles from one controller: only the newest stays | `gx-core::control::sba` (704.5z) | `check` | follows; gx follows |
| 304 | Group title | none | `definition` | none |
| 304.1 | Instants: cast any time with priority | `gx-view::cast_cand` timing | `check` | follows; gx follows |
| 304.2 | An instant resolves, then goes to the graveyard | `gx-core::control::resolve` | `frame` | follows; gx follows |
| 304.3 | Spell types | `gx-prog::table` | `table` | follows; gx follows (1 scn): `scenarios/302/a-creature-has-creature-types.scn` |
| 304.4 | Instants cannot enter the battlefield | `gx-core::act::entering` drops a face-up move of an instant card onto the battlefield (CR 400.4a); `gx-core::exec::faces` `create_token` refuses token copies of an instant | `op` | follows; gx follows |
| 304.5 | "Any time they could cast an instant" means priority only | `gx-view::cast_cand` timing | `check` | follows; gx follows |
| 305 | Group title | none | `definition` | none |
| 305.1 | Playing a land is a special action | `gx-core::legal` land play action (CR 116); "whenever you play a land", from any zone (`On::PlaysLand`) or from exile or not from the hand (`On::PlaysLandFrom`, a mask of zones) | `decision` | follows; gx follows |
| 305.2 | One land per turn, raised by effects | `gx-state::store` seat land-play count; `gx-core::control::land` `limit` adds the seat's active `EXTRA_LANDS` rules (`gx-core::control::player_rules`) to one; a land on top of the library or in the graveyard that a static play permission offers is played with the same count (`gx-core::control::cast::origin::top_permit::lands`); "can't play lands" (`CANT_PLAY_LANDS`) makes the limit 0, for a player or for the turn (read in the walk that counts, `land::limit_of`, scenarios `a-real-ban-on-land-plays-wins-over-additional-ones-and-binds-whom-it-names`, `a-real-target-player-cant-play-lands-for-the-turn-alone`), as is a land exiled for its controller to play (`gx-core::control::cast::origin::exile_permit::lands`) | `check`. A resolving ability that gives its controller additional land plays for the turn lowers (`gx-front::lower::player_rule::turn`) to `gx-ir::effect::Effect::TurnRule`, compiles (`gx-compile::routine::turn_rule`) to `GRANT_RULE`, which writes a per-turn `marks::link::TURN_RULE` row owned by the spell or ability that resolves; `land::limit` adds each row of the seat to the permanents' rules whether or not the program has a player rule, two grants add up, and the turn sweep ends them (scenario `a-rule-for-the-turn-gives-additional-land-plays-until-it-ends`, `TurnRuleCountsOnce`; gx-core `tests/turn_rule_readers.rs`); a source already gone when the ability resolves (sacrificed as its cost) still gives the rule, and one permanent activated twice in a turn gives it twice (scenarios `a-permanent-sacrificed-as-the-cost-still-gives-its-land-plays`, `a-permanent-activated-twice-gives-its-land-plays-twice`, `TurnRuleOwnedBySource`) | follows: with one such permanent a second land is played and a third is not offered (`scenarios/305/an-additional-land-each-turn.scn`); a land from the library's top is the turn's land play (`scenarios/305/a-land-on-top-of-the-library-is-the-turns-land-play.scn`); a land exiled this way is played as the turn's land play and uses it (`scenarios/305/a-land-exiled-this-way-is-played-as-the-land-drop.scn`); gx follows (16 scn): `scenarios/305/a-graveyard-land-needs-the-turns-timing.scn` |
| 305.2a | Compare allowed and played land counts | `gx-core::legal` | `check` | follows; gx follows (2 scn): `scenarios/305/a-real-hideaway-land-is-not-offered-when-no-land-play-is-left.scn` |
| 305.2b | No land play when the count is used up | `gx-core::legal` | `check` | follows; gx follows (3 scn): `scenarios/305/a-real-hideaway-land-is-not-offered-when-no-land-play-is-left.scn` |
| 305.3 | No land play outside your own turn | `gx-core::legal` | `check` | follows; gx follows |
| 305.4 | Putting a land onto the battlefield is not playing it | `gx-core::exec` move op; no land-play count, no land-play timing (`rules_scn_vz_b`); "enter without being played" is any entry that is no land play, a return as a duration ends (610.3) too (`cond::CAUSED` with `CAUSED_UNPLAYED`) | `op` | follows; gx follows |
| 305.5 | Land subtypes | `gx-prog::table` | `table` | follows; gx n/a |
| 305.6 | Basic land types give intrinsic mana abilities | the card definition adds one `{T}: Add` ability per basic land type, after the printed ones: `gx-front::lower` `basic_land_abilities` for a card (`intrinsic`) and a token face (`tokens::face`; mutant `TokenBasicLandManaDropped`), the scenario card table's `program::mana` for a `def`; `gx-view::act_sets` (`basic_mana_mask`, `basic_ability_by_routine`) also grants `{T}: Add {W/U/B/R/G}` for basic land subtypes added or set in layer 4, and `printed_lost` takes a printed one away while the permanent is not of its type (a copy that is only an artifact, a creature land an Aura makes an enchantment; mutant `LandTypeManaOutlivesType`) | `table` | follows; gx follows: a land typed by its subtype alone taps for that colour and pays with it (`scenarios/305/a-basic-land-type-gives-its-mana-ability.scn`; a land token too, `a-forest-creature-token-taps-for-green.scn`), and a land gaining a basic type in layer 4 gains its intrinsic mana ability |
| 305.7 | Setting a basic land type removes old types and their abilities | `gx-view::chars` (`subtype::apply` sets `LOST_ALL` and clears printed keywords/protection in layer 4, preserving later layer-6 grants while `Op::RemoveAll` sets `LOST_LAYER6`) and `gx-view::act_sets` (`basic_mana_mask`); scenario `setting-a-basic-land-type-replaces-printed-abilities`, mutant `BasicLandSetKeepsAbilities` (`rules_scn_305_basic`) | `view` | follows; gx follows: setting a land's subtype to basic land type(s) removes its old land types and printed abilities and grants the matching intrinsic mana abilities (`scenarios/305/setting-a-basic-land-type-replaces-printed-abilities.scn`) |
| 305.8 | Basic and nonbasic lands | `gx-compile::filter` atoms | `filter` | follows; gx follows (2 scn): `scenarios/205/only-the-basic-supertype-makes-a-basic-land.scn` |
| 305.9 | Land and another type: played only as a land | `gx-view::cast_cand` | `check` | follows; gx follows |
| 306 | Group title | none | `definition` | none |
| 306.1 | Planeswalkers: sorcery-speed cast | `gx-view::cast_cand` timing | `check` | follows; gx follows |
| 306.2 | Planeswalker spells resolve onto the battlefield | `gx-core::control::resolve` | `frame` | follows; gx follows |
| 306.3 | Planeswalker subtypes | `gx-prog::table` | `table` | follows; gx n/a |
| 306.4 | The old uniqueness rule | none: retired rule, no game effect | `definition` | n/a |
| 306.5 | Loyalty belongs to planeswalkers | `gx-view::chars` | `view` | follows; gx partial (306.5 partial) |
| 306.5a | Loyalty off the battlefield is the printed number | `Program::printed_loyalty`, the loyalty counters the face enters with (CR 306.5b); on the battlefield the loyalty counters (CR 306.5c) | `view` | partial: no engine reader: nothing in the engine, seat view, encoder, server or search asks for a card's loyalty off the battlefield, only the scenario harness's `loyalty` word does (#2162); the scenario shows the harness's reading: a planeswalker card reads 4 in hand and 4 as its counters on the battlefield (`scenarios/306/a-planeswalkers-loyalty-off-the-battlefield-is-printed.scn`) |
| 306.5b | Intrinsic loyalty-counter entry | `gx-front::lower::lanes::m1p_loyalty::intrinsic` gives each planeswalker face an `Ability::Enter` of its printed loyalty in loyalty counters, `gx-compile::enter` compiles it (`scenarios/306/a-real-planeswalker-enters-with-its-printed-loyalty.scn`, wrong compile `PrintedLoyaltyIsOne`); a non-constant printed loyalty refuses `shape:printed loyalty` | `compile` | follows; gx follows |
| 306.5c | Loyalty on the battlefield is its loyalty counters | `gx-view::chars` reads `COUNTERS` | `view` | follows; gx follows |
| 306.5d | Loyalty abilities | `gx-core::control::activate` loyalty timing (CR 606) | `frame` | follows; gx follows (2 scn): `scenarios/606/a-loyalty-ability-waits-for-a-main-phase-and-empty-stack.scn` |
| 306.6 | Planeswalkers can be attacked | `gx-core::control::combat` attackable set | `frame` | follows; gx follows |
| 306.7 | The old redirection rule | none: retired rule, no game effect | `definition` | n/a |
| 306.8 | Damage removes loyalty counters | `gx-core::exec` `DEAL_DAMAGE` results stage (120.3c) | `op` | follows; gx follows |
| 306.9 | 0 loyalty: graveyard | `gx-core::control::sba` (704.5i) | `check` | follows; gx follows |
| 307 | Group title | none | `definition` | none |
| 307.1 | Sorceries: sorcery-speed cast | `gx-view::cast_cand` timing | `check` | follows; gx follows |
| 307.2 | A sorcery resolves, then goes to the graveyard | `gx-core::control::resolve` | `frame` | follows; gx follows |
| 307.3 | Spell types | `gx-prog::table` | `table` | follows; gx follows (1 scn): `scenarios/302/a-creature-has-creature-types.scn` |
| 307.4 | Sorceries cannot enter the battlefield | `gx-core::act::entering` drops a face-up move of a sorcery card onto the battlefield (CR 400.4a); `gx-core::exec::faces` `create_token` refuses token copies of a sorcery | `op` | follows; gx follows |
| 307.5 | "Only as a sorcery" timing | `gx-front::lower::ability` limits (`sorcery`) lowers the restriction, `gx-compile::layout` carries it; `gx-view::cast_cand` and `control::activate` timing; "can cast spells only any time they could cast a sorcery" is a ban on casting (`gx-core::control::cast::ban`, bit `NOT_SORCERY_TIME`; scenario `a-real-creature-keeps-opponents-to-the-time-of-a-sorcery`) | `check` | follows; gx partial (307.5 partial) |
| 307.5a | "Any time a sorcery couldn't have been cast" checks timing only | for a spell its own permission let be cast so: `gx-core::control::cast::flash_for` marks the spell as the cast commits (facts word, `OWN_FLASH`), only when nothing else allowed it, and `cast::origin::rider` writes the delayed trigger of the cleanup step as the permanent enters (scenario `a-real-enchantment-cast-at-the-time-of-a-sorcery-or-by-another-flash-is-not-sacrificed`); the general test, the op `WAS_SORCERY_TIMING`, is declared in `gx-prog::op` and routed as unsupported | `filter` | follows; gx partial: no other wording that asks is read |
| 308 | Group title | none | `definition` | none |
| 308.1 | Kindred cards cast and resolve as their other type | `gx-prog::table` kindred row | `table` | follows; gx follows |
| 308.2 | Kindred subtypes are creature types | `gx-prog::table` subtype sets; scenario `a-kindred-cards-subtypes-are-creature-types`, mutant `KindredSubtypesDropped` (`cr_2_3`) | `table` | follows; gx n/a |
| 308.3 | Tribal was renamed kindred | `gx-front::ogram` reads Oracle types | `front` | follows; gx n/a |
| 309 | Group title | none | `definition` | none |
| 309.1 | Dungeon is a nontraditional card type | `gx-prog::table` | `table` | follows; gx n/a |
| 309.2 | Dungeons start outside the game; venture brings them in | `gx-core::exec` venture op (CR 701) | `op` | follows; gx partial: `VENTURE` brings a dungeon from the program's list into the command zone (`scenarios/701/a-first-venture-puts-a-dungeon-in-the-command-zone-and-enters-room-1.scn`); a game with a venture card lists the real dungeons (`gx-front::lower::dungeon::outside`) |
| 309.2a | Venturing with no dungeon: choose one from outside the game | `gx-core::control::choose` | `decision` | follows; gx partial: a venture with no dungeon asks among the free ones and takes the only one unasked (`scenarios/701/a-first-venture-puts-a-dungeon-in-the-command-zone-and-enters-room-1.scn`, `scenarios/701/a-venture-from-the-bottom-room-starts-a-new-dungeon.scn`, `scenarios/309/four-players-each-hold-a-real-dungeon-of-their-own.scn`) |
| 309.2b | The dungeon goes to the command zone | `gx-state::zone` | `event` | follows; gx partial: the dungeon is a card in its venturer's command zone, one object per seat (`scenarios/701/a-first-venture-puts-a-dungeon-in-the-command-zone-and-enters-room-1.scn`, `scenarios/701/each-player-holds-a-dungeon-of-their-own.scn`) |
| 309.2c | Dungeons are not permanents, cannot be cast, stay in the command zone | `gx-view::cast_cand` exclusion; `gx-core::exec` move op refuses | `check` | follows; gx partial: a dungeon lies in the command zone and leaves it as it is completed; no scenario tries to cast or move one |
| 309.2d | Only venture can bring a dungeon in | `gx-core::exec` move op refuses others | `op` | n/a; gx partial: `VENTURE` is the only op that takes from the list of dungeons |
| 309.3 | One dungeon per player in the command zone | `gx-core::exec` venture op | `op` | follows; gx partial: a seat holds one dungeon, and a venture from the bottom room replaces it (`scenarios/701/a-venture-from-the-bottom-room-starts-a-new-dungeon.scn`, `scenarios/701/each-player-holds-a-dungeon-of-their-own.scn`, `scenarios/309/four-players-each-hold-a-real-dungeon-of-their-own.scn`) |
| 309.4 | Rooms and the venture marker | `gx-compile::layout` room graph table; `gx-state::store` marker per seat | `table` | follows; gx partial: the marker is the seat facts `DUNGEON` and `ROOM`, the room graph `Program::dungeons` (`scenarios/701/a-venture-along-a-single-arrow-asks-nothing.scn`); room abilities trigger as the marker enters (309.4c) |
| 309.4a | The marker starts on the top room | `gx-core::exec` venture op | `op` | follows; gx partial: a new dungeon's marker starts on its first room (`scenarios/701/a-first-venture-puts-a-dungeon-in-the-command-zone-and-enters-room-1.scn`) |
| 309.4b | Room names are flavour | none | `definition` | follows; gx n/a |
| 309.4c | Room abilities trigger when the marker enters the room | `gx-core::trigger::room` on `Designate` of the venture marker's room | `index` | follows; gx follows (real dungeons, room by room: `scenarios/309/a-real-venture-plays-all-rooms-*`; `scenarios/309/a-real-room-ability-is-countered-and-the-marker-stays.scn`) |
| 309.5 | Venture moves the marker | `gx-core::exec` venture op | `op` | follows; gx partial: `VENTURE` moves the marker (`scenarios/701/a-venture-along-a-single-arrow-asks-nothing.scn`) |
| 309.5a | Venture: move to the next room | `gx-core::exec` venture op, choice when the room branches | `op` | follows; gx partial: along one arrow with no choice, and a choice among two or more (`scenarios/701/a-venture-along-a-single-arrow-asks-nothing.scn`) |
| 309.5b | Venture at the bottom: start a new dungeon | `gx-core::exec` venture op | `op` | follows; gx partial: from the bottom room a new dungeon starts (`scenarios/701/a-venture-from-the-bottom-room-starts-a-new-dungeon.scn`) |
| 309.6 | A completed dungeon is removed (a state-based action) | `gx-core::control::sba` (704.5t) | `check` | follows; gx follows |
| 309.7 | Completing a dungeon | `gx-state::event` `ZoneMove` of the dungeon out of the game, and the seat fact `DUNGEONS_DONE`; read by `gx-ir` `Expr::DungeonsCompleted` (`GET #DUNGEONS_DONE`; engine point `DungeonsDoneReadsZero`), the test that the controller has completed a dungeon being `Compare(DungeonsCompleted(you), Ge, 1)` | `event` | follows; gx follows (`scenarios/309/a-completed-dungeon-is-read-by-the-seats-completed-count.scn`); the static-condition reading and the trigger on completing a dungeon are open (#3495 part 5) |
| 310 | Group title | none | `definition` | none |
| 310.1 | Battles: sorcery-speed cast | `gx-view::cast_cand` timing | `check` | follows; gx follows |
| 310.2 | Battle spells resolve onto the battlefield | `gx-core::control::resolve` | `frame` | follows; gx follows |
| 310.3 | Battle subtypes | `gx-prog::table` | `table` | follows; gx n/a |
| 310.4 | Defense belongs to battles | `gx-view::chars` | `view` | follows; gx partial (310.4 partial) |
| 310.4a | Defense off the battlefield is the printed number | `Program::printed_defense`, the defense counters the face enters with (CR 310.4b); on the battlefield the defense counters (CR 310.4c) | `view` | partial: no engine reader: nothing in the engine, seat view, encoder, server or search asks for a card's defense off the battlefield, only the scenario harness's `defense` word does (#2162); the scenario shows the harness's reading: a battle card reads 5 in hand and 5 as its counters on the battlefield (`scenarios/310/a-battles-defense-off-the-battlefield-is-printed.scn`) |
| 310.4b | Intrinsic defense-counter entry | `gx-compile::layout` intrinsic entry replacement on the face; for a real card `gx-front::lower::lanes::m1p_loyalty::intrinsic_defense` lowers the printed defense to an `Ability::Enter` of `Counter::Defense` (`scenarios/310/a-real-battle-enters-with-its-printed-defense.scn`) | `compile` | follows; gx follows |
| 310.4c | Defense on the battlefield is its defense counters | `gx-view::chars` reads `COUNTERS` | `view` | follows; gx follows |
| 310.5 | Battles can be attacked | `gx-core::control::combat` attackable set | `frame` | follows; gx follows |
| 310.6 | Damage removes defense counters | `gx-core::exec` `DEAL_DAMAGE` results stage (120.3h) | `op` | follows; gx follows (1 scn): `scenarios/310/a-battle-is-attacked-and-loses-defense.scn` |
| 310.7 | A Siege at 0 defense with no pending trigger: graveyard | `gx-view::sba_cand` `SIEGE_DEFENSE`; `gx-core::control::sba` (704.5v) trigger filter | `check` | follows; gx follows |
| 310.8 | A non-Siege battle at 0 defense: graveyard | `gx-core::control::sba` (704.5w) | `check` | follows; gx follows |
| 310.9 | Each battle has a protector | `gx-state::store` `DESIGNATION` protector (`Slot.cmdr` bits 2-5) per battle object | `table` | follows; gx follows (2 scn): `scenarios/310/non-siege-battle-enters-with-controller-as-protector.scn` |
| 310.9a | The protector is chosen as the battle enters | `gx-core::control::resolve` as it enters (`Designate` `PROTECTOR`) | `decision` | deviates: non-Siege protector choice; gx follows (3 scn) |
| 310.9b | Who may attack a battle | `gx-core::control::combat` attack legality | `check` | follows; gx follows |
| 310.9c | Only the protector's creatures block its attackers | `gx-core::control::combat` block legality | `check` | follows; gx follows |
| 310.9d | "Defending player" for a battle means its protector | `gx-core::control::combat` defending-player resolution | `frame` | follows; gx follows (scenario `siege-protector-blocks-as-defending-player`) |
| 310.9e | "The player who protects" means the protector | `gx-prog::filter` `atom::PROTECTOR` reads the source battle's `PROTECTOR` designation (the scenario DSL's `where protector-controls`); the tester fills `FilterCx::protector` from the source slot | `filter` | follows: gx follows (1 scn): a Siege's own ability counts only the creatures of the opponent that protects it (`scenarios/310/the-player-who-protects-it-means-its-protector.scn`) |
| 310.9f | One protector at a time | `gx-state::store` single field (`Slot.cmdr` bits 2-5) | `table` | follows; gx follows (scenario `a-new-protector-replaces-the-old-one`) |
| 310.9g | The protector survives losing the battle type or becoming a copy | `gx-state::store` `Slot.cmdr` keeps the protector bits 2-5 across every layer change: no layer part writes them | `table` | follows: gx follows (1 scn): a Siege that becomes a copy of a creature is no battle and keeps the protector it entered with (`scenarios/310/a-battle-keeps-its-protector-when-it-stops-being-a-battle.scn`) |
| 310.10 | A battle cannot be attached | `gx-core::exec` attach check; `gx-core::control::sba` attachment checks | `check` | follows; gx follows |
| 310.11 | No legal protector: the controller chooses again | `gx-core::control::sba` (704.5x, 704.5y) and `gx-core::control::leave` departure clear | `check` | partial: re-choice |
| 310.12 | Siege subtype | `gx-prog::table` | `table` | n/a |
| 310.12a | A Siege's protector is an opponent | `gx-core::control::resolve` and `gx-core::control::sba` filtered to opponents | `decision` | follows; gx follows |
| 310.12b | Siege intrinsic defeat trigger | `gx-core::trigger::siege` intrinsic defeat trigger (up to 16 Sieges per batch, a counted stall beyond; defense added in the batch counts); `gx-core::control::cast` transformed cast | `index` | follows; gx follows |

## How the reference engines do it

![CR 300 to 310: gorge follows per group: 300 4 and 5; 301 12 and 16; 302 9 and 11; 303 13 and 21; 304 5 and 6; 305 11 and 12; 306 10 and 14; 307 6 and 7; 308 3 and 4; 309 15 and 17; 310 20 and 25 (gorge follows, ids in the group).](img/300-310-card-types-2.svg)

Bars: ids gorge follows; line: ids in the group.

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`attach.go#Engine.attachmentSBAs`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/attach.go), [`aura_entry.go#auraEntryGate`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/aura_entry.go), [`replacement_etb.go#Engine.rechooseDepartedBattleProtector`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/replacement_etb.go) | follows 109 of 138, partial 6, deviates 1, not-impl 1, unknown 1, n/a 9 | 301.5b, 303.4j: an illegal attach moves first and the SBA cleans up, where the CR says it does not move. 310.9a deviates on the non-Siege protector choice. 303.4d and 310.10 not implemented. |
| Forge | [`CardFactoryUtil`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/card/CardFactoryUtil.java) | not established | Cites 301, 303, 304, 305 and 307 a handful of times; behaviour not read for this doc. |
| XMage | [`SubType.canGain`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/constants/SubType.java#L727) | not established for these groups | Only 303 and 305 are cited (two ids each); attachment rules not read. |
| phase.rs | [`layers.rs`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/layers.rs#L317) | not established | Cites 310 for 19 ids and 309 for 10; behaviour not read for this doc. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 8 rows</summary>

| Scenario | Proves |
|---|---|
| Move an Aura onto a creature it cannot enchant: it stays where it was | 303.4j |
| An Aura put onto the battlefield from the graveyard: its controller chooses what it enchants; hexproof does not stop it | 303.4f |
| An Equipment that becomes a creature falls off | 301.5c |
| An artifact land in hand cannot be cast | 300.2a, 305.9 |
| A planeswalker enters with its printed loyalty; a copy of it enters with the copied number | 306.5b |
| A Siege at 0 defense with its own trigger pending stays until the trigger leaves the stack | 310.7 |
| A battle's protector leaves the game: its controller picks a new one | 310.11 |
| Venture from the bottom room: the dungeon is completed and a new one starts | 309.5b, 309.6 |

</details>
