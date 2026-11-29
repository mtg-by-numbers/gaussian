# Number audit, 2026-11-29

Every quantitative claim on the benchmark pages and in articles 00 to 09, checked against the bench
baseline re-measured with the optimised release profile. Numbers from: gaussian commit `4798005593`,
release profile (fat link-time optimisation, one codegen unit); gorge and dirac at gorge commit
`28d54c578e`, default optimised Go build (go1.26.3, `-trimpath`, no `-gcflags`, no `-race`).

How each number is now kept:

| Kind | Kept by | Check |
|---|---|---|
| bench pages ([results](results.md), [comparison](compare.md), [search sim](search-sim.md)) | `tools/bench/page.py` from the three JSON files | `page.py --check` |
| [article 09](../blog/09-search-copy-undo-playout.md) | `tools/bench/article_charts.py`, into `<!-- gen:... -->` blocks and `docs/blog/img/09-*.svg` | `article_charts.py --check`, run by `page.py --check` |
| a typed "`bench` N" on a hand-written page | the author | `page.py --check` fails unless N is the baseline's figure or the line names its older commit |
| the search sim's JSON | `tools/bench/search_sim.py assemble` from raw outputs | its docstring lists each input and its command |

## Re-measured

| Measurement | Before | Now | Why re-measured |
|---|---|---|---|
| search sim, gaussian rows (6 cells x 2 counters) | unoptimised build at the search-sim branch | the baseline's `search_sim_*` rows (commit `4798005593`, release profile) | older build |
| search sim, automatic payment (12 cells) | not run | `search_sim_d{0,8,32}_{mark,fork}_autopay`, both counters | the engine now has `Options { autopay }`; the benches are registered |
| `real_game_autopay` | not registered | 31,182 Callgrind, 28,640 perf per posed decision | registered in `suite.rs` |
| search sim stage tables (D = 8) | older build | re-taken: gaussian mark, fork and mark with automatic payment; dirac's kept (same commit, same optimised binary) | older build |
| search sim sameness hashes | older build | re-taken for both payments; unchanged hashes | confirm |
| random games, gaussian | 82,573,665 per game, perf | 45,517,085 perf, 48,941,361 Callgrind | older build |
| random games, dirac | 12,096,874 and 14,757,391 per game, from 4 games | 11,833,116 and 14,701,422, from 40 games | inputs not on disk; 4 games are inside the driver's setup spread |
| reference `real_game`, dirac | 12,060,667 per game | 12,461,146 (every decision posed); 12,438,776 with default elision (new row) | did not reproduce; differenced over 40 games now |
| reference `search`, dirac, both roots | default elision | every decision posed: 804,365 and 132,300 | decision elision rule; elision changes them by under 0.5% |
| reference `real_game` and `fork`, gorge | 137,729,548 and 390,470 | kept; re-taken at +0.03% and +0.04% | provenance check |
| every other reference row | as recorded | kept; build settings read from each driver binary, commit recorded per row | provenance confirmed |

## Changed by more than 10%

