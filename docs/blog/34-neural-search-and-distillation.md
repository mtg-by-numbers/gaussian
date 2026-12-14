# Neural search, quantization, and distillation

*Building a bot · part 6 of 6*

Tree search in four-seat Magic runs out of simulations long before it runs out of ideas, so a strong bot needs learned instinct to pick which lines to explore and learned judgment to score where they stop. This final part explains how neural policy and value heads work inside search, what MageZero's graph network and PPO loop taught us, and how we pack GPU-trained judgment into tiny, exact-integer CPU models.

> **The short version**
>
> - **Policy = instinct, value = judgment.** A policy head focuses 50–100 simulations on the strongest moves; a value head scores each seat's win share at leaves so the tree can stop early.
> - **Naive four-seat value fails.** One-pass Commander outcomes starved a pure net value leaf to 14.97% win share against 36.35% for the hand-tuned heuristic (160 paired games).
> - **MageZero is a Hierarchical Graph Transformer.** Two sparse local passes, 2 global Transformer layers, 3 routed policy heads, and 2-pass clipped PPO beat A2C by +80–100 Elo.
> - **Exact-integer quantization loses almost nothing.** Six of six quantized models matched CPU and GPU outputs bit-for-bit across 500 Commander positions while giving up only 0.01–0.08 percentage points of top-1 agreement.
> - **Two tiers resolve the speed-vs-scale dilemma.** Train a ~2.5M-parameter Entity GNN teacher on GPU, then distill smooth policy and value targets into a 41–151 KiB exact-integer student inside CPU search.

*Previously in this series: [How a search looks ahead](13-search-primer.md) introduced PUCT, four-seat `max-n`, and redealt worlds; [Cheaper decisions, same games, part 3](30-cheaper-decisions-3.md) cut the engine work under each simulation. Where the search bot's open hypotheses sit today is [The search bot and its nets](../search-bot.md).*

![Policy head instinct and Value head judgment in four-seat search](img/34-policy-and-value.svg)

## 1. Policy head and value head: instinct and judgment

Think of tree search like a player on a tight chess clock. You cannot calculate every legal line five turns ahead, so you lean on two distinct habits:

- **The policy head is instinct.** Given a board position and its legal moves, it scores each option before the tree spends a simulation on it. That prior steers 50–100 simulations onto the two or three promising lines instead of spreading visits thinly across weak plays.
- **The value head is judgment.** When a simulation reaches a new leaf node and stops, the value head scores who is winning from that position without playing the rest of the game out. That score backs up to every branch along the path.

<details>
<summary>Technical details: how search wires policy and value heads</summary>

- **Policy priors (`prior=net`):** read at each expanded tree node (`prior_temp`, `prior_mix`). When a decision offers more distinct moves than `limit = 6`, `cand_order=net` ranks candidates by the same single network read before truncating.
- **Leaf values (`signals=net:value`):** feed into `gx_search::eval` alongside or instead of the seven built-in heuristic signals (`life`, `hand`, `permanents`, `stats`, `commander`, `stack`, `mana`). Setting `weights=500` (or `normalise=direct`) keeps fractional win shares from rounding away.

</details>

### Policy-only play vs. mixing a GNN with search

Why does a bot like WillWroble's `NetGraph` train *both* heads if it runs **policy-only play** (choosing moves directly from the network with zero simulations)?

- **At game time (policy-only play):** the bot runs only the **policy head**, picks the highest-scoring legal move in one forward pass, and **ignores the value head**.
- **During training (PPO):** the **value head** stays active as a **coaching baseline**. Instead of judging every decision solely by who won 40 turns later, PPO compares what happened against what the value head expected—rewarding moves that beat expectations and damping noisy games.

To combine a heavy GPU graph network with tree search instead of running policy-only, four deployment patterns trade off speed and lookahead:

