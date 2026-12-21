# How fast is gaussian

What gaussian costs to run, counted so anyone can re-make it: machine instructions per unit of work, heap allocations, search, and whole games, where fewer is faster. gaussian's counts are the bench baseline the pins bot measured at `f88fc0f3c1` on 2026-12-21 06:08 UTC, release profile (fat link-time optimisation, 1 codegen unit), and re-measures as main moves; wall time and the other engines are older hand-run measurements, each marked with its commit, its date and stale. How a number is taken: [methods and data](methods.md).

<div class="stats"><a class="stat" href="#what-does-a-four-seat-commander-game-cost"><span class="stat-q">One Commander decision</span><span class="stat-v">17,007</span><span class="stat-u">instructions, four seats</span><span class="stat-c">34x fewer than dirac (not like for like: other decks, counter and unit)</span></a><a class="stat" href="#what-does-a-four-seat-commander-game-cost"><span class="stat-q">Commander search sim, depth 8</span><span class="stat-v">296k</span><span class="stat-u">instructions, four-seat roots</span><span class="stat-c"></span></a><a class="stat" href="#what-does-a-whole-game-cost"><span class="stat-q">One whole game</span><span class="stat-v">12.9M</span><span class="stat-u">instructions, same real decks</span><span class="stat-c">4% more than dirac, 11x fewer than gorge</span></a><a class="stat" href="#what-does-trying-a-move-cost"><span class="stat-q">Try a move, take it back</span><span class="stat-v">16,251</span><span class="stat-u">instructions, by undo</span><span class="stat-c">49x fewer than dirac, 114x fewer than gorge</span></a><a class="stat" href="#what-does-a-four-seat-commander-game-cost"><span class="stat-q">One whole Commander game</span><span class="stat-v">131.8M</span><span class="stat-u">instructions, four seats</span><span class="stat-c"></span></a></div>

Per decision gaussian sits below both reference engines, trying a move is the cheapest of the three (49x below the next) because gaussian undoes instead of copying, and its copy costs 11x dirac's under Callgrind (7x on the hardware counter) because its state is 5.5x larger, though it stays below gorge's pointer-graph copy; the real-game and search-sim rows put the engines on the identical game of real cards, while the pass-only rows still run stub cards on gaussian. Every dirac and gorge figure was taken at gorge `28d54c578e` on 2026-11-30, is stale against today's gaussian and is not reproducible from this repository ([why](methods.md#method-and-sources)).

## What we measure

Five kinds of number, each with the commit it was taken at. The pins bot re-takes the first three as main moves; the last two were run by hand, and each stale one is marked.

