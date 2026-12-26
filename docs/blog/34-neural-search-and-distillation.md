# Neural search, quantization, and distillation

*Building a bot · part 6 of 6*

> **Unreproduced.** The nets named below (`v4_gen2_*`, `p7_gen2_r4_td`, `p12`) are in no other file of this repository, their result files are not committed, and the figures come from side branches. Each win share is one run with its interval; [The search bot and its nets](../search-bot.md) grades the hypothesis that a learned value beats the hand-made leaf (H6) "against" for a net fit once on hand-made games, and that value targets beat the final result (H7) "none"; those grades take precedence over the summary here.

Tree search in four-seat Magic runs out of simulations long before it runs out of ideas, so a strong bot needs learned instinct to pick which lines to explore and learned judgment to score where they stop. This final part explains how neural policy and value heads work inside search, what MageZero's graph network and PPO loop taught us, and how we pack GPU-trained judgment into tiny, exact-integer CPU models.

> **The short version**
>
> - **Policy = instinct, value = judgment.** A policy head focuses 50–100 simulations on the strongest moves; a value head scores each seat's win share at leaves so the tree can stop early.
> - **One run of Gen-2 `TD(λ)` neural-leaf self-search read above the search it played against (unreproduced).** Raw outcomes overfit (`16.7%`) and static teacher `v_T` targets calibrate (`ECE 0.035`, `AUC 0.735`) yet stall at shallow 3-ply leaves (`15.1%` pure leaf). Retraining with `TD(λ=0.7, K=8)` on neural-leaf self-search moved `v4_gen2_r4_916k` (`916 KiB` `i8` `mlp/2` `64/128` `rows/4`) to **`31.82% [27.55%, 36.10%]`** (`t=+3.18`, `p≈0.002`, `+9.10 pp` / `1.40×`) in 320 paired 1v3 games vs `3× search-tree-50` on 21 strictly unseen Commander precons (`0.792 ms/dec`), while `v4_gen2_wide128_256_r4` (`2.1 MiB`) cleared both nulls (`30.57%` win, `2.4104` place) and `v4_gen2_t4_148k` (`148 KiB`, `cards=0`) hit `28.88%`.
> - **1v1 Pauper Gen-2 `TD(λ)` read `59.57%` vs heuristic search in one run (unreproduced).** On updated-engine Pauper (`15.8%` stand-ins), `p7_gen2_r4_td` (`916 KiB`) rose from `53.9%` to **`59.57% [53.46%, 65.40%]`** vs `search-tree-100` (`152W/103L/1C`, `ECE` halved `0.0857 → 0.0399`, `54.88%` pure neural leaf). Deep-400 (`p12`) reached `75.88%` vs `hbot` and read near `~59.6%` for bag-of-objects `mlp/2`, which is not a shown ceiling.
> - **4P Commander 0-sim PPO scales to `32,768` games (`14.17M` states) and plateaus around `16k–17.5k` games.** Our clean-room Hierarchical Graph Transformer reaches `40.6%–44.5%` vs `3×` 0-sim `heur` and `22.7%–24.2%` vs `3× hbot` on unseen precons with zero search, lifting its distilled CPU student by `+4.27 pp` over `v3`.
> - **Architecture comparison (single fits, unreproduced): `mlp/3 + rows/4` read above `mlp/2` and `attn/1` Perceiver.** `attn/1` softmax cross-attention (`sum(w)=1`) attenuates additive `Δ₁`/`Δ₄` tactical leaf gradients (`56.45%` Pauper, `26.64%` Cmdr). **`mlp/3 + rows/4`** (landed in `#5346`, `659 KiB` — `28%` smaller than `mlp/2`) adds 1-hop `EdgesV3` pooling, integer LayerNorm, and routed `Priority`/`Target`/`Binary` heads, beating `mlp/2` across both formats (`+17.0 pp` Binary head, `+5.37 pp` Cmdr Target head, `-14%` to `-37%` KL).

*Previously in this series: [How a search looks ahead](13-search-primer.md) introduced PUCT, four-seat `max-n`, and redealt worlds; [Cheaper decisions, same games, part 3](30-cheaper-decisions-3.md) cut the engine work under each simulation. For hands-on CLI commands see [Using, training and plugging in a net](../net-howto.md); for open search hypotheses see [The search bot and its nets](../search-bot.md).*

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

Gaussian separates what is already merged and tested on `main` from the GPU training lines measured on side branches. For hands-on CLI commands to inspect, train, and seat nets on `main`, see [Using, training and plugging in a net](../net-howto.md).

- **Built on `main`:** Four allocation-free encoders (`rows/1`–`rows/4`, with compiled-program `CardFacts`, `EdgesV3`, and stable keys); exact-integer `mlp/1`, `mlp/2`, `mlp/3` (with optional `rows/4` tables and fused zero-alloc `eval_view`, `#5346`), and `attn/1`; native truncated `TD(λ, K)` targets (`--value td[:L[:K]]`, `#5685`); `5.86×–7.06×` faster bit-exact `gx-train fit` (`#5661`); transparent `.gxtrain.zst` compression (`#5496`, `48×` shrink); and Commander stall/autopay fixes (`#5339`, `#5510`, `0/640` live hangs). Updated card coverage also cut 8-deck Pauper stand-ins from `25.4% → 15.8%` and expanded valid Commander precons to `109` (`88` train / `21` unseen eval).
- **Measured on side branches:** Our clean-room GPU Entity Graph Transformer (`experiments/entity-rl/`), `32,768`-game 4P Commander PPO scale-up, Gen-2 `TD(λ)` iterative neural-leaf distillation (`rows4-distill`), and `mlp/3` vs `attn/1` ablations.

