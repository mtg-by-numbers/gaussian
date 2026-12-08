# From card-blind MLP to Perceiver: fixing the policy prior, testing value targets, and hitting the mirror-pod ceiling

*Building a bot · part 17 of 17*

In [Article 35](35-first-trained-nets.md), our first neural nets beat heuristic bots cleanly
(`0.380`) and edged the baseline search, yet still carried one glaring weakness: the encoder
(`rows/2`) was blind to what printed cards actually do. On `v5.gxn`, turning on the neural
policy prior actually **lost** `5.0` percentage points (`45.0%` down to `40.0%`). This article
journals the next three experiments: teaching a tiny integer Perceiver what cards do via
compiled-IR `CardFacts`, sweeping value targets and option cross-attention on GPUs, and
discovering why every strong model now hits the same `40%–42%` mirror-pod ceiling.

> **The short version**
>
> - Adding **16 compiled-IR `CardFacts` bits** per face (`rows/3`) and a **37.4k-parameter
>   integer Perceiver** (`attn/1`, `40.0 KB`) cured the card-blind policy bottleneck. Turning on
>   `prior=net` flipped from **`−5.0 pp`** on `v5.gxn` to **`+6.0 pp`** (`36.0% → 42.0%`) in live
>   100-game `max_n` Commander play, reaching `79.0%` against three heuristic bots.
> - Sweeping seven value targets offline showed why per-decision **`TD(λ=0.70)` fails** in
>   Commander: with ~1,800 decisions a game, `0.70^20 < 0.001` decays before a single turn ends.
>   Mild placement credit (`V1-place-mild`) improved early-game Brier (`0.7252`) and achieved our
>   best live placement (`2.150`), while heavier placement (`V2-place-med`) softened win-seeking.
> - Option-to-object cross-attention (`O2`) shaved only `−0.0035` nats off policy cross-entropy at
>   `+43.5%` inference MACs—not worth the CPU tax while data diversity is the bottleneck.
> - Across nine 100-game live `max_n` runs—including a 5th mirror-pod iteration (`1,280` games)
>   and sharper priors—every healthy `S0` variant clustered at **`40%–42%`**, while scaling model
>   size (`S2`, `61.1k`) overfit and dropped to `30.0%`.
> - Borrowing MageZero's two-stage split shows **`obj_in + k_proj + v_proj` burn `72%–82%`** of
>   `attn/1` value-leaf MACs (`No=64..128`), eliminable by an **88 KiB** exact direct-mapped cache in
>   `gx_infer::Scratch`. In Stage 2, **`M2-isab-k8`** (`34.8k` params, `433k` effective MACs,
>   `pol_xe 0.6703`) wins the CPU-SIMD Pareto frontier, while **`M3-stage2-full-attn`** (`22.8k`
>   params) sets a new policy SOTA (`0.6678`, `85.47%` top-1) at `2.7×` V0 MACs.
> - Breaking that ceiling requires diverse pods, not more mirror games. An audit of the four
>   Bloomburrow (`BLC`) precons shows `60.2%` native card coverage (`186 / 309`) and `4 / 4` clean
>   games with `--standins true`, ready for 16-deck 4-chair round-robin self-play.

*Previously in this series: [First trained nets](35-first-trained-nets.md).*

![Architecture of rows/3 + CardFacts + attn/1 Perceiver/ISAB: 16 compiled-IR effect bits per face and 9 per ability feed a 37.4k-parameter integer Perceiver with 4 latent board slots, reversing prior=net from -5.0 pp on v5 to +6.0 pp on S0-cf-reg.](img/37-perceiver-arch.svg)