| Pattern | At game time | Role of Policy head | Role of Value head | Trade-off |
|---|---|---|---|---|
| **Policy-only** | GPU GNN, 0 sims | Picks move directly | Training baseline only | Rich board intuition; misses multi-ply tactics |
| **Direct GPU MCTS** | GPU GNN inside search | Tree prior `P(s, a)` | Leaf score `V(s)` | +12.5 pp at 32 sims on Pauper; needs GPU in play |
| **Root-only hybrid** | 1 GNN call at root + CPU sims | Root prior & pruning | Cheap CPU leaf below | 1 GPU call per move; full tactical search below |
| **Distill to `i8` MLP** | CPU `gx-search` + `gxnet/2` | Distilled soft prior | Distilled smooth leaf | Zero GPU in play; fast CPU sims with GNN judgment |

Running GPU search *during training* closes the loop: search uncovers tactical plays that policy-only PPO misses, trains a stronger GNN teacher, and distills that judgment into a tiny integer CPU student.

### Why four-seat Commander changes both heads

Two-player Magic is zero-sum: a 0.70 win chance for you means 0.30 for your opponent, so a single number suffices. Four-seat Commander breaks that symmetry:

| Mechanism | Two-player search | Four-seat Commander (`max-n`) | Consequence for nets |
|---|---|---|---|
| Value output | 1 scalar in [0, 1] | 4-seat win-share vector summing to 1.0 | Value head must predict a share per seat |
| Opponent node | Minimizes your score | Maximizes its own entry `V[opp]` | Hurting one rival helps two other seats too |
| Outcome signal | Win or loss for each side | Three losers share 0 after long pods | Single-pass game results starve a pure value head |

In a 160-game leaf diagnostic across 21 unseen Commander precons (50 simulations per search, 4 seat rotations per seed), noisy single-pass outcomes starved a pure learned value leaf:

- **Pure 7-signal heuristic leaf:** 36.35% win share (mean place 2.12).
- **Net prior + heuristic leaf:** 26.81% win share (mean place 2.46, **+11.8 pp** above pure single-pass net value).
- **Blended net + heuristic leaf with net prior:** 21.88% win share (mean place 2.69).
- **Pure single-pass net value leaf:** 14.97% win share (mean place 2.73).

Good value judgment in Commander requires multi-iteration training or smooth continuous win-share targets from a stronger search.

<details>
<summary>Technical details: leaf-diagnostic arms and settings</summary>

Evaluated across 160 paired games (40 seeds × 4 rotations) on 21 held-out Commander precons using `search-tree-50[max_n=true;worlds=4;skip_pass=true]` and `prior_temp=2.0;prior_mix=0.15`:

- **Heuristic baseline (`arena-eval-diag-blend.json`):** 7 built-in signals, no net (`36.35%`, place `2.12`).
- **Net prior + heuristic leaf (`mlp2-m-600`):** `prior=net` with heuristic signals (`26.81%`, place `2.46`).
- **Blended leaf + net prior (`mlp2-m-600`):** `prior=net` + `net:value` mixed with heuristic (`21.88%`, place `2.69`).
- **Pure net value (`mlp1-1800`):** `signals=net:value;weights=500` (`14.97%`, place `2.73`).

</details>

## 2. Where network evaluation stands today

Gaussian separates what is already merged and tested on `main` (`665280aaf`) from the training lines measured on side branches.

- **Built on `main`:** Four allocation-free encoders (`rows/1` to `rows/4`, including compiled-program card abilities—never card text—and stable card keys); exact-integer `mlp/1`, flexible-width `mlp/2`, and attention (`attn/1`) architectures; bit-exact CPU-to-GPU verification tools; four-seat round-robin deck pools; and two Commander fixes that eliminated early engine stalls.
- **Measured on side branches:** Our clean-room GPU Entity Graph Transformer (`experiments/entity-rl/`) and a five-upgrade Commander `mlp/2` lift verified across 1,800 four-seat games.

<details>
<summary>Technical details: encoders, net contract, and stall fixes on main, 5 rows</summary>

