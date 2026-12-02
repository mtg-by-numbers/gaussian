# Line coverage: what the corpus executes

Line coverage shows which lines of the engine the scenario corpus and sample games execute, by crate and over time.
Lines that neither scenarios nor games ever touch mark untested branches, dead code or missing scenarios.
The history lives in [`coverage.json`](hld/spec/coverage.json), one row per measured commit; the design is [coverage](hld/25-coverage.md).

Latest row: commit `6050476`, 2026-12-02 20:19; 15 rows of history since `fb1eb43`.

<div class="stats"><a class="stat" href="#how-it-is-measured"><span class="stat-q">Engine lines covered</span><span class="stat-v">32,829</span><span class="stat-u">of 40,965 (80.1%) in 4 core crates</span><span class="stat-c">+111 since <code>51eaadb</code></span></a><a class="stat" href="#how-it-is-measured"><span class="stat-q">Ever covered</span><span class="stat-v">47,002</span><span class="stat-u">lines executed on any commit</span><span class="stat-c">+146 since <code>51eaadb</code></span></a><a class="stat" href="#biggest-uncovered-areas"><span class="stat-q">Lost coverage</span><span class="stat-v">444</span><span class="stat-u">previously covered lines now missed</span><span class="stat-c">vs <code>51eaadb</code></span></a><a class="stat" href="#inputs"><span class="stat-q">Crates measured</span><span class="stat-v">14</span><span class="stat-u">46,558 of 74,420 lines (62.6%)</span><span class="stat-c">2 of 2 inputs ran</span></a></div>

![Line coverage by crate and input](img/coverage-by-crate.svg)

![Covered lines per engine crate](img/coverage-trend.svg)

## Biggest uncovered areas

Source files with the most uncovered lines in the latest combined measurement, largest first.

<details>
<summary>Full numbers: biggest uncovered files, 10 rows</summary>

| File | Covered | Total | Uncovered | Covered % |
|---|---|---|---|---|
| <code>crates/<wbr>gx-front/<wbr>src/<wbr>lower/<wbr>index.rs</code> | 0 | 485 | 485 | 0.0% |
| <code>crates/<wbr>gx-bench/<wbr>src/<wbr>real_<wbr>cmdr/<wbr>playable.rs</code> | 0 | 479 | 479 | 0.0% |
| <code>crates/<wbr>gx-bench/<wbr>src/<wbr>real_<wbr>cmdr/<wbr>names.rs</code> | 0 | 430 | 430 | 0.0% |
| <code>crates/<wbr>gx-blob/<wbr>src/<wbr>canon.rs</code> | 0 | 399 | 399 | 0.0% |
| <code>crates/<wbr>gx-encode/<wbr>src/<wbr>kit.rs</code> | 0 | 394 | 394 | 0.0% |
| <code>crates/<wbr>gx-log/<wbr>src/<wbr>replay.rs</code> | 0 | 383 | 383 | 0.0% |
| <code>crates/<wbr>gx-blob/<wbr>src/<wbr>codec.rs</code> | 0 | 379 | 379 | 0.0% |
| <code>crates/<wbr>gx-bench/<wbr>src/<wbr>search_<wbr>sim.rs</code> | 61 | 394 | 333 | 15.5% |
| <code>crates/<wbr>gx-view/<wbr>src/<wbr>ce/<wbr>part.rs</code> | 102 | 432 | 330 | 23.6% |
| <code>crates/<wbr>gx-compile/<wbr>src/<wbr>routine/<wbr>flow.rs</code> | 0 | 312 | 312 | 0.0% |

</details>

## Inputs

Each measurement builds the instrumented binaries once and runs the corpus inputs listed in
`tools/coverage/inputs.toml`.

| Input | Status | Lines covered | What it runs |
|---|---|---|---|
| `scenarios` | `ok` | 40,940 of 56,503 (72.5%) | `gx-ledger --run-only` over the scenario corpus (`scenarios/**/*.scn`) |
| `games` | `ok` | 18,290 of 58,984 (31.0%) | `gx-bench --random-game` over fixed seeded four-seat games (skips when the face release is absent) |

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
