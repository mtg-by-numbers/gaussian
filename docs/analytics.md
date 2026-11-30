# Analytics: the build's measures over time

What gaussian measures on every merge to main, and how each measure moved. The target is
rule coverage: the [CR ledger](hld/16-scenarios.md) leads, and card counts measure reach. The
data is [`analytics.json`](hld/spec/analytics.json), one row per commit; the design is
[analytics](hld/19-analytics.md).

Latest row: commit `1ebcbd2`; 150 rows of history since `23ab2a7`.


<div class="stats cols3"><a class="stat" href="#rule-ledger"><span class="stat-q">Rule ids that follow</span><span class="stat-v">206</span><span class="stat-u">of 3,329 rule ids</span><span class="stat-c">+8 since the previous row</span></a><a class="stat" href="#rule-ledger"><span class="stat-q">Scenarios</span><span class="stat-v">167</span><span class="stat-u">and 150 mutants</span><span class="stat-c">+7 since the previous row; mutants unchanged</span></a><a class="stat" href="#card-reach"><span class="stat-q">Pool cards that lower</span><span class="stat-v">3,084</span><span class="stat-u">of 31,593 pool cards</span><span class="stat-c">unchanged since the previous row</span></a><a class="stat" href="#card-reach"><span class="stat-q">Pool cards that compile</span><span class="stat-v">2,864</span><span class="stat-u">of the cards that lower</span><span class="stat-c">unchanged since the previous row</span></a><a class="stat" href="#bench"><span class="stat-q">Instructions per decision</span><span class="stat-v">11,630</span><span class="stat-u">four seats, bench baseline</span><span class="stat-c">unchanged since the previous row</span></a><a class="stat" href="#reviews"><span class="stat-q">Review reports</span><span class="stat-v">23</span><span class="stat-u">133 blockers filed</span><span class="stat-c">unchanged since the previous row; blockers unchanged</span></a></div>

<details>
<summary>Full numbers: every measure: 9 rows</summary>

| Measure | Now | First row | Source |
|---|---|---|---|
| Rule ids that follow | 206 of 3,329 | n/a | `gx-ledger` |
| Rule ids partial, not-impl | 0, 2,573 | n/a, n/a | `gx-ledger` |
| Rule ids n/a, deferred | 219, 331 | n/a, n/a | `gx-ledger` |
| Multiplayer ids still needing a four-seat pass | 221 | n/a | `gx-ledger` |
| Scenarios, mutants | 167, 150 | 0, n/a | `scenarios/`, mutation catalogue |
| Pool cards that lower | 3,084 of 31,593 | n/a | census pin |
| Pool cards that compile | 2,864 | n/a | census pin |
| Instructions per decision, four seats | 11,630 | n/a | bench baseline |
| Review reports, blockers filed | 23, 133 | 0, 0 | `docs/reports/` |

</details>

## Rule ledger

A rule id follows only when a passing scenario cites it and a deliberately wrong engine fails
that scenario ([16](hld/16-scenarios.md)). The line is the history; the table splits today's
row by CR section.

![CR ledger: rule ids that follow](img/analytics-ledger.svg)

<details>
<summary>Full numbers: rule ids by CR section: 9 rows</summary>

| Section | follows | partial | not-impl | n/a | deferred |
|---|---|---|---|---|---|
| 1xx Game concepts | 40 | 0 | 412 | 35 | 43 |
| 2xx Parts of a card | 1 | 0 | 94 | 38 | 1 |
| 3xx Card types | 5 | 0 | 154 | 20 | 1 |
| 4xx Zones | 2 | 0 | 68 | 11 | 6 |
| 5xx Turn structure | 26 | 0 | 121 | 15 | 3 |
| 6xx Spells, abilities, effects | 51 | 0 | 258 | 26 | 0 |
| 7xx Additional rules | 66 | 0 | 1,409 | 63 | 39 |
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
| `Instruction::If` | 3,268 |
| `Ability::Mechanic` | 3,045 |
| `Condition::Compare` | 2,319 |
| `Count::UpTo` | 2,307 |
| `ObjectSet::Selected` | 2,240 |
| `Operation::ModifyEvent` | 2,146 |
| `Change::Rule` | 2,100 |
| `Instruction::Optional` | 1,993 |
| `Ability::Replacement` | 1,891 |
| `MovementDestination::Battlefield` | 1,781 |

</details>

<details>
<summary>Cards one gap unlocks (sole refusing kind): 10 rows</summary>

| Kind | Cards |
|---|---|
| `Ability::Mechanic` | 870 |
| `Layout::transform` | 388 |
| `ManaProduction::ChooseOne` | 221 |
| `Layout::saga` | 194 |
| `Instruction::Optional` | 159 |
| `Layout::adventure` | 151 |
| `Operation::Discard` | 151 |
| `Count::UpTo` | 131 |
| `Layout::split` | 123 |
| `Operation::Scry` | 122 |

</details>

<details>
<summary>Compile and engine refusals of lowered cards: 10 rows</summary>

| Kind | Cards |
|---|---|
| `engine:static filter subtype` | 117 |
| `engine:activate once each turn` | 35 |
| `engine:token count` | 20 |
| `engine:activated X` | 19 |
| `engine:filter same object` | 18 |
| `engine:static filter colour` | 16 |
| `engine:filter number` | 14 |
| `engine:static filter keyword` | 14 |
| `compile:target register` | 12 |
| `engine:static filter any of` | 12 |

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