| Area | Built on `main` (`665280aaf`) | Key details |
|---|---|---|
| Encoders (`gx-encode`) | `rows/1`–`rows/4`, `SeatView::extra` | `rows/3` (`8 / 28 / 72 / 32`) carries IR `CardFacts`; `rows/4` adds 31-bit `card_key` |
| Models (`gx-infer`) | `uniform/1`, `mlp/1`, `mlp/2`, `attn/1` | `mlp/2` supports variable `emb`/`hid` widths and hashed `cards`/`opts` tables |
| Parity & export (`gx-train`) | `gxnet/2`, `GOLD` digests, `gxnet kit`, `eval-corpus` | `policy_shift_min(k)` prevents Q16 shift overflow for wide heads |
| Corpus tools (`gx-run`) | `--deck-pool`, `--deck-split`, `--deck-holdout` | Generates balanced 4-seat round-robin Commander training records |
| Stall fixes (`gx-view`, `gx-core`) | `MAX_SLOT_ABILITIES = 64`, `is_noop_mod_pt` | Eliminated `18/18` view stalls and `6/6` staging stalls at `+0 B` store size |

</details>

### Measured baselines: `gorge/dirac` vs. our GPU Entity GNN

To set a concrete yardstick, we compared `gorge/dirac`'s 1-hour-from-zero Pauper run (`scratch1h` on an 8-deck Pauper grid) against our clean-room GPU Entity GNN on the exact same 8 decks.

Inspecting `dirac`'s `MLPNet` (602,370 total parameters) revealed a striking split: **87.0% of its parameters (524,288)** sit inside one hashed card-name lookup table, leaving only **78,082 parameters (13.0%)** for the actual MLP trunk and heads. After 48.6 minutes and 82,125 self-play games at up to 100 simulations, `scratch1h` reached **77.3% [69.4%, 83.7%] vs `hbot`**, plateauing at 51.6% against its prior iteration.

On the exact same 8 Pauper decks, our GPU Entity GNN reached **56.2% (36/64) vs `hbot`** in just **8,192 games** (32.4 minutes, 10× fewer games) and **32 simulations**—already matching `scratch1h`'s 15,084-game checkpoint without any card hash table, while still climbing steeply.

<details>
<summary>Full numbers: Route B 8-deck Pauper training and GPU IS-MCTS sweep, 10 rows</summary>

Measured on GPU 0 (`run-pauper8-scratch`, exact 8-deck Pauper grid, 256 concurrent games, 0 engine errors). IS-MCTS sweep evaluated `best.pt` (Iter 16) on fresh seed 100000, 64 paired games per row, `--max-decisions 1200`.

| Stage / Sim budget | Cum. Games | Wall | Win vs `rnd` | Win vs `heur` | Win vs `hbot` | Notes |
|---|---:|---:|---:|---:|---:|---|
| PPO Iter 0 (0-sim) | 0 | 0.6m | 17.2% | 0.0% | 1.6% (1/64) | random weights |
| PPO Iter 2 (0-sim) | 1,024 | 6.2m | 84.4% | 17.2% | 21.9% (14/64) | `avg_b = 32.5` |
| PPO Iter 4 (0-sim) | 2,048 | 10.8m | 92.2% | 34.4% | 31.2% (20/64) | `avg_b = 29.7` |
| PPO Iter 6 (0-sim) | 3,072 | 14.7m | 95.3% | 45.3% | 39.1% (25/64) | `avg_b = 21.7` |
| PPO Iter 8 (0-sim) | 4,096 | 17.9m | 96.9% | 51.6% | 40.6% (26/64) | `avg_b = 18.9` |
| PPO Iter 12 (0-sim) | 6,144 | 24.8m | 95.3% | 42.2% | 48.4% (31/64) | `avg_b = 22.6` |
| PPO Iter 16 (0-sim) | 8,192 | 32.4m | 96.9% (62/64) | 50.0% (32/64) | 56.2% (36/64) | still climbing (`c0/e0`) |
| IS-MCTS 0 sims | 8,192 | 8.7s | — | — | 43.8% (28/32/0) | 8,819 leaves (1,012.7/s) |
| IS-MCTS 16 sims | 8,192 | 121.1s | — | — | 54.7% (35/26/0) | +10.9 pp, 1,017.0 leaves/s |
| IS-MCTS 32 sims | 8,192 | 244.3s | — | — | 56.2% (36/26/0) | +12.5 pp, 989.6 leaves/s |

