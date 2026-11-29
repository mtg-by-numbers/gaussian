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
  op[DRAW op: seats, n each] --> o[seat order: active first, then turn order 121.2c]
  o --> m{modifier on the count?<br/>121.2a}
  m --> loop[for each single draw]
  loop --> r[repl_index: WouldDraw]
  r -- replaced --> rr[run the replacement fully, 121.6b<br/>skip the draw's follow-up, 121.6c]
  r -- not replaced --> e{library empty?}
  e -- yes --> f[set seat flag DREW_FROM_EMPTY, 121.4]
  e -- no --> d[emit Draw: top card to hand<br/>Tally draw count]
  d --> c{a spell is being cast?}
  c -- yes --> fd[card kept face down until cast finishes, 121.8]
  rr --> loop
  d --> loop
  f --> loop
```

| Facet | Read | Written |
|---|---|---|
| `ZONE`, `ORDER` of the library | yes | `Draw` |
| `DRAW_TALLY` (cards drawn this turn) | yes, "can't draw more than one" (121.2b) | `Draw` |
| seat flag `DREW_FROM_EMPTY` | by `sba_cand` | `Draw` attempt on empty library |

Cost: one `repl_index` probe and one event per card drawn. No allocation.

## Rule map

| CR | Subject | Home | Mechanism | gorge |
|---|---|---|---|---|
| 121 | Group title | none | `definition` | none |
| 121.1 | Drawing moves the top library card to hand; the draw step draw | `gx-state::event` `Draw` | `event` | follows |
| 121.2 | Cards are drawn one at a time | `gx-core::exec` `DRAW` op loop | `op` | follows |
| 121.2a | Replacements that change the number drawn apply to the whole instruction | `gx-core::replace` count modifier before the loop | `index` | unknown: not reached |
| 121.2b | "Can't draw more than one each turn" applies per single draw | `gx-core::exec` `DRAW` reads `DRAW_TALLY` per draw | `check` | unknown: not reached |
| 121.2c | Several players draw: active player first, then turn order | `gx-core::exec` `DRAW` seat order | `op` | unknown: not reached |
| 121.2d | Shared team turns draw order | none: shared team turns are not supported | `out-of-scope` | unknown: not reached |
| 121.3 | A player may choose to draw from an empty library | `gx-core::control::choose` optional draw offered regardless of library size | `decision` | unknown: not reached |
| 121.3a | Same when another player makes the choice | `gx-core::control::choose` answering seat | `decision` | unknown: not reached |
| 121.4 | Drawing from an empty library loses at the next state-based check | `gx-core::control::sba` (704.5b) reads `DREW_FROM_EMPTY` | `check` | follows |
| 121.5 | Library-to-hand without "draw" is not a draw | `gx-state::event` `ZoneMove` (not `Draw`) | `event` | follows |
| 121.6 | Some effects replace draws | `gx-core::replace` `WouldDraw` | `index` | unknown: not reached |
| 121.6a | A draw replacement applies even with an empty library | `gx-core::replace` probed before the empty test | `index` | unknown: not reached |
| 121.6b | A replaced draw in a sequence completes before the next | `gx-core::exec` `DRAW` loop runs the replacement routine to the end | `op` | unknown: not reached |
| 121.6c | Follow-up actions on a replaced draw are not performed | `gx-core::exec` `DRAW` result register empty when replaced | `op` | unknown: not reached |
| 121.7 | Replacements whose result includes draws | `gx-core::replace` replacement routine calls `DRAW` | `index` | unknown: not reached |
| 121.8 | A card drawn during casting stays face down until the cast ends | `gx-core::control::cast` hides cards drawn while a `Cast` frame is open | `frame` | unknown: not reached |
| 121.9 | Option to reveal as drawn: the player may look first | `gx-core::control::choose` reveal choice after the `Draw` is visible to its seat | `decision` | unknown: not reached |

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

| Scenario | Proves |
|---|---|
| Draw three with a "draw a card: instead return a card" replacement on the second: draw, replace fully, draw | 121.2, 121.6b |
| "Draw a card, then discard it if it's a land" where the draw is replaced: no discard | 121.6c |
| Draw from an empty library with a draw replacement: replacement applies, no loss | 121.6a, 121.4 |
| Two players each draw two: active player's two first | 121.2c |
| Tutor to hand: "whenever you draw" does not trigger | 121.5 |
| Seat at "can't draw more than one each turn" told to draw two: draws one | 121.2b |

## Glossary additions

None.
