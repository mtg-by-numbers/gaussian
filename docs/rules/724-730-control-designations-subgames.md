# CR 724 to 730 Controlling Players, Ending Turns, Monarch, Initiative, Restarts, Rad Counters, Subgames

These groups change who answers decisions (724), unwind the control stack
(725), add player designations with inherent triggered abilities (726, 727,
729), or start a game over (728, 730). Player control is the decision's
**answering seat**; ending the turn is the `EndTurn` op drawn in
[the control stack](../hld/04-control-stack.md); the monarch, the initiative
and rad counters are seat facets plus inherent triggers in the program;
restarting builds a fresh store. Subgames are `deferred` (D23) and land
additively through [15](../hld/15-everything-in.md).
Terms: [glossary](../glossary.md).

## Mechanism

![Flow for CR 724 from decision for seat S to concede: only from the seat's own connection, 724.6: 7 boxes, coloured steps, decisions and stores.](img/724-730-control-designations-subgames-1.svg)

![Flow for CR 724 from Designate monarch or initiative seat X to active seat takes it; if the active seat left, next in turn order, 726.4, 727.4: 5 boxes, coloured steps, decisions and stores.](img/724-730-control-designations-subgames-2.svg)

| Facet | Read | Written |
|---|---|---|
| pending effect: a `CeRecord` (flag `PLAYER`, controller V, `regs[0]` the affected seat P, duration `dur::NEXT_TURN_OF`) | `turn::ended` (the newest live one for the seat whose turn began), `leave` (a departed V) | `CeAdd` of the effect; `CeEnd` by the turn-start sweep |
| seat fact `CONTROLLED_BY` (`ctl_by`, seat + 1, 0 none; id 51; seat facts byte 14) | `control::pose` (the redirect, one byte), the `known` folds (`zone::widen_known`) | `Designate`/`Undesignate` from `turn::ended` (set at the start of P's turn, cleared at the next `ended`) and `leave` |
| global `DESIGNATION` (monarch, initiative holders) | `trig_index`, `ce` conditions | `Designate`, `Undesignate` |
| seat `COUNTERS` rad | inherent trigger at precombat main | `AddCounters`, `RemoveCounters` |
| whole store | `Restart` | rebuilt from the program's deck lists |

Cost: an answering-seat lookup per decision (one seat-facts byte, read by `pose`; the redirect is one level, a controller's own decisions go to whoever controls the controller, and the legal list stays the decision's seat's). The `known` folds (`ZoneMove` into a hand or an exile, `LookAt`, `Reveal`, `TurnFaceDown`) add the controller of each seat they grant (one byte per seat bit granted, none while no seat has one); at activation one `LookAt` per object P already knows gives V the same sight (724.4). The controller keeps what it saw until the object moves. Designations are one
global byte each. No allocation, except `Restart`, which reuses the store.

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 724 | Group title | none | `definition` | none |
| 724.1 | Controlling another player's next turn | `gx-core::control::turn::ended` makes a pending `NEXT_TURN_OF` effect active for the seat whose turn began (seat fact `CONTROLLED_BY`) | `frame` | follows; gx unbuilt (#3497): no player-control effect; every decision is answered by its own seat |
| 724.1a | The newest player-control effect wins | `gx-view::ce` timestamp order of the pending records; a record whose controller left is gone (800.4a), so the newest live one wins | `view` | follows; gx unbuilt (#3497): no player-control effect; every decision is answered by its own seat |
| 724.1b | A skipped turn keeps the effect waiting | `gx-core::control::turn::ended` runs only for a turn that began; a skipped turn pops with no `TurnBegin` | `frame` | follows; gx unbuilt (#3497): no player-control effect; every decision is answered by its own seat |
| 724.2 | Limited-duration player control | `gx-view::ce` duration on the player-control record | `view` | partial: one card redirects only search picks; gx unbuilt (#3497): no player-control effect; every decision is answered by its own seat |
| 724.3 | Only control of the player changes; objects keep their controllers | `gx-core::control::choose` answering seat only; `CONTROLLER` untouched | `decision` | follows; gx unbuilt (#3497): no player-control effect; every decision is answered by its own seat |
| 724.4 | The controller sees what the controlled player sees | `gx-state::zone::widen_known` in the `known` folds: the seat fact `CONTROLLED_BY` adds the controller's bit wherever a seat's bit is granted (`gx-state` test `player_control_sight`; the engine point `player-control-no-sight` and its scenario come with the `knows` expectation, #3497 PR 2) | `view` | partial: widening live only during the controlled turn; gx unbuilt (#3497): no player-control effect; every decision is answered by its own seat |
| 724.5 | The controller makes all the controlled player's choices | `gx-core::control::pose` writes the answering seat from `CONTROLLED_BY` | `decision` | follows; gx unbuilt (#3497): no player-control effect; every decision is answered by its own seat |
| 724.5a | Only the controlled player's resources pay | `gx-core::legal` enumerates the decision's seat, not the answerer | `decision` | follows; gx unbuilt (#3497): no player-control effect; every decision is answered by its own seat |
| 724.5b | No out-of-game or tournament choices | none: the engine poses only rules decisions, so no such choice exists | `definition` | n/a |
| 724.6 | The controller can't concede for the player | concede is a session command from the conceding seat's own connection, never a legal action (`gx-server`); `leave::designations` clears `CONTROLLED_BY` of a leaver's controllee | `decision` | partial: controller's concede concedes itself; gx unbuilt (#3497): no player-control effect; every decision is answered by its own seat |
| 724.7 | The effect may restrict or require actions | `gx-core::legal` filter from the effect's restriction | `check` | partial: restriction noted, not enforced; gx unbuilt (#3497): no player-control effect; every decision is answered by its own seat |
| 724.8 | The controller keeps making their own decisions | `gx-core::control::pose`: only a decision whose seat is the controlled seat is redirected | `decision` | follows; gx unbuilt (#3497): no player-control effect; every decision is answered by its own seat |
| 724.9 | Control of oneself changes nothing | `turn::ended` writes `CONTROLLED_BY` 0 when the newest record's controller is the seat itself | `view` | deviates; gx unbuilt (#3497): no player-control effect; every decision is answered by its own seat |
| 725 | Group title | none | `definition` | none |
| 725.1 | Ending the turn: a fixed procedure | `gx-core::exec` `END_TURN` op, the last instruction of its routine (`gx-compile::routine::keyword_act::end_is_last` refuses an effect after it) | `op` | follows; gx follows |
| 725.1a | Waiting triggers cease to exist | `END_TURN`: clear `PENDING` trigger records | `op` | follows; gx follows |
| 725.1b | Exile every stack object; others outside battlefield and command zone cease to exist | `END_TURN`: `ZoneMove` cause Exile for each stack object | `op` | follows; gx follows |
| 725.1c | Check SBAs; no priority, no triggers put | `gx-core::control::sba` frame flagged no-priority | `frame` | follows; gx follows |
| 725.1d | The phase or step ends; remove from combat; skip to cleanup | `gx-core::control::turn` unwinds frames, turn plan cursor to Cleanup | `frame` | follows; gx follows |
| 725.1e | No "beginning of the end step" triggers | `gx-core::control::turn` end step skipped, no `StepBegin` | `frame` | follows; gx follows |
| 725.1f | Triggers from the process wait for cleanup priority | `gx-core::control::step` cleanup 514.3a check | `frame` | follows; gx follows |
| 725.2 | Ending the combat phase: a fixed procedure | `gx-core::exec` `END_COMBAT` op, the last instruction of its routine as `END_TURN` is | `op` | follows; gx follows |
| 725.2a | Waiting triggers cease to exist | `END_COMBAT`: clear `PENDING` trigger records | `op` | partial: no test of its own |
| 725.2b | Exile every stack object | `END_COMBAT`: `ZoneMove` cause Exile | `op` | follows; gx follows |
| 725.2c | Check SBAs; no priority | `gx-core::control::sba` frame flagged no-priority | `frame` | partial: shares the per-step check |
| 725.2d | Combat phase ends; remove from combat; until end of combat ends | `gx-core::control::turn` unwinds to the phase after combat | `frame` | follows; gx follows |
| 725.2e | No "at end of combat" triggers | `gx-core::control::turn` end of combat step skipped | `frame` | follows; gx follows |
| 725.2f | Triggers from the process wait for the next priority | `gx-core::control::priority` 117.5 loop at the next step | `frame` | partial: no test of its own |
| 725.2g | Outside combat nothing happens | `END_COMBAT` checks the phase | `op` | follows; gx follows |
| 726 | Group title | none | `definition` | none |
| 726.1 | The monarch designation | `gx-state::store` global `DESIGNATION` byte; with no monarch nobody draws for it (`with-no-monarch-no-seat-draws-for-the-crown-at-its-end-step`, mutants `MonarchNeverSet`, `MonarchDrawWithNoMonarch`); "attacks the monarch" and "the monarch's end step" are the event of any player whose condition asks that player's designation as it occurs (`gx-front::lower::dmgtrig`, `cond::TESTED`; `MatchedPlayerIsYou`) | `table` | follows; gx follows |
| 726.2 | Two inherent sourceless triggers of the monarch; "if you're the monarch" is read when it is tested | `gx-prog::table` inherent triggered abilities, indexed by `trig_index`; a routine branch reads the controller's designation with `GET` of `prop::MONARCH` (`gx-core::exec::each`), lowered from `PlayerState` `Monarch` of the controller to `Cond::Holds` (`gx-front::lower::players::who`) and compiled in `gx-compile::routine::flow` | `table` | follows: both inherent sourceless triggers (end-step draw and combat-damage steal, `gx-core::trigger::inherent`), and the read inside a branch for the controller only (the real card's Angel or Spirit, `scenarios/726/the-monarch-gets-the-angel-at-its-upkeep.scn`; the read is CR 608.2h, proven by `scenarios/608/another-seat-being-the-monarch-gets-the-spirit.scn` and, with no monarch, `scenarios/608/with-no-monarch-the-upkeep-makes-the-spirit.scn`); a trigger's own intervening "if you're the monarch" is the row condition `cond::MONARCH`, the controller's designation bit read by `gx-core::trigger::cond` when the event occurs, and the same `GET` again on resolution (`gx-compile::routine::flow::cmps::monarch`; `scenarios/726/an-upkeep-trigger-of-the-monarch-triggers.scn`); another player's crown stays refused (`engine:intervening if Monarch other`); gx follows |
| 726.3 | Only one monarch | `gx-state::event` `Designate` replaces the holder; two steal triggers leave one monarch, and the second changes nothing (`two-attackers-hitting-the-monarch-leave-one-monarch`, mutants `TwoMonarchs`, `MonarchAgainDesignatesAgain`); "whenever you become the monarch" hears that event (`On::Designated`), and nothing when they are the monarch already | `event` | follows; gx follows |
| 726.4 | Monarch leaves: the active player becomes monarch | `gx-core::control::game` departure procedure; also on a loss by state-based action, and past a leaving active seat (`a-monarch-who-loses-at-zero-life-hands-the-crown-to-the-active-seat`, `a-monarch-leaving-with-the-active-seat-hands-the-crown-to-the-next-seat`; mutants `MonarchHeirAfterHolder`, `MonarchHeirLeavingActive`) | `frame` | follows: handed over in the leaver's own batch (`control::leave::designations`); gx follows |
| 726.5 | Monarch-dependent statics with no monarch | `gx-view::ce` condition (`StaticCond::Monarch`) evaluates false with no holder; hand-built IR and scenario program; real cards need the lowering and a `gx-bench` decision; "the monarch controls enchanted creature" is a layer-2 part whose seat is read as the layer walk applies it (`ce::part::Part::MONARCH`, `chars::chosen::part_of`), so it moves with the crown at once, keeps the static's timestamp, and changes nothing while there is no monarch (`a-real-aura-gives-its-creature-to-each-new-monarch`, `a-real-aura-does-nothing-until-there-is-a-monarch`, mutants `CrownControlIsTheAurasControllers`, `CrownControlNotRewalked`) | `view` | partial: view gate, IR, compile and scenario proven; real-card lowering stays refused pending monarch `PlayerRef`/`Relation` and `gx-bench` wiring; the monarch of the controller of a static's host ("unless that player is the monarch") is its own condition pair, `StaticCond::HostControllerIsMonarch` and `HostControllerNotMonarch` (kept in `ce` with a walk reserve and decided in the layer walk, `chars::Walk::host_monarch`, from the host's controller after layer 2 of the same derivation, so a control change in that pass counts; `gx-view/tests/host_monarch_static.rs`, `an-aura-stops-untapping-unless-its-hosts-controller-is-the-monarch`) |
| 727 | Group title | none | `definition` | none |
| 727.1 | The initiative designation | `gx-state::store` global `DESIGNATION` byte; "if you have the initiative" is `Cond::Holds`, read as the monarch's is with the designation's id in the high byte of `prop::MONARCH` or of the `cond::MONARCH` row's value | `table` | follows: `scenarios/727/a-real-end-step-asks-whether-its-controller-has-the-initiative.scn`; gx follows |
| 727.2 | Three inherent sourceless triggers of the initiative | `gx-prog::table` inherent triggered abilities (venture into the Undercity) | `table` | partial: the combat-damage steal trigger and the two venture triggers (`gx-core::trigger::initiative`: at the holder's upkeep, and whenever a player takes it) are built; the venture begins only a dungeon flagged "by name", and no real dungeon is flagged in a program yet (the release's flag lowers to the row, `gx-bench` does not read it, and the initiative's own dungeon does not lower), so a real game ventures nothing; scenarios show it with a table dungeon |
| 727.3 | Only one player has the initiative | `gx-state::event` `Designate` replaces the holder | `event` | follows; gx follows |
| 727.4 | The holder leaves: the active player takes it | `gx-core::control::game` departure procedure | `frame` | follows: handed over in the leaver's own batch (`control::leave::designations`); gx follows |
| 727.5 | Taking it again triggers the venture again | `gx-core::trigger` matches `Designate` even when the holder is unchanged | `index` | partial: a repeat take emits `Designate` again and the trigger of 727.2 pends again; its venture has the limit of 727.2 for a real game; a real card's "take the initiative" compiles to `DESIGNATE` of the initiative (`Effect::TakeInitiative`) |
| 728 | Group title | none | `definition` | none |
| 728.1 | Restarting ends the game with no result | `gx-core::control::game` Restart stage, `Restart` event | `frame` | follows; gx unbuilt (#838): the `RESTART` op ends `Unsupported` |
| 728.1a | The restarter's controller starts | `gx-core::control::game` Start with fixed starting seat | `frame` | follows; gx unbuilt (#838): the `RESTART` op ends `Unsupported` |
| 728.2 | Every card returns to its owner's deck | `gx-core::control::game` rebuilds the store from the program's deck lists | `frame` | follows; gx unbuilt (#838): the `RESTART` op ends `Unsupported` |
| 728.3 | Fewer than seven cards in library loses the new game | `gx-core::control::sba` (704.5b) at the first check | `check` | follows; gx unbuilt (#838): the `RESTART` op ends `Unsupported` |
| 728.4 | The restart effect finishes before the first untap step | `gx-core::control::game` keeps the `Resolve` frame alive across the rebuild | `frame` | follows; gx unbuilt (#838): the `RESTART` op ends `Unsupported` |
| 728.5 | Exempted cards stay out of the deck | `gx-core::control::game` exemption list from the effect | `frame` | follows; gx unbuilt (#838): the `RESTART` op ends `Unsupported` |
| 728.5a | An exempted commander does not start in the command zone | `gx-core::control::game` exemption list | `frame` | follows; gx unbuilt (#838): the `RESTART` op ends `Unsupported` |
| 728.6 | Restarting a subgame leaves the main game | `gx-core::control::subgame` plus `gx-state::nest`: a subgame restart restarts only the innermost store; the suspended main game is untouched ([15](../hld/15-everything-in.md)) | `deferred` | follows; gx deferred |
| 728.7 | Restart with limited range of influence | `gx-core::control::game` restart over range-of-influence seats ([800-905](800-905-not-implemented.md), [15](../hld/15-everything-in.md)) | `deferred` | follows; gx deferred |
| 729 | Group title | none | `definition` | none |
| 729.1 | Rad counters and their inherent trigger | `gx-core::control::rad` (only a nonland card milled costs life and a counter; scenario `rad-counters-mill-at-the-precombat-main`, mutant `RadPaysForEveryMilledCard`, `rules_r6`), pended by the precombat main phase's turn-based actions (`gx-core::trigger::inherent::rad_precombat_main`); the seat's counters are `gx-state::event::counter::RAD`, not `gx-prog`'s table | `event` | partial: no card reaches this yet, no `gx-front` lowering or `gx-compile` path puts rad counters on a player (only proliferate's `SEAT_RAD` reads them); scenarios `scenarios/122/rad-counters-mill-at-the-precombat-main.scn`; the rad counters are read as the ability resolves (CR 608.2h) and the condition is tested again then (CR 603.4): `scenarios/122/rad-ability-mills-the-counters-held-at-resolution.scn` (counters added in response), `scenarios/122/rad-ability-does-nothing-when-the-counters-are-gone.scn` (counters removed in response) |
| 729.1a | Life lost "from radiation" | `gx-state::event` `LoseLife` with cause Radiation | `event` | not-impl; gx not-impl: no scenario cites it |
| 730 | Group title | none | `definition` | none |
| 730.1-730.6 | Subgames | `gx-core::control::subgame` plus `gx-state::nest`: the `Subgame` frame waits in the main game's control stack while a nested store, with its own zones, plays ([15](../hld/15-everything-in.md)) | `deferred` | not-impl |

## How the reference engines do it

![CR 724 to 730: gorge statuses (of 72 ids): follows 35, partial 11, deviates 1, not-impl 17, n/a 1, no row (titles) 7.](img/724-730-control-designations-subgames-3.svg)

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`Engine.emit` EndTurn](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/emit.go#L44) | follows 35 of 65 rows, partial 11, deviates 1, not-impl 17, n/a 1 | 725.1a and 725.2a drop waiting triggers inside `emit` before the stack is exiled. Coverage rows: control of oneself (724.9) deviates; subgames are absent; monarch-conditioned statics fail closed. |
| Forge | [`endTurnByEffect`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/phase/PhaseHandler.java#L1238), [`endCombatPhaseByEffect`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/phase/PhaseHandler.java#L1231) | 725.2d partial; others not established | Ending combat removes from combat, checks state-based actions and jumps to end of combat, then advances; whether "at end of combat" triggers are skipped was not traced. |
| XMage | [`Turn.endTurn`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/turn/Turn.java#L321) | 725.1b and 725.1d correct; others not established | Exiles every spell on the stack (removes abilities), then removes attackers and blockers from combat, in that order. |
| phase.rs | 36 cites across these groups | not established | No behaviour read for this doc. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 10 rows</summary>

| Scenario | Proves |
|---|---|
| Seat A controls seat B's next turn; B's turn is skipped; A controls the turn after | 724.1, 724.1b |
| While controlling B, A pays a cost with B's mana only and sees B's hand | 724.5a, 724.4 |
| A tries to concede for B: refused; B concedes: accepted | 724.6 |
| Time Stop with a trigger waiting and a creature attacking: trigger gone, stack exiled, no end-step trigger | 725.1a to 725.1e |
| Mandate of Peace outside combat: nothing | 725.2g |
| Monarch leaves a four-seat game on another's turn: the active seat becomes monarch | 726.4 |
| An Aura's host untaps only while the host's controller is the monarch: not with no monarch, not for another seat, not for the Aura's controller | 726.2, 502.3, 611.3a |
| Holder of the initiative takes it again: ventures again | 727.5 |
| A real creature that takes the initiative as it enters: the holder before it loses the initiative, no other seat has it, nobody becomes the monarch | 727.1, 727.3 |
| Karn restart with an exempted card: new game, card not in the deck, restarter's controller starts | 728.1a, 728.5 |

</details>
