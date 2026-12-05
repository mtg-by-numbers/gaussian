# How fast is gaussian

The same work counted in machine instructions on gaussian and on the two reference engines, dirac and gorge. Fewer is faster; every bar carries its count and its ratio to the best. Numbers from: gaussian commit `30125ccc2b`, release profile (fat link-time optimisation, 1 codegen unit); gorge and dirac at gorge commit `28d54c578e`. How they are taken: [methods and data](methods.md).

<div class="stats"><a class="stat" href="#what-does-a-four-seat-commander-game-cost"><span class="stat-q">One Commander decision</span><span class="stat-v">24,094</span><span class="stat-u">instructions, four seats</span><span class="stat-c">24x fewer than dirac</span></a><a class="stat" href="#what-does-a-four-seat-commander-game-cost"><span class="stat-q">Commander search sim, depth 8</span><span class="stat-v">445k</span><span class="stat-u">instructions, four-seat roots</span><span class="stat-c"></span></a><a class="stat" href="#what-does-a-whole-game-cost"><span class="stat-q">One whole game</span><span class="stat-v">18.3M</span><span class="stat-u">instructions, same real decks</span><span class="stat-c">1.5x more than dirac, 7.5x fewer than gorge</span></a><a class="stat" href="#what-does-trying-a-move-cost"><span class="stat-q">Try a move, take it back</span><span class="stat-v">16,320</span><span class="stat-u">instructions, by undo</span><span class="stat-c">49x fewer than dirac, 113x fewer than gorge</span></a><a class="stat" href="#what-does-a-four-seat-commander-game-cost"><span class="stat-q">One whole Commander game</span><span class="stat-v">194.8M</span><span class="stat-u">instructions, four seats</span><span class="stat-c"></span></a></div>

