# CR 701 Keyword actions: moving cards, casting and playing

Most keyword actions that move objects are one event kind, `ZoneMove`, with a
`cause` byte (destroy, sacrifice, discard, mill, counter, exile), so
replacement effects and triggers match one kind and filter on the flag.
Keyword actions that are bundles (investigate, recruit, forage) are planned to
be expanded by compile into routines of plain ops; incubate is exercised as raw
ops plus a double-faced token face without `gx-compile::keyword` lowering or a
`gx-ir` word yet. Casting and activating as keyword actions push the `Cast` or
`Activate` frame. Mechanisms:
[events, journal and determinism](../hld/03-events-journal.md),
[casting, activating and resolving](../hld/05-cast-resolve.md),
[store, identity and zones](../hld/01-store-identity-zones.md). Terms:
[glossary](../glossary.md). The other keyword-action groups:
[counters and designations](701-counters-and-marks.md),
[information](701-information.md), [choices and faces](701-choices-and-faces.md).

## Mechanism

![Flow for CR 701 from move op to routine of events: 9 boxes, coloured steps, decisions and stores.](img/701-moving-cards-1.svg)

The move ops are `DESTROY`, `SACRIFICE`, `DISCARD`, `MILL`, `COUNTER` and
`EXILE`; each calls `act` with a `ZoneMove` carrying its cause, and a
regeneration shield replaces a destroy with its three events. Bundles such as
investigate, incubate and recruit compile to routines of `ZoneMove` cause
`Create`, `Draw` and discard ops.

| Facet | Read | Written |
|---|---|---|
| `ZONE`, `CONTROLLER` | filters, `repl_index` | `ZoneMove` |
| `SHIELDS` regeneration shields | `repl_index` (`routine::REGENERATE`) | `ShieldAdd`, `ShieldUse` |
| `COUNTERS`, `DAMAGE`, `TAPPED` | none | regeneration's replacement events |

