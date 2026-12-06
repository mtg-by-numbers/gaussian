# Line coverage: what the corpus executes

Line coverage shows which lines of the engine the scenario corpus and sample games execute, by crate and over time.
Lines that neither scenarios nor games ever touch mark untested branches, dead code or missing scenarios.
The history lives in [`coverage.json`](hld/spec/coverage.json), one row per measured commit; the design is [coverage](hld/25-coverage.md).

Latest row: commit `5a564fc`, 2026-12-06 12:15; 198 rows of history since `fb1eb43`.

<div class="stats"><a class="stat" href="#how-it-is-measured"><span class="stat-q">Engine lines covered</span><span class="stat-v">59,129</span><span class="stat-u">of 71,910 (82.2%) in 4 core crates</span><span class="stat-c">+182 since <code>6a88d55</code></span></a><a class="stat" href="#how-it-is-measured"><span class="stat-q">Ever covered</span><span class="stat-v">101,986</span><span class="stat-u">lines executed on any commit</span><span class="stat-c">+777 since <code>6a88d55</code></span></a><a class="stat" href="#biggest-uncovered-areas"><span class="stat-q">Lost coverage</span><span class="stat-v">5,913</span><span class="stat-u">previously covered lines now missed</span><span class="stat-c">vs <code>6a88d55</code></span></a><a class="stat" href="#inputs"><span class="stat-q">Crates measured</span><span class="stat-v">15</span><span class="stat-u">96,073 of 143,440 lines (67.0%)</span><span class="stat-c">2 of 2 inputs ran</span></a></div>

![Line coverage by crate and input](img/coverage-by-crate.svg)

![Covered lines per engine crate](img/coverage-trend.svg)

## Biggest uncovered areas

Source files with the most uncovered lines in the latest combined measurement, largest first.

<details>
<summary>Full numbers: biggest uncovered files, 10 rows</summary>

| File | Covered | Total | Uncovered | Covered % |
|---|---|---|---|---|
| <code>crates/<wbr>gx-core/<wbr>src/<wbr>act/<wbr>entering/<wbr>remove_<wbr>all.rs</code> | 13 | 504 | 491 | 2.6% |
| <code>crates/<wbr>gx-blob/<wbr>src/<wbr>diff.rs</code> | 0 | 431 | 431 | 0.0% |
| <code>crates/<wbr>gx-bench/<wbr>src/<wbr>real_<wbr>cmdr/<wbr>names.rs</code> | 0 | 430 | 430 | 0.0% |
| <code>crates/<wbr>gx-bench/<wbr>src/<wbr>search_<wbr>sim_<wbr>cmdr.rs</code> | 0 | 421 | 421 | 0.0% |
| <code>crates/<wbr>gx-bench/<wbr>src/<wbr>real_<wbr>cmdr/<wbr>playable.rs</code> | 0 | 419 | 419 | 0.0% |
| <code>crates/<wbr>gx-policy/<wbr>src/<wbr>hbot/<wbr>attack.rs</code> | 0 | 409 | 409 | 0.0% |
| <code>crates/<wbr>gx-search/<wbr>src/<wbr>tree/<wbr>select/<wbr>sim.rs</code> | 0 | 392 | 392 | 0.0% |
| <code>crates/<wbr>gx-view/<wbr>src/<wbr>ce/<wbr>part.rs</code> | 66 | 442 | 376 | 14.9% |
| <code>crates/<wbr>gx-bench/<wbr>src/<wbr>scale.rs</code> | 0 | 374 | 374 | 0.0% |
| <code>crates/<wbr>gx-core/<wbr>src/<wbr>control/<wbr>cast/<wbr>autopay/<wbr>plan/<wbr>search.rs</code> | 0 | 374 | 374 | 0.0% |

</details>

## Inputs

Each measurement builds the instrumented binaries once and runs the corpus inputs listed in
`tools/coverage/inputs.toml`.

| Input | Status | Lines covered | What it runs |
|---|---|---|---|
| `scenarios` | `ok` | 92,183 of 143,307 (64.3%) | `gx-ledger --run-only` over the scenario corpus (`scenarios/**/*.scn`) |
| `games` | `ok` | 33,872 of 118,733 (28.5%) | `gx-bench --random-game` over fixed seeded four-seat games (skips when the face release is absent) |

## How it is measured

![How a coverage row is measured: an instrumented build runs the scenarios and the sample games, their profiles merge into one, lcov and summary.json come from it, and the history row feeds this page and its charts](img/coverage-how-it-is-measured.svg)

Every input runs against binaries from one instrumented build so `llvm-profdata` can merge them
into `all.profdata`; raw profiles, merged profiles, LCOV files and HTML reports stay untracked.
Only the compact history rows in [`coverage.json`](hld/spec/coverage.json) and this generated page
are committed, written by the pins workflow (see [25-coverage](hld/25-coverage.md)).

```sh
python3 -I tools/coverage/coverage.py measure              # build, run inputs, write summary.json
python3 -I tools/coverage/coverage.py row --summary FILE   # append or replace one row in coverage.json
python3 -I tools/coverage/coverage.py page                 # write this page and its charts
python3 -I tools/coverage/coverage.py --check              # exit 1 when the page or a chart is stale
```
