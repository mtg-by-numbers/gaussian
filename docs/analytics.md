# Analytics: the build's measures over time

What gaussian measures on every merge to main, and how each measure moved. The target is
rule coverage: the [CR ledger](hld/16-scenarios.md) leads, and card counts measure reach. The
data is [`analytics.json`](hld/spec/analytics.json), one row per commit; the design is
[analytics](hld/19-analytics.md).

Latest row: commit `e4cb486`, 2026-11-29 14:49; 145 rows of history since `23ab2a7`.

<!-- main-table -->
| Measure | Now | First row | Source |
|---|---|---|---|
| Rule ids that follow | 128 of 3,329 | n/a | `gx-ledger` |
| Rule ids partial, not-impl | n/a, n/a | n/a, n/a | `gx-ledger` |
| Rule ids n/a, deferred | n/a, n/a | n/a, n/a | `gx-ledger` |
| Multiplayer ids still needing a four-seat pass | n/a | n/a | `gx-ledger` |
| Scenarios, mutants | 95, 113 | 0, n/a | `scenarios/`, mutation catalogue |
| Pool cards that lower | 2,191 of 31,593 | n/a | census pin |
| Pool cards that compile | 1,397 | n/a | census pin |
| Instructions per decision, four seats | 14,756 | n/a | bench baseline |
| Review reports, blockers filed | 20, 104 | 0, 0 | `docs/reports/` |

## Rule ledger

A rule id follows only when a passing scenario cites it and a deliberately wrong engine fails
that scenario ([16](hld/16-scenarios.md)). The line is the history; the table splits today's
row by CR section.

![CR ledger: rule ids that follow](img/analytics-ledger.svg)

## Card reach

How much of the pool the front end lowers and the compiler takes. A sole kind is the only gap
on its cards, so the count beside it is the cards that one engine gap unlocks.

![Card census: pool cards that lower and compile](img/analytics-census.svg)

<details>
<summary>Top refusing kinds, cards each refuses: 10 rows</summary>

| Kind | Cards |
|---|---|
| `Ability::Triggered` | 12,942 |
| `EffectSubjects::Objects` | 10,484 |
| `Operation::CreateContinuousEffect` | 6,420 |
| `EventSpec::ZoneChange` | 6,188 |
| `Duration::EndOfTurn` | 6,068 |
| `Ability::Static` | 5,753 |
| `EffectEvaluation::Snapshot` | 5,397 |
| `StaticKind::Ordinary` | 5,373 |
| `Change::Pump` | 4,712 |
| `Change::GrantKeyword` | 3,606 |

</details>

## Bench

Instructions per unit from the committed baseline (commit `4798005`, callgrind); the [methods](bench/methods.md) page names each unit.

<details>
<summary>Full numbers: instructions per unit: 6 rows</summary>

| Bench | Four seats | Eight seats | Four seats, first row |
|---|---|---|---|
| transition | 14,756 | 12,348 | n/a |
| cast_resolve | 393,574 | 740,042 | n/a |
| fork | 100,800 | 258,162 | n/a |
| search_mark | 39,493 | 59,164 | n/a |
| legal | 4,034 | 4,013 | n/a |
| real_game | 28,918 | n/a | n/a |

</details>

## Reviews

Findings filed in every [report](reports/README.md), by severity, and the latest review of main.

| Severity | blocker | fix-soon | later | nit | perf |
|---|---:|---:|---:|---:|---:|
| Findings filed | 104 | 181 | 79 | 33 | 33 |

Latest review of main: [review-main-c078104](reports/review-main-c078104.md), filed 2026-11-29 14:10 UTC: 16 blockers, 20 fix-soon.

## Merges per day

| Day | Pull requests merged |
|---|---:|
| 2026-11-28 | 1 |
| 2026-11-29 | 103 |

## Keeping it current

```sh
python3 -I tools/analytics/analytics.py snapshot          # measure the tree, add its row, write this page
python3 -I tools/analytics/analytics.py backfill --git-log  # a row per merge on main, from git (read only)
python3 -I tools/analytics/analytics.py --check            # the gate: this page matches the data
```
