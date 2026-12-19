# Analytics: the build's measures over time

A frozen history of what gaussian measured per commit until the snapshots stopped (the latest row is
below); nothing re-measures it on a merge. The current daily counts are the evidence section of
[compliance](compliance.md). The target is rule coverage: the [CR ledger](hld/16-scenarios.md)
leads, and card counts measure reach. The data is [`analytics.json`](hld/spec/analytics.json), one
row per commit; the design is [analytics](hld/19-analytics.md).

Latest row: commit `56138f5`, 2026-12-01 11:03; 156 rows of history since `23ab2a7`.


<div class="stats cols3"><a class="stat" href="analytics/rule-ledger.html#rule-ledger"><span class="stat-q">Rule ids that follow</span><span class="stat-v">600</span><span class="stat-u">of 3,329 rule ids</span><span class="stat-c">+36 since <code>91b97c5</code></span></a><a class="stat" href="analytics/rule-ledger.html#rule-ledger"><span class="stat-q">Scenarios</span><span class="stat-v">525</span><span class="stat-u">and 518 mutants</span><span class="stat-c">+31 since <code>91b97c5</code>; mutants +35</span></a><a class="stat" href="analytics/card-reach.html#card-reach"><span class="stat-q">Pool cards that lower</span><span class="stat-v">7,290</span><span class="stat-u">of 31,593 pool cards</span><span class="stat-c">unchanged since <code>91b97c5</code></span></a><a class="stat" href="analytics/card-reach.html#card-reach"><span class="stat-q">Pool cards that compile</span><span class="stat-v">6,897</span><span class="stat-u">of the cards that lower</span><span class="stat-c">+10 since <code>91b97c5</code></span></a><a class="stat" href="analytics/bench-reviews.html#bench"><span class="stat-q">Instructions per decision</span><span class="stat-v">10,583</span><span class="stat-u">four seats, bench baseline</span><span class="stat-c">unchanged since <code>91b97c5</code></span></a><a class="stat" href="analytics/bench-reviews.html#reviews"><span class="stat-q">Review reports</span><span class="stat-v">23</span><span class="stat-u">133 blockers filed</span><span class="stat-c">unchanged since <code>91b97c5</code>; blockers unchanged</span></a></div>

<details>
<summary>Full numbers: every measure: 9 rows</summary>

| Measure | Now | First row | Source |
|---|---|---|---|
| Rule ids that follow | 600 of 3,329 | n/a | `gx-ledger` |
| Rule ids partial, not-impl | 90, 2,055 | n/a, n/a | `gx-ledger` |
| Rule ids n/a, deferred | 253, 331 | n/a, n/a | `gx-ledger` |
| Multiplayer ids still needing a four-seat pass | 194 | n/a | `gx-ledger` |
| Scenarios, mutants | 525, 518 | 0, n/a | `scenarios/`, mutation catalogue |
| Pool cards that lower | 7,290 of 31,593 | n/a | census run |
| Pool cards that compile | 6,897 | n/a | census run |
| Instructions per decision, four seats | 10,583 | n/a | bench baseline |
| Review reports, blockers filed | 23, 133 | 0, 0 | `docs/reports/` |

</details>

## Trends

![CR ledger: rule ids that follow](img/analytics-ledger.svg)

![Card census: pool cards that lower and compile](img/analytics-census.svg)

## The measures

| Page | What it holds |
|---|---|
| [Rule ledger](analytics/rule-ledger.md) | rule ids by status, and today's row split by CR section |
| [Card reach](analytics/card-reach.md) | pool cards that lower and compile, and every reason a card does not |
| [Bench, reviews and merges](analytics/bench-reviews.md) | instructions per unit, review findings, pull requests merged per day |

## Keeping it current

```sh
python3 -I tools/analytics/analytics.py snapshot          # measure the tree, add its row, write these pages
python3 -I tools/analytics/analytics.py backfill --git-log  # a row per merge on main, from git (read only)
python3 -I tools/analytics/analytics.py --check            # the gate: these pages match the data
```

---

*Provenance.* Measured at `56138f5e70` on 2026-12-01 11:03. Counters and tools: counts from gx-ledger, the card census test and the review reports at that commit; instruction counts copied from the bench baseline measured at `921ff6e8f4`. Every number on this page with its source file, row and counter: [`bench-manifest.json`](hld/spec/bench-manifest.json). Re-make it: `python3 -I tools/analytics/analytics.py snapshot`.