Cost per transition: one `repl_index` probe and one `trig_index` probe per
moved object; a mill of N cards is one event batch. No allocation.

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 701 | Group title | none | `definition` | none |
| 701.1 | Keyword actions are specialised verbs | `gx-ir::effect` keyword-action vocabulary | `front` | n/a |
| 701.2-701.2a | Activate: put an activated ability on the stack and pay its costs | `gx-core::control::activate` | `frame` | follows; gx follows (1 scn) |
| 701.5-701.5b | Cast: take a spell, put it on the stack, pay its costs | `gx-core::control::cast` | `frame` | n/a; gx follows (1 scn) |
| 701.6-701.6b | Counter: cancel a spell or ability; a countered spell goes to the graveyard | `gx-state::event` `ZoneMove` stack to graveyard, cause Counter; `PopStack` for abilities; `gx-compile::routine` `COUNTER` from `gx-ir::Effect::Counter` | `event` | follows; gx follows (2 scn) |
| 701.7-701.7c | Create a token | `gx-state::event` `ZoneMove` cause Create (a new token slot onto the battlefield) through `repl_index` | `event` | partial: Clone and Animate entry replacements skipped on tokens; gx follows (2 scn); gx partial; open subrules: 701.7c (701.7c is `n/a` in `scenarios/unobservable.txt`); 701.7b follows: an entry grant tests the entering object with the battlefield's continuous effects applied (`gx-core::act::entering::remove_all::project`), so a static that adds a subtype counts (scenario an-entry-grant-reads-the-subtypes-a-static-gives-the-entering-object); gx follows for a token copy of an object: gx-front `lower/lanes/m1p_copytok.rs` lowers "create a token that's a copy of" for real cards (oracle id fb60739e-1dc3-481d-a056-ad72e665c680, its kicked count included), gx-compile `routine/m1p_copytok.rs` emits `CREATE_TOKEN_COPY` per token; a copy exception (707.9a) still refuses by its kind; scenario a-real-token-copy-is-made-once-or-five-times-kicked |
| 701.8-701.8c | Destroy: move to the graveyard; regeneration and indestructible | `ZoneMove` cause Destroy | `event` | follows; gx follows (3 scn): regeneration and indestructible replace destruction and neither replaces a sacrifice (`regeneration-and-indestructible-do-not-stop-sacrifice`) |
| 701.9-701.9c | Discard: hand to graveyard | `ZoneMove` cause Discard, heard by a discard trigger whatever zone a replacement effect sends the card to (701.9c: `scenarios/701/a-discarded-card-replaced-to-exile-still-triggers-the-discard-watcher.scn`); a player's discard (`DISCARD seat, n`) poses the discarding player a `HAND` choice of `min(n, hand)` cards (701.9b), or discards the whole hand with no choice (101.3); a random discard as an activated cost is `leg::DISCARD_RANDOM`, each card one `Chance` pick (`Purpose::Pick`) over the hand and no decision, the listing summing its count with any chosen discard leg's against the one hand (`scenarios/602/a-chosen-and-random-discard-legs-need-the-sum-in-hand.scn`, `DiscardLegsSeparate`; `gx-core::control::activate::costs::random`; `scenarios/701/a-discard-at-random-cost-poses-no-choice.scn`, `RandomDiscardChosen`); a random discard as an effect, or of only some cards, is not built; "discard any number of cards" (`gx-ir` `Discard::AnyNumber`, lowered for real cards by gx-front `lower/lanes/m1p_choose.rs`, compiled by gx-compile `routine/m1p_choose.rs`) poses one pick list of the cards of their hand (`CHOOSE_HAND` with the up-to bit and no count, then done) and discards the picked ones in one `MOVE_SET` of cause Discard, which a later "draw that many" counts (`scenarios/701/a-real-saga-discards-any-number-then-draws-that-many.scn`, oracle id `4945f03b-ff99-4923-b62d-3cdb60275ef1`); a discard of a fixed count by one player, or of the hand, whose cards a later instruction reads ("for each land card discarded this way", `Moved(i)` and `MovedWhere(i, f)`) is one `CHOOSE_HAND` pick (or the hand collected) and one `MOVE_SET` of cause Discard, so discard replacements such as madness still apply (gx-compile `routine/discard_this_way.rs`, `scenarios/701/a-spell-reads-the-cards-it-discarded-this-way.scn`, `DiscardThisWayNoCause`); several players discarding at once and a computed count refuse by name | `event` | follows 2, unknown 1; gx follows (3 scn) |
| 701.13-701.13a | Exile | `ZoneMove` to exile | `event` | follows; gx follows (1 scn) |
| 701.16-701.16a | Investigate: create a Clue | `gx-compile::keyword` routine with `ZoneMove` cause Create; investigating `N` times performs `N` separate sequential actions (CR 701.16a), so `N` batches, each creating one Clue per player (CR 101.4: the players choose in APNAP order, then each step's actions happen simultaneously); "investigate once for each opponent who has more cards in hand" binds the count once as the ability resolves (CR 608.2h) and makes one separate Clue creation for each of up to seven (`gx-front::lower::tokens` `investigate_counted`, `scenarios/701/investigating-once-for-each-opponent-with-more-cards-makes-that-many-clues.scn`); any other computed count stays refused | `compile` | follows; gx follows (3 scn) |
| 701.17-701.17d | Mill: library top to graveyard | `ZoneMove` event batch cause Mill | `event` | follows 3, unknown 1; gx follows (3 scn): a mill that would empty the library mills what is there (`milling-more-than-the-library-mills-what-is-there`, 701.17d) |
| 701.18-701.18e | Play: a land or cast a card | `gx-core::legal` land play or `control::cast` | `frame` | follows 2, n/a 3; gx follows (2 scn) |
| 701.19-701.19c | Regenerate: a shield that replaces destruction | `gx-core::replace::regen` (`gx-view::repl_index::routine::REGENERATE` on `Shield` flags bit 0); `Tap`, `ClearDamage`, `RemoveFromCombat`, `ShieldUse`; a shield stages no second `Tap` for an already-tapped permanent and no second `RemoveFromCombat` in one batch; 701.19c mutant (engine point in `gx-core::replace::regen::shield_may_apply`): `no-regen-shield-applies`, killed by `a-destroy-that-cant-be-regenerated-ignores-the-shield` and `cant-be-regenerated-does-not-stop-the-regenerate-ability`; 701.19b: a `REGENERATE` entry with no shield row (a static ability) is applied to each destruction and stages no `ShieldUse`, scenario `a-static-regeneration-replaces-every-destruction` (four seats), mutant `StaticRegenerationIgnored` (`rules_r7`); a real "if this would be destroyed, regenerate it" lowers to `Repl::RegenerateSelf` (`gx-front::lower::lanes::m1p_zonerepl`) and compiles to that entry (`gx-compile::routine::m1p_zonerepl`), scenario `a-real-static-regeneration-replaces-each-destruction` (four seats, a real card by Oracle id), compile toggle `RegenerateSelfDropped` (`cr_compile_b`) | `index` | follows 2, unknown 1; gx follows (10 scn): 701.19a proven via `regen` setup shields and by a resolving `REGENERATE` (`gx-front` `CreateRegenerationShields` to `Effect::Regenerate`, `gx-compile::routine` `REGENERATE obj, #0`, `gx-core::exec::effect` writes a `REGENERATION`+`ONCE` row that ends at cleanup, CR 514.2); 701.19c proven: "it can't be regenerated" (`gx-front` `Destroy` with `regeneration: false` to `Effect::DestroyNoRegen`, on the plain and the union path; `gx-compile::routine` `DESTROY_NO_REGEN obj`; `gx-core::exec` stages the `ZoneMove` cause Destroy with flag `NO_REGEN`, and `replace::regen::shield_may_apply` keeps every regeneration shield off it; the shield is still made and stays unused: `a-destroy-that-cant-be-regenerated-ignores-the-shield`, `cant-be-regenerated-does-not-stop-the-regenerate-ability`); 701.19b proven on the scenario word `replacement regenerate-self` and on a real card (`Repl::RegenerateSelf`) |
| 701.21-701.21a | Sacrifice: controller moves its permanent to the graveyard | `ZoneMove` cause Sacrifice; only the controller's permanents; `gx-compile::routine::sacrifice`: `CHOOSE_OBJ` then `MOVE_SET` cause Sacrifice, into the first set register no earlier line names (a second sacrifice or one after a search takes `s1`) (all, single seat, and `Opponents(You)` form conjoining opponent-controls); `SacrificeN` ("each player sacrifices N", `gx-front::lower::sacrifice`, `2 <= n <= 127`) packs `n` in the high byte of `CHOOSE_OBJ`'s seat operand (`gx-core::exec::choice`), each chooser picking `n` or all they have (one named player: `ADD rK, seat, #n<<8`); "sacrifice all you control" compiles as the batch loop when the filter holds `Controller(You)`; `SacrificeAny` ("sacrifice any number of other permanents", the ability's controller only; `gx-front::lower::sacrifice`, `gx-compile::routine::sacrifice_any`) poses one pick list of the permanents they control (`CHOOSE_OBJS` with a count word, then done), sacrifices every one picked at once (none is legal) and leaves that set to a later "that many" count (crate tests `sweep_m1t15`; scenario `a-real-sacrifice-of-any-number-is-one-pick-list`; mutant `SacrificeAnyPicksOne`); any other chooser of "any number" refuses `engine:sacrifice any players`; a real card's "sacrifice this" (`Sacrifice { players: You, objects: Source }`, lowered by `gx-front::lower::sacrifice`) compiles to a control guard on the source and `MOVE ctx.self` cause Sacrifice (`scenarios/701/a-real-card-sacrifices-itself-at-the-end-step.scn`; mutant `SacrificeThisSkipped`); the `SACRIFICE` op moves only a permanent the sacrificing seat (`ctx.controller`) controls, read by layer 2 (`gx-core::exec`): a spell that sacrifices another seat's permanent moves nothing (`scenarios/701/a-seat-sacrifices-only-a-permanent-it-controls.scn`; mutant `SacrificeUncontrolled`) | `event` | follows; gx follows (4 scn) |
| 701.36-701.36b | Populate: copy a creature token you control | `gx-compile::keyword` routine: `control::choose`, `ZoneMove` cause Create copy | `compile` | partial: never asks, first token in zone order; gx follows (2 scn); gx partial |
| 701.48-701.48a | Learn: get a Lesson from outside the game, or rummage | `gx-front::lower::keyword_act` lowers it to an optional discard of a card and a draw (no outside-the-game zone, so the Lesson choice is not offered: absent, no sideboard); scenarios `a-real-learn-creature-may-discard-a-card-and-draws-one` (`LearnNoDraw`) and `a-real-learn-creature-may-be-declined-and-then-does-nothing` (`LearnForced`) | `compile` | follows; gx follows on real cards (2 scn) |
| 701.53-701.53b | Incubate: create an Incubator token with counters | lowering `gx-front::lower::tokens::incubate` (`KeywordAction::Incubate` to `Effect::CreateTokens` of a two-faced `TokenFace` (`back`: the 0/0 Phyrexian artifact creature) for the one named player, then `Effect::AddCounters` of N +1/+1 counters on it, N read once; a set of players and an amount the number reader does not know refuse); compile `gx-compile::tokens` (`Face::back`); the real-card program (`gx-bench::real::tokens`, `real::faces`) gives the token id the transforming layout and its back row; real cards: a-real-incubate-3-makes-a-token-that-turns-into-a-3-3, a-real-incubate-for-the-controller-of-the-exiled-permanent, a-real-incubate-0-makes-a-token-with-no-counters-that-dies-when-turned (mutants `IncubatorOneFace`, `CasterGetsIncubator`, `IncubatorNoCounters`); also the raw-op scenario with a hand-built two-faced token (counters are added after `CREATE_TOKEN`, not as an enters-with replacement) | `op` | follows; gx follows (4 scn) |
| 701.59-701.59c | Collect evidence: exile cards with total mana value N | `gx-core::cost` object leg with a sum constraint | `op` | follows; gx unbuilt |
| 701.61-701.61a | Forage: exile three from graveyard or sacrifice a Food | `gx-front::lower::keyword_act::forage` lowers the instruction ("you may forage. When you do, ...") to one `PayMust` of a `CostPart::OneOf` (exile three of your graveyard cards, or sacrifice a Food you control); the cost form of an activation lowers to the same `OneOf`, which `gx-compile::layout::parts::legs` makes one `FORAGE` leg that `gx-core::control::activate::costs::kw` pays (exile three cards one by one, or sacrifice one Food, never a mix; scenarios `a-real-forage-cost-exiles-three-graveyard-cards-and-offers-no-food-after-the-first`, `a-real-forage-cost-sacrifices-a-food-when-the-graveyard-is-short`, `a-real-forage-cost-exiles-exactly-three-cards-when-there-is-no-food`; mutants `ForageSacrificeOnly`, `ForageMixesWays`); a spell's additional cost is not built | `compile` | follows; gx follows on real cards (5 scn) |
| 701.65-701.65b | Airbend: exile, and the owner may cast it for a fixed cost | `gx-front::lower::keyword_act::airbend` lowers it to `KeywordAct::Airbend`; `gx-compile` emits `AIRBEND`, which `gx-core::exec::airbend` runs as a `ZoneMove` to the owner's exile plus an `EXILE_HELD` mark with the pay-{2} bit; `control::cast::origin::exile_permit` offers the cast (face nibble 6, cast-as mode 26) for {2}; a permanent only, not a spell; scenario `a-real-airbend-exiles-a-creature-its-owner-casts-for-two` (`AirbendOnlyExiles`, `AirbentPaysManaCost`) | `event` | partial: 701.65b (the airbend trigger) and an airbent spell unbuilt; gx follows (1 scn); gx partial |
| 701.70-701.70a | Recruit: draw, discard, maybe a token | `gx-front::lower::keyword_act::recruit` lowers it to a draw, a discard of a card and an `If` on the cards that discard moved (`ObjSet::MovedWhere`, a nonland card; the index is the discard's in the body it lands in, set where `ability::instructions` appends a keyword action's effects, 608.2c) around the 1/1 white Human Soldier token; with an empty hand nothing is discarded and no token is made; scenarios `a-real-recruit-after-a-counter-spell-discards-a-nonland-and-makes-a-soldier` (`RecruitNoToken`) and `a-real-recruit-after-a-counter-spell-discards-a-land-and-makes-no-soldier` (`RecruitAnyDiscard`, `RecruitReadsTheDraw`) | `compile` | follows; gx follows on real cards (2 scn) |
| 701.71-701.71a | Empower Jace: create or grow a Jace token | `gx-compile::keyword` routine | `compile` | follows; gx unbuilt |
| 701.72-701.72b | Assimilate: take control of a permanent, or put a card from another zone onto the battlefield, with a +1/+1 counter, as a Borg artifact creature (new at the 2026-11-06 pin) | `gx-compile::keyword` routine: `GainControl` or `ZoneMove`, `CounterAdd`, a layer 4 type entry in `gx-view::ce` | `compile` | unknown: not located; gx unbuilt |
| 701.72c | Assimilate: "assimilated with this" refers only to permanents its own assimilate ability took | `gx-compile::routine` linked-ability set (607) | `compile` | unknown: not located; gx unbuilt; gx not-impl: assimilate keyword action not built |

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | coverage rows | mostly follows; partial 701.7, 701.21, 701.36; not-impl 701.48 | Populate never asks and takes the first token in zone order; sacrifice of non-source targets lacks the controller check. |
| Forge | [`ApiType`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/ability/ApiType.java#L182) (`Sacrifice`, `Destroy`, `Mill`, `Learn`) | not established | One effect class per action; behaviour not traced here. |
| XMage | [`PopulateEffect.apply`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/effects/common/PopulateEffect.java#L67) | 701.36a correct | The controller chooses, untargeted, a creature token it controls; a token copy of it is created; no token means nothing happens. |
| phase.rs | effect handlers in `game/effects/` | not established | 204 citations across all of 701. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 11 rows</summary>

| Scenario | Proves |
|---|---|
| Populate with two different creature tokens: the seat chooses which | 701.36a |
| Populate when the only creature token left the battlefield: no token is made (`scenarios/701/populate-with-no-creature-token-makes-nothing.scn`) | 701.36b |
| A spell that sacrifices another seat's permanent moves nothing; its controller's own goes to the graveyard (`scenarios/701/a-seat-sacrifices-only-a-permanent-it-controls.scn`) | 701.21a |
| Destroy a regenerating creature: tapped, removed from combat, damage cleared | 701.19, 701.8 |
| Regenerating a tapped creature: no second tap, so no "becomes tapped" trigger | 701.19a, 701.26a |
| A destroy that can't be regenerated kills a creature with a regeneration shield; the shield is not applied | 701.19c, 701.8a |
| "Can't be regenerated" does not stop a regenerate ability: its shield is made and not applied | 701.19c |
| "Sacrifice target artifact" aimed at an opponent's artifact does nothing | 701.21a |
| Each opponent sacrifices a creature in four-seat Commander (`scenarios/701/each-opponent-sacrifices-a-creature.scn`) | 701.21a, 101.4, 102.3, 109.5 |
| Sacrifice any number of other permanents you control, then draw that many: three of four chosen draws three (`scenarios/701/a-real-sacrifice-of-any-number-is-one-pick-list.scn`) | 701.21a |
| Each player sacrifices two creatures: one with one creature loses it, one with three keeps one, one with none is not asked (`scenarios/701/each-player-sacrifices-two-creatures.scn`) | 701.21a, 101.4 |
| A real card sacrifices itself at the beginning of the end step; the other creature stays (`scenarios/701/a-real-card-sacrifices-itself-at-the-end-step.scn`) | 701.21a |
| A real instant makes the target opponent sacrifice a creature with the greatest power among theirs: three tied, they choose (`scenarios/701/a-tied-greatest-power-is-the-sacrificers-choice.scn`); the one greatest goes, with the promised gift's return and draw (`scenarios/701/a-promised-gift-returns-a-creature-after-the-greatest-power-sacrifice.scn`); mutant `FoldResultRegisterReused` | 701.21a |
| Counter an ability: removed from the stack, no graveyard move | 701.6 |
| Mill five with a "whenever a card is put into a graveyard" trigger: five triggers from one event batch | 701.17 |

</details>
