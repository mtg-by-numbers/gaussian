# Line coverage: what the corpus executes

Line coverage shows which lines of the engine the scenario corpus and sample games execute, by crate and over time.
Lines that neither scenarios nor games ever touch mark untested branches, dead code or missing scenarios.
The history lives in [`coverage.json`](hld/spec/coverage.json), one row per measured commit; the design is [coverage](hld/25-coverage.md).

Latest row: commit `fb1eb43`, 2026-12-02 11:29; 1 row of history.

The ever-covered set was restarted on commit `fb1eb43` (no prior ever file was supplied); ever-covered tracking begins fresh from this commit.

<div class="stats"><a class="stat" href="#how-it-is-measured"><span class="stat-q">Engine lines covered</span><span class="stat-v">31,884</span><span class="stat-u">of 39,103 (81.5%) in 4 core crates</span><span class="stat-c">first measured row</span></a><a class="stat" href="#how-it-is-measured"><span class="stat-q">Ever covered</span><span class="stat-v">45,168</span><span class="stat-u">lines executed on any commit</span><span class="stat-c">restarted on this commit</span></a><a class="stat" href="#biggest-uncovered-areas"><span class="stat-q">Lost coverage</span><span class="stat-v">0</span><span class="stat-u">previously covered lines now missed</span><span class="stat-c">restarted on this commit</span></a><a class="stat" href="#inputs"><span class="stat-q">Crates measured</span><span class="stat-v">12</span><span class="stat-u">45,168 of 69,414 lines (65.1%)</span><span class="stat-c">2 of 2 inputs ran</span></a></div>

![Line coverage by crate and input](img/coverage-by-crate.svg)

![Covered lines per engine crate](img/coverage-trend.svg)

## Biggest uncovered areas

Source files with the most uncovered lines in the latest combined measurement, largest first.

<details>
<summary>Full numbers: biggest uncovered files, 10 rows</summary>

| File | Covered | Total | Uncovered | Covered % |
|---|---|---|---|---|
| <code>crates/<wbr>gx-front/<wbr>src/<wbr>lower/<wbr>index.rs</code> | 0 | 485 | 485 | 0.0% |
| <code>crates/<wbr>gx-bench/<wbr>src/<wbr>real_<wbr>cmdr/<wbr>playable.rs</code> | 0 | 474 | 474 | 0.0% |
| <code>crates/<wbr>gx-blob/<wbr>src/<wbr>canon.rs</code> | 0 | 452 | 452 | 0.0% |
| <code>crates/<wbr>gx-bench/<wbr>src/<wbr>real_<wbr>cmdr/<wbr>names.rs</code> | 0 | 430 | 430 | 0.0% |
| <code>crates/<wbr>gx-log/<wbr>src/<wbr>replay.rs</code> | 0 | 381 | 381 | 0.0% |
| <code>crates/<wbr>gx-blob/<wbr>src/<wbr>codec.rs</code> | 0 | 379 | 379 | 0.0% |
| <code>crates/<wbr>gx-bench/<wbr>src/<wbr>search_<wbr>sim.rs</code> | 61 | 394 | 333 | 15.5% |
| <code>crates/<wbr>gx-view/<wbr>src/<wbr>ce/<wbr>part.rs</code> | 98 | 413 | 315 | 23.7% |
| <code>crates/<wbr>gx-compile/<wbr>src/<wbr>routine.rs</code> | 117 | 424 | 307 | 27.6% |
| <code>crates/<wbr>gx-scenario/<wbr>src/<wbr>run/<wbr>engine/<wbr>mutant/<wbr>cr2_<wbr>turns.rs</code> | 0 | 305 | 305 | 0.0% |

</details>

## Inputs

Each measurement builds the instrumented binaries once and runs the corpus inputs listed in
`tools/coverage/inputs.toml`.

| Input | Status | Lines covered | What it runs |
|---|---|---|---|
| `scenarios` | `ok` | 39,824 of 54,234 (73.4%) | `gx-ledger --run-only` over the scenario corpus (`scenarios/**/*.scn`) |
| `games` | `ok` | 17,969 of 54,385 (33.0%) | `gx-bench --random-game` over fixed seeded four-seat games (skips when the face release is absent) |

## How it is measured

```mermaid
flowchart LR
  B["instrumented build"] --> SC["scenarios<br/>gx-ledger"]
  B --> GM["sample games<br/>gx-bench"]
  SC --> P1[("scenarios.profdata")]
  GM --> P2[("games.profdata")]
  P1 --> PA[("all.profdata")]
  P2 --> PA
  PA --> LC[("lcov and<br/>summary.json")]
  LC --> RW[("coverage.json<br/>history rows")]
  RW --> PG["coverage page<br/>and charts"]:::key
```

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
