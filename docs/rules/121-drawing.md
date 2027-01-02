# CR 121 Drawing a Card

A draw is the `Draw` event, one card at a time; it is distinct from a
`ZoneMove` from library to hand, which is not a draw (CR 121.5). A
multi-card draw is the `DRAW` op looping single draws, each probed through
`repl_index` so a replacement completes before the next draw (CR 121.6b).
Drawing from an empty library sets a seat flag the next state-based check
reads. Mechanisms: [events](../hld/03-events-journal.md),
[replacement](../hld/07-replacement.md), [state-based actions](../hld/09-sba.md).
Terms: [glossary](../glossary.md).

## Mechanism

![Flow for CR 121 from DRAW op to keep card hidden: 11 boxes, coloured steps, decisions and stores.](img/121-drawing-1.svg)

Seats draw active first, then in turn order (121.2c), and a count modifier applies
to the whole instruction before the loop (121.2a). `act` probes `repl_index` with
the bucket key `Draw` before the empty-library test (121.6a); a replaced draw runs to
the end and skips its follow-up (121.6b, 121.6c). `Draw` also writes `DRAW_TALLY`, and
a card drawn while a `Cast` frame is open stays hidden until the cast ends (121.8).

| Facet | Read | Written |
|---|---|---|
| `ZONE`, `ORDER` of the library | yes | `Draw` |
| `DRAW_TALLY` (cards drawn this turn) | yes, "can't draw more than one" (121.2b) | `Draw` |
| `DRAW_TALLY`, `SEAT_STATUS` drew from empty | by `sba_cand` | `Draw` attempt on empty library |

