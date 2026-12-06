# Analytics: the measures kept per commit

This page plans what gaussian measures on every merge to main, where each number comes
from and where its history lives. The target is rule coverage, so the CR ledger leads;
card counts measure reach, not the goal. The first slice is built: the tool
[`tools/analytics`](../../tools/analytics/analytics.py), the history file
[`analytics.json`](spec/analytics.json) and the page [analytics](../analytics.md).

<!-- main-table -->
<details>
<summary>Full numbers: measures, 6 rows</summary>

| Measure | The question it answers |
|---|---|
| CR ledger | How much of the CR does gaussian provably follow, and in which sections is it moving? |
| Scenarios and mutants | Is the proof growing with the rules, or are ids passing untested? |
| Card reach | How many pool cards lower and compile, and which one gap unlocks the most? |
| Bench rows | Did a merge make a decision, a fork or a search probe cost more instructions? |
| Review findings | How many blockers are filed, and how many are still open? |
| Merges per day | How fast does work land on main? |

</details>

## Rules designed here

None. This page homes no rule id; the ledger it reads is designed in
[16](16-scenarios.md), and terms are in the [glossary](../glossary.md).

## HLD

### Context

```mermaid
flowchart LR
  L[("ledger.tsv<br/>gx-ledger")] --> T["analytics tool"]
  S[("scenarios and<br/>mutation catalogue")] --> T
  C[("census test counts<br/>and census.counts")] --> T
  B[("bench baseline")] --> T
  R[("review reports")] --> T
  G[("main's merges<br/>git log")] --> T
  T --> J[("analytics.json<br/>one row per commit")]
  J --> P["analytics page<br/>and trend charts"]
  J --> M["roadmap measures"]
  T -.->|gitignored| K[("per-card shards<br/>carddb shape")]
```

Every source is already in the repo or its history; the tool adds no new measurement.
It reads, counts and appends. Card-level facts leave only through the dotted line, into
a gitignored directory.

### Flow: a row per merge

```mermaid
flowchart TD
  M["merge to main"] --> Q{"refresh due?"}
  Q -->|no| W["wait"]
  Q -->|yes| BF["backfill: rows for<br/>merges since last row"]
  BF --> SN["snapshot: run ledger<br/>and census at head"]
  SN --> J[("analytics.json")]
  J --> PG["write page, charts,<br/>roadmap"]
  PG --> PR["one refresh PR"]
  PR --> GT{"gate check"}
  GT -->|page matches data| MG["merge"]
```

One writer edits the history file, so no other pull request ever conflicts on it. The
gate checks that the page matches the data, never that the data is current: a PR does
not go red because main moved.

### Decisions

<details>
<summary>Full numbers: decisions, 8 rows</summary>

