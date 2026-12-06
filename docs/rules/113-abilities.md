# CR 113 Abilities

An ability is an `AbilityRec` in the program: its kind (spell, activated,
triggered, static, mana, loyalty), the zones it functions in, and routine ids
for its cost, condition and effect. The zone rules of CR 113.6 compile into
each record's zone mask once, so no frame decides at run time where an
ability works. Abilities granted or removed by effects are layer-6 records in
`ce`. Mechanisms: [IR, program and filters](../hld/02-ir-program-filters.md),
[continuous effects and layers](../hld/06-layers.md),
[triggered abilities](../hld/08-triggers.md). Terms: [glossary](../glossary.md).

## Mechanism

```mermaid
flowchart TB
  IR["gx-ir Ability"] --> K{"kind"}
  K -- spell --> S["spell record"]
  K -- activated --> A["activated record"]
  K -- triggered --> T["triggered record"]
  K -- static --> ST["static record"]
  K -- keyword --> KW["keyword contract"]
  S & A & T & ST & KW --> Z["set zone mask"]
  Z --> P[("program ability table")]
  P --> V["chars ability list"]
```

A spell record works on the stack; an activated record holds its cost routine and
timing; a triggered record its event kind and filter; a static record a `ce`
template, a restriction check or a replacement. A keyword contract expands into
abilities, statics, replacements, checks and cast options. The zone mask follows
113.6 (default by card type, stated zones, the cost- and cast-modifying exceptions),
and `gx-view::chars` lists each object's printed abilities plus layer-6 grants
minus removals.

| Facet | Read | Written |
|---|---|---|
| `CHARS_ABILITIES` | by `cast_cand`, `trig_index`, `repl_index` | by `ce` layer 6 through `derive` |
| `ZONE` of the source | every zone-mask test | no |