| Page | Claim | Old | New |
|---|---|---:|---:|
| search sim | gaussian mark, D = 0 / 8 / 32, Callgrind | 194,494 / 607,070 / 2,219,647 | 118,979 / 367,375 / 1,279,922 |
| search sim | gaussian fork, D = 0 / 8 / 32, Callgrind | 241,504 / 603,572 / 1,976,356 | 182,109 / 396,339 / 1,127,645 |
| search sim | gaussian mark, D = 0 / 8 / 32, perf | 165,682 / 546,650 / 2,015,835 | 103,338 / 334,265 / 1,191,477 |
| search sim | gaussian fork, D = 0 / 8 / 32, perf | 128,057 / 461,481 / 1,696,512 | 80,520 / 278,714 / 962,502 |
| search sim | gaussian mark per rollout decision, D = 8 / 32, Callgrind | 51,572 / 63,689 | 31,050 / 36,510 |
| search sim | stage totals at D = 8, gaussian mark / fork | 607,068 / 603,600 | 367,374 / 396,386 |
| search sim | random game, gaussian, perf per game | 82,573,665 | 45,517,085 |
| search sim | payment's share of a D = 8 mark sim | 15.0% (estimate) | 1.2% (measured, automatic against explicit) |
| comparison | one search sim at D = 8, gaussian | 607,070 (5.6x dirac) | 367,375 (3.4x dirac) |
| article 09 | `legal` | 4,553 | 4,034 |
| article 09 | `real_game` per posed decision | 37,867 | 28,918 |
| article 09 | apply alone (`search_fork` - `fork`) | 12,931 | 9,570 |
| article 09 | undo's fixed price R | 24,710 | 29,923 |
| article 09 | `undo_16` per event | 1,055 | 926 |
| article 09 | replay beats a blob round trip under | 80 decisions | 98 decisions |
| article 09 | `derive_full` | 405,310 | 338,929 |
| article 09 | one search sim at D = 8, gaussian by undo | 415,522 (estimate) | 367,375 (measured) |
| article 09 | one search sim at D = 8, gaussian by fork | 441,607 (estimate) | 396,339 (measured) |
| article 09 | gaussian per game | 39.9M | 30.45M |
| article 09 | gaussian per game against dirac / gorge | 3.3x / 0.29x | 2.4x / 0.22x |
| article 09 | budget, gaussian by undo, games per core-hour | 1,520 to 4,560 | 1,721 to 5,163 |
| article 09 | budget, gaussian by fork, games per core-hour | 1,430 to 4,290 | 1,596 to 4,787 |
| article 09 | runout's mark-buffer need | about 105,000 B (at an assumed 100 B per decision) | about 216,000 B (at the measured 220 B per common decision) |
| article 09 | crossover depth, Callgrind | 8.3 to 12.2 (model) | about 12 (measured) |
| article 09 | undo's saving at D = 0 | 55% (estimate) | 35% by Callgrind; fork 22% cheaper by the hardware counter |

## Every claim, page by page