</details>

## 3. What we learned from MageZero

WillWroble's `NetGraph` is a **Heterogeneous Hierarchical Graph Transformer** (~2.5M parameters): two sparse local attention passes along board edges, two global Transformer layers, three routed policy heads (`priority`, `target`, `binary`), and an antisymmetric seat value head.

The biggest lessons, however, came from training stability and batching rather than raw parameter count:

- **2-pass clipped PPO beat A2C by ~+80–100 Elo** on the exact same `net-8` architecture, purely from stable gradient steps over large 1,620-game blocks.
- **Skipping mana-only priority noise lifted collection 5.2×:** Auto-passing windows that only offer mana taps under auto-payment cut episode length roughly 4× (`2.9` to `15–32 games/s`).
- **Ping-pong GPU batching removed the RPC stall:** Overlapping two async banks of games per worker doubled batch occupancy, lifting collection to **22–32.7 games/s** and GPU tree search to **1,017 leaves/s (2.7×)**.
- **GNN wins per simulation; MLP wins per CPU second:** Prior replication showed a GNN ahead of an MLP by +3 pp at equal simulation count, yet behind at equal CPU time (`0.4855` vs a 4×-sim MLP)—dictating Gaussian's two-tier split.

<details>
<summary>Technical details: NetGraph architecture, PPO settings, and ping-pong RPC numbers</summary>

- **`NetGraph` layout:** `d_model = 128`, `n_heads = 4`, `d_ff = 256`, `~1.92M` core parameters + dynamic `FeatureVocab` embeddings (`~2.5M` total), `flat_zones = "entities"`, antisymmetric player value `tanh(s_own - s_opp)`.
- **PPO vs `net-8`:** Matched 2-pass PPO (`1,620`-game blocks, `lr = 1e-4`, clip `0.2`, minibatch `64`, `ent_coef = 0.003`, `gae_lambda = 0.96`) beat `net-8` by `+6.9` to `+10.0` pts across `g115`, `Basilisk 1`, and `Basilisk 2` in `36%` fewer games (`~1,495–1,520` SpellBench Elo in `~283k` games).
- **Ping-pong UDS batching:** Splitting worker slots into `bank A` and `bank B` over persistent binary UDS sockets raised `avg_b` from `14–16` to `44–53` (`512` games / `55k–80k` states in `15.7–29.2 s`) and MCTS throughput from `378` to `1,017 leaves/s` (`max_logit_diff = 5.69e-5` CPU↔GPU parity, `24/24` argmax match).
- **Embedding scale fix:** Matching `type_emb`/`edge_emb` initialization to `N(0, 0.02)` (`edge_emb[0] = 0`) stopped `N(0, 1)` embeddings from drowning leaf card features after `LayerNorm`.

</details>

## 4. What carries over to `mlp` (and two pitfalls caught)

You do not need floating-point attention at CPU search leaves to capture the best structural ideas from a Graph Transformer. Five concrete upgrades verified on our Commander `mlp/2` branch transfer directly:

![Five structural upgrades carried from NetGraph into exact-integer mlp](img/34-magezero-to-mlp.svg)

1. **Typed board and combat edges:** Wire attachments, blockers, attackers, stack targets, and the spell posing a choice directly as graph edges.
2. **Degree-normalized 1-hop neighbor pooling:** Average each object's neighbors without shift overflow, and pool incoming attackers per seat.
3. **Exact integer layer normalization:** Prevent wide hidden layers from collapsing during quantized training.
4. **Option-set competition:** Score every legal move against the average and peak option features at that decision.
5. **Three routed policy heads:** Score priority plays, targeting picks, and yes/no binary choices with separate heads.

### Two subtle bugs caught in live search

Testing inside live `gx-search` exposed two failure modes that offline training metrics completely missed:

- **Score truncation at weight 1:** Multiplying fractional seat win shares by weight `1` before rounding to integer material points collapsed all move differences to 0 or 1. Raising the net weight to 500 (or bypassing integer rounding) restored smooth leaf differentiation.
- **Untrained live-only card features:** Models trained on older recordings without compiled card facts left 87 live-only columns at random initial weights, which fired when live search supplied card facts. Zeroing untrained feature weights before export eliminated the corruption.

<details>
<summary>Technical details: Commander mlp/2 dimensions, pooling rule, and live bug fixes</summary>

- **Five staged upgrades (`mlp-v2-cmdr-gx-4e9c`):** (1) `rows/3` (`OBJ3_DIM = 72`, `SEAT3_DIM = 28`, `OPT3_DIM = 32`) + zero-alloc `EdgesV3` + `posing_obj`; (2) `nbr_mean = (sum + deg / 2) / deg`, blended via `(emb + nbr_mean + 1) >> 1` (stays in `0..=127`) + Commander `seat_incoming` attacker pool; (3) exact integer `LayerNorm` on `Trunk`; (4) `opt_mean` and `opt_max` + `posing_obj` in `OPT_IN`; (5) `pol_priority`, `pol_target`, `pol_binary` (`Dense(d_pol -> 1)`) backed by `policy_shift_min(k)`.
- **Truncation fix (`crates/gx-search/src/eval.rs`):** `eval::net_points` computes `round(w * share / 65536)` (`NET_UNIT = 65_536`). Use `weights=500` (`-999..=999`) or `normalise=direct`.
- **Untrained column mask (`zero_rows2_untrained`):** Zeroes weights for `obj_in[:, 48:66]`, `seat_enc[:, 28]` (`commander_casts`), `opt_enc[:, [23, 26..29]]`, and `posing_obj` (previously `mean |w| = 4.6–7.8`) when training on `rows/2` corpora without `CardFacts`.

</details>

## 5. Exact-integer quantization and the sizing frontier

Search replay must produce the exact same move on every CPU (`AVX-512` or scalar) and GPU with zero heap allocations at leaves.

![Exact-integer QAT datapath and zero-diff parity across AVX-512, scalar, and CUDA](img/34-quantization-pipeline.svg)

Quantization-aware training keeps every forward pass on exact 7-bit activations and 8-bit weights while updating float shadow weights during backprop. Across all **6 trained `mlp/2` models** checked on **500 real Commander observations (3,237 options)**, CPU (`AVX-512` and scalar) and GPU (`CUDA`) agreed with **0 share diff and 0 logit diff**, losing only **0.01 to 0.08 percentage points** of out-of-sample top-1 agreement versus full float32.

### Quantified sizing budget and Commander capacity arena

Across 1,800 four-seat Commander games generated from 85 training precons and tested on **21 strictly unseen eval precons**, capacity peaked cleanly in the middle:

![Parameter composition and Commander win-share sizing frontier](img/34-sizing-frontier.svg)

<!-- main-table -->