Cost per transition: a zone-mask test is one AND of the object's zone bit with
the record's mask. No allocation: ability lists in `chars` are spans into the
program plus a fixed per-object grant list.

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 113 | Group title | none | `definition` | none |
| 113.1 | An ability is one of three things | `gx-ir::ability` | `definition` | follows: ability IR categories |
| 113.1a | A characteristic that lets an object affect the game; granted abilities | `gx-ir::ability`, granted through `gx-view::ce` layer 6 | `front` | follows |
| 113.1b | An ability a player has | `gx-front::lower::player_rule` lowers a seat rule, `gx-compile::player_rule` compiles it; `gx-state::store` seat ability grants (a player's `ce` records) | `view` | follows |
| 113.1c | An activated or triggered ability on the stack is an object | `gx-state::store` stack object with an ability ref | `table` | follows |
| 113.2 | Abilities affect their object, other objects or players | `gx-ir::effect` | `definition` | follows |
| 113.2a | Beneficial or detrimental | none: no rules consequence | `definition` | follows |
| 113.2b | Additional and alternative costs are abilities of the card | `gx-compile::keyword` cast options; `gx-ir::cost` | `compile` | follows |
| 113.2c | One ability per paragraph; keyword lines; each instance functions independently | `gx-front::ogram` (paragraph split), `gx-compile::keyword` instances column; each instance of a keyword counted by `gx-core::trigger::keyword::instances` (printed, each layer-6 grant, each keyword counter); scenario `printed-and-granted-flanking-each-trigger`, mutant `FlankingOneInstance` (`eng_title_d`) | `front` | follows |
| 113.2d | One-shot and continuous effects, replacement and prevention | `gx-ir::effect` | `definition` | follows |
| 113.3 | Four general categories | `gx-ir::ability` kinds | `definition` | follows |
| 113.3a | Spell abilities | `gx-compile::routine` effect routine on the spell (`scenarios/113/what-each-ability-category-does.scn`, `SpellAbilityDoesNothing`) | `compile` | follows |
| 113.3b | Activated abilities: cost and effect, activation instructions | `gx-core::control::activate`, cost and timing in `AbilityRec` (`scenarios/113/what-each-ability-category-does.scn`, `ActivatedAbilityDoesNothing`) | `frame` | follows |
| 113.3c | Triggered abilities: trigger condition and effect | `gx-core::trigger` with `gx-view::trig_index` (`scenarios/113/what-each-ability-category-does.scn`, `TriggeredAbilityDoesNothing`) | `index` | follows |
| 113.3d | Static abilities create continuous effects | `gx-view::ce` from static records | `view` | follows |
| 113.4 | Mana abilities follow special rules | `gx-core::mana` (CR 605; `scenarios/113/what-each-ability-category-does.scn`, `ManaAbilityUsesStack`) | `op` | follows |
| 113.5 | Loyalty abilities follow special rules | `gx-core::control::activate` loyalty timing (CR 606); scenarios `a-planeswalker-activates-only-one-loyalty-ability-per-turn`, `a-loyalty-ability-waits-for-a-main-phase-and-empty-stack`, mutant `LoyaltyRestrictionsDropped` (`cr_60`) | `frame` | follows; gx partial: the loyalty timing and once-per-turn limit are built in `gx-core::control::activate` and proven, but no lowering emits a loyalty ability (`gx-front::lower::lanes::m1p_loyalty` is a stub; queued as M1P-9), so only scenario-built planeswalkers reach it |
| 113.6 | Where abilities function by default | `gx-compile::layout` zone mask per `AbilityRec`; a replacement that works in every zone (`gx-view::repl_index::everywhere`: an entry whose affected filter is `SELF_ANYWHERE` is listed for its source in any zone, and `gx-core::replace::numbering_ok` counts it there; M1P-8b, test `zone_replacements` `the_entry_numbering_holds_in_every_zone`, scenario `to-the-graveyard-from-anywhere-shuffles-instead`, Oracle ids 1b09d0cf and 2d7e00b6) | `compile` | partial: a spell's static functions on the battlefield unless it names the stack |
| 113.6a | Characteristic-defining abilities function everywhere | `gx-compile::cda::count_part` emits the CDA op `SetPtCount` (scenario `a-characteristic-defining-size-works-in-the-graveyard`); `gx-compile::layout` zone mask all; `gx-view::chars` applies CDAs in every zone | `compile` | none: no row; gx follows: CDAs read in every zone (`gx-view::chars::base`, `ce::part::codes` every-zone); scenario `changeling-has-every-creature-type-in-all-zones` |
| 113.6b | An ability that names its zones works only there | `gx-ir::scoped` wraps the ability with its zone (a hand or a graveyard); `gx-compile::cycling` sets `AbilityRow.zone` (1 a hand, 2 its owner's graveyard: a graveyard scope, and unearth, `gx-compile::cycling::unearth`); `gx-core::control::activate::hand` offers it from that zone alone (`zone_ok`); scenarios `cycling-works-only-from-a-hand`, `a-real-unearth-card-returns-from-the-graveyard-for-one-turn`, `a-real-graveyard-ability-works-only-from-its-owners-graveyard` (mutants `GraveyardAbilityAnywhere`, `YardAbilityFromHand`); a triggered ability scoped to the graveyard sets `TriggerRow.zone` 2 (`gx-compile::cycling::yard_triggers`), served as `Program::trigger_zone`, and `gx-view::trig_index::rebuild` lists it for a card in its owner's graveyard and never on the battlefield: scenario `a-real-graveyard-trigger-works-only-from-its-owners-graveyard` (mutant `GraveyardTriggerUnlisted`) | `compile` | none: no row; gx follows: a hand ability (cycling) works only from its owner's hand and a graveyard ability (unearth) only from its owner's graveyard (test `w11_cycling`); an activated or triggered ability that says it works from its owner's graveyard lowers to a graveyard scope, and the trigger is controlled by the card's owner (CR 108.4a, 603.3a); a scoped ability of another zone, or a static one in a graveyard, refuses by name (`shape:scoped graveyard static`, M1P-20b) |
| 113.6c | An ability that names zones it does not work in works everywhere else | `gx-compile::layout` zone mask complement | `compile` | none: no row; gx not-impl: no lowered ability names zones it does not work in; such a scope refuses `Ability::Scoped` |
| 113.6d | Alternative or modified cost of that object works where it could be cast | `gx-compile::keyword` cast option, zone mask = cast zones; scenario `an-alternative-cost-works-as-the-spell-is-cast`, mutant `AlternativeCostPartsDropped` (`gx-front::lower::casting`, `cr_compile_d`) | `compile` | none: no row; gx follows: cast options read on the stack (`gx-compile::keyword`, `gx-core::control::cast`); scenarios `an-alternative-cost-replaces-the-mana-cost`, `modifiers-and-additional-costs-apply-to-an-alternative-cost` |
| 113.6e | Restrictions on how the object is played work where it could be played | `gx-compile::casting` `Casting::ReduceSelf` row, read where the card is cast from by `gx-core::control::cast::origin::listed_reduction` (every cast listing) and on the stack by the cost total; scenario `a-cost-reducer-in-hand-reduces-only-its-own-spell`, mutant `OwnReductionNotInHand` (`rules_r6`) | `compile` | none: no row; gx follows: the card's own cost reduction works in the hand and on the stack; timing restrictions read where the card is cast from (`gx-view::cast_cand`) |
| 113.6f | Changes to where the object can be cast from work everywhere | `gx-core::control::cast::origin` (the graveyard cast of a card with its own permission); produced by `gx-front::lower::casting` and `gx-compile::casting` (flashback) | `compile` | none: no row; gx follows: the flashback permission works from the graveyard (`gx-core::control::cast::origin`); the graveyard is the one zone an object's own ability opens; scenarios `an-ability-that-allows-a-cast-from-another-zone-works-in-that-zone` |
| 113.6g | "Can't be countered" or "can't be copied" works on the stack | `gx-compile::layout::abilities` sets the face row's `cant_be_countered` from a real card's `Ability::CantBeCountered`, served as `Program::cant_be_countered`; `gx-core::exec::zone_ops` reads it as a counter effect resolves against the spell on the stack: scenario `a-real-cant-be-countered-ability-works-on-the-stack` (engine point `CantBeCounteredIgnored`) | `check` | none: no row; gx partial: "can't be countered" follows on a real card (1 scn); "can't be copied" is not lowered (hold brief RS-113-6g-cant-be-copied) |
| 113.6h | Abilities that modify how the object enters work as it enters | `gx-core::act::entering` entering modifiers (a `Program::entry` row, read from the entering object's definition), with `gx-core::replace`; produced by `gx-compile::enter` | `index` | none: no row; gx follows: an entry modifier is applied to the entering move, so the object arrives already changed (`gx-core::act::entering`; producer `gx-compile::enter`); scenarios `an-ability-that-changes-how-it-enters-works-as-it-enters` |
| 113.6i | "Counters can't be put on it" also works as it enters | `gx-core::replace` entering check | `check` | none: no row; gx not-impl: no "counters can't be put on" ability is lowered |
| 113.6j | An activated ability whose cost cannot be paid on the battlefield works where it can be paid | `gx-front::lower::cycling` scopes a real card's activated ability whose cost discards the card to a hand, `gx-compile::cycling` sets `AbilityRow.zone` 1, and `gx-core::control::activate::hand` offers it from its owner's hand (`zone_ok`); a graveyard ability whose cost exiles the card from there works from its owner's graveyard (CEN-4a): scenario `a-real-discard-this-card-ability-works-only-from-a-hand` (engine point `HandAbilityBattlefieldOnly`) | `compile` | none: no row; gx follows on a real card (1 scn) |
| 113.6k | A trigger condition that cannot trigger from the battlefield works where it can | `gx-compile::layout` zone mask from the event kind; a spell's own cast row listed on the stack (`gx-view::trig_index::stack_rows`), produced for printed "when you cast this spell" abilities by `gx-front::lower::cycling`: scenario `a-real-when-you-cast-this-spell-trigger-resolves-before-the-spell`, mutant `OwnCastStackRowUnlisted` | `compile` | none: no row; gx partial: leaves-the-battlefield triggers look back (scenario `another-creature-dies-looks-back`) and cycling triggers hear from the hand; a spell's own cast trigger works from the stack (`gx-view::trig_index::stack_rows`): cascade (CR 702.85a), and any printed "when you cast this spell" ability, which `gx-front::lower::cycling` lowers from its stack scope to a plain triggered ability; a triggered ability that works from its owner's graveyard is lowered as a graveyard scope (113.6b); one that works from a hand is not lowered |
| 113.6m | An ability that moves its object out of a zone works only there | `gx-compile::cycling` row zone from the scope (1 a hand, 2 its owner's graveyard); `gx-core::control::activate::hand::zone_ok` offers the ability from that zone alone: scenario `a-real-graveyard-ability-works-only-from-its-owners-graveyard` (a real card whose effect returns it from its owner's graveyard is not offered from the battlefield or a hand; engine point `GraveyardAbilityAnywhere`) | `compile` | none: no row; gx follows on a real card (1 scn) |
| 113.6n | Deck-construction abilities work before the game | `gx-prog::format::deck` `copies` reads a card's own copy limit (`DeckFacts::copy_limit`) in the deck check before the game; scenario `a-cards-own-deck-rule-works-before-the-game` (four seats, setup word `copy-limit`), mutant `OwnCopyLimitIgnored` (`cr_8_903`) | `check` | none: no row; gx partial: proven on the deck check through the scenario word `copy-limit`; no producer (`gx-compile::layout::deck_facts` sets no copy limit; queued as RS-113-6n); the banned and restricted sentence has no scenario |
| 113.6p | Abilities of emblems and command-zone cards work in the command zone | `gx-view::emblem` (`functions`, `static_zones`, read by `trig_index` and `ce`); scenarios `an-emblems-static-ability-works-in-the-command-zone`, `an-emblems-triggered-ability-works-in-the-command-zone`, mutant `EmblemInert` (`cr2_tokens`) | `compile` | none: no row; gx partial: emblem abilities work in the command zone and are proven, but no real producer yet (gx-compile lowers `Effect::CreateEmblem` as not built; queued as M1P-9), so scenario words only; no plane, vanguard, scheme or conspiracy cards |
| 113.7 | The source of an ability | `gx-core::control::activate` (an activated ability's stack object names its source) and `gx-core::trigger` (a pending trigger row names its source); the stack object's source ObjRef in `gx-state::store` | `table` | none: no row; gx follows: every game's activation and trigger path names the source; scenarios `the-source-of-an-activated-ability-is-the-object-that-was-activated`, `the-source-of-a-triggered-ability-is-the-object-whose-ability-triggered` |
| 113.7a | An ability on the stack is independent of its source; LKI for the source | `gx-state::store` LKI record referenced by the ability object; `gx-core::act::lki` gives every holder of a departure a reference on the source's shared `Lki` row (`SourceLki`) | `table` | follows: an ability object's stack exit is not a card changing zones |
| 113.8 | Controller of an activated or triggered ability on the stack | `gx-core::control::activate` (an activated ability's stack object takes its activator as controller, `identity::stack_controller`; scenario `an-activated-ability-is-controlled-by-the-player-who-activated-it`, mutant `ActivatedAbilityOwnerControls`, `rules_r6`) and `gx-core::trigger` (a pending trigger row holds the source's controller at event time; scenario `a-pending-trigger-belongs-to-its-sources-controller`, mutant `PendingTriggerOwnerControls`, `rules_scn_107_112`) | `frame` | none: no row; gx follows: an activated ability is its activator's and a triggered one is its source's controller's at trigger time; the clause for a source with no controller (its owner) is reached by no lowering, since triggers are built only for battlefield sources |
| 113.9 | Abilities on the stack are not spells; counter-ability effects | `gx-core::exec` counter op reads the stack object kind; scenario `a-countered-triggered-ability-never-resolves`, mutant `CounterIgnoresAbilities` (`eng_title_d`) | `op` | none: no row; gx follows: `COUNTER` pops an ability off the stack (`gx-core::exec`, `PopStack` cause `Counter`); scenario `a-countered-echo-trigger-does-not-ask-again` |
| 113.10 | Effects add or remove abilities | `gx-view::ce` layer 6 | `view` | none: no row; gx follows: grants and removals in layer 6 (`gx-view::chars::granted`), and a static or a resolving effect that grants a triggered ability has a producer (`gx-front::lower::grant`, `gx-compile::layout::granted`); scenario `an-effect-removes-the-abilities-a-later-one-grants`; tests `granted_trigger`, `granted_trigger_effect` |
| 113.10a | An added activated ability keeps its activation instructions | `gx-compile::keyword` template carries timing and limits | `compile` | none: no row; gx follows: a static or a resolving effect that grants a non-mana activated ability compiles its row after the card's own (`gx-compile::layout::granted`, `GrantActivated`), and the granted-to object's controller activates it in its own index space (`gx-view::act_sets::ability_at`); a granted mana ability is a mana row too (a choice of mana types one row per type, as a printed one), and the mana scans read granted indices (`gx-core::control::activate::plain::ability_in`); scenarios `a-real-aura-grants-an-ability-its-creatures-controller-activates`, `a-real-spell-grants-an-ability-until-end-of-turn`, `a-real-granted-ability-and-a-later-loss-of-all-abilities`, `a-real-static-grants-lands-a-mana-ability-that-pays`, `a-real-granted-mana-ability-on-a-creature-waits-out-sickness`, `a-real-spell-grants-lands-a-mana-ability-until-end-of-turn`, `a-real-aura-makes-a-land-with-only-its-granted-mana-ability`; test `granted_ability` |
| 113.10b | Removing an ability removes all instances | `gx-view::chars` layer 6 removal by ability identity | `view` | none: no row; gx follows: `RemoveAll` drops every grant recorded so far (`gx-view::chars::granted`); scenario `an-effect-removes-the-abilities-a-later-one-grants`; test `granted_triggers` |
| 113.10c | Add and remove of the same ability: timestamp order | `gx-view::ce` layer 6 timestamp order (CR 613.7) | `view` | none: no row; gx follows: grants and removals apply in timestamp order (`gx-view::chars::granted`); scenario `an-effect-removes-the-abilities-a-later-one-grants` |
| 113.11 | "Can't have" an ability | `gx-view::chars` layer 6 final filter after grants | `view` | none: no row; gx not-impl: no "can't have" effect is lowered |
| 113.12 | Setting a characteristic is not granting an ability | `gx-ir::effect` keeps "is" (characteristic set) and "has" (grant) as different IR nodes; scenario `a-characteristic-set-survives-losing-all-abilities`, mutant `RemoveAllStripsSetColours` (`gx-view::chars`, `eng_title_d`) | `front` | none: no row; gx follows (code read): characteristic-setting parts (layers 4, 5, 7) are separate from grants, and `RemoveAll` drops grants only (`gx-view::chars::granted`) |

## How the reference engines do it

```mermaid
xychart-beta
  title "CR 113: rule ids (of 42) each engine's source names"
  x-axis ["gorge rows", "phase.rs cites", "XMage cites", "Forge cites"]
  y-axis "rule ids" 0 --> 42
  bar [18, 31, 2, 1]
```

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`ir.go#SA`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/cards/ir.go#L11) | follows 17 of 18 rows, partial 1, 23 ids without a row | 113.6 partial: a spell's static ability functions on the battlefield unless its script names the stack. 113.6a to 113.6p and 113.7 to 113.12 have no rows. |
| Forge | [`AbilityFactory.getAbility`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/ability/AbilityFactory.java#L200) | not established | Ability kinds come from the script prefix (spell, activated, sub-ability), each built into a `SpellAbility`; zone rules were not traced. |
| XMage | [`CyclingAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/CyclingAbility.java#L23) | 113.6j correct for cycling; others not established | Each ability object names its zone in its constructor: cycling is built with the hand zone, which is where its cost can be paid. |
| phase.rs | [`keywords.rs`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/keywords.rs#L518) | not established | Cites 113.6b 218 times and 113.7a 216 times; keyword abilities are synthesised into ordinary activated abilities at load. Zone behaviour not traced. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 6 rows</summary>

| Scenario | Proves |
|---|---|
| A creature card with a CDA in the graveyard has its defined power for a "power 3 or greater" check | 113.6a |
| A card's "you may cast this from your graveyard" ability works from the graveyard and nowhere else | 113.6f, 113.6b |
| Destroy the source of an activated ability on the stack: it still resolves using LKI | 113.7a |
| Two effects add and remove flying; the later timestamp wins | 113.10c |
| "Can't have flying" beats a later flying grant | 113.11 |
| A spell that counters activated abilities cannot target a spell | 113.9 |

</details>