<details>
<summary>Technical details: encoders, net contract, training targets, compression, and fixes on main, 8 rows</summary>

| Area | Built on `main` | Key details |
|---|---|---|
| Encoders (`gx-encode`) | `rows/1`–`rows/4`, `EdgesV3`, `SeatView::extra` | `rows/3` (`8 / 28 / 72 / 32`) carries `CardFacts` + 1-hop edges; `rows/4` adds 31-bit `card_key` |
| Models (`gx-infer`) | `uniform/1`, `mlp/1`, `mlp/2`, `mlp/3`, `attn/1` | `mlp/3` (`#5346`) adds 1-hop edges, trunk LN, 3 routed heads, optional `rows/4` tables, fused `eval_view` |
| Training & parity (`gx-train`) | `gxnet/2`, `GOLD`, `kit`, `eval-corpus`, `--value td` | Native `--value td[:L[:K]]` (`#5685`); `5.86×–7.06×` bit-exact `fit` speedup (`#5661`) |
| Corpus tools (`gx-run`) | `--deck-pool`, `--deck-split`, `--deck-holdout` | Generates balanced 4-seat round-robin Commander training records |
| Compression at rest (`gx-log`, `gx-run`, `gx-train`) | `ZstdWriter`, transparent `.gxtrain.zst` (`#5496`) | `--jobs`-deterministic; shrinks corpora `48.3×` (`14.63 GB → 0.30 GB`); `.gxdistill.zst` `48–89×` |
| Stall & autopay fixes (`gx-view`, `gx-core`) | `MAX_SLOT_ABILITIES = 64`, `is_noop_mod_pt`, barred-victim autopay (`#5510`) | Eliminated `18/18` view stalls, `6/6` staging stalls, and `Gilded Goose`+Food hang (`0/640` live hangs) |
| Deck coverage (`origin/main`) | Updated Pauper & Commander pools | Pauper stand-ins `25.4% → 15.8%` (`Rally 5 → 2`); Commander `109` valid precons (`88` train / `21` unseen eval) |
| Guide (`docs/`) | [Using, training and plugging in a net](../net-howto.md) | End-to-end recipes for seating, training, PyTorch export, and custom `Arch` plugins |

</details>

### Measured plateaus: 1v1 Pauper (`gorge` vs. Entity GNN) and 4-player Commander

To set a concrete 1v1 yardstick, we ran our clean-room GPU Entity GNN to true plateau (`81,920` games) on the exact same 8-deck Pauper grid as `gorge/dirac`'s 1-hour-from-zero run (`scratch1h`, `82,125` games, up to 100-sim MCTS during training):

