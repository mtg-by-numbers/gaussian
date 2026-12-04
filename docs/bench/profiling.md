# Profiling tools

Which profiler answers which question on gaussian, the exact commands, what each tool cannot see, and when a run needs a quiet machine. Build profilers' binaries with `cargo build --profile profiling` (fat link-time optimisation, one codegen unit, `debug = "line-tables-only"`): it produces the same machine code as `release` while keeping DWARF line tables so symbols and inlined frames resolve. Published numbers never come from `profiling`.

```mermaid
flowchart LR
  Q{"What question?"} -->|where Ir goes| CG["Callgrind"]
  Q -->|cycles or IPC| PS["perf stat"]
  Q -->|hot stacks, time| PR["perf record"]
  Q -->|heap or churn| DH["DHAT / Massif"]
  Q -->|sim cache misses| CC["Callgrind cache"]
  Q -->|record layout| SZ["Struct sizes"]
  Q -->|code bloat| BL["llvm-lines / bloat"]
  Q -->|suite or sweep| GX["gaussian tools"]
  Q -->|whole Commander games| CM["Commander games"]
```

The whole table: [Commander game profiles](commander-games.md) measures one four-seat M1 table phase by phase, symbol by symbol.

## Callgrind

**Question it answers.** Where deterministic machine instructions (`Ir`) go by symbol, both self (excluding callees) and inclusive (including callees), and how cost splits across explicit phases of a driver loop.

**Command.** Build with `--profile profiling`, pin scratch under `target/bench-scratch/` (never `/tmp`), run with a fixed environment so stack layout does not shift, and difference two counts as `tools/bench/run.py` does:

```sh
PATH="$HOME/.cargo/bin:$PATH" CARGO_BUILD_JOBS=8 nice -n 19 \
  cargo build --profile profiling -p gx-bench --bin gx-bench

mkdir -p target/bench-scratch/cg
env -i PATH=/usr/bin:/bin valgrind --tool=callgrind --cache-sim=no --vgdb=no \
  --callgrind-out-file=target/bench-scratch/cg/lo.out \
  ./target/profiling/gx-bench transition 1000 4
env -i PATH=/usr/bin:/bin valgrind --tool=callgrind --cache-sim=no --vgdb=no \
  --callgrind-out-file=target/bench-scratch/cg/hi.out \
  ./target/profiling/gx-bench transition 5000 4

callgrind_annotate --auto=no --threshold=100 --show-percs=no target/bench-scratch/cg/hi.out
callgrind_annotate --auto=no --threshold=100 --show-percs=no --inclusive=yes target/bench-scratch/cg/hi.out
```

To skip start-up and measure only one entry point, combine `--collect-atstart=no` with `--toggle-collect` (glob-matched against the demangled symbol):

```sh
env -i PATH=/usr/bin:/bin valgrind --tool=callgrind --cache-sim=no --vgdb=no \
  --collect-atstart=no --toggle-collect='*Table*play*' \
  --callgrind-out-file=target/bench-scratch/cg/play.out \
  ./target/profiling/examples/xengine --decks DIR --games 60
```

**Per-phase pattern.** Under fat LTO and one codegen unit, helper calls inline into the main loop. To attribute inclusive `Ir` cleanly across phases (for example `phase_reset`, `phase_start`, `phase_policy`, `phase_engine` in a game driver), wrap each phase in a small `#[inline(never)]` function inside the driver binary and read its inclusive entry with `callgrind_annotate --inclusive=yes`. When parsing inclusive output, take the maximum per symbol rather than summing file-split sub-entries so inlined callers are not double-counted.

**What it cannot see.** Wall-clock time, real cycles per instruction, branch-misprediction penalties, out-of-order stalls, TLB or DRAM latency, and multi-core memory contention. Callgrind also counts each step of a block copy (`rep movs`, `rep stos`) as one instruction where the hardware counter counts the instruction about once.

**Quiet machine.** Not needed. Callgrind is a deterministic simulator whose `Ir` count does not move under host load.

## `perf stat`

**Question it answers.** Real hardware counter totals per unit on the host CPU: retired instructions, cycles, IPC, branches and branch misses, L1 instruction and data cache misses, data TLB misses, and last-level cache misses or memory fills.

**Command.** User-space hardware counters require `perf_event_paranoid` at most `1` (check `/proc/sys/kernel/perf_event_paranoid`). Pin the process to one core with `taskset`, run small counter groups so the PMU does not multiplex, and difference two counts:

