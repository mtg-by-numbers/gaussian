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
| everything, at one commit (owner-approved) | `python3 tools/bench/refresh.py`: a clean `crates/` and a fresh release build, the perf and Callgrind suite runs, the new baseline through `regress.py --refresh` (it keeps `decisions_per_turn`, the `gate` object and each row's `tolerance_pct`, and prints the before/after table of the gated rows), gaussian's half of the search sim and the scaling sweep (the reference engines' halves kept), the analytics row, the roadmap's speed measure, every page and the manifest; it fails if two files name different commits or builds, or if the binary measured is not the one it built |
| the search sim's JSON | `python3 tools/bench/search_sim.py gx --out DIR` (gaussian's raw outputs), then `search_sim.py assemble --gx DIR --gaussian-only` (keeps dirac's rows); with the reference engine's raw outputs, `--dirac DIR --xref DIR` re-assembles both (the docstring lists every input) |
| article 09's numbers | `python3 tools/bench/article_charts.py` (the articles' `<!-- gen:... -->` blocks and figures) |
| where each number comes from | [`bench-manifest.json`](../hld/spec/bench-manifest.json): one row per published number (page, anchor, value, source file, row key, counter, commit, build, command), written by the generators; `page.py --check` refuses a number beside a bench name or the word "instructions" anywhere under `docs/` that is not in it, unless its line says `measured at <commit>` |

## Backends

| Backend | When | Repeats | Determinism |
|---|---|---|---|
| Callgrind `Ir`, with `--cache-sim=yes` | `valgrind` on `PATH` (the primary backend, 14) | 1 per count (`--repeats N`) | repeats, when asked for, must agree exactly |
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
| `real_cmdr_game` | one posed decision of the four-seat Commander game of real cards from a fixed Commander deck list, a commander at every seat (policy, `apply`, step; recorded); skips with no card data | 4 |
| `search_sim_d{0,8,32}_{mark,fork}` | one [search sim](search-sim.md) from a real-game root at rollout depth D, child by undo mark or by live-bytes fork; skips with no card data | 4 |
| `search_sim_d{0,8,32}_{mark,fork}_autopay` | the same search sim with automatic payment | 4 |

Every bench also runs once in `crates/gx-bench/tests/suite.rs` under the checking allocator: its body
must allocate nothing, and a `waiting` bench must still fail, so it is noticed when it starts to pass.
The rows from `transition` to `blob` run stub cards (one test spell with a vanilla face); `real_game`,
`real_game_autopay`, `real_cmdr_game` and the search-sim rows play compiled real cards from the pinned
card-data release (see [comparison](compare.md#not-like-for-like)).

## Cadence and budgets

The gate holds the bench. Its `bench` group runs `bench-regress` (`tools/bench/regress.py`) in the merge queue, not in the
pull request set, and skips when the diff touches nothing the bench builds: it measures every gated row under Callgrind (`Ir` only) on the release profile and fails when a
row is more than its tolerance over the committed baseline (mode `{mode}`, tolerance {tolerance}% on
every row; the gated rows are the baseline's `gate.rows` and `tools/bench/gate-rows.json`: {rows}).
It is one-sided: a row that got cheaper passes with no baseline edit, so pages and baseline move only
on a refresh (`python3 tools/bench/refresh.py`, owner-approved), which re-measures the whole suite and
re-makes every page. The main-only `report` workflow runs the full suite and prints its comparison
against the baseline ([14](../hld/14-speed-alloc.md#regression-gate)).
'''

# The number audit of the bench pages and articles: how each number is kept. Figures that moved are
# generated (page.py, "Moved since the previous baseline"); this text carries none.
AUDIT = r'''Every published gaussian number is generated from the committed JSON at one baseline and listed in
[`bench-manifest.json`](../hld/spec/bench-manifest.json) with its source file, row, counter, commit and
the command that re-makes it; each generated page ends with that provenance.

How each number is kept:

| Kind | Kept by | Check |
|---|---|---|
| bench pages ([how fast](README.md), [methods and data](methods.md)) | `tools/bench/page.py` from the four JSON files | `page.py --check` |
| [article 09](../blog/09-search-copy-undo-playout.md), [article 11](../blog/11-anatomy-of-a-reference-server.md) | `tools/bench/article_charts.py`, into `<!-- gen:... -->` blocks and `docs/blog/img/` | `article_charts.py --check`, run by `page.py --check`; it also fails when a design page no longer states a constant the article quotes |
| [analytics](../analytics.md), [roadmap](../roadmap.md) | `tools/analytics/analytics.py`, `tools/site/roadmap.py` (the speed measure through a `from` rule) | their own `--check` |
| a number on any other page under `docs/` | its author | `page.py --check`: beside a bench name or the word "instructions" it must be a manifest value, or its line must say `measured at <commit>` |
| the whole set | `python3 tools/bench/refresh.py` at one commit | every file it writes must name the same commit and build, and the binary measured must be the one it built |

## Not re-measured, and why

| What | Why |
|---|---|
| gorge and dirac rows | kept at the `[gorge]` pin of `tools/spike/pins.toml`; their drivers are untracked copies, so they are not reproducible from this repository, except the two gate rows whose benchmark source is public at the pin (`reproducible` in [`bench-reference.json`](../hld/spec/bench-reference.json)) |
| dirac's halves of the search sim and the scaling sweep, and its Commander-pod profile | the same pin and drivers; `search_sim.py --gaussian-only` and `scale.py --engine gaussian` keep them |
| `decisions_per_turn` | carried from an earlier count of the pass-only game by `regress.py --refresh`; no bench reports it, so it is labelled carried wherever it is used |
| the fixed game's decision counts (posed decisions by kind) | carried in `bench-search-sim.json`; the refresh re-counts its common decisions and fails if they moved |
| the history rows of earlier baselines | dated records of their own commits; rows before #283 ran cargo's default release settings and are marked |
'''