- **`gorge/dirac` `scratch1h` (`602k` params: `87.0%` hashed card table, `13.0%` trunk):** reached **`77.3% [69.4%, 83.7%]`** vs `hbot` at 100 sims (`i8`: `72.7%`, `i9`: `71.1%`, `i10`: `77.3%` in `48.6 min`).
- **Our Entity GNN PPO (zero MCTS in training, zero card hash table, `25.4%` stand-in cards in Gaussian's Pauper pool):** reached **`73.4% [65.2%, 80.3%]`** (`94W/33L/1C`, decided `74.0%`) at `65,536` games (`100 sims`, `c_puct=0.50` matching `gorge`)—beating `gorge` `i8` and `i9` in 20% fewer games—and **`71.1% [62.7%, 78.2%]`** at `81,920` games (`c_puct=1.25`, `+13.3 pp` over 0-sim at `10,720 leaves/s`), confirming a true plateau within overlapping 95% CIs of `gorge`.
- **Why the remaining `-3.9 to -6.2 pp` gap:** (1) 0-sim PPO self-play value calibration (`0.449` log-loss / `0.874` AUC vs `gorge`'s BCE early-stopped `0.352` / `0.916`); (2) `25.4%` stand-in cards (`122/480` slots; `Rally` with only 5 stand-ins caused over half our 0-sim losses); (3) multi-turn synergy decks (`Wildfire`, `Spy`) lag without search-in-the-loop targets; and (4) `c_puct=0.50` (`+4.7 pp`) plus decision caps (`-0.6 to -1.6 pp`).

In **4-player Commander** across `87` training precons and **`21` strictly unseen eval precons** (null win share = `25.0%`), the two model families plateau in very different places:

- **`main` `mlp/2` (`rows/4`, `545 KiB`, `3,999` iter-0 `search-tree-50` games, stall rate down `7.9×` to `0.475%`):** Default `--value outcome` memorizes the `4,096` card rows in under 1 epoch (unseen Brier `0.3269`), crashing blended-leaf search to `16.67%`. Switching to **`vcal` (`--value mix:0.25 --value-weight 0.15 --weight-decay 0.02`)** cures memorization completely (unseen Brier `0.1847–0.1866`, matching the 50-sim heuristic ceiling `0.1833`) and rescues blended-leaf search from **`16.67% → 30.56%`** (`+13.9 pp`). Value plateaus by `600–1,800` games, policy still climbs at `4,000` games (`79.2% → 80.8%`), and live 4-top search plateaus around **`~25–27%`** (`96/192` width adds zero OOS gain).
- **4-player Entity GNN (`2.41M` params, 4-seat value head, `0-sim` PPO) scales `8×` to `32,768` games (`14.17M` states) and plateaus around `16k–17.5k` games:** Lifting the decision cap (`max-decisions=8000`) without regularization (`v2`) caused value memorization (`heur` WR `41.4% → 25.8%`). Adding **VCal regularization (`v3`: `AdamW wd=0.01`, `vf_label_smooth=0.25`, `vf_coef=0.20`, `epochs=1`)** cut caps to `0.10%–0.27%` and extreme teacher predictions `9×`. Scaling `8×` to `32,768` games (`v4`: Stage 1 `24,576g` + Stage 2 `8,192g`) peaked around **`16k–17.5k` games** (**`40.6%–44.5%`** vs `3×` 0-sim `heur`, **`22.7%–24.2%`** vs `3× hbot`, `93.8%–96.1%` vs `3× rnd`) and stayed flat through `32k`. On paired 256-game unseen evals, `v4` beat `v3` (`39.84%` vs `37.50%` `heur`; `19.53%` vs `18.36%` `hbot`) and lifted distilled CPU search by **`+4.27 pp`**.

<details>
<summary>Full numbers: 81.9k Pauper GNN plateau, 4P Commander GNN plateau (capped vs uncapped VCal), and 4k Commander mlp/2 scaling</summary>

#### 1v1 Pauper 8-Deck Entity GNN PPO Plateau (128 paired games, unseen seed `200000`, `vl_batch=8`)

| Checkpoint | Cum. Games | `c_puct` | `0-sim` vs `hbot` | `32-sim` vs `hbot` | **`100-sim` vs `hbot` (95% CI)** | `leaves/s` |
|---|---:|---:|---:|---:|---|---:|
| `run-pauper8-scratch/best.pt` | 8,192 | 1.25 | — | — | `58.6%` `[49.9, 66.8]` | `8,427` |
| `iter32-best.pt` (`lr=3e-4`) | 40,960 | 1.25 | `57.8%` | `58.6%` | `64.8%` `[56.2, 72.6]` | `9,411` |
| `stage2-65k.pt` (`lr=1e-4`) | 65,536 | 1.25 | **`61.7%`** | `64.1%` | `68.8%` `[60.3, 76.1]` | `7,016` |
| **`stage2-65k.pt` (`lr=1e-4`)** | **65,536** | **`0.50`** | `61.7%` | — | **`73.4%`** `[65.2, 80.3]` (`94W/33L/1C`) | **`10,860`** |
| **`best.pt` (`lr=7.5e-5`)** | **81,920** | **1.25** | `57.8%` | `64.8%` | **`71.1%`** `[62.7, 78.2]` (`91W/36L/1C`) | **`10,720`** |
| `gorge` `scratch1h` `i10` (ref) | 82,125 | `0.50` | — | — | **`77.3%`** `[69.4, 83.7]` (`99W/29L`) | — |

#### 4-Player Commander Entity GNN (`0-sim` PPO, 21 strictly unseen eval precons, 128 rotated games/opponent)

| Checkpoint | Cum. Games | Cap Rate | Calibration (`Ext%` / `BinCE`) | vs 3× `rnd` | vs 3× `heur` | vs 3× `hbot` |
|---|---:|---:|---|---:|---:|---:|
| `stage1/best.pt` (capped, `lr=3e-4`) | 2,560 | `35–43%` | `87.1%` / `0.625` | `75.8%` | **`41.4%`** | **`20.3%`** |
| `stage2/best.pt` (capped, `lr=1e-4`) | 3,072 | `35–43%` | — | `72.7%` | `43.0%` | `15.6%` |
| `v2` uncapped unreg (`wd=0`, `ep=2`) | 4,096 | `0.29%` | `63.7%` / `1.531` *(overfit)* | — | `25.8%` | — |
| `v3` uncapped VCal (`wd=0.01`, `ls=0.25`) | 4,096 | `0.27%` | `7.1%` / `0.666` (`9×` fewer ext.) | `92.2%` | `36.7%` | `15.6%` |
| **`v4` Stage 1 peak (`iter 64`)** | **16,384** | **`0.11%`** | paired 256g: `39.84%` heur | **`96.1%`** | **`40.6%`** | **`24.2%`** |
| **`v4` Stage 2 peak (`iter 4`, 32k run)** | **17,408** | **`0.10%`** | paired 256g: `19.53%` hbot | **`93.8%`** | **`44.5%`** | **`22.7%`** |
| `v4` Stage 2 tail (`iter 16 → 32`) | 32,768* | `0.10%` | flat across `20k → 32k` | `94.5% → 92.2%` | `43.8% → 44.5%` | `17.2% → 18.8%` |

#### 4-Player Commander `main` `mlp/2` (`rows/4`, 3,999 games = 1.37M samples, `0.475%` stalls)

| Model | Games | Held Val (unscaled) | Held Pol Top-1 | Unseen Brier (59g) | Live Blended Leaf (120g/400g) |
|---|---:|---:|---:|---:|---|
| `mlp2-main-4000` (default `outcome`) | 3,999 | `9.107` *(overfit!)* | `79.7%` | `0.3269` | `16.67%` (120g diag) |
| `mlp2-main-600-vcal` (`mix:0.25`) | 599 | **`0.996`** | `79.2%` | `0.1892` | `24.65%` (400g) |
| `mlp2-main-1800-vcal` (`mix:0.25`) | 1,799 | **`1.008`** | `79.4%` | **`0.1847`** | `23.10%` (400g) |
| **`mlp2-main-4000-vcal` (`mix:0.25`)** | **3,999** | **`0.996`** | **`80.8%`** | **`0.1866`** | **`30.56%`** (120g) / **`27.15%`** (400g) |
| `mlp2-wide-4000-vcal` (`96/192`, 918K) | 3,999 | `0.997` | `80.9%` | `0.1925` | `26.83%` (200g arch) |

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

## 4. What carries over to `mlp/3` (and two pitfalls caught)

You do not need floating-point attention at CPU search leaves to capture the best structural ideas from a Graph Transformer. Five concrete upgrades—now landed on `main` as exact-integer **`mlp/3`** with optional `rows/4` tables (`#5346`: `#5842`, `#5971`, `#5977`)—transfer directly:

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
| `Entity GNN` (`d=128, 4h`) | ~1.92M / ~0.58M `FeatureVocab` | `bf16` GPU | `0.00e+00` bf16 drift | **`73.4%`** (100s Pauper) / **`40.6–44.5%` heur · `22.7–24.2%` hbot** (0s Cmdr) |
| **Gen-2 `v4_gen2_r4_916k`** (`mlp/2` `64/128` `rows/4`) | **147.5k / `4k`+`4k` tables** | **`916 KiB` `i8`** | **0-diff `kit` GOLD** | **`31.82% [27.55%, 36.10%]`** 1v3 Cmdr (`+9.10 pp` / `1.40×`, `0.792 ms/dec`) |
| **Gen-2 `p7_gen2_r4_td`** (`mlp/2` `64/128` `rows/4`) | **147.5k / `4k`+`4k` tables** | **`916 KiB` `i8`** | **0-diff `kit` GOLD** | **`59.57% [53.46%, 65.40%]`** H2H vs `search-tree-100` (`54.88%` pure) |
| `attn/1` Perceiver (`c32` / `w64`) | `85–267 KiB` `i8` | `85–267 KiB` | 0-diff `kit` GOLD | `56.45%` Pauper / `26.64%` 1v3 Cmdr (`+59%` CPU; softmax damps `Δ₁`/`Δ₄`) |
| **`mlp/3` + `rows/4`** (`#5346`, on `main`) | **edges + LN + 3 heads / opt. `4k`+`4k`** | **`659 KiB` `i8`** (`-28%`) | **0-diff `kit` GOLD** | **Beats `mlp/2` on both formats** (`+17.0 pp` Binary, `+5.37 pp` Cmdr Target, `-14%`–`-37%` KL) |

- **Architecture frontier (`attn/1` vs `mlp/3 + rows/4`):** `attn/1` Perceiver packs high per-byte density (`85 KiB`), but softmax cross-attention normalizes weights (`sum(w) = 1`), averaging away single-object additions and removals by `1/N` (`rv Δ₁/Δ₄` drops from `0.128/0.321` on `c32` to `0.040/0.261` on `w64`), leaving it at `56.45%` Pauper and `26.64%` Cmdr at `+59%` CPU cost. Widening `mlp/2` to `128/256` (`2.1 MiB`) clears both 1v3 Commander nulls (`30.57%` win, `2.4104` place) but costs `+8–12%` CPU and trails `64/128` in 4-way and Pauper play.
- **`mlp/3 + rows/4` breaks the bag-of-objects ceiling (`#5346`):** Keeping additive sum-pooling while adding 1-hop `EdgesV3` neighbor pooling, trunk integer LayerNorm, option competition, and 3 routed policy heads (`Priority`/`Target`/`Binary`) shrinks packed size `28%` (`916 → 659 KiB`, `+0.5%–3.2%` MACs) while beating `mlp/2` on both formats (`+17.0 pp` Binary head, `+5.37 pp` Cmdr Target head, `-14%` to `-37%` policy KL). Optional `rows/4` tables let unseen-precon Commander use `0/0` (`146.9 KiB`, `KL 0.0368`) while fixed-pool Pauper keeps `4096/4096` (`659.0 KiB`).

<details>
<summary>Full numbers: architecture frontier and mlp/3 + rows/4 ablations, 11 rows</summary>

| Run / Family | Front / Tables | Size | MACs / CPU | Brier / AUC | `rv Δ₁ / Δ₄` | `td Δ₄` | Pol `t1` / `KL` | Target `t1` / Live |
|---|---|---:|---:|---:|---:|---:|---:|---|
| `mlp/2` `64/128` (`p7` / `v4_gen2_r4`) | `f4` `4096/4096` | `916 KiB` | `1.00×` | `0.1426 / 0.8803` | `— / 0.390` | `0.328` | — | **`59.57%`** Paup / **`31.82%`** Cmdr |
| `mlp/2` `128/256` (`p13` / `wide`) | `f4` `4096/4096` | `2,103 KiB` | `+8–12%` | `0.1478 / 0.7702` | `— / 0.338` | — | — | `52.55%` Paup / `30.57%` (`pl 2.4104`) |
| `attn/1` Perceiver (`c32` / `w64`) | `f3` `0/0` | `85–267 KiB` | `+59%` Cmdr | — | `0.128 / 0.321` → `0.040 / 0.261` | — | — | `56.45%` Paup / `26.64%` Cmdr |
| Paup `M0_mlp2_r4` (baseline) | `f4` `4096/4096` | `915.8 KiB` | `599.3k` | `0.1442 / 0.8760` | `0.1305 / 0.3164` | `0.2758` | `95.20% / 0.0567` | `81.59%` |
| Paup `M2_optcomp_ln_r4` | `f4` `4096/4096` | `648.0 KiB` | `526.9k` | `0.1438 / 0.8764` | **`0.1800 / 0.3723`** | **`0.3090`** | `95.45% / 0.0535` | `82.46%` |
| Paup `M2_f3_optcomp_ln_r4` | `f3` `4096/4096` | `651.0 KiB` | `585.7k` | **`0.1419 / 0.8801`** | `0.1526 / 0.3272` | `0.2825` | **`95.51% / 0.0487`** | `81.13%` |
| **Paup `M3_f3_mlp3_r4`** | **`f3` `4096/4096`** | **`659.0 KiB`** | `602.1k` (`+0.5%`) | `0.1427 / 0.8785` | `0.1604 / 0.3352` | `0.3022` | **`95.51%`** / `0.0495` | `81.69%` |
| Paup `M3_f3_nocards` | `f3` `0/0` | `146.9 KiB` | `602.1k` | `0.1471 / 0.8705` | `0.0811 / 0.2881` | `0.2805` | `92.34% / 0.0886` | `65.49%` |
| Cmdr `C0_mlp2_r4` (baseline) | `f4` `4096/4096` | `915.8 KiB` | `1,013.5k` | `0.1512 / 0.7667` | `0.1033 / 0.3258` | `0.2883` | `95.08% / 0.0585` | `45.67%` |
| **Cmdr `C2_f3_mlp3_r4`** | **`f3` `4096/4096`** | **`659.0 KiB`** | `1,046.2k` (`+3.2%`) | `0.1565 / 0.7559` | **`0.1300 / 0.3573`** | **`0.3340`** | `95.70% / 0.0513` | **`50.56%`** |
| **Cmdr `C3_f3_issue5346_nocards`** | **`f3` `0/0`** | **`146.9 KiB`** | `1,046.2k` (`+3.2%`) | `0.1547 / 0.7605` | `0.1139 / 0.3378` | `0.2842` | **`95.91% / 0.0368`** | `50.08%` |

</details>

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

## 6. Live GNN → `i8` distillation, Gen-2 `TD(λ)` self-search, and speed

Running a 2.5M-parameter Graph Transformer at every CPU search leaf would crush simulation budgets, while training a small CPU net from single-pass game outcomes starves its value head. Distillation plus iterative `TD(λ)` self-search resolves both in four steps:

![Four-stage GPU teacher to exact-integer CPU student distillation loop](img/34-distillation-loop.svg)

1. **Train the GPU Entity GNN teacher:** Run clipped PPO on GPU (with VCal `AdamW wd=0.01` + `vf_label_smooth=0.25` for uncapped 4-seat pods) to build rich board intuition and continuous per-seat win-share estimates (`v_T`).
2. **Record paired soft targets:** Stream-compress compact student observations (`rows/2` or `rows/4`) into `.gxdistill.zst` (`48–89×`) alongside the teacher's full move-preference logits, continuous perceived win shares (`v_T`), and terminal outcomes (`z`).
3. **Bootstrap tactical leaves with `TD(λ=0.7, K=8)` self-search:** Native `--value td[:L[:K]]` (`#5685`) blends short-horizon search backups into value targets, restoring the 1–4 ply tactical gradient (`Δ₄`) that static win-probability targets miss.
4. **Verify bit-exact parity and deploy:** Confirm 0-diff `gxnet kit` gold parity and drop the `i8` student directly into CPU `gx-search` with zero heap allocation.

### What live distillation and Gen-2 `TD(λ)` self-search proved

- **4P Commander Gen-2 `TD(λ)`: one run read `31.82%` in 1v3 games (unreproduced; `docs/search-bot.md` grades the value-net hypothesis "against"):** Static teacher `v_T` targets calibrated (`s_nocards.gxn`, `ECE 0.035`, `AUC 0.735`, `34.38%` as a soft prior) yet lost as a pure leaf (`15.1%`) because smooth win-prob targets lacked local 3-ply tactical gradient. Retraining on `800g` of neural-leaf self-search with `TD(λ=0.7, K=8)` was followed by the `w=32` blended leaf: **`v4_gen2_r4_916k`** (`916 KiB` `rows/4`) hit **`31.82% [27.55%, 36.10%]`** (`t=+3.18`, `p≈0.002`, `+9.10 pp` / `1.40×` vs `3× search-tree-50` `22.73%`, `0.792 ms/dec`, `0` errors across `320` paired games on 21 unseen precons). **`v4_gen2_wide128_256_r4`** (`2.1 MiB`) cleared both nulls (`30.57%` win, `2.4104` place), and **`v4_gen2_t4_148k`** (`148 KiB`, `cards=0`) reached `28.88%`.
- **1v1 Pauper Gen-2 `TD(λ)` jumped from `53.9%` to `59.57%` H2H vs heuristic search:** On updated-engine Pauper (`15.8%` stand-ins), initial `0-sim` `v_T` distillation into `rows/4` (`s2`, `4096/4096`) already cut policy KL `-44.6%`, hit `75.6%` pure CPU vs `hbot` (`+14.7 pp` over its GPU teacher), and won `53.9%` H2H vs `search-tree-100`—yet trailed on `Wildfire` (`TD Δ₄ r = 0.094–0.102`). Switching to `TD(λ=0.7, K=8)` restored `Wildfire TD Δ₄ r → 0.357`, and Gen-2 neural-leaf self-search (**`p7_gen2_r4_td`**, `916 KiB`) reached **`59.57% [53.46%, 65.40%]`** (`152W/103L/1C`, `ECE` halved `0.0857 → 0.0399`, `54.88%` pure neural leaf). Gen-3 (`p10`, `58.59%`, `ECE 0.0266`) and Deep-400 (`p12`, `75.88%` vs `hbot`, `55.08%` pure) confirmed bag-of-objects `mlp/2` plateaus near `~59.6%`.
- **Perceived win rate (`v_T`) still beats raw outcomes (`z`), while shallow VL-batched `MCTS-24` hurts:** Pure `z` overfit (`Brier 0.2184`), widened `i8` quantization drift `6×`, and dropped pure-leaf Pauper to `56.6%`, whereas `v_T` cut Brier to `0.1438` (`99.2%` float↔`i8` argmax parity). Shallow `MCTS-24` (`vl_batch=8`, `worlds=4`, only 3 waves) degraded teacher value (`AUC 0.8625 → 0.7611`) and dropped student search `-8.2 pp`; deeper trees (`sims >= 64–100`) or `TD(λ, K)` backups are required.
- **CPU training and search throughput landed on `main`:** Persistent worker pooling, batched AVX-512 shard GEMMs, and streaming corpus loading (`#5661`: `#5808`, `#5811`, `#5965`–`#5975`) sped `gx-train fit` up **`5.86×–7.06×`** with bit-exact weights (`76.18s → 12.70s` on 6 threads; `62.24s → 10.63s` on 8 threads), while engine hot-path passes lifted 4P Commander `search-tree-50` `2–3×`.

<details>
<summary>Full numbers: Gen-2 TD(λ) Pauper and Commander records, prior distillation, and CPU/GPU speedups</summary>

#### 1v1 Pauper Gen-2 / Gen-3 / Deep-400 `TD(λ=0.7, K=8)` (`916 KiB` `rows/4`, 256g H2H)

| Model | Target / Generation | Brier / AUC | ECE | `rv Δ₄ r` / WF `td Δ₄` | vs `heur100` (`w=32`) | Pure vs `heur100` | vs `hbot` (`w=32`) |
|---|---|---:|---:|---:|---:|---:|---:|
| `f2_r4_vt` / `f4_r4_wd01` | 0-sim GNN `v_T` baseline | `0.1494 / 0.8820` | `0.0857` | `0.214 / 0.102` | `51.37%` / `56.45%` | `52.54%` / `51.37%` | `74.71%` / `75.00%` |
| `p2_hybrid_r4_td` | Gen-1 `512g` `st100` `TD(0.7,8)` | `0.1561 / 0.8690` | `0.0798` | `0.423 / 0.357` | `56.05%` / `54.49%` | `53.91%` | `74.31%` / `73.05%` |
| `p6_2048g` | Gen-1 `2,048g` `st100` `TD` | `0.1561 / 0.8718` | `0.0857` | `0.480 / 0.385` | `55.47%` | `53.32%` | `74.71%` |
| **`p7_gen2_r4_td`** | **Gen-2 `1,024g` by `p6` neural leaf** | `0.1426 / 0.8803` | **`0.0399`** | `0.390 / 0.328` | **`59.57% [53.46%, 65.40%]`** | `54.88%` | `73.33%` |
| `p10_gen3_accum` | Gen-3 `1,024g` by `p7` (+Gen-2 window) | `0.1421 / 0.8795` | **`0.0266`** | `0.367 / 0.312` | **`58.59%`** | `53.71%` | `73.33%` |
| `p12_deep400` | Deep-400 `512g` by `p7` (`+25% pol`) | **`0.1409` / `0.8818`** | `0.0315` | `0.306 / 0.282` | `55.08%` | **`55.08%`** | **`75.88%`** |

#### 4P Commander Gen-1 vs Gen-2 `TD(λ)` Arenas (320 paired games, 21 strictly unseen precons, `0` errors)

| Arena (`320g`) | Key Arm(s) | Win Share `[t-95% CI]` | Mean Place | Takeaway |
|---|---|---:|---:|---|
| `arena_v4_vs_v3_320g` | `v4_t4_hybrid_td` (`w=0 / w=32`) vs `v3` / `heur` | `28.02%` / `27.97%` | `2.4354` | `v4` teacher beats `v3` (`23.75%`) by `+4.27 pp` & `heur` (`20.26%`) |
| `arena_v4_gen2_320g` | `v4_gen2_t4_148k` + `v4_gen2_r4_916k` (`w=32`) | `27.81% + 27.14%` | `2.4698 / 2.5370` | Gen-2 blended leaves dethrone Gen-1 `w=0` (`21.72%`) & `heur` (`23.33%`) |
| **`arena_v4_gen2_r4_916k_1v3`** | **`v4_gen2_r4_916k` (`916 KiB`, `w=32`) vs `3× heur`** | **`31.82% [27.55%, 36.10%]`** | `2.4573` | **All-time 1v3 record** (`t=+3.18`, `p≈0.002`, `+9.10 pp` / `1.40×`, `0.792 ms/dec`) |
| `arena_v4_gen2_t4_148k_1v3` | `v4_gen2_t4_148k` (`148 KiB`, `w=32`) vs `3× heur` | `28.88% [24.84%, 32.92%]` | `2.4969` | Strong `cards=0` runner-up (`+5.17 pp` / `1.22×` vs `3× heur` `23.71%`) |
| **`arena_v4_gen2_wide128_256_r4_1v3`** | **`v4_gen2_wide128_256_r4` (`2.1 MiB`) vs `3× heur`** | **`30.57% [26.68%, 34.47%]`** | **`2.4104`** | First 1v3 model to clear **both** `>25%` win & `<2.50` place nulls |

#### Live 128-Game CPU `gx-search` Pauper Distillation Matrix (`25.4%` stand-ins, `100 sims` vs `hbot`, 0-diff `gxnet kit`)

| Student (Size) | Value Target | Offline `i8` Brier / AUC | Pure `net:value` (`w=500`) | Pure `net:value` (`direct`) | Blended (`w=32`) | CPU `leaves/s` |
|---|---|---:|---:|---:|---:|---:|
| GPU GNN Teacher (`24.8 MB`) | — | `0.1392` / `0.8856` | — | — | `71.1–73.4%` *(GPU)* | `10.7k` *(GPU)* |
| CPU `search-tree-100` (heur) | — | — | — | — | `72.3%` | `171k` |
| `pauper-mlp2-pure-z` (`151 KiB`) | `0.0 v_T + 1.0 z` | `0.2184` / `0.8189` | `56.6%` | `69.1%` | `71.9%` | — |
| `pauper-mlp2-oracle-mix` (`151 KiB`) | `0.7 v_T + 0.3 z` | `0.1438` / `0.8773` | `64.5%` | `71.9%` | **`75.8%`** | — |
| **`pauper-mlp2-pure-vt` (`151 KiB`)** | **`1.0 v_T + 0.0 z`** | `0.1465` / `0.8724` | **`65.6%`** | **`72.3%`** | **`77.0%`** | **`92k–129k`** |
| **`pauper-mlp1-oracle-mix` (`41 KiB`)** | **`0.7 v_T + 0.3 z`** | **`0.1385` / `0.8849`** | **`66.8%`** | `69.5%` | **`74.2%`** | **`63k–103k`** |

#### Updated-Engine (`15.8%` Stand-Ins) 1v1 Pauper `rows/4` &amp; `MCTS-24` Distillation (256-Game CPU `gx-search`)

| Model / Target | Holdout Pol KL / Top-1 | Teacher Val Brier / AUC | `0-sim` vs `hbot` | Pure `direct` vs `hbot` | Direct H2H vs `search-tree-100` |
|---|---:|---:|---:|---:|---|
| Stale GPU GNN (`stage2-65k.pt`, `100s`) | — | `0.1513` / `0.8625` (`V_raw`) | `53.1%` | `60.9%` *(GPU 100s)* | — |
| CPU `search-tree-100` (heur) | — | — | — | `72.3%` *(heur)* | `50.0%` (ref) |
| `s1` (`cards=0`, `0-sim` `V_raw`) | `0.1043` / `93.6%` | `0.1513` / `0.8625` | `44.9%` *(128g)* | `70.5%` | — |
| **`s2` (`rows/4` `4k/4k`, `0-sim` `V_raw`)** | **`0.0578`** (`-44.6%`) / **`96.0%`** | `0.1513` / `0.8625` | **`52.2%`** (`223×` CPU) | **`75.6%`** (`+14.7 pp` > teacher) | **`53.9%`** (`136W/116L/4C`, 7/8 decks; **`58.0%`** ex-Spy, `w=32`) |
| `s3`–`s5` (`MCTS-24`, `vl=8`, `w=4`) | `45.1%` 1-hot `pi` | `0.1956` / `0.7611` (`root_q`) | — | `-8.2 pp` *(128g vs `s2`)* | worse than `s2` |

#### Uncapped 4P Commander VCal (`v3`) Distillation &amp; 640-Game Live CPU Search (21 Unseen Precons, `0` Hangs)

| Model | Tables / Size | Unseen Brier | Unseen AUC (E / M / L) | Unseen ECE / Pol Top-1 | Live 4-Top CPU Search (`640g`, `50s`) |
|---|---|---:|---|---|---|
| Uniform baseline | — | `0.1875` | `0.500` | — | `25.00%` (null) |
| GPU GNN `v3` teacher (`4,096g`) | `2.41M` `bf16` | `0.2231` | `0.607` | `7.1%` ext. | `36.7%` vs 3× `heur` (`0-sim` GPU) |
| **`s_nocards.gxn` (`cards=0`)** | **`147.9 KiB` `i8`** | **`0.1629`** | **`0.735`** (`0.599 / 0.739 / 0.841`) | **`0.035`** / `93.05%` | **`34.38%`** soft prior (`+7.0 pp`, pl `2.347`); **`15.1%`** pure leaf (`direct`) |
| `s_cards4k` / `s_cards4k_opts4k` | `rows/4` (`4k` / `4k+4k`) | `0.1876` / `0.1834` | `0.641` / `0.660` | — / **`93.26%`** | overfit unseen value (re-memorized train IDs) |
| CPU `search-tree-50` (heur) | — | — | — | — | `27.40%` (soft-prior pod) / `61.4%` (vs pure leaf) |

#### Optimization Pass #1 (`3f9f257e6`) + Pass #2 (`d1e4c2869`, 4 Triton 3.6 CSR kernels) on RTX PRO 6000 (GPU 0)

| Bottleneck | Baseline | After Pass #1 | After Pass #2 (Triton + VL) | Total Speedup |
|---|---|---|---|---|
| `train_ppo` (B=14.2k, 2 ep) | `13.88 s` (`mb=128`) | **`2.44 s`** (`mb=1024`, fused Adam) | `~2.44 s` | **`5.69×`** |
| `score_batch` (B=256, `bf16`) | `13,293 st/s` | `25,134 st/s` (`1.89×`, `7.35 ms`) | **`69,463 st/s`** (`3.69 ms`, `0.00e+00` drift) | **`5.23×`** |
| `score_batch` (B=64, `bf16`) | — | `6.98 ms` (`~808` ops) | **`3.40 ms`** (`~250` ops, `0` D2H syncs) | **`2.05×`** (Pass #2) |
| GPU IS-MCTS (`vl_batch=8`) | `285.6 leaves/s` | **`2,894–10,720 leaves/s`** | `10,720+ leaves/s` | **`10.1×`+** |
| `entity_distill_dump --sims 16` | — | `84.4 s` (`664 leaves/s`, `vl=1`) | **`18.9 s`** (**`3,017 leaves/s`**, `vl=8`) | **`4.47×`** |
| `distill_mlp.py` (42.4k, 6 ep) | — | `18.79 s` (`16.54 s` fit) | **`10.12 s`** (`8.23 s` fit, `100%` `i8` argmax) | **`2.01×`** fit |
| `gx-train fit` (4ep `64,128`, 310k Cmdr) | `76.18 s` (`t6`) / `62.24 s` (`t8`) | `25.26 s` / `16.45 s` | **`12.70 s` (`t6`) / `10.63 s` (`t8`) / `8.81 s` (`t12`)** (`#5661`) | **`5.86×–7.06×`** |

*(Note: `torch.compile(dynamic=True)` was benchmarked and rejected in Pass #1 due to a 58s warmup and 3.1× dynamic-shape recompilation stall; hand-written Triton 3.6 CSR kernels eliminated the ~7 ms Python launch floor with zero warmup stall and bit-exact `0.00e+00` bf16 chunk parity.)*

</details>

## Sources

<details>
<summary>Engineering notes: code, commits, and design documents, 11 rows</summary>

| Component | Location / Commit | Notes |
|---|---|---|
| Search evaluator, `NET_UNIT`, `direct` | [`crates/gx-search/src/eval.rs`](../../crates/gx-search/src/eval.rs) | `NET_UNIT = 65_536`; `direct` normaliser |
| `rows/3`, `rows/4`, `EdgesV3`, `SeatView::extra` | [`crates/gx-encode/src/rows.rs`](../../crates/gx-encode/src/rows.rs) | `00cbe30f3` (`#5335`), `22-encoders.md` |
| Exact `mlp/1`, `mlp/2`, `attn/1`, `kit` | [`crates/gx-infer/src/mlp.rs`](../../crates/gx-infer/src/mlp.rs) | `gxnet/2` contract and `GOLD` digests |
| Exact `mlp/3` + optional `rows/4` + fused `eval_view` | [`crates/gx-infer/src/mlp3.rs`](../../crates/gx-infer/src/mlp3.rs) | `#5346` (`d1fe393a1`, `8a811f25f`, `dc71db6fc`) |
| QAT, `policy_shift_min`, `eval-corpus`, `--value td` | [`crates/gx-train/src/quant.rs`](../../crates/gx-train/src/quant.rs) | `#5331`, `#5685` (`f3cbdcd27`, truncated `TD(λ, K)`) |
| `5.86×–7.06×` bit-exact `gx-train fit` speedup | [`crates/gx-train/src/fit.rs`](../../crates/gx-train/src/fit.rs) | `#5661` (`5004b741c`, `#5975`, `#5808`, `#5811`) |
| Native `.gxtrain.zst` compression at rest | [`crates/gx-log/src/train/zst.rs`](../../crates/gx-log/src/train/zst.rs) | `cc059d41a` (`#5496`), `48.3×` shrink |
| Barred-victim autopay fix (Commander hangs) | [`crates/gx-core/src/control/pay/auto.rs`](../../crates/gx-core/src/control/pay/auto.rs), `activate/chosen.rs` then | `8ef3040e0` (`#5510`), `0/640` live hangs |
| Round-robin `--deck-pool` and stall fixes | [`crates/gx-run/src/pair/pool.rs`](../../crates/gx-run/src/pair/pool.rs) | `4404ad8a7` (`#5334`), `87f0f18d2` (`#5339`) |
| Hands-on CLI & custom-arch guide | [Using, training and plugging in a net](../net-howto.md) | Seating, training, PyTorch export, custom `Arch` (`#5964`, `#5981`) |
| Side branches & open hypothesis ledger | [The search bot and its nets](../search-bot.md) | Route A (`mlp-v2-cmdr`), Route B (`entity-rl`, `rows4-distill`) |

</details>

---

*Series index: [All articles](README.md) · Previous: [Cheaper decisions, same games, part 3](30-cheaper-decisions-3.md) · How-to: [Using, training and plugging in a net](../net-howto.md) · Current status: [The search bot and its nets](../search-bot.md).*
