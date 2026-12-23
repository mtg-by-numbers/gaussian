# Policy cost

<!-- gen:lead -->
A decision through `gx_policy::answer_with_names` costs 833 instructions for `random`, 869 for `fixed` and 6,265 for `heuristic` in four-seat Commander games (medians over seeds 1 to 3, measured at `725f87f79c`).
<!-- /gen:lead -->

Policy work was isolated in one non-inlined seam with Callgrind `--toggle-collect` and compared against `gx_policy::Replay` of the exact recorded answers over the same seeds and event-chain hashes. The gated `gx-bench` rows are separate work that comes later once the protected bench suite is opened. The counts on this page are of 2026-12-02 and were not taken again; the engine and the bots have changed since.

<!-- gen:figure -->
![Policy instructions per decision by seed, and the share of a whole game, measured at 725f87f79c: random 833 (2.63%), fixed 869 (2.24%), heuristic 6,265 (12.65%).](img/policy-cost.svg)
<!-- /gen:figure -->

## Summary

<!-- gen:summary -->
Callgrind `Ir` per decision and per game: medians over seeds 1 to 3 of four-seat real Commander games (`turn-cap` 300; every game finished naturally with a winner and identical `gxchain64` event-chain hash on `Replay`), release profile (fat link-time optimisation, 1 codegen unit), measured at `725f87f79c`.

| Policy, commit | Decisions/game | Policy instr/decision | Game instr (with policy) | Game instr (without policy, `Replay`) | Cycles/decision |
|---|---:|---:|---:|---:|---:|
| `fixed`, measured at `725f87f79c` | 1,734 | 869 | 66,306,283 | 65,993,453 | busy |
| `random`, measured at `725f87f79c` | 8,016 | 833 | 253,784,131 | 252,543,571 | busy |
| `heuristic`, measured at `725f87f79c` | 2,237 | 6,265 | 120,557,468 | 108,181,434 | busy |
<!-- /gen:summary -->

`fixed` and `random` spend most of their policy-call budget inside `SeatView::new` (about 660 instructions per decision, measured at `725f87f79c`).

<!-- gen:shares -->
`fixed` and `random` add 2.24% and 2.63% of whole-game instructions respectively (medians, measured at `725f87f79c`); `heuristic` sets `needs_chars`, so every call pulls `derived` characteristics and scans `SeatView` objects for combat and targets, raising policy-call share to 12.65% of the game (measured at `725f87f79c`).
<!-- /gen:shares -->

<!-- gen:cycles -->
Hardware cycles were skipped as `busy` on the local build machine (32 cores, x86_64 cpu family 26, model 68, stepping 0; 1-minute load was 8.6 after the 5-minute quiet wait, above the 0.1 per-core threshold).
<!-- /gen:cycles -->

<!-- gen:detail -->
<details>
<summary>Full numbers: per-seed runs, 9 rows</summary>

Every Callgrind `Ir` row below was measured at `725f87f79c` (`turn-cap` 300, automatic payment enabled, `replay_match = true` on every seed):

| Policy, commit | Seed | Turns | Decisions | Policy instr/dec | Game instr (with policy) | Game instr (`Replay`) | Delta instr/dec | Cycles/dec |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `fixed`, measured at `725f87f79c` | 1 | 40 | 1,734 | 858.1 | 66,306,283 | 65,993,453 | 180.4 | busy |
| `fixed`, measured at `725f87f79c` | 2 | 53 | 2,595 | 955.1 | 113,157,785 | 112,438,134 | 277.3 | busy |
| `fixed`, measured at `725f87f79c` | 3 | 37 | 1,582 | 869.0 | 51,708,872 | 51,405,761 | 191.6 | busy |
| `random`, measured at `725f87f79c` | 1 | 149 | 8,016 | 833.0 | 253,784,131 | 252,543,571 | 154.8 | busy |
| `random`, measured at `725f87f79c` | 2 | 197 | 10,854 | 833.0 | 386,486,279 | 384,793,685 | 155.9 | busy |
| `random`, measured at `725f87f79c` | 3 | 106 | 5,039 | 833.0 | 133,555,339 | 132,771,628 | 155.5 | busy |
| `heuristic`, measured at `725f87f79c` | 1 | 61 | 2,462 | 6,265.0 | 121,937,578 | 108,181,434 | 5,587.4 | busy |
| `heuristic`, measured at `725f87f79c` | 2 | 50 | 2,237 | 5,947.3 | 120,557,468 | 108,813,465 | 5,249.9 | busy |
| `heuristic`, measured at `725f87f79c` | 3 | 45 | 1,883 | 6,349.8 | 84,217,205 | 73,536,873 | 5,672.0 | busy |

</details>
<!-- /gen:detail -->

## Method

### Commands to reproduce

```sh
# Fetch or link the pinned card release if absent
tools/cards/fetch.sh

# Full measurement suite (writes target/policy-cost/policy-cost.json)
python3 tools/bench/policy_cost.py

# Single policy and seed check (verifies Replay event-chain hash equality)
cargo run --release -p gx-bench --example policy_cost -- --policy heuristic --seed 1
```

