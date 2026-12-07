# Analytics: bench, reviews and merges

Instructions per unit, review findings and pull requests merged per day. Part of [analytics](../analytics.md); the newest row is `56138f5`, 2026-12-01 11:03.

## Bench

Instructions per unit from the committed baseline (commit `921ff6e`, callgrind); the [methods](../bench/methods.md) page names each unit.

<details>
<summary>Full numbers: instructions per unit: 6 rows</summary>

| Bench | Four seats | Eight seats | Four seats, first row |
|---|---|---|---|
| transition | 10,583 | 8,628 | n/a |
| cast_resolve | 313,483 | 569,705 | n/a |
| fork | 74,217 | 195,829 | n/a |
| search_mark | 23,768 | 27,653 | n/a |
| legal | 2,814 | 2,807 | n/a |
| real_game | 15,300 | n/a | n/a |

</details>

## Reviews

Findings filed in every [report](../reports/README.md), by severity, and the latest review of main.

| Severity | Findings filed |
|---|---:|
| blocker | 133 |
| fix-soon | 210 |
| later | 89 |
| nit | 37 |
| perf | 55 |

Latest review of main: [review-main-870b6c6](../reports/review-main-870b6c6.md), filed 2026-11-29 17:06 UTC: 21 blockers, 17 fix-soon.

## Merges per day

| Day | Pull requests merged |
|---|---:|
| 2026-11-28 | 1 |
| 2026-11-29 | 107 |
| 2026-11-30 | 3 |

---

*Provenance.* Measured at `56138f5e70` on 2026-12-01 11:03. Counters and tools: counts from gx-ledger, the card census test and the review reports at that commit; instruction counts copied from the bench baseline measured at `921ff6e8f4`. Every number on this page with its source file, row and counter: [`bench-manifest.json`](../hld/spec/bench-manifest.json). Re-make it: `python3 -I tools/analytics/analytics.py snapshot`.