| Page | Line | Number | Source | Current value | Action |
|---|---|---|---|---|---|
| [results](results.md) | all | every bench row, spread, misses, sizes, history | `bench-baseline.json` | as the JSON | regenerated; commit and build line added |
| [comparison](compare.md) | all | engine table, method rows, M8 rows | `bench-baseline.json`, `bench-reference.json`, `bench-search-sim.json` | as the JSON | regenerated; commit and build line; the search-sim row now picks explicit payment; elided counts beside the M8 rows |
| [search sim](search-sim.md) | all | definition, game, roots, results, sameness, stages, payment, random | `bench-search-sim.json` | as the JSON | re-measured and regenerated; autopay column filled; elided column added |
| [benchmarks](README.md) | 14 to 34 | 1 to 3 instructions per cycle, 3 GHz, 0.1 to 0.35 ms per million | rule of thumb | unchanged | kept (labelled a rule of thumb) |
| [benchmarks](README.md) | bench table | n per bench, seats | `suite.rs`, `run.py` | unchanged | autopay benches added |
| [glossary](../glossary.md) | dirac row | 1,014,846 at four seats | an older dirac run | not current | removed; points to the comparison page |
| [14](../hld/14-speed-alloc.md) | 7 | 1,014,846 and 67,848 | older dirac runs | labelled historical in place | kept |
| [14](../hld/14-speed-alloc.md) | 210, 211 | 221,992 B whole copy; about 153,000 live | `sizes` in the baseline; design estimate | 221,992 | kept |
| [14](../hld/14-speed-alloc.md) | 221 | 45,496 / 16 = 2,843; 90,616 / 16 = 5,663 | 03's mark buffer sizes | unchanged | kept (design sizes) |
| [00 series map](../blog/00-series-map.md) | 189 | none | | | article 09's chart list updated (measured depth charts) |
| [01 gorge lessons](../blog/01-gorge-lessons.md) | 135 | 1,014,846 | an older dirac run | labelled as from an older commit | kept |
| [01 gorge lessons](../blog/01-gorge-lessons.md) | 114 to 121 | 1,600 B, 42,576 B, chart bars | 01's reference table at the article's pin | unchanged | kept (pinned links) |
| [05 one door](../blog/05-one-door.md) | 43 to 50 | 63,616; 108,544; 172,032; 122,496; 244,032 B | 01's ledger and `layout_store.rs` at the pin; current sizes | 122,496 and 244,032 match `sizes` | kept |
| [05 one door](../blog/05-one-door.md) | 59 to 68 | region sizes at the pin | `STORE_ROWS` at the pin | at the pin | kept (labelled "at the pin") |
| [02](../blog/02-oracle-text-to-bytes.md), [03](../blog/03-what-it-lowers-to.md), [04](../blog/04-effects-are-routines.md), [06](../blog/06-frames.md) | | byte sizes, op counts | design docs at the pin | not bench numbers | kept |
| [07](../blog/07-proving-the-rules.md), [08](../blog/08-building-with-agents.md) | 41, 151, 169 | budget 10,000; 165 baseline items | ratchet and runner at the pin | not bench numbers | kept |
| [article 09](../blog/09-search-copy-undo-playout.md) | 15 | commit and build | the three JSON files | `4798005593`, release profile | generated (new) |
| article 09 | 49 | `legal`, `transition`, `real_game`, `search_mark`, `fork` | baseline | 4,034; 14,756; 28,918; 39,493; 100,800 | generated (was typed at `9a06f75a55`) |
| article 09 | 89 | store, `derived`, copy table, ratios | baseline `sizes`, `fork`; reference `fork` rows | 122,496 / 99,496 B; 100,800 / 8,342; 4,590 / 1,031; 390,470 / 309,199; 5.2x, 22x, 8x | generated |
| article 09 | 125 | undo table | baseline; search sim mark bytes | see the page | generated; mark-buffer bytes per decision filled (was to be measured) |
| article 09 | 146 | buffer reach | search sim | about 207 common decisions | generated (was to be measured) |
| article 09 | 170 | blob, `real_game`, replay limit | baseline | 2,823,850; 28,918; 98 | generated |
| article 09 | 186 | crossover by depth | search sim rows, both counters, both engines | see the page | re-done from the measured search sim (was a model with pass-only e and an older u) |
| article 09 | 202 | which child wins | search sim | measured | generated |
| article 09 | 240 | redeal costs | baseline `derive_*`, `fork`; D = 8 sim | 5,129; 338,929; 367,375 | generated |
| article 09 | 270 | runout table | baseline `real_game`; search-sim game counts; reference `real_game` rows | see the page | regenerated; elided count beside the elided row; per decision over posed + elided |
| article 09 | 280, 294 | elision share, kinds, ratios | the same | see the page | generated |
| article 09 | 315, 324 | budget inputs and table | search sim at D = 8, both counters; game totals | see the page | re-done: measured per-sim cost, the same 170 searched moves (common decisions with two or more actions, counted on both engines); gorge left out (no search sim) |
| article 09 | 343, 347 | levers | as above | see the page | generated |
| article 09 | 365 | where gaussian stands | baseline, reference, search sim | see the page | generated |
| article 09 | Glossary additions | | | | replaced by a link to the [glossary](../glossary.md#speed-and-allocation), which gained decision elision, redeal and runout |
| [roadmap](../roadmap.json) | 30 | 14,756 instr. per decision | baseline `transition@4` | 14,756 | kept (matches) |
| [reports](../reports/README.md) | | dated records | their own commits | | untouched: the performance review already points to the bench pages for current numbers |

## Not re-measured, and why

| What | Why |
|---|---|
| gorge on the search sim | no gorge search-sim driver (its copy is a pointer-graph clone); article 09 leaves gorge out of the budget |
| dirac search-sim rows | kept: the same gorge commit and the same optimised driver binary (build settings read from it); only gaussian's side changed |
| dirac's gate rows, pass-only rows, cast rows; gorge's pass, cast, clone and search rows | kept: commit and build confirmed from the binaries, and spot re-takes of the search and fork rows reproduce within 0.5% |
| the history rows of earlier baselines | they are dated records of their own commits |
| events per real-card decision, the undo tax split | no longer needed: the crossover is measured directly by the search sim |
