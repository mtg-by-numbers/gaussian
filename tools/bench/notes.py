"""Hand-written method and audit text for docs/bench/methods.md (tools/bench/page.py lays it out).

Edit the prose here; the page is generated, so `page.py --check` keeps it in step. Links are written
relative to docs/bench/ as on the old pages; page.py maps the retired page names to their new homes.
"""

# The method: how to read, take and run the numbers.
METHOD = r'''## How to read these numbers

- **Instruction count.** How many machine instructions the measured code executes, counted by a
  simulator (Callgrind `Ir`) or the processor's own counter. Unlike time, it is the same on every run
  and every machine load, so a change of a few percent is real, not noise.
- **Per unit.** Each bench runs its body at two counts and divides the difference by the difference in
  units, so start-up and setup cancel. The unit is named per bench: one decision, one action tried,
  one copy, one event.
- **Four and eight seats.** Four is a Commander pod, the design's main case; eight shows how a cost grows
  with seats. A cost that barely moves (`transition`, `legal`) does not scale with the table.
- **0 allocations.** The measured body ran under a checking allocator that counts every heap
  allocation; 0 means none at all, every iteration.
- **Two counters.** Callgrind `Ir` is the primary number; `perf stat -e instructions:u` is the fallback.
  They read close on ordinary code, but Callgrind counts every step of a block copy
  (`rep movs`, `rep stos`) where the processor counts it about once, so copy-heavy benches (`fork`,
  `search_fork`) read many times higher under Callgrind ([results](results.md#copies-count-differently)). Compare a counter only with itself.
- **Rough time on one core.** An estimate, assuming a modern core retires 1 to 3 instructions per
  cycle at about 3 GHz: 1 million instructions take roughly 0.1 to 0.35 ms. Cache misses and block
  copies move it; the count is the measurement, the time is only a rule of thumb.

## How a number is taken

```mermaid
flowchart LR
  B["gx-bench binary<br/>setup, then n units"] --> S["run at n_small"]
  B --> L["run at n_large"]
  S --> C[("Callgrind Ir<br/>D1, LL misses")]
  L --> C
  C --> D["difference<br/>per unit"]
  D --> J[("bench.json")]
  J --> P["page.py<br/>results, comparison"]
```

Each bench is a plain function in `crates/gx-bench`: it builds its setup, then runs its measured
body n times under the armed checking allocator. `tools/bench/run.py` runs it at two counts and
divides the difference by the difference in units, so process start and setup cancel.

| Step | Command |
|---|---|
| run the suite | `python3 tools/bench/run.py` (writes `.spike/bench/bench.json`) |
| one bench | `python3 tools/bench/run.py --only transition@4` |
| head against a base | `python3 tools/bench/run.py --compare docs/hld/spec/bench-baseline.json` |
| print a saved run | `python3 tools/bench/run.py --show FILE.json [--compare OLD.json]` |
| one bench by hand | `cargo run --release -p gx-bench --bin gx-bench -- transition 5000 4` |
| the search sim's JSON | `python3 tools/bench/search_sim.py assemble --gx DIR --dirac DIR --xref DIR --runs A.json B.json` (its docstring lists every input file and the command that makes it), then `python3 tools/bench/page.py` |
| article 09's numbers | `python3 tools/bench/article_charts.py` (the article's `<!-- gen:... -->` blocks and figures) |
| new baseline (owner-approved) | `run.py --backend perf --out P.json`, then `python3 tools/bench/regress.py --refresh --fallback P.json`: it runs the suite, keeps `decisions_per_turn` (a property of the pass-only workload, not a count), the `gate` object and each row's `tolerance_pct`, prints the before/after table of the gated rows for the pull request body and runs `page.py` |

## Backends

| Backend | When | Repeats | Determinism |
|---|---|---|---|
| Callgrind `Ir`, with `--cache-sim=yes` | `valgrind` on `PATH` (the primary backend, 14) | 2 per count | the two runs must agree exactly |
| `perf stat -e instructions:u` | no `valgrind` | 5 per count | spread reported; above 0.1% is flagged |
| none | neither counter | none | `bench: skipped (no counter)`, exit 0 |

Each result records its backend, and `--compare` never compares numbers across backends: a
mismatch prints `backend differs`. Callgrind's D1 and LL misses are the simulator's, not the
host's, and are advisory only.

## The benches

| Bench | One unit | Seats |
|---|---|---|
| `transition` | `apply` plus `step` to the next decision; every seat keeps, passes and discards entry 0 (turns, steps, priority, turn-based actions, state-based-action checks) | 4, 8 |
| `cast_resolve` | cast one spell with a player target, every seat passes, it resolves; includes one restore copy | 4, 8 |
| `trigger_wipe` | 10 creatures per seat destroyed in one batch, one watcher per seat, every trigger placed in APNAP order; includes one restore copy | 4, 8 |
| `trigger_wipe4` | the sizing case: four watchers per seat | 4, 8 |
| `replace_choice` | a draw meeting a draw-two and a draw-to-life replacement; the drawing seat chooses | 4, 8 |
| `fork` | copy the store and `derived` to a second buffer | 4, 8 |
| `search_mark` | one action tried at a main-phase priority: open a mark, `apply` to the next decision, roll back, re-pose | 4, 8 |
| `search_fork` | the same action on a fresh fork, then dropped | 4, 8 |
| `undo_1`, `undo_16`, `undo_256` | one event under a mark: open, emit k Tap or Untap events, roll back; per event | 4, 8 |
| `derive_dirty1` | one Tap dirties one slot, then `chars` is pulled | 4, 8 |
| `derive_full` | `derived` zeroed, then `chars` (and `ce`) rebuilt by a pull | 4, 8 |
| `legal` | enumerate the legal list at a main-phase priority with casts listed | 4, 8 |
| `blob` | encode the store's blob and decode it into a second store | 4, 8 |
| `real_game` | one posed decision of the four-seat real-card game (policy, `apply`, step); skips with no card data | 4 |
| `real_game_autopay` | `real_game` with the engine's automatic payment (`Options { autopay: true }`): the same game with no mana window | 4 |
| `search_sim_d{0,8,32}_{mark,fork}` | one [search sim](search-sim.md) from a real-game root at rollout depth D, child by undo mark or by live-bytes fork; skips with no card data | 4 |
| `search_sim_d{0,8,32}_{mark,fork}_autopay` | the same search sim with automatic payment | 4 |

Every bench also runs once in `crates/gx-bench/tests/suite.rs` under the checking allocator: its body
must allocate nothing, and a `waiting` bench must still fail, so it is noticed when it starts to pass.
The cards are stubs (see [comparison](compare.md#not-like-for-like)).

## Cadence and budgets

The `bench` step of the main-only `report` workflow prints the table and the comparison against the
committed baseline. It never runs on pull requests, never holds the gate and never fails on a number.
No budget is set: the operator sets per-bench ceilings after a week of reports
([14](../hld/14-speed-alloc.md#incremental-behaviour)).
'''