<div class="stats cols3"><a class="stat" href="#1-teaching-the-net-what-cards-actually-do"><span class="stat-q">First positive prior=net lift</span><span class="stat-v">+6.0 pp</span><span class="stat-u">36.0% to 42.0% vs 3&times; base@20 (pl 2.165)</span><span class="stat-c">100 games, max_n, sims=200, unseen seeds</span></a><a class="stat" href="#1-teaching-the-net-what-cards-actually-do"><span class="stat-q">S0-cf-reg vs 3&times; heuristic</span><span class="stat-v">79.0%</span><span class="stat-u">win share (72.3% to 85.7%), place 1.470</span><span class="stat-c">100 games, 0 capped, 0 stalled</span></a><a class="stat" href="#1-teaching-the-net-what-cards-actually-do"><span class="stat-q">Integer Perceiver size</span><span class="stat-v">40.0 KB</span><span class="stat-u">37,410 i8 SIMD params, 99.3% f32 parity</span><span class="stat-c">attn/1 (K=4, d=32, H=4), zero live alloc</span></a><a class="stat" href="#2-value-targets-why-per-decision-td-dies-inside-one-turn"><span class="stat-q">Best live avg placement</span><span class="stat-v">2.150</span><span class="stat-u">41.0% win share with V1-place-mild</span><span class="stat-c">OOS brier_t1_12 0.7252, rank 63.36%</span></a><a class="stat" href="#3-hitting-the-mirror-pod-ceiling-in-live-play"><span class="stat-q">Mirror-pod plateau</span><span class="stat-v">40–42%</span><span class="stat-u">across V0, V1, V6, 5-iter &amp; sharp prior</span><span class="stat-c">same 4 fixed decks, 1,024–1,280 games</span></a><a class="stat" href="#5-breaking-out-16-deck-pods-and-the-bloomburrow-audit"><span class="stat-q">Bloomburrow precon audit</span><span class="stat-v">60.2%</span><span class="stat-u">186 / 309 cards native; 4 / 4 clean w/ stand-ins</span><span class="stat-c">BLC 045–048; 23 / 117 cached commanders</span></a></div>

<details>
<summary>Engineering notes: measurement rules, datasets and verification</summary>

- **Offline split (`Batch A` & `Track 2`):** Trained strictly on `iter0..iter3` (`1,024` games,
  `1.85M` decisions, `seeds 1..256`) and evaluated strictly out-of-sample on `iter4` (`256` games,
  `499k` decisions, `seeds 257..320`), except `S0-cf-reg-5iter` which trained on all `1,280` games
  (`2,347,020` samples) for live testing.
- **Live arena (`Track 2` & `Batch B`):** Every match runs `100` unseen-seed 4-player Commander
  games (`seeds 1001..1025`, four chair rotations per seed) with `max_n=true`, `worlds=4`,
  `leaf_settle=stack`, `sims=200`, `node_cache=256`, `tt=true`, `opponent_limit=2`,
  `prior_top_k=3`, `widen_visits=16`, against `3× base@20` (`search-tree-20[skip_pass=true;land_first=true]`),
  unless noted. Every single run logged **0 capped** and **0 stalled** games.