| Model | Params (trunk / table) | Packed | Parity (`AVX-512` / `scalar` / `CUDA`) | Empirical win share |
|---|---|---|---|---|
| `mlp/1` (`32/64`) | 39.8k / 0 | 41.3 KiB | CPU (`kit` PASS) | 26.04% [19.58%, 32.50%] (160g Cmdr) |
| `mlp/2-S` `32/64/32/32` | 39.9k / 0 | 42.0 KiB | 0 share / 0 logit diff | 23.96% [17.09%, 30.83%] (160g Cmdr) |
| **`mlp/2-M`** `64/128/64/64` | **147.5k / 0** | **150.7 KiB** | **0 share / 0 logit diff** | **27.36% [21.42%, 33.29%] (#1, 160g Cmdr)** |
| `mlp/2-L` `96/192/64/64` | 281.4k / 0 | 285.5 KiB | 0 share / 0 logit diff | 22.64% [16.53%, 28.75%] (160g Cmdr) |
| `gorge MLPNet` `[16384,32]` | 78.1k (13.0%) / 524.3k (87.0%) | `f32` GPU | — | 77.3% vs `hbot` (100s, 8-deck Pauper) |
| `Entity GNN` (`d=128, 4h`) | ~1.92M / ~0.58M `FeatureVocab` | `bf16` GPU | `5.69e-5` max diff | 56.2% vs `hbot` (32s, 8,192g Pauper) |

- **Corpus scaling pays off:** Moving from 600 to 1,800 training games lifted `mlp/2-M` by **+3.85 pp** on unseen precons (24.68% vs 20.83%, 320 paired games).
- **`mlp/2-M` (150.7 KiB) is the sweet spot:** It ranked #1 in the 160-game four-way showdown (**27.36%**) even without compiled card facts, while the larger `mlp/2-L` (285.5 KiB) overfit at 1,800 games (22.64%).

<details>
<summary>Full numbers: integer quantization specs, 600g and 1,800g fits, 11 rows</summary>

Activations stay in `u7` (`0..=127`), weights in `i8` (`-127..=127`), GEMM accumulators in `i32`, and `gx_simd::requant` exports Q16 logits guarded by dynamic `policy_shift_min(k)` (`K >= 128`). On RTX PRO 6000 (`B=1024`), exact-integer GPU evaluation runs at `246,400 obs/s` (`775,695 obs/s` float32), with `98.4–99.2%` argmax match vs `f32`.

Precon split: `117` local precons filtered to `106` valid single-commander decks (`85` train / `21` strictly unseen eval); `1,800` 4-top round-robin games = `819,616` samples (`600g` = `268,533` + `1,200g` = `551,083`). Offline metrics filter `n_opts > 1` for `mlp/2` (`*` `mlp/1` log evaluates 1,000 held-out samples including 1-option steps). Arena rows play `search-tree-50[max_n=true;worlds=4;skip_pass=true]`, `prior_temp=2.0;prior_mix=0.15`, 4 rotations per seed.

| Run / Model | Corpus | OOS `val` | OOS `pol` | OOS Top-1 (`i8`) | Live Arena Win Share (95% CI) | Mean Place |
|---|---|---:|---:|---:|---|---:|
| `mlp1-600` | 600g (268.5k samp) | — | 0.864 | 60.3%* | — | — |
| `mlp2-s-600` | 600g | 1.0310 | 0.9147 | 67.95% | — | — |
| `mlp2-m-600-clean` | 600g | 1.0427 | 0.9178 | 66.65% | 20.83% [16.26%, 25.41%] (320g) | 2.5817 |
| `mlp2-l-600` | 600g | 1.0333 | 0.9255 | 68.01% | — | — |
| `mlp1-1800` (320g arena) | 1,800g (819.6k samp) | — | 0.897 | 73.2%* | 27.81% [23.19%, 32.44%] (320g) | 2.4167 |
| `heur` baseline (320g) | — | — | — | — | 26.68% [21.31%, 32.04%] (320g) | 2.4848 |
| `mlp2-m-1800-clean` (320g) | 1,800g | 1.0413 | 0.9621 | 64.23% | 24.68% [21.00%, 28.35%] (320g) | 2.5168 |
| `mlp2-m-1800-clean` (cap) | 1,800g | 1.0413 | 0.9621 | 64.23% | 27.36% [21.42%, 33.29%] (160g) | 2.4693 |
| `mlp1-1800` (cap) | 1,800g | — | 0.897 | 73.2%* | 26.04% [19.58%, 32.50%] (160g) | 2.4649 |
| `mlp2-s-1800-clean` (cap) | 1,800g | 1.0083 | 0.9589 | 65.57% | 23.96% [17.09%, 30.83%] (160g) | 2.5932 |
| `mlp2-l-1800-clean` (cap) | 1,800g | — | — | — | 22.64% [16.53%, 28.75%] (160g) | 2.4726 |

</details>

## 6. Training the search net and GNN → `i8` distillation

Running a 2.5M-parameter Graph Transformer at every CPU search leaf would crush simulation budgets, while training a small CPU net from single-pass Commander game outcomes starves its value head (14.97% vs 36.35%). Distillation solves both problems in four steps:

![Four-stage GPU teacher to exact-integer CPU student distillation loop](img/34-distillation-loop.svg)

1. **Train the GPU Entity GNN teacher:** Combine stable clipped PPO with GPU-batched tree search so the teacher builds reliable four-seat judgment.
2. **Record paired soft targets:** Pair compact student board inputs with the teacher's full move-preference distribution and smooth four-seat win shares.
3. **Distill into a tiny exact-integer student:** Train a 42–151 KiB `mlp/2` model on those soft policy and value targets using quantization-aware training.
4. **Verify parity and deploy:** Confirm bit-exact CPU/GPU parity and run the student inside CPU `gx-search` with zero heap allocation.

> **What is measured vs what is still open**
>
> - **Measured:** Exact 0-diff CPU/GPU parity across 6/6 `mlp/2` models (500 Commander obs); `mlp/2-M` #1 on unseen precons (27.36%, 160g) and +3.85 pp corpus scaling (600g to 1,800g, 320g); 14.97% naive 1-pass value vs 36.35% heuristic; 56.2% Pauper GNN at 8,192 games (32 sims) vs `gorge` 77.3% (82,125 games, 100 sims).
> - **Open (experiments in flight):** Full 1-hour Pauper GNN convergence past 8,192 games with larger minibatches and batched leaf evaluation; Commander corpus scaling past 1,800 games with live compiled card facts unlocked; and the first live GNN → `i8` distillation arena testing whether smooth teacher values close the Commander value gap.

<details>
<summary>Technical details: GPU bottlenecks, distillation loss, and deployment settings</summary>

- **GPU teacher scaling fixes:** Raising PPO `minibatch` from `128` to `512–1024` + `torch.compile` cuts `train_ppo` wall time ~3× (currently 78% of iteration time); adding within-game virtual-loss leaf batching (`K = 4–8`) keeps `100`-sim MCTS GPU batches saturated past tail stragglers.
- **Distillation objective:** Fits `mlp/2-S` (`42 KiB`) or `mlp/2-M` (`151 KiB`) over `rows/2`, `rows/4`, or `rows/3` student inputs with `KL(p_T(· / τ) || p_S) + CE(v_T, v_S)` plus optional terminal outcome anchor.
- **Verification & play flags:** Verify exported `gxnet/2` `.gxn` files with `gxnet kit` and `gxnet eval-corpus`, then deploy inside `gx-search` via `prior=net`, `signals=net:value`, and `weights=500` (or `normalise=direct`).

</details>

## Sources

<details>
<summary>Engineering notes: code, commits, and design documents, 6 rows</summary>

| Component | Location / Commit | Notes |
|---|---|---|
| Search evaluator, `NET_UNIT`, `direct` | [`crates/gx-search/src/eval.rs`](../../crates/gx-search/src/eval.rs) | `NET_UNIT = 65_536`; `direct` normaliser |
| `rows/3`, `rows/4`, `SeatView::extra` | [`crates/gx-encode/src/rows.rs`](../../crates/gx-encode/src/rows.rs) | `00cbe30f3` (`#5335`), `22-encoders.md` |
| Exact `mlp/1`, `mlp/2`, `attn/1`, `kit` | [`crates/gx-infer/src/mlp.rs`](../../crates/gx-infer/src/mlp.rs) | `gxnet/2` contract and `GOLD` digests |
| QAT, `policy_shift_min`, `eval-corpus` | [`crates/gx-train/src/quant.rs`](../../crates/gx-train/src/quant.rs) | `ec6326839` (`#5331`), `eval_corpus.rs` |
| Round-robin `--deck-pool` and stall fixes | [`crates/gx-run/src/pair/pool.rs`](../../crates/gx-run/src/pair/pool.rs) | `4404ad8a7` (`#5334`), `87f0f18d2` (`#5339`) |
| Side branches & open hypothesis ledger | [The search bot and its nets](../search-bot.md) | Route A (`mlp-v2-cmdr`), Route B (`entity-rl`) |

</details>

---

*Series index: [All articles](README.md) · Previous: [Cheaper decisions, same games, part 3](30-cheaper-decisions-3.md) · Current status: [The search bot and its nets](../search-bot.md).*
