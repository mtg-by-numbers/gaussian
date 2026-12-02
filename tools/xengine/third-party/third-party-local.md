# Third-party engine: local build and smoke run

**NON-ISOLATED, PROVISIONAL. These are not results.** The machine was loaded (load average 7.7 on
32 logical cores, other agent and CI jobs running), the run was 8 games with no warm run and no
repeats. They only prove the build works and give an order of magnitude. The timed comparison must
run on a quiet box with `tools/xengine/third-party/run.sh` (refuses to start above 0.1 load per core,
pins a core, 5 repeats, median and spread).

- Engine commit: bf480c7c269f840d7e98f2c9ee647dfc342c0f83 (shallow clone, 2026-12-01).
- Hardware: AMD Ryzen 9 9950X 16-Core Processor, 32 logical cores.
- Build: `cargo build --release --locked -p $THIRD_PARTY_PKG`, 47 s, rustc 1.98. It needs
  `RUST_MIN_STACK=536870912`: without it rustc overflows its stack (SIGSEGV in LLVM) building the
  engine's cards crate. No engine code was changed. The graph has no ai crate.
- Command: `taskset -c 29 ./target/release/$THIRD_PARTY_PKG --games 8 --copies 2 --forks`

| Metric (smoke, provisional) | Value |
|---|---|
| Games per second, one thread, two-seat, its own decks, random seat | 61 |
| Microseconds per decision, whole (engine plus seat) | 17.9 |
| Microseconds per decision, engine only | 17.6 |
| Decisions per second | 56,000 |
| Allocated per game (median, range) | 23 MB (13-26) |
| State clone at 50% of a game | about 2.4 us, about 300 KB |
| Fork for search | 1.2-1.6 us (turns 1, 5) |
| Answer and roll back (50%) | about 5.9 us |

Its own documentation (`docs/engine-design.md`, Performance) states 5.06 us per decision (engine
only, 2026-10-15, later 5.9-6.5 us), about 13 MB allocated per game, 10 us copy target. The smoke
figures are about three times higher per decision and heavier on allocation; with 8 games, no
warm-up and a loaded machine that gap is not interpretable either way.

## What this does not show

Machine load (not a quiet pinned box); only 8 games and no repeats; the engine's random seat, which
differs from the fixed policy in the plan; different cards and decks (its own two-seat spike decks,
not the four-seat Commander pods); two seats only, since its bench seats two; no peak RSS or
scaling measured. Not comparable with the other engines' figures until the quiet-box run is done.

## Instruction counts (load-independent, ballpark)

User-space instructions do not depend on machine load, so these hold where the timings above do not.

- Command: `perf stat -x, -e instructions:u taskset -c 29 ./target/release/$THIRD_PARTY_PKG --games G --copies 0`,
  built as above (same commit), G = 20 and G = 60, each run twice. The seed is fixed (shuffles from 1),
  so reruns play identical games.
- Start-up and the bench's fixed phases cancel in the difference: Ir per game = (Ir60 - Ir20) / 40.

| Run | G=20 Ir | G=60 Ir | Per game (diff / 40) |
|---|---|---|---|
| 1 | 10.604 G | 21.868 G | 281.6 M |
| 2 | 10.669 G | 21.897 G | 280.7 M |

The two runs agree within 0.4%. Decisions come from the bench's own output (mean per game: 950 over
games 1-20, 982 over games 1-60, so 39,920 more decisions in the extra 40 games). That gives about
282,000 instructions per decision (random seat included), about 281 M per game, at a mean of about 1,000
decisions per game. Check against the timing line: about 17 us per decision at about 5 GHz is about 85 k
cycles, so IPC is about 3.3, which is plausible.

| | Seats | Instructions per decision | Instructions per game |
|---|---|---|---|
| the third-party engine (this run) | 2 | about 282,000 | about 281 M (about 1,000 decisions) |
| gaussian, published | 4 | 10,667 (pass-only, stub cards, `transition`) | 16.1 M (23 turns of real cards, 1,053 posed decisions) |

Caveats: the workloads differ (the third-party engine: its own two-seat decks, a random seat, no mana abilities per its
docs, engine plus seat's choosing; gaussian: real decks, a fixed policy, four seats, the per-decision figure
a pass-only walk with stub cards). Decision counts are not the same unit either (the third-party engine counts every
question it asks). So this is an order-of-magnitude comparison only: roughly 26x per decision and roughly
17x per game, in gaussian's favour. Per-decision means are computed from rounded means in the bench output,
so treat them as good to a few percent.

## Four-engine pipeline smoke on this workstation (12-02)

Not a measurement: the workstation was loaded. It proves the pipeline only.

- **Builds.** `perf-compare-build.sh` built all four drivers from the archives the runbook ships
  (no `.git`): gaussian's driver in 47 s (fat LTO, 8 jobs, nice 19), the third-party driver in
  80 s cold, gorge and dirac in seconds (warm Go cache). `make fetch-cards compile-cards` took 10 s.
- **Deck check, four engines, zero stand-ins.** Published lists (deck 1 to 5): all dropped, gaussian
  refuses 10 to 24 cards in each, the third party 4 in the burn list. Built decks (deck 6 to 10,
  mono W, U, B, R, G): all kept, no card refused by any engine; rebuilt from fresh card data they
  came out byte-identical.
- **Runner.** `perf-compare.sh run` refused, as designed: load1 per physical core 2.63 (needs
  below 0.1) and other busy processes.
- **Functional pass of the inner driver** (`perf-compare-run.py run`, called directly; output
  marked NON-ISOLATED, numbers discarded): one built deck in both seats, 5 games asked (6 run),
  2 rounds, sweep 1 and 2, `perf stat` on. Every engine met the contract (digest lines, stats line,
  memory floor, determinism across rounds and the sweep), and one `results.json` came out. At
  5 games gaussian's 3.6 s start-up swamps the difference, which is why the real run sizes G to
  about 3 s of play per engine.