- **Verification:** Every `.gxn` (`gxnet/2` container) passed `gx-train gxnet kit` (`Rotation`,
  `PastRows`, `Pot`, `Batch`, `Alloc`, `Gold`), and `SeatView::with_facts` is verified zero-alloc
  under `gx_alloc::check::arm()`. Full source report:
  [track2-perceiver-results.md](https://github.com/mtg-by-numbers/gaussian/blob/0666fe065d7196e88e8b73ad33e4d0669c33cae0/docs/reports/commander-bot-iterations/track2-perceiver-results.md).

</details>

## 1. Teaching the net what cards actually do

The `rows/2` encoder from [Article 35](35-first-trained-nets.md) saw mana costs, power,
toughness, and zones—but not whether a card was a board wipe, a counterspell, ramp, or spot
removal. Without that, the policy head mis-ranked spells and hurt PUCT whenever `prior=net` was
switched on (`−5.0 pp` on `v5.gxn`).

Track 2 fixed both the eyes and the brain at once:

- **Compiled-IR `CardFacts` (`rows/3`).** Instead of fragile card-text regexes or deck-specific
  IDs, `gx-encode` reads the lowered `gx-prog` opcodes directly and extracts **16 effect bits per
  card face** (`REMOVAL`, `COUNTER`, `TRICK`, `DRAW`, `RAMP`, `WIPE`, `TUTOR`, `TOKEN`,
  `LIFE_GAIN`, `LIFE_DRAIN`, `BUFF_PUMP`, `DISCARD_MILL`, `RECURSION`, `HAS_TRIGGER`, `HAS_ETB`,
  `HAS_STATIC`) plus **9 per-ability effect/cost bits**. Any new deck gets them for free at link
  time, with zero heap allocations during live search.
- **Exact `i8` SIMD Perceiver (`attn/1`).** Instead of a flat MLP that squashes the board into one
  mean vector, `attn/1` uses `K=4` learned latent slots (`d=32`, `H=4` heads) that cross-attend
  over every board object using integer `softmax_q16` and `u64::isqrt` LayerNorm. The whole model
  is **37,410 parameters** (**40.0 KB** on disk) and agrees with float32 argmax on **99.3%** of
  held-out decisions.

The ablation was immediate. Adding `CardFacts` alone cut out-of-sample policy cross-entropy by
`−0.030` nats (`0.7049 → 0.6748`), lifted policy top-1 accuracy by `+1.41 pp` (`83.76% → 85.17%`),
and dropped Q-regret from `0.207 pp` to `0.173 pp`. In live 100-game play, enabling `prior=net`
(`T=3.0, mix=0.20`) flipped from `−5.0 pp` on `v5.gxn` to **`+6.0 pp`** on `S0-cf-reg`
(`36.0% → 42.0%`, placement `2.250 → 2.165`).

Even trained on only four of five iterations (`iter0..iter3`), `S0-cf-reg` reached head-to-head
parity against `3× v5.gxn` (`26.0%`, place `2.490`, where `v5` had `iter4` too) and won **79.0%**
(`1.470` average placement) against `3× heuristic`.

We also tested whether giving each candidate option its own cross-attention over the board (`O1`
attending to the `K=4` latents; `O2` and gated `O3` attending directly to all board objects) would
sharpen the policy head further. It barely moved the needle: `O2` saved just `−0.0035` nats of
policy cross-entropy (`0.6748 → 0.6713`) at **`+43.5%` average MACs** (`+63.7%` peak) while
*lowering* early-game seat ranking (`62.87% → 60.19%`). We parked `O1..O3` and kept `attn/1` lean.

<details>
<summary>Full numbers: Track 2 CardFacts ablation, capacity sweep and Sweep A2 option cross-attention</summary>

#### `CardFacts` & capacity frontier (OOS `iter4`, 256 games / 499k decisions)

| Model | Params | `brier_all` | `brier_t1_12` | `rank_t1_12` | `pol_xe` | `pol_top1` | `q_regret` | Notes |
|---|---:|---:|---:|---:|---:|---:|---:|---|
| `S0` (no `CardFacts`) | `37.4k` | — | — | — | `0.7049` | `83.76%` | `0.207 pp` | Card-blind baseline |
| **`S0-cf-reg` ★** | **`37.4k`** | **`0.5668`** | **`0.7277`** | **`62.87%`** | **`0.6748`** | **`85.17%`** | **`0.173 pp`** | **Pareto winner** (`str=2, drop=0.45, sm=0.20`) |
| `S0-cf-base` | `37.4k` | `0.5662` | `0.7373` | — | `0.6875` | — | — | Higher early Brier & `pol_xe` |
| `S2-cf-regA` | `61.1k` | `0.5843` | `0.7347` | — | `0.6773` | `85.13%` | `0.175 pp` | Value overfit; live drops `−12 pp` |
| `S4-cf-regA` | `137.7k` | `0.6005` | `0.7412` | — | `0.6736` | `85.08%` | `0.176 pp` | Stronger value overfit on 1,024 games |

#### Sweep A2: option cross-attention probes (OOS `iter4`)

| Variant | Extra params | Avg MACs | `brier_all` | `brier_t1_12` | `rank_t1_12` | `pol_xe` | `pol_top1` | `q_regret` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `V0-base` (`S0-cf-reg`) | `+0` | `578k` (`+0.0%`) | `0.5668` | `0.7277` | **`62.87%`** | `0.6748` | `85.17%` | `0.173 pp` |
| `O1-opt-xattn-lat` | `+5,248` | `611k` (`+5.7%`) | **`0.5610`** | `0.7341` | `59.78%` | `0.6723` | `85.14%` | **`0.173 pp`** |
| `O2-opt-xattn-obj` | `+5,248` | `830k` (`+43.5%`) | `0.5634` | **`0.7231`** | `60.19%` | **`0.6713`** | **`85.25%`** | `0.173 pp` |
| `O3-opt-xattn-obj-gate` | `+7,392` | `845k` (`+46.1%`) | `0.5762` | `0.7375` | `61.30%` | `0.6738` | `85.06%` | `0.178 pp` |

</details>

## 2. Value targets: why per-decision `TD(λ)` dies inside one turn

With the policy prior working, the next natural question was the value target. In four-player
Commander, a pure binary win label (`1` for the winner, `0` for the other three seats) throws away
the difference between dying on turn 7 and losing a close 1-on-1 endgame on turn 18. Could
placement-weighted targets or temporal-difference bootstrapping (`TD(λ)`) give the value head a
cleaner early-game signal?

We ran a seven-arm GPU sweep (`Sweep A1`) on the exact same `S0` architecture and `iter0..iter3`
corpus, comparing pure win (`V0-base`), three placement-share curves (`V1-place-mild`,
`V2-place-med`, `V3-place-lin`), two per-decision `TD(λ=0.70)` targets (`V4-td70-win`,
`V5-td70-place`), and a quadratic turn-blended schedule (`V6-turn-blend`) that uses placement
credit early and anneals into pure win late.

![Two-panel chart on value targets: left shows per-decision TD(0.70) decaying below 0.001 in 20 decisions, well inside one Commander turn; right compares OOS early-game ranking accuracy (turns 1 to 12) and live win share / placement across V0, V1-mild, V2-med, V6-turn, and V4-td70.](img/37-value-targets-and-td.svg)

Two lessons stood out immediately:

1. **Per-decision `TD(λ=0.70)` cannot cross a single Commander turn.** A four-player Commander
   game averages ~1,800 decisions (~100 priority passes per turn round). At `λ = 0.70`, the
   terminal outcome's weight falls to `0.70^5 = 0.168` after five decisions and **`0.70^20 = 0.0008`**
   after twenty—before the current turn is even half over. Both `V4-td70-win` and `V5-td70-place`
   mostly regressed onto shallow root-Q noise, dropping early-game ranking accuracy from `62.87%`
   to `61.29%–61.37%` and overall top-1 accuracy by `7` points (`54.6% → 47.6%`). Any future TD
   target must step per **turn**, not per priority pass.
2. **Mild placement credit helps early ordering; heavy placement softens win-seeking.**
   `V1-place-mild` (`[0.70, 0.20, 0.07, 0.03]`) beat `V0-base` on both early-game Brier
   (`0.7252` vs `0.7277`) and early ranking (`63.36%` vs `62.87%`), and went on to post our best
   live average placement (`2.150` at `41.0%` win share). Pushing further to `V2-place-med`
   (`[0.55, 0.27, 0.13, 0.05]`) nudged offline early ranking to `63.44%`, but in live play the bot
   played too cautiously for second place, dropping to `37.0%` wins (`2.340` place). `V6-turn-blend`
   recovered live win share back to `41.0%` (`2.230` place).

<details>
<summary>Full numbers: Sweep A1 value-target comparison (OOS iter4, 7 rows)</summary>

All seven arms share `S0` (`37,410` inference params), `val_smooth = 0.20`, 5 epochs (~39–53 s/run
on GPU), and `0.75 * target + 0.25 * root_q` where `root_q` is recorded (except `V4`/`V5` which
run per-decision `TD(λ=0.70)` over each game trajectory).

| Variant | Target definition | `brier_all` | `brier_t1_12` | `place_brier` | `rank_all` | `rank_t1_12` | `top1` | `pol_xe` |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| `V0-base` | win `[1, 0, 0, 0]` | **`0.5668`** | `0.7277` | `0.0776` | **`80.90%`** | `62.87%` | **`54.60%`** | `0.6748` |
| **`V1-place-mild` ★** | place `[0.70, 0.20, 0.07, 0.03]` | `0.6001` | **`0.7252`** | **`0.0575`** | `80.50%` | `63.36%` | `53.42%` | `0.6762` |
| `V2-place-med` | place `[0.55, 0.27, 0.13, 0.05]` | `0.6228` | `0.7294` | `0.0579` | `80.40%` | **`63.44%`** | `52.44%` | `0.6764` |
| `V3-place-lin` | place `[0.50, 0.30, 0.15, 0.05]` | `0.6300` | `0.7321` | `0.0592` | `79.98%` | `62.92%` | `52.73%` | `0.6745` |
| `V4-td70-win` | per-decision `TD(0.70)` → win | `0.6149` | `0.7324` | `0.0831` | `76.20%` | `61.29%` | `47.59%` | `0.6748` |
| `V5-td70-place` | per-decision `TD(0.70)` → place | `0.6126` | `0.7342` | `0.0811` | `76.67%` | `61.37%` | `47.30%` | `0.6766` |
| `V6-turn-blend` | `(t/T)^2` blend `V2` → win | `0.5818` | `0.7303` | `0.0632` | `80.64%` | `62.83%` | `52.97%` | **`0.6739`** |

</details>

## 3. Hitting the mirror-pod ceiling in live play

Putting the best Batch A nets and search-time hypotheses into the live 100-game `max_n` arena
(`Batch B`) told a single, unmistakable story.

![Live 100-game max_n arena win share and 95% confidence intervals against three base@20 search bots: t2-s0-net 42.0%, b1-v1-mild 41.0% (place 2.150), b3-v6-turn 41.0%, b4-s0-5iter 40.0%, b5-sharp-prior 40.0%, b2-v2-med 37.0%, t2-s0-unif 36.0%, b6-worlds8 33.0%, and t2-s2-net 30.0%. Every healthy S0 arm clusters at a 40% to 42% mirror-pod ceiling.](img/37-live-eval-and-ceiling.svg)

Every healthy `S0` variant landed on the exact same **`40%–42%` shelf**:

- **`t2-s0-net` (`V0-base`):** `42.0%` (`[35.2, 48.8]`), place `2.165`.
- **`b1-v1-mild` (`V1` mild placement):** `41.0%` (`[32.6, 49.4]`), place **`2.150`** (best average
  placement).
- **`b3-v6-turn` (`V6` turn-blend):** `41.0%` (`[34.1, 47.9]`), place `2.230`.
- **`b4-s0-5iter` (all 5 mirror iters, `1,280` games):** `40.0%` (`[33.1, 46.9]`), place `2.200`.
- **`b5-sharp-prior` (`T=1.5, mix=0.10`):** `40.0%` (`[32.5, 47.5]`), place `2.180`.

Meanwhile, the three arms that moved *off* that shelf all explained why:

1. **Adding capacity hurts on `1,024` mirror games.** `t2-s2-net` (`61.1k` params) dropped
   `−12.0 pp` to `30.0%` (`2.320` place), matching its worse OOS Brier (`0.5843`).
2. **Adding a 5th identical mirror iteration (`+256` games) did not move the ceiling.**
   `b4-s0-5iter` scored `40.0%`, statistically indistinguishable from the 4-iter `42.0%`. All five
   iterations came from the same four fixed decks playing the same mirror pod—the value head has
   simply wrung out everything those 1,024–1,280 repetitive outcomes can teach.
3. **Doubling worlds at fixed budget starves tree depth.** `b6-worlds8` (`8` worlds at `200` total
   sims = `25` sims/world instead of `50`) dropped `−9.0 pp` to `33.0%` (`2.330` place). Four
   worlds at `50` sims each remains the sweet spot at `sims=200`.

<details>
<summary>Full numbers: all 11 live 100-game max_n evaluation runs (Track 2 + Batch B)</summary>

Every run played `100` unseen-seed 4-player Commander games (`seeds 1001..1025`, `max_n=true`,
`leaf_settle=stack`, `sims=200`, `0` capped, `0` stalled). Default candidate settings: `worlds=4`,
`prior=net` (`T=3.0, mix=0.20`).

| Run ID | Candidate | Field (`3×`) | Win Share `[95% CI]` | Avg Place `[95% CI]` | Wall / USER | Search / Leaf |
|---|---|---|---:|---:|---:|---:|
| **`t2-s0-net`** | **`S0-cf-reg` (`V0-base`)** | `base@20` | **`42.00%`** `[35.23, 48.77]` | `2.165` `[2.014, 2.317]` | `470s` / `1,118s` | `5.40 ms` / `169.0 µs` |
| **`b1-v1-mild`** | **`V1-place-mild`** | `base@20` | `41.00%` `[32.57, 49.43]` | **`2.150`** `[1.983, 2.317]` | `308s` / `1,035s` | `4.90 ms` / `149.1 µs` |
| `b3-v6-turn` | `V6-turn-blend` | `base@20` | `41.00%` `[34.14, 47.86]` | `2.230` `[2.095, 2.365]` | `277s` / `877s` | `4.44 ms` / `138.1 µs` |
| `b4-s0-5iter` | `S0-cf-reg-5iter` (`1,280` games) | `base@20` | `40.00%` `[33.07, 46.93]` | `2.200` `[2.067, 2.333]` | `260s` / `845s` | `4.27 ms` / `133.7 µs` |
| `b5-sharp-prior` | `S0-cf-reg` (`T=1.5, mix=0.10`) | `base@20` | `40.00%` `[32.52, 47.48]` | `2.180` `[2.002, 2.358]` | `298s` / `999s` | `4.70 ms` / `142.4 µs` |
| `b2-v2-med` | `V2-place-med` | `base@20` | `37.00%` `[29.45, 44.55]` | `2.340` `[2.178, 2.502]` | `289s` / `941s` | `4.55 ms` / `141.8 µs` |
| `t2-s0-unif` | `S0-cf-reg` (`prior=uniform`) | `base@20` | `36.00%` `[27.96, 44.04]` | `2.250` `[2.114, 2.386]` | `337s` / `848s` | `4.16 ms` / `133.8 µs` |
| `b6-worlds8` | `S0-cf-reg` (`worlds=8`) | `base@20` | `33.00%` `[24.65, 41.35]` | `2.330` `[2.171, 2.489]` | `320s` / `973s` | `4.70 ms` / `154.5 µs` |
| `t2-s2-net` | `S2-cf-regA` (`61.1k` params) | `base@20` | `30.00%` `[22.00, 38.00]` | `2.320` `[2.131, 2.509]` | `515s` / `1,231s` | `5.94 ms` / `185.9 µs` |
| `t2-s0-vs-v5` | `S0-cf-reg` (`iter0..3`) | `v5.gxn` (`e1c`) | `26.00%` `[18.26, 33.74]` | `2.490` `[2.334, 2.646]` | `1,355s` / `3,396s` | `13.39 ms` / `147.4 µs` |
| `t2-s0-vs-heur` | `S0-cf-reg` (`iter0..3`) | `heuristic` | **`79.00%`** `[72.26, 85.74]` | **`1.470`** `[1.317, 1.623]` | `391s` / `832s` | `17.24 ms` / `195.9 µs` |

</details>

## 4. Borrowing from MageZero: Stage 1 caching and global Stage 2 attention

Before scaling self-play to 16-deck pods, we asked whether a two-stage encoder split inspired by
MageZero could buy sharper policy and faster MCTS leaves at the same time. Stage 1 encodes each
72-byte board object independently; Stage 2 mixes objects, seats, and candidate options globally.

![Two-panel chart on MageZero two-stage evaluation: left compares effective MACs at 95% Stage 1 cache hit rate against policy cross-entropy across V0-base, O1, O2, M1-isab-k4, M4-rich-s1, M2-isab-k8 (CPU-SIMD Pareto winner at 433k MACs and 0.6703), and M3-stage2-full-attn (22.8k-parameter policy SOTA at 0.6678); right breaks down attn/1 value-leaf MACs for 64 to 128 board objects, showing Stage 1 takes 72% to 82%, eliminated by an 88 KiB exact direct-mapped cache in gx_infer Scratch, plus the 3 relational edges already in rows/2 and SeatView.](img/37-magezero-stage2.svg)

Two findings fell straight out of the math and a four-arm GPU sweep (`Batch M`) on `iter0..iter3`:

- **Stage 1 caching is a free 3× leaf speedup.** In `attn/1`, `obj_in + k_proj + v_proj` account for
  **72.0%–81.7%** of all value-leaf MACs across `No = 64..128`. Every byte of that work is a pure
  pointwise function of the 72-byte object row, and between adjacent MCTS nodes ~95% of board
  objects never change. A **512-slot exact direct-mapped cache** in `gx_infer::Scratch` (`176 B`
  per slot = **88.0 KiB**, zero heap allocations, full 72-byte key match) cuts value-leaf MACs by
  **68%–78%** with bit-exact outputs.
- **Stage 2 global attention beats option cross-attention on every axis.** With a 95% Stage 1 cache,
  bidirectional ISAB with `K=8` latents (**`M2-isab-k8`**, `34.8k` params) reaches `pol_xe = 0.6703`
  and `85.29%` top-1 at **`433k` effective MACs** (`−25.1%` vs `V0-base`, half of `O2`'s `830k`).
  Full `O(N²)` Stage 2 self-attention (**`M3-stage2-full-attn`**) sets a new policy SOTA
  (`pol_xe = 0.6678`, `85.47%` top-1, `0.168 pp` Q-regret) using only **`22.8k` parameters**,
  though at `1,555k` effective MACs (`+168.9%` vs `V0`). A heavier 2-layer Stage 1 (`M4-rich-s1`)
  reached `0.6704` by epoch 5 but overfit value early (`brier_all` rose after epoch 1).
- **Relational edge biases are already wired in `SeatView`.** Three of the five core Magic object
  links—`Perm → Attachment`, `Blocker → Attacker`, and `Stack → Target`—already sit in `rows/2` and
  `SeatView`, ready for zero-allocation Stage 2 attention bias when we move past the 4-deck mirror.

<details>
<summary>Full numbers: Batch M vs V0/O1/O2, attn/1 Stage 1 cache footprint (88 KiB), and 5-edge relational availability</summary>

#### Batch M: two-stage Stage 1/Stage 2 sweep (OOS `iter4`, avg `No = 90.7`, `M = 7.4`)

| Variant | Infer params | Raw MACs | Eff MACs (95% S1) | `brier_all` | `brier_t1_12` | `pol_xe` | `pol_top1` | `q_regret` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `V0-base` (`S0-cf-reg`) | `37.4k` | `578k` | `578k` (`+0.0%`) | **`0.5668`** | `0.7277` | `0.6748` | `85.17%` | `0.173 pp` |
| `O1-opt-xattn-lat` | `42.7k` | `611k` | `611k` (`+5.7%`) | `0.5610` | `0.7341` | `0.6723` | `85.14%` | `0.173 pp` |
| `O2-opt-xattn-obj` | `42.7k` | `830k` | `830k` (`+43.5%`) | `0.5634` | **`0.7231`** | `0.6713` | `85.25%` | `0.173 pp` |
| `M1-isab-k4` | `34.7k` | `581k` | **`350k`** (`−39.5%`) | `0.5767` | `0.7348` | `0.6729` | `84.82%` | `0.176 pp` |
| **`M2-isab-k8` ★** | **`34.8k`** | `664k` | **`433k`** (`−25.1%`) | `0.5726` | `0.7406` | **`0.6703`** | **`85.29%`** | **`0.171 pp`** |
| **`M3-stage2-full-attn`** | **`22.8k`** | `1,786k` | `1,555k` (`+168.9%`) | `0.5696` | `0.7262` | **`0.6678`** | **`85.47%`** | **`0.168 pp`** |
| `M4-rich-s1` (ep1 / ep5) | `48.5k` | `1,033k` | `372k` (`−35.6%`) | `0.5708` / `0.5893` | `0.7347` / `0.7570` | `0.6831` / `0.6704` | `85.19%` | `0.170 pp` |

#### `attn/1` value-leaf MAC breakdown and 88 KiB exact cache footprint (`gx_infer::Scratch`)

Each direct-mapped slot stores the exact `72 B` raw object row key + `32 B` `obj_h` + `32 B` `k` +
`32 B` `v` + `8 B` tag/epoch = `176 B` (`512` entries = `90,112 B` = **88.0 KiB**, zero heap alloc).

| Board objects (`No`) | Stage 1 (`obj_in+k+v`) | Stage 1 share | Cross-attn + FFN | Trunk + Val | Leaf total | 95%-hit eff MACs | Reduction |
|---:|---:|---:|---:|---:|---:|---:|---:|
| `32` | `139k` | `58.2%` | `29k` | `71k` | `239k` | `107k` | `−55.3%` |
| `64` | `279k` | **`72.0%`** | `37k` | `71k` | `387k` | `122k` | **`−68.4%`** |
| `90.7` (eval avg) | `395k` | **`77.4%`** | `44k` | `71k` | `510k` | `135k` | **`−73.6%`** |
| `128` | `557k` | **`81.7%`** | `53k` | `71k` | `682k` | `153k` | **`−77.6%`** |

#### Relational pointer availability (5 Magic object edges)

| Relational edge | Source in engine | Status in `SeatView` / `rows/2` | Ready for Stage 2 bias? |
|---|---|---|---|
| `Perm → Attachment` | `Object::attached: Option<u16>` | Exposed in `SeatView` & `rows/2` | Yes |
| `Blocker → Attacker` | `SeatView::blocks()` | Exposed in `SeatView` & `rows/2` | Yes |
| `Stack → Target` | `SeatView::stack_targets()` | Exposed in `SeatView` & `rows/2` | Yes |
| `Attacker → Defending Seat / PW` | `SeatView::attacks()` | In `SeatView`; seat flag only in `rows/2` | Needs edge index |
| `Exiled / Imprinted → Source` | Store linked-object table | Not yet in `SeatView` | Needs view export |

</details>

## 5. Breaking out: 16-deck pods and the Bloomburrow audit

If architecture tweaks (`O1..O3`), value targets (`V1..V6`), prior sharpness (`b5`), and a 5th
mirror iteration (`b4`) all converge to the same `40%–42%` wall, the bottleneck is no longer the
network—it is the **training table**. Every game so far came from the same four fixed decks seated
against one another. A value head that only sees four matchups memorises deck-specific board
patterns instead of learning general Commander evaluation.

To break out, the next self-play generation (`iter5+`) needs a **16-deck, 4-chair round-robin
pool**—and because `rows/3` uses compiled-IR `CardFacts`, the net can generalise across unseen
cards without changing a single input dimension.

We audited our cached Commander precons to see how ready real decks are right now:

- **Bloomburrow (`BLC`, 4 precons `045..048`):** `186 / 309` unique cards compile natively
  (**60.2%**); `123` fail across `157` distinct lowering refusal kinds, and `1 / 4` face commanders
  compiles natively (*Animated Army*).
- **Broader precon cache (`117` decks):** `23 / 117` commanders compile cleanly today; `FDC` has
  `4 / 5` precons nearly clean, while `SCD` has `11–14` blocked cards per deck.
- **Unblocked today with stand-ins:** Running `pair --standins true` on the four `BLC` precons
  already plays **`4 / 4` complete Commander games with `0` capped and `0` stalled**, but a
  stood-in table is not the precon table. At `c206b9a90` (the stand-in picker of `df021d1f1`:
  nearest mana value, ties to the lowest Oracle id) `32`, `43`, `32` and `22` of the four decks'
  `100` cards are stood in, three of the four commanders among them. The picker keeps mana value
  but not the plan: at `a859cd338`, `129` of `130` stand-ins matched mana value exactly, while `58`
  of the `75` nonland cards with a role lost it and `86` of `112` nonland stand-ins changed colour
  identity.
- **Runner readiness:** `gx-run pair` already supports `--seats W,X,Y,Z` and `--train-all-seats`;
  the only missing piece for `iter5+` is rotating pods across a `>4`-deck pool so every seed draws
  fresh four-deck tables.

<details>
<summary>Full numbers: precon coverage audit and iter5+ readiness checklist</summary>

| Metric | Measured value | Notes |
|---|---:|---|
| Bloomburrow (`BLC 045..048`) native cards | `186 / 309` (`60.2%`) | `123` cards fail across `157` distinct refusal kinds |
| `BLC` native commanders | `1 / 4` | *Animated Army* passes natively |
| `BLC` live smoke (`pair --standins true`) | `4 / 4` games clean | `0` capped, `0` stalled |
| Cached Commander precons audited | `117` decks | `23 / 117` commanders pass; `FDC` `4 / 5` nearly clean; `SCD` `11–14` blocked |
| `pair` multi-seat recording | Already wired | `--seats W,X,Y,Z` + `--train-all-seats`; needs `>4`-deck pod rotation |

</details>

## 6. Live Stage 1 cache bench (98.40% hit rate) and the 4× corpus catch

Before starting `iter5+`, we wired the exact Stage 1 cache into `gx_infer::Scratch` (`1,024 × 176 B`
= 176 KiB, caching `obj_in + k_proj + v_proj` with full 72-byte key checks) and ran a 40-game A/B
bench on `S0-cf-reg.gxn` (`seeds 1001..1010`, `sims=200` vs `3× base@20`):

- **Bit-exact, 98.40% hit rate:** Every game matched bit-for-bit (`133,675` decisions, `2,440,780`
  leaves, `0.4000` win share), hitting **`98.40%`** (`28.20M / 28.65M` probes)—above MageZero's 95%.
- **Why `−1.65%` today is huge tomorrow:** Our tiny 1-layer `d=32` encoder is only ~2% of `pair` CPU,
  so end-to-end USER CPU fell `−1.65%` (`95.64 → 94.06 µs/leaf`). At **98.40% hits**, a 10×–20×
  richer Stage 1 encoder (`M4` MLP or 1-hop GNN edges) pays only **1.6%** of its compute live.
- **The `run5` 4× duplication catch:** Auditing `run5` revealed that mirror pods (`--candidate X
  --field X`) played **all four rotations of each seed bit-for-bit identically** (`256 / 256` quads).
  `iter0..iter3` was **256 unique games duplicated 4×**, and `iter4` was **64 unique games**—directly
  explaining why `S2` and `M4` overfit value. Mixed 16-deck round-robin pods (plus `--rotations 1`
  for mirrors and root noise) remove the 4× waste.

<details>
<summary>Full numbers: 40-game Stage 1 cache bench and run5 duplication audit</summary>

| Metric | `pair_uncached` | `pair_cached` | Delta |
|---|---:|---:|---:|
| Decisions / Leaves / Win% | `133,675` / `2,440,780` / `40.0%` | `133,675` / `2,440,780` / `40.0%` | **bit-exact** |
| Real-game Stage 1 hit rate | — | **`98.40%`** (`28.20M / 28.65M`) | `97.39%`–`98.65%` |
| Wall / USER CPU-s (`µs/leaf`) | `71.27 s` / `233.43 s` (`95.64 µs`) | `70.66 s` / `229.59 s` (`94.06 µs`) | `−0.86%` / **`−1.65%`** |

`run5` unique games: `iter0..iter3` = `256` unique (`1,024` logged, `256/256` identical quads);
`iter4` = `64` unique (`256` logged, `64/64` identical quads).

</details>

*Next: 16-deck 4-chair round-robin self-play with deduplicated seeds and root noise, testing whether
diverse pods break the `42%` ceiling and let cached Stage 1 (`M4`) and `M2-isab-k8` pull ahead.*