```sh
cat /proc/sys/kernel/perf_event_paranoid   # must be <= 1 for :u counters without root

taskset -c "$(($(nproc) - 1))" perf stat -x, \
  -e task-clock,cycles:u,instructions:u,branches:u,branch-misses:u \
  ./target/release/gx-bench transition 1000 4

taskset -c "$(($(nproc) - 1))" perf stat -x, \
  -e task-clock,L1-dcache-loads:u,L1-dcache-load-misses:u,L1-icache-load-misses:u,dTLB-load-misses:u \
  ./target/release/gx-bench transition 5000 4

taskset -c "$(($(nproc) - 1))" perf stat -x, \
  -e task-clock,LLC-loads:u,LLC-load-misses:u \
  ./target/release/gx-bench transition 5000 4
```

`tools/bench/hw.py` automates this counter set in non-multiplexed groups, drops events the host kernel does not expose, and prints differenced medians and spreads per unit:

```sh
python3 tools/bench/hw.py --only transition@4,search_mark@4 --pin "$(($(nproc) - 1))"
```

**What it cannot see.** Which function, inlined callee, or source line caused the cycles or misses, call stacks, and heap allocations.

**Quiet machine.** Required for `cycles:u`, IPC, cache and TLB misses, and wall clock (pin the core, take the shared lock, and check load first). User-mode `instructions:u` alone is insensitive to host load.

## `perf record` and flamegraphs

**Question it answers.** Where real hardware cycles (or sampled events) are spent across call stacks and inlined functions on the host CPU.

**Command.** Build with `--profile profiling` so DWARF line tables resolve inlined frames, sample with `--call-graph dwarf` (optimised binaries omit frame pointers), pin to one core, and inspect with `perf report --inline` or fold into a flamegraph SVG under `target/bench-scratch/`:

```sh
mkdir -p target/bench-scratch/perf
taskset -c "$(($(nproc) - 1))" perf record -F 4999 --call-graph dwarf \
  -o target/bench-scratch/perf/perf.data -- \
  ./target/profiling/gx-bench real_cmdr_game 500 4

perf report --inline --stdio -i target/bench-scratch/perf/perf.data

perf script --inline -i target/bench-scratch/perf/perf.data \
  | inferno-collapse-perf \
  | inferno-flamegraph > target/bench-scratch/perf/flame.svg
```

`tools/bench/startup.py` and `tools/bench/gameprof.py` run this recording step and write flamegraph SVGs directly into their scratch directories without needing external flamegraph scripts.

**What it cannot see.** Exact deterministic counts (statistical sampling has skid and variance), very cold paths below the sampling rate, and exact setup cancellation unless you filter to the measured root frame.

**Quiet machine.** Required. Pin to one core, take the shared lock, and check load first so scheduler preemption and shared-cache interference do not distort cycle shares.

## Valgrind DHAT and Massif

**Question it answers.** Heap allocation counts, total and peak live bytes, short-lived churn, allocation call stacks, and memory footprint over time. Core crates (`gx-state`, `gx-view`, `gx-core`, `gx-prog`) never allocate; DHAT and Massif target start-up, card loading, edge crates, `xengine`, and `gx-server`.

**Command.** Build with `--profile profiling` so every allocation stack carries source lines, and keep outputs under `target/bench-scratch/`:

```sh
mkdir -p target/bench-scratch/heap

valgrind --tool=dhat --dhat-out-file=target/bench-scratch/heap/dhat.out \
  ./target/profiling/examples/xengine --decks DIR --games 0

valgrind --tool=massif --massif-out-file=target/bench-scratch/heap/massif.out \
  ./target/profiling/examples/xengine --decks DIR --games 0
ms_print target/bench-scratch/heap/massif.out
```

Pass `--stacks=yes` to Massif to include thread stacks, or `--pages-as-heap=yes` to capture page-level mappings alongside `malloc`. Open `dhat.out` in Valgrind's `dh_view.html` viewer for full allocation-site sorting.

**What it cannot see.** Wall-clock time, CPU cycles, cache-miss latency, or internal padding inside static or stack-allocated buffers (`Store`, `Derived`, `Scratch`). Both tools run slowly under dynamic binary instrumentation and are single-process diagnostics.

**Quiet machine.** Not needed. Heap totals and allocation trees are deterministic for a fixed input and seed.

## Callgrind cache simulation

