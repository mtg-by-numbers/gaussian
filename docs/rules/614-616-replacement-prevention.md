# CR 614 to 616 Replacement effects, prevention effects and their interaction

Replacement and prevention effects live in `gx-core::replace` with
`gx-view::repl_index`: `act` probes every replaceable event before `emit`
writes it ([D4](../hld/00-decisions.md)), resolving an event batch's replacements
together before any event of it is written, and a `Replace` frame applies candidates in the CR 616.1 replacement classes with an
applied set per event. Self-replacement effects are compiled into the proposing
routine. Mechanism: [replacement and prevention](../hld/07-replacement.md); damage
parts: [CR 120](120-damage.md). Terms: [glossary](../glossary.md).

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 614 | Group title | none | `definition` | none |
| 614.1 | Some continuous effects are replacement effects | `gx-core::replace`; a card's own definitions come from `Program::repl_defs` (scenario word `replacement`, a stub card's from `repl_index::stub`, a real card's by `gx-front::lower::replace` and `gx-compile::replace`) | `index` | follows |
| 614.1a | "Instead" effects are replacement effects | `gx-compile::routine` instead routine; a real card's gain-life "instead" (cancel, then gain the event's amount plus a constant) by `gx-compile::replace`; a battlefield-to-graveyard "exile it instead and create a token" (`Repl::DiesExileInstead`) is the `Die` zone-move row with the `EXILE_RIDER` routine, whose token `gx-core::replace::rider` stages as a child of the exiled move | `compile` | follows |
| 614.1b | "Skip" effects are replacement effects | `gx-compile::routine` skip routine on a begin proposal | `compile` | follows |
| 614.1c | "Enters with", "as enters", "enters as" are replacements | `gx-core::act::entering`: a card's own "enters with counters" (`Program::entry`; scenario word `enters-with KIND N\|x`, X from the cast, 107.3m) adds `AddCounters` rows to its entering batch before any probe; "enters tapped unless ..." (`TAPPED_IF`) tests its conditions on the battlefield before the move (614.12, `trigger::cond::holds`), and "unless you have two or more opponents" counts the controller's opponents still in the game (`cond::OPPONENTS`, 102.2, 102.3, 800.4a; scenario word `enters-tapped-unless-opponents N`, scenario `enters-tapped-unless-two-opponents-counts-those-still-in-the-game`); "as this enters, choose a creature type or a colour" (lowered from the release's `ChooseValue` by `gx-front::lower::enter` to `Entry::choose` and compiled by `gx-compile::enter`; `CHOOSE_TYPE`, `CHOOSE_COLOUR`; scenario words `enters-choose-type`, `enters-choose-colour`) stages a mark row and `gx-core::control::replace`'s entry stage asks the controller-to-be before phase 1, the answer a `LinkSet` mark on the object the move makes that `gx-core::chosen` reads (607.2, 205.3m, 105.1; scenarios `as-it-enters-choose-a-creature-type`, `as-it-enters-choose-a-colour`, tests `entry_choice`); and other objects' entries by a permanent's grant (`Program::entry_grants`, `gx-core::act::entering::grant`; scenario word `grant-entry "SUBTYPE"\|TYPE\|chosen\|any N`), where a grant on the granter's chosen creature type (`grant_flags::CHOSEN_TYPE`) reads that permanent's chosen-type mark (607.2) once per granter and one that recorded no choice grants nothing (scenario `other-creatures-of-the-chosen-type-enter-with-a-counter`), read for the seat the move makes the controller (the resolving spell's controller from the stack, else the card's owner; 110.2a, 608.3) and on the entering face as it would exist, where a face-up changeling is every creature type (702.73a; scenario `an-entry-grant-counts-a-changeling`) — which an object entering face down (a move turned face down, a face-down spell) and a token copy of a face-down permanent meet as a 2/2 creature with no subtypes (708.2a, 707.2; scenario `a-face-down-creature-gets-a-creature-entry-grant`), the own entry's and the granted counters of one kind put as one `AddCounters` row (122.6, 616.1); and a counted entry ("enters with a +1/+1 counter for each Zombie card in your graveyard", lowered by `gx-front::lower::enter` to an `Entry::counters` amount of `Value::Count` over a graveyard you own, compiled to `Entry::counted`: `conds[1]` as a `cond::COUNT` test while `TAPPED_IF` is clear) counts the cards in the entering object's controller's graveyard before the batch is written (`gx-core::act::entering` `counted_amount`, 614.12; scenario word `enters-with-per-in-graveyard`, scenario `enters-with-a-counter-per-graveyard-card`); `gx-compile::keyword` ETB replacement entries | `event` | partial: some static bonuses stay abilities |
| 614.1d | "Enters tapped" and "objects enter ..." are replacements | `gx-core::act::entering`: a card's own "enters tapped" sets its `ZoneMove`'s `enter_face::TAPPED` bit (no `Tap` event; scenario word `enters-tapped`), and an instruction that puts a card onto the battlefield tapped asks for the same bit (`PUT_ONTO_BATTLEFIELD`'s `TAPPED` flag, `gx-compile::routine::put_from_hand` for a put from a hand); a token created tapped (`Effect::CreateTokensTapped`, lowered from `CreateTokens` with `entry.tapped`) is a token face whose row enters tapped (`gx-compile::tokens`, `Face::tapped`; the program deduplicates faces by recipe and that bit), so it arrives tapped with no `Tap` event; `gx-compile::keyword` ETB replacement entries | `event` | follows |
| 614.1e | "As turned face up" is a replacement | `gx-view::repl_index` turn-face-up bucket | `index` | follows |
| 614.2 | Replacements of damage from a source (see 609.7) | `gx-view::repl_index` damage bucket, source filter | `filter` | follows |
| 614.3 | No special restriction on casting a replacement source | none: no check exists | `definition` | follows |
| 614.4 | Must exist before the event | `gx-core::exec::effect` `SHIELD` stages the body shield row a resolving spell makes (`gx-compile::routine::shield`), and the `gx-core::replace` probe reads the index as it stands | `index` | follows; gx follows: `gx-compile::routine::shield` (a created prevention shield is a replacement effect, 615.1); scenarios `a-prevention-shield-made-in-response-stops-the-damage-but-never-undoes-earlier-damage` |
| 614.5 | One opportunity per event and its replacements | `gx-core::control::replace` applied set, inherited by child events | `frame` | follows: x4, not x2 or a loop; a departure under an open frame keeps each applied entry applied by what the entry is, even when the source's own entries change (`gx-core/tests/fx14_rebuild_keys.rs`) |
| 614.6 | A replaced event never happens; the modified one does | `gx-core::act` emits only the surviving event; the exile-instead rider's token is a row of the modified event, not a trigger | `event` | follows |
| 614.7 | A replacement of an event that does not happen does nothing | `gx-core::exec` `DRAW` proposes nothing for no cards and `DESTROY` nothing for an indestructible permanent, and the `gx-core::replace` probe runs only on proposed events | `index` | follows; gx follows: `gx-front::lower::replace` and `gx-compile::replace` (the replacement sources), with the draw and destroy ops every game runs; scenarios `a-replacement-of-an-event-that-never-happens-does-nothing` |
| 614.7a | 0 damage is no event; increasing replacements do nothing | `gx-core::exec` `DEAL_DAMAGE` returns before staging at 0 (before `gx-core::replace` probes) | `op` | follows |
| 614.8 | Regeneration is a destruction replacement | `gx-core::replace::regen` (`gx-view::repl_index::routine::REGENERATE` on `ZoneMove` cause `Destroy`) | `index`, proven by `regeneration-replaces-destruction-with-tap` | partial: the shield row exists (flags bit 0); no compile route creates one, no can't-be-regenerated (701.19c), no static regeneration (701.19b) |
| 614.9 | Redirecting damage to another recipient | `gx-compile::routine` instead routine with a new recipient | `compile` | follows |
| 614.10 | Skipping an event, step, phase or turn | `gx-core::control::step` begin proposals; skip routine | `frame` | partial: combat phases only |
| 614.10a | Nothing scheduled for a skipped step happens | `gx-core::control::step` dropped proposal fires no step-begin trigger | `frame` | follows: a step queued after a skipped step never runs |
| 614.10b | "Skip, then do X" is one replacement | `gx-compile::routine` instead routine | `compile` | unknown: not audited; gx follows: scenario `skip-step-gain-instead` (one replacement skips each step and gains life) |
| 614.11 | Draw replacements apply with an empty library | `gx-core::exec` `DRAW` proposes the draw whatever the library holds (`gx-state::event` `Draw`) | `event` | follows; gx follows: `gx-front::lower::replace` and `gx-compile::replace` (the replacement sources) and the engine draw op; scenarios `a-draw-replacement-applies-with-no-cards-in-the-library` |
| 614.11a | A replaced draw within a sequence completes before the next | `gx-core::exec` draw loop, one proposal per draw | `op` | unknown: not audited; gx follows: `gx-front::lower::replace` and `gx-compile::replace` (the replacement sources) and the engine draw loop; scenarios `a-replaced-draw-finishes-its-draws-before-the-sequence-resumes` |
| 614.11b | Draw plus an action on that card when the draw is replaced | `gx-compile::routine` the action names the drawn card register | `compile` | unknown: not audited; gx partial: draw replaced is handled, but a following action on 'that card' when the draw is replaced is untested and unverified |
| 614.12 | Entering replacements see the permanent as it would exist; a redirected entry drops its own counter rows (122.6) | `gx-core::replace` ETB projection, `replace::entering::attach_holds` | `index` | follows |
| 614.12a | Choices for entering replacements are made before entering | `gx-core::control::replace`'s entry stage (`Replace` frame at `step` `ENTRY`) poses a `Choose` of kind `TYPE` or `COLOUR` above itself before phase 1, so nothing of the batch is written until the controller-to-be answers; one batch making several such entries asks them in APNAP order (`gx-core::replace::apnap_order`, which counts a pending mark as a question the batch will ask, CR 101.4); the mark row is freed by the turn sweep once its object is gone (CR 400.7) (`gx-core::control::choose::chosen`, `gx-core::chosen`; tests `entry_choice`, `entry_choice_sweep_apnap`) | `decision` | follows; gx follows (an-entry-size-choice-sets-the-base-size) |
| 614.12b | Combined costs of several entering choices must be payable | `gx-core::control::replace` joint legality of the choice | `check` | unknown; gx not-impl: no joint payability check for several entering choices found in `gx-core::control::replace` |
| 614.12c | Enter with a chosen anchor-word ability | `gx-front::lower::enter` word choice; `gx-compile::anchor` anchored trigger row tests the chosen word | `compile` | partial: an anchored triggered ability functions only for its chosen word (`scenarios/614/a-chosen-anchor-word-ability-works-as-the-card-enters.scn`); an anchored static is refused by name (`shape:anchor word on Static`) |
| 614.13 | Entering replacements may move other objects | `gx-core::control::replace` instead routine | `frame` | unknown: not reached; gx not-impl: entering replacements only modify the entering object; none move other objects |
| 614.13a | Choosing a number of objects while applying; nothing already entering or leaving a zone in the same event may be chosen (widened at the 2026-11-06 pin from objects entering to objects entering or leaving any zone; the old no-second-move subrule is gone) | `gx-core::control::choose` candidates exclude every ObjRef in the event's move set | `decision` | unknown: not reached; gx not-impl: no choosing of objects while applying an entering replacement |
| 614.13b | A library card that is entering is not milled or exiled | `gx-core::control::replace` excludes the moving ObjRef | `check` | unknown: not reached; gx not-impl: no entering-library-card exclusion for mill or exile effects |
| 614.14 | Exiling replacement linked to "the exiled cards" | `gx-compile::routine` linked-ability id written on the exiled objects | `compile` | unknown; gx not-impl: no linked 'the exiled cards' record written by exiling replacements found |
| 614.15 | Self-replacement effects are part of the effect | `gx-compile::routine` inline branch before the proposal | `compile` | follows |
| 614.16 | Token and counter replacements also apply to replacement output | `gx-core::control::replace` child events probe the index | `index` | follows |
| 614.17 | "Can't" effects are not replacements but work alike | `gx-view::repl_index` entries of replacement class can't | `index` | follows |
| 614.17a | "Can't" must exist before the event | `gx-core::replace` probe | `index` | follows |
| 614.17b | No paying a cost that includes an event that can't happen | `gx-core::cost` probes the can't replacement class before payment | `check` | unknown; gx partial: tap and life-payment costs check a `can't` replacement (`gx-core::control::activate::costs`); other event costs (sacrifice, discard, exile) do not |
| 614.17c | An event that can't happen takes only self-replacement | `gx-core::control::replace` replacement class can't ends the frame | `frame` | unknown; gx follows: scenario `cant-gain-life` (the can't class ends the replacement frame) |
| 614.17d | "Can't" effects on entering | `gx-view::repl_index` can't replacement class on the to-battlefield bucket | `index` | follows |
| 615 | Group title | none | `definition` | none |
| 615.1 | Some continuous effects are prevention effects | `gx-core::replace`; a static replacement's definition comes from `Program::repl_defs` (scenario word `replacement prevent-combat-damage-to-self`; a real card's combat-damage prevention lowered by `gx-front::lower::replace` and compiled by `gx-compile::replace`), and one a resolution creates from `Program::repl_routine` keyed by the row's `rider`, staged by the `SHIELD` op (D-M1S-3; scenario word `replacement-routine`; a real card's `Effect::CreateShield` lowered by `gx-front::lower::lanes::m1_t8` and compiled by `gx-compile::replace::created` into the row `gx-compile::routine::shield` emits, served by the spell routine's id). A shield row's duration (`gx-state::event::emit::shield_dur`, read through `emit::dur`) names the point that ends it, `gx-core::control::leave::Ends`: cleanup's end-of-turn (514.2), the controller's next turn (611.2b), the combat phase's end (511.3), or static, which no clock ends | `index` | follows |
| 615.1a | "Prevent" effects are prevention effects | `gx-compile::routine` prevent routine; `gx-state::event` `ShieldAdd` | `compile` | follows |
| 615.2 | Prevention of damage from a source (see 609.7) | `gx-view::repl_index` damage bucket, source filter: `gx-core::replace::source_ok` reads the entry's source code, and a created shield's "non-`SUBTYPE` creatures" is `repl_index::filter::NON_SUBTYPE_CREATURE`, whose subtype id is the entry routine's 12-bit argument (`gx-compile::replace::created` writes it; the `SHIELD` routine reads no argument of its own) | `filter` | follows |
| 615.3 | No special restriction on casting a prevention source | none: no check exists | `definition` | follows |
| 615.4 | Must exist before the damage event | `gx-core::exec::effect` `SHIELD` stages the shield a resolving spell makes (`gx-compile::routine::shield`), and the `gx-core::replace` probe reads the shields as they stand | `index` | follows: shields registered at resolution; gx follows: `gx-compile::routine::shield`; scenarios `a-prevention-shield-made-in-response-stops-the-damage-but-never-undoes-earlier-damage` |
| 615.5 | A prevention rider runs right after the prevention | `gx-core::control::replace` rider ops after the event | `frame` | partial: rider scope unbound |
| 615.6 | Prevented damage never happens | `gx-state::event` no `DamageDealt` for prevented amounts | `event` | follows |
| 615.7 | Shields of N damage; the recipient chooses among sources | `gx-core::control::replace` shield split decision | `decision` | follows: the shield's player chooses the amount per row (bits 16 to 23 of the `CHOOSE` operand, or decline); shields with `min(left, row_amount)` over 255 fall back to greedy apply/decline |
| 615.8 | "The next time a source would deal damage" | `gx-core::replace` once shield serves one source's rows of the batch, then ends | `index` | follows |
| 615.9 | Prevention from a source of a player's choice | `gx-core::control::choose` at resolution; filter rechecked at damage | `decision` | follows |
| 615.10 | Static prevention of a specific amount, per event | `gx-view::repl_index` static entry with amount | `index` | follows |
| 615.11 | Shields over several untargeted recipients | `gx-state::store` one shield per recipient; a body row may carry no recipient, and then its definition's affected filter decides (D-M1S-3) | `table` | follows |
| 615.12 | Damage that can't be prevented: riders run, shields keep | `gx-core::control::replace` unpreventable flag on the event | `frame` | partial: some riders |
| 615.12a | A prevention applies once to unpreventable damage | `gx-core::control::replace` applied set | `frame` | follows |
| 615.13 | Triggers on prevented damage, once per prevention | `gx-core::trigger` observes `ShieldUse` | `index` | follows |
| 616 | Group title | none | `definition` | none |
| 616.1 | Affected controller, owner or player chooses; APNAP | `gx-core::replace` decider; rows sorted APNAP before phase 1 | `decision` | follows; gx partial; open subrules: 616.1b, 616.1c, 616.1d, 616.1g |
| 616.1a | Self-replacement first | `gx-front::lower::flow` `If` then/otherwise branch | `compile` | follows |
| 616.1b | Then control-on-entering effects | `gx-view::repl_index` replacement class control | `index` | not-impl: never read |
| 616.1c | Then copy-on-entering effects | `gx-view::repl_index` replacement class copy | `index` | not-impl: copy layer dropped |
| 616.1d | Then back-face-up entering effects | `gx-view::repl_index` replacement class back face | `index` | unknown: not reached; gx not-impl: `repl_index::class::BACK_FACE` is defined but no entry is assigned it; never read |
| 616.1e | Then any applicable effect | `gx-core::control::replace` Choose over replacement class other | `decision` | follows |
| 616.1f | Repeat over effects not yet applied | `gx-core::control::replace` re-probe with the applied set | `frame` | follows |
| 616.1g | An effect on a contained event waits for the outer one | `gx-core::control::replace` nested frame pushed after the outer choice | `frame` | unknown; gx follows (code read): `gx-core::replace` re-probes with the applied set; related scenario `a-modified-event-meets-a-new-replacement` |
| 616.2 | Effects that become applicable after a modification | `gx-core::control::replace` re-probe | `frame` | follows |

## How the reference engines do it

```mermaid
xychart-beta
  title "CR 614 to 616: rule ids (of 64) each engine's source names"
  x-axis ["gorge rows", "phase.rs cites", "Forge cites", "XMage cites"]
  y-axis "rule ids" 0 --> 64
  bar [61, 50, 8, 12]
```

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`applyReplacements`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/replacement.go#L56), [`replacementAskPlayer`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/replacement.go#L842) | follows 38, partial 6, not-impl 2, unknown 15 | Coverage rows: the 616.1b and 616.1c classes are never read; 614.12b to 614.14 not reached. The affected player decides, and an applied set drops spent effects (616.1f). |
| Forge | [`ReplacementHandler.run`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/replacement/ReplacementHandler.java#L187), [`ReplacementLayer`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/replacement/ReplacementLayer.java#L8) | 616.1b to 616.1d correct; 614.5 partial | Layers CantHappen, Control, Copy, Transform, Other run in that order and "can't" is never a choice (614.17c). The applied marks are one handler-wide set, cleared after each run. |
| XMage | [`ContinuousEffects.replaceEvent`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/effects/ContinuousEffects.java#L850) | 614.5 correct; 616.1 partial | The event carries the ids of effects applied to it. The event's player id chooses, which is the affected player only if the event was built that way. |
| phase.rs | [`pipeline_loop`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/replacement.rs#L13055), [`replace_event`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/replacement.rs#L13290) | 616.1a to 616.1e correct; 615.7 absent | Only the earliest 616.1 step present is offered; applied keys travel on the event. Its comment declares multi-source shield choice (615.7) out of scope. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 11 rows</summary>

| Scenario | Proves |
|---|---|
| Two counter doublers: x4 counters, once each | 614.5, 616.1f |
| Clone entering under a control-changing replacement: control replacement class first | 616.1b, 616.1c |
| A spell's own "instead" applies before a global replacement | 614.15, 616.1a |
| Shield of 3 against two simultaneous sources of 2: the controller splits | 615.7 |
| Unpreventable damage against a shield with a rider: rider runs, shield keeps 3 | 615.12, 615.12a |
| Skipped draw step: "next draw step" delayed trigger waits a turn | 614.10, 614.10a |
| Draw replacement on an empty library: no loss | 614.11, 704.5b |
| Paying a cost that requires an event that can't happen is not offered | 614.17b |
| Regeneration replaces destruction from lethal damage | 614.8, 704.5g |
| A created shield prevents combat damage only, for every recipient, until end of turn | 615.1, 615.11 |
| A spell's shield passes the sources its clause names: non-Spider combat damage is prevented, to every recipient, and a Spider's is dealt | 615.1, 615.3 |

</details>
