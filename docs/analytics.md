# Analytics: the build's measures over time

What gaussian measures on every merge to main, and how each measure moved. The target is
rule coverage: the [CR ledger](hld/16-scenarios.md) leads, and card counts measure reach. The
data is [`analytics.json`](hld/spec/analytics.json), one row per commit; the design is
[analytics](hld/19-analytics.md).

Latest row: commit `8024b0a`; 1 row of history since `8024b0a`.

<!-- main-table -->
| Measure | Now | First row | Source |
|---|---|---|---|
| Rule ids that follow | 128 of 3,329 | 128 | `gx-ledger` |
| Rule ids partial, not-impl | 0, 2,651 | 0, 2,651 | `gx-ledger` |
| Rule ids n/a, deferred | 219, 331 | 219, 331 | `gx-ledger` |
| Multiplayer ids still needing a four-seat pass | 225 | 225 | `gx-ledger` |
| Scenarios, mutants | 95, 113 | 95, 113 | `scenarios/`, mutation catalogue |
| Pool cards that lower | 2,191 of 31,593 | 2,191 | census pin |
| Pool cards that compile | 1,397 | 1,397 | census pin |
| Instructions per decision, four seats | 14,756 | 14,756 | bench baseline |
| Review reports, blockers filed | 20, 104 | 20, 104 | `docs/reports/` |

## Rule ledger

A rule id follows only when a passing scenario cites it and a deliberately wrong engine fails
that scenario ([16](hld/16-scenarios.md)). The line is the history; the table splits today's
row by CR section.

![CR ledger: rule ids that follow](img/analytics-ledger.svg)

| Section | follows | partial | not-impl | n/a | deferred |
|---|---:|---:|---:|---:|---:|
| 1xx Game concepts | 20 | 0 | 432 | 35 | 43 |
| 2xx Parts of a card | 0 | 0 | 95 | 38 | 1 |
| 3xx Card types | 3 | 0 | 156 | 20 | 1 |
| 4xx Zones | 2 | 0 | 68 | 11 | 6 |
| 5xx Turn structure | 21 | 0 | 126 | 15 | 3 |
| 6xx Spells, abilities, effects | 31 | 0 | 278 | 26 | 0 |
| 7xx Additional rules | 40 | 0 | 1,435 | 63 | 39 |
| 8xx Multiplayer | 5 | 0 | 29 | 4 | 145 |
| 9xx Casual variants | 6 | 0 | 32 | 7 | 93 |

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

<details>
<summary>Cards one gap unlocks (sole refusing kind): 10 rows</summary>

| Kind | Cards |
|---|---|
| `Ability::Mechanic` | 558 |
| `Layout::transform` | 388 |
| `Layout::saga` | 194 |
| `Layout::adventure` | 151 |
| `ManaProduction::ChooseOne` | 132 |
| `Layout::split` | 123 |
| `Layout::modal_dfc` | 98 |
| `Operation::Discard` | 94 |
| `Operation::CreateRegenerationShields` | 86 |
| `Keyword::Landwalk` | 69 |

</details>

<details>
<summary>Compile and engine refusals of lowered cards: 10 rows</summary>

| Kind | Cards |
|---|---|
| `engine:activated targets` | 384 |
| `engine:cost sacrifice` | 127 |
| `engine:FOR_EACH_OBJ` | 111 |
| `engine:COUNT` | 43 |
| `engine:FOR_EACH_SEAT` | 29 |
| `engine:cost discard` | 24 |
| `engine:GET` | 20 |
| `engine:subtype filter` | 18 |
| `compile:player target filter` | 14 |
| `engine:cost life` | 7 |

</details>

## Bench

Instructions per unit from the committed baseline (commit `4798005`, callgrind); the [results](bench/results.md) page names each unit.

| Bench | Four seats | Eight seats | Four seats, first row |
|---|---:|---:|---:|
| transition | 14,756 | 12,348 | 14,756 |
| cast_resolve | 393,574 | 740,042 | 393,574 |
| fork | 100,800 | 258,162 | 100,800 |
| search_mark | 39,493 | 59,164 | 39,493 |
| legal | 4,034 | 4,013 | 4,034 |
| real_game | 28,918 | n/a | 28,918 |

## Reviews

Findings filed in every [report](reports/README.md), by severity, and the latest review of main.

| Severity | blocker | fix-soon | later | nit | perf |
|---|---:|---:|---:|---:|---:|
| Findings filed | 104 | 181 | 79 | 33 | 33 |

Latest review of main: [review-main-c078104](reports/review-main-c078104.md), filed 2026-11-29 14:10 UTC: 16 blockers, 20 fix-soon.

## Merges per day

No row carries a merge date and pull request yet; `backfill --git-log` adds them from main's
merge commits.

## Keeping it current

```sh
python3 -I tools/analytics/analytics.py snapshot          # measure the tree, add its row, write this page
python3 -I tools/analytics/analytics.py backfill --git-log  # a row per merge on main, from git (read only)
python3 -I tools/analytics/analytics.py --check            # the gate: this page matches the data
```
