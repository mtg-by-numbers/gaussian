# How fast is gaussian

The same work counted in machine instructions on gaussian and on the two reference engines, dirac and gorge. Fewer is faster; every bar carries its count and its ratio to the best. Numbers from: gaussian commit `7a40dcbcac`, release profile (fat link-time optimisation, 1 codegen unit); gorge and dirac at gorge commit `28d54c578e`. How they are taken: [methods and data](methods.md).

<div class="stats"><a class="stat" href="#what-does-a-four-seat-commander-game-cost"><span class="stat-q">One Commander decision</span><span class="stat-v">17,160</span><span class="stat-u">instructions, four seats</span><span class="stat-c">34x fewer than dirac (not like for like: other decks, counter and unit)</span></a><a class="stat" href="#what-does-a-four-seat-commander-game-cost"><span class="stat-q">Commander search sim, depth 8</span><span class="stat-v">292k</span><span class="stat-u">instructions, four-seat roots</span><span class="stat-c"></span></a><a class="stat" href="#what-does-a-whole-game-cost"><span class="stat-q">One whole game</span><span class="stat-v">12.9M</span><span class="stat-u">instructions, same real decks</span><span class="stat-c">1.0x more than dirac, 11x fewer than gorge</span></a><a class="stat" href="#what-does-trying-a-move-cost"><span class="stat-q">Try a move, take it back</span><span class="stat-v">16,066</span><span class="stat-u">instructions, by undo</span><span class="stat-c">50x fewer than dirac, 115x fewer than gorge</span></a><a class="stat" href="#what-does-a-four-seat-commander-game-cost"><span class="stat-q">One whole Commander game</span><span class="stat-v">114.1M</span><span class="stat-u">instructions, four seats</span><span class="stat-c"></span></a></div>

