# CR 800 Multiplayer: General

Multiplayer lives in a const seat count `N` (2 to 8), the `SEAT_STATUS`
facet, and one `Leave` procedure in `control::game` that runs CR 800.4a's
steps as one event batch through `act` (a `SeatLeaves` event, then
`ZoneMove` cause `Leave` for the departed seat's objects); every later 800.4 rule is a
check where it bites. Mechanism: [multiplayer and Commander](../hld/13-multiplayer.md);
the departed seat's blob form: [state blob](../hld/12-state-blob.md). Terms: [glossary](../glossary.md).

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 800 | Group title | none | `definition` | none |
| 800.1 | A multiplayer game begins with more than two players | `gx-core::control::turn` reads the `gx-state::store` const seat count `N`, the seats the game began with, for the first draw (`gx-prog::format` `starting_player_draws`), never the seats still in the game; scenario `a-game-that-began-with-four-seats-stays-multiplayer`, mutant `MultiplayerByLiveSeats` (`rules_r7`) | `table` | follows: 2 to 8 seats; gx follows |
| 800.2 | Options and variants may be combined | `gx-prog::format` format row | `table` | n/a: descriptive |
| 800.3 | Tournament rules outside the CR | none: tournament rules have no game effect | `definition` | n/a: tournament rules |
| 800.4 | Multiplayer games continue after players leave | `gx-core::control::game` `Leave` | `frame` | follows; gx follows (5 scn) |
| 800.4a | Owned objects leave, control effects end, controlled objects exiled | `gx-core::control::game` `Leave` event batch, always after the batch that holds `SeatLeaves` (a dropped `SeatLeaves` ceases nothing, #423); a departure that ends the game is `GameOver` alone, the leavers' objects kept (#468); only a leaver's own open cast is rolled back, another seat's defers the departure (`withdraw::abandon_casts`, `Abandon`, `blocked`, #433); a departure batch whose exile row suspends in a `Replace` frame poses one choice to a live seat without popping a buried `Replace` frame, translating the buried frame's applied sets in-place (`control::replace::translate_buried`) and rebuilding it once the departure's frame commits (`control::replace::buried`, #374, `crates/gx-core/tests/leave_exile_choice.rs`); `gx-core::exec` `DRAW`, `ADD_MANA` and `ADD_COUNTERS`/`REMOVE_COUNTERS` return at once for a departed seat (`gx-core::exec::each::left`), so nothing a departed seat's own resources would do happens (`scenarios/101/a-departed-seat-draws-nothing-and-gets-no-counters-or-mana.scn`, proved under 101.3); a question that is open is over when all it asks about left with that player, and a card picked before is picked no more (`gx-core::control::choose` `answers_left`, `delivery::drop_departed`, `set::member`); when the chooser left and nobody may choose in their place, nothing is chosen and the rest goes on: cards they were ordering go together, in no order that was picked (`gx-compile::routine::put_from_hand::one_by_one`), and what a permanent asked as it entered goes with it (`control::replace::rebuild`; five `scenarios/800/`, mutants `OpenQuestions`; checked at every question of every scenario by `crates/gx-scenario/tests/leaves.rs`) | `frame` | partial: departed objects cease, order not traced; gx follows (6 scn) |
| 800.4b | No control change or token creation for a departed player | `gx-view::chars` layer-2 `Op::Control` check on `SEAT_STATUS`; `gx-core::act::entering` entry drop; `gx-core::exec::faces` `create_token` | `check` | follows; gx follows (3 scn) |
| 800.4c | Ended control effect with no other controller: object exiled | `gx-core::control::follow::sync_at` (a layer-2 controller that has left: `ZoneMove` to exile, cause `Leave`, in place of `ControlChange`, proposed through `act` so replacement effects apply and an optional one waits in a `Replace` frame, CR 614.1a, 616.1; a phased-out object too, `a-phased-out-permanent-with-no-controller-left-is-exiled`); `gx-core::control::game` `Leave` for a leaver's own effects; `scenarios/800/a-control-effect-ending-after-its-default-controller-left-exiles-it.scn`, `a-departed-controllers-exile-goes-through-replacement-effects.scn`, `a-departed-controllers-exile-waits-on-a-replacement-choice.scn` (four seats), mutant `DepartedExileSkipsReplacements` (`rules_r7`) | `event` | follows; gx follows (4 scn) |
| 800.4d | Objects owned by a departed player are not created; their triggers are removed | `gx-core::control::trigger` pending drop; `gx-core::exec::faces` `create_token` | `check` | partial: departed-owned new objects swept at SBA rather than uncreated; gx follows (2 scn) |
| 800.4e | Combat damage to a departed player is not assigned | `gx-core::control::combat` damage assignment | `check` | deviates: attackers removed from combat; gx follows (1 scn) |
| 800.4f | A departed player pays no cost | `gx-core::control::choose::player` `pass_on_to` (a `PAY`, `YES_NO` or `FLOW` choice of a departed chooser stays declined, never passed on); ward is the producer; scenario `a-ward-payment-owed-by-a-departed-seat-is-not-paid`, engine point `DepartedPayerChoicePassesOn` | `check` | follows; gx follows (1 scn) |
| 800.4g | An object's choice by a departed player passes to its controller | `gx-core::control::choose::player` (the proxy `Choose` kind, posed by `gx-core::control::choose` `run`); `scenarios/800/an-opponents-choice-passes-to-another-opponent-when-they-leave.scn`; the choice of a pile is an option choice, so it passes on too (`gx-compile::routine::library::piles`, `PileChoiceLostWithItsChooser`); a choice among the departed player's own objects has nothing left and is not made (`scenarios/800/a-target-who-leaves-at-the-choice-of-a-sacrifice-leaves-it-undone.scn`, `LeaversOwnChoicePassesOn`); once the controller has left too, was the chooser, or leaves while asked who chooses, the next player in turn order makes the choice (800.4h; `scenarios/800/a-colour-is-chosen-by-the-next-player-once-the-spells-controller-left.scn`, `scenarios/800/a-controller-who-leaves-while-naming-who-chooses-leaves-the-choice-to-the-next.scn`, `DepartedControllersChoiceDropped`, `DepartedControllerNamesTheChooser`); a "may" offers its player something to do, which a departed player can't, so it stays declined (`scenarios/800/a-real-gambler-leaves-at-the-question-to-stop.scn`) | `decision` | deviates: departed player's choice declined instead of controller picking another player; gx follows (1 scn) |
| 800.4h | A rule's choice by a departed player passes to the next seat | `gx-core::control::replace` `next_live` fallback; `gx-core::control::choose` APNAP fallback | `decision` | deviates: deterministic default instead of next player in turn order; gx follows (1 scn) |
| 800.4i | Information about a departed player is last known | `gx-state::store` seat record kept, `SEAT_STATUS` left; `gx-core::exec::each` (`prop::LIFE`) reads retained `seats[s].life`; `GAIN_LIFE`, `LOSE_LIFE`, `PAY_LIFE`, `SET_LIFE` and `EXCHANGE_LIFE` (`gx-core::exec` `each::left`, `exec/game_end.rs`) change no departed seat's life | `table` | follows: departed record retained; gx follows (3 scn) |
| 800.4j | A departed active player's turn continues without them | `gx-core::control::turn` `active_left` | `frame` | follows; gx follows (2 scn) |
| 800.4k | A departed player's turn does not begin | `gx-core::control::turn` next living seat | `frame` | follows; gx follows (2 scn) |
| 800.4m | Effects lasting until a departed player's next turn last until that turn would have begun | `gx-core::control::leave::would_begin` (the `Game` frame ends a departed seat's "until your next turn" `ce` records and shield rows where its skipped turn would have begun, through `control::step::end_turn_start`) | `frame` | partial: continuous-effect durations fall back to source-leaves without extra-turn adjustment; gx follows (1 scn) |
| 800.4n | Ante zone objects stay | `gx-state::zone` reserved ante zone ([15](../hld/15-everything-in.md)) | `deferred` | n/a: no ante zone |
| 800.4p | Planar controller passes on (Planechase) | `gx-core::control::game` `Leave` passes the planar controller to the next seat ([15](../hld/15-everything-in.md)) | `deferred` | not-impl: no planar controller transfer on departure (Planechase); gx unbuilt |
| 800.5 | Seating order by agreement | `gx-core::control::game` start: seat order from the table | `frame` | follows; gx unbuilt |
| 800.6 | First multiplayer mulligan is free | `gx-prog::format` mulligan row, read by `control::game` | `table` | partial: free mulligan still counts toward mulligan limit; gx follows (1 scn) |
| 800.7 | Starting player draws on the first turn (not Two-Headed Giant) | `gx-prog::format` first-draw row, read by `control::step` | `table` | follows; gx follows (1 scn) |

## How the reference engines do it

![CR 800: rule ids (of 22) each engine's source names: gorge rows 21, phase.rs cites 13, Forge cites 7, XMage cites 6.](img/800-multiplayer-1.svg)

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`sba.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/sba.go), [`apply_player.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/events/apply_player.go), [`turn.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/turn.go) | follows 10 of 21, partial 4, deviates 3, not-impl 1, n/a 3 | Coverage rows: 800.4e removes attackers from combat; 800.4g and 800.4h pick the wrong chooser after a departure. |
| Forge | [`Game.onPlayerLost`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/Game.java#L861) | 800.4a partial | Owned cards cease to exist, stolen permanents return, controlled cards are exiled; owned effect cards in the command zone move to the next player and keep working. |
| XMage | [`GameImpl.leave`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L3370) | 800.4a partial | Owned permanents go outside first, then layer-2 control effects naming the leaver's permanents are discarded, stack objects the leaver controls are removed, and the leaver's remaining permanents are exiled: 800.4a's set, not its order. |
| phase.rs | [`eliminate_players`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/elimination.rs#L199) | 800.4a correct on the path read | All simultaneous leavers depart in one event batch in the rule's step order, including announced casts and staged payments. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 8 rows</summary>

| Scenario | Proves |
|---|---|
| Seat 2 loses while controlling seat 3's creature: it returns; seat 2's tokens and cards cease; seat 1's card under seat 2's control is exiled | 800.4a, 800.4c |
| Effect would give a departed seat control of a permanent: nothing changes (`a-control-effect-for-a-departed-seat-changes-nothing`); a card does not enter under a departed seat (`a-permanent-does-not-enter-under-a-departed-seat`) | 800.4b |
| Attackers at a seat that leaves before damage: no damage assigned, attackers remain attacking | 800.4e |
| "Target opponent chooses" with the chosen opponent departed: the controller picks another | 800.4g |
| Active seat concedes while two live seats' step replacements apply to its step: choice passes to the next live seat in turn order (and on again if that seat concedes) | 800.4h, 800.4j, 616.1 |
| Active seat concedes in main phase 1: turn reaches cleanup, next turn is the next living seat | 800.4j, 800.4k |
| "Until your next turn" effect of a departed seat survives the departure and ends where that seat's turn would have begun | 800.4m |
| Four-seat game: first mulligan puts no card on the bottom; starting player draws | 800.6, 800.7 |

</details>
