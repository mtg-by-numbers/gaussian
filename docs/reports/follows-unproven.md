# Rule-map rows that say `gx follows` where the ledger does not

Measured at commit `a8af5367e`, with `gx-ledger` run twice (Issue #4303, PR 1 of 3 or more): without the pinned Oracle release linked, the run behind the issue's 214, and with it linked (`tools/cards/fetch.sh`). The class is `follows-unproven` of `tools/spike/gx_claims.py --ledger`: a row whose gx tail says `follows` and whose ledger run reads `partial` or `not-impl` for an id it names. Report only: the class does not fail `check.py`.

| Ledger run | Rows at `a8af5367e` | After the pull requests |
|---|---:|---:|
| without the release (the issue's count) | 214 | 198 (PR 1), 181 (PR 2), 169 (PR 3) |
| with the release linked | 134 | 121 (PR 1), 104 (PR 2), 84 (PR 3), 39 (PR 4, re-measured at `ab2385dee`), 7 (PR 4 after) |

```
cargo run -p gx-scenario --bin gx-ledger -- --out .spike/ledger.tsv
python3 tools/spike/gx_claims.py --ledger .spike/ledger.tsv --list follows-unproven
```

## Why a row is open

| Class | Rows | Meaning | What closes it |
|---|---:|---|---|
| shared mutant | 90 | the scenario passes, but the only mutant that fails it is a row naming this id and another cited id, and the kill credits the other one (#3480) | a mutant row of its own for the id, when the mutant breaks that id's own fact |
| release only | 75 | the citing scenarios define real Oracle cards, so the run without the release counts them `dry`; with it linked the row reads follows | nothing, or a synthetic twin when a hand-written card can express the rule |
| no kill | 33 | a scenario passes and no mutant fails it on an expectation, or no scenario cites the id | a mutant that fails the scenario, or `gx partial` / `gx not-impl` |
| subrule open | 16 | the id is a title or range head, partial because a sibling subrule the row does not name is not follows | prove the sibling, or say `gx partial` |

## Ranking

Rows are ranked by compiled cards that use the rule, highest first (ties by pool cards, then by file). **Cards** is a family proxy, not a count of cards that cite the id: `tools/analytics/real_defs.py` classifies each id into a card feature (a card type, a keyword, a text pattern such as "draw" or "triggered") and counts the cards of the pinned release, in the format pool, that have it and are in `census.ids` (compiled). A row with several open ids takes the largest. Ids with no card feature (turn, zone and state rules) count 0 and come last, in file order.

## By section

| Rule map | Rows | shared mutant | release only | no kill | subrule open |
|---|---:|---:|---:|---:|---:|
| `100-105-general` | 1 | 1 |  |  |  |
| `107-108-numbers-cards` | 1 |  | 1 |  |  |
| `109-111-objects-permanents-tokens` | 2 | 1 | 1 |  |  |
| `113-abilities` | 11 | 2 | 8 |  | 1 |
| `116-117-special-actions-priority` | 3 |  |  | 3 |  |
| `118-costs` | 1 |  | 1 |  |  |
| `120-damage` | 1 | 1 |  |  |  |
| `121-drawing` | 4 | 4 |  |  |  |
| `122-123-counters-stickers` | 1 | 1 |  |  |  |
| `200-213-parts-of-a-card` | 4 |  | 4 |  |  |
| `300-310-card-types` | 2 | 1 |  |  | 1 |
| `400-408-zones` | 4 |  | 4 |  |  |
| `507-508-declare-attackers` | 3 | 2 |  |  | 1 |
| `600-601-casting` | 2 | 1 | 1 |  |  |
| `603-triggered-abilities` | 2 |  | 2 |  |  |
| `604-static-abilities` | 2 | 1 | 1 |  |  |
| `609-610-effects` | 1 | 1 |  |  |  |
| `613-layers` | 4 | 4 |  |  |  |
| `614-616-replacement-prevention` | 5 | 3 |  | 1 | 1 |
| `701-choices-and-faces` | 4 | 4 |  |  |  |
| `701-counters-and-marks` | 9 | 7 | 1 |  | 1 |
| `701-information` | 2 |  | 1 |  | 1 |
| `701-moving-cards` | 8 | 5 | 2 | 1 |  |
| `702-a-combat-damage` | 6 | 6 |  |  |  |
| `702-a-costs` | 7 | 2 | 3 | 1 | 1 |
| `702-a-evasion` | 11 | 11 |  |  |  |
| `702-a-static` | 9 | 9 |  |  |  |
| `702-a-triggered` | 11 | 4 | 3 | 4 |  |
| `702-a-zone-permissions` | 13 | 1 | 7 | 4 | 1 |
| `702-b-activated` | 4 | 1 |  | 2 | 1 |
| `702-b-costs` | 18 | 4 | 12 | 1 | 1 |
| `702-b-faces` | 2 | 1 |  |  | 1 |
| `702-b-multiplayer` | 7 |  | 5 | 2 |  |
| `702-b-state` | 10 | 1 | 1 | 7 | 1 |
| `702-b-statics` | 4 | 2 |  |  | 2 |
| `702-b-triggers` | 17 | 3 | 9 | 4 | 1 |
| `702-b-zones` | 5 |  | 2 | 3 |  |
| `703-704-turn-and-state-based-actions` | 2 | 2 |  |  |  |
| `705-706-coins-and-dice` | 1 | 1 |  |  |  |
| `707-copying` | 1 |  | 1 |  |  |
| `712-714-double-faced` | 1 | 1 |  |  |  |
| `733-734-shortcuts-illegal-actions` | 1 | 1 |  |  |  |
| `800-905-not-implemented` | 1 |  |  |  | 1 |
| `903-commander` | 6 | 1 | 5 |  |  |
| total | 214 | 90 | 75 | 33 | 16 |

## The 214 rows

The first 20 carry the first pull request's decision, rows 21 to 40 the second's, and rows 41 to 74 the third's, which took the next 20 rows still open with the release linked (column PR 1 holds all three); the rest are for the next pull requests, about 20 rows each, by section.

| # | Row | CR | Cards | Open in the run without the release | Class | PR 1 |
|---:|---|---|---:|---|---|---|
| 1 | `300-310-card-types.md:64` | 302.4 | 10,133 | 302.4 partial | subrule open | fixed: own mutant row for 302.4c |
| 2 | `603-triggered-abilities.md:21` | 603.1b | 7,222 | 603.1b not-impl | release only | kept: proven with the release linked |
| 3 | `603-triggered-abilities.md:34` | 603.3c | 7,222 | 603.3c not-impl | release only | kept: proven with the release linked |
| 4 | `701-counters-and-marks.md:48` | 701.26-701.26b | 4,009 | 701.26 partial, 701.26b partial | release only | fixed: own row for 701.26b |
| 5 | `120-damage.md:85` | 120.3c | 2,956 | 120.3c partial | shared mutant | fixed: own row |
| 6 | `122-123-counters-stickers.md:58` | 122.6 | 2,381 | 122.6 partial | shared mutant | fixed: own row |
| 7 | `121-drawing.md:47` | 121.6 | 2,239 | 121.6 partial | shared mutant | fixed: own row |
| 8 | `121-drawing.md:48` | 121.6a | 2,239 | 121.6a partial | shared mutant | fixed: own row |
| 9 | `121-drawing.md:49` | 121.6b | 2,239 | 121.6b partial | shared mutant | fixed: own row |
| 10 | `121-drawing.md:51` | 121.7 | 2,239 | 121.7 partial | shared mutant | fixed: own row |
| 11 | `109-111-objects-permanents-tokens.md:44` | 111.3-111.4 | 1,970 | 111.4 not-impl | release only | kept: proven with the release linked |
| 12 | `109-111-objects-permanents-tokens.md:50` | 111.10-111.10x | 1,970 | 111.10 partial, 111.10d partial, 111.10i partial | shared mutant | fixed: own rows for 111.10d, 111.10i |
| 13 | `702-a-evasion.md:57` | 702.9-702.9a | 1,822 | 702.9 partial | shared mutant | fixed: own row |
| 14 | `701-moving-cards.md:51` | 701.13-701.13a | 1,258 | 701.13 partial, 701.13a partial | release only | fixed: own row for 701.13a |
| 15 | `614-616-replacement-prevention.md:26` | 614.4 | 911 | 614.4 partial | shared mutant | fixed: own row |
| 16 | `614-616-replacement-prevention.md:36` | 614.11 | 911 | 614.11 partial | subrule open | fixed: own row for 614.11b |
| 17 | `614-616-replacement-prevention.md:38` | 614.11b | 911 | 614.11b partial | shared mutant | fixed: own row |
| 18 | `614-616-replacement-prevention.md:40` | 614.12a | 911 | 614.12a partial | shared mutant | fixed: own row |
| 19 | `614-616-replacement-prevention.md:47` | 614.15 | 911 | 614.15 not-impl | no kill | fixed with the release linked: own row (the scenario is real Oracle) |
| 20 | `702-a-static.md:60` | 702.5-702.5b | 720 | 702.5 partial, 702.5a partial | shared mutant | claim now `gx partial` (702.5d unbuilt); own row for 702.5a |
| 21 | `702-a-evasion.md:72` | 702.20-702.20a | 387 | 702.20 partial | shared mutant | fixed: own row |
| 22 | `702-a-zone-permissions.md:69` | 702.8-702.8b | 350 | 702.8 partial | shared mutant | fixed: own row |
| 23 | `702-a-evasion.md:60` | 702.10-702.10a | 347 | 702.10 partial | shared mutant | fixed: own row |
| 24 | `702-a-zone-permissions.md:65` | 702.6-702.6b | 326 | 702.6 not-impl | no kill | claim now `gx partial` (702.6e unbuilt); 702.6 cited by the equip scenario, own row |
| 25 | `701-moving-cards.md:53` | 701.17-701.17d | 301 | 701.17 partial, 701.17a partial | release only | kept: proven with the release linked |
| 26 | `702-a-zone-permissions.md:70` | 702.29-702.29b | 286 | 702.29 not-impl | no kill | claim now `gx partial` (702.29f unproven); 702.29 cited by the cycling scenario, own row |
| 27 | `702-a-zone-permissions.md:72` | 702.29e | 286 | 702.29e not-impl | release only | kept: proven with the release linked |
| 28 | `701-moving-cards.md:47` | 701.6-701.6b | 279 | 701.6 partial, 701.6b partial | shared mutant | fixed: own rows for 701.6, 701.6b |
| 29 | `702-a-evasion.md:69` | 702.17-702.17a | 272 | 702.17 partial | shared mutant | fixed: own row |
| 30 | `702-a-combat-damage.md:58` | 702.7-702.7a | 216 | 702.7 partial | shared mutant | fixed: own row |
| 31 | `702-a-combat-damage.md:59` | 702.7b-702.7c | 216 | 702.7b partial | shared mutant | fixed: own row for 702.7b |
| 32 | `702-a-combat-damage.md:61` | 702.15-702.15a | 193 | 702.15 partial | shared mutant | fixed: own row |
| 33 | `702-a-evasion.md:54` | 702.3-702.3a | 182 | 702.3 partial | shared mutant | fixed: own row |
| 34 | `107-108-numbers-cards.md:26` | 107.3f | 174 | 107.3f not-impl | release only | kept: proven with the release linked |
| 35 | `702-b-statics.md:59` | 702.111 | 171 | 702.111 partial | subrule open | fixed: own row |
| 36 | `702-b-statics.md:60` | 702.111a-702.111b | 171 | 702.111a partial | shared mutant | fixed: own row for 702.111a |
| 37 | `702-a-combat-damage.md:49` | 702.2-702.2a | 171 | 702.2 partial | shared mutant | fixed: own row |
| 38 | `702-a-combat-damage.md:51` | 702.2c | 171 | 702.2c partial | shared mutant | fixed: own row for 702.2c |
| 39 | `702-a-static.md:68` | 702.16-702.16a | 155 | 702.16 partial | shared mutant | claim now `gx partial` (702.16f, 702.16g, 702.16i partial; 702.16k, 702.16n, 702.16p unbuilt) |
| 40 | `702-a-static.md:70` | 702.16c-702.16d | 155 | 702.16c partial | shared mutant | fixed: own row for 702.16c |
| 41 | `702-a-static.md:72` | 702.16f | 155 | 702.16f partial | shared mutant | fixed: own row |
| 42 | `702-a-costs.md:59` | 702.33-702.33c | 137 | 702.33 partial | subrule open | fixed: follows once 702.33e has its own row |
| 43 | `702-a-costs.md:60` | 702.33d-702.33g | 137 | 702.33e partial | shared mutant | fixed: own row for 702.33e |
| 44 | `712-714-double-faced.md:39` | 712.7 | 119 | 712.7 partial | shared mutant | fixed: own row |
| 45 | `702-a-evasion.md:66` | 702.14-702.14b | 104 | 702.14 partial, 702.14b partial | shared mutant | fixed: own row |
| 46 | `702-a-evasion.md:67` | 702.14c-702.14d | 104 | 702.14d partial | shared mutant | fixed: own row for 702.14d |
| 47 | `701-choices-and-faces.md:32` | 701.27-701.27g, 701.27j | 85 | 701.27 partial, 701.27a partial, 701.27c partial | shared mutant | claim now `gx partial` (701.27i unbuilt); own rows for 701.27a, 701.27c |
| 48 | `701-moving-cards.md:52` | 701.16-701.16a | 82 | 701.16 partial, 701.16a not-impl | no kill | fixed: own row |
| 49 | `702-a-costs.md:68` | 702.51-702.51b | 77 | 702.51 not-impl | no kill | claim now `gx partial` (702.51c unbuilt) |
| 50 | `702-a-combat-damage.md:54` | 702.4-702.4a | 71 | 702.4 partial | shared mutant | fixed: own row |
| 51 | `702-b-triggers.md:81` | 702.108a | 63 | 702.108a not-impl | release only |  |
| 52 | `702-b-triggers.md:82` | 702.108b | 63 | 702.108b not-impl | release only |  |
| 53 | `707-copying.md:23` | 707.4 | 60 | 707.4 not-impl | release only |  |
| 54 | `702-a-static.md:63` | 702.11-702.11a | 60 | 702.11 partial | shared mutant | fixed: own row |
| 55 | `702-a-static.md:66` | 702.11f-702.11h | 60 | 702.11f partial | shared mutant | fixed: own row for 702.11f |
| 56 | `702-a-zone-permissions.md:90` | 702.84-702.84a | 46 | 702.84 partial, 702.84a partial | release only |  |
| 57 | `701-counters-and-marks.md:58` | 701.47-701.47a | 45 | 701.47 partial | subrule open | claim now `gx partial` (701.47b to 701.47d open) |
| 58 | `702-a-zone-permissions.md:75` | 702.35-702.35c | 45 | 702.35 not-impl, 702.35a not-impl, 702.35b not-impl, 702.35c not-impl | release only |  |
| 59 | `702-a-triggered.md:75` | 702.30-702.30b | 44 | 702.30 partial, 702.30a partial | shared mutant | fixed: own row for 702.30a |
| 60 | `702-a-zone-permissions.md:81` | 702.62-702.62b | 35 | 702.62 not-impl, 702.62a not-impl, 702.62b not-impl | release only |  |
| 61 | `702-a-zone-permissions.md:83` | 702.62d | 35 | 702.62d not-impl | release only |  |
| 62 | `701-information.md:47` | 701.44-701.44a | 34 | 701.44 partial | subrule open | claim now `gx partial` (701.44b, 701.44d unbuilt) |
| 63 | `701-information.md:49` | 701.44c | 34 | 701.44c not-impl | release only |  |
| 64 | `702-a-evasion.md:75` | 702.28-702.28a | 30 | 702.28 partial, 702.28a partial | shared mutant | fixed: own row for 702.28a |
| 65 | `702-b-multiplayer.md:45` | 702.124a | 29 | 702.124a not-impl | release only |  |
| 66 | `702-b-multiplayer.md:46` | 702.124b | 29 | 702.124b not-impl | release only |  |
| 67 | `702-b-multiplayer.md:47` | 702.124c | 29 | 702.124c not-impl | release only |  |
| 68 | `702-b-multiplayer.md:49` | 702.124f | 29 | 702.124f not-impl | no kill | fixed: own scoped row |
| 69 | `702-b-multiplayer.md:51` | 702.124h | 29 | 702.124h not-impl | no kill | fixed: own scoped row |
| 70 | `702-b-multiplayer.md:52` | 702.124i | 29 | 702.124i not-impl | release only |  |
| 71 | `702-b-multiplayer.md:54` | 702.124k | 29 | 702.124k not-impl | release only |  |
| 72 | `702-b-zones.md:81` | 702.143a-702.143b | 28 | 702.143a not-impl, 702.143b not-impl | no kill | fixed: own scoped row for 702.143b |
| 73 | `702-b-state.md:100` | 702.179a | 28 | 702.179a not-impl | release only |  |
| 74 | `702-b-state.md:101` | 702.179b-702.179c | 28 | 702.179b not-impl, 702.179c not-impl | no kill | fixed: own scoped rows for 702.179b, 702.179c |
| 75 | `702-b-state.md:102` | 702.179d | 28 | 702.179d not-impl | no kill |  |
| 76 | `702-b-state.md:103` | 702.179e-702.179f | 28 | 702.179e not-impl, 702.179f not-impl | no kill |  |
| 77 | `702-b-state.md:99` | 702.179 | 28 | 702.179 not-impl | no kill |  |
| 78 | `702-a-evasion.md:81` | 702.36-702.36a | 28 | 702.36 partial, 702.36a partial | shared mutant |  |
| 79 | `702-a-triggered.md:93` | 702.83-702.83b | 28 | 702.83 partial, 702.83a partial | shared mutant |  |
| 80 | `702-b-state.md:96` | 702.178 | 28 | 702.178 not-impl | no kill |  |
| 81 | `702-b-state.md:97` | 702.178a | 28 | 702.178a not-impl | no kill |  |
| 82 | `702-b-state.md:98` | 702.178b | 28 | 702.178b not-impl | no kill |  |
| 83 | `701-counters-and-marks.md:67` | 701.69-701.69a | 27 | 701.69 partial, 701.69a partial | shared mutant |  |
| 84 | `702-a-triggered.md:72` | 702.24-702.24a | 26 | 702.24 not-impl, 702.24a not-impl | no kill |  |
| 85 | `702-a-costs.md:57` | 702.27 | 26 | 702.27 not-impl | release only |  |
| 86 | `702-a-costs.md:58` | 702.27a | 26 | 702.27a not-impl | release only |  |
| 87 | `702-a-triggered.md:94` | 702.85-702.85a | 26 | 702.85 not-impl, 702.85a not-impl | no kill |  |
| 88 | `702-a-costs.md:73` | 702.74-702.74a | 25 | 702.74 not-impl, 702.74a not-impl | release only |  |
| 89 | `702-a-static.md:76` | 702.18-702.18b | 24 | 702.18 partial | shared mutant |  |
| 90 | `702-a-zone-permissions.md:92` | 702.88-702.88b | 24 | 702.88 not-impl, 702.88a not-impl, 702.88b not-impl | release only |  |
| 91 | `702-a-evasion.md:78` | 702.31-702.31a | 23 | 702.31 partial, 702.31a partial | shared mutant |  |
| 92 | `702-a-triggered.md:74` | 702.25-702.25b | 22 | 702.25 partial, 702.25a partial | shared mutant |  |
| 93 | `702-b-zones.md:98` | 702.185a | 21 | 702.185a not-impl | release only |  |
| 94 | `702-b-zones.md:99` | 702.185b | 21 | 702.185b not-impl | no kill |  |
| 95 | `702-b-zones.md:89` | 702.170a-702.170b | 20 | 702.170a not-impl, 702.170b not-impl | no kill |  |
| 96 | `702-b-zones.md:91` | 702.170d | 20 | 702.170d not-impl | release only |  |
| 97 | `702-a-triggered.md:92` | 702.79-702.79a | 20 | 702.79 not-impl, 702.79a not-impl | release only |  |
| 98 | `702-a-triggered.md:100` | 702.93-702.93a | 19 | 702.93 not-impl, 702.93a not-impl | release only |  |
| 99 | `702-b-costs.md:82` | 702.109 | 19 | 702.109 not-impl | release only |  |
| 100 | `702-b-costs.md:83` | 702.109a | 19 | 702.109a not-impl | release only |  |
| 101 | `702-a-costs.md:72` | 702.66-702.66c | 18 | 702.66 partial, 702.66a partial | shared mutant |  |
| 102 | `702-a-triggered.md:99` | 702.92-702.92a | 17 | 702.92 not-impl, 702.92a not-impl | no kill |  |
| 103 | `300-310-card-types.md:165` | 310.9a | 15 | 310.9a partial | shared mutant |  |
| 104 | `702-b-triggers.md:121` | 702.165a | 15 | 702.165a not-impl | release only |  |
| 105 | `702-b-triggers.md:123` | 702.165d | 15 | 702.165d not-impl | release only |  |
| 106 | `702-a-evasion.md:63` | 702.13-702.13a | 15 | 702.13 partial | shared mutant |  |
| 107 | `702-b-triggers.md:100` | 702.123a | 15 | 702.123a not-impl | release only |  |
| 108 | `702-b-triggers.md:101` | 702.123b | 15 | 702.123b partial | shared mutant |  |
| 109 | `702-b-triggers.md:70` | 702.100a | 13 | 702.100a not-impl | release only |  |
| 110 | `702-a-static.md:89` | 702.61-702.61c | 13 | 702.61 partial, 702.61a partial, 702.61b partial, 702.61c partial | shared mutant |  |
| 111 | `702-b-activated.md:77` | 702.142 | 13 | 702.142 not-impl | no kill |  |
| 112 | `702-b-activated.md:78` | 702.142a | 13 | 702.142a not-impl | no kill |  |
| 113 | `702-a-zone-permissions.md:95` | 702.97-702.97a | 13 | 702.97 not-impl, 702.97a not-impl | release only |  |
| 114 | `702-b-costs.md:128` | 702.174a-702.174b | 12 | 702.174a partial | shared mutant |  |
| 115 | `702-b-costs.md:130` | 702.174d | 12 | 702.174d not-impl | release only |  |
| 116 | `702-b-costs.md:131` | 702.174e | 12 | 702.174e not-impl | release only |  |
| 117 | `702-b-costs.md:132` | 702.174f | 12 | 702.174f not-impl | release only |  |
| 118 | `702-b-costs.md:134` | 702.174h | 12 | 702.174h not-impl | release only |  |
| 119 | `702-b-costs.md:136` | 702.174j | 12 | 702.174j partial | shared mutant |  |
| 120 | `702-b-costs.md:137` | 702.174k, 702.174m | 12 | 702.174k partial | shared mutant |  |
| 121 | `702-b-triggers.md:106` | 702.134a | 12 | 702.134a not-impl | release only |  |
| 122 | `702-b-triggers.md:126` | 702.182 | 12 | 702.182 not-impl | no kill |  |
| 123 | `702-b-triggers.md:127` | 702.182a | 12 | 702.182a not-impl | no kill |  |
| 124 | `702-a-zone-permissions.md:89` | 702.81-702.81a | 12 | 702.81 not-impl, 702.81a not-impl | no kill |  |
| 125 | `701-counters-and-marks.md:53` | 701.41-701.41a | 11 | 701.41 partial, 701.41a partial | shared mutant |  |
| 126 | `702-b-costs.md:102` | 702.137 | 11 | 702.137 not-impl | release only |  |
| 127 | `702-b-costs.md:103` | 702.137a | 11 | 702.137a not-impl | release only |  |
| 128 | `702-b-faces.md:72` | 702.160 | 10 | 702.160 partial | subrule open |  |
| 129 | `702-b-faces.md:73` | 702.160a | 10 | 702.160a partial | shared mutant |  |
| 130 | `702-b-costs.md:110` | 702.152a | 10 | 702.152a not-impl | release only |  |
| 131 | `702-b-statics.md:64` | 702.118 | 10 | 702.118 partial | subrule open |  |
| 132 | `702-b-statics.md:65` | 702.118a-702.118b | 10 | 702.118a partial | shared mutant |  |
| 133 | `702-a-triggered.md:98` | 702.91-702.91b | 10 | 702.91 partial, 702.91a not-impl, 702.91b partial | no kill |  |
| 134 | `702-a-triggered.md:97` | 702.86-702.86b | 10 | 702.86 partial, 702.86a partial | release only |  |
| 135 | `702-b-activated.md:70` | 702.107 | 9 | 702.107 partial | subrule open |  |
| 136 | `702-b-activated.md:71` | 702.107a | 9 | 702.107a partial | shared mutant |  |
| 137 | `702-a-zone-permissions.md:88` | 702.77-702.77b | 9 | 702.77 partial, 702.77a not-impl, 702.77b partial | no kill |  |
| 138 | `702-b-triggers.md:118` | 702.163 | 8 | 702.163 not-impl | no kill |  |
| 139 | `702-b-triggers.md:119` | 702.163a | 8 | 702.163a not-impl | no kill |  |
| 140 | `702-b-costs.md:125` | 702.173 | 8 | 702.173 not-impl | release only |  |
| 141 | `702-b-costs.md:126` | 702.173a | 8 | 702.173a not-impl | release only |  |
| 142 | `702-b-triggers.md:110` | 702.135a | 8 | 702.135a not-impl | release only |  |
| 143 | `702-b-triggers.md:111` | 702.135b | 8 | 702.135b partial | shared mutant |  |
| 144 | `702-b-triggers.md:78` | 702.105a | 7 | 702.105a not-impl | release only |  |
| 145 | `702-a-static.md:78` | 702.26-702.26a | 6 | 702.26 partial, 702.26a partial | shared mutant |  |
| 146 | `702-b-costs.md:92` | 702.120 | 5 | 702.120 partial | subrule open |  |
| 147 | `702-b-costs.md:93` | 702.120a | 5 | 702.120a partial | shared mutant |  |
| 148 | `701-counters-and-marks.md:52` | 701.39-701.39a | 1 | 701.39 partial, 701.39a partial | shared mutant |  |
| 149 | `702-a-zone-permissions.md:85` | 702.67-702.67b | 1 | 702.67 partial | subrule open |  |
| 150 | `701-counters-and-marks.md:44` | 701.12-701.12c | 0 | 701.12 partial, 701.12c partial | shared mutant |  |
| 151 | `701-counters-and-marks.md:60` | 701.54-701.54e | 0 | 701.54 partial, 701.54a partial | shared mutant |  |
| 152 | `701-counters-and-marks.md:54` | 701.43-701.43a | 0 | 701.43 partial, 701.43a partial | shared mutant |  |
| 153 | `701-moving-cards.md:59` | 701.53-701.53b | 0 | 701.53 partial, 701.53a partial | shared mutant |  |
| 154 | `701-choices-and-faces.md:51` | 701.62-701.62b | 0 | 701.62 partial, 701.62a partial | shared mutant |  |
| 155 | `702-b-state.md:68` | 702.131 | 0 | 702.131 partial | subrule open |  |
| 156 | `702-b-state.md:69` | 702.131a | 0 | 702.131a partial | shared mutant |  |
| 157 | `701-counters-and-marks.md:57` | 701.46-701.46a | 0 | 701.46 partial, 701.46a partial | shared mutant |  |
| 158 | `702-b-costs.md:115` | 702.157 | 0 | 702.157 not-impl | no kill |  |
| 159 | `702-b-costs.md:116` | 702.157a | 0 | 702.157a not-impl | release only |  |
| 160 | `701-choices-and-faces.md:35` | 701.28-701.28h | 0 | 701.28 partial, 701.28a partial, 701.28c partial | shared mutant |  |
| 161 | `701-choices-and-faces.md:50` | 701.58a | 0 | 701.58a partial | shared mutant |  |
| 162 | `702-b-triggers.md:90` | 702.115 | 0 | 702.115 partial | subrule open |  |
| 163 | `702-b-triggers.md:91` | 702.115a | 0 | 702.115a partial | shared mutant |  |
| 164 | `100-105-general.md:42` | 100.1-100.1b | 0 | 100.1 partial, 100.1a partial, 100.1b partial | shared mutant |  |
| 165 | `113-abilities.md:42` | 113.1b | 0 | 113.1b not-impl | release only |  |
| 166 | `113-abilities.md:57` | 113.6a | 0 | 113.6a not-impl | release only |  |
| 167 | `113-abilities.md:58` | 113.6b | 0 | 113.6b not-impl | release only |  |
| 168 | `113-abilities.md:60` | 113.6d | 0 | 113.6d not-impl | release only |  |
| 169 | `113-abilities.md:66` | 113.6j | 0 | 113.6j not-impl | release only |  |
| 170 | `113-abilities.md:68` | 113.6m | 0 | 113.6m not-impl | release only |  |
| 171 | `113-abilities.md:75` | 113.10 | 0 | 113.10 partial | subrule open |  |
| 172 | `113-abilities.md:76` | 113.10a | 0 | 113.10a not-impl | release only |  |
| 173 | `113-abilities.md:77` | 113.10b | 0 | 113.10b partial | shared mutant |  |
| 174 | `113-abilities.md:78` | 113.10c | 0 | 113.10c partial | shared mutant |  |
| 175 | `113-abilities.md:80` | 113.12 | 0 | 113.12 not-impl | release only |  |
| 176 | `116-117-special-actions-priority.md:45` | 116.2f | 0 | 116.2f not-impl | no kill |  |
| 177 | `116-117-special-actions-priority.md:47` | 116.2h | 0 | 116.2h not-impl | no kill |  |
| 178 | `116-117-special-actions-priority.md:50` | 116.2k | 0 | 116.2k not-impl | no kill |  |
| 179 | `118-costs.md:70` | 118.10 | 0 | 118.10 not-impl | release only |  |
| 180 | `200-213-parts-of-a-card.md:102` | 205.3e | 0 | 205.3e not-impl | release only |  |
| 181 | `200-213-parts-of-a-card.md:72` | 202.2d | 0 | 202.2d not-impl | release only |  |
| 182 | `200-213-parts-of-a-card.md:81` | 202.3f | 0 | 202.3f not-impl | release only |  |
| 183 | `200-213-parts-of-a-card.md:82` | 202.3g | 0 | 202.3g not-impl | release only |  |
| 184 | `400-408-zones.md:29` | 400.7b | 0 | 400.7b not-impl | release only |  |
| 185 | `400-408-zones.md:32` | 400.7e | 0 | 400.7e not-impl | release only |  |
| 186 | `400-408-zones.md:34` | 400.7g | 0 | 400.7g not-impl | release only |  |
| 187 | `400-408-zones.md:53` | 401.7 | 0 | 401.7 not-impl | release only |  |
| 188 | `507-508-declare-attackers.md:70` | 508.5 | 0 | 508.5 partial | subrule open |  |
| 189 | `507-508-declare-attackers.md:71` | 508.5a | 0 | 508.5a partial | shared mutant |  |
| 190 | `507-508-declare-attackers.md:72` | 508.6 | 0 | 508.6 partial | shared mutant |  |
| 191 | `600-601-casting.md:45` | 601.3c | 0 | 601.3c not-impl | release only |  |
| 192 | `600-601-casting.md:49` | 601.4 | 0 | 601.4 partial | shared mutant |  |
| 193 | `604-static-abilities.md:19` | 604.3 | 0 | 604.3 partial | release only |  |
| 194 | `604-static-abilities.md:24` | 604.7 | 0 | 604.7 partial | shared mutant |  |
| 195 | `609-610-effects.md:47` | 609.7c | 0 | 609.7c partial | shared mutant |  |
| 196 | `613-layers.md:40` | 613.7b | 0 | 613.7b partial | shared mutant |  |
| 197 | `613-layers.md:42` | 613.7d | 0 | 613.7d partial | shared mutant |  |
| 198 | `613-layers.md:52` | 613.8 | 0 | 613.8 partial | shared mutant |  |
| 199 | `613-layers.md:54` | 613.8b | 0 | 613.8b partial | shared mutant |  |
| 200 | `701-moving-cards.md:45` | 701.2-701.2a | 0 | 701.2 partial, 701.2a partial | shared mutant |  |
| 201 | `701-moving-cards.md:46` | 701.5-701.5b | 0 | 701.5 partial, 701.5a partial, 701.5b partial | shared mutant |  |
| 202 | `701-moving-cards.md:54` | 701.18-701.18e | 0 | 701.18 partial, 701.18b partial | shared mutant |  |
| 203 | `702-a-triggered.md:89` | 702.70-702.70b | 0 | 702.70 partial, 702.70a partial | shared mutant |  |
| 204 | `703-704-turn-and-state-based-actions.md:29` | 703.4c | 0 | 703.4c partial | shared mutant |  |
| 205 | `703-704-turn-and-state-based-actions.md:70` | 704.5x | 0 | 704.5x partial | shared mutant |  |
| 206 | `705-706-coins-and-dice.md:47` | 706.3a | 0 | 706.3a partial | shared mutant |  |
| 207 | `733-734-shortcuts-illegal-actions.md:63` | 734.2 | 0 | 734.2 partial | shared mutant |  |
| 208 | `800-905-not-implemented.md:51` | 806.2 | 0 | 806.2 partial | subrule open |  |
| 209 | `903-commander.md:42` | 903.2 | 0 | 903.2 partial | shared mutant |  |
| 210 | `903-commander.md:48` | 903.3e | 0 | 903.3e not-impl | release only |  |
| 211 | `903-commander.md:49` | 903.4 | 0 | 903.4 partial | release only |  |
| 212 | `903-commander.md:52` | 903.4c | 0 | 903.4c not-impl | release only |  |
| 213 | `903-commander.md:53` | 903.4d | 0 | 903.4d not-impl | release only |  |
| 214 | `903-commander.md:54` | 903.4e | 0 | 903.4e not-impl | release only |  |

## Wrong claims that hide a missing rule

- `702-a-static.md` 702.5-702.5b: the row said `gx follows`, but 702.5d (a player Aura with enchant player targets and attaches only to players) is unbuilt, so 702.5 cannot read follows. It now says `gx partial`; 702.5d is the missing rule.

- `701-choices-and-faces.md` 701.27-701.27g, 701.27j: the row said `gx follows`, but 701.27i ("as this transforms" abilities) is not implemented. It now says `gx partial`.
- `701-counters-and-marks.md` 701.47-701.47a, `701-information.md` 701.44-701.44a and `702-a-costs.md` 702.51-702.51b: each said `gx follows` while a sibling subrule is open (701.47b to 701.47d, 701.44b and 701.44d, 702.51c). Each now says `gx partial`.

## Not changed

Rows 2, 3 and 11 (603.1b, 603.3c, 111.4) are proven by real-Oracle scenarios whose mutants lower card text (`gx-front::lower`), which a hand-written card cannot reach. They read follows with the release linked and stay `follows`; without it the run counts them dry.

## PR 4 (rows 61 onwards, re-measured at `ab2385dee`)

With the release linked the class held 39 rows at `ab2385dee` (the mutant lists had moved since the report). This pull request leaves 7:

- own mutant rows (the existing wrong engine of the sibling, one id each): 116.2f, 116.2h, 116.2k, 601.4, 604.7, 613.8, 613.8b, 701.39a, 701.41a, 701.46a, 723.2a, 702.61c, 702.92a, 702.142, 702.174j, 702.178, 702.178a, 702.179f, 702.185b, 702.170b, 702.138c, 732.2, 732.2b, 732.2c;
- group titles that no scenario cited (cite added, own mutant row): 701.35, 701.48, 701.61, 701.70, 702.87, 711.2, 715.2;
- claim now `gx partial` (a sibling subrule is unbuilt or has no scenario): 700.8 (700.8d), 701.12 (701.12d to 701.12h), 702.26 (702.26n), 702.85 (702.85b), 702.125 (702.125c), 702.138 (702.138d), 702.142 (702.142b), 702.157 (702.157b), 702.175 (702.175b).

Still open (7): 122.4, 309.6, 614.1b, 614.17, 700.3c, 700.3d, 702.145a: each passes but no mutant fails the scenario on an expectation.

## PR 5 (the last 12 rows, re-measured at `2e36eca50`)

With the release linked the class held 12 rows at `2e36eca50` (the earlier pull requests, with the mutant lists that moved since, took the rest); this pull request leaves 0 (`gx-ledger --out`, `gx_claims.py --ledger`, release `faces-oracle-20261126100203-s240-g0.22.0-r4`). No other class rose (`untailed-open` 17 before and after).

- own mutant rows (an existing wrong engine, one id each): 100.1 (re-measured: it read dry only because the run's file was clobbered), 122.4, 309.6, 508.1e, 614.1b, 614.17, 702.145a; 702.47, 702.47b, 702.47d, 612.10 and 601.2f (splice, one row per id); 702.52 and 702.52b (dredge);
- scenario cites that named a rule the scenario does not exercise, dropped: 702.47b, 702.47c, 702.47d and 702.47e from the four splice-cost-leg scenarios (they prove 702.47a and 601.2h); 702.47 added to the arcane-splice scenario;
- claim now `gx partial`: 700.3c, 700.3d (a scenario each, no mutant fails either on the rule), 702.47 (702.47c and 702.47e have no scenario).

Left: a mutant for 700.3c (needs a wrong compile in `gx-compile::routine::pile`; 700.3d has `PileNeedsAnObject`), and a scenario each for 702.47c and 702.47e.
