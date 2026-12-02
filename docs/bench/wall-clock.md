# Games on real hardware

The same two-seat games, played by four engines on one quiet machine, counted in wall-clock time, machine instructions and instructions per cycle. Every row is tagged by the commit it was built at, and the build profile is on the row: an engine built without link-time optimisation is a separate row, never a replacement. The [instruction-count page](README.md) is the same question counted under a simulator; this page is the real chip.

<div class="stats"><a class="stat" href="#how-long-does-one-game-take"><span class="stat-q">One game, gaussian</span><span class="stat-v">698 us</span><span class="stat-u">wall microseconds, pair 1, one core, measured at bc2e185226</span><span class="stat-c">16.5x faster than gorge, 1.5x slower than dirac</span></a><a class="stat" href="#how-many-instructions-does-one-game-take"><span class="stat-q">One game, gaussian</span><span class="stat-v">7.2M</span><span class="stat-u">instructions, pair 1, measured at bc2e185226</span><span class="stat-c">9.7x fewer than gorge, 1.9x more than dirac</span></a><a class="stat" href="#what-does-link-time-optimisation-buy"><span class="stat-q">Link-time optimisation</span><span class="stat-v">1.87x</span><span class="stat-u">faster for gaussian, pair 1, measured at bc2e185226</span><span class="stat-c">1.05x for the third-party engine, measured at bf480c7c26</span></a><a class="stat" href="#does-it-scale-across-cores"><span class="stat-q">32 cores at once</span><span class="stat-v">94%</span><span class="stat-u">of one-core speed per core, gaussian, measured at bc2e185226</span><span class="stat-c">dirac 96%, measured at d82a947f1a</span></a></div>

Two decks per pair, played at two seats, 40-card mono-colour decks built only from cards all four engines play with no stand-in. Pair 1 is mono white against mono blue; pair 2 is mono black against mono red. Both pairs passed the zero-swap deck check, and both ran with the machine quiet (load below 0.1 per core). The charts show both pairs. The order is the same on both, except that gorge and the third-party engine swap places.

## How long does one game take?

**On pair 1, gaussian plays a game in 698 microseconds: 16.5x faster than gorge and 14.3x faster than the third-party engine, 1.5x slower than dirac.** Measured at bc2e185226 (gaussian), d82a947f1a (gorge and dirac) and bf480c7c26 (third-party engine), one pinned core each, median of six rounds.

![Wall microseconds per game on one core, measured at bc2e185226: gaussian 698 and 652; dirac 464 and 362; gorge 11,498 and 9,970; third-party engine 9,950 and 11,598, for pair 1 and pair 2](wall-clock-img/us-per-game.svg)

## How many instructions does one game take?

**gaussian retires 7.2M instructions per game on pair 1 against dirac's 3.9M, gorge's 69.9M and the third-party engine's 88.1M.** Counted by the hardware counter, user mode only, measured at bc2e185226.

![Instructions per game in millions, measured at bc2e185226: gaussian 7.2 and 6.8; dirac 3.9 and 3.2; gorge 69.9 and 60.3; third-party engine 88.1 and 104.5, for pair 1 and pair 2](wall-clock-img/instr-per-game.svg)

Instructions per cycle says how well the chip keeps each engine fed. gaussian runs at 2.83 per cycle, dirac at 2.31, the third-party engine at 2.43 and gorge at 1.68 (pair 1, measured at bc2e185226). gaussian's higher figure is why its lead over gorge is wider in time than in instructions, and why it trails dirac by less in time than in instructions.

![Instructions per cycle, measured at bc2e185226: gaussian 2.83 and 2.84; dirac 2.31 and 2.44; gorge 1.68 and 1.67; third-party engine 2.43 and 2.48, for pair 1 and pair 2](wall-clock-img/ipc.svg)

## What does link-time optimisation buy?

**Fat link-time optimisation makes gaussian 1.87x faster and cuts its instructions 1.67x on pair 1; for the third-party engine it is worth 1.05x.** The published gaussian rows use the fat-LTO build; the no-LTO rows are the same source at the same commit, built with link-time optimisation off and 16 codegen units. The two gaussian builds play the same games move for move. Measured at bc2e185226 and bf480c7c26. The Go engines (gorge and dirac) have no link-time optimisation step and are built once.

