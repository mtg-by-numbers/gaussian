# Line coverage: what the corpus executes

Line coverage shows which lines of the engine the scenario corpus and sample games execute, by crate and over time.
Lines that neither scenarios nor games ever touch mark untested branches, dead code or missing scenarios.
The history lives in [`coverage.json`](hld/spec/coverage.json), one row per measured commit; the design is [coverage](hld/25-coverage.md).

Latest row: commit `77bec28`, 2026-12-14 15:20; 326 rows of history since `fb1eb43`.

<div class="stats"><a class="stat" href="#how-it-is-measured"><span class="stat-q">Engine lines covered</span><span class="stat-v">84,253</span><span class="stat-u">of 101,456 (83.0%) in 4 core crates</span><span class="stat-c">+265 since <code>58bf75c</code></span></a><a class="stat" href="#how-it-is-measured"><span class="stat-q">Ever covered</span><span class="stat-v">159,000</span><span class="stat-u">lines executed on any commit</span><span class="stat-c">+962 since <code>58bf75c</code></span></a><a class="stat" href="#biggest-uncovered-areas"><span class="stat-q">Lost coverage</span><span class="stat-v">10,041</span><span class="stat-u">previously covered lines now missed</span><span class="stat-c">vs <code>58bf75c</code></span></a><a class="stat" href="#inputs"><span class="stat-q">Crates measured</span><span class="stat-v">18</span><span class="stat-u">148,959 of 232,570 lines (64.0%)</span><span class="stat-c">2 of 2 inputs ran</span></a></div>

![Line coverage by crate and input](img/coverage-by-crate.svg)

![Covered lines per engine crate](img/coverage-trend.svg)

## Biggest uncovered areas

Source files with the most uncovered lines in the latest combined measurement, largest first.

<details>
<summary>Full numbers: biggest uncovered files, 10 rows</summary>

| File | Covered | Total | Uncovered | Covered % |
|---|---|---|---|---|
| <code>crates/<wbr>gx-scenario/<wbr>src/<wbr>run/<wbr>engine/<wbr>payment.rs</code> | 0 | 601 | 601 | 0.0% |
| <code>crates/<wbr>gx-scenario/<wbr>src/<wbr>vizier/<wbr>drive.rs</code> | 0 | 545 | 545 | 0.0% |
| <code>crates/<wbr>gx-scenario/<wbr>src/<wbr>vizier/<wbr>payment.rs</code> | 0 | 541 | 541 | 0.0% |
| <code>crates/<wbr>gx-infer/<wbr>src/<wbr>attn/<wbr>model.rs</code> | 0 | 537 | 537 | 0.0% |
| <code>crates/<wbr>gx-encode/<wbr>src/<wbr>rows/<wbr>v3/<wbr>view.rs</code> | 0 | 497 | 497 | 0.0% |
| <code>crates/<wbr>gx-scenario/<wbr>src/<wbr>vizier/<wbr>choice.rs</code> | 0 | 495 | 495 | 0.0% |
| <code>crates/<wbr>gx-search/<wbr>src/<wbr>tree/<wbr>select/<wbr>sim.rs</code> | 0 | 493 | 493 | 0.0% |
| <code>crates/<wbr>gx-scenario/<wbr>src/<wbr>known.rs</code> | 0 | 459 | 459 | 0.0% |
| <code>crates/<wbr>gx-scenario/<wbr>src/<wbr>run/<wbr>engine/<wbr>snapshot.rs</code> | 0 | 453 | 453 | 0.0% |
| <code>crates/<wbr>gx-core/<wbr>src/<wbr>control/<wbr>cast/<wbr>autopay.rs</code> | 7 | 448 | 441 | 1.6% |

</details>

## Inputs

Each measurement builds the instrumented binaries once and runs the corpus inputs listed in
`tools/coverage/inputs.toml`.

| Input | Status | Lines covered | What it runs |
|---|---|---|---|
| `scenarios` | `ok` | 146,221 of 232,402 (62.9%) | `gx-ledger --run-only` over the scenario corpus (`scenarios/**/*.scn`) |
| `games` | `ok` | 50,263 of 190,990 (26.3%) | `gx-bench --random-game` over fixed seeded four-seat games (skips when the face release is absent) |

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
