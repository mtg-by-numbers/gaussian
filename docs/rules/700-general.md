# CR 700 General (additional rules)

CR 700 defines words other rules use: events and simultaneity, modal choices,
piles, and a list of named terms (dies, devotion, historic, party, modified,
outlaw, crime, expend, worthy). Each term is a filter or a value in the IR,
compiled once; events and event batches are `gx-state::event`; modes are a stage of
the cast frame. Mechanisms: [events](../hld/03-events-journal.md),
[casting](../hld/05-cast-resolve.md), [triggered abilities](../hld/08-triggers.md),
[IR and filters](../hld/02-ir-program-filters.md). Terms: [glossary](../glossary.md).

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 700 | Group title | none | `definition` | none |
| 700.1 | Events, and several events at once as one event batch | `gx-state::event` event-batch id; a batch trigger is matched once per batch (`gx-core::trigger::test_entry`; `scenarios/700/several-events-at-once-are-one-event-batch.scn`, `BatchTriggerPerEvent`) | `event` | follows; gx follows |
| 700.2 | Modal spells and abilities | `gx-ir::ability` modal carrier; how many modes a spell chooses is `Program::mode_pick` | `front` | follows; gx partial: 700.2e is built for spells only; 700.2 itself follows (choose-two-modes) |
| 700.2a | Modes chosen while casting or activating | `gx-core::control::cast` mode stage (601.2b), listing only modes whose targets exist (`cast::modes`); several modes asked one at a time (`cast::modes::several`) and run in printed order (`gx-compile::routine::modal`) | `frame` | partial: zero-mode repeatable charm; gx follows (1 scn) |
| 700.2b | Modes of a triggered ability chosen as it is put on the stack | `gx-core::control::trigger::targets` mode stage (`MODE_PC`; the chosen mode word rides the ability's `choices` run and `Opcode::Mode` reads it, CR 700.2c targets only; `scenarios/700/a-triggered-mode-is-chosen-as-the-trigger-goes-on-the-stack.scn`, `ModalTriggerSkipsModeStage`); a mode the card says must not have been chosen before is not offered: `gx-front::lower::lanes::m1p_fight` leads the body with `ModesUnchosen`, the trigger row's `mode_history` marks each chosen mode on the source (`marks::link::MODES_TURN`/`MODES_GAME`; `scenarios/700/a-mode-chosen-before-is-not-offered-again.scn`, `UnchosenModesForgotten`) | `frame` | follows; gx not-impl (700.2b not-impl) |
| 700.2c | Targets only for the chosen modes | `gx-core::control::cast::modes` the union of the chosen modes' ranges of the target list (`modes::pick`), read by the target stage, the recheck and a copy (`Program::mode_targets`; `scenarios/700/a-mode-asks-targets-only-for-itself.scn`, `ModalRangeTakesEveryTarget`) | `frame` | follows; gx not-impl (700.2c not-impl) |
| 700.2d | A mode is chosen at most once unless the spell allows repeats, and a repeated mode is a separate instance | `gx-core::control::cast::modes::several` offers only the modes not yet chosen; a repeat is written as copies (`gx-front::lower::modal`, `Program::mode_same`), copy j offered once copy j-1 is chosen (`scenarios/107/a-repeated-mode-is-offered-after-the-copy-before-it.scn`, `scenarios/700/choose-two-modes.scn`, `scenarios/700/a-mode-may-not-be-chosen-twice-unless-it-says-so.scn`, `SecondModeDropped`) | `frame` | follows; gx follows |
| 700.2e | Another player chooses the mode | `Program::mode_chooser` (`gx-prog::spell::mode_chooser`); `gx-core::control::cast::modes::chooser` asks the other player for the mode in the mode stage and, with several, the controller first for which one (the pick waits in the frame's cursor); a spell cast this way takes the several-modes path (`several::of`). Spells only: a triggered or activated modal ability still has its controller choose (`scenarios/700/another-player-chooses-the-mode-and-the-caster-picks-which.scn`, `ModeChooserIsController`) | `decision` | deviates: caster picks; gx partial: spells follow, abilities not built. The front lowers the grammar's "an opponent" chooser of a one-mode spell to `Body::modes_by_other` (`Row::mode_chooser`); at 882ae6a5c the release writes it on 3 cards (the 51 of the text count were a guess), 1 compiles (`a-real-opponent-chooses-the-mode-of-a-sorcery-that-the-caster-picks-the-player-for`), 2 need the chooser as a player (`PlayerRef::ModeChooser`), which the engine does not keep after the mode stage: a stored field, for the owner |
| 700.2f | Modes have their own targeting requirements | `gx-compile::routine` per-mode target specs; a mode is listed only with its own targets (`gx-core::control::cast::modes::feasible_mode`; `scenarios/700/a-mode-asks-targets-only-for-itself.scn`, `ModeIgnoresOwnTargets`) | `compile` | follows; gx not-impl (700.2f not-impl) |
| 700.2g | A copy keeps the chosen modes | `gx-state::store` stack object mode bits copied (`scenarios/700/a-mode-may-not-be-chosen-twice-unless-it-says-so.scn`, `CopyLosesModes`) | `table` | follows; gx follows |
| 700.2h | A mode with a cost listed before its effect | `gx-core::control::cast::modes::several` offers a mode only while its own cost (`Program::mode_costs`) can still be paid and adds it to the total (601.2f); the cast listing needs one payable mode (`cast::mode_cost`); `gx-compile` writes `Row::mode_extra` from `Effect::ModalWeighted` (`scenarios/700/a-mode-with-its-own-cost-is-offered-only-while-it-can-be-paid.scn`, `SpreeFirstModeFree`; `scenarios/700/a-spell-whose-every-mode-costs-more-is-listed-only-if-one-can-be-paid.scn`, `SpreeListedUnpayable`) | `op` | follows; gx follows |
| 700.2i | Pawprint modes up to a total | `gx-front::lower::modal` (weights, budget, copies); `gx-core::control::cast::modes::several` refuses a mode past the budget; `DONE` is offered at `min` 0 (`scenarios/700/a-budget-bounds-the-weights-of-the-chosen-modes.scn`, `gx-front/tests/modes_weighted.rs`) | `frame` | follows; gx follows (no real card in the census pool yet) |
| 700.3 | Grouping objects into piles | `gx-compile::routine::library::piles` over `SEARCH` with the look bit (`gx-core::control::choose::library`): the separator picks the cards of one pile, `SET_OP` cuts the rest; a one-pile choice by the controller | `decision` | partial: the revealed-library shape follows (`scenarios/700/a-real-spell-reveals-five-cards-and-an-opponent-separates-them-into-two-piles.scn`); a set of another zone has no pile op (#3499) |
| 700.3a | Each object in exactly one pile | `gx-compile::routine::library::piles`: the second pile is the set difference of the first (`scenarios/700/every-revealed-card-is-in-exactly-one-pile-the-controller-did-not-take.scn`, `PilesOverlap`) | `check` | follows; gx follows for revealed library cards |
| 700.3b | A pile is not an object | a pile is a set register mask, never an object (`SET_OP`, `MOVE_SET`) | `decision` | follows; gx partial: no scenario cites 700.3b |
| 700.3c | Piled objects stay in their zone | `SEARCH` look choice: cards stay in the library until a pile moves (`zone @c1 library` in both pile scenarios) | `decision` | follows; gx follows for revealed library cards |
| 700.3d | A pile may be empty | `gx-compile::routine::library::piles`: a separator may pick none (`scenarios/700/an-opponent-who-picks-no-card-leaves-one-pile-empty-and-the-other-whole.scn`) | `check` | partial: a set of another zone has no pile op (#3499); gx follows for revealed library cards |
| 700.4 | "Dies" means battlefield to graveyard | `gx-compile::filter` zone-move kind (`scenarios/700/dies-means-battlefield-to-graveyard-only.scn` covers the rule and its exile and mill negatives) | `compile` | follows; gx follows (dies-means-battlefield-to-graveyard-only; a destroyed token dies, `rules_scn_vz_b`) |
| 700.5 | Devotion counts coloured mana symbols | `Expr::Devotion(mask)` (`gx-compile::routine::arith`): a loop over the permanents you control summing `GET`'s mana-symbols property, the colour mask in the operand's high byte (`gx-core::exec::each`, which counts a hybrid or Phyrexian symbol once for each of its colours in the mask and a generic or colourless symbol never; `scenarios/700/devotion-drain-gains-what-was-lost.scn`, `DevotionCountsEveryColour`) | `compile` | follows; gx partial (700.5 partial) |
| 700.5a | Effects that modify devotion | `gx-core::exec` devotion op reads `ce` modifiers | `op` | partial: a copy's cost counts (scenario `a-real-devotion-counts-the-cost-a-copy-took`, engine point `devotion-before-copy`); a modifier of devotion is absent |
| 700.6 | "Historic" | `gx-compile::filter` signature bits (`scenarios/700/historic-means-artifact-legendary-or-saga.scn`, `HistoricForgetsSagas`, `HistoricForgetsLegendaries`) | `compile` | follows; gx not-impl (700.6 not-impl) |
| 700.7 | "This [something]" names the object itself | `gx-compile::routine` self ObjRef | `compile` | follows; gx follows (scenario `a-real-sacrifice-names-a-creature-that-is-one-no-longer`, engine point `sacrifice-that-needs-a-creature`) |
| 700.8 | A player's party | `gx-view::chars::party::size` (read by `gx-core::exec::party_size` for `GET #PARTY`, `gx-ir` `Expr::PartySize`, `gx-compile::routine::arith`) | `op` | follows; gx follows: the size of a seat's party is one `GET` of the seat; the layer path's live read of it (static pumps) and a spell's own cost reduction by it follow (#3496 parts 2 and 3) |
| 700.8a | Counting the party | `gx-view::chars::party::size` over the phased-in creatures the seat controls, as `chars` gives them (a changeling has all four types); mutant `PartyCountsCreatures` (`eng_party`) | `op` | follows; gx follows: scenarios `two-creatures-of-one-party-type-are-a-party-of-one`, `a-changeling-fills-the-missing-role` |
| 700.8b | A creature with several party types is placed to maximise the count | `gx-view::chars::party::matching`: the largest matching over the sixteen role-mask counts, checked against brute force; mutant `PartyGreedyFirstType` (`eng_party`) | `op` | follows; gx follows: scenario `a-creature-with-two-party-types-fills-the-role-the-other-lacks` (either order) |
| 700.8c | A full party is four | `Cond::Compare(PartySize(you), Ge, 4)`, lowered from the full-party state | `op` | follows; gx follows: scenario `a-full-party-is-four-and-three-is-not` |
| 700.8d | Choosing a party | `gx-core::control::choose` party decision | `decision` | follows; gx unbuilt (#3496): one card's own choice of a party, left unbuilt |
| 700.9 | "Modified" permanents | `gx-prog::filter` `atom::WORN` over `Candidate::worn`, filled by `gx-view::chars::fill_worn` from the host's attachment chain and counters (a counter of any kind, an Equipment, or an Aura its own controller controls; a static's scope refuses, #4322); scenarios `a-modified-creature-has-a-counter-an-equipment-or-its-own-aura` and `an-enchanted-permanent-is-one-any-aura-is-attached-to`, mutant `ModifiedIgnoresAuraController` (`rules_scn_700_worn`) | `compile` | follows; gx follows: modified, equipped and enchanted filters at targets, routines, trigger subjects and state conditions (a static's scope and a departed subject refuse by name) |
| 700.10 | A permanent "that was activated this turn" | `gx-state::store` per-object activated-this-turn bit | `table` | not-impl: fails closed; gx not-impl: no scenario cites it |
| 700.11 | "Descended this turn" | `gx-core::act::tally` `DESCENDED` (id 18): a permanent card put into its owner's graveyard from any zone; `History::Descended`; scenario `a-permanent-card-put-into-a-graveyard-from-anywhere-descends`, mutants `DescendedCountsTokens` and `DescendedOnlyFromBattlefield` | `event` | follows; gx follows: your own graveyard, this turn |
| 700.12 | "Outlaw" | `gx-compile::filter` subtype set (`scenarios/700/an-outlaw-is-an-assassin-mercenary-pirate-rogue-or-warlock.scn`, `OutlawForgetsPirates`) | `compile` | follows; gx not-impl (700.12 not-impl) |
| 700.12a | Outlaws a player controls are permanents | `gx-compile::filter` zone bit | `compile` | follows; gx follows (scenario `a-real-outlaw-check-counts-only-outlaw-permanents-you-control`, engine point `permanent-scan-takes-other-zones`) |
| 700.13 | Committing a crime | `gx-core::trigger::becomes_target` `crime` (one pass when a spell or ability's targets are chosen, gated by `Program::has_crimes`: a crime trigger, or a condition or count reading the tally) writes `act_kind::CRIME` and the `CRIMES` tally (`TriggerEvent::CommitsCrime`, `History::Crimes`, `PlayerState::CommittedCrime`; scenarios `a-spell-or-ability-that-targets-an-opponent-side-is-a-crime`, `a-real-crime-watcher-triggers-once-each-turn`, `a-real-crime-reader-is-counted-without-any-crime-trigger`; mutants `CrimeNeverEmitted`, `EachTargetACrime`, `CrimeIgnoresGraveyard`, `CrimeCountedOnlyWithATrigger`) | `event` | follows; gx follows: a static or cost condition on a crime still refuses by name (#3476) |
| 700.14 | Expending N | `gx-core::trigger::expend` `record` (at a spell's pay stage, gated by the program reading `CAST_MANA`, id 24) adds the units paid to the tally and observes one `act_kind::EXPEND` row of total before and after; `On::Expend(n)` hears `before < n <= after` (scenarios `spending-mana-on-spells-passes-an-expend-threshold-once`, `a-cast-taken-back-adds-nothing-to-the-expend-count`, `a-real-expend-four-watcher-hears-the-total-once`; `TriggerEvent::Expends` lowers "whenever you expend N"; mutants `ExpendCountsAbilities`, `ExpendRepeats`) | `event` | follows; gx follows (#3501) |
| 700.15 | "Enter" means enter the battlefield | none: front-end vocabulary | `definition` | n/a |
| 700.16 | "Worthy" creatures | none of its own: the grammar writes it as creature, legendary, red or white, not a Villain, and `gx-compile::filter` compiles the colour choice to two clauses (`crates/gx-compile/tests/filter_worthy.rs`) | `compile` | follows; gx partial: 700.16 is cited by no scenario (the release's one card that says it is an equip that does not compile for another reason, and the scenario words cannot say "red or white"), a `gx-compile` test checks it instead; no wrong engine, since there is no code of its own to break |
| 700.17 | Facing a dilemma: choosing one or more modes for a spell or ability; "this turn" and counts read the modal choices made (new at the 2026-11-06 pin) | `gx-state::store` seat turn counter bumped by the mode choice of 601.2b and 602.2b; trigger on that choice | `event` | unknown: not located; gx n/a: definition of facing a dilemma, no separate behaviour |

## How the reference engines do it

![CR 700: rule ids (of 36) each engine's source names: gorge rows 36, phase.rs cites 24, XMage cites 4, Forge cites 1.](img/700-general-1.svg)

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`crcoverage/700-additional-rules.md`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/crcoverage/700-additional-rules.md) | follows 28 of 36, partial 4, deviates 1, not-impl 1, unknown 1, n/a 1 | 700.2e deviates: the caster picks a mode another player should choose; 700.10 fails closed. |
| Forge | one citation only | not established | No code read for this group. |
| XMage | four citations only | not established | No code read for this group. |
| phase.rs | 24 of 36 ids cited | not established | Citation density only; no behaviour read for this doc. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 6 rows</summary>

| Scenario | Proves |
|---|---|
| A charm "an opponent chooses one": the opponent chooses | 700.2e |
| A sorcery whose modes another player chooses: the caster picks which of three, that player is asked | 700.2e |
| A modal spell that chooses two of three modes, and a copy of it keeping both | 700.2d, 700.2g |
| Piles with an empty pile allowed | 700.3d |
| Party with a creature that has two party types | 700.8b |
| Devotion with a hybrid symbol counts once | 700.5 |
| A creature with a +1/+1 counter is modified; one with an internal marker is not | 700.9 |

</details>