AUDIT_TITLE = 'Number audit, 2026-11-29, baseline at cc0b55dbb8'

# The number audit of the bench pages and articles.
AUDIT = r'''Every quantitative claim on the benchmark pages, in articles 00 to 12 and in design doc 14, checked
against the baseline re-measured at gaussian commit `cc0b55dbb8` with the optimised release profile (fat
link-time optimisation, one codegen unit). The reference engines were not re-measured: gorge and dirac
stay at gorge commit `28d54c578e`, default optimised Go build (go1.26.3, `-trimpath`, no `-gcflags`,
no `-race`), each row tagged with that commit.

How each number is kept:

| Kind | Kept by | Check |
|---|---|---|
| bench pages ([how fast](README.md), [methods and data](methods.md)) | `tools/bench/page.py` from the four JSON files | `page.py --check` |
| [article 09](../blog/09-search-copy-undo-playout.md) | `tools/bench/article_charts.py`, into `<!-- gen:... -->` blocks and `docs/blog/img/09-*.svg` | `article_charts.py --check`, run by `page.py --check` |
| a typed number on a hand-written page | the author, re-checked by this audit at each new baseline | `page.py --check` fails on a typed "`bench` N" unless N is the baseline's figure or the line names its older commit |
| the search sim's JSON | `tools/bench/search_sim.py assemble` from raw outputs | its docstring lists each input and its command |
| the scaling sweep's JSON | `tools/bench/scale.py` (gaussian re-run; dirac kept at its commit) | `page.py --check` |

## Re-measured

| Measurement | Before | Now | Why re-measured |
|---|---|---|---|
| the whole suite: 58 rows, 44 measured (the 14 real-card rows at eight seats wait: four-seat decks only) | baseline at `4798005593` | Callgrind at `cc0b55dbb8`, two runs per count, equal | view refresh, index relink, per-seat sets, the word-wise key digest and other merges since |
| the perf fallback | spread at most 0.046% | spread at most 0.46% (`search_sim_d0_mark@4`), under 0.1% on 38 of 44 rows | taken on a loaded host; user-space instruction counts move little with load, so the spread stays small |
| `real_game_autopay` and the six `search_sim_*_autopay` rows | measured beside the baseline, not in it | in the baseline | registered in `suite.rs`; now part of the suite run |
| search sim, both payments, both counters (24 cells) | `4798005593` | the baseline's rows | new baseline |
| search sim stage tables (D = 8) and sameness hashes | `4798005593` | re-taken on gaussian; dirac's kept (same commit, same optimised binary); hashes unchanged | new baseline |
| random game, gaussian | 45,517,085 perf, 48,941,361 Callgrind per game | 29,465,956 perf, 30,361,604 Callgrind | new baseline |
| the scaling sweep, gaussian | `d1a26877dd` | `cc0b55dbb8`; dirac's sweep kept at its commit | view refresh and index relink changed it by up to 10x |
| sizes | the previous baseline's `sizes` | `derived` 99,736 B and 199,096 B (fork 222,232 B and 443,128 B), as 01's ledger; 240 B and 480 B more than before | the layouts grew |

## Changed by more than 10%

| Page | Claim | Old | New |
|---|---|---:|---:|
| how fast | one pass-only decision, gaussian | 14,756 (1.2x fewer than dirac) | 11,630 (1.5x fewer) |
| how fast | try a move and take it back | 39,493 (20x fewer than dirac) | 34,501 (23x fewer) |
| how fast | copy one mid-game state | 100,800 (22x dirac) | 73,989 (16x dirac) |
| how fast | one real game on the same decks | 30.45M (2.4x dirac) | 18.37M (1.5x dirac) |
| how fast | one search sim at D = 8, gaussian by mark | 367,375 (3.4x dirac) | 215,912 (2.0x dirac) |
| methods | `real_game` per posed decision | 28,918 | 17,448 |
| methods | `derive_full`, `derive_dirty1` | 338,929; 5,129 | 136,922; 3,300 |
| methods | `cast_resolve`, `fork`, `search_fork`, `legal` | 393,574; 100,800; 110,370; 4,034 | 312,429; 73,989; 90,459; 3,129 |
| methods | `replace_choice` (higher) | 44,234 | 50,078 |
| methods | search sim, D = 0 / 8 / 32, mark, Callgrind | 118,979 / 367,375 / 1,279,922 | 68,930 / 215,912 / 856,835 |
| methods | search sim, D = 0 / 8 / 32, fork, Callgrind | 182,109 / 396,339 / 1,127,645 | 120,856 / 237,018 / 707,259 |
| methods | scaling: an anthem enters at the base | 335,142 (intercept) | 32,476 |
| methods | scaling: a tap per anthem in play | 38,957 | 107 |
| methods | random game, gaussian, perf per game | 45,517,085 | 29,465,956 |
| article 11 | `real_game`, `fork`, `search_mark` | 28,918; 100,800; 39,493 | 17,448; 73,989; 34,501 |
| roadmap | instructions per decision | 12,333 (untagged) | 11,630 (`transition@4`) |

## Every claim, page by page

| Page | Number | Source | Action |
|---|---|---|---|
| [how fast](README.md), [methods and data](methods.md) | every bench, search-sim, scaling and reference number | the four JSON files | regenerated; commit and build line on each section |
| [14](../hld/14-speed-alloc.md) | whole copy 222,232 B; live about 153,000 | `sizes` in the baseline; design estimate | kept (matches) |
| [14](../hld/14-speed-alloc.md) | `search_mark` 39,022 to 23,930, `transition` 15,869 to 13,402 | the quiet-refresh change at its own commit | kept (a dated record of that change; it points here for current numbers) |
| [14](../hld/14-speed-alloc.md) | 1,014,846 and 67,848 | older dirac runs | kept (labelled historical in place) |
| [01](../hld/01-store-identity-zones.md) | `derived` 99,736 B; fork 222,232 B and 443,128 B | the layout ledger | kept (matches `sizes`) |
| [01 gorge lessons](../blog/01-gorge-lessons.md) | 1,600 B, 42,576 B; 1,014,846 | 01's table at the article's pin; an older dirac run | kept (pinned, labelled) |
| [05 one door](../blog/05-one-door.md) | 63,616; 108,544; 172,032; 122,496; 244,032 B | 01's ledger at the pin; current store sizes | kept (122,496 and 244,032 match `sizes`) |
| [02](../blog/02-oracle-text-to-bytes.md) to [08](../blog/08-building-with-agents.md) | byte sizes, op counts, budgets | design docs and tools at each article's pin | kept (not bench numbers) |
| [article 09](../blog/09-search-copy-undo-playout.md) | every measured number | the four JSON files | regenerated at `cc0b55dbb8` |
| [article 11](../blog/11-anatomy-of-a-reference-server.md) | chart and estimate: `real_game`, `fork`, `search_mark` | baseline | re-typed from the baseline, tagged with its commit |
| [10](../blog/10-wire-protocol-and-clients.md), [12](../blog/12-from-reference-server-to-service.md) | message sizes, service estimates | the protocol and the service plan | kept (not bench numbers) |
| [roadmap](../roadmap.md) | instructions per decision | baseline `transition@4` | 11,630 (was an untagged 12,333) |
| [analytics](../analytics.md) | bench rows over time | `analytics.json`, one row per commit | new row at `cc0b55dbb8` |
| [reports](../reports/README.md) | dated records | their own commits | untouched |

## Not re-measured, and why

| What | Why |
|---|---|
| gorge and dirac, every reference row | the comparison keeps the reference engines at gorge commit `28d54c578e`; only gaussian's side changed |
| dirac's scaling sweep and Commander-pod profile | same commit, same driver; kept |
| `decisions_per_turn` | carried from the previous baseline by `regress.py --refresh`, as the gate requires |
| the history rows of earlier baselines | they are dated records of their own commits |
'''