Cost: one `repl_index` probe and one event per card drawn. No allocation.

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 121 | Group title | none | `definition` | none |
| 121.1 | Drawing moves the top library card to hand; the draw step draw | `gx-state::event` `Draw` | `event` | follows; gx follows |
| 121.2 | Cards are drawn one at a time | `gx-core::exec` `DRAW` op loop; each card drawn adds one to the seat's `DRAWS` tally, which answers "the number of cards you've (they've) drawn this turn" and "if you've drawn N or more cards this turn" on real cards (`gx-front::lower::history`, `Expr::TurnHistory` of `History::Draws`; scenarios `a-real-spell-counts-the-cards-its-controller-drew-this-turn`, `a-real-spell-counts-the-cards-its-target-player-drew-this-turn`, `a-real-end-step-if-reads-only-its-controllers-draws`, mutants `DrawsOnlyOne`, `DrawHistoryEverySeat`) | `op` | follows; gx partial (121.2 partial) |
| 121.2a | Replacements that change the number drawn apply to the whole instruction | `gx-core::replace` count modifier before the loop | `index` | unknown: not reached; gx not-impl: draw replacements apply per single draw (`gx-core::exec::seat_ops::draw`); none reads the instruction's count |
| 121.2b | "Can't draw more than one each turn" applies per single draw | a row of the can't class on `Draw` with the qualifier `DRAWN_BEFORE`, which reads the turn's draw count for each draw; a choice to draw several is not offered (`exec::choice::gone`) | `check` | unknown: not reached; gx follows for a limit of one (`scenarios/121/a-real-spirit-lets-every-player-draw-one-card-in-each-turn.scn`); another number refuses (`engine:draw limit`) |
| 121.2c | Several players draw: active player first, then turn order | `gx-core::exec` `DRAW` seat order, `FOR_EACH_SEAT` from the active seat | `op` | follows; gx follows |
| 121.2d | Shared team turns draw order | `gx-core::control::step` team draw order; plan: [15](../hld/15-everything-in.md) | `deferred` | unknown: not reached; gx n/a: no shared team turns |
| 121.3 | A player may choose to draw from an empty library | `gx-core::control::choose` optional draw offered regardless of library size | `decision` | unknown: not reached; gx follows: an optional draw is offered on an empty library; scenarios `an-optional-draw-may-be-declined`, `an-optional-draw-op-is-offered-on-an-empty-library` |
| 121.3a | Same when another player makes the choice | `gx-core::control::choose` answering seat | `decision` | unknown: not reached; gx follows: another seat's choice; scenarios `another-seat-may-be-offered-an-empty-draw`, `a-seat-chooses-whether-another-seat-draws` |
| 121.4 | Drawing from an empty library loses at the next state-based check | `gx-core::control::sba` (704.5b) reads `SEAT_STATUS` drew from empty; the `Draw` row carries no card, and `gx-core::trigger::look_back` marks it (`BeforeRow::no_card`, read from the pre-batch library) and `test_entry` skips it, so no draw trigger fires (test `empty_library_draw_fires_no_draw_trigger`) | `check` | follows; gx follows |
| 121.5 | Library-to-hand without "draw" is not a draw | `gx-prog::op` `MOVE` (emits `ZoneMove`) versus `DRAW` (emits `Draw`); triggers in `gx-core::trigger::program` | `event` | follows; gx follows |
| 121.6 | Some effects replace draws | `gx-core::replace` with `gx-view::repl_index` bucket key `Draw` (scenario `draw-two-replaces-a-draw`, mutant `InsteadIgnored`) | `index` | unknown: not reached; gx follows: a draw replacement (`gx-core::replace`) and every subrule (`121.6a`, `121.6b`, `121.6c`); scenarios `draw-two-replaces-a-draw`, `draw-step-draw-is-replaced` |
| 121.6a | A draw replacement applies even with an empty library | `gx-core::exec::seat_ops::draw` stages a `Draw` event with no card on an empty library and `gx-core::replace` probes it (scenario `a-draw-replacement-applies-with-no-cards-in-the-library`, scoped mutant `EmptyDrawNotProposed`); real draw replacements by `gx-front::lower::replace` and `gx-compile::replace` | `index` | unknown: not reached; gx follows |
| 121.6b | A replaced draw in a sequence completes before the next | `gx-core::exec::seat_ops::draw`: each draw is its own batch, so its replacement finishes before the next draw; the draws that take the place of one draw are written one by one too, each before what may replace the next is looked at (`gx-core::replace::drawn::waits`, `gx-core::act`; what was applied to them stays applied, `gx-core::control::replace::rebuild::keyed`, mutant `WaitingDrawKeepsOldNumbers`; scenario `a-real-doubled-draw-is-made-before-dredge-is-asked-for-the-second`, mutant `LaterDrawLookedAtFirst`) (scenario `a-replaced-draw-finishes-its-draws-before-the-sequence-resumes`, scoped mutant `ReplacedDrawEndsSequence`); real draw replacements by `gx-front::lower::replace` and `gx-compile::replace` | `op` | unknown: not reached; gx follows |
| 121.6c | Follow-up actions on a replaced draw are not performed | `gx-core::exec::seat_ops::draw` leaves the drawn card in `Exec::drawn` (none when a replacement touched the draw or the library was empty), also over a question whose replacement was declined (scenario `a-real-draw-whose-dredge-is-declined-still-discards-the-card-it-drew`, mutant `DeclinedReplacementLosesTheCard`) and `DRAWN` (0x59) copies it into a register, dead when none, so the op that acts on it skips; real "draw a card, then act on it" text lowers via `gx-front::lower::lanes::sb_drawn` and compiles to `DRAWN` in `gx-compile::routine` (scenarios `a-drawn-card-takes-the-action-that-follows-its-draw`, `a-replaced-draw-skips-the-action-on-the-cards-drawn-instead`, `a-draw-replaced-by-a-non-draw-skips-the-action-on-the-top-card`, `a-sequence-of-replaced-draws-skips-the-action-on-every-card-drawn`, `a-replaced-draw-from-an-empty-library-skips-the-action`, `a-real-card-reveals-its-drawn-card-and-discards-a-nonland`, `a-real-card-with-a-replaced-draw-skips-its-reveal-and-discard`; scoped mutants `ReplacedDrawKeepsItsCard`, `DrawnOpOmitted`) | `op` | unknown: not reached; gx follows |
| 121.7 | Replacements whose result includes draws | `gx-core::replace` replacement routine calls `DRAW` (scenario `draw-two-replaces-a-draw`, mutant `InsteadIgnored`) | `index` | unknown: not reached; gx follows: a replacement's draws happen one at a time; scenario `draw-two-replaces-a-draw` |
| 121.8 | A card drawn during casting stays face down until the cast ends | `gx-core::control::cast` hides cards drawn while a `Cast` frame is open | `frame` | unknown: not reached; gx not-impl: a card drawn mid-cast is not kept face down |
| 121.9 | Option to reveal as drawn: the player may look first | `gx-core::control::choose` reveal choice after the `Draw` is visible to its seat | `decision` | unknown: `REVEAL` has no fold route (#858) and no register holds the drawn card; gx not-impl: `REVEAL` has no fold route (#858) and no register holds the drawn card |

## How the reference engines do it

![CR 121: ids (of 18) each engine names or follows: gorge follows 5, gorge unknown 12, phase.rs cites 11, Forge cites 3, XMage cites 0.](img/121-drawing-2.svg)

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`Engine.drawCard`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/engine.go), [`MoveZone`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/events/event.go) | follows 5 of 17 rows, unknown 12 | `Draw` is its own event kind, separate from `MoveZone`; every multi-draw and draw-replacement row is untraced. |
| Forge | 3 cites | not established | No behaviour read for this doc. |
| XMage | no cites | not established | No behaviour read for this doc. |
| phase.rs | 11 cites | not established | No behaviour read for this doc. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 6 rows</summary>

| Scenario | Proves |
|---|---|
| Draw three with a "draw a card: instead return a card" replacement on the second: draw, replace fully, draw | 121.2, 121.6b |
| "Draw a card, then discard it if it's a land" where the draw is replaced: no discard | 121.6c |
| Draw from an empty library with a draw replacement: replacement applies, no loss | 121.6a, 121.4 |
| Two players each draw two: active player's two first | 121.2c |
| Tutor to hand: "whenever you draw" does not trigger | 121.5 |
| Seat at "can't draw more than one each turn" told to draw two: draws one | 121.2b |

</details>
