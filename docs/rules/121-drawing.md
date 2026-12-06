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

```mermaid
flowchart TB
  op[DRAW op] --> o[order the seats]
  o --> m[apply count modifiers]
  m --> loop[each single draw]
  loop --> r{act: draw replaced?}
  r -- yes --> rr[run replacement fully]
  r -- no --> e{library empty?}
  e -- yes --> f[set drew-from-empty]
  e -- no --> d[emit Draw]
  d --> c{cast in progress?}
  c -- yes --> fd[keep card hidden]
  rr & d & f & fd --> loop
```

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
| 121.1 | Drawing moves the top library card to hand; the draw step draw | `gx-state::event` `Draw` | `event` | follows |
| 121.2 | Cards are drawn one at a time | `gx-core::exec` `DRAW` op loop; each card drawn adds one to the seat's `DRAWS` tally, which answers "the number of cards you've (they've) drawn this turn" and "if you've drawn N or more cards this turn" on real cards (`gx-front::lower::lanes::sb_draws`, `Expr::TurnHistory` of `History::Draws`; scenarios `a-real-spell-counts-the-cards-its-controller-drew-this-turn`, `a-real-spell-counts-the-cards-its-target-player-drew-this-turn`, `a-real-end-step-if-reads-only-its-controllers-draws`, mutants `DrawsOnlyOne`, `DrawHistoryEverySeat`) | `op` | follows |
| 121.2a | Replacements that change the number drawn apply to the whole instruction | `gx-core::replace` count modifier before the loop | `index` | unknown: not reached; gx not-impl: draw replacements apply per single draw (`gx-core::exec::seat_ops::draw`); none reads the instruction's count |
| 121.2b | "Can't draw more than one each turn" applies per single draw | `gx-core::exec` `DRAW` reads `DRAW_TALLY` per draw | `check` | unknown: not reached; gx not-impl: no "can't draw more than one each turn" effect is lowered |
| 121.2c | Several players draw: active player first, then turn order | `gx-core::exec` `DRAW` seat order, `FOR_EACH_SEAT` from the active seat | `op` | follows |
| 121.2d | Shared team turns draw order | `gx-core::control::step` team draw order; plan: [15](../hld/15-everything-in.md) | `deferred` | unknown: not reached; gx n/a: no shared team turns |
| 121.3 | A player may choose to draw from an empty library | `gx-core::control::choose` optional draw offered regardless of library size | `decision` | unknown: not reached; gx follows: an optional draw is offered on an empty library; scenarios `an-optional-draw-may-be-declined`, `an-optional-draw-op-is-offered-on-an-empty-library` |
| 121.3a | Same when another player makes the choice | `gx-core::control::choose` answering seat | `decision` | unknown: not reached; gx follows: another seat's choice; scenarios `another-seat-may-be-offered-an-empty-draw`, `a-seat-chooses-whether-another-seat-draws` |
| 121.4 | Drawing from an empty library loses at the next state-based check | `gx-core::control::sba` (704.5b) reads `SEAT_STATUS` drew from empty; the `Draw` row carries no card, and `gx-core::trigger::look_back` marks it (`BeforeRow::no_card`, read from the pre-batch library) and `test_entry` skips it, so no draw trigger fires (test `empty_library_draw_fires_no_draw_trigger`) | `check` | follows |
| 121.5 | Library-to-hand without "draw" is not a draw | `gx-prog::op` `MOVE` (emits `ZoneMove`) versus `DRAW` (emits `Draw`); triggers in `gx-core::trigger::program` | `event` | follows |
| 121.6 | Some effects replace draws | `gx-core::replace` with `gx-view::repl_index` bucket key `Draw` (scenario `draw-two-replaces-a-draw`, mutant `InsteadIgnored`) | `index` | unknown: not reached; gx partial (open: 121.6c); the title's own part follows: a draw replacement (`gx-core::replace`); scenarios `draw-two-replaces-a-draw`, `draw-step-draw-is-replaced` |
| 121.6a | A draw replacement applies even with an empty library | `gx-core::exec::seat_ops::draw` stages a `Draw` event with no card on an empty library and `gx-core::replace` probes it (scenario `a-draw-replacement-applies-with-no-cards-in-the-library`, scoped mutant `EmptyDrawNotProposed`); real draw replacements by `gx-front::lower::replace` and `gx-compile::replace` | `index` | unknown: not reached; gx follows |
| 121.6b | A replaced draw in a sequence completes before the next | `gx-core::exec::seat_ops::draw`: each draw is its own batch, so its replacement finishes before the next draw (scenario `a-replaced-draw-finishes-its-draws-before-the-sequence-resumes`, scoped mutant `ReplacedDrawEndsSequence`); real draw replacements by `gx-front::lower::replace` and `gx-compile::replace` | `op` | unknown: not reached; gx follows |
| 121.6c | Follow-up actions on a replaced draw are not performed | `gx-core::exec::seat_ops::draw` leaves the drawn card in `Exec::drawn` (none when a replacement touched the draw or the library was empty) and `DRAWN` (0x59) copies it into a register, dead when none, so the op that acts on it skips (scenarios `a-drawn-card-takes-the-action-that-follows-its-draw`, `a-replaced-draw-skips-the-action-on-the-cards-drawn-instead`, `a-draw-replaced-by-a-non-draw-skips-the-action-on-the-top-card`, `a-sequence-of-replaced-draws-skips-the-action-on-every-card-drawn`, `a-replaced-draw-from-an-empty-library-skips-the-action`; scoped mutant `ReplacedDrawKeepsItsCard`) | `op` | unknown: not reached; gx partial: the engine op exists, but no real card's "draw, then act on it" text is lowered to `DRAWN` yet (the lowering program) |
| 121.7 | Replacements whose result includes draws | `gx-core::replace` replacement routine calls `DRAW` (scenario `draw-two-replaces-a-draw`, mutant `InsteadIgnored`) | `index` | unknown: not reached; gx follows: a replacement's draws happen one at a time; scenario `draw-two-replaces-a-draw` |
| 121.8 | A card drawn during casting stays face down until the cast ends | `gx-core::control::cast` hides cards drawn while a `Cast` frame is open | `frame` | unknown: not reached; gx not-impl: a card drawn mid-cast is not kept face down |
| 121.9 | Option to reveal as drawn: the player may look first | `gx-core::control::choose` reveal choice after the `Draw` is visible to its seat | `decision` | unknown: `REVEAL` has no fold route (#858) and no register holds the drawn card; gx not-impl: `REVEAL` has no fold route (#858) and no register holds the drawn card |

## How the reference engines do it

```mermaid
xychart-beta
  title "CR 121: ids (of 18) each engine names or follows"
  x-axis ["gorge follows", "gorge unknown", "phase.rs cites", "Forge cites", "XMage cites"]
  y-axis "rule ids" 0 --> 18
  bar [4, 13, 11, 3, 0]
```

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`Engine.drawCard`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/engine.go), [`MoveZone`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/events/event.go) | follows 4 of 17 rows, unknown 13 | `Draw` is its own event kind, separate from `MoveZone`; every multi-draw and draw-replacement row is untraced. |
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