Per decision gaussian sits below both reference engines, trying a move is the cheapest of the three (49x below the next) because gaussian undoes instead of copying, and its copy costs 13x dirac's under Callgrind (7x on the hardware counter) because its state is 5.4x larger, though it stays below gorge's pointer-graph copy; the real-game and search-sim rows put the engines on the identical game of real cards, while the pass-only rows still run stub cards on gaussian. Every dirac and gorge figure is not reproducible from this repository ([why](methods.md#method-and-sources)).

## What does a four-seat Commander game cost?

**gaussian plays one Commander decision, four seats, in 24,094 instructions: 24x fewer than dirac.**

![One Commander decision, four seats: gaussian 24,094; dirac (own pod) 584,002](img/one-commander-decision-four-seats.svg)

![One whole Commander game: gaussian 194,755,632](img/one-whole-commander-game.svg)

<details>
<summary>How it is measured: the Commander game, four seats</summary>

Four seats play a Commander game of real cards from a fixed Commander deck list, each with its commander, to its end or its turn cap. gaussian's count is Callgrind instructions per posed decision. dirac's row is only partly like for like: it plays its own Commander decks, its figure is the hardware counter over a whole transition (one transition spans the elided decisions up to the next posed one), and it is not re-taken here.

</details>

## What does a search cost on four seats?

**gaussian's depth-8 mark sim costs 445,179 instructions on Commander roots against 257,526 on plain roots: 1.7x more than plain roots.**

A search explores moves without playing them. One search sim makes a child of the root, applies one action, plays D decisions on, reads the leaf and throws the child away.

```mermaid
flowchart LR
  R{"root"} --> M["mark, or fork"]
  M --> A["apply the action"]
  A --> P["roll out D decisions"]
  P --> L["read the leaf"]
  L --> B["roll back, or discard"]
  B -->|"next sim"| R
```

![One search sim by rollout depth: gaussian mark at D = 32 749,968; gaussian fork at D = 32 653,688; gaussian mark, Commander at D = 32 1,332,644; gaussian fork, Commander at D = 32 1,177,653; dirac fork at D = 32 403,154](img/one-search-sim-by-rollout-depth.svg)

![One searched decision at a budget, depth 8: 100 sims gaussian 25,752,600, gaussian, Commander 44,517,920, dirac 10,826,700; 1,000 sims gaussian 257,526,000, gaussian, Commander 445,179,200, dirac 108,267,000](img/one-searched-decision-at-a-budget-depth-8.svg)

<details>
<summary>How it is measured: roots, depth, payment</summary>

![Explicit payment against automatic, mark child: D = 0 explicit 47,717, automatic 47,902; D = 8 explicit 257,526, automatic 257,599; D = 32 explicit 749,968, automatic 751,056](img/explicit-payment-against-automatic-mark-child.svg)

Plain roots are the two-deck real game; Commander roots are the four-seat Commander game. Explicit payment poses one decision per mana ability; automatic payment lets the engine pay itself.

</details>

## What does one decision cost?

**gaussian answers a pass in 7,259 instructions: 2.5x fewer than dirac, 21x fewer than gorge.**

![One pass-only decision: gaussian 7,259; dirac 17,823; gorge 149,243](img/one-pass-only-decision.svg)

<details>
<summary>How it is measured: the pass-only game, per turn, allocations</summary>

One posed decision of a four-seat game where every seat passes: same pass-only workload, but stub cards against compiled cards; Callgrind `Ir`. A pass-only turn is that times decisions per turn (32.9 / 32.9 / 32.8). Allocations are allocation calls per posed decision of the same pass-only game.

![One pass-only turn: gaussian 238,811; dirac 586,377; gorge 4,895,170](img/one-pass-only-turn.svg)

![Allocations per pass-only decision: gaussian 0; dirac 0; gorge 12](img/allocations-per-pass-only-decision.svg)

</details>

## What does trying a move cost?

**Undo makes a search step cheap: 16,320 instructions to try one move and take it back, 49x fewer than dirac's copy-and-drop.** Copying is where gaussian pays: its state is larger, so a whole search sim still costs more than dirac's.

![Per action tried, Callgrind Ir: dirac fork 804,365; gaussian mark 16,320; gaussian fork 68,684; gorge fork 1,849,108](img/per-action-tried-callgrind-ir.svg)

<details>
<summary>How it is measured: copy cost, state size, the search sim at depth 8</summary>

One action tried at a main-phase priority, four seats: gaussian undoes, the references copy then drop; dirac with every decision posed (`NoElide`). Copying one state: same operation on states of different sizes; Callgrind counts every copied word (hardware counter: 7,254 / 1,031 / 309,199). Bytes: gaussian is store + `derived` (`Scratch` is per thread), dirac its fixed state; gorge has no fixed size, so this is what one full clone allocates, event log included. Search sim: the same roots, actions and rollouts on the real game ([search sim](methods.md#search-sim)); gaussian by mark and rollback with explicit payment, dirac by fork, every decision posed; gorge not run.

![Copy one mid-game state: gaussian 60,796; dirac 4,590; gorge 390,470](img/copy-one-mid-game-state.svg)

![Bytes of one game: gaussian 228,856; dirac 42,576; gorge 758,768](img/bytes-of-one-game.svg)

</details>

## What does a whole game cost?

**On the identical 23-turn game of real cards, gaussian spends 18.3M instructions: 1.5x more than dirac, 7.5x fewer than gorge.**

![One real game on the same decks: gaussian 18,310,090; dirac 12,461,146; gorge 137,729,548](img/one-real-game-on-the-same-decks.svg)

<details>
<summary>How it is measured: the same game on three engines</summary>

All three play the identical 23-turn game (the same lands, casts, attackers, combat damage and winner); per game, since a decision means different things per engine (gaussian poses each payment, gorge declares attackers at once, dirac pays itself); gaussian's is `real_game` per posed decision times 1,053 posed decisions; every decision posed on the references.

</details>

## How has it moved?

The bot re-measures against the committed baseline and publishes the result as the next one; each baseline keeps the rows it measured. The rows charted here are the gated ones, the same rows the merge queue watches for a regression, each as a share of the first release-profile baseline below. A dash in the fold is a row that baseline did not measure.

![Gated rows over the bot's baselines, first release baseline = 100: search_mark@4 100 to 47.3; trigger_wipe@4 100 to 78.4; replace_choice@4 100 to 17.1; fork@4 100 to 82.2; blob@4 100 to 76.1; transition@8 100 to 70.4; legal@8 100 to 78.3; search_mark@8 100 to 42.1; derive_dirty1@8 100 to 23.7](img/gated-rows-over-the-bot-s-baselines-first-release-baseline-1.svg)

Change against the previous baseline, `6934a32`, on each gated row more than 2% away from it: Callgrind `Ir`, so a positive change is more instructions, which is worse.

![Moved since the previous baseline (`6934a32`): derive_dirty1@8 -47.1%, search_mark@8 -20.4%, search_mark@4 -17.6%, fork@4 -15.8%, transition@8 -14.3%, replace_choice@4 -9.2%, legal@8 -2.6%, trigger_wipe@4 +6.6%, real_cmdr_game@4 +12.1%](img/moved-since-the-previous-baseline.svg)

<details>
<summary>Full numbers: every baseline</summary>

| Commit | Date | `search_mark@4` | `trigger_wipe@4` | `replace_choice@4` | `fork@4` | `blob@4` | `transition@8` | `legal@8` | `search_mark@8` | `derive_dirty1@8` | `real_cmdr_game@4` |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `cc0b55dbb8` | 2026-11-29 | 34,500.6 | 829,233.2 | 50,078.0 | 73,989.0 | 2,959,177.0 | 8,718.6 | 3,108.0 | 43,663.8 | 4,468.0 | – |
| `8a75409a3f` | 2026-12-01 20:20 UTC | 24,222.9 | 778,061.2 | 29,272.3 | 74,217.0 | 2,959,077.0 | 8,678.0 | 2,832.0 | 28,227.4 | 3,335.0 | 24,995.2 |
| `80e0c253bf` | 2026-12-04 10:42 UTC | 19,667.5 | 605,064.2 | 9,434.0 | 72,234.0 | 2,252,246.0 | 7,191.0 | 2,494.0 | 23,101.4 | 2,252.0 | 21,521.5 |
| `6934a32a03` | 2026-12-04 14:41 UTC | 19,794.8 | 609,864.2 | 9,439.0 | 72,234.0 | 2,252,246.0 | 7,168.5 | 2,498.0 | 23,125.2 | 2,006.0 | 21,489.3 |
| `30125ccc2b` | 2026-12-05 06:54 UTC | 16,320.2 | 650,122.2 | 8,568.0 | 60,796.0 | 2,252,790.0 | 6,140.4 | 2,433.0 | 18,403.8 | 1,060.5 | 24,094.0 |

</details>

## Where do the instructions go?

Self instructions per unit by symbol, differenced like the totals (`callgrind_annotate` over both runs): a bar is that symbol's share of the row's instructions, and the fold lists every symbol the baseline keeps.

![Where transition spends its instructions, 4 seats: list_with 13.6%; emit_control_body 8.1%; run_step 6.8%; dispatch 6.1%; try_enumerate 5.0%; refresh 5.0%; deliver_all 4.9%; __memset_avx2_unaligned_erms 2.9%; set 2.6%; refresh_closure 2.6%](img/where-transition-spends-its-instructions-4-seats.svg)

![Where search_mark spends its instructions, 4 seats: refresh_closure 8.9%; list_with 6.4%; refresh 6.2%; emit_control_body 4.3%; try_enumerate 3.4%; restore 3.0%; unlistened 2.8%; rollback_kept 2.7%; run_step 2.7%; seed_walk 2.4%](img/where-search-mark-spends-its-instructions-4-seats.svg)

**`list_with` is the largest symbol of one `transition@4`, at 13.6% of the row; `refresh_closure` is the largest symbol of one `search_mark@4`, at 8.9% of the row.**

<details>
<summary>Full numbers: every listed symbol</summary>

| Row | Symbol | Instructions per unit | Share |
|---|---|---:|---:|
| `transition@4` | `gx_core::control::cast::list_help::list_with` | 989.5 | 13.6% |
| `transition@4` | `gx_state::event::emit::control::emit_fast::emit_control_body` | 587.4 | 8.1% |
| `transition@4` | `gx_core::control::run_step` | 496.4 | 6.8% |
| `transition@4` | `gx_core::control::dispatch` | 445.9 | 6.1% |
| `transition@4` | `gx_core::legal::try_enumerate` | 366.2 | 5.0% |
| `transition@4` | `gx_view::sba_cand::refresh` | 365.6 | 5.0% |
| `transition@4` | `gx_core::control::choose::deliver_all` | 353.2 | 4.9% |
| `transition@4` | `__memset_avx2_unaligned_erms` | 207.5 | 2.9% |
| `transition@4` | `Ctx::set` | 192.2 | 2.6% |
| `transition@4` | `gx_view::derive::refresh_closure` | 185.4 | 2.6% |
| `search_mark@4` | `gx_view::derive::refresh_closure` | 1,451.1 | 8.9% |
| `search_mark@4` | `gx_core::control::cast::list_help::list_with` | 1,050.5 | 6.4% |
| `search_mark@4` | `gx_view::sba_cand::refresh` | 1,004.5 | 6.2% |
| `search_mark@4` | `gx_state::event::emit::control::emit_fast::emit_control_body` | 699.9 | 4.3% |
| `search_mark@4` | `gx_core::legal::try_enumerate` | 551.5 | 3.4% |
| `search_mark@4` | `Restore::restore` | 484.1 | 3.0% |
| `search_mark@4` | `gx_core::act::listen::unlistened` | 459.4 | 2.8% |
| `search_mark@4` | `MarkBuffer::rollback_kept` | 447.0 | 2.7% |
| `search_mark@4` | `gx_core::control::run_step` | 445.6 | 2.7% |
| `search_mark@4` | `gx_view::chars::members::seed_walk` | 397.2 | 2.4% |

</details>

## How does cost grow with the board?

**A pass on gaussian grows by 529.8 instructions per added permanent, dirac's by 27.1: on today's code the gap widens with the board.** The growth is bookkeeping that runs though nothing changed; the [scaling sweep](methods.md#scaling-with-the-board) names it.

![Pass at priority as permanents grow: gaussian 24,194, 34,774, 55,934, 98,366; dirac 3,490, 4,030, 5,248, 7,270](img/pass-at-priority-as-permanents-grow.svg)

<details>
<summary>How it is measured: one axis swept from a fixed base</summary>

Each axis is swept on its own from a base of 4 seats and 10 creatures each, on gaussian and on dirac, and fitted to a line; Callgrind `Ir` per decision. The other five axes, the slopes and the crossings are in [methods and data](methods.md#scaling-with-the-board).

</details>

## Every engine-to-engine number

Eight questions, each number with its ratio to the best of the three.

<details>
<summary>Full numbers: eight questions on three engines, and why each is or is not like for like</summary>

| Question | gaussian | dirac | gorge | Comparable? |
|---|---:|---:|---:|---|
| One pass-only decision | 7,259&nbsp;(best) | 17,823&nbsp;(2.5x) | 149,243&nbsp;(20.6x) | partly [1] |
| One pass-only turn | 238,811&nbsp;(best) | 586,377&nbsp;(2.5x) | 4,895,170&nbsp;(20.5x) | partly [2] |
| Copy one mid-game state | 60,796&nbsp;(13.2x) | 4,590&nbsp;(best) | 390,470&nbsp;(85.1x) | partly [3] |
| Try one move, take it back | 16,320&nbsp;(best) | 804,365&nbsp;(49.3x) | 1,849,108&nbsp;(113.3x) | partly [4] |
| Bytes of one game | 228,856&nbsp;(5.4x) | 42,576&nbsp;(best) | 758,768&nbsp;(17.8x) | partly [5] |
| Allocations per decision | 0&nbsp;(best) | 0&nbsp;(best) | 11.5&nbsp;(best is 0) | yes [6] |
| One real game, same decks | 18,310,090&nbsp;(1.5x) | 12,461,146&nbsp;(best) | 137,729,548&nbsp;(11.1x) | partly [7] |
| One search sim, depth 8 | 191,469&nbsp;(1.8x) | 108,267&nbsp;(best) | to be measured | yes [8] |

Why each row is or is not like for like:

1. same pass-only workload, but stub cards against compiled cards; Callgrind `Ir`.
2. the row above times decisions per turn (32.9 / 32.9 / 32.8); a pass-only turn, not a played one; gaussian's decisions per turn are carried from an earlier count, not re-measured by the refresh.
3. same operation on states of different sizes; Callgrind counts every copied word (hardware counter: 7,254 / 1,031 / 309,199).
4. gaussian undoes, the references copy then drop; dirac with every decision posed (`NoElide`).
5. gaussian is store + `derived` (`Scratch` is per thread), dirac its fixed state; gorge has no fixed size, so this is what one full clone allocates, event log included.
6. allocation calls per posed decision of the same pass-only game.
7. all three play the identical 23-turn game (the same lands, casts, attackers, combat damage and winner); per game, since a decision means different things per engine (gaussian poses each payment, gorge declares attackers at once, dirac pays itself); gaussian's is `real_game` per posed decision times 1,053 posed decisions; every decision posed on the references.
8. the same roots, actions and rollouts on the real game ([search sim](methods.md#search-sim)); gaussian by mark and rollback with explicit payment, dirac by fork, every decision posed; gorge not run.

The dirac and gorge columns are not reproducible from this repository: their drivers are untracked copies (each row in [`bench-reference.json`](../hld/spec/bench-reference.json) says so).

</details>

## Not like for like

The rows above compare the same work, with these differences:

- gaussian's pass-only, cast, copy and search-step rows run stub cards: every card is one test spell with a vanilla 3/3 face. Its real-game, Commander-game and search-sim rows play compiled real cards.
- Every dirac and gorge number is not reproducible from this repository: their drivers are untracked copies ([reference engines](methods.md#reference-engines) marks the two gate rows that are).
- Both reference engines still run legal-option generation over real compiled hands on every decision, even when every seat passes; gaussian's listing scans stub cards.
- gaussian's `transition` is a pass-only game: every seat keeps, passes and discards entry 0. Nothing is cast and no combat is fought, so it is not a full game.
- Cast and resolve runs different spells on each engine (real card text on the references), so those rows are upper references only and stay off the charts.

## Re-make these numbers

Every number on this page comes from these commands, in this order:

```sh
python3 tools/bench/run.py
python3 tools/bench/run.py --only transition@4
python3 tools/bench/run.py --compare docs/hld/spec/bench-baseline.json
python3 tools/bench/page.py
python3 tools/site/build.py .spike/site
```

## More

- [Methods and data](methods.md): what each bench measures, every result table, the reference-engine detail, the search sim, the scaling sweep, the number audit and the history.
- [Profiling tools](profiling.md): which profiler answers which question, exact commands on gaussian, and the measurement rules.
- [Commander games](commander-games.md): one four-seat table of the committed M1 lists, phase by phase and symbol by symbol, generated by `tools/bench/cmdr_profile.py`.
- [14 speed and allocation](../hld/14-speed-alloc.md): why speed is counted in instructions.

---

*Provenance.* Measured at `30125ccc2b` on 2026-12-05 06:54 UTC, release profile (fat link-time optimisation, 1 codegen unit), binary SHA-256 `77357e1b43bc3c90`. Counters and tools: Callgrind from valgrind-3.22.0; the hardware counter from perf version 7.0.14; rustc 1.98.0 (88d9e12ae 2026-08-18); C library glibc 2.39; hardware-counter host x86_64 cpu family 26, model 68, stepping 0, kernel 7.0.0-44-generic, 1-minute load 18.9 to 18.2 on 32 cores. Reference engines: gorge and dirac at gorge `28d54c578e`; their numbers are not reproducible from this repository unless a row says so. Every number on this page with its source file, row and counter: [`bench-manifest.json`](../hld/spec/bench-manifest.json). Re-make it: `python3 tools/bench/refresh.py`.
