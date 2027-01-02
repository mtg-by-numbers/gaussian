# CR 100 to 105 General, golden rules, players, starting and ending the game, colours

These groups set the frame every other rule runs in. Seat count is a const of the
store, colours are bits of the signature, golden rules 101.2 and 101.4 are how
`legal` and `control::choose` order their work, and starting and ending the game
is the `Game` frame in `gx-core::control::game`. Mechanisms:
[store](../hld/01-store-identity-zones.md), [control stack](../hld/04-control-stack.md),
[multiplayer](../hld/13-multiplayer.md), [layers](../hld/06-layers.md).
Terms: [glossary](../glossary.md).

## Mechanism

No core topic draws the `Game` frame's start and end, so it is here.

![Flow for CR 100 from Setup to Over: 9 boxes, coloured steps, decisions and stores.](img/100-105-general-1.svg)

Setup seats the decks (100.1, 100.2) and puts commanders in the command zone
(103.2). The random generator picks who chooses the starting player (103.1);
life depends on the variant (103.4); mulligans go in turn order (103.5), then
opening-hand actions (103.6). In a two-player game the first player skips the
draw (103.8). Losses are checked by each SBA pass (104.3b to 104.3d, 104.3j); a
seat that loses or concedes leaves (104.5); the game ends with one seat or none
left (104.2a, 104.4a) or by an effect (104.2b, 104.4c, 104.6).

| Facet | Read | Written |
|---|---|---|
| `LIFE`, `SEAT_COUNTERS` poison, `CMDR_DAMAGE` | by the `Sba` loss checks | by their own events |
| seat `flags` (lost, conceded, drew from empty library, left) | by `control::game` | `SeatLeaves{reason}`; `Draw` from an empty library sets the flag events |
| header `over`, `winner`, `draw` | by `step()` (returns at once) | `GameOver` event |

