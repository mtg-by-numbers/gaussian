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

![How a bench number is taken: the gx-bench binary runs at n_small and n_large, Callgrind counts both, the difference per unit goes to bench.json, and page.py lays out the results](img/flow-how-a-number-is-taken.svg)

Each bench is a plain function in `crates/gx-bench`: it builds its setup, then runs its measured
body n times under the armed checking allocator. `tools/bench/run.py` runs it at two counts and
divides the difference by the difference in units, so process start and setup cancel.

| Step | Command |
|---|---|
| run the suite | `python3 tools/bench/run.py` (writes `.spike/bench/bench.json`) |
| one bench | `python3 tools/bench/run.py --only transition@4` |
| head against a base | `python3 tools/bench/run.py --compare docs/hld/spec/bench-baseline.json` |
| re-render the pages | `python3 tools/bench/page.py` (every generated page, chart and manifest row) |
| build the site | `python3 tools/site/build.py .spike/site` (one HTML page per markdown file under `docs/`) |
| print a saved run | `python3 tools/bench/run.py --show FILE.json [--compare OLD.json]` |
| one bench by hand | `cargo run --profile measured -p gx-bench --bin gx-bench -- transition 5000 4` |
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

## Continuous soak

`GX_SOAK_DIR=DIR play runs/continuous.toml` plays the batched runner forever, so the next
class of bad game shows up within minutes of the merge that causes it, and every bad game
leaves a bundle that replays it. Run it as a local service at nice 19; it is not part of CI.