### Isolating policy calls and Replay differencing

- **Workload.** Each seed plays the four pinned Commander decks (`gx_bench::real_cmdr::load_fixed`, 40 starting life, commanders in the command zone, automatic payment enabled) with all four seats running the same `gx-policy` baseline through `gx_policy::answer_with_names`. Every game ran to natural completion under the default 300-turn cap.
- **Policy-call isolation.** `policy_cost.rs` routes every policy invocation through one `#[inline(never)]` function (`policy_call`), which pulls `derived` `chars` when `Info::needs_chars` is set and calls `gx_policy::answer_with_names`. Callgrind runs with `--collect-atstart=no --toggle-collect=*policy_call*` so card loading and engine transitions contribute zero instructions.
- **Whole-game Replay differencing.** A second pass runs `--mode both` with `--collect-atstart=no --toggle-collect=*play_policy_game* --toggle-collect=*play_replay_game*`, playing the game once with the policy (recording every answer) and once with `gx_policy::Replay` over those answers. Both runs fold every emitted event into the `gxchain64` chain hash and fail if hashes, decisions, turns or winners differ. Because `Replay` still enters `gx_policy::answer_with_names` (building `SeatView` each decision) and `heuristic`'s `chars::pull` warms `derived` for the engine, `Ir(with) - Ir(Replay)` isolates `Policy::choose` plus net `chars::pull` cost and sits slightly below isolated `policy_call` `Ir`.

### Suite rows (report-only)

`crates/gx-bench/src/policy_cost.rs` also registers a report-only pair of rows per baseline (`first`, `random`, `fixed`, `heuristic`) under `gx_bench::suite::policy_cost` (`gx-bench --list-policy`, outside `suite::all` and the regression gate):

- **`policy_<name>@4`**: setup plays one four-seat real Commander game at a fixed seed through `gx_policy::answer_with_names`, recording every answer; each measured iteration restores the starting snapshot and replays the game under the armed checking allocator with the baseline answering.
- **`policy_<name>_replay@4`**: the same starting snapshot replayed under the armed checking allocator with `gx_policy::Replay` over the recorded answers through `gx_policy::answer_with_names`.

Both rows build the seat view and pending decision on every decision and execute identical engine transitions. Differencing the two per-iteration counts and dividing by the game's decision count (`work`) isolates `Policy::choose` (plus `chars::pull` when `Info::needs_chars` is set) per decision.

### Why Callgrind counts are load-independent and cycles are not

- **Callgrind `Ir`** simulates user-space instruction retirement deterministically. Concurrent jobs on other cores change wall time, never `Ir`, so Callgrind counts agree to the instruction across runs and machine load (confirmed by cross-checking `--toggle-collect=*policy_call*` against inclusive `policy_call` inside `--mode both`).
- **Hardware `cycles:u`** from `perf stat -x, -e cycles:u,instructions:u` depend on shared caches, memory bandwidth, turbo frequency and scheduler interference. `tools/bench/policy_cost.py` therefore pins timed runs to core 2 with `taskset -c 2`, never runs them under `nice`, differences two repeat counts (`lo = 2`, `hi = 12`) to cancel card-loading startup, and requires `load1 / nproc < 0.1` right before each timed run (waiting up to 5 minutes, then recording `busy`).

## What it does not show

<!-- gen:limits -->
- **Playing strength.** Different policies play different games: `random` takes 149 turns and 8,016 decisions per game while `fixed` finishes in 40 turns and 1,734 decisions (medians, measured at `725f87f79c`). Whole-game totals reflect game length as well as per-decision policy cost.
- **Gated regression budgets.** These numbers are a local baseline at `725f87f79c`; gated policy-cost rows inside protected `crates/gx-bench/src/` are separate work.
<!-- /gen:limits -->
- **Hardware cycles on an idle chip.** Because the local build machine stayed above the 0.1 per-core load gate during the measurement window, `cycles:u` was skipped as `busy`; re-running `tools/bench/policy_cost.py` when the machine is quiet populates cycles without changing the Callgrind columns.
- **Stack-heavy or custom decks.** Measurements use the four pinned mono-colour Commander decks from `gx_bench::real_cmdr::load_fixed` with automatic payment enabled, not decks with deep trigger stacks or manual mana-window payment.
- **Policy trait, baseline rules and parity runs.** See the consolidated hub [Bots and policies](policies.md) and its design doc [26 policies](hld/26-policies.md).

---

<!-- gen:provenance -->
*Provenance.* Measured at `725f87f79c` on 2026-12-02 09:24 UTC on the local build machine (32 cores, x86_64 cpu family 26, model 68, stepping 0, kernel 7.0.0-44-generic), release profile (fat link-time optimisation, 1 codegen unit), `valgrind-3.26.0`, `perf version 7.0.14`. Every number on this page with its source file, row and counter: [`bench-manifest.json`](hld/spec/bench-manifest.json). Re-make it: `python3 tools/bench/policy_cost.py`, then `python3 tools/bench/policy_cost_page.py --publish target/policy-cost/policy-cost.json`.
<!-- /gen:provenance -->