Cost per transition: the loss checks are four compares per seat inside the `Sba`
frame's existing pass (`sba_cand` lists only seats whose `LIFE` or `COUNTERS` are dirty).
No allocation.

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)). The eight reference words (`follows`, `partial`, `deviates`, `not-impl`, `unknown`, `n/a`, `none`, `deferred`) and the optional `; gx follows|unproven|unbuilt` suffix are defined in the [glossary](../glossary.md#blob-and-correctness).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 100 | Group title | none | `definition` | none |
| 100.1-100.1b | Two-player and multiplayer games | `gx-state::store` const seat count N (2 to 8) | `table` | follows: 2 to 8 seats; gx follows (2 scn): a two-seat and a four-seat game each deal one deck per seat and nothing else |
| 100.2-100.2d | Decks: constructed, limited, Commander, supplementary | `gx-core::control::game` takes decks from the host; legality is the host's | `frame` | follows: deck supplied by host; the Limited row (100.2b) is in `gx-prog::format`; gx follows (4 scn): `scenarios/100/a-constructed-deck-needs-sixty-cards-and-four-copies.scn` |
| 100.3 | Coins and dice | `gx-state::rng` | `op` | follows: seeded rng; gx follows (1 scn): a flip and a die roll in one resolution each draw a result from the generator and log a `Chance` event |
| 100.4-100.4d | Sideboards | `gx-prog::table` sideboard list per seat | `table` | follows; gx partial: 100.4a follows (the sideboard has its size limit) and a sideboard card is set aside at the deal (`scenarios/100/a-sideboard-card-is-not-in-the-library-at-the-deal.scn`); 100.4b and 100.4d (limited and team card pools) have no observable shape; gx n/a: 100.4b in `scenarios/variant-only.txt` (D-PB2) |
| 100.5 | Deck size | `gx-prog::format` deck checks; plan: [15](../hld/15-everything-in.md) | `deferred` | n/a |
| 100.6-100.6b | Tournament rules, matches, finding events | none: tournament procedure outside the game, no game effect | `definition` | n/a |
| 100.7 | Casual-only cards | `gx-prog::format` deck checks; plan: [15](../hld/15-everything-in.md) | `deferred` | n/a |
| 101 | Group title | none | `definition` | none |
| 101.1 | Card text overrides the rules it contradicts | `gx-compile::routine` (the card's routine replaces the rule's default step) | `compile` | unknown: general principle; gx n/a: a general principle; each card-specific override is its own row |
| 101.2 | "Can't" beats "can" | `gx-core::control::combat::rule` combat candidate filter (with `gx-core::legal` for spells and activations); `gx-core::exec` `LOSE_GAME` probes its `SeatLeaves` row first, and its `COUNTER` op reads the face's "can't be countered" (`Program::cant_be_countered`) and the permanents' rules about spells (`CANT_BE_COUNTERED`, `control::player_rules::names_object`) before countering; `gx-core::replace` probes both the `SeatLeaves` row (qualifier `LOST`) and the `GameOver` row (qualifier `WON`, `gx-view::repl_index`) ; a permanent that says entering or dying causes no ability to trigger is a `gx-prog::again` row with `never`, which `gx-core::trigger::again::silenced` asks for each match before it is kept, so a delayed trigger goes on waiting | `check` | follows: a creature that enters or dies while such a permanent is there sets off nothing, also when that permanent dies with it (`scenarios/101/a-real-creature-that-dies-with-another-stops-both-dies-triggers.scn`); `LOSE_GAME` on a seat a can't-lose effect protects changes nothing (`scenarios/104/a-seat-that-cannot-lose-keeps-everything.scn`); a real card's "you can't lose" and "your opponents can't win" statics serve the same `ReplDef`s the stub served, so an effect's loss or win is dropped (`scenarios/104/a-real-card-stops-a-loss-and-a-win.scn`); a counterspell that names a spell that can't be countered resolves and leaves it on the stack (`scenarios/101/a-spell-that-cant-be-countered.scn`); gx follows |
| 101.2a | Adding and removing abilities is not "can't" | `gx-view::ce` layer 6 applies a removal and a later grant in timestamp order, so a grant that came after a removal stands (CR 613.7) | `view` | follows: gx follows (1 scn): a creature that lost every ability and is granted one by a later effect has it (`scenarios/101/a-later-grant-survives-an-earlier-removal.scn`) |
| 101.3 | Impossible parts of an instruction are ignored | `gx-core::exec` ops do nothing on an unresolvable operand; `DRAW`, `ADD_MANA` and a seat's counters do nothing on a departed seat (`gx-core::exec::each::left`, CR 800.4a) | `op` | partial: per-player effects; follows the departed-seat part (`scenarios/101/a-departed-seat-draws-nothing-and-gets-no-counters-or-mana.scn`) |
| 101.4-101.4e | Simultaneous choices in APNAP order; hidden choices; one player's several choices | `gx-core::control::choose` APNAP sequence of `Choose` frames, whose picks collect in the frame and are delivered once; `gx-view::seat_view::round_picks` reads the objects the round has picked so far as one seat may see them, a pick hidden from it as a card (101.4a); `gx-server::view::ask` sends them as `"picked"` on the decision line (`crates/gx-server/tests/round_picks_ask.rs`), the seat encoding marks each listed picked object with `seat_view::PICKED_ROUND` in its `status` (`crates/gx-encode/tests/round_picks.rs`), which the search policies read through `gx-encode::SeatView`; a replacement batch's rows are sorted by decider (`gx-core::replace::apnap_order`, entry choices included); the early choices of a later player's entering permanents (devour, amplify, riot, a land's price) wait until the players before have ordered the effects on theirs (`gx-core::replace::apnap::early_turn`; `scenarios/101/a-player-orders-effects-before-the-devour-of-a-later-player.scn`, mutant `EarlyChoiceBeforeAnyOrder`); a for-each-player body (`FOR_EACH_SEAT`, `gx-compile::routine::players`) walks the seats from the active player, and one `BATCH_OPEN` per step of a for-each-player body that creates or moves objects (`gx-compile::routine::players`): the players choose in APNAP order, then each step's actions happen simultaneously (CR 101.4); "each player picks some of their own objects, then all of it moves" is one `Pick` by each player and one move of the whole set (`gx-front::lower::lanes::pick_set`) | `decision` | partial: a deciding seat is shown the earlier picks on the server decision line and in the seat encoding (101.4b, #2149); 101.4a, 101.4c and 101.4e follow (sacrifice round, two picks in order, mulligan bottoms from the starting seat); 101.4b: each seat sees the picks the round has made (`scenarios/101/each-seat-sees-the-earlier-seats-picks.scn`), a pick from a hidden zone as a face-down card (`scenarios/101/the-picks-of-a-hidden-choice-stay-face-down.scn`); a number that the text has players choose "secretly" is not told: the card's own word sets 101.4b aside (101.1), so the others see that a seat has chosen, not what, until all are revealed at once (`gx-core::exec::secret`, `scenarios/101/a-real-secret-number-deals-the-highest-to-all-who-chose-it-and-spares-the-lowest-hand.scn`); 101.4d: a choice a seat's pick raises is asked at once and a round it starts begins at the active seat, so an earlier seat is asked before the seats still outstanding (`scenarios/101/a-choice-that-asks-an-earlier-seat-restarts-the-round.scn`); the legend rule asks the active seat first and moves nothing until every seat has chosen (`scenarios/704/legend-rule-keeps-one-per-name-chosen-active-seat-first.scn`); a for-each loop from the active seat only (`w11_players`), and its seats act in one batch when the body creates or moves objects (a draw body keeps CR 121.2); "each player searches, puts, then shuffles" asks every seat first and puts the cards together after (`gx-compile::routine::players::together`, `scenarios/101/a-real-each-player-search-chooses-in-turn-order-then-all-put-together.scn`); "each player chooses cards from their hand and moves them" gathers every seat's pick and moves the union at once (`gx-compile::routine::players::chosen`, `scenarios/101/a-real-each-opponent-exiles-a-card-chooses-in-turn-order-then-all-exile-together.scn`; a battlefield put follows the same shape: the cards enter in one batch under their owners, `scenarios/101/a-real-each-player-puts-a-graveyard-creature-onto-the-battlefield-after-all-have-chosen.scn`, `scenarios/101/a-real-each-player-may-put-a-card-from-their-hand-onto-the-battlefield-all-at-once.scn`; several cards into a library refuse by name) |
| 102 | Group title | none | `definition` | none |
| 102.1 | Players, active player, opponents | `gx-state::store` seats and header `active`; "during your turn" and "during an opponent's turn" read it as the trigger row `cond::ACTIVE` and the `TALLY_NTH` flag `tally::YOUR_TURN` (`gx-front::lower::history`, `gx-compile::routine::m1p_history`, `gx-core::trigger::cond`; scenarios `a-spell-cast-in-an-opponents-turn-triggers-the-watcher`, mutant `ActiveCondIgnored`, and `the-first-life-gain-during-your-turn-only`, mutant `YourTurnFlagIgnored`) | `table` | follows; gx follows |
| 102.2 | In a multiplayer game an opponent is every other player | `gx-compile::filter` `Opponents` operand, `gx-prog::filter::seats::OPPONENTS` | `compile` | follows: "target opponent" lowers to `Players::Opponents`, `Target::OPPONENTS` in the spec's `types`, and listing and legality skip the controller's seat (`gx-core/tests/target_opp2.rs`); filters and "each opponent" read every other seat; gx follows |
| 102.3-102.4 | Teams, teammates, "your team" | `gx-state::store` seat `team` field (designed in [13](../hld/13-multiplayer.md)) | `table` | n/a: no team modes |
| 103 | Group title | none | `definition` | none |
| 103.1 | Who chooses the starting player | `gx-core::control::game` with `gx-state::rng` | `frame` | follows: the random result's winner chooses the starting seat through one `Choose` (`start_choosing`); `start` and `start_with` seat the random result itself; `commander::start_choosing` is its Commander twin, and gx-server tables ask it by default (`start_choice`, test `w11_deal`); gx follows |
| 103.1a-103.1c | Starting team, archenemy, Power Play | `gx-core::control::game` | `frame` | n/a |
| 103.2-103.2a | Extra steps; sideboards set aside | `gx-core::control::game` | `frame` | follows; gx partial: 103.2a follows (2 scn), the sideboard set aside at the deal; 103.2 needs 103.2b, a reveal of a card with a deck-condition ability from outside the game |
| 103.2b | Revealing a card with a deck-condition ability from outside the game | `gx-core::control::game` reveal decision | `decision` | not-impl: no reveal; gx not-impl: no scenario cites it |
| 103.2c | Commanders to the command zone | `gx-core::control::game` | `frame` | follows; gx follows (1 scn): `scenarios/103/each-commander-goes-to-the-command-zone-at-the-deal.scn` |
| 103.2d-103.2e | Sticker sheets, conspiracies | `gx-core::control::game` start: sticker sheets, face-down conspiracies; plan: [15](../hld/15-everything-in.md) | `deferred` | n/a |
| 103.3-103.3a | Shuffle decks and supplementary decks | `gx-state::zone` `Shuffle` in the `Game` frame | `event` | follows; gx follows |
| 103.4 | Starting life 20 | `gx-core::control::game` | `frame` | follows; gx follows |
| 103.4a-103.4e | Starting life by variant | `gx-core::control::game` life table by variant | `frame` | n/a except 103.4c and 103.4d (follow) |
| 103.5 | Opening hand and mulligans | `gx-core::control::game` mulligan decisions | `frame` | deviates: allowance cap; the bottoms wait until every live seat has kept, then go one `Choose` per seat in APNAP order from the starting seat; a seat that bottoms two or more cards then orders them, one pick per position from the top of those cards, the last implied (`control::game::order`) |
| 103.5a | Vanguard hand size | `gx-core::control::game` | `frame` | n/a |
| 103.5b | Actions "any time you could mulligan" | `gx-core::control::game` mulligan decision lists them | `decision` | not-impl; gx not-impl: no scenario cites it |
| 103.5c | Free first mulligan in multiplayer and Brawl | `gx-core::control::game` | `frame` | follows; gx follows |
| 103.5d | Mulligans with shared team turns | `gx-core::control::game` | `frame` | n/a |
| 103.6-103.6c | Opening-hand actions | `gx-core::control::game` | `frame` | follows; gx follows |
| 103.7 | Planechase: starting plane | `gx-core::control::game` | `frame` | deviates: every seat reveals a plane |
| 103.8 | The starting player takes the first turn | `gx-core::control::game` pushes `Turn` | `frame` | follows; gx follows |
| 103.8a | Two-player: first player skips the first draw | `gx-core::control::turn` | `frame` | follows; gx follows |
| 103.8b | Two-Headed Giant: first team skips the first draw | `gx-core::control::turn` | `frame` | n/a |
| 103.8c | Other multiplayer: no skip | `gx-core::control::turn` | `frame` | follows; gx follows |
| 104 | Group title | none | `definition` | none |
| 104.1 | The game ends at a win, a draw or a restart | `gx-core::control::game` `GameOver` | `frame` | follows; gx follows |
| 104.2-104.2b | Winning: opponents all gone; an effect says so | `gx-core::control::game` (a departure that leaves one seat is its `SeatLeaves`, then `GameOver` alone: the leavers' objects are kept, #468); `gx-core::replace` drops a `GameOver` a can't-win row (qualifier `WON`, `gx-view::repl_index`) names | `frame` | follows: a real card's "your opponents can't win" static drops an effect's `WIN_GAME` (`scenarios/104/a-real-card-stops-a-loss-and-a-win.scn`), the same def shape the stub's loss row used; gx follows |
| 104.2c-104.2d | Team and Emperor wins | `gx-core::control::game` | `frame` | n/a |
| 104.3 | Ways to lose | `gx-core::control::game` | `frame` | partial; gx partial: 104.3e follows and one seat's loss leaves the other three playing (`scenarios/104/a-seat-that-loses-leaves-and-the-game-goes-on.scn`); 104.3h (range of influence) has no observable shape; gx n/a: 104.3h in `scenarios/variant-only.txt` (D-PB2) |
| 104.3a | Concession at any time | `gx-core::control::game` concede action at every decision (`SeatLeaves` cause `CONCEDE` cannot be prevented by can't-lose replacements; the 800.4a departure always follows the `SeatLeaves` batch, #423; during another seat's open cast or activation the concession waits until it closes, `withdraw::abandon_casts`, `Abandon`, `blocked`, #433); the loss a "you can't lose" static drops is the `SeatLeaves` row `gx-core::replace` probes (qualifier `LOST`) | `decision` | partial: only at priority; the real card's "you can't lose" static serves the same loss row the stub did (`scenarios/104/a-real-card-stops-a-loss-and-a-win.scn`) |
| 104.3b | Life 0 or less | `gx-core::control::sba` | `check` | follows; gx follows |
| 104.3c | Drawing from an empty library | `gx-core::control::sba` on the seat's drew-from-empty flag | `check` | follows; gx follows |
| 104.3d | Ten poison counters | `gx-core::control::sba` | `check` | follows; gx follows |
| 104.3e | An effect says a player loses | `gx-core::exec` `LOSE_GAME` op; real cards: "you lose the game" lowers in `gx-front::lower::lanes::m1p_fight` and compiles in `gx-compile::routine::m1p_fight` | `op` | follows: `LOSE_GAME` on a seat a can't-lose effect protects changes nothing (`scenarios/104/a-seat-that-cannot-lose-keeps-everything.scn`); gx follows |
| 104.3f | Win and lose at once: lose | `gx-core::control::game` resolves losses first | `frame` | follows: WIN_GAME names a seat that has left, nothing happens; gx follows |
| 104.3g-104.3i | Team, range of influence and Emperor losses | `gx-core::control::game` | `frame` | n/a |
| 104.3j | 21 combat damage from one commander | `gx-core::control::sba` | `check` | follows; gx follows (1 scn): `scenarios/704/commander-damage-21-from-one-loses.scn` |
| 104.3k | Judge penalty | `gx-core::control::game` host-issued loss: `SeatLeaves` lost; plan: [15](../hld/15-everything-in.md) | `deferred` | n/a |
| 104.4-104.4a | Draws; all remaining lose at once | `gx-core::control::game` | `frame` | follows; gx follows (3 scn): `scenarios/104/an-effect-makes-the-game-a-draw.scn` |
| 104.4b | Mandatory loop with no way out is a draw | `gx-core::control::game` loop detection over journal store hashes | `check` | deviates: aborts the game |
| 104.4c | An effect says the game is a draw | `gx-core::exec` `DRAW_GAME` op | `op` | follows; gx follows (1 scn): `scenarios/104/an-effect-makes-the-game-a-draw.scn` |
| 104.4d-104.4h | Team, range of influence and Emperor draws | `gx-core::control::game` | `frame` | n/a; gx n/a: 104.4e and 104.4f in `scenarios/variant-only.txt` (D-PB2) |
| 104.4i | Intentional draw in a tournament | `gx-core::control::game` agreed draw: `GameOver` draw; plan: [15](../hld/15-everything-in.md) | `deferred` | n/a |
| 104.5 | Losers and draws leave the game | `gx-core::control::game` departure | `frame` | follows; gx follows |
| 104.6 | Restarting the game | none built: the `RESTART` op is `ExecError::Unsupported` (`gx-core::exec::game_end`; the restart family, CR 728, is unbuilt) | `frame` | follows; gx unbuilt: no effect restarts the game |
| 105 | Group title | none | `definition` | none |
| 105.1-105.2c | Five colours; monocoloured, multicoloured, colourless | `gx-prog::table` colour bits in the signature; an object's number of colours is `GET #COLOR_COUNT` (`Prop::ColorCount`, lowered for "that spell's colors" in `gx-front::lower::arith`, read in `gx-core::exec::each::colour_count`; real-card scenario `scenarios/105/a-real-cast-trigger-counts-the-spells-colours.scn`, engine point `ColourCountOne`) | `table` | follows; gx follows (16 scn): `scenarios/105/a-real-ability-destroys-only-a-creature-of-the-most-common-colour.scn` |
| 105.3 | Effects change colour | `gx-view::ce` layer 5; `gx-view::chars::chosen` resolves static chosen-colour parts from the source's entry mark | `view` | follows; gx follows |
| 105.4 | Choosing a colour: one of five | `gx-core::control::choose` | `decision` | follows; gx follows |
| 105.5 | Colour pairs | `gx-prog::table` the ten pairs | `table` | unknown: not reached; gx n/a: definition; no lowered effect names a colour pair |

## How the reference engines do it

![CR 100 to 105: rule ids each engine's source names: 100 20 and 11; 101 11 and 7; 102 5 and 3; 103 33 and 17; 104 31 and 16; 105 9 and 7 (ids in the group, phase.rs citations).](img/100-105-general-2.svg)

Bars are ids per group; the line is phase.rs citations, the densest of the
three (Forge names 7 ids here, XMage 10).

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | coverage rows in `engine/rules/crcoverage/` | follows 55 of 109, partial 9, deviates 3, not-impl 2, unknown 2, n/a 32 | 103.5 and 103.5c deviate (mulligan allowance), 104.4b aborts on a mandatory loop instead of a draw, concession only at priority. |
| Forge | [`MulliganService`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/mulligan/MulliganService.java#L37) | 103.5c correct; others not established | The first mulligan is free when there are more than two players or the game is Brawl. |
| XMage | [`Mulligan`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/mulligan/Mulligan.java#L12) | 103.5c partial; others not established | The number of free mulligans is a table option passed in, not derived from seat count, so a multiplayer table can be set up without one. |
| phase.rs | [`format.rs`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/types/format.rs#L2798), [`loop_check.rs`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/analysis/loop_check.rs#L41) | 103.5c correct; 104.4b not established | Free first mulligan for three or more seats, plus Commander-format duels. A loop checker names 104.4b; its use in play was not read. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 8 rows</summary>

| Scenario | Proves |
|---|---|
| Four-seat game: each seat's first mulligan keeps seven cards | 103.5c |
| Two-seat game: the starting player's first turn has no draw; four-seat: it has one | 103.8a, 103.8c |
| A seat at 0 life and another drawing from an empty library in one SBA pass: both lose; the game ends in a draw if no seat remains | 104.3b, 104.3c, 104.4a |
| Concede while an opponent is choosing targets | 104.3a |
| Two mandatory triggers that loop forever with no choice: the game is a draw | 104.4b |
| "Each player sacrifices a creature": active player chooses first, and the round holds the choices already made, sent to the deciding seat on the server decision line (`"picked"`) and marked in the seat encoding's object `status`; a pick from a hand is shown as a face-down card | 101.4, 101.4b |
| A choice p3's pick raises for p1 is asked before p4, the seat of the walk still outstanding, because APNAP restarts from the active seat | 101.4d |
| An effect allows a play the opponent's "can't" forbids: it can't be done | 101.2 |

</details>