**Question it answers.** Which symbols and loops drive simulated L1 data (`D1mr`, `D1mw`) and last-level (`DLmr`, `DLmw`, `ILmr`) misses under Callgrind's fixed cache model, reproducibly on any host.

**Command.** Enable `--cache-sim=yes` (the default of `tools/bench/run.py` when `--no-cache-sim` is not passed) and show the miss columns in `callgrind_annotate`:

```sh
mkdir -p target/bench-scratch/cache
env -i PATH=/usr/bin:/bin valgrind --tool=callgrind --cache-sim=yes --vgdb=no \
  --callgrind-out-file=target/bench-scratch/cache/cg.out \
  ./target/profiling/gx-bench search_mark 500 4

callgrind_annotate --auto=no --threshold=100 --inclusive=yes \
  --show=Ir,D1mr,D1mw,DLmr,DLmw target/bench-scratch/cache/cg.out
```

**What it cannot see.** The real host CPU's cache geometry, hardware prefetchers, out-of-order memory-level parallelism, TLB misses, DRAM bandwidth, or multi-core coherence. Simulated misses are advisory only and never gate; confirm real cache behaviour with `perf stat` and `tools/bench/hw.py`.

**Quiet machine.** Not needed. The cache simulator is deterministic.

## Struct sizes

**Question it answers.** Exact byte size, alignment, field offsets, and padding of `Store`, `Derived`, `Scratch`, and every record in the layouts.

**Command.** Source-level const asserts (`crates/gx-state/src/store.rs`, `fork.rs`, `journal.rs`) and layout tests pin every record and region at compile and test time, `tools/spike/layout.py` checks the TOML specs against the docs, and `gx-bench --sizes` prints the compiled four-seat and eight-seat totals:

```sh
PATH="$HOME/.cargo/bin:$PATH" cargo test -p gx-state --test layout_records --test smoke
python3 tools/spike/layout.py --check
./target/release/gx-bench --sizes
```

For an ad-hoc dump of every field offset and padding hole inside a crate, `-Zprint-type-sizes` may be run locally on a nightly toolchain as a report-only inspection (never required by CI and never committed; the workspace pins stable Rust):

```sh
RUSTFLAGS="-Zprint-type-sizes" cargo +nightly check -p gx-state
```

**What it cannot see.** Dynamic heap usage, how often a cache line is actually touched at runtime, or instruction and cycle costs.

**Quiet machine.** Not needed. Sizes are static compile-time facts.

## `cargo-llvm-lines` and `cargo-bloat` (later)

**Question it answers.** Which generic functions produce the most LLVM IR lines (monomorphisation bloat and compile time) and which crates or symbols occupy the most `.text` bytes in the linked binary (instruction-cache footprint). Marked **later**: neither subcommand is installed in CI or wired into the gate yet.

**Command.** Once installed locally (`cargo install cargo-llvm-lines cargo-bloat`):

```sh
PATH="$HOME/.cargo/bin:$PATH" cargo llvm-lines -p gx-core --lib
PATH="$HOME/.cargo/bin:$PATH" cargo bloat --profile profiling -p gx-bench --bin gx-bench --crates
PATH="$HOME/.cargo/bin:$PATH" cargo bloat --profile profiling -p gx-bench --bin gx-bench -n 30
```

**What it cannot see.** Execution frequency or runtime cost: a large cold error-formatting function ranks high in `.text` size even if the hot loop never calls it.

**Quiet machine.** Not needed. Both inspect build outputs statically.

## Profile-guided optimisation

**Question it answers.** How much of what is left is code layout rather than algorithm: which branch is the common one, which call sits on the hot path, which copy of a generic to inline. Fat link-time optimisation (`Cargo.toml`) equalises the cross-crate calls but cannot know a game's branch frequencies; a second build compiled from a recorded profile can. It is a throughput build, not a measurement: nothing here writes a baseline, a gated row or a published number.

