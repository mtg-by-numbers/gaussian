# Analytics: the rule ledger

A rule id follows only when a passing scenario cites it and a deliberately wrong engine fails
that scenario ([16](../hld/16-scenarios.md)). The table splits today's row by CR section; the trend is on
[analytics](../analytics.md#trends); the newest row is `56138f5`, 2026-12-01 11:03.

## Rule ledger

<details>
<summary>Full numbers: rule ids by CR section: 9 rows</summary>

| Section | follows | partial | not-impl | n/a | deferred |
|---|---|---|---|---|---|
| 1xx Game concepts | 138 | 23 | 292 | 34 | 43 |
| 2xx Parts of a card | 18 | 2 | 75 | 38 | 1 |
| 3xx Card types | 45 | 1 | 113 | 20 | 1 |
| 4xx Zones | 11 | 1 | 58 | 11 | 6 |
| 5xx Turn structure | 70 | 10 | 67 | 15 | 3 |
| 6xx Spells, abilities, effects | 86 | 19 | 204 | 26 | 0 |
| 7xx Additional rules | 196 | 29 | 1,215 | 98 | 39 |
| 8xx Multiplayer | 16 | 3 | 15 | 4 | 145 |
| 9xx Casual variants | 20 | 2 | 16 | 7 | 93 |

</details>

---

*Provenance.* Measured at `56138f5e70` on 2026-12-01 11:03. Counters and tools: counts from gx-ledger, the card census test and the review reports at that commit; instruction counts copied from the bench baseline measured at `921ff6e8f4`. Every number on this page with its source file, row and counter: [`bench-manifest.json`](../hld/spec/bench-manifest.json). Re-make it: `python3 -I tools/analytics/analytics.py snapshot`.
