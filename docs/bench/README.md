# Benchmarks

gaussian counts speed in instructions, never in wall time
([14](../hld/14-speed-alloc.md)). This section holds the bench suite's method; the numbers are on
[results](results.md), and the reference engines are on [comparison](compare.md). Both pages are
generated from [`bench-baseline.json`](../hld/spec/bench-baseline.json), so a number lives in one place.
The [search sim](search-sim.md) page defines one search simulation on the real-card game, runs it on gaussian and
on dirac, and shows each engine's path stage by stage (generated from
[`bench-search-sim.json`](../hld/spec/bench-search-sim.json)). The [scaling](scaling.md) page sweeps the board
(permanents, continuous effects, triggers, replacement effects, graveyard and exile, seats) on both engines, fits
how the cost of one decision grows, and names where gaussian's grows though nothing changed (generated from
[`bench-scaling.json`](../hld/spec/bench-scaling.json); `python3 tools/bench/scale.py` runs it, and its `scale_*`
benches stay out of the committed baseline). The [comparison](compare.md) opens with one engine-to-engine table; [results](results.md) describes every
bench in a player's words, grouped by what it stands for.

Every number on these pages comes from an optimised build: gaussian's release profile (fat
link-time optimisation, one codegen unit, the workspace `Cargo.toml`), and the reference engines'
default Go build (optimised; each driver's build settings are recorded in
[`bench-reference.json`](../hld/spec/bench-reference.json)). Each page states its commit and build in
one line near the top, and `python3 tools/bench/page.py --check` fails when a page, a chart, a
generated block of an article, or a typed "`bench` N" on a hand-written page disagrees with the JSON.

## How to read these numbers

> - **Instruction count.** How many machine instructions the measured code executes, counted by a
>   simulator (Callgrind `Ir`) or the processor's own counter. Unlike time, it is the same on every run
>   and every machine load, so a change of a few percent is real, not noise.
> - **Per unit.** Each bench runs its body at two counts and divides the difference by the difference in
>   units, so start-up and setup cancel. The unit is named per bench: one decision, one action tried,
>   one copy, one event.
> - **Four and eight seats.** Four is a Commander pod, the design's main case; eight shows how a cost grows
>   with seats. A cost that barely moves (`transition`, `legal`) does not scale with the table.
> - **0 allocations.** The measured body ran under a checking allocator that counts every heap
>   allocation; 0 means none at all, every iteration.
> - **Two counters.** Callgrind `Ir` is the primary number; `perf stat -e instructions:u` is the fallback.
>   They read close on ordinary code, but Callgrind counts every step of a block copy
>   (`rep movs`, `rep stos`) where the processor counts it about once, so copy-heavy benches (`fork`,
>   `search_fork`) read many times higher under Callgrind ([results](results.md#copies-count-differently)). Compare a counter only with itself.
> - **Rough time on one core.** An estimate, assuming a modern core retires 1 to 3 instructions per
>   cycle at about 3 GHz: 1 million instructions take roughly 0.1 to 0.35 ms. Cache misses and block
>   copies move it; the count is the measurement, the time is only a rule of thumb.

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
| new baseline | `run.py --backend perf --out P.json`, then `run.py --fallback P.json --out docs/hld/spec/bench-baseline.json`, then `python3 tools/bench/page.py`; `run.py` does not write `decisions_per_turn` (a property of the pass-only workload, not a count), so carry that key over from the previous baseline |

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