| Decision | Chosen | Alternatives | Why |
|---|---|---|---|
| Unit of history | one row per commit on main, keyed by sha | per day; per PR | A sha is what every other record cites (reports, bench baseline); days and PRs are columns of the row. |
| Where history lives | `docs/hld/spec/analytics.json`, tracked | a data branch with a release asset (carddb's way); CI artifacts | The site builds from the tree with no fetch; a history row is about 2.7 KB, so 1,000 merges are under 3 MB. |
| Who writes | a refresh pull request from one writer (local tool or a scheduled job) | a CI step that pushes to main; every PR adds its own row | A push to main bypasses the gate; per-PR rows would make every concurrent PR edit one file (16 rejects a committed ledger for the same reason). |
| What a row may hold | counts, kind names, shas, dates, PR numbers | card names or ids | Card text is never copied (docs rule 8); card-level rows go to a gitignored directory. |
| The ledger in history | gx-ledger's counts, overall and by CR section | the full TSV per commit | The TSV is 3,329 rows; the counts answer the trend question. |
| Census extras | every refusing kind (`census: kind`), the cards one gap alone blocks (`census: alone`), sole kinds, compile refusals and families on the newest row only | on every row | They answer "what next", a question about today; older rows keep the three counts and `top`. |
| Gate | `analytics.py --check`: page and charts match the data | also require a row for HEAD | A row for HEAD needs a build; the check stays a text comparison. |
| Roadmap | measures with `from` read the newest row | typed numbers | One number, one place: the roadmap cannot disagree with the ledger. |

</details>

## LLD

### The metrics

<details>
<summary>Every metric: source, computation, storage and question, 19 rows</summary>

| Metric | Source of truth | Computed by | Stored | Question |
|---|---|---|---|---|
| Ledger by status | `.spike/ledger.tsv` from `gx-ledger` | count rows per status | `ledger.follows` ... `ledger.deferred`, `ledger.ids` | How much of the CR follows? |
| Ledger by section | the same, the id's first digit | count per CR section and status | `ledger.sections` | Which part of the CR moves? |
| Rule ids tested but unproven | the same, the `dry` and `fail` columns | count `not-impl` rows with `dry` over 0 and `fail` 0 | `ledger.unproven` (rows that carry it) | How many ids is one mutant away from following? |
| Four-seat debt | the ledger's `four_seat` column | count `needed` | `ledger.four_seat_needed` | Which multiplayer ids still lack a four-seat pass? |
| Partial ids short only a four-seat pass | the same, the `fail` and `four_seat` columns | count `partial` rows with `fail` 0 and `four_seat` `needed` | `ledger.partial_four_seat_only` (rows that carry it) | Which partial ids lack nothing else? |
| Scenarios | `scenarios/**/*.scn` | count files | `scenarios` | Is the proof growing? |
| Mutants | the mutation catalogue's length | read `Mutation::ALL`'s size | `mutants` | Does each rule have a wrong engine to fail? |
| Pool cards | the census test's `cards` line; `census.counts` on a backfill | read the live count | `census.cards` | What is the denominator of reach? |
| Cards that lower, compile | the census test's `lowered` and `compiled` lines; `census.counts` on a backfill | read the live counts | `census.lowered`, `census.compiled` | How far does the front end and the compiler reach? |
| Top refusing kinds | the census test's `top` lines | top 10 of the run | `census.top` | What blocks the most cards? |
| Cards one gap unlocks | the census test's `sole` lines | top 10 by cards | `census.run.sole` (newest row) | Which engine gap pays most? |
| Compile refusals | the census test's `compile` lines | top 10 | `census.run.compile` (newest row) | Which lowered cards wait on the compiler or engine? |
| Every refusing kind | the census test's `kind` lines | all of them, by cards | `census.run.kinds` (newest row) | Why does a card not compile? |
| Cards one kind alone blocks | the census test's `alone` lines | all of them, by cards | `census.run.alone` (newest row) | Which single gap frees cards by itself? |
| Bench rows | `bench-baseline.json` | instructions per unit by bench and seats | `bench.rows`, `bench.baseline` | Did a merge cost instructions? |
| Findings by severity | findings tables in `docs/reports/*.md` and `docs/history/reports/*.md` | count per severity | `reviews.findings` | How much was found? |
| Latest main review | the newest `review-main-*` report | its blocker and fix-soon counts | `reviews.latest_main` | How healthy is main now? |
| Merges per day | first-parent merges on main | count rows by date | `date`, `pr` per row | How fast does work land? |
| Scenario strength | `redfirst.py --json`, `target/static-report/mutants-survivors.tsv`, mutant catalogue, `scenarios/**/*.scn` | `tools/analytics/proving.py`; the pins bot writes `strength.json`, the Pages publish job writes [proving](../proving.md) | `docs/hld/spec/strength.json`, `docs/proving.md`, `docs/img/proving-*.svg` | How strong is each rule's proof? |

</details>

Open blockers and time to fix are not measurable yet: a report records findings, not
their fixes. The plan is a fix record: a fix names its finding as `<report> F<n>`
(code comments no longer cite review findings by number), and the writer counts a
finding fixed when a merged commit names it. Time to fix is then that merge's date
minus the report's Filed field.

### The census row

The census test prints its live counts (`cards`, `lowered`, `compiled`), and `snapshot`
stores them in `census` with `census.source` set to `run`. A row from `backfill` has no
run: it reads the counts in `crates/gx-compile/tests/census.counts` and sets
`census.source` to `floors`. `census.floors` holds those census floors only when a run's
live counts differ from them.

The test's `census: kind` and `census: alone` lines are kept whole, every kind, in
`census.run` on the newest row only; every older row drops `run`. The page's "Every
reason a card does not compile" folds read them.

### The page's tiles

Each stat tile compares its measure with the newest earlier row that has that measure and
says so as "since `<short commit>`". When no earlier row has it the tile says "no earlier
row". The Reviews section is a table with one row per severity.

### A row

```json
{"commit": "8024b0a...", "date": null, "pr": null,
 "ledger": {"source": "gx-ledger", "ids": 3329, "follows": 128, "partial": 0, "not-impl": 2651,
            "n/a": 219, "deferred": 331, "four_seat_needed": 225, "sections": {"6": {"follows": 31}}},
 "scenarios": 95, "mutants": 113,
 "census": {"cards": 31593, "lowered": 2191, "compiled": 1397, "top": [["Ability::Triggered", 12942]]},
 "bench": {"baseline": "47980055931", "backend": "callgrind", "rows": {"transition/4": 14756.1}},
 "reviews": {"reports": 20, "findings": {"blocker": 104}, "latest_main": {"report": "review-main-c078104"}}}
```

The file holds one row per line inside `rows`, sorted by merge date, so a refresh adds
lines and a diff reads row by row. A null measure means the source was absent at that
commit.

### Rebuilding history from git

```mermaid
flowchart LR
  LOG["git log<br/>first-parent merges"] --> C["each merge sha"]
  C --> SH["git show<br/>sha:path"]
  SH --> RW["row from tracked<br/>sources"]
  RW --> Q{"ledger tracked?"}
  Q -->|no| RM["typed roadmap<br/>count, if any"]
  Q -->|yes| RW2["row complete"]
```

Every source but the ledger is tracked, so `backfill --git-log main` rebuilds those
measures for every merge with read-only git. The ledger is never committed
([16](16-scenarios.md)): backfill takes the typed count from that commit's
`docs/roadmap.json` where one exists (`source: roadmap.json`), else leaves it null. An
exact ledger at an old commit needs a build there; that is an owner's choice, not a
default. `census.top`, like `sole`, `compile` and `families`, comes from the census run
and is empty on rows backfilled from git alone past the floors-only switch.

### Commands

| Command | Does |
|---|---|
| `python3 -I tools/analytics/analytics.py snapshot` | runs `gx-ledger` and the census test, puts HEAD's row, writes the page, charts and roadmap |
| `... snapshot --no-run` | the same from the existing `.spike/ledger.tsv`, no build |
| `... backfill --git-log main` | a row per merge on main, from git, read only; existing rows keep their measures |
| `... --check` | the gate step: page and charts match the data; the file is in the writer's form; a row's commit is 40 lowercase hex characters, the sha of a commit on main; each compile refusal counts at most `lowered - compiled` cards (one card can sit under several reasons, so the reasons are not summed) |
| `... support [OUT]` | per-card rows in carddb's `support` shape under `OUT` (default `.spike/carddb`, gitignored) |

### Card facts and carddb

carddb is the card data set of gaussian's sister project gorge-compliance (Apache-2.0):
TSV shards on a data branch, built into one SQLite file by a stdlib-only Python tool and
published as a release asset. gaussian's question is narrower, so most of it is not
needed; the pieces below were read from its public tool and schema only.

<details>
<summary>Full numbers: card facts and carddb, 11 rows</summary>

| carddb piece | What it is | For gaussian | Reason |
|---|---|---|---|
| Card identity (`cards`, `faces`) | one row per Oracle id from MTGJSON, Oracle text as a hash | not needed | the pinned parser release already carries the Oracle id; reach is counted on its pool |
| Printings, sets, legality | per printing, per set, per format | not needed | the census pool is Commander-legal already; rule coverage does not depend on printings |
| Per-engine status (`support`) | one row per card and engine: status, pin, why | reuse as is | the `support` writer emits `engine=gaussian` rows: `compiled`, `lowered`, `not_lowered`, first refusing kind |
| Evidence (`evidence`) | scenario and cross-engine outcomes per card | adapt later | gaussian's scenarios cite rules, not cards; a card row is worth it only when the differ ([12](12-state-blob.md)) compares real-card games |
| Certification (`cert`, levels C0 to C3) | agreement of reference engines per card | not needed | the ledger's `cert` column plans per-rule certification instead |
| Writers and freshness (`writers.tsv`, SLA hours) | each writer's id and how stale it may get | adapt | one writer here; the page's "latest row" line is the freshness signal |
| Views (blockers, proven, need) | ranked queries over the built file | adapt | the census's top and sole kinds are gaussian's blockers view, ranked by cards a gap unlocks |
| Shard format and merge driver | sorted TSV shards, a per-key merge rule | reuse as is (shards only) | the `support` output is valid carddb shards; history here is one file with one writer, so no merge driver |
| Data branch, weekly release asset | the published store | not needed now | the history is small enough for the tree; revisit past about 3 MB |
| Boundary check | refuses private tables and copied script text | adapt | the same rule here: tracked rows hold counts and kind names only |
| Curated lists (game changers, brackets) | human-maintained card lists with a cited source | not needed | deck-power questions are outside rule coverage |

</details>

The `support` output passes carddb's own `validate` and `boundary` checks. To ingest it,
carddb would register a `gaussian` writer and name `gaussian` among `support`'s engines:
a change in that project, not made here, and nothing is published by this tool.

## How the reference engines do it

Not applicable: this page plans measurement of gaussian itself. The one comparable
record, carddb, is surveyed above.

## Scenarios

None. The tool is tested by `tools/analytics/test_analytics.py` (readers, the history
file, backfill over the working tree through its tree seam).

## References

- [16 scenarios and the CR ledger](16-scenarios.md): statuses and the mutation rule.
- [Benchmarks](../bench/README.md): how a bench row is taken.
- [Reports](../reports/README.md): severities and the report format.
- carddb, in the gorge-compliance project: `carddb/README.md`, `carddb/schema/v1/support.tsv`, `cmd/carddb/py/carddb/store.py` (shard paths).