| Measure | Now | Taken | Re-make |
|---|---|---|---|
| Instructions per unit of work, Callgrind | 15 rows gated (a row more than 2% over the baseline fails the gate); 17,007 per Commander decision (`real_cmdr_game@4`), 131.8M per whole Commander game ([how they moved](#how-has-it-moved)) | `f88fc0f3c1`, 2026-12-21 06:08 UTC, by the pins bot | `python3 tools/bench/regress.py` |
| Heap allocations per unit | none on 85 of the 85 rows measured | `f88fc0f3c1`, 2026-12-21 06:08 UTC, by the pins bot | `python3 tools/bench/run.py` (each row's `allocs`) |
| Search, instructions | 34.8M per searched Commander decision at 100 simulations (`search_tree_cmdr_s100@4`); 296k per simulation at depth 8 from a Commander root | `f88fc0f3c1`, 2026-12-21 06:08 UTC, by the pins bot | `python3 tools/bench/run.py --only search_tree_cmdr_s100@4,search_sim_cmdr_d8_mark@4` |
| Wall time per game | 140.5 four-seat Commander games a second on one worker, measured at `51f894bb35` (2026-12-04, [scaling to 32 cores](../reports/scaling-32.md)); a two-seat game in 698 us on one core, measured at `bc2e185226`, against cantrip's 9,432 us, measured at `bf480c7c26` | by hand on a quiet box; **stale** | to measure on a quiet box: `cargo run --release -p gx-bench --bin play -- runs/m1-soak.toml` at two seed ranges, timed; the two-seat run is `perf-compare.sh run` as the [runbook](../../tools/xengine/runbook.md) sets it up |
| Other engines | dirac and gorge at gorge `28d54c578e`, 2026-11-30, **stale**; cantrip at `9163f83f1a` and mtg-kernel at `30572d5f13`, 2026-12-19, instructions only; [every engine-to-engine number](#every-engine-to-engine-number) | by hand | dirac and gorge: not reproducible from this repository; cantrip: `tools/xengine/third-party/headtohead.sh`; mtg-kernel: [how it was run](#how-does-gaussian-compare-with-cantrip-and-mtg-kernel) |

## What does a four-seat Commander game cost?

**gaussian plays one Commander decision, four seats, in 17,007 instructions: 34x fewer than dirac (not like for like: other decks, counter and unit).**

![One Commander decision, four seats: gaussian 17,007; dirac (own pod) 584,002](img/one-commander-decision-four-seats.svg)

![One whole Commander game: gaussian 131,754,415](img/one-whole-commander-game.svg)

<details>
<summary>How it is measured: the Commander game, four seats</summary>

Four seats play a Commander game of real cards from a fixed Commander deck list, each with its commander, to its end or its turn cap. gaussian's count is Callgrind instructions per posed decision. dirac's row is only partly like for like: it plays its own Commander decks, its figure is the hardware counter over a whole transition (one transition spans the elided decisions up to the next posed one), and it is not re-taken here.

</details>

## What does a search cost on four seats?

**gaussian's depth-8 mark sim costs 296,035 instructions on Commander roots against 145,440 on plain roots: 2.0x more than plain roots.**

A search explores moves without playing them. One search sim makes a child of the root, applies one action, plays D decisions on, reads the leaf and throws the child away.

![One search sim: from the root decision make a child (mark, or fork), apply the action, roll out D decisions, read the leaf, roll back or discard, then the next sim](img/flow-search-sim.svg)

![One search sim by rollout depth: gaussian mark at D = 32 499,468; gaussian fork at D = 32 421,317; gaussian mark, Commander at D = 32 944,483; gaussian fork, Commander at D = 32 816,063; dirac fork at D = 32 403,154](img/one-search-sim-by-rollout-depth.svg)

![One searched decision at a budget, depth 8: 100 sims gaussian 14,543,970, gaussian, Commander 29,603,520, dirac 10,826,700; 1,000 sims gaussian 145,439,700, gaussian, Commander 296,035,200, dirac 108,267,000](img/one-searched-decision-at-a-budget-depth-8.svg)

<details>
<summary>How it is measured: roots, depth, payment</summary>

![Explicit payment against automatic, mark child: D = 0 explicit 46,706, automatic 43,472; D = 8 explicit 145,440, automatic 142,118; D = 32 explicit 499,468, automatic 489,767](img/explicit-payment-against-automatic-mark-child.svg)

Plain roots are the two-deck real game; Commander roots are the four-seat Commander game. Explicit payment poses one decision per mana ability; automatic payment lets the engine pay itself.

</details>

## What does one decision cost?

**gaussian answers a pass in 6,648 instructions: 2.7x fewer than dirac, 22x fewer than gorge.**

![One pass-only decision: gaussian 6,648; dirac 17,823; gorge 149,243](img/one-pass-only-decision.svg)

<details>
<summary>How it is measured: the pass-only game, per turn, allocations</summary>

One posed decision of a four-seat game where every seat passes: same pass-only workload, but stub cards against compiled cards; Callgrind `Ir`. A pass-only turn is that times decisions per turn (32.9 / 32.9 / 32.8). Allocations are allocation calls per posed decision of the same pass-only game.

![One pass-only turn: gaussian 218,709; dirac 586,377; gorge 4,895,170](img/one-pass-only-turn.svg)

![Allocations per pass-only decision: gaussian 0; dirac 0; gorge 12](img/allocations-per-pass-only-decision.svg)

</details>

## What does trying a move cost?

**Undo makes a search step cheap: 16,251 instructions to try one move and take it back, 49x fewer than dirac's copy-and-drop.** Copying is where gaussian pays: its state is larger, so a whole search sim still costs more than dirac's.

![Per action tried, Callgrind Ir: dirac fork 804,365; gaussian mark 16,251; gaussian fork 59,583; gorge fork 1,849,108](img/per-action-tried-callgrind-ir.svg)

<details>
<summary>How it is measured: copy cost, state size, the search sim at depth 8</summary>

One action tried at a main-phase priority, four seats: gaussian undoes, the references copy then drop; dirac with every decision posed (`NoElide`). Copying one state: same operation on states of different sizes; Callgrind counts every copied word (hardware counter: 7,254 / 1,031 / 309,199). Bytes: gaussian is store + `derived` (`Scratch` is per thread), dirac its fixed state; gorge has no fixed size, so this is what one full clone allocates, event log included. Search sim: the same roots, actions and rollouts on the real game ([search sim](methods.md#search-sim)); gaussian by mark and rollback with explicit payment (`search_sim_d8_mark`, this baseline), dirac by fork, every decision posed; gorge not run.

![Copy one mid-game state: gaussian 50,860; dirac 4,590; gorge 390,470](img/copy-one-mid-game-state.svg)

![Bytes of one game: gaussian 234,744; dirac 42,576; gorge 758,768](img/bytes-of-one-game.svg)

</details>

## What does a whole game cost?

**On the identical 23-turn game of real cards, gaussian spends 12.9M instructions: 4% more than dirac, 11x fewer than gorge.**

![One real game on the same decks: gaussian 12,932,841; dirac 12,461,146; gorge 137,729,548](img/one-real-game-on-the-same-decks.svg)

<details>
<summary>How it is measured: the same game on three engines</summary>

All three play the identical 23-turn game (the same lands, casts, attackers, combat damage and winner); per game, since a decision means different things per engine (gaussian poses each payment, gorge declares attackers at once, dirac pays itself); gaussian's is `real_game` per posed decision times 1,053 posed decisions; every decision posed on the references.

</details>

## How has it moved?

**Since `cc0b55d` (2026-11-29), 15 of the 15 gated rows cost fewer instructions and none costs more; `replace_choice@4` fell most, to 17.4% of its first count.**

The pins bot re-measures the whole suite once main has changed a path the bench builds and the baseline is at least four hours old, and publishes the result as the next baseline; each baseline keeps the rows it measured. The rows charted are the gated ones every baseline measured: `bench-regress` fails main's two-hourly full gate when one is more than 2% over the baseline, and an author runs the same check (`tools/gate.sh --group bench`) before labelling a pull request `benched=true`. Each line is a share of the first release-profile baseline; a dash in the fold is a row that baseline did not measure.

![Gated rows over the bot's baselines, first release baseline = 100: transition@4 100 to 57.2; legal@4 100 to 62.5; cast_resolve@4 100 to 64.9; derive_dirty1@4 100 to 31.1; undo_1@4 100 to 71.8; search_mark@4 100 to 47.1; trigger_wipe@4 100 to 79.9; replace_choice@4 100 to 17.4; fork@4 100 to 68.7; blob@4 100 to 77.1; transition@8 100 to 63.8; legal@8 100 to 64.0; search_mark@8 100 to 41.1; derive_dirty1@8 100 to 23.4](img/gated-rows-over-the-bot-s-baselines-first-release-baseline-1.svg)

Change against the previous baseline, `6dc46b9`, on each gated row more than 2% away from it: Callgrind `Ir`, so a positive change is more instructions, which is worse.

No row moved more than 2% since `6dc46b9`.

<details>
<summary>Full numbers: every baseline</summary>

| Commit | Date | `transition@4` | `legal@4` | `cast_resolve@4` | `derive_dirty1@4` | `undo_1@4` | `search_mark@4` | `trigger_wipe@4` | `replace_choice@4` | `fork@4` | `blob@4` | `transition@8` | `legal@8` | `search_mark@8` | `derive_dirty1@8` | `real_cmdr_game@4` |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `cc0b55dbb8` | 2026-11-29 | 11,629.5 | 3,129.0 | 312,429.2 | 3,300.0 | 1,421.0 | 34,500.6 | 829,233.2 | 50,078.0 | 73,989.0 | 2,959,177.0 | 8,718.6 | 3,108.0 | 43,663.8 | 4,468.0 | – |
| `8a75409a3f` | 2026-12-01 20:20 UTC | 10,667.1 | 2,828.0 | 315,199.2 | 2,785.0 | 1,444.0 | 24,222.9 | 778,061.2 | 29,272.3 | 74,217.0 | 2,959,077.0 | 8,678.0 | 2,832.0 | 28,227.4 | 3,335.0 | 24,995.2 |
| `80e0c253bf` | 2026-12-04 10:42 UTC | 9,086.2 | 2,522.0 | 203,923.2 | 1,671.0 | 1,264.0 | 19,667.5 | 605,064.2 | 9,434.0 | 72,234.0 | 2,252,246.0 | 7,191.0 | 2,494.0 | 23,101.4 | 2,252.0 | 21,521.5 |
| `6934a32a03` | 2026-12-04 14:41 UTC | 9,021.7 | 2,525.0 | 204,122.2 | 1,584.0 | 1,282.0 | 19,794.8 | 609,864.2 | 9,439.0 | 72,234.0 | 2,252,246.0 | 7,168.5 | 2,498.0 | 23,125.2 | 2,006.0 | 21,489.3 |
| `30125ccc2b` | 2026-12-05 06:54 UTC | 7,258.7 | 2,435.0 | 189,286.2 | 1,040.5 | 1,070.0 | 16,320.2 | 650,122.2 | 8,568.0 | 60,796.0 | 2,252,790.0 | 6,140.4 | 2,433.0 | 18,403.8 | 1,060.5 | 24,094.0 |
| `b8d93af481` | 2026-12-05 11:40 UTC | 7,129.1 | 2,302.0 | 197,802.3 | 1,046.5 | 1,071.0 | 16,590.4 | 644,168.2 | 8,806.0 | 52,332.0 | 2,273,526.0 | 5,992.2 | 2,293.0 | 18,666.6 | 1,066.5 | 23,520.1 |
| `63b9f664e6` | 2026-12-05 16:50 UTC | 7,130.4 | 2,302.0 | 197,894.3 | 1,046.5 | 1,071.0 | 16,601.2 | 644,206.2 | 8,861.0 | 52,332.0 | 2,273,528.0 | 5,996.3 | 2,293.0 | 18,674.1 | 1,066.5 | 23,533.6 |
| `448e20c08b` | 2026-12-05 20:02 UTC | 7,131.9 | 2,309.0 | 198,217.3 | 1,052.5 | 1,071.0 | 16,760.4 | 645,258.2 | 8,861.0 | 52,332.0 | 2,273,526.0 | 5,995.6 | 2,300.0 | 18,736.0 | 1,072.5 | 23,791.0 |
| `ea42fb18f4` | 2026-12-05 23:57 UTC | 7,295.4 | 2,454.0 | 199,097.2 | 1,055.5 | 1,071.0 | 16,982.8 | 645,204.2 | 8,862.0 | 52,332.0 | 2,273,526.0 | 6,162.2 | 2,447.0 | 18,958.0 | 1,075.5 | 23,516.9 |
| `7426a075ec` | 2026-12-06 04:48 UTC | 6,910.5 | 2,021.0 | 197,254.3 | 1,055.5 | 1,071.0 | 16,727.0 | 646,543.2 | 8,917.0 | 52,332.0 | 2,273,526.0 | 5,767.0 | 2,009.0 | 18,728.5 | 1,075.5 | 23,358.8 |
| `5a61595f80` | 2026-12-06 08:46 UTC | 6,742.3 | 2,045.0 | 197,866.2 | 1,066.5 | 1,071.0 | 16,833.9 | 648,882.2 | 8,923.0 | 52,332.0 | 2,273,526.0 | 5,684.6 | 2,033.0 | 18,809.1 | 1,085.5 | 19,668.3 |
| `8a6fad5b92` | 2026-12-06 12:50 UTC | 6,768.7 | 2,111.0 | 197,869.2 | 1,066.5 | 1,019.0 | 16,636.9 | 650,230.2 | 8,833.0 | 52,332.0 | 2,273,526.0 | 5,745.4 | 2,097.0 | 18,610.6 | 1,084.5 | 18,312.4 |
| `10a53369f4` | 2026-12-06 21:42 UTC | 6,781.0 | 2,114.0 | 198,177.2 | 1,069.5 | 1,019.0 | 16,646.2 | 653,255.2 | 8,848.0 | 52,332.0 | 2,273,526.0 | 5,747.2 | 2,099.0 | 18,633.9 | 1,087.5 | 18,401.1 |
| `ca2af15201` | 2026-12-08 01:17 UTC | 6,802.2 | 2,114.0 | 198,624.2 | 1,071.5 | 1,019.0 | 16,683.6 | 656,110.2 | 8,924.0 | 52,332.0 | 2,273,526.0 | 5,759.3 | 2,099.0 | 18,652.8 | 1,089.5 | 18,529.5 |
| `6eae72be58` | 2026-12-08 04:57 UTC | 6,804.2 | 2,113.0 | 199,171.2 | 1,071.5 | 1,019.0 | 16,700.8 | 656,057.2 | 8,925.0 | 52,332.0 | 2,273,526.0 | 5,757.1 | 2,098.0 | 18,670.8 | 1,089.5 | 18,562.4 |
| `10370f0ac0` | 2026-12-08 08:59 UTC | 6,804.8 | 2,113.0 | 199,177.2 | 1,071.5 | 1,019.0 | 16,700.8 | 656,646.2 | 8,916.3 | 52,332.0 | 2,273,526.0 | 5,757.4 | 2,098.0 | 18,670.8 | 1,089.5 | 18,595.5 |
| `a424ebfd9b` | 2026-12-08 14:47 UTC | 6,809.6 | 2,113.0 | 199,382.3 | 1,071.5 | 1,019.0 | 16,708.9 | 656,849.2 | 8,925.0 | 52,332.0 | 2,273,526.0 | 5,761.7 | 2,098.0 | 18,685.0 | 1,089.5 | 18,432.9 |
| `f8fd05bc97` | 2026-12-08 18:13 UTC | 6,810.5 | 2,113.0 | 199,387.1 | 1,071.5 | 1,019.0 | 16,708.9 | 657,172.2 | 8,925.0 | 52,332.0 | 2,273,526.0 | 5,762.5 | 2,098.0 | 18,691.6 | 1,089.5 | 18,547.8 |
| `4d46a6f6de` | 2026-12-08 23:35 UTC | 6,808.7 | 2,113.0 | 199,439.3 | 1,061.5 | 1,015.0 | 16,725.5 | 659,314.2 | 8,719.0 | 52,332.0 | 2,279,860.0 | 5,760.6 | 2,098.0 | 18,708.1 | 1,079.5 | 18,485.4 |
| `529a7a5c01` | 2026-12-09 05:09 UTC | 6,808.1 | 2,113.0 | 199,318.3 | 1,061.5 | 1,015.0 | 16,724.8 | 647,335.2 | 8,690.0 | 52,377.0 | 2,279,858.0 | 5,760.0 | 2,098.0 | 18,706.6 | 1,079.5 | 18,492.5 |
| `8f3d16c57d` | 2026-12-09 07:44 UTC | 6,808.1 | 2,113.0 | 199,318.1 | 1,061.5 | 1,015.0 | 16,724.8 | 647,337.2 | 8,690.0 | 52,377.0 | 2,279,858.0 | 5,760.1 | 2,098.0 | 18,706.6 | 1,079.5 | 18,500.7 |
| `fa63720667` | 2026-12-09 17:37 UTC | 6,808.1 | 2,113.0 | 199,318.1 | 1,061.5 | 1,015.0 | 16,724.8 | 647,337.2 | 8,690.0 | 52,377.0 | 2,279,858.0 | 5,760.1 | 2,098.0 | 18,706.6 | 1,079.5 | 18,500.7 |
| `ab770c4e82` | 2026-12-10 06:18 UTC | 6,808.1 | 2,113.0 | 199,318.3 | 1,061.5 | 1,015.0 | 16,724.8 | 647,335.2 | 8,689.0 | 52,377.0 | 2,279,858.0 | 5,760.1 | 2,098.0 | 18,706.6 | 1,079.5 | 18,500.7 |
| `3a0adc2de5` | 2026-12-10 11:40 UTC | 6,837.3 | 2,108.0 | 199,245.1 | 1,061.5 | 1,015.0 | 16,729.2 | 646,766.2 | 8,656.0 | 52,377.0 | 2,279,858.0 | 5,776.2 | 2,098.0 | 18,728.4 | 1,079.5 | 18,485.8 |
| `247e137256` | 2026-12-10 17:29 UTC | 6,837.3 | 2,108.0 | 199,245.1 | 1,061.5 | 1,015.0 | 16,729.2 | 646,766.2 | 8,656.0 | 52,377.0 | 2,279,858.0 | 5,776.2 | 2,098.0 | 18,728.4 | 1,079.5 | 18,501.4 |
| `d7c88b2118` | 2026-12-10 22:12 UTC | 6,837.8 | 2,108.0 | 199,250.1 | 1,064.5 | 1,015.0 | 16,729.5 | 646,849.2 | 8,656.0 | 52,377.0 | 2,279,858.0 | 5,776.5 | 2,098.0 | 18,725.1 | 1,082.5 | 18,495.5 |
| `a58bb1c79d` | 2026-12-11 02:11 UTC | 6,838.4 | 2,108.0 | 199,268.1 | 1,064.5 | 1,015.0 | 16,737.4 | 647,130.2 | 8,656.0 | 52,377.0 | 2,279,860.0 | 5,776.8 | 2,098.0 | 18,733.0 | 1,082.5 | 18,496.4 |
| `ef6de728b8` | 2026-12-11 06:28 UTC | 6,844.2 | 2,109.0 | 199,306.3 | 1,064.5 | 1,015.0 | 16,726.4 | 647,142.2 | 8,712.0 | 52,377.0 | 2,279,860.0 | 5,781.1 | 2,099.0 | 18,720.5 | 1,082.5 | 18,433.3 |
| `3649154578` | 2026-12-11 10:19 UTC | 6,849.0 | 2,104.0 | 199,536.1 | 1,064.5 | 1,015.0 | 16,757.0 | 647,727.2 | 8,722.0 | 52,377.0 | 2,279,862.0 | 5,785.3 | 2,094.0 | 18,741.6 | 1,082.5 | 18,536.1 |
| `37e2e7fab6` | 2026-12-11 14:35 UTC | 6,850.8 | 2,104.0 | 200,049.1 | 1,063.5 | 1,014.0 | 16,808.5 | 647,135.2 | 8,727.0 | 52,377.0 | 2,279,860.0 | 5,772.5 | 2,095.0 | 18,784.0 | 1,081.5 | 18,601.9 |
| `224e3fb04a` | 2026-12-11 18:54 UTC | 6,851.3 | 2,110.0 | 200,081.1 | 1,063.5 | 1,014.0 | 16,818.6 | 647,046.2 | 8,739.0 | 52,377.0 | 2,279,862.0 | 5,778.4 | 2,101.0 | 18,803.4 | 1,081.5 | 18,663.1 |
| `6fcca7ee53` | 2026-12-11 23:11 UTC | 6,836.9 | 2,110.0 | 200,054.1 | 1,062.5 | 1,013.0 | 16,787.1 | 648,662.2 | 8,631.0 | 52,377.0 | 2,279,862.0 | 5,770.6 | 2,101.0 | 18,771.9 | 1,080.5 | 18,650.1 |
| `f66c99fc92` | 2026-12-12 07:36 UTC | 6,835.1 | 2,109.0 | 200,022.3 | 1,062.5 | 1,013.0 | 16,785.6 | 648,699.2 | 8,631.0 | 52,377.0 | 2,279,862.0 | 5,768.7 | 2,099.0 | 18,770.2 | 1,080.5 | 18,638.1 |
| `b717f8b52a` | 2026-12-12 20:49 UTC | 6,568.6 | 2,065.0 | 199,922.3 | 1,035.5 | 1,013.0 | 16,825.0 | 650,344.2 | 8,653.0 | 52,377.0 | 2,279,862.0 | 5,508.8 | 2,086.0 | 18,824.6 | 1,053.5 | 17,478.3 |
| `fe19b9779e` | 2026-12-13 05:28 UTC | 6,543.4 | 2,032.0 | 200,078.3 | 1,033.5 | 1,013.0 | 16,796.9 | 651,666.2 | 8,691.0 | 52,377.0 | 2,279,862.0 | 5,473.3 | 2,051.0 | 18,788.2 | 1,051.5 | 17,528.2 |
| `825c96e225` | 2026-12-14 01:37 UTC | 6,545.5 | 2,037.0 | 200,428.2 | 1,033.5 | 1,013.0 | 16,755.8 | 657,221.2 | 8,666.0 | 52,377.0 | 2,282,330.0 | 5,470.2 | 2,056.0 | 18,722.4 | 1,051.5 | 17,505.8 |
| `cafe92577c` | 2026-12-14 07:44 UTC | 6,546.6 | 2,038.0 | 200,462.2 | 1,033.5 | 1,013.0 | 16,757.9 | 657,178.2 | 8,671.0 | 52,377.0 | 2,282,330.0 | 5,471.2 | 2,057.0 | 18,724.5 | 1,051.5 | 17,450.4 |
| `59d35a12df` | 2026-12-14 11:25 UTC | 6,548.6 | 2,038.0 | 200,555.2 | 1,033.5 | 1,013.0 | 16,763.0 | 657,257.2 | 8,672.0 | 52,377.0 | 2,282,330.0 | 5,477.3 | 2,057.0 | 18,723.5 | 1,051.5 | 17,489.7 |
| `046d9aa1e6` | 2026-12-14 16:04 UTC | 6,557.7 | 1,961.0 | 199,864.2 | 1,033.5 | 1,013.0 | 16,540.0 | 657,259.2 | 8,665.0 | 52,377.0 | 2,282,330.0 | 5,483.1 | 1,981.0 | 18,197.9 | 1,051.5 | 17,520.9 |
| `e9cb498a45` | 2026-12-14 20:22 UTC | 6,571.2 | 1,960.0 | 200,098.2 | 1,033.5 | 1,013.0 | 16,543.8 | 661,179.2 | 8,720.0 | 52,377.0 | 2,282,330.0 | 5,484.6 | 1,980.0 | 18,202.1 | 1,051.5 | 17,563.0 |
| `f3a74cee74` | 2026-12-15 00:19 UTC | 6,569.3 | 1,960.0 | 200,006.2 | 1,033.5 | 1,016.0 | 16,527.1 | 661,402.2 | 8,746.0 | 52,377.0 | 2,282,330.0 | 5,485.4 | 1,980.0 | 18,189.1 | 1,051.5 | 17,404.2 |
| `7c79c91e22` | 2026-12-15 03:57 UTC | 6,584.8 | 1,960.0 | 200,234.3 | 1,033.5 | 1,016.0 | 16,524.5 | 659,996.2 | 8,759.0 | 52,377.0 | 2,282,330.0 | 5,485.8 | 1,980.0 | 18,184.8 | 1,051.5 | 17,437.6 |
| `cc059d41a0` | 2026-12-15 08:16 UTC | 6,586.8 | 1,961.0 | 200,262.2 | 1,033.5 | 1,016.0 | 16,523.8 | 660,142.2 | 8,776.0 | 52,377.0 | 2,282,330.0 | 5,486.8 | 1,980.0 | 18,183.6 | 1,051.5 | 17,458.7 |
| `1ebd80f8d0` | 2026-12-15 12:03 UTC | 6,593.9 | 1,969.0 | 200,415.3 | 1,033.5 | 1,016.0 | 16,538.6 | 660,141.2 | 8,765.0 | 52,377.0 | 2,282,350.0 | 5,500.4 | 1,988.0 | 18,204.6 | 1,051.5 | 17,500.1 |
| `e9cc0d13e1` | 2026-12-15 17:36 UTC | 6,595.4 | 1,969.0 | 200,415.2 | 1,033.5 | 1,016.0 | 16,538.6 | 660,141.2 | 8,765.0 | 52,377.0 | 2,282,350.0 | 5,501.6 | 1,988.0 | 18,204.6 | 1,051.5 | 17,500.8 |
| `826b0570e6` | 2026-12-15 22:09 UTC | 6,596.9 | 1,969.0 | 200,443.2 | 1,033.5 | 1,021.0 | 16,549.0 | 660,109.2 | 8,764.0 | 52,377.0 | 2,282,350.0 | 5,502.6 | 1,988.0 | 18,215.0 | 1,051.5 | 17,558.7 |
| `60c05a47e1` | 2026-12-16 04:06 UTC | 6,619.3 | 1,966.0 | 200,479.2 | 1,036.5 | 1,021.0 | 16,572.9 | 662,686.2 | 8,764.0 | 52,377.0 | 2,282,350.0 | 5,517.0 | 1,986.0 | 18,225.9 | 1,054.5 | 17,585.6 |
| `f5af2ae2df` | 2026-12-16 09:24 UTC | 6,554.1 | 1,949.0 | 200,475.2 | 1,025.5 | 1,020.0 | 15,670.8 | 658,659.2 | 8,674.0 | 50,859.0 | 2,282,630.0 | 5,495.1 | 1,989.0 | 17,289.2 | 1,044.5 | 17,241.2 |
| `976d28a884` | 2026-12-16 12:19 UTC | 6,554.6 | 1,946.0 | 200,868.2 | 1,025.5 | 1,020.0 | 15,809.6 | 658,617.2 | 8,689.0 | 50,859.0 | 2,282,630.0 | 5,494.2 | 1,984.0 | 17,432.6 | 1,044.5 | 16,972.1 |
| `e5b862d26a` | 2026-12-16 16:37 UTC | 6,572.1 | 1,945.0 | 201,268.3 | 1,025.5 | 1,020.0 | 15,902.6 | 659,152.2 | 8,704.0 | 50,860.0 | 2,282,630.0 | 5,505.1 | 1,984.0 | 17,530.6 | 1,044.5 | 17,114.2 |
| `887bb6f373` | 2026-12-16 20:54 UTC | 6,591.1 | 1,945.0 | 201,511.2 | 1,025.5 | 1,020.0 | 15,926.2 | 659,155.2 | 8,706.0 | 50,860.0 | 2,282,630.0 | 5,518.7 | 1,984.0 | 17,567.4 | 1,044.5 | 17,145.1 |
| `e76564fcd6` | 2026-12-17 00:28 UTC | 6,603.3 | 1,947.0 | 201,549.2 | 1,026.5 | 1,020.0 | 15,946.8 | 658,929.2 | 8,725.0 | 50,860.0 | 2,282,630.0 | 5,519.4 | 1,978.0 | 17,572.6 | 1,044.5 | 17,118.4 |
| `b81472aeb3` | 2026-12-17 04:47 UTC | 6,629.4 | 1,947.0 | 201,907.3 | 1,026.5 | 1,020.0 | 16,047.4 | 661,875.2 | 8,746.0 | 50,860.0 | 2,282,630.0 | 5,541.1 | 1,978.0 | 17,664.5 | 1,044.5 | 17,169.1 |
| `c6a9ee39d7` | 2026-12-17 15:36 UTC | 6,630.0 | 1,947.0 | 201,842.2 | 1,026.5 | 1,020.0 | 16,054.4 | 662,273.2 | 8,703.0 | 50,860.0 | 2,282,630.0 | 5,536.9 | 1,978.0 | 17,689.0 | 1,044.5 | 17,170.0 |
| `41f289aaa0` | 2026-12-17 19:58 UTC | 6,626.3 | 1,948.0 | 201,862.2 | 1,026.5 | 1,020.0 | 16,066.2 | 662,239.2 | 8,704.0 | 50,860.0 | 2,282,630.0 | 5,540.6 | 1,979.0 | 17,700.9 | 1,044.5 | 17,150.4 |
| `1e47eb9432` | 2026-12-18 05:51 UTC | 6,626.3 | 1,948.0 | 201,862.3 | 1,026.5 | 1,020.0 | 16,066.2 | 662,239.2 | 8,704.0 | 50,860.0 | 2,282,630.0 | 5,540.6 | 1,979.0 | 17,700.9 | 1,044.5 | 17,148.7 |
| `a3fb2184bf` | 2026-12-18 16:57 UTC | 6,626.3 | 1,948.0 | 201,862.2 | 1,026.5 | 1,020.0 | 16,066.2 | 662,239.2 | 8,704.0 | 50,860.0 | 2,282,630.0 | 5,540.6 | 1,979.0 | 17,700.9 | 1,044.5 | 17,148.7 |
| `def5b64d15` | 2026-12-18 21:35 UTC | 6,626.3 | 1,948.0 | 201,862.3 | 1,026.5 | 1,020.0 | 16,066.2 | 662,239.2 | 8,704.0 | 50,860.0 | 2,282,630.0 | 5,540.6 | 1,979.0 | 17,700.9 | 1,044.5 | 17,148.7 |
| `7a40dcbcac` | 2026-12-19 02:06 UTC | 6,626.3 | 1,948.0 | 201,862.2 | 1,026.5 | 1,020.0 | 16,066.2 | 662,239.2 | 8,723.0 | 50,860.0 | 2,282,630.0 | 5,540.6 | 1,979.0 | 17,700.9 | 1,044.5 | 17,159.6 |
| `59fd359027` | 2026-12-19 07:15 UTC | 6,636.1 | 1,948.0 | 201,940.3 | 1,026.5 | 1,020.0 | 16,090.9 | 662,559.2 | 8,731.0 | 50,860.0 | 2,282,630.0 | 5,550.4 | 1,979.0 | 17,725.5 | 1,044.5 | 17,177.5 |
| `7a50dba55d` | 2026-12-19 11:21 UTC | 6,635.3 | 1,947.0 | 202,204.2 | 1,026.5 | 1,020.0 | 16,184.4 | 662,559.2 | 8,731.0 | 50,860.0 | 2,282,630.0 | 5,550.5 | 1,979.0 | 17,807.8 | 1,044.5 | 17,205.4 |
| `4495b61f50` | 2026-12-19 15:52 UTC | 6,634.6 | 1,947.0 | 202,197.2 | 1,026.5 | 1,020.0 | 16,174.8 | 662,639.2 | 8,731.0 | 50,860.0 | 2,282,630.0 | 5,550.2 | 1,979.0 | 17,798.1 | 1,044.5 | 17,234.5 |
| `9dbc175ef5` | 2026-12-19 20:00 UTC | 6,634.6 | 1,947.0 | 202,197.2 | 1,026.5 | 1,020.0 | 16,174.8 | 662,639.2 | 8,731.0 | 50,860.0 | 2,282,630.0 | 5,551.6 | 1,979.0 | 17,826.1 | 1,044.5 | 17,241.8 |
| `febe6d4849` | 2026-12-19 23:50 UTC | 6,641.0 | 1,949.0 | 202,246.2 | 1,026.5 | 1,020.0 | 16,186.0 | 662,685.2 | 8,729.0 | 50,860.0 | 2,282,630.0 | 5,556.5 | 1,981.0 | 17,828.6 | 1,044.5 | 17,254.5 |
| `f83622ecbe` | 2026-12-20 03:50 UTC | 6,643.0 | 1,951.0 | 202,373.3 | 1,026.5 | 1,020.0 | 16,190.2 | 662,685.2 | 8,729.0 | 50,860.0 | 2,282,630.0 | 5,558.5 | 1,983.0 | 17,838.1 | 1,044.5 | 17,375.5 |
| `37de7a7b47` | 2026-12-20 07:58 UTC | 6,643.9 | 1,952.0 | 202,311.2 | 1,026.5 | 1,020.0 | 16,222.8 | 662,685.2 | 8,729.0 | 50,860.0 | 2,282,630.0 | 5,558.5 | 1,983.0 | 17,850.4 | 1,044.5 | 16,983.6 |
| `e4e1bacc13` | 2026-12-20 12:23 UTC | 6,649.3 | 1,959.0 | 202,403.2 | 1,026.5 | 1,020.0 | 16,235.4 | 662,653.2 | 8,729.0 | 50,860.0 | 2,282,630.0 | 5,564.7 | 1,990.0 | 17,879.2 | 1,044.5 | 16,997.7 |
| `f4317bf799` | 2026-12-20 17:05 UTC | 6,649.3 | 1,959.0 | 202,604.2 | 1,026.5 | 1,020.0 | 16,239.8 | 662,653.2 | 8,729.0 | 50,860.0 | 2,282,630.0 | 5,564.6 | 1,990.0 | 17,913.4 | 1,044.5 | 17,002.3 |
| `65814ffd70` | 2026-12-20 21:20 UTC | 6,647.3 | 1,957.0 | 202,639.2 | 1,026.5 | 1,020.0 | 16,238.9 | 662,653.2 | 8,722.0 | 50,860.0 | 2,282,630.0 | 5,562.7 | 1,988.0 | 17,916.9 | 1,044.5 | 17,001.5 |
| `6dc46b9efa` | 2026-12-21 01:25 UTC | 6,647.4 | 1,957.0 | 202,645.3 | 1,026.5 | 1,020.0 | 16,238.9 | 662,488.2 | 8,724.0 | 50,860.0 | 2,282,630.0 | 5,562.6 | 1,988.0 | 17,916.9 | 1,044.5 | 17,001.7 |
| `f88fc0f3c1` | 2026-12-21 06:08 UTC | 6,647.7 | 1,957.0 | 202,664.2 | 1,026.5 | 1,020.0 | 16,251.1 | 662,443.2 | 8,724.0 | 50,860.0 | 2,282,630.0 | 5,562.7 | 1,988.0 | 17,929.1 | 1,044.5 | 17,006.8 |

</details>

## Where do the instructions go?

Self instructions per unit by symbol, differenced like the totals (`callgrind_annotate` over both runs): a bar is that symbol's share of the row's instructions, and the fold lists every symbol the baseline keeps.

![Where transition spends its instructions, 4 seats: list_with 12.7%; emit_control_body 8.9%; run_step 7.8%; dispatch 6.8%; try_enumerate 5.2%; deliver_all 5.0%; set 2.9%; refresh_closure 2.8%; apply 2.3%; commit 2.1%](img/where-transition-spends-its-instructions-4-seats.svg)

![Where search_mark spends its instructions, 4 seats: refresh_closure 8.7%; refresh 6.3%; list_with 5.7%; emit_control_body 3.5%; run 3.1%; rollback_kept 3.1%; unlistened 3.0%; restore 2.9%; run_step 2.8%; seed_walk 2.3%](img/where-search-mark-spends-its-instructions-4-seats.svg)

**`list_with` is the largest symbol of one `transition@4`, at 12.7% of the row; `refresh_closure` is the largest symbol of one `search_mark@4`, at 8.7% of the row.**

<details>
<summary>Full numbers: every listed symbol</summary>

| Row | Symbol | Instructions per unit | Share |
|---|---|---:|---:|
| `transition@4` | `gx_core::control::cast::list_help::list_with` | 843.1 | 12.7% |
| `transition@4` | `gx_state::event::emit::control::emit_fast::emit_control_body` | 592.6 | 8.9% |
| `transition@4` | `gx_core::control::run_step` | 519.8 | 7.8% |
| `transition@4` | `gx_core::control::dispatch` | 451.8 | 6.8% |
| `transition@4` | `gx_core::legal::try_enumerate` | 347.1 | 5.2% |
| `transition@4` | `gx_core::control::choose::delivery::deliver_all` | 334.3 | 5.0% |
| `transition@4` | `Ctx::set` | 195.4 | 2.9% |
| `transition@4` | `gx_view::derive::refresh_closure` | 183.9 | 2.8% |
| `transition@4` | `gx_core::control::apply` | 154.0 | 2.3% |
| `transition@4` | `gx_core::act::commit::commit` | 137.5 | 2.1% |
| `search_mark@4` | `gx_view::derive::refresh_closure` | 1,421.9 | 8.7% |
| `search_mark@4` | `gx_view::sba_cand::refresh` | 1,029.0 | 6.3% |
| `search_mark@4` | `gx_core::control::cast::list_help::list_with` | 931.9 | 5.7% |
| `search_mark@4` | `gx_state::event::emit::control::emit_fast::emit_control_body` | 568.0 | 3.5% |
| `search_mark@4` | `gx_core::control::cast::run` | 510.1 | 3.1% |
| `search_mark@4` | `MarkBuffer::rollback_kept` | 500.8 | 3.1% |
| `search_mark@4` | `gx_core::act::listen::unlistened` | 494.4 | 3.0% |
| `search_mark@4` | `Restore::restore` | 473.4 | 2.9% |
| `search_mark@4` | `gx_core::control::run_step` | 447.1 | 2.8% |
| `search_mark@4` | `gx_view::chars::members::seed_walk` | 378.9 | 2.3% |

</details>

## How does cost grow with the board?

**A pass on gaussian grows by 529.8 instructions per added permanent, dirac's by 27.1, measured at `b8f12d7605`: the gap widened with the board.** Stale: the sweep was last run on 2026-11-30, before most of the gated rows' fall above. The growth is bookkeeping that runs though nothing changed; the [scaling sweep](methods.md#scaling-with-the-board) names it and re-runs it (`tools/bench/scale.py`).

![Pass at priority as permanents grow: gaussian 24,194, 34,774, 55,934, 98,366; dirac 3,490, 4,030, 5,248, 7,270](img/pass-at-priority-as-permanents-grow.svg)

<details>
<summary>How it is measured: one axis swept from a fixed base</summary>

Each axis is swept on its own from a base of 4 seats and 10 creatures each, on gaussian and on dirac, and fitted to a line; Callgrind `Ir` per decision. The other five axes, the slopes and the crossings are in [methods and data](methods.md#scaling-with-the-board).

</details>

## Every engine-to-engine number

Eight questions, each number with its ratio to the best of the three. gaussian's column is this baseline; dirac's and gorge's were taken at gorge `28d54c578e` on 2026-11-30 and are stale.

<details>
<summary>Full numbers: eight questions on three engines, and why each is or is not like for like</summary>

| Question | gaussian | dirac | gorge | Comparable? |
|---|---:|---:|---:|---|
| One pass-only decision | 6,648&nbsp;(best) | 17,823&nbsp;(2.7x) | 149,243&nbsp;(22.5x) | partly [1] |
| One pass-only turn | 218,709&nbsp;(best) | 586,377&nbsp;(2.7x) | 4,895,170&nbsp;(22.4x) | partly [2] |
| Copy one mid-game state | 50,860&nbsp;(11.1x) | 4,590&nbsp;(best) | 390,470&nbsp;(85.1x) | partly [3] |
| Try one move, take it back | 16,251&nbsp;(best) | 804,365&nbsp;(49.5x) | 1,849,108&nbsp;(113.8x) | partly [4] |
| Bytes of one game | 234,744&nbsp;(5.5x) | 42,576&nbsp;(best) | 758,768&nbsp;(17.8x) | partly [5] |
| Allocations per decision | 0&nbsp;(best) | 0&nbsp;(best) | 11.5&nbsp;(best is 0) | yes [6] |
| One real game, same decks | 12,932,841&nbsp;(1.0x) | 12,461,146&nbsp;(best) | 137,729,548&nbsp;(11.1x) | partly [7] |
| One search sim, depth 8 | 145,440&nbsp;(1.3x) | 108,267&nbsp;(best) | to be measured | yes [8] |

Why each row is or is not like for like:

1. same pass-only workload, but stub cards against compiled cards; Callgrind `Ir`.
2. the row above times decisions per turn (32.9 / 32.9 / 32.8); a pass-only turn, not a played one; gaussian's decisions per turn are carried from an earlier count, not re-measured by the refresh.
3. same operation on states of different sizes; Callgrind counts every copied word (hardware counter: 7,254 / 1,031 / 309,199).
4. gaussian undoes, the references copy then drop; dirac with every decision posed (`NoElide`).
5. gaussian is store + `derived` (`Scratch` is per thread), dirac its fixed state; gorge has no fixed size, so this is what one full clone allocates, event log included.
6. allocation calls per posed decision of the same pass-only game.
7. all three play the identical 23-turn game (the same lands, casts, attackers, combat damage and winner); per game, since a decision means different things per engine (gaussian poses each payment, gorge declares attackers at once, dirac pays itself); gaussian's is `real_game` per posed decision times 1,053 posed decisions; every decision posed on the references.
8. the same roots, actions and rollouts on the real game ([search sim](methods.md#search-sim)); gaussian by mark and rollback with explicit payment (`search_sim_d8_mark`, this baseline), dirac by fork, every decision posed; gorge not run.

The dirac and gorge columns are not reproducible from this repository: their drivers are untracked copies (each row in [`bench-reference.json`](../hld/spec/bench-reference.json) says so).

</details>

## How does gaussian compare with cantrip and mtg-kernel?

**Inside the engine, on the same two-seat games, gaussian spent 13.8M instructions a game against cantrip's 203M: 15x fewer, measured at `6858d2f0a2` and `9163f83f1a` on 2026-12-19.** On a Burn list with one card swapped for lands, which both play, the gap is 5.5x. mtg-kernel cannot play these decks; on its own Burn mirror its whole process spent 186M a game against gaussian's 10.8M in the engine (14.9M whole) on the same list, measured at `30572d5f13` and `6858d2f0a2`. No wall time was taken (the machine was loaded); the 2026-12-02 row is stale.

[cantrip](https://github.com/cantrip-rs/cantrip-rs) and [mtg-kernel](https://github.com/mtg-kernel/mtg-kernel) are rules engines written in Rust, built unmodified from their public source and run only as a sandboxed user with no network. gaussian deals and cantrip plays the same start lines through gaussian's adapter ([`tools/xengine/third-party`](../../tools/xengine/third-party/README.md)); both answer with the same seeded random draw over the canonical options, so the games are identical (300 of 300 matched on each pair). mtg-kernel plays only its own catalog decks with its own shuffle, driven through its public session API (the raw step function beneath it was not measured) by a uniform draw over its legal actions.

| Two seats, one core, random policy: instructions per game, in the engine (Callgrind) / whole process (hardware counter) | gaussian, fat LTO | cantrip, its release profile, no LTO (fat LTO) | mtg-kernel, its release profile, thin LTO |
|---|---:|---:|---:|
| 40-card mono white against mono blue (12-02's pair 1), the same 300 games, measured at `6858d2f0a2`, `9163f83f1a` | 13.8M / 17.4M | 203M / 555M (192M / 511M) | cannot play these decks |
| mtg-kernel's 60-card Burn mirror, own shuffles, measured at `6858d2f0a2`, `30572d5f13` | 10.8M / 14.9M | lacks 1 of its 12 cards | 186M (284M in its full session) |
| That Burn list with 4 basic lands for that card, the same 300 games, measured at `6858d2f0a2`, `9163f83f1a` | 9.8M / 13.8M | 54M / 361M (51M / 331M) | not run |
| Wall time per game, pair 1, fixed policy, one quiet core, **stale**, measured at `bc2e185226`, `bf480c7c26` on 2026-12-02 | 698 us | 9,950 us (9,432 us) | not measured |

In the engine means Callgrind's `xe_engine_step` frame over games 21 to 60 of the same start lines: every deal and answer, without the adapter that turns each engine's requests into canonical options or the policy; most of cantrip's whole-process count falls outside that frame, in the adapter gaussian wrote. mtg-kernel's count is its whole process, since its driver only draws a number; its fast session is the allocation-light one its actors use, its full session the one its training wire uses. Peak memory over 300 games, measured at the same commits: gaussian 93 MB and cantrip 103 MB on pair 1, mtg-kernel 13 MB on Burn. Not like for like: a decision means different things on each engine (on pair 1, 181 canonical decisions a game for gaussian, 740 requests for cantrip; 140 for mtg-kernel on Burn), so the table is per game; mtg-kernel plays the same list, not the same games; the engines support different cards and rules; all three were built with rustc 1.98.0 (mtg-kernel pins 1.94.1). Wall time is to measure on a quiet box (load under 0.1 per core), as [the 12-02 report](../reports/wall-clock-2026-12-02.md) did.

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
- [Games on real hardware](../reports/wall-clock-2026-12-02.md): the 2026-12-02 wall-clock run of four engines, every row and how it was taken.
- [Policy cost](../policy-cost.md): what each bot policy costs per decision.
- [14 speed and allocation](../hld/14-speed-alloc.md): why speed is counted in instructions.

---

*Provenance.* Measured at `f88fc0f3c1` on 2026-12-21 06:08 UTC, release profile (fat link-time optimisation, 1 codegen unit), binary SHA-256 `bf4b63e4d632740e`. Counters and tools: Callgrind from valgrind-3.26.0; the hardware counter from perf version 7.0.14; rustc 1.98.0 (88d9e12ae 2026-08-18); C library glibc 2.43; hardware-counter host x86_64 cpu family 26, model 68, stepping 0, kernel 7.0.0-44-generic, 1-minute load 18.9 to 18.2 on 32 cores. Reference engines: gorge and dirac at gorge `28d54c578e`; their numbers are not reproducible from this repository unless a row says so. Every number on this page with its source file, row and counter: [`bench-manifest.json`](../hld/spec/bench-manifest.json). Re-make it: `python3 tools/bench/refresh.py`.