**Command.** `tools/bench/pgo.sh` builds with `-Cprofile-generate` under `target/pgo-gen`, plays the training set, merges the `.profraw` files with `llvm-profdata merge` (rustup's `llvm-tools` component of the pinned toolchain), builds with `-Cprofile-use` under `target/pgo` and prints the binary. `--dry-run` prints that whole plan without running it.

```sh
tools/bench/pgo.sh                                     # prints target/pgo/release/gx-bench
tools/bench/pgo.sh --measure                           # Callgrind Ir of the measure corpus, release against PGO
perf stat -e instructions:u,cycles:u target/pgo/release/gx-bench real_cmdr_whole 300 4
```

The training set is fixed seeds and Oracle ids only, no card names and no list files: `real_cmdr_whole` (whole four-seat Commander games on the pinned id decks), `--random-game` at seeds 1..300, and every gated row of `tools/bench/regress.py` at both of its `tools/bench/run.py` COUNTS. The measure corpus runs seeds 5001..5400, disjoint from training, so a measured game is never one the profile saw. Profiles are build products under `target/` and are never committed: a stale profile silently loses the gain, so `pgo.sh` clears the profile directory on every run.

**Measured** on one x86-64 host (Callgrind 3.26.0, no cache simulation; rustc 1.98.0; the release profile as the reference). Whole-run `Ir` of the two game corpora:

- 400 seeded games, seeds 5001..5400: 33,630,913,865 release, 29,173,433,365 PGO, -13.3% (measured at `81c1048b`).
- 50 whole four-seat Commander games, pinned id decks: 21,265,075,811 release, 18,612,848,618 PGO, -12.5% (measured at `81c1048b`).

`Ir` per unit of the gated rows, release against PGO (measured at `81c1048b`): `transition@8` 7,196.7 against 7,098.3 (-1.4%), `legal@8` 2,494.0 against 2,462.0 (-1.3%), `search_mark@4` 20,333.0 against 19,662.2 (-3.3%), `search_mark@8` 23,765.2 against 22,955.6 (-3.4%), `derive_dirty1@8` 2,252.0 against 2,200.0 (-2.3%), `fork@4` 74,557.7 against 74,530.3 (level), `real_cmdr_game@4` 22,426.7 against 21,397.0 (-4.6%), `trigger_wipe@4` 606,942.2 against 532,371.2 (-12.3%), `blob@4` 2,234,209.0 against 1,952,292.0 (-12.6%), `replace_choice@4` 9,414.0 against 10,847.0 (+15.2%).

The gated rows move in both directions: the profile is chosen for whole games, so a stub-card microbench can get the code layout for a path a game never takes, and `replace_choice@4` pays for it. That, and a profile that moves with every code change, is why the gate ([14 speed and allocation](../hld/14-speed-alloc.md)) keeps building the release profile and why the pins bot never measures a PGO binary. A throughput run that takes a binary path opts in instead: `tools/bench/hw.py --bin target/pgo/release/gx-bench`, `tools/bench/gameprof.py --gx-bench target/pgo/release/gx-bench`, or a self-play or soak script that calls `gx-bench` itself.

**What it cannot see.** Cycles, cache behaviour, or a gain that holds on another microarchitecture: the profile is tuned for the paths these games take and for the host that trained it, and a different CPU's inlining trade-offs can move the result. Confirm with `perf stat` on a quiet machine (`tools/bench/hw.py`), never with Callgrind alone.

**Quiet machine.** Not needed to build or to count `Ir`; the hardware counters of any comparison run are timed work and need the discipline under "Rules" below.

## The gaussian tools

**Question it answers.** End-to-end instruction counts, regression gating, board-scaling slopes, hardware counter sweeps, layout sizes, start-up breakdown, and whole-game real-card profiling tailored to gaussian's binaries and schemas.

<details>
<summary>Full table: gaussian profiling and bench tools, 10 rows</summary>

| Tool | Status | Question it answers | Command | Quiet machine? |
|---|---|---|---|---|
| `tools/bench/pgo.sh` | landed | A profile-guided build from fixed-seed games, and its `Ir` against the release build on unseen seeds | `tools/bench/pgo.sh [--measure]` | No (Callgrind) |
| `tools/bench/run.py` | landed | Differenced Callgrind `Ir`, simulated misses, and top symbols across the `gx-bench` suite (with `perf` fallback) | `python3 tools/bench/run.py [--only NAME@SEATS] [--no-cache-sim]` | No (Callgrind) |
| `tools/bench/regress.py` | landed | One-sided merge gate: compares gated rows (`Ir` only) against `docs/hld/spec/bench-baseline.json` | `python3 tools/bench/regress.py --report` | No |
| `tools/bench/scale.py` | landed | How cost grows along board axes (permanents, effects, triggers, replacements, graveyard, seats), with linear slopes | `python3 tools/bench/scale.py --gaussian-only` | No |
| `tools/bench/hw.py` | landed | Differenced hardware counters and wall clock via `perf stat` in non-multiplexed groups, plus multi-process throughput | `python3 tools/bench/hw.py --only NAME@SEATS --pin CPU` | Yes |
| `gx-bench --sizes` | landed | Compiled byte sizes of `store`, `derived`, and `scratch` for four-seat and eight-seat layouts | `./target/release/gx-bench --sizes` | No |
| [Byte ledger](../hld/01-store-identity-zones.md#byte-ledger) | landed | Canonical record-by-record byte ledger in doc 01, backed by `docs/hld/layouts/*.toml` | `python3 tools/spike/layout.py --check` | No |
| `tools/bench/startup.py` | landed | Start-up cost of `xengine --games 0`, split into parts by `perf record` and Callgrind, plus sweep-floor reconciliation | `python3 -I tools/bench/startup.py --decks DIR` | Yes (timed steps) |
| `tools/bench/gameprof.py` | landed | Whole-game real-card profile: phase split (`phase_reset`, `phase_start`, `phase_policy`, `phase_engine`), `--kinds` histogram, `perf stat`, flamegraph | `python3 -I tools/bench/gameprof.py --decks DIR` | Yes (timed steps) |
| `tools/bench/heap.py` | landed | Heap and RSS of the xengine driver: DHAT totals, peak and live-at-exit bytes, top peak allocation sites, a Massif cross-check, and peak RSS | `python3 -I tools/bench/heap.py --decks DIR` | Yes (RSS step; DHAT counts are deterministic) |

</details>

**Per-game set-up.** A whole-game run over deck lists (`gx-bench --decks ... --play N`) links its four lists once per table, not once per seed: `real_cmdr::link::table::play` clones the per-table facts for each seed and takes the compiled program back from the finished world to seat the next. A seed after the first costs about 9.3 million instructions, where a link per seed cost about 37.6 million (measured at `a48c56c0`, `--decks 001 002 004 005 --standins --turns 8`, differencing a 36-seed and a 1-seed run). So a profile of one seed is mostly the table's one-time link and card load, and a profile of many seeds is mostly play; difference two seed counts, as the suite does, to see play alone. The gated `real_cmdr_game` rows never call `play`, so this does not move them.

**What they cannot see.** Each script inherits the blind spots of its underlying backend: Callgrind scripts (`run.py`, `regress.py`, `scale.py`) do not measure real cycles or wall time; `hw.py` does not attribute cycles to symbols; layout checks do not measure dynamic working set. Note that `gx-ledger` (`crates/gx-scenario/bin/ledger.rs`) is the **CR compliance ledger** that runs rules scenarios and records rule status, not a performance tool.

**Quiet machine.** Not needed for `run.py` (Callgrind), `regress.py`, `scale.py`, `gx-bench --sizes`, or layout checks. Required for `hw.py` and the timed `perf stat` / `perf record` steps of `startup.py` and `gameprof.py`.

## Rules

- **Instruction counts gate, time explains.** Deterministic Callgrind `Ir` is the regression gate ([14 speed and allocation](../hld/14-speed-alloc.md)). Hardware counters, IPC, and wall clock explain why real-hardware time moves and guide structural work.
- **Published builds only.** Published numbers come only from optimised `--release` builds, tagged by the exact commit and built at publish time. Never publish numbers taken from `--profile profiling`, debug builds, or dirty working trees.
- **Timed-run discipline.** Every timed run (`cycles:u`, wall clock, cache-miss rates, or `perf record`) pins to a core with `taskset`, serialises through the shared lock file, and checks host load before starting:

```sh
flock "$HOME/.cache/gx-perf-quiet.lock" sh -c '
  awk -v n="$(nproc)" '\''{ exit ($1 / n <= 0.1) ? 0 : 1 }'\'' /proc/loadavg \
    || { echo "host busy: load1 / nproc > 0.1" >&2; exit 1; }
  taskset -c "$(($(nproc) - 1))" "$@"
' _ perf stat -x, -e task-clock,cycles:u,instructions:u ./target/release/gx-bench transition 5000 4
```

- **Workspace scratch only.** Keep Callgrind, `perf.data`, DHAT, Massif, and flamegraph outputs under `target/bench-scratch/` (or `GX_BENCH_SCRATCH`), never `/tmp`.
- **Tools not to use here.** `perf c2c` is not useful for single-threaded processes: gaussian's core engine and bench loops run single-threaded on one core with no shared mutable state across threads. `gx-ledger` is the CR compliance ledger, not a performance tool.
