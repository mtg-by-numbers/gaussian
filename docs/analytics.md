# Analytics: the build's measures over time

What gaussian measures on every merge to main, and how each measure moved. The target is
rule coverage: the [CR ledger](hld/16-scenarios.md) leads, and card counts measure reach. The
data is [`analytics.json`](hld/spec/analytics.json), one row per commit; the design is
[analytics](hld/19-analytics.md).

Latest row: commit `b4a9d3a`, 2026-11-29 17:36; 148 rows of history since `23ab2a7`.

<!-- main-table -->
| Measure | Now | First row | Source |
|---|---|---|---|
| Rule ids that follow | 197 of 3,329 | n/a | `gx-ledger` |
| Rule ids partial, not-impl | 0, 2,582 | n/a, n/a | `gx-ledger` |
| Rule ids n/a, deferred | 219, 331 | n/a, n/a | `gx-ledger` |
| Multiplayer ids still needing a four-seat pass | 221 | n/a | `gx-ledger` |
| Scenarios, mutants | 158, 149 | 0, n/a | `scenarios/`, mutation catalogue |
| Pool cards that lower | 3,084 of 31,593 | n/a | census pin |
| Pool cards that compile | 2,864 | n/a | census pin |
| Instructions per decision, four seats | 11,630 | n/a | bench baseline |
| Review reports, blockers filed | 23, 133 | 0, 0 | `docs/reports/` |

## Rule ledger

A rule id follows only when a passing scenario cites it and a deliberately wrong engine fails
that scenario ([16](hld/16-scenarios.md)). The line is the history; the table splits today's
row by CR section.

![CR ledger: rule ids that follow](img/analytics-ledger.svg)

<details>
<summary>Full numbers: rule ids by CR section: 9 rows</summary>

| Section | follows | partial | not-impl | n/a | deferred |
|---|---|---|---|---|---|
| 1xx Game concepts | 36 | 0 | 416 | 35 | 43 |
| 2xx Parts of a card | 1 | 0 | 94 | 38 | 1 |
| 3xx Card types | 5 | 0 | 154 | 20 | 1 |
| 4xx Zones | 2 | 0 | 68 | 11 | 6 |
| 5xx Turn structure | 25 | 0 | 122 | 15 | 3 |
| 6xx Spells, abilities, effects | 48 | 0 | 261 | 26 | 0 |
| 7xx Additional rules | 65 | 0 | 1,410 | 63 | 39 |
| 8xx Multiplayer | 6 | 0 | 28 | 4 | 145 |
| 9xx Casual variants | 9 | 0 | 29 | 7 | 93 |

</details>

## Card reach

How much of the pool the front end lowers and the compiler takes. A sole kind is the only gap
on its cards, so the count beside it is the cards that one engine gap unlocks.

![Card census: pool cards that lower and compile](img/analytics-census.svg)

<details>
<summary>Top refusing kinds, cards each refuses: 10 rows</summary>

| Kind | Cards |
|---|---|
| `Operation::CreateContinuousEffect` | 6,420 |
| `Duration::EndOfTurn` | 6,068 |
| `EffectEvaluation::Snapshot` | 5,397 |
| `Instruction::If` | 3,268 |
| `Operation::CreateTokens` | 3,208 |
| `Ability::Mechanic` | 3,045 |
| `TokenRecipe::Defined` | 2,969 |
| `TokenName::FromSubtypes` | 2,814 |
| `TokenWords::CreatingEffect` | 2,603 |
| `Condition::Compare` | 2,319 |

</details>

<details>
<summary>Cards one gap unlocks (sole refusing kind): 10 rows</summary>

| Kind | Cards |
|---|---|
| `Ability::Mechanic` | 691 |
| `Layout::transform` | 388 |
| `Layout::saga` | 194 |
| `Layout::adventure` | 151 |
| `ManaProduction::ChooseOne` | 149 |
| `Operation::Discard` | 148 |
| `Instruction::Optional` | 136 |
| `Layout::split` | 123 |
| `Layout::modal_dfc` | 98 |
| `Count::UpTo` | 95 |

</details>

<details>
<summary>Compile and engine refusals of lowered cards: 10 rows</summary>

| Kind | Cards |
|---|---|
| `engine:static filter subtype` | 93 |
| `engine:activated X` | 16 |
| `engine:filter number` | 11 |
| `engine:static filter colour` | 11 |
| `engine:static filter keyword` | 11 |
| `engine:set of another player's zone` | 9 |
| `engine:static filter any of` | 9 |
| `compile:filter clauses` | 8 |
| `engine:static filter two types` | 8 |
| `engine:triggered mana ability` | 8 |

</details>

## Bench

Instructions per unit from the committed baseline (commit `cc0b55d`, callgrind); the [methods](bench/methods.md) page names each unit.

<details>
<summary>Full numbers: instructions per unit: 6 rows</summary>

| Bench | Four seats | Eight seats | Four seats, first row |
|---|---|---|---|
| transition | 11,630 | 8,719 | n/a |
| cast_resolve | 312,429 | 570,793 | n/a |
| fork | 73,989 | 195,313 | n/a |
| search_mark | 34,501 | 43,664 | n/a |
| legal | 3,129 | 3,108 | n/a |
| real_game | 17,448 | n/a | n/a |

</details>

## Reviews

Findings filed in every [report](reports/README.md), by severity, and the latest review of main.

| Severity | blocker | fix-soon | later | nit | perf |
|---|---:|---:|---:|---:|---:|
| Findings filed | 133 | 210 | 89 | 37 | 55 |

Latest review of main: [review-main-870b6c6](reports/review-main-870b6c6.md), filed 2026-11-29 17:06 UTC: 21 blockers, 17 fix-soon.

## Merges per day

| Day | Pull requests merged |
|---|---:|
| 2026-11-28 | 1 |
| 2026-11-29 | 105 |

## Keeping it current

```sh
python3 -I tools/analytics/analytics.py snapshot          # measure the tree, add its row, write this page
python3 -I tools/analytics/analytics.py backfill --git-log  # a row per merge on main, from git (read only)
python3 -I tools/analytics/analytics.py --check            # the gate: this page matches the data
```
