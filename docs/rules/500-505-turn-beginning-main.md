# CR 500 to 505 Turn Structure, Beginning Phase and Main Phase

A turn is the `Turn` frame walking the **turn plan**, and each step or main
phase is a `Step` frame with fixed stages: begin (expire "until" effects,
turn-based actions, "at the beginning of" triggers), priority if the step has
it, then end (expire effects, empty mana pools). Extra turns, phases and steps
are entries inserted into the plan. Mechanism:
[turn, priority and the control stack](../hld/04-control-stack.md); combat
steps (506 to 511) are in [combat](../hld/10-combat.md).
Terms: [glossary](../glossary.md).

## Mechanism

![Flow for CR 500 from Untap to next Turn: 12 boxes, coloured steps, decisions and stores.](img/500-505-turn-beginning-main-1.svg)

`AddStep` inserts a step or phase before or after a plan entry, and `AddTurn`
queues extra turns, newest first (500.7).

![Flow for CR 500 from StepBegin to Sba, TriggerOrder, Priority frames: 10 boxes, coloured steps, decisions and stores.](img/500-505-turn-beginning-main-2.svg)

`CeEnd` ends effects that last until this step (500.4). The turn-based actions
are phasing (502.1), day and night (502.2), untapping (502.3), the draw (504.1)
and Saga lore counters (505.4). "At the beginning of" triggers go to the pending
area (500.6). The untap step gives no priority. `StepEnd` empties mana pools and
ends effects that last until end of step (500.5).

| Facet | Read | Written |
|---|---|---|
| `TURN`, `TURN_PLAN` | yes | `StepBegin`, `StepEnd`, `TurnBegin`, `AddTurn`, `AddStep`, `SkipNext` |
| `CE` duration records | yes, by duration kind | `CeEnd` |
| `POOL` | no | `EmptyPool` |
| `TAPPED`, `PHASING`, `DESIGNATION` (day, night) | yes | untap step events |

