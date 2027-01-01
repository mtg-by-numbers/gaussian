# CR 705 Flipping a Coin and CR 706 Rolling a Die

Coin flips and die rolls are ops (`FLIP`, `ROLL`) that draw from the seeded
stream in `gx-state::rng` and emit `Chance` (coin) and `Chance` (die) events. Effects
that change a roll or a flip are replacement entries on those events, ordered
by the roller exactly as CR 616.1 orders other replacements; results tables
compile to a branch in the routine. Mechanisms:
[events, journal and determinism](../hld/03-events-journal.md),
[replacement and prevention](../hld/07-replacement.md). Terms: [glossary](../glossary.md).

## Mechanism

![Flow for CR 705 from ROLL op to after-write triggers: 8 boxes, coloured steps, decisions and stores.](img/705-706-coins-and-dice-1.svg)

The `ROLL` op draws one natural result per die from the seeded stream, then
`act` probes `repl_index` on the `Chance` bucket key with the die qualifier.
In the `Replace` frame the roller orders modifiers (706.2b), pays optional
costs (706.2a) or ignores the roll (706.6); the final `Chance` carries the
natural and final results, and the routine branches on its results table (706.3).

| Facet | Read | Written |
|---|---|---|
| `RNG` | yes | `Chance` (the `FLIP` and `ROLL` ops draw, the event records the position) |
| `HISTORY` (stored dice) (per object, 706.8) | yes, by routines that read stored results | `Act` (die stored), `Chance` (reroll) |

