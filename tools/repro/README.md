# Repro kit

One command per question, each ending with one verdict line, none over ten minutes.
Output lands under `.spike/repro/` in the worktree (gitignored); built binaries under
`~/.cache/gaussian/repro/<short sha>-<profile>/` with a `manifest.tsv`. Cargo runs at `nice -n 19`,
the job budget (`GX_JOBS`, else `CARGO_BUILD_JOBS`, else the default in `tools/lib/jobs.sh`). Every verb but `build` uses the manifest of the current HEAD and
builds it first when it is missing.

| Verb | Question | Verdict line |
|---|---|---|
| `build.sh [--out DIR] [--full] [--profile fast\|release]` | Build the bench binary, the `play` example and every test binary once (`--profile release`: the two bench binaries only) | `build: N binaries at SHA, manifest DIR/manifest.tsv` |
| `flake.sh CRATE TEST [N] [--load K]` | Does this test fail under load? | `flake: P/N passed, first failure at run R, log PATH` or `flake: N/N passed, no failure at load K` |
| `seed.sh SEED [--seats 4] [--turns N] [--timeout S]` | What does one four-seat game of this seed do? | `seed: SEED ended turns=T decisions=D winners=W hash=H in Ss` (a cap or timeout says so) |
| `cost.sh ROW@SEATS [--top 25]` | Where do a bench row's instructions go? | `cost: ROW@SEATS TOTAL Ir, top function NAME SHARE%` |
| `cpu.sh [--seconds 60] [--core C]` | Where does a four-seat Commander game spend its CPU, on one pinned core? | `cpu: http://127.0.0.1:PORT/ui/flamegraph` (pprof flame graph; `--no-serve` prints the profile path) |
| `fast.sh [--mode pgo\|pgo-native\|release\|native] [--check]` | What is the fastest `play` binary this commit builds, and does it play the same games? | `fast: PATH (MODE) at SHA[, same games as release]` |

`manifest.tsv` columns: crate, test target (or `bin:NAME` / `example:NAME` for release
binaries), absolute binary path, git sha.

## Examples

```sh
bash tools/repro/build.sh                          # once per commit; prints the cache dir
bash tools/repro/flake.sh gx-server tcp_game 20    # 20 runs, nproc/2 at once; first failing log kept
bash tools/repro/flake.sh gx-server tcp_game 40 --load 16
bash tools/repro/seed.sh 3                         # one game, stand-in decks, run file in .spike/repro/seed/
bash tools/repro/cost.sh real_cmdr_game@4 --top 15 # Callgrind, the gate's counter, inclusive Ir
bash tools/repro/cpu.sh --seconds 60            # perf on one pinned core, commander bot, pprof flame graph
bash tools/repro/fast.sh --check                   # PGO build trained by runs/pgo, then the same games as release
```

## Which profile

`build.sh`, `seed.sh` and `flake.sh` use the `fast` profile (`Cargo.toml`: inherits release, no LTO, 16
codegen units, incremental; binaries under `target/fast/`): they need a binary that runs, and it builds
in a fraction of fat LTO's time. `cost.sh` counts instructions the way the gate does, so it builds and
reads `release` (fat LTO, one unit) from its own `<sha>-release` directory; a `fast` binary is never read
for a count. `fast.sh` stays on `release`. The cache is keyed by profile so the two never mix.

## Notes

- `flake.sh` runs the test file's module of the crate's one test binary (`TEST::`, every test in
  `tests/TEST.rs`) per run, from the crate directory as cargo does. A failing run's log is kept at `.spike/repro/flake/CRATE-TEST/`.
- `seed.sh` writes a one-seed run file (`runs/README.md` has the format) and plays it with
  the `play` example on one worker. The runner records one row per finished game: a game
  that loops past the decision cap is reported with its turns and decisions; a hang inside
  one decision shows only the timeout. Exit 0 only when the game ended.
- `cost.sh` reuses `tools/bench/run.py`'s Callgrind call (fixed environment, scratch link)
  at the gate's larger count (once for whole-game rows; `--n` overrides), without cache simulation, and reads inclusive counts with
  `callgrind_annotate --inclusive=yes`. The full list is in `.spike/repro/cost/`; the
  verdict's top function is the first below the entry chain (under 99% of the total).
- `build.sh` (fast) strips debug info from test binaries (20 MB each instead of 120 MB; function names stay); `--full` keeps it for line numbers in backtraces. It keeps the cache dirs of this sha and one older sha. A cold build is about 12 minutes; later runs reuse cargo's cache.
- Exit codes: 0 verdict is clean, 1 a failure or a loop, 2 bad arguments.

## The fastest build

The release profile already builds with fat LTO and one codegen unit (`Cargo.toml`). `fast.sh` adds
the two options a profile cannot hold, since Cargo has no profile key for either:

| Mode | What it adds | Measured at `1958b659f` (one pinned core) |
|---|---|---|
| `release` | nothing: `cargo build --release` | 751 games a core-second on the R/G mirror, 148.5 four-seat Commander games |
| `native` | `-C target-cpu=native` | about 3% fewer instructions, no fewer cycles; runs only on CPUs like the build's |
| `pgo` (default) | profile-guided optimisation, trained by `runs/pgo/train-*.toml` | 23 to 32% more games a core-second, two-seat and four-seat |
| `pgo-native` | both | as `pgo`, about 3% fewer instructions |

The training plays two-seat and four-seat games on seeds no bench plays, for seconds; the cost is
two more release builds. The profile is made at build time and never committed, because it goes
stale with every change. Train on every kind of game the binary will play: a profile trained on
two-seat games alone made four-seat games 3% slower. `--check` plays `runs/pgo/check-*.toml` with
the plain release binary and the fast one, and fails unless their row files are byte-identical.
The first `pgo` build adds the `llvm-tools` component (`llvm-profdata`) to the pinned toolchain.