A cycle is one table, one seat order and `batch` seeds. The tables rotate, one per cycle, and
each keeps its own next seed. When the commit changed since the last start, the first
`rebase_seeds` seeds of every table and order play again before the cursor moves on. After
each block, the evidence is written, then the rows are appended to `out`, then the cursor
(commit, position, `out`'s length, next seeds) is saved by an atomic rename. A start cuts
`out` back to the length the cursor names, so a killed run never leaves a torn row. A
`STOP` file in `GX_SOAK_DIR` (or `stop_after_games` in a test) finishes the game each worker is
playing, writes the whole rows and the cursor, and exits 0.

A game is bad if it ends `deccap`, `panic` or `error`, if the play loop allocates outside a
signed-off scope, or if its replay differs. Every `replay_every`th ended game is played twice
more with a recording; the first must give the played game's hash and outcome, and the two
must give the same journal rows and chain hash.

Each bad game writes `evidence/<signature>/<commit>-<table>-<order>-<seed>/`:

FOLD: Full numbers: the eight files of a bundle, 8 rows
| File | Contents |
|---|---|
| `repro.toml` | a run file for that one game; `play repro.toml` plays it and its `[expect]` states the bad outcome |
| `meta.json` | commit, toolchain, run file, table, order, seed, seats, outcome, decisions, turns, wall time |
| `events.log` | the `Full` journal rows: chain hash, first row index and row count (little-endian u64 each), then the 16-byte rows |
| `state.blob` | the store at the end of the game (at the panic, for a panic), as the state blob encodes it |
| `replay.txt` | the chain hash refolded over `events.log`: `match` and the hash, or `unchecked` and why (a wrapped ring lost its first rows) |
| `decisions.tsv` | index, turn, seat, decision kind, topic, option count, chosen code (`-` when unanswered), game hash after it; all of a loop, else the last 2,000 |
| `panic.txt` | panics only: message, site and backtrace |
| `cycle.txt` | loops only: the start and length of the shortest repeating window (period under 40, repeating for over five periods), or `none` |

The signature is the outcome plus its site: `panic:file:line`; `loop:k<kind>t<topic>n<options>:p<period>`
(the decision at the cycle start and the period) or `loop:nocycle`; `error:<message>`; `alloc`;
`replay:hash`, `replay:ev<kind>` (the first journal row that differs) or `replay:chain`.
The first five bundles per signature and commit are kept; every bad game is a line of
`evidence/index.jsonl`, with the bundle's path or `counted`. A signature never seen prints
`NEW-SIGNATURE <sig> <path>` on stdout, and a full directory (`evidence_max_mb`) prints
`EVIDENCE-FULL` once and counts from then on.

To replay a bundle, run `play repro.toml` from inside it (it needs the repository for the
deck lists, or `GX_DECKS_DIR`). To look closer, read `decisions.tsv` beside the panic or the
cycle, and the last rows of `events.log`.

## Cadence and budgets

The bench runs on main once a day, at 07:00 UTC, when the operator's daemon dispatches the `pins` workflow,
in 30-minute jobs (the one exception to the 10-minute rule); no pull request is measured or waits for it. A failed
run stops merging until a re-run on a newer main passes. A hand run of the full gate measures the gated
rows too (`gh workflow run gate --ref main -f bench=true`).

`bench-regress` measures every gated row under Callgrind (`Ir` only) on the measured profile and fails when a
row is more than its tolerance over the committed baseline (mode `{mode}`, tolerance {tolerance}% on
every row; the gated rows are the baseline's `gate.rows` and `tools/bench/gate-rows.json`: {rows}).
It is one-sided: a row that got cheaper passes with no baseline edit.

Each `pins` run re-measures the
whole suite and rewrites the baseline, the pages and history.json in its own pull request (a gated row over
tolerance keeps its old pin and turns the run red; the daemon then searches the merges since the pin for the
one that raised it and files an issue naming it). `python3 tools/bench/refresh.py` re-makes everything at one commit by
hand ([14](../hld/14-speed-alloc.md#regression-gate)).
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
| [article 09](../blog/09-search-copy-undo-playout.md), [17: worked example](../hld/17-wire-protocol.md#worked-example-the-life-of-one-answer) | `tools/bench/article_charts.py`, into `<!-- gen:... -->` blocks and `docs/blog/img/` and `docs/hld/img/` | `article_charts.py --check`, run by `page.py --check`; it also fails when a design page no longer states a constant the article quotes |
| [policy cost](../policy-cost.md) | `tools/bench/policy_cost_page.py` from [`bench-policy-cost.json`](../hld/spec/bench-policy-cost.json) (a `policy_cost.py` run, adopted with `--publish`), into `<!-- gen:... -->` blocks and `docs/img/policy-cost.svg` | `policy_cost_page.py --check`, run by `page.py --check` |
| a baseline row quoted in prose or an article | a `pin` comment pair around the value (syntax in the docstring of `tools/bench/prose_pins.py`), checked against [`history.json`](history.json); `now` pins are rewritten by `page.py` | `prose_pins.py --check`, run by `page.py --check` |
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

# The measurements no bot re-takes, each with its commit and date. The reference engines' rows, dirac's halves
# of the search sim and of the scaling sweep, and gaussian's halves of those two were last assembled on this
# date (bench-reference.json, bench-search-sim.json and bench-scaling.json, all in af508f8c9a).
REFERENCE_TAKEN = "2026-11-30"
# The wall-clock head-to-head (docs/reports/wall-clock-2026-12-02.md): hand-run once on a quiet 32-core box.
WALL = {"date": "2026-12-02", "gaussian": "bc2e185226", "cantrip": "bf480c7c26",
        "report": "../reports/wall-clock-2026-12-02.md"}
WALL_NOW = ("140.5 four-seat Commander games a second on one worker, measured at `51f894bb35` (2026-12-04, "
            "[scaling to 32 cores](../reports/scaling-32.md)); a two-seat game in 698 us on one core, measured at "
            "`bc2e185226`, against cantrip's 9,432 us, measured at `bf480c7c26`")
WALL_REMAKE = ("to measure on a quiet box: `cargo run --release -p gx-bench --bin play -- runs/m1-soak.toml` at two "
               "seed ranges, timed; the two-seat run is `perf-compare.sh run` as the "
               "[runbook](../../tools/xengine/runbook.md) sets it up")

# The other engines' instruction counts, hand-run as a sandboxed user (logs and scripts in the run's scratch directory).
ENGINES_AT = {"date": "2026-12-19", "gaussian": "6858d2f0a2", "cantrip": "9163f83f1a", "mtg-kernel": "30572d5f13"}
ENGINES = r"""## How does gaussian compare with cantrip and mtg-kernel?

**Inside the engine, on the same two-seat games, gaussian spent 13.8M instructions a game against cantrip's 203M: 15x fewer, measured at `6858d2f0a2` and `9163f83f1a` on 2026-12-19.** On a Burn list with one card swapped for lands, which both play, the gap is 5.5x. mtg-kernel cannot play these decks; on its own Burn mirror its whole process spent 186M a game against gaussian's 10.8M in the engine (14.9M whole) on the same list, measured at `30572d5f13` and `6858d2f0a2`. No wall time was taken (the machine was loaded); the 2026-12-02 row is stale.

[cantrip](https://github.com/cantrip-rs/cantrip-rs) and [mtg-kernel](https://github.com/mtg-kernel/mtg-kernel) are rules engines written in Rust, built unmodified from their public source and run only as a sandboxed user with no network. gaussian deals and cantrip plays the same start lines through gaussian's adapter ([`tools/xengine/third-party`](../../tools/xengine/third-party/README.md)); both answer with the same seeded random draw over the canonical options, so the games are identical (300 of 300 matched on each pair). mtg-kernel plays only its own catalog decks with its own shuffle, driven through its public session API (the raw step function beneath it was not measured) by a uniform draw over its legal actions.

| Two seats, one core, random policy: instructions per game, in the engine (Callgrind) / whole process (hardware counter) | gaussian, fat LTO | cantrip, its release profile, no LTO (fat LTO) | mtg-kernel, its release profile, thin LTO |
|---|---:|---:|---:|
| 40-card mono white against mono blue (12-02's pair 1), the same 300 games, measured at `6858d2f0a2`, `9163f83f1a` | 13.8M / 17.4M | 203M / 555M (192M / 511M) | cannot play these decks |
| mtg-kernel's 60-card Burn mirror, own shuffles, measured at `6858d2f0a2`, `30572d5f13` | 10.8M / 14.9M | lacks 1 of its 12 cards | 186M (284M in its full session) |
| That Burn list with 4 basic lands for that card, the same 300 games, measured at `6858d2f0a2`, `9163f83f1a` | 9.8M / 13.8M | 54M / 361M (51M / 331M) | not run |
| Wall time per game, pair 1, fixed policy, one quiet core, **stale**, measured at `bc2e185226`, `bf480c7c26` on 2026-12-02 | 698 us | 9,950 us (9,432 us) | not measured |

In the engine means Callgrind's `xe_engine_step` frame over games 21 to 60 of the same start lines: every deal and answer, without the adapter that turns each engine's requests into canonical options or the policy; most of cantrip's whole-process count falls outside that frame, in the adapter gaussian wrote. mtg-kernel's count is its whole process, since its driver only draws a number; its fast session is the allocation-light one its actors use, its full session the one its training wire uses. Peak memory over 300 games, measured at the same commits: gaussian 93 MB and cantrip 103 MB on pair 1, mtg-kernel 13 MB on Burn. Not like for like: a decision means different things on each engine (on pair 1, 181 canonical decisions a game for gaussian, 740 requests for cantrip; 140 for mtg-kernel on Burn), so the table is per game; mtg-kernel plays the same list, not the same games; the engines support different cards and rules; all three were built with rustc 1.98.0 (mtg-kernel pins 1.94.1). Wall time is to measure on a quiet box (load under 0.1 per core), as [the 12-02 report](../reports/wall-clock-2026-12-02.md) did.
"""
