# Line coverage: what the corpus executes

Line coverage shows which lines of the engine the scenario corpus and sample games execute, by crate and over time.
Lines that neither scenarios nor games ever touch mark untested branches, dead code or missing scenarios.
The history lives in [`coverage.json`](hld/spec/coverage.json), one row per measured commit; the design is [coverage](hld/25-coverage.md).

Latest row: commit `3202f6a`, 2026-12-20 11:39; 429 rows of history since `fb1eb43`.

<div class="stats"><a class="stat" href="#how-it-is-measured"><span class="stat-q">Engine lines covered</span><span class="stat-v">102,180</span><span class="stat-u">of 121,393 (84.2%) in 4 core crates</span><span class="stat-c">unchanged since <code>5bd8087</code></span></a><a class="stat" href="#how-it-is-measured"><span class="stat-q">Ever covered</span><span class="stat-v">192,005</span><span class="stat-u">lines executed on any commit</span><span class="stat-c">unchanged since <code>5bd8087</code></span></a><a class="stat" href="#biggest-uncovered-areas"><span class="stat-q">Lost coverage</span><span class="stat-v">12,096</span><span class="stat-u">previously covered lines now missed</span><span class="stat-c">vs <code>5bd8087</code></span></a><a class="stat" href="#inputs"><span class="stat-q">Crates measured</span><span class="stat-v">18</span><span class="stat-u">179,909 of 272,307 lines (66.1%)</span><span class="stat-c">2 of 2 inputs ran</span></a></div>

![Line coverage by crate and input](img/coverage-by-crate.svg)

![Covered lines per engine crate](img/coverage-trend.svg)

## Biggest uncovered areas

Source files with the most uncovered lines in the latest combined measurement, largest first.

<details>
<summary>Full numbers: biggest uncovered files, 10 rows</summary>

| File | Covered | Total | Uncovered | Covered % |
|---|---|---|---|---|
| <code>crates/<wbr>gx-encode/<wbr>src/<wbr>rows/<wbr>v3/<wbr>view.rs</code> | 0 | 576 | 576 | 0.0% |
| <code>crates/<wbr>gx-scenario/<wbr>src/<wbr>run/<wbr>engine/<wbr>payment.rs</code> | 0 | 573 | 573 | 0.0% |
| <code>crates/<wbr>gx-scenario/<wbr>src/<wbr>vizier/<wbr>payment.rs</code> | 0 | 558 | 558 | 0.0% |
| <code>crates/<wbr>gx-infer/<wbr>src/<wbr>attn/<wbr>model.rs</code> | 0 | 539 | 539 | 0.0% |
| <code>crates/<wbr>gx-infer/<wbr>src/<wbr>mlp3/<wbr>eval.rs</code> | 0 | 527 | 527 | 0.0% |
| <code>crates/<wbr>gx-oracle/<wbr>src/<wbr>vizier/<wbr>case/<wbr>act.rs</code> | 0 | 523 | 523 | 0.0% |
| <code>crates/<wbr>gx-search/<wbr>src/<wbr>tree/<wbr>select/<wbr>sim.rs</code> | 0 | 518 | 518 | 0.0% |
| <code>crates/<wbr>gx-scenario/<wbr>src/<wbr>vizier/<wbr>choice.rs</code> | 0 | 514 | 514 | 0.0% |
| <code>crates/<wbr>gx-scenario/<wbr>src/<wbr>vizier/<wbr>drive.rs</code> | 0 | 488 | 488 | 0.0% |
| <code>crates/<wbr>gx-scenario/<wbr>src/<wbr>vizier/<wbr>cast.rs</code> | 0 | 481 | 481 | 0.0% |

</details>

## Inputs

Each measurement builds the instrumented binaries once and runs the corpus inputs listed in
`tools/coverage/inputs.toml`.

| Input | Status | Lines covered | What it runs |
|---|---|---|---|
| `scenarios` | `ok` | 177,203 of 272,139 (65.1%) | `gx-ledger --run-only` over the scenario corpus (`scenarios/**/*.scn`) |
| `games` | `ok` | 59,972 of 227,840 (26.3%) | `gx-bench --random-game` over fixed seeded four-seat games (skips when the face release is absent) |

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