Cost per step change: two events, an expiry probe of `ce` indexed by duration
kind, one `trig_index` probe for the step's beginning. No allocation.

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 500 | Group title | none | `definition` | none |
| 500.1 | Five phases in order; steps within them | `gx-prog::table` base turn plan | `table`; `gx-core::control::turn` writes the seat's `turns_taken` seat fact (`gx-state::facts::id::TURNS_TAKEN`) as each of its turn begins resolves | follows: a player rule "until your next turn" ends as that turn begins (`gx-core::control::step`; scenarios `a-real-hexproof-until-your-next-turn-holds-through-three-turns`, `a-real-hexproof-until-your-next-turn-ends-as-your-turn-begins`); gx follows; `TurnBegin` also keeps the most spells any one seat cast in the turn that ended in `spells_prev_max` (with undo), read as `Expr::SpellsLastTurnMax` by "if no spells were cast last turn" and "if a player cast two or more spells last turn" (CR 603.4, 601.2i; `gx-front::lower::history::last_turn`, trigger row `cond::SPELLS_LAST_TURN_MAX`; scenarios `a-real-werewolf-turns-over-only-after-a-turn-with-no-spell`, `a-real-werewolf-turns-back-only-after-a-player-casts-two-spells`, engine points `last-turn-max-active-seat-only`, `last-turn-max-sums-seats`); what happened to a player in the turn before, or since their own last turn, is a row kept as each turn begins (`gx-core::control::turn::keep_history`, `Program::history_kept`; `Expr::Earlier`; scenarios `a-real-upkeep-asks-whether-you-lost-life-in-the-turn-before`, `a-real-upkeep-asks-for-combat-damage-since-your-last-turn`, engine points `last-turn-is-any-turn-before`, `last-turn-is-your-last-turn`, `own-turn-keeps-the-count`) |
| 500.2 | A step with priority ends when the stack is empty and all pass | `gx-core::control::priority` pass counter | `frame` | follows; gx follows |
| 500.3 | A step without priority ends when its actions are done | `gx-core::control::step` | `frame` | follows; gx partial (500.3 partial) |
| 500.4 | Effects lasting until a step or phase end as it begins | `gx-core::control::step` Begin: `CeEnd` by duration | `frame` | partial: until-your-next-turn expiry timing |
| 500.5 | Effects lasting until end of a step expire; pools empty | `gx-core::control::step` End: `CeEnd`, `EmptyPool`; persisting mana stays (`control::step::pool`) | `frame` | follows; gx follows |
| 500.5a | "Until end of combat" ends with the combat phase | `gx-core::control::step` End of the combat phase; `ADD_EFFECT`'s `dur::END_OF_COMBAT` (`scenarios/500/until-end-of-combat-lasts-through-the-end-of-combat-step.scn`) | `frame` | follows; gx follows |
| 500.5b | "Until end of turn" follows 514.2 | `gx-core::control::step` cleanup (514.2); persisting mana turns plain there (`scenarios/500/a-real-attack-trigger-mana-stays-until-the-cleanup-step.scn`) | `frame` | follows; gx follows |
| 500.6 | "At the beginning of" triggers trigger as the step begins | `gx-core::trigger` probe on `StepBegin` | `index` | follows; gx follows |
| 500.7 | Extra turns go directly after; the newest is taken first | `gx-core::control::turn` extra-turn queue | `frame` | follows; gx follows |
| 500.8 | Extra phases go directly after; the newest first | `gx-core::control::turn` plan insertion; real cards: `gx-front::lower::lanes::m1p_combat` lowers `KeywordAction::AdditionalPhase` (combat, or combat and then main) to `Effect::AddCombat`, compiled to `ADD_COMBAT` (`gx-core::exec::m1p_combat`: the combat phase after the current phase; the pair only when that is a main phase) for the active seat, as "there is an additional combat phase" adds it in any player's turn (`scenarios/500/a-real-ability-adds-a-combat-phase-to-an-opponents-turn.scn`); a beginning phase, or a combat phase alone, after a phase of any kind is `Effect::AddPart` and the same op, and of two kinds added after one phase the newer comes first too (`scenarios/500/a-real-upkeep-step-added-later-comes-before-a-combat-phase-added-earlier.scn`) | `frame` | partial: same-step grant order |
| 500.9 | Extra steps go directly after or before a step | `gx-core::control::turn` plan insertion; "after this step" is `ADD_COMBAT`'s operand bit 0x40 (`scenarios/500/two-real-curses-add-an-upkeep-step-each-after-the-first.scn`) | `frame` | follows; gx follows |
| 500.10 | A step added after a phase creates that phase first | `gx-core::control::turn` plan insertion of phase and step (`scenarios/500/a-real-ogres-damage-adds-that-many-upkeep-steps-after-the-combat-phase.scn`) | `frame` | follows; gx follows |
| 500.10a | "You get" an extra step on another player's turn adds nothing | `gx-core::exec` `ADD_STEP` and `ADD_COMBAT` check the active seat (`scenarios/500/a-real-copied-ability-gives-no-upkeep-step-in-another-players-turn.scn`) | `op` | follows; gx follows |
| 500.11 | Skipping proceeds as though the step, phase or turn did not exist; the main phase added with a skipped combat still comes | `gx-core::control::turn` skip mask, `take` | `frame` | follows; gx follows |
| 500.12 | No game events between steps, phases or turns | `gx-core::control::step` emits `StepEnd` and `StepBegin` back to back | `frame` | follows; gx n/a |
| 501 | Group title | none | `definition` | none |
| 501.1 | Beginning phase: untap, upkeep, draw | `gx-prog::table` base turn plan | `table` | follows; gx follows |
| 502 | Group title | none | `definition` | none |
| 502.1 | Phasing happens first | `gx-core::control::step` untap TurnBased: `PhaseOut`, `PhaseIn` | `frame` | follows; gx follows |
| 502.2 | Day becomes night or night day | `gx-core::control::step` untap: reads the previous turn's cast `TALLY`, `Designate` | `frame` | not-impl: no day or night store write path; gx follows: `gx-core::control::daynight::untap`, scenario `day-turns-to-night-in-the-untap-step-on-a-real-card` |
| 502.2a | Shared team turns day and night | `gx-core::control::step` team day and night check; plan: [15](../hld/15-everything-in.md) | `deferred` | n/a |
| 502.3 | The active player untaps their permanents, simultaneously; one that says it does not untap stays tapped | `gx-core::control::step` untap: one `Untap` event batch, with the permanents other seats untap "during each other player's untap step" (the filter of `player_rule::kind::UNTAP_OTHERS`), `gx-view::chars::cant_untap` (the spare bit `gx-compile::rule` sets) skips it, choice when restrictions apply; "does not untap during its controller's next untap step" is the controller-following skip mark (`gx-compile::routine::untap_next`, `OBJ_SKIP_UNTAP` / `SKIP_UNTAP_BIT` in `EXERT_LINK`); permanents of some card types that don't untap during a player's next untap step are a row of that seat (`UNTAP_SKIP`, `Effect::SkipSeatsNextUntap`), asked of what is there in the step (611.2c), joined with others, and freed as the step ends (`a-real-land-that-came-after-the-untap-ban-stays-tapped-too`, `a-real-two-untap-bans-on-one-player-end-with-the-same-step`); "your next untap step" is a mark on the step of the player who controls the ability (109.5; `Effect::SkipYourNextUntap`, `OBJ_SKIP_YOUR_UNTAP`, that seat's bit in `EXERT_LINK`), used up by that step whoever controls the permanent then (`a-real-your-untap-lock-spares-the-owner-who-gets-the-creature-back`, `a-real-your-untap-lock-is-used-up-while-another-player-has-the-creature`); "untap all creatures you control during each other player's untap step" is `Rule::UntapEachOtherStep`, a player rule (`kind::UNTAP_OTHERS`) that `control::step::untap` reads for the controllers of the other seats' tapped creatures (`scenarios/502/a-real-creature-untaps-its-controllers-creatures-in-each-other-players-untap-step.scn`, mutant `UntapOthersStepsIgnored`); "can't untap more than N" of some permanents (`player_rule::kind::UNTAP_LIMIT`) makes the step ask for one list of what untaps, which keeps to every such limit (`control::step::untap::limit`; scenarios `a-real-limit-on-what-untaps-lets-the-active-player-choose-which`, `two-real-limits-on-what-untaps-hold-together`) | `frame` | follows; gx follows |
| 502.4 | No priority in the untap step; triggers wait for upkeep | `gx-core::control::step` untap has no Priority stage | `frame` | follows; gx follows |
| 503 | Group title | none | `definition` | none |
| 503.1 | Upkeep: no turn-based actions; active player gets priority | `gx-core::control::step` | `frame` | follows; gx follows |
| 503.1a | Untap and upkeep triggers go on the stack before priority | `gx-core::control::trigger` before the first Priority | `frame` | follows; gx follows |
| 503.2 | "After upkeep" with several upkeeps means after the first | `gx-view::cast_cand` timing reads the turn's upkeep count in `TURN` | `view` | unknown: not reached; gx not-impl: no per-turn upkeep count; "after upkeep" timing is not read from `TURN` |
| 504 | Group title | none | `definition` | none |
| 504.1 | The active player draws; no stack | `gx-core::control::step` draw TurnBased: `DRAW` op; "except the first one they draw in each of their draw steps" is `cond::LATER_DRAW` (`gx-core::trigger::cond::nth::later_draw`; scenario `a-real-creature-grows-for-each-draw-of-an-opponent-but-the-first-of-their-draw-step`, mutant `LaterDrawIsEveryDraw`) | `frame` | follows; gx follows |
| 504.2 | Then the active player gets priority | `gx-core::control::step` | `frame` | follows; gx follows |
| 505 | Group title | none | `definition` | none |
| 505.1 | Two main phases, precombat and postcombat | `gx-prog::table` base turn plan | `table` | follows; gx follows (3 scn): `scenarios/500/a-turn-runs-its-five-phases-in-order.scn` |
| 505.1a | Only the first main phase is precombat | `gx-core::control::turn` an added main phase runs as the postcombat step | `frame` | follows; gx follows |
| 505.1b | "First main phase" and similar count this turn's main phases | `gx-core::control::turn` main-phase count in `TURN` | `frame` | unknown: not reached; gx follows (scenario `the-second-main-phase-is-postcombat`); extra mains not counted |
| 505.2 | A main phase ends when all pass with an empty stack | `gx-core::control::priority` | `frame` | follows; gx follows |
| 505.3 | Archenemy scheme set in motion | `gx-core::control::step` precombat main: scheme set in motion; plan: [15](../hld/15-everything-in.md) | `deferred` | n/a |
| 505.4 | Saga lore counter in the precombat main phase | `gx-core::control::step::lore` precombat-main lore action (real Sagas: `gx-compile` `layout/chapter.rs`, LAY-S4 #2190); scenarios `its-controllers-precombat-main-phase-adds-a-lore-counter-and-chapter-ii-triggers`, `an-opponents-precombat-main-phase-adds-no-lore-counter-to-it`; mutants `LoreStepAddsNothing`, `LoreStepAnyController` | `frame` | follows; gx follows (3 scn): `scenarios/505/a-saga-gets-one-lore-counter-a-turn-from-the-precombat-main-only.scn` |
| 505.5 | Attractions roll to visit | `gx-core::control::step::attraction`: as the precombat main phase begins, after the lore counters | `frame` | not-impl; gx follows (2 scn): see 703.4g |
| 505.6 | Then the active player gets priority | `gx-core::control::step` | `frame` | follows; gx follows (2 scn): `scenarios/500/a-turn-runs-its-five-phases-in-order.scn` |
| 505.6a | Main phase is when sorcery-speed spells are cast | `gx-view::cast_cand` timing column | `view` | follows; gx follows |
| 505.6b | Land play in either main phase | `gx-core::legal` land row (116.2a) | `decision` | follows; gx follows (3 scn): `scenarios/305/no-land-in-another-players-turn.scn` |

## How the reference engines do it

![CR 500 to 505: gorge statuses (of 42 ids): follows 28, partial 2, not-impl 2, unknown 2, n/a 2, no row (titles) 6.](img/500-505-turn-beginning-main-3.svg)

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`finishEnteredStep`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/turn.go#L121), [`step`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/turn.go#L740) | follows 28 of 36 rows, partial 2, not-impl 2, unknown 2, n/a 2 | Coverage rows: until-your-next-turn effects expire at the prior cleanup (500.4); an extra phase granted in the same step as an older grant skips its follow-up main (500.8); 500.10a not enforced. |
| Forge | [`PhaseHandler.onPhaseBegin`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/phase/PhaseHandler.java#L240) | not established | A switch per phase runs turn-based actions and decides whether priority is given (`givePriorityToPlayer`); individual rules not traced. |
| XMage | [`Turn.play`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/turn/Turn.java#L84) | not established | Phases are objects played in order; an end-turn request skips to the end phase. 7 cites across these groups. |
| phase.rs | [`advance_phase`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/turns.rs#L234) | not established | The transition can pause for a choice and store its progress in the state; 29 cites across these groups. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 7 rows</summary>

| Scenario | Proves |
|---|---|
| Two extra-turn spells in one turn: the later one's turn comes first | 500.7 |
| Extra combat then extra main after the first combat: plan order holds | 500.8, 500.10 |
| Untap with a "doesn't untap" permanent and a phasing permanent: phase first, then untap the rest at once | 502.1, 502.3 |
| No spell cast last turn while it is day: night as the untap step runs | 502.2 |
| Trigger during the untap step waits; goes on the stack in upkeep with upkeep triggers | 502.4, 503.1a |
| Mana floated in upkeep is gone in the draw step | 500.5 |
| Saga gets a lore counter in precombat main only, not in an extra main (not built) | 505.4, 505.1a |

</details>
