# CR 715 to 723 Saga, Adventurer, Class, Attraction, Prototype, Case, Omen, Station and Preparation Cards

These frames add no engine mechanism. Inset frames (Adventure, Omen,
Preparation) and Prototype are extra rows of the face table chosen by
`cast_as`; chapter, class, station and case abilities are keyword expansions
into triggers, activated abilities and statics gated on counters or
designations. Attractions add one zone per seat. Mechanism:
[copies, faces and merged permanents](../hld/11-copy-faces.md). Terms:
[glossary](../glossary.md).

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 715 | Group title | none | `definition` | none |
| 715.1 | Saga frame | `gx-compile::layout` saga layout (title closed by `scenarios/715/a-creature-saga-attacks-then-is-sacrificed-after-its-final-chapter.scn`, `CreatureSagaNoChapters`) | `compile` | follows; gx partial (715.1 partial) |
| 715.1a | Creature Saga: chapters independent of its being a creature | `gx-core::trigger::program::chapter` (chapter test reads the Saga face, not its types); mutant `CreatureSagaNoChapters` (`eng_saga_chapter`); scenario: `a-creature-saga-attacks-then-is-sacrificed-after-its-final-chapter` | `compile` | follows; gx partial (715.1a partial) |
| 715.2, 715.2a, 715.2c | Chapter symbols are triggered abilities; numerals; `{rN1}, {rN2}` is two abilities | `gx-front` `lower/saga.rs` (one `Chapter(n)` ability per entry; a multi-numeral chapter is split by the upstream oracle-grammar parse, not here, so no compile toggle can claim 715.2c); scenario: `i-ii-written-as-two-chapters-triggers-at-one-and-at-two` | `compile` | follows; gx partial: no scenario cites 715.2a, 715.2c |
| 715.2b | Chapter triggers when lore count was below N and became at least N | `gx-core::trigger::program::chapter` (the crossing test on lore `AddCounters`); `Program::trigger_chapter`; real cards: `gx-front` `lower/saga.rs` and `gx-compile` `layout/chapter.rs` (LAY-S4); mutants `ChapterExactCount`, `ChapterIgnoresCountBefore` (`eng_saga_chapter`), `SagaNoEntryCounter`; scenarios: `two-lore-counters-at-once-trigger-chapters-ii-and-iii`, `a-lore-counter-removed-then-added-again-triggers-that-chapter-again`, `proliferate-adds-a-lore-counter-and-the-next-chapter-triggers`, `a-saga-enters-with-a-lore-counter-and-chapter-i-triggers` | `compile` | follows; gx follows |
| 715.2d, 715.2e | Final chapter number and final chapter ability from current abilities | `gx-view::sba_cand::saga` (`Program::final_chapter` of the current abilities); scenarios: `a-four-chapter-saga-with-three-lore-counters-stays`, `after-losing-all-abilities-it-gets-no-lore-counter-and-is-not-sacrificed` | `view` | follows; gx partial: no scenario cites 715.2e |
| 715.3 | Lore counters track progress | `gx-prog::table` counter kinds; mutant `SagaNoEntryCounter`; scenario: `a-saga-enters-with-a-lore-counter-and-chapter-i-triggers` | `table` | follows; gx partial (715.3 partial) |
| 715.3a | Enters with a lore counter | `Program::entry` lore counter put on as it enters (`gx-scenario` `program::saga`; real cards: `gx-compile` `layout/chapter.rs`, LAY-S4); scenario: `a-saga-enters-with-a-lore-counter-and-chapter-i-triggers` | `compile` | follows; gx partial (715.3a partial) |
| 715.3b | Read ahead: choose a chapter as it enters, and enter with that many lore counters | `gx-compile` `layout/chapter.rs` (`Row.read_ahead`, no intrinsic lore entry); `gx-core::act::entering::chapter` stages the choice (`WORD` `Choose`, 1 to the final chapter number) and the lore row; scenario: `read-ahead-choosing-chapter-3-triggers-only-chapter-iii-that-turn`; mutant `ReadAheadIgnored` | `compile` | not-impl |
| 715.3c | Lore counter as the precombat main phase begins | `gx-core::control::step::lore` turn-based action (703.4f; producer `gx-compile` `layout/chapter.rs`, LAY-S4 #2190; mutants `LoreStepAddsNothing`, `LoreStepAnyController`, `LoreStepIgnoresChapterTest`); scenarios: `its-controllers-precombat-main-phase-adds-a-lore-counter-and-chapter-ii-triggers`, `an-opponents-precombat-main-phase-adds-no-lore-counter-to-it` | `frame` | follows; gx follows |
| 715.4 | Sacrificed once lore counters reach the final chapter and nothing is on the stack from it | `gx-view::sba_cand::saga` check and `gx-core::control::sba::saga` (704.5s; producer `gx-compile` `layout/chapter.rs`, LAY-S4 #2190; mutant `SagaHoldIgnoresStack`); scenarios: `it-stays-while-its-final-chapter-is-on-the-stack-and-is-sacrificed-after-it-resolves`, `a-creature-saga-attacks-then-is-sacrificed-after-its-final-chapter`; any chapter ability holds it and the test is at least, not exactly (`a-saga-past-its-final-chapter-stays-while-an-earlier-chapter-waits`, `a-saga-with-more-lore-counters-than-chapters-is-sacrificed`; mutants `SagaHoldFinalOnly`, `SagaFinalExactCount`) | `check` | follows; gx follows |
| 716 | Group title | none | `definition` | none |
| 716.1, 716.2 | Adventurer frame; the inset gives alternative spell characteristics | `gx-compile::layout` inset row (Adventure); scenario `an-adventurer-inset-is-an-instant-or-sorcery-with-its-own-cost` (real card), compile toggle `AdventureInsetTakesMainTypes` | `compile` | follows; gx not-impl (716.1 not-impl, 716.2 not-impl) |
| 716.2a | "Has an Adventure" | `gx-compile::filter` layout bit in the signature | `filter` | follows; gx not-impl: no scenario cites it |
| 716.2b | The inset is part of the copiable values | `gx-view::chars` `CopyVal` names the card, so both rows; `gx-state::event::emit::copies` copy keeps the face (`a-copy-of-an-adventure-spell-is-an-adventure`, point `CopySpellFaceDropped`) | `view` | follows; gx follows |
| 716.2c | One card despite two sets | `gx-compile::layout` one object | `compile` | follows; gx not-impl: no scenario cites it |
| 716.3 | Choose normal or Adventure as you cast | `gx-core::control::cast` 601.2a; a cast during a resolution (608.2g) asks it in `gx-core::exec::sets::cast` (`scenarios/608/an-adventurer-card-cast-by-a-resolving-effect-may-be-cast-as-its-adventure.scn`) | `frame` | follows; gx follows |
| 716.3a, 716.3b | Only the inset is checked and exists on the stack | `gx-view::cast_cand`, `gx-view::chars` layer 0 by `cast_as` | `view` | follows; gx follows |
| 716.3c | A copy of an Adventure spell is an Adventure | `gx-core::exec` copy keeps `cast_as` | `op` | follows; gx follows |
| 716.3d | Resolves to exile; its controller may cast the creature later from there, or play it when it is a land (`gx-core::control::land` lists a card on an adventure with its main face); a spell that is countered or does not resolve goes to the graveyard, not to exile. Scenarios: `a-land-on-an-adventure-is-played-from-exile`, `the-land-drop-used-hides-the-land-on-an-adventure`, `a-countered-adventure-goes-to-its-owners-graveyard`, `an-adventure-with-an-illegal-target-goes-to-its-owners-graveyard`, `an-adventurer-commander-returns-to-the-command-zone-after-its-adventure`, `a-card-on-an-adventure-of-a-departed-seat-is-offered-to-no-one` | `gx-core::control::resolve` exile; `gx-core::control::land`; `CeRecord` cast permission | `frame` | follows: the permission is the owner's; gx follows |
| 716.4 | Elsewhere: normal characteristics only | `gx-state::zone` face reset; cast as its creature it is only the creature on the stack (`an-adventurer-cast-as-its-creature-is-only-the-creature-on-the-stack`, mutant `AdventureShown`) | `event` | follows; gx follows |
| 716.5 | Choosing the inset's name | `gx-core::control::choose` (`choose::kind::NAME`, `Program::choosable_names`, `Program::name_count`); scenarios `an-adventure-card-offers-both-names`, `each-adventurer-card-offers-its-own-two-names` (mutants `NameListsCombinedFaces`, `NameDropsBackFace`) | `decision` | follows; gx follows |
| 717 | Group title | none | `definition` | none |
| 717.1 | Class frame | `gx-compile::layout` class layout | `definition` — class layout lowers (#1071a) and compiles (#1071b); real-card program wiring waits on `RealBook` | n/a: definitional |
| 717.2, 717.2a | Class level bars: activated level-up at sorcery speed, and statics per level | `gx-compile::class` class bar expansion | `compile` — `717.2a` proven by scenario + mutant in the scenario program; lowers from the parse (#1071a); compiles from `Lowered` (#1071b); the real-card program serves the gates and the bars from `gx-bench::real::class`; the "becomes level N" trigger lowers (`gx-front::lower::ability::event`), compiles to an `On::ClassLevel` row gated at its level (`gx-compile::layout`) and fires on the level just reached (`gx-core::trigger::program`), proven by a core test; some real Class faces lower, the rest refuse on other kinds | follows; gx partial; open subrules: 717.2b, 717.2c; 717.2 itself follows (a-class-level-gates-its-later-abilities) |
| 717.2b | Level is a non-copiable designation kept even if it stops being a Class | `gx-state::store` `DESIGNATION` class level | `table` | follows; gx not-impl: no scenario cites it |
| 717.2c | "Gain a level" means activate a level bar | `gx-compile::keyword`; the bar's resolution raises the level in `gx-core::control::resolve::levels` (`scenarios/717/an-unbarred-ability-works-after-the-class-gains-a-level.scn`, mutant `ClassBarGainsNoLevel`) | `compile` | follows; gx not-impl (717.2c not-impl) |
| 717.2d | No level reads as 1 | `gx-compile::filter` level read default | `filter` — proven by scenario + mutant in the scenario program; real cards do not lower to this yet (#1071a, #1071b; real-card program pending an owner decision on `crates/gx-bench/src`) | follows; gx partial (717.2d partial) |
| 717.3 | Unbarred abilities work normally | `gx-compile::keyword`; level-1 rules hold above level 1 (`scenarios/717/an-unbarred-ability-works-after-the-class-gains-a-level.scn`, mutant `ClassUnbarredLapses`); an unbarred trigger and an unbarred activated ability work at level 2 (`an-unbarred-trigger-still-triggers-after-the-class-gains-a-level`, `an-unbarred-activated-ability-works-after-the-class-gains-a-level`; mutants `ClassUnbarredTriggerLapses`, `ClassUnbarredActivatedLapses`) | `compile` — the real-card program serves the level-1 gates from `gx-bench::real::class` | follows; gx follows |
| 717.4 | Leveler level counters are not class levels | `gx-compile::keyword` separate expansions | `compile` | follows; gx not-impl: no scenario cites it |
| 718 | Group title | none | `definition` | none |
| 718.1, 718.2, 718.2a, 718.2b | Attractions and the Attraction deck | `gx-state::zone` per-seat Attraction deck zone; deck checks in `gx-core::control::game` | `event` | not-impl |
| 718.3 | An Attraction card enters the battlefield from the command zone via an effect | `gx-core::exec` open-an-attraction effect (701.51) | `op` | not-impl |
| 718.4 | Roll to visit Attractions as the precombat main phase begins | `gx-core::control::step` turn-based action (703.4g, 701.52) | `frame` | not-impl |
| 718.5 | Visit abilities | `gx-compile::keyword` visit trigger | `compile` | not-impl |
| 718.6, 718.6a | Astrotorium-back cards go to the junkyard pile instead | `gx-core::replace` zone replacement to the pile | `index` | not-impl |
| 719 | Group title | none | `definition` | none |
| 719.1, 719.2 | Prototype frame: alternative cost and P/T | `gx-compile::layout` prototype row | `compile` — `719.2` proven by scenario + mutant in the scenario program; lowers from the parse (#1070b); the real-card program serves face 1 as the prototype row (`gx-bench::real::faces`: the card's row with the prototype's cost, mana value, colours, power and toughness), so a real Prototype card is offered and cast prototyped (`719.1`: `a-real-prototype-card-casts-prototyped`, toggle `prototype-lowers-as-normal`) | follows; gx partial (719.1 not-impl) |
| 719.2a | The alternative values are copiable | `gx-view::chars` `CopyVal` | `view` | follows; gx follows |
| 719.3 | Choose normal or prototyped as you cast | `gx-core::control::cast` | `frame` — proven by scenario + mutant in the scenario program (`scenarios/719/a-prototyped-permanent-has-the-alternative-characteristics.scn`, `PrototypeWholeCost`); real cards cast prototyped through `gx-bench::real::faces` (`a-real-prototype-card-casts-prototyped`) | follows; gx follows |
| 719.3a, 719.3b | Only the prototype values are checked and kept, on the stack and battlefield | `gx-view::chars` layer 0 by `cast_as` | `view` — proven by scenario + mutant in the scenario program (719.3b also by `scenarios/719/a-prototyped-permanent-has-the-alternative-characteristics.scn` and `casting-a-prototype-card-normally-keeps-the-normal-characteristics.scn`, `PrototypeIgnoredOnBattlefield`, `FacesIgnored`); a real card's prototyped face is served by `gx-bench::real::faces` | follows; gx follows |
| 719.3c, 719.3d | Copies of a prototyped spell or permanent are prototyped | `gx-view::chars` `CopyVal` names the prototype row; 719.3c: `gx-state::event::emit::copies` (`a-copy-of-a-prototyped-spell-is-prototyped`, `CopySpellFaceDropped`); 719.3d: `gx-core::exec::faces` token copy (`a-copy-of-a-prototyped-permanent-has-the-prototype-values`, `TokenCopyFaceDropped`) | `view` | follows; gx follows |
| 719.4 | Elsewhere, and when not prototyped: normal values | `gx-state::zone` face reset | `event` — proven by scenario + mutant in the scenario program (also `scenarios/719/a-prototyped-permanent-has-the-alternative-characteristics.scn` and `casting-a-prototype-card-normally-keeps-the-normal-characteristics.scn`, `PrototypeShown`); a real card's prototyped face is served by `gx-bench::real::faces` | follows; gx follows |
| 719.5 | Other characteristics are shared | `gx-compile::layout` prototype row overrides cost, P/T, colour only | `compile` — proven by scenario + mutant in the scenario program; lowers from the parse (#1070b); the real-card program's prototyped face keeps every other characteristic of the card's row (`gx-bench::real::faces`) | follows; gx follows |
| 720 | Group title | none | `definition` | none |
| 720.1, 720.2 | Case frame; no rules meaning | none | `definition` | n/a |
| 720.3, 720.3a | To solve: end-step trigger that solves it | `gx-front::lower::case` builds the trigger; `gx-core::control::resolve` solves on resolution (`scenarios/720/a-case-with-an-empty-hand-solves-at-the-end-step-and-its-solved-ability-works.scn`, mutant `CaseSolveSkipped`); not at an opponent's end step (`a-case-is-not-solved-at-an-opponents-end-step`, mutant `StepTriggerAnySeat`) | `compile` — proven by `gx-front` `tests/case_layout.rs`, `gx-compile` `tests/case_rows.rs` and `gx-bench` `tests/real_case.rs`; the engine half by `gx-core` `tests/case_layout.rs` | follows; gx not-impl (720.3 not-impl, 720.3a not-impl) |
| 720.3b | Solved is a designation | `gx-state::store` `DESIGNATION` solved (`scenarios/720/a-case-with-an-empty-hand-solves-at-the-end-step-and-its-solved-ability-works.scn`, mutant `SolvedDesignationDropped`); it stays solved when the condition later fails (`a-solved-case-stays-solved-when-its-condition-no-longer-holds`, same mutant) | `table` | follows; gx not-impl (720.3b not-impl) |
| 720.3c | Solved abilities work only while solved | `gx-compile::case` gates (`CaseRows`) read by the engine's solved gates (`scenarios/720/an-unsolved-case-does-not-use-its-solved-ability.scn`, mutant `SolvedGateIgnoresDesignation`) | `compile` — proven by `gx-compile` `tests/case_rows.rs` and `gx-bench` `tests/real_case.rs` | follows; gx not-impl (720.3c not-impl) |
| 721 | Group title | none | `definition` | none |
| 721.1, 721.2 | Omen frame; the inset gives alternative spell characteristics | `gx-front::lower::faces` (`Layout::Omen`), `gx-compile::layout` inset row (Omen) | `compile` | follows; gx not-impl: no scenario cites them |
| 721.2a | "Has an Omen" | `gx-compile::filter` layout bit | `filter` | follows; gx not-impl: no scenario cites it |
| 721.2b | The inset is copiable | `gx-view::chars` `CopyVal` | `view` | follows; gx not-impl: no scenario cites it |
| 721.2c | One card | `gx-compile::layout` one object | `compile` | follows; gx not-impl: no scenario cites it |
| 721.3 | Choose normal or Omen as you cast | `gx-core::control::cast` | `frame` | follows; gx not-impl (721.3 not-impl) |
| 721.3a, 721.3b | Only the inset is checked and exists on the stack | `gx-view::chars` layer 0 by `cast_as` | `view` | follows; gx not-impl: no scenario cites them |
| 721.3c | A copy of an Omen spell is an Omen | `gx-core::exec` copy keeps `cast_as` | `op` | follows; gx not-impl: no scenario cites it |
| 721.3d | Resolves by shuffling into the library | `gx-core::control::resolve` (`destination`, `finish`) | `frame` | follows: shuffle only on resolution; a countered or fizzled Omen goes to the graveyard; gx follows |
| 721.4 | Elsewhere: normal characteristics | `gx-state::zone` face reset | `event` | follows; gx not-impl: no scenario cites it |
| 721.5 | Choosing the Omen's name | `gx-core::control::choose` | `decision` | follows; gx not-impl: no scenario cites it |
| 722 | Group title | none | `definition` | none |
| 722.1 | Station frame | `gx-compile::layout` station layout | `definition` | n/a |
| 722.2, 722.2a, 722.2b | Station symbols: abilities, and creature with base P/T, at N or more charge counters | `gx-front::lower::stages`: one static of the source per band ability (a keyword, a printed static, and "is an artifact creature" with base size, layers 4 and 7b), each gated by `StaticCond::SourceMatches` over the band's counters, so the view reads the source's own counters (611.3a); a band with a greatest count, a level-up band or several stages refuses by name; a triggered band ability leads with an event-time condition that the source has the counters (603.2, 603.6) and an activated one carries the same as its activation limit (602.5b); the Station ability (`Mechanic::Station`, 702.184a) lowers in `gx-front::lower::mech` to a sorcery-speed tap-another-creature ability whose charge counters are the tapped creature's power (400.7j) | `compile` | follows (scenario `a-station-band-applies-at-its-charge-count`, engine point `static-source-filter-ignored`); gx partial (722.2a partial, 722.2b partial) |
| 722.2c | Off the battlefield, no P/T | `gx-compile::layout` station row has no printed P/T | `compile` | deviates: keeps printed P/T; gx not-impl: no scenario cites it |
| 722.3 | Striations have no other meaning | none | `definition` | n/a |
| 722.4 | Other abilities, including station, work normally | `gx-compile::keyword` | `compile` | follows; gx not-impl: no scenario cites it |
| 723 | Group title | none | `definition` | none |
| 723.1, 723.2 | Preparation frame; the inset is a prepare spell | `gx-compile::layout` inset row (prepare) | `compile` | follows; gx unbuilt (#2378): no prepare op; nothing sets `PREPARED` |
| 723.2a | "Has a prepare spell" | `gx-compile::filter` layout bit | `filter` | follows; gx unbuilt (#2378): no prepare op; nothing sets `PREPARED` |
| 723.2b | The inset is copiable | `gx-view::chars` `CopyVal` | `view` | follows; gx unbuilt (#2378): no prepare op; nothing sets `PREPARED` |
| 723.2c | One card | `gx-compile::layout` one object | `compile` | follows; gx unbuilt (#2378): no prepare op; nothing sets `PREPARED` |
| 723.3 | The inset is never cast directly | `gx-core::control::cast::faces` lists face 0 only for the card; mutant `PrepareSpellCastFromHand` (`eng_prepare`) | `view` | follows; gx partial (723.3 partial): scenario `the-prepare-spell-is-never-cast-from-its-card` (a real card in hand and in the graveyard) |
| 723.3a, 723.3b | Becoming prepared and unprepared | `gx-core::exec` `Designate` prepared; mutants `PreparedTwiceCopiesTwice` (`eng_prepare`) `PrepareCompiledUndesignated` (`cr_compile_prepare`) and `EntersPreparedLate` (`eng_prepare`) | `op` | partial; gx partial (723.3a partial): `DESIGNATE`/`UNDESIGNATE obj, OBJ_PREPARED` (`exec::prepare`); scenarios `a-prepared-permanent-has-one-copy-of-its-prepare-spell-in-exile` and `a-real-prepare-card-becomes-prepared-on-its-trigger-and-offers-its-spell-copy`; "becomes prepared" lowers and compiles (`gx-front::lower::lanes::prepare`, `gx-compile::routine::prepared`); "enters prepared" lowers to `Ability::EntersPrepared` (`gx-front::lower::enter`), compiles to `gx_prog::enter::Entry::prepared` and the entry designates and makes the copy in the batch of the move (`gx-core::act::entering::prepared`; scenarios `a-real-card-cast-from-hand-enters-prepared`, `a-real-card-put-onto-the-battlefield-enters-prepared`, `a-token-copy-of-a-prepare-card-enters-prepared`, `a-prepare-card-entering-under-another-player-is-prepared-for-them`); the unprepare effect is not built (#2378) |
| 723.3c | On becoming prepared, a copy of the prepare spell is made in exile for casting | `gx-core::trigger` on `Designate` creates the copy; mutants `PreparedStaysAfterCast` and `PreparedCopyCastableByOwner` (`eng_prepare`) | `index` | follows; gx partial (723.3c partial): the copy is made in the same batch, linked by `marks::link::PREPARED_COPY`, spared by 704.5e only while its permanent is prepared on the battlefield (`control::sba::prepared`); scenario `the-copy-of-a-prepare-spell-goes-when-its-permanent-is-not-prepared`; the copy is cast from exile by the permanent's controller now, at its own timing and cost (`gx-core::control::cast::origin::prepared`, cast operand face nibble 5 under the impulse mode), the permanent is unprepared in the cast's own batch (601.2i), and a prepared permanent that phases in has a copy made again (`exec::prepare::remake`); scenarios `the-controller-casts-the-prepare-spell-copy-and-the-permanent-is-unprepared`, `a-prepare-spell-copy-is-offered-to-its-permanents-controller-and-nobody-else`, `a-cast-of-the-prepare-spell-copy-that-is-taken-back-leaves-the-permanent-prepared`, `a-prepared-permanent-that-phases-out-loses-its-copy-and-has-one-again-as-it-phases-in`; the copy's own cast, not the card's, is never offered from the card itself (723.3, #2378) |
| 723.3d | A copy of a prepare spell is a prepare spell | `gx-core::exec` copy keeps `cast_as` | `op` | partial; gx unbuilt (#2378): no prepare op; nothing sets `PREPARED` |
| 723.4 | In every zone: normal characteristics | `gx-view::chars` layer 0 main row | `view` | follows; gx unbuilt (#2378): no prepare op; nothing sets `PREPARED` |
| 723.5 | Choosing the prepare spell's name | `gx-core::control::choose` | `decision` | follows; gx unbuilt (#2378): no prepare op; nothing sets `PREPARED` |

## How the reference engines do it

![gorge: follows of traced rows, CR 715 to 723: 715 13 and 12; 716 12 and 12; 717 8 and 7; 718 9 and 0; 719 10 and 10; 720 6 and 4; 721 12 and 12; 722 7 and 4; 723 12 and 10 (traced rows, gorge follows).](img/715-723-card-frames-1.svg)

Taller bar: rows; shorter: follows.

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | coverage rows 715 to 723 | follows most; 718 not implemented; 722.2c deviates | Inset frames are held on the card and reset on every non-battlefield move; read ahead (715.3b) is not registered; Attractions have no deck. |
| Forge | [`getFaceupCardStateName`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/card/Card.java#L4313) | not established | A prepared-spell state is one of the named face states. Other frames were not read. |
| XMage | not read | not established | |
| phase.rs | [`apply_prototype_characteristics`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/layers.rs#L7533) | not established | Prototype values are applied in the layer pass; not traced further. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 8 rows</summary>

| Scenario | Proves |
|---|---|
| Proliferate a Saga from I to II: chapter II triggers; final chapter resolves, then the Saga is sacrificed | 715.2b, 715.4 |
| Adventure cast, resolves to exile, creature cast from exile | 716.3d |
| Class at level 2 stops being a Class and keeps its level | 717.2b |
| Prototype cast at its smaller size, then flickered: full size | 719.3b, 719.4 |
| Case solved at end step, then its solved static applies | 720.3a, 720.3c |
| Omen cast resolves into the library, shuffled | 721.3d |
| Station with 7 charge counters at threshold 7 becomes a creature; in hand it has no P/T | 722.2b, 722.2c |
| Permanent becomes prepared: a castable copy of its prepare spell appears in exile | 723.3a, 723.3c |

</details>