![Wall microseconds per game by build profile, measured at bc2e185226: gaussian without LTO 1,307, with LTO 698; third-party engine without LTO 9,950, with LTO 9,432, on pair 1](wall-clock-img/lto.svg)

## Does it scale across cores?

**Yes: every engine keeps at least 92% of its one-core speed per core with all 32 running at once.** Each core plays its own games, so the engines do not wait on each other; the loss is the shared caches and memory. Measured at bc2e185226, d82a947f1a and bf480c7c26, 32 physical cores, no hyper-threading.

![Games per second with 32 cores running at once, measured at bc2e185226: gaussian 15,604 and 17,964; dirac 61,837 and 81,765; gorge 2,454 and 2,980; third-party engine 2,867 and 2,612, for pair 1 and pair 2](wall-clock-img/games-32.svg)

<details>
<summary>Full numbers: every engine and build, both pairs</summary>

Pair 1 (mono white against mono blue), one core, median of six rounds:

| Engine, profile, commit | us/game | M instr/game | M cycles/game | IPC | instr/decision | ns/decision | decisions/game | peak RSS MB |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| gaussian, release, fat LTO, measured at `bc2e185226` | 698 | 7.21 | 2.55 | 2.83 | 21,922 | 2,123 | 329 | 371 |
| gaussian, release, no LTO, 16 codegen units, measured at `bc2e185226` | 1,307 | 12.00 | 4.76 | 2.52 | 36,456 | 3,969 | 329 | 372 |
| dirac, Go, `-trimpath`, measured at `d82a947f1a` | 464 | 3.89 | 1.68 | 2.31 | 36,229 | 4,330 | 107 | 131 |
| gorge, Go, `-trimpath`, measured at `d82a947f1a` | 11,498 | 69.87 | 41.47 | 1.68 | 225,928 | 37,179 | 309 | 110 |
| third-party engine, release, no LTO, 16 codegen units, measured at `bf480c7c26` | 9,950 | 88.08 | 36.17 | 2.43 | 261,399 | 29,530 | 337 | 79 |
| third-party engine, release, fat LTO, measured at `bf480c7c26` | 9,432 | 83.81 | 34.31 | 2.44 | 248,747 | 27,995 | 337 | 77 |

Pair 2 (mono black against mono red):

| Engine, profile, commit | us/game | M instr/game | M cycles/game | IPC | instr/decision | ns/decision | decisions/game | peak RSS MB |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| gaussian, release, fat LTO, measured at `bc2e185226` | 652 | 6.77 | 2.38 | 2.84 | 21,973 | 2,118 | 308 | 371 |
| gaussian, release, no LTO, 16 codegen units, measured at `bc2e185226` | 1,232 | 11.24 | 4.49 | 2.51 | 36,413 | 3,989 | 309 | 372 |
| dirac, Go, `-trimpath`, measured at `d82a947f1a` | 362 | 3.21 | 1.31 | 2.44 | 36,692 | 4,148 | 87 | 134 |
| gorge, Go, `-trimpath`, measured at `d82a947f1a` | 9,970 | 60.35 | 36.10 | 1.67 | 208,395 | 34,429 | 290 | 110 |
| third-party engine, release, no LTO, 16 codegen units, measured at `bf480c7c26` | 11,598 | 104.54 | 42.20 | 2.48 | 327,525 | 36,335 | 319 | 79 |
| third-party engine, release, fat LTO, measured at `bf480c7c26` | 11,110 | 101.35 | 40.44 | 2.51 | 316,183 | 34,661 | 321 | 78 |

Cores at once, pair 1:

| Engine, profile, commit | 1 core, games/s | 8 cores, games/s per core | 32 cores, games/s per core | 32 cores, games/s in all |
|---|---:|---:|---:|---:|
| gaussian, release, fat LTO, measured at `bc2e185226` | 519.2 | 515.7 | 487.6 | 15,604 |
| gaussian, release, no LTO, 16 codegen units, measured at `bc2e185226` | 277.8 | 275.5 | 255.5 | 8,176 |
| dirac, Go, `-trimpath`, measured at `d82a947f1a` | 2021.6 | 2014.3 | 1932.4 | 61,837 |
| gorge, Go, `-trimpath`, measured at `d82a947f1a` | 81.5 | 80.5 | 76.7 | 2,454 |
| third-party engine, release, no LTO, 16 codegen units, measured at `bf480c7c26` | 94.7 | 93.7 | 89.6 | 2,867 |
| third-party engine, release, fat LTO, measured at `bf480c7c26` | 100.0 | 98.3 | 93.4 | 2,989 |

Cores at once, pair 2:

| Engine, profile, commit | 1 core, games/s | 8 cores, games/s per core | 32 cores, games/s per core | 32 cores, games/s in all |
|---|---:|---:|---:|---:|
| gaussian, release, fat LTO, measured at `bc2e185226` | 583.3 | 578.6 | 561.4 | 17,964 |
| gaussian, release, no LTO, 16 codegen units, measured at `bc2e185226` | 306.1 | 304.9 | 295.1 | 9,445 |
| dirac, Go, `-trimpath`, measured at `d82a947f1a` | 2610.9 | 2591.8 | 2555.1 | 81,765 |
| gorge, Go, `-trimpath`, measured at `d82a947f1a` | 96.6 | 95.4 | 93.1 | 2,980 |
| third-party engine, release, no LTO, 16 codegen units, measured at `bf480c7c26` | 84.4 | 83.4 | 81.6 | 2,612 |
| third-party engine, release, fat LTO, measured at `bf480c7c26` | 90.2 | 88.9 | 87.8 | 2,810 |

</details>

## Not like for like

- The engines do not play the same games. Each shuffles its own way, so the same seed deals different hands: the games agree only between gorge and dirac, which share a shuffle (about nine in ten of their games on the same seeds are identical, measured at d82a947f1a). The turns per game agree across all four (about 13), so the work is comparable but not identical.
- A decision means different things on each engine: gaussian poses each payment, dirac pays itself, gorge declares attackers at once. Per-decision figures are in the fold and are not a fair ranking; per game is.
- The decks are mono-colour lists of the cards all four engines play, so they are simple, creature-heavy games. They say little about stack-heavy play or about how many cards each engine supports.
- Peak memory is not shown in the charts: gaussian reads its whole card release at start-up and holds 371 MB, against 131 MB for dirac and 110 MB for gorge (measured at bc2e185226, d82a947f1a). Start-up is excluded from the times.
- gaussian's driver commit bc2e185226 and gorge's driver commit d82a947f1a are local branches that have not been merged; the engines themselves are at the commits they branch from. The third-party engine is built unmodified at bf480c7c26 with a small adapter.

## How it was measured

- Machine: one AWS c7a.8xlarge (32 physical cores, AMD EPYC 9R14, an AWS-built 7.0 kernel), launched for the run and terminated after it, with nothing else on it.
- Method: each engine runs single-threaded and pinned to one core, plays a fixed seed list under the same fixed policy, and is timed at two game counts so the difference cancels start-up. Six rounds, engine order rotated, median reported.
- Spread: under 2 percent between rounds for every row (measured at bc2e185226).
- Counters: `instructions:u` and `cycles:u` from `perf stat`, with `perf_event_paranoid` lowered by the host's root user before the runs.
- Quiet machine: load before the runs was 1.07 for pair 1 and 2.65 for pair 2 on 32 cores, measured at bc2e185226; the runner refuses a load of 3.2 or more. Load after, which is the runs' own 32-core sweep: 14.08 and 12.14.
- Toolchains: rustc 1.98.0 for both Rust engines and go 1.26.3 for gorge and dirac (built at bc2e185226 and d82a947f1a).

---

*Provenance.* Measured on 2026-12-02 at gaussian `bc2e185226`, gorge and dirac `d82a947f1a` and the third-party engine `bf480c7c26`. Raw outputs and the runner are kept with the run.