Cost per transition: one rng draw per die or coin, one `repl_index` probe per event (bucket key `Chance` with the coin or die qualifier). No
allocation: stored results are a fixed four-entry array on the object record.

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 705 | Group title | none | `definition` | none |
| 705.1 | A coin flip is a two-sided random object | `gx-state::rng` `FLIP` op | `op` | follows: seeded stream; gx follows |
| 705.2 | Effects that care only about heads or tails | `gx-compile::routine` branch on the flip result; "if you win the flip" is `Cond::FlipWon` (`FLIP`, then `EQ` with heads, the controller calling heads; `scenarios/705/a-won-flip-pumps-the-creature-cast-after-blockers.scn`, `scenarios/705/a-lost-flip-leaves-the-creature-alone.scn`, mutants `TailsWinsFlip`, `FlipAlwaysWon`). Several flips and "until you lose a flip" are one `Effect::FlipCoins`, a loop of `FLIP` that counts the flips won and lost (`gx-compile::routine::dice`). A flip where only heads and tails count is `FLIP rD, seat, #1`: its event says that it was not called, and no "wins a coin flip" trigger hears it (`gx-view::repl_index::chance::flip_won`; mutants `UncalledFlipIsWon`, `LostFlipIsHeardAsWon`, `SeriesIsOneFlip`, `SeriesNeverAsks`, `LostFlipsAreCounted`) | `compile` | follows; gx follows |
| 705.3 | An effect states a flip's result or its winner | `gx-core::replace::chance` (`an-effect-states-the-result-of-a-coin-flip`, `CoinStatedResultIgnored`) | `index` | follows; gx follows on stand-in cards (no real card of 705.3 compiles yet, measured at 287dd6484) |
| 706 | Group title | none | `definition` | none |
| 706.1 | The effect names the die and how many | `gx-core::exec` `ROLL` operands (`scenarios/706/a-roll-names-its-die-and-how-many.scn`, `DieResultMisread`); one `Act` of kind `act_kind::ROLLED` for each instruction to roll, written by `DESIGNATE seat, #DESIGNATE_ACT, amount * 256 + kind`, is what "whenever you roll one or more dice" hears (`RollNotHeard`) | `op` | follows; gx follows (1 scn): `scenarios/706/a-roll-names-its-die-and-how-many.scn` |
| 706.1a | "N-sided die" and "dN" | `gx-ir::value` die kind (same scenario, `DieResultMisread`) | `front` | follows; gx follows (1 scn): `scenarios/706/a-roll-names-its-die-and-how-many.scn` |
| 706.1b | An agreed alternate method is allowed | `gx-state::rng` the seeded stream is the method | `op` | follows; gx n/a |
| 706.2 | The natural result and modified result | `gx-state::event` `Chance` (die) carries both; what the instruction adds is summed once, as the die is rolled (`gx-compile::routine::dice`, `DieModifierLeftOut`) | `event` | follows; gx follows (3 scn): `scenarios/706/a-die-roll-result-is-read-by-a-results-table.scn`, `scenarios/706/a-real-roll-adds-the-mana-value-of-its-targets.scn` |
| 706.2a | Optional modifiers and their costs | `gx-core::replace::chance` and `gx-core::control::replace::legal` (`die-modifiers-rerolls-costs-and-order`, `DieModNoManaWindow`) | `decision` | unknown; gx follows on stand-in cards (no real card of 706.2a compiles yet, measured at 287dd6484) |
| 706.2b | The roller orders several modifiers | `gx-core::replace::chance` and `gx-core::replace` (`die-modifiers-rerolls-costs-and-order`, `DieAddBeforeReroll`) | `decision` | unknown; gx follows on stand-in cards (no real card of 706.2b compiles yet, measured at 287dd6484) |
| 706.3 | Results tables | `gx-compile::routine` branch on the final result | `compile` | partial: results tables only |
| 706.3a | Striations and their ranges | `gx-compile::routine` range table, one test of the kept result for each row (`scenarios/706/a-die-roll-result-is-read-by-a-results-table.scn`, `scenarios/706/a-real-results-table-has-one-row-for-each-result.scn`; `DieResultMisread`, `DieRangeMissesItsLast`, `DieRangeHasNoEnd`) | `compile` | partial; gx follows (2 scn) |
| 706.3b | The roll, its modifiers and the table are one ability | `gx-compile::routine` one routine (`scenarios/706/a-real-roll-adds-the-mana-value-of-its-targets.scn`) | `compile` | partial; gx follows (1 scn) |
| 706.3c | "Roll again" uses the same kind and number of dice | `gx-compile::routine` loop back to `ROLL` (`scenarios/706/a-roll-again-rolls-the-same-die-again.scn`, `RollAgainIgnored`) | `compile` | partial; gx follows (1 scn) |
| 706.4 | Rolls with no results table | `gx-compile::routine::dice` result register read by the routine, and carried into a "when you do" trigger (`DieResultNotCarried`); "roll two dice and choose one result" is one instruction with two dice and a choice of the player who rolled, the other result read beside it (`gx-front::lower::dice`); several dice are one `Effect::RollDice`, which keeps the total, how many results differ, or how many are as the text says (`scenarios/706/a-real-ability-rolls-a-die-for-each-artifact-of-its-kind.scn`, `EvenResultsAreOdd`, `TotalIsTheHighestResult`, `EqualResultsAreDifferent`) | `compile` | follows; gx follows (2 scn): `scenarios/706/a-die-roll-result-is-read-by-the-effect.scn`, `scenarios/706/a-real-small-roll-costs-that-much-life.scn`; also `scenarios/603/a-real-roll-fires-when-you-do-with-its-result.scn` |
| 706.5 | Celebr-8000: two dice with an added effect on a match | `gx-compile::routine` card-specific branch | `compile` | unknown; gx not-impl: no two-dice match effect |
| 706.6 | An ignored roll never happened | `gx-core::replace::chance` drops `Chance` (die) (`an-ignored-die-roll-triggers-nothing`, `IgnoredDieStillTriggers`) | `frame` | partial: drops results; gx follows on stand-in cards (no real card of 706.6 compiles yet, measured at 287dd6484) |
| 706.7 | Planechase: the planar die | `gx-core::exec` `ROLL` planar kind, a `Chance` (planar) event ([15](../hld/15-everything-in.md)) | `deferred` | n/a |
| 706.8 | Storing die results on a permanent | `gx-state::store` `HISTORY` (stored dice) on the object | `table` | unknown; gx not-impl: no stored die results on a permanent |
| 706.8a | What storing means | `gx-state::event` `Act` (die stored) | `event` | unknown; gx not-impl: storing die results not built |
| 706.8b | Rerolling stored results | `gx-state::event` `Chance` (reroll) | `event` | unknown; gx not-impl: `Chance` Reroll kind exists, but rerolling stored results does not |
| 706.8c | Linked abilities that refer to stored results | `gx-compile::routine` linked-ability id | `compile` | unknown; gx not-impl: no linked abilities referring to stored die results |

## How the reference engines do it

![CR 705 and 706: rule ids (of 23) each engine's source names: gorge rows 21, phase.rs cites 10, XMage cites 3, Forge cites 1.](img/705-706-coins-and-dice-2.svg)

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`crcoverage/700-additional-rules.md`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/crcoverage/700-additional-rules.md), [`dice.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/effects/dice.go) | follows 8 of 21, partial 5, unknown 7, n/a 1 | Coin flips on a seeded stream follow; modifier ordering (706.2a, 706.2b) and stored results (706.8) are not traced. |
| Forge | one citation | not established | No code read for this group. |
| XMage | three citations | not established | No code read for this group. |
| phase.rs | ten citations | not established | No behaviour read for this doc. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 6 rows</summary>

| Scenario | Proves |
|---|---|
| Two roll modifiers: the roller picks the order | 706.2b |
| An optional +1 modifier with a mana cost: declined, natural result used | 706.2a |
| "Roll again" from a results table rolls the same dice | 706.3c |
| An ignored roll: no "whenever you roll" trigger | 706.6 |
| A flip replaced by "flip two, ignore one" | 705.3, 706.6 |
| The same seed and actions produce the same flips | 705.1 |

</details>