Per decision gaussian sits below both reference engines, trying a move is the cheapest of the three (50x below the next) because gaussian undoes instead of copying, and its copy costs 11x dirac's under Callgrind (7x on the hardware counter) because its state is 5.5x larger, though it stays below gorge's pointer-graph copy; the real-game and search-sim rows put the engines on the identical game of real cards, while the pass-only rows still run stub cards on gaussian. Every dirac and gorge figure is not reproducible from this repository ([why](methods.md#method-and-sources)).

## What does a four-seat Commander game cost?

**gaussian plays one Commander decision, four seats, in 17,160 instructions: 34x fewer than dirac (not like for like: other decks, counter and unit).**

![One Commander decision, four seats: gaussian 17,160; dirac (own pod) 584,002](img/one-commander-decision-four-seats.svg)

![One whole Commander game: gaussian 114,144,939](img/one-whole-commander-game.svg)

<details>
<summary>How it is measured: the Commander game, four seats</summary>

Four seats play a Commander game of real cards from a fixed Commander deck list, each with its commander, to its end or its turn cap. gaussian's count is Callgrind instructions per posed decision. dirac's row is only partly like for like: it plays its own Commander decks, its figure is the hardware counter over a whole transition (one transition spans the elided decisions up to the next posed one), and it is not re-taken here.

</details>

## What does a search cost on four seats?

**gaussian's depth-8 mark sim costs 291,508 instructions on Commander roots against 144,732 on plain roots: 2.0x more than plain roots.**

A search explores moves without playing them. One search sim makes a child of the root, applies one action, plays D decisions on, reads the leaf and throws the child away.

![One search sim: from the root decision make a child (mark, or fork), apply the action, roll out D decisions, read the leaf, roll back or discard, then the next sim](img/flow-search-sim.svg)

![One search sim by rollout depth: gaussian mark at D = 32 497,653; gaussian fork at D = 32 419,351; gaussian mark, Commander at D = 32 977,667; gaussian fork, Commander at D = 32 836,519; dirac fork at D = 32 403,154](img/one-search-sim-by-rollout-depth.svg)

![One searched decision at a budget, depth 8: 100 sims gaussian 14,473,190, gaussian, Commander 29,150,780, dirac 10,826,700; 1,000 sims gaussian 144,731,900, gaussian, Commander 291,507,800, dirac 108,267,000](img/one-searched-decision-at-a-budget-depth-8.svg)

<details>
<summary>How it is measured: roots, depth, payment</summary>

![Explicit payment against automatic, mark child: D = 0 explicit 46,251, automatic 43,155; D = 8 explicit 144,732, automatic 141,555; D = 32 explicit 497,653, automatic 488,324](img/explicit-payment-against-automatic-mark-child.svg)

Plain roots are the two-deck real game; Commander roots are the four-seat Commander game. Explicit payment poses one decision per mana ability; automatic payment lets the engine pay itself.

</details>

## What does one decision cost?

**gaussian answers a pass in 6,626 instructions: 2.7x fewer than dirac, 23x fewer than gorge.**

![One pass-only decision: gaussian 6,626; dirac 17,823; gorge 149,243](img/one-pass-only-decision.svg)

<details>
<summary>How it is measured: the pass-only game, per turn, allocations</summary>

One posed decision of a four-seat game where every seat passes: same pass-only workload, but stub cards against compiled cards; Callgrind `Ir`. A pass-only turn is that times decisions per turn (32.9 / 32.9 / 32.8). Allocations are allocation calls per posed decision of the same pass-only game.

![One pass-only turn: gaussian 218,005; dirac 586,377; gorge 4,895,170](img/one-pass-only-turn.svg)

![Allocations per pass-only decision: gaussian 0; dirac 0; gorge 12](img/allocations-per-pass-only-decision.svg)

</details>

## What does trying a move cost?

**Undo makes a search step cheap: 16,066 instructions to try one move and take it back, 50x fewer than dirac's copy-and-drop.** Copying is where gaussian pays: its state is larger, so a whole search sim still costs more than dirac's.

![Per action tried, Callgrind Ir: dirac fork 804,365; gaussian mark 16,066; gaussian fork 59,372; gorge fork 1,849,108](img/per-action-tried-callgrind-ir.svg)

<details>
<summary>How it is measured: copy cost, state size, the search sim at depth 8</summary>

One action tried at a main-phase priority, four seats: gaussian undoes, the references copy then drop; dirac with every decision posed (`NoElide`). Copying one state: same operation on states of different sizes; Callgrind counts every copied word (hardware counter: 7,254 / 1,031 / 309,199). Bytes: gaussian is store + `derived` (`Scratch` is per thread), dirac its fixed state; gorge has no fixed size, so this is what one full clone allocates, event log included. Search sim: the same roots, actions and rollouts on the real game ([search sim](methods.md#search-sim)); gaussian by mark and rollback with explicit payment, dirac by fork, every decision posed; gorge not run.

![Copy one mid-game state: gaussian 50,860; dirac 4,590; gorge 390,470](img/copy-one-mid-game-state.svg)

![Bytes of one game: gaussian 234,744; dirac 42,576; gorge 758,768](img/bytes-of-one-game.svg)

</details>

## What does a whole game cost?

**On the identical 23-turn game of real cards, gaussian spends 12.9M instructions: 1.0x more than dirac, 11x fewer than gorge.**

![One real game on the same decks: gaussian 12,870,398; dirac 12,461,146; gorge 137,729,548](img/one-real-game-on-the-same-decks.svg)

<details>
<summary>How it is measured: the same game on three engines</summary>

All three play the identical 23-turn game (the same lands, casts, attackers, combat damage and winner); per game, since a decision means different things per engine (gaussian poses each payment, gorge declares attackers at once, dirac pays itself); gaussian's is `real_game` per posed decision times 1,053 posed decisions; every decision posed on the references.

</details>

## How has it moved?

The bot re-measures against the committed baseline and publishes the result as the next one; each baseline keeps the rows it measured. The rows charted here are the gated ones, the same rows the merge queue watches for a regression, each as a share of the first release-profile baseline below. A dash in the fold is a row that baseline did not measure.

![Gated rows over the bot's baselines, first release baseline = 100: search_mark@4 100 to 46.6; trigger_wipe@4 100 to 79.9; replace_choice@4 100 to 17.4; fork@4 100 to 68.7; blob@4 100 to 77.1; transition@8 100 to 63.5; legal@8 100 to 63.7; search_mark@8 100 to 40.5; derive_dirty1@8 100 to 23.4](img/gated-rows-over-the-bot-s-baselines-first-release-baseline-1.svg)

Change against the previous baseline, `def5b64`, on each gated row more than 2% away from it: Callgrind `Ir`, so a positive change is more instructions, which is worse.

No row moved more than 2% since `def5b64`.

<details>
<summary>Full numbers: every baseline</summary>

| Commit | Date | `search_mark@4` | `trigger_wipe@4` | `replace_choice@4` | `fork@4` | `blob@4` | `transition@8` | `legal@8` | `search_mark@8` | `derive_dirty1@8` | `real_cmdr_game@4` |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `cc0b55dbb8` | 2026-11-29 | 34,500.6 | 829,233.2 | 50,078.0 | 73,989.0 | 2,959,177.0 | 8,718.6 | 3,108.0 | 43,663.8 | 4,468.0 | – |
| `8a75409a3f` | 2026-12-01 20:20 UTC | 24,222.9 | 778,061.2 | 29,272.3 | 74,217.0 | 2,959,077.0 | 8,678.0 | 2,832.0 | 28,227.4 | 3,335.0 | 24,995.2 |
| `80e0c253bf` | 2026-12-04 10:42 UTC | 19,667.5 | 605,064.2 | 9,434.0 | 72,234.0 | 2,252,246.0 | 7,191.0 | 2,494.0 | 23,101.4 | 2,252.0 | 21,521.5 |
| `6934a32a03` | 2026-12-04 14:41 UTC | 19,794.8 | 609,864.2 | 9,439.0 | 72,234.0 | 2,252,246.0 | 7,168.5 | 2,498.0 | 23,125.2 | 2,006.0 | 21,489.3 |
| `30125ccc2b` | 2026-12-05 06:54 UTC | 16,320.2 | 650,122.2 | 8,568.0 | 60,796.0 | 2,252,790.0 | 6,140.4 | 2,433.0 | 18,403.8 | 1,060.5 | 24,094.0 |
| `b8d93af481` | 2026-12-05 11:40 UTC | 16,590.4 | 644,168.2 | 8,806.0 | 52,332.0 | 2,273,526.0 | 5,992.2 | 2,293.0 | 18,666.6 | 1,066.5 | 23,520.1 |
| `63b9f664e6` | 2026-12-05 16:50 UTC | 16,601.2 | 644,206.2 | 8,861.0 | 52,332.0 | 2,273,528.0 | 5,996.3 | 2,293.0 | 18,674.1 | 1,066.5 | 23,533.6 |
| `448e20c08b` | 2026-12-05 20:02 UTC | 16,760.4 | 645,258.2 | 8,861.0 | 52,332.0 | 2,273,526.0 | 5,995.6 | 2,300.0 | 18,736.0 | 1,072.5 | 23,791.0 |
| `ea42fb18f4` | 2026-12-05 23:57 UTC | 16,982.8 | 645,204.2 | 8,862.0 | 52,332.0 | 2,273,526.0 | 6,162.2 | 2,447.0 | 18,958.0 | 1,075.5 | 23,516.9 |
| `7426a075ec` | 2026-12-06 04:48 UTC | 16,727.0 | 646,543.2 | 8,917.0 | 52,332.0 | 2,273,526.0 | 5,767.0 | 2,009.0 | 18,728.5 | 1,075.5 | 23,358.8 |
| `5a61595f80` | 2026-12-06 08:46 UTC | 16,833.9 | 648,882.2 | 8,923.0 | 52,332.0 | 2,273,526.0 | 5,684.6 | 2,033.0 | 18,809.1 | 1,085.5 | 19,668.3 |
| `8a6fad5b92` | 2026-12-06 12:50 UTC | 16,636.9 | 650,230.2 | 8,833.0 | 52,332.0 | 2,273,526.0 | 5,745.4 | 2,097.0 | 18,610.6 | 1,084.5 | 18,312.4 |
| `10a53369f4` | 2026-12-06 21:42 UTC | 16,646.2 | 653,255.2 | 8,848.0 | 52,332.0 | 2,273,526.0 | 5,747.2 | 2,099.0 | 18,633.9 | 1,087.5 | 18,401.1 |
| `ca2af15201` | 2026-12-08 01:17 UTC | 16,683.6 | 656,110.2 | 8,924.0 | 52,332.0 | 2,273,526.0 | 5,759.3 | 2,099.0 | 18,652.8 | 1,089.5 | 18,529.5 |
| `6eae72be58` | 2026-12-08 04:57 UTC | 16,700.8 | 656,057.2 | 8,925.0 | 52,332.0 | 2,273,526.0 | 5,757.1 | 2,098.0 | 18,670.8 | 1,089.5 | 18,562.4 |
| `10370f0ac0` | 2026-12-08 08:59 UTC | 16,700.8 | 656,646.2 | 8,916.3 | 52,332.0 | 2,273,526.0 | 5,757.4 | 2,098.0 | 18,670.8 | 1,089.5 | 18,595.5 |
| `a424ebfd9b` | 2026-12-08 14:47 UTC | 16,708.9 | 656,849.2 | 8,925.0 | 52,332.0 | 2,273,526.0 | 5,761.7 | 2,098.0 | 18,685.0 | 1,089.5 | 18,432.9 |
| `f8fd05bc97` | 2026-12-08 18:13 UTC | 16,708.9 | 657,172.2 | 8,925.0 | 52,332.0 | 2,273,526.0 | 5,762.5 | 2,098.0 | 18,691.6 | 1,089.5 | 18,547.8 |
| `4d46a6f6de` | 2026-12-08 23:35 UTC | 16,725.5 | 659,314.2 | 8,719.0 | 52,332.0 | 2,279,860.0 | 5,760.6 | 2,098.0 | 18,708.1 | 1,079.5 | 18,485.4 |
| `529a7a5c01` | 2026-12-09 05:09 UTC | 16,724.8 | 647,335.2 | 8,690.0 | 52,377.0 | 2,279,858.0 | 5,760.0 | 2,098.0 | 18,706.6 | 1,079.5 | 18,492.5 |
| `8f3d16c57d` | 2026-12-09 07:44 UTC | 16,724.8 | 647,337.2 | 8,690.0 | 52,377.0 | 2,279,858.0 | 5,760.1 | 2,098.0 | 18,706.6 | 1,079.5 | 18,500.7 |
| `fa63720667` | 2026-12-09 17:37 UTC | 16,724.8 | 647,337.2 | 8,690.0 | 52,377.0 | 2,279,858.0 | 5,760.1 | 2,098.0 | 18,706.6 | 1,079.5 | 18,500.7 |
| `ab770c4e82` | 2026-12-10 06:18 UTC | 16,724.8 | 647,335.2 | 8,689.0 | 52,377.0 | 2,279,858.0 | 5,760.1 | 2,098.0 | 18,706.6 | 1,079.5 | 18,500.7 |
| `3a0adc2de5` | 2026-12-10 11:40 UTC | 16,729.2 | 646,766.2 | 8,656.0 | 52,377.0 | 2,279,858.0 | 5,776.2 | 2,098.0 | 18,728.4 | 1,079.5 | 18,485.8 |
| `247e137256` | 2026-12-10 17:29 UTC | 16,729.2 | 646,766.2 | 8,656.0 | 52,377.0 | 2,279,858.0 | 5,776.2 | 2,098.0 | 18,728.4 | 1,079.5 | 18,501.4 |
| `d7c88b2118` | 2026-12-10 22:12 UTC | 16,729.5 | 646,849.2 | 8,656.0 | 52,377.0 | 2,279,858.0 | 5,776.5 | 2,098.0 | 18,725.1 | 1,082.5 | 18,495.5 |
| `a58bb1c79d` | 2026-12-11 02:11 UTC | 16,737.4 | 647,130.2 | 8,656.0 | 52,377.0 | 2,279,860.0 | 5,776.8 | 2,098.0 | 18,733.0 | 1,082.5 | 18,496.4 |
| `ef6de728b8` | 2026-12-11 06:28 UTC | 16,726.4 | 647,142.2 | 8,712.0 | 52,377.0 | 2,279,860.0 | 5,781.1 | 2,099.0 | 18,720.5 | 1,082.5 | 18,433.3 |
| `3649154578` | 2026-12-11 10:19 UTC | 16,757.0 | 647,727.2 | 8,722.0 | 52,377.0 | 2,279,862.0 | 5,785.3 | 2,094.0 | 18,741.6 | 1,082.5 | 18,536.1 |
| `37e2e7fab6` | 2026-12-11 14:35 UTC | 16,808.5 | 647,135.2 | 8,727.0 | 52,377.0 | 2,279,860.0 | 5,772.5 | 2,095.0 | 18,784.0 | 1,081.5 | 18,601.9 |
| `224e3fb04a` | 2026-12-11 18:54 UTC | 16,818.6 | 647,046.2 | 8,739.0 | 52,377.0 | 2,279,862.0 | 5,778.4 | 2,101.0 | 18,803.4 | 1,081.5 | 18,663.1 |
| `6fcca7ee53` | 2026-12-11 23:11 UTC | 16,787.1 | 648,662.2 | 8,631.0 | 52,377.0 | 2,279,862.0 | 5,770.6 | 2,101.0 | 18,771.9 | 1,080.5 | 18,650.1 |
| `f66c99fc92` | 2026-12-12 07:36 UTC | 16,785.6 | 648,699.2 | 8,631.0 | 52,377.0 | 2,279,862.0 | 5,768.7 | 2,099.0 | 18,770.2 | 1,080.5 | 18,638.1 |
| `b717f8b52a` | 2026-12-12 20:49 UTC | 16,825.0 | 650,344.2 | 8,653.0 | 52,377.0 | 2,279,862.0 | 5,508.8 | 2,086.0 | 18,824.6 | 1,053.5 | 17,478.3 |
| `fe19b9779e` | 2026-12-13 05:28 UTC | 16,796.9 | 651,666.2 | 8,691.0 | 52,377.0 | 2,279,862.0 | 5,473.3 | 2,051.0 | 18,788.2 | 1,051.5 | 17,528.2 |
| `825c96e225` | 2026-12-14 01:37 UTC | 16,755.8 | 657,221.2 | 8,666.0 | 52,377.0 | 2,282,330.0 | 5,470.2 | 2,056.0 | 18,722.4 | 1,051.5 | 17,505.8 |
| `cafe92577c` | 2026-12-14 07:44 UTC | 16,757.9 | 657,178.2 | 8,671.0 | 52,377.0 | 2,282,330.0 | 5,471.2 | 2,057.0 | 18,724.5 | 1,051.5 | 17,450.4 |
| `59d35a12df` | 2026-12-14 11:25 UTC | 16,763.0 | 657,257.2 | 8,672.0 | 52,377.0 | 2,282,330.0 | 5,477.3 | 2,057.0 | 18,723.5 | 1,051.5 | 17,489.7 |
| `046d9aa1e6` | 2026-12-14 16:04 UTC | 16,540.0 | 657,259.2 | 8,665.0 | 52,377.0 | 2,282,330.0 | 5,483.1 | 1,981.0 | 18,197.9 | 1,051.5 | 17,520.9 |
| `e9cb498a45` | 2026-12-14 20:22 UTC | 16,543.8 | 661,179.2 | 8,720.0 | 52,377.0 | 2,282,330.0 | 5,484.6 | 1,980.0 | 18,202.1 | 1,051.5 | 17,563.0 |
| `f3a74cee74` | 2026-12-15 00:19 UTC | 16,527.1 | 661,402.2 | 8,746.0 | 52,377.0 | 2,282,330.0 | 5,485.4 | 1,980.0 | 18,189.1 | 1,051.5 | 17,404.2 |
| `7c79c91e22` | 2026-12-15 03:57 UTC | 16,524.5 | 659,996.2 | 8,759.0 | 52,377.0 | 2,282,330.0 | 5,485.8 | 1,980.0 | 18,184.8 | 1,051.5 | 17,437.6 |
| `cc059d41a0` | 2026-12-15 08:16 UTC | 16,523.8 | 660,142.2 | 8,776.0 | 52,377.0 | 2,282,330.0 | 5,486.8 | 1,980.0 | 18,183.6 | 1,051.5 | 17,458.7 |
| `1ebd80f8d0` | 2026-12-15 12:03 UTC | 16,538.6 | 660,141.2 | 8,765.0 | 52,377.0 | 2,282,350.0 | 5,500.4 | 1,988.0 | 18,204.6 | 1,051.5 | 17,500.1 |
| `e9cc0d13e1` | 2026-12-15 17:36 UTC | 16,538.6 | 660,141.2 | 8,765.0 | 52,377.0 | 2,282,350.0 | 5,501.6 | 1,988.0 | 18,204.6 | 1,051.5 | 17,500.8 |
| `826b0570e6` | 2026-12-15 22:09 UTC | 16,549.0 | 660,109.2 | 8,764.0 | 52,377.0 | 2,282,350.0 | 5,502.6 | 1,988.0 | 18,215.0 | 1,051.5 | 17,558.7 |
| `60c05a47e1` | 2026-12-16 04:06 UTC | 16,572.9 | 662,686.2 | 8,764.0 | 52,377.0 | 2,282,350.0 | 5,517.0 | 1,986.0 | 18,225.9 | 1,054.5 | 17,585.6 |
| `f5af2ae2df` | 2026-12-16 09:24 UTC | 15,670.8 | 658,659.2 | 8,674.0 | 50,859.0 | 2,282,630.0 | 5,495.1 | 1,989.0 | 17,289.2 | 1,044.5 | 17,241.2 |
| `976d28a884` | 2026-12-16 12:19 UTC | 15,809.6 | 658,617.2 | 8,689.0 | 50,859.0 | 2,282,630.0 | 5,494.2 | 1,984.0 | 17,432.6 | 1,044.5 | 16,972.1 |
| `e5b862d26a` | 2026-12-16 16:37 UTC | 15,902.6 | 659,152.2 | 8,704.0 | 50,860.0 | 2,282,630.0 | 5,505.1 | 1,984.0 | 17,530.6 | 1,044.5 | 17,114.2 |
| `887bb6f373` | 2026-12-16 20:54 UTC | 15,926.2 | 659,155.2 | 8,706.0 | 50,860.0 | 2,282,630.0 | 5,518.7 | 1,984.0 | 17,567.4 | 1,044.5 | 17,145.1 |
| `e76564fcd6` | 2026-12-17 00:28 UTC | 15,946.8 | 658,929.2 | 8,725.0 | 50,860.0 | 2,282,630.0 | 5,519.4 | 1,978.0 | 17,572.6 | 1,044.5 | 17,118.4 |
| `b81472aeb3` | 2026-12-17 04:47 UTC | 16,047.4 | 661,875.2 | 8,746.0 | 50,860.0 | 2,282,630.0 | 5,541.1 | 1,978.0 | 17,664.5 | 1,044.5 | 17,169.1 |
| `c6a9ee39d7` | 2026-12-17 15:36 UTC | 16,054.4 | 662,273.2 | 8,703.0 | 50,860.0 | 2,282,630.0 | 5,536.9 | 1,978.0 | 17,689.0 | 1,044.5 | 17,170.0 |
| `41f289aaa0` | 2026-12-17 19:58 UTC | 16,066.2 | 662,239.2 | 8,704.0 | 50,860.0 | 2,282,630.0 | 5,540.6 | 1,979.0 | 17,700.9 | 1,044.5 | 17,150.4 |
| `1e47eb9432` | 2026-12-18 05:51 UTC | 16,066.2 | 662,239.2 | 8,704.0 | 50,860.0 | 2,282,630.0 | 5,540.6 | 1,979.0 | 17,700.9 | 1,044.5 | 17,148.7 |
| `a3fb2184bf` | 2026-12-18 16:57 UTC | 16,066.2 | 662,239.2 | 8,704.0 | 50,860.0 | 2,282,630.0 | 5,540.6 | 1,979.0 | 17,700.9 | 1,044.5 | 17,148.7 |
| `def5b64d15` | 2026-12-18 21:35 UTC | 16,066.2 | 662,239.2 | 8,704.0 | 50,860.0 | 2,282,630.0 | 5,540.6 | 1,979.0 | 17,700.9 | 1,044.5 | 17,148.7 |
| `7a40dcbcac` | 2026-12-19 02:06 UTC | 16,066.2 | 662,239.2 | 8,723.0 | 50,860.0 | 2,282,630.0 | 5,540.6 | 1,979.0 | 17,700.9 | 1,044.5 | 17,159.6 |

</details>

## Where do the instructions go?

Self instructions per unit by symbol, differenced like the totals (`callgrind_annotate` over both runs): a bar is that symbol's share of the row's instructions, and the fold lists every symbol the baseline keeps.

![Where transition spends its instructions, 4 seats: list_with 12.5%; emit_control_body 8.9%; run_step 7.8%; dispatch 6.8%; try_enumerate 5.2%; deliver_all 5.0%; set 2.9%; refresh_closure 2.8%; apply 2.3%; commit 2.1%](img/where-transition-spends-its-instructions-4-seats.svg)

![Where search_mark spends its instructions, 4 seats: refresh_closure 8.9%; refresh 6.4%; list_with 5.7%; emit_control_body 3.5%; unlistened 3.1%; rollback_kept 3.1%; restore 2.9%; run 2.9%; run_step 2.8%; seed_walk 2.4%](img/where-search-mark-spends-its-instructions-4-seats.svg)

**`list_with` is the largest symbol of one `transition@4`, at 12.5% of the row; `refresh_closure` is the largest symbol of one `search_mark@4`, at 8.9% of the row.**

<details>
<summary>Full numbers: every listed symbol</summary>

| Row | Symbol | Instructions per unit | Share |
|---|---|---:|---:|
| `transition@4` | `gx_core::control::cast::list_help::list_with` | 831.4 | 12.5% |
| `transition@4` | `gx_state::event::emit::control::emit_fast::emit_control_body` | 592.6 | 8.9% |
| `transition@4` | `gx_core::control::run_step` | 519.8 | 7.8% |
| `transition@4` | `gx_core::control::dispatch` | 452.4 | 6.8% |
| `transition@4` | `gx_core::legal::try_enumerate` | 347.1 | 5.2% |
| `transition@4` | `gx_core::control::choose::delivery::deliver_all` | 334.3 | 5.0% |
| `transition@4` | `Ctx::set` | 195.4 | 2.9% |
| `transition@4` | `gx_view::derive::refresh_closure` | 183.9 | 2.8% |
| `transition@4` | `gx_core::control::apply` | 154.0 | 2.3% |
| `transition@4` | `gx_core::act::commit::commit` | 136.8 | 2.1% |
| `search_mark@4` | `gx_view::derive::refresh_closure` | 1,421.9 | 8.9% |
| `search_mark@4` | `gx_view::sba_cand::refresh` | 1,036.0 | 6.4% |
| `search_mark@4` | `gx_core::control::cast::list_help::list_with` | 921.9 | 5.7% |
| `search_mark@4` | `gx_state::event::emit::control::emit_fast::emit_control_body` | 568.0 | 3.5% |
| `search_mark@4` | `gx_core::act::listen::unlistened` | 501.4 | 3.1% |
| `search_mark@4` | `MarkBuffer::rollback_kept` | 500.8 | 3.1% |
| `search_mark@4` | `Restore::restore` | 473.4 | 2.9% |
| `search_mark@4` | `gx_core::control::cast::run` | 461.1 | 2.9% |
| `search_mark@4` | `gx_core::control::run_step` | 447.1 | 2.8% |
| `search_mark@4` | `gx_view::chars::members::seed_walk` | 378.9 | 2.4% |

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
| One pass-only decision | 6,626&nbsp;(best) | 17,823&nbsp;(2.7x) | 149,243&nbsp;(22.5x) | partly [1] |
| One pass-only turn | 218,005&nbsp;(best) | 586,377&nbsp;(2.7x) | 4,895,170&nbsp;(22.5x) | partly [2] |
| Copy one mid-game state | 50,860&nbsp;(11.1x) | 4,590&nbsp;(best) | 390,470&nbsp;(85.1x) | partly [3] |
| Try one move, take it back | 16,066&nbsp;(best) | 804,365&nbsp;(50.1x) | 1,849,108&nbsp;(115.1x) | partly [4] |
| Bytes of one game | 234,744&nbsp;(5.5x) | 42,576&nbsp;(best) | 758,768&nbsp;(17.8x) | partly [5] |
| Allocations per decision | 0&nbsp;(best) | 0&nbsp;(best) | 11.5&nbsp;(best is 0) | yes [6] |
| One real game, same decks | 12,870,398&nbsp;(1.0x) | 12,461,146&nbsp;(best) | 137,729,548&nbsp;(11.1x) | partly [7] |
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

*Provenance.* Measured at `7a40dcbcac` on 2026-12-19 02:06 UTC, release profile (fat link-time optimisation, 1 codegen unit), binary SHA-256 `242a55441122b1f3`. Counters and tools: Callgrind from valgrind-3.26.0; the hardware counter from perf version 7.0.14; rustc 1.98.0 (88d9e12ae 2026-08-18); C library glibc 2.43; hardware-counter host x86_64 cpu family 26, model 68, stepping 0, kernel 7.0.0-44-generic, 1-minute load 18.9 to 18.2 on 32 cores. Reference engines: gorge and dirac at gorge `28d54c578e`; their numbers are not reproducible from this repository unless a row says so. Every number on this page with its source file, row and counter: [`bench-manifest.json`](../hld/spec/bench-manifest.json). Re-make it: `python3 tools/bench/refresh.py`.
