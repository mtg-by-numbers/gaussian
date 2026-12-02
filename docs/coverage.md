# Line coverage: what the corpus executes

Line coverage shows which lines of the engine the scenario corpus and sample games execute, by crate and over time.
Lines that neither scenarios nor games ever touch mark untested branches, dead code or missing scenarios.
The history lives in [`coverage.json`](hld/spec/coverage.json), one row per measured commit; the design is [coverage](hld/25-coverage.md).

No coverage row yet: the pins workflow writes the first one after this lands.

## Inputs

Each measurement builds the instrumented binaries once and runs the corpus inputs listed in
`tools/coverage/inputs.toml`.

| Input | What it runs |
|---|---|
| `scenarios` | `gx-ledger --run-only` over the scenario corpus (`scenarios/**/*.scn`) |
| `games` | `gx-bench --random-game` over fixed seeded four-seat games (skips when the face release is absent) |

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
