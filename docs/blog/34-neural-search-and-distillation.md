# Neural search, quantization, and distillation

*Building a bot · part 6 of 6*

Tree search in four-seat Magic runs out of simulations long before it runs out of ideas, so a strong bot needs learned instinct to pick which lines to explore and learned judgment to score where they stop. This final part explains how neural policy and value heads work inside search, what MageZero's graph network and PPO loop taught us, and how we pack GPU-trained judgment into tiny, exact-integer CPU models.

> **The short version**
>
> - **Policy = instinct, value = judgment.** A policy head focuses 50–100 simulations on the strongest moves; a value head scores each seat's win share at leaves so the tree can stop early.
> - **Pure win/loss outcomes starve value; perceived win-rate targets fix it.** Training on raw Commander outcomes overfits card tables in under an epoch (`16.7%` blended leaf), while blending continuous win-rate targets (`mix:0.25` or teacher `v_T`) cuts calibration error 4–7× and lifts blended Commander play to `30.6%` (`+13.9 pp`).
> - **MageZero is a Hierarchical Graph Transformer.** Two sparse local passes, 2 global Transformer layers, 3 routed policy heads, and 2-pass clipped PPO beat A2C by +80–100 Elo—and scale cleanly to 4-player Commander (`41.4%` vs 3× heuristic on unseen precons with zero search).
> - **Exact-integer quantization loses almost nothing.** Quantized `i8` models match CPU and GPU bit-for-bit (`0` share/logit diff), and distilling smooth `v_T` targets shrinks float↔`i8` drift 6× (`99.2%` argmax parity).
> - **Distillation beats its own teacher on CPU.** A `151 KiB` `i8` student distilled from our 25 MB GPU Entity GNN hits **`77.0%` blended** and **`72.3%` pure neural value** on CPU Pauper (`92k–129k leaves/s`), matching `gorge` `scratch1h` (`77.3%`) with zero GPU in play.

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

### Measured plateaus: 1v1 Pauper (`gorge` vs. Entity GNN) and 4-player Commander

To set a concrete 1v1 yardstick, we ran our clean-room GPU Entity GNN to true plateau (`81,920` games) on the exact same 8-deck Pauper grid as `gorge/dirac`'s 1-hour-from-zero run (`scratch1h`, `82,125` games, up to 100-sim MCTS during training):

- **`gorge/dirac` `scratch1h` (`602k` params: `87.0%` hashed card table, `13.0%` trunk):** reached **`77.3% [69.4%, 83.7%]`** vs `hbot` at 100 sims (`i8`: `72.7%`, `i9`: `71.1%`, `i10`: `77.3%` in `48.6 min`).
- **Our Entity GNN PPO (zero MCTS in training, zero card hash table, `25.4%` stand-in cards in Gaussian's Pauper pool):** reached **`73.4% [65.2%, 80.3%]`** (`94W/33L/1C`, decided `74.0%`) at `65,536` games (`100 sims`, `c_puct=0.50` matching `gorge`)—beating `gorge` `i8` and `i9` in 20% fewer games—and **`71.1% [62.7%, 78.2%]`** at `81,920` games (`c_puct=1.25`, `+13.3 pp` over 0-sim at `10,720 leaves/s`), confirming a true plateau within overlapping 95% CIs of `gorge`.
- **Why the remaining `-3.9 to -6.2 pp` gap:** (1) 0-sim PPO self-play value calibration (`0.449` log-loss / `0.874` AUC vs `gorge`'s BCE early-stopped `0.352` / `0.916`); (2) `25.4%` stand-in cards (`122/480` slots; `Rally` with only 5 stand-ins caused over half our 0-sim losses); (3) multi-turn synergy decks (`Wildfire`, `Spy`) lag without search-in-the-loop targets; and (4) `c_puct=0.50` (`+4.7 pp`) plus decision caps (`-0.6 to -1.6 pp`).

In **4-player Commander** across `87` training precons and **`21` strictly unseen eval precons** (null win share = `25.0%`), the two model families plateau in very different places:

- **`main` `mlp/2` (`rows/4`, `545 KiB`, `3,999` iter-0 `search-tree-50` games, stall rate down `7.9×` to `0.475%`):** Default `--value outcome` memorizes the `4,096` card rows in under 1 epoch (unseen Brier `0.3269`), crashing blended-leaf search to `16.67%`. Switching to **`vcal` (`--value mix:0.25 --value-weight 0.15 --weight-decay 0.02`)** cures memorization completely (unseen Brier `0.1847–0.1866`, matching the 50-sim heuristic ceiling `0.1833`) and rescues blended-leaf search from **`16.67% → 30.56%`** (`+13.9 pp`). Value plateaus by `600–1,800` games, policy still climbs at `4,000` games (`79.2% → 80.8%`), and live 4-top search plateaus around **`~25–27%`** (`96/192` width adds zero OOS gain).
- **4-player Entity GNN (`2.41M` params, 4-seat cross-entropy value head, `0-sim` PPO):** Breaks decisively past `mlp/2`'s `~25–27%` ceiling **with zero search**, plateauing around **`~2,000–2,560` games** (`~500k–644k` transitions, `~20 min` on GPU 0, `0.05%` error rate). On 128 rotated unseen-precon games, `stage1/best.pt` (`2,560g`) scores **`75.8%`** vs 3× `rnd` (`0` losses), **`41.4%`** (`43.0%` at `3,072g`) vs 3× `heur` (`+16.4 to +18.0 pp` above parity, `p < 0.0001`), and **`20.3%`** vs 3× `hbot`.

<details>
<summary>Full numbers: 81.9k Pauper GNN plateau, 4P Commander GNN plateau, and 4k Commander mlp/2 scaling</summary>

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

| Checkpoint | Cum. Games | States | `vf_loss` | vs 3× `rnd` (95% CI) | vs 3× `heur` (95% CI) | vs 3× `hbot` (95% CI) |
|---|---:|---:|---:|---|---|---|
| **`stage1/best.pt`** (`lr=3e-4`) | **2,560** | 644k | `1.006` | **`75.8%`** `[68.4, 83.2]` (`0` losses) | **`41.4%`** `[32.9, 49.9]` | **`20.3%`** `[13.3, 27.3]` |
| `stage2/best.pt` (`lr=1e-4`) | 3,072 | 780k | `1.013` | `72.7%` `[64.9, 80.4]` (`0` losses) | **`43.0%`** `[34.4, 51.5]` | `15.6%` `[9.3, 21.9]` |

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
| `Entity GNN` (`d=128, 4h`) | ~1.92M / ~0.58M `FeatureVocab` | `bf16` GPU | `0.00e+00` bf16 drift | **`73.4%`** (100s Pauper) / **`41.4%`** (0s vs 3× heur Cmdr) |
| **Distilled `mlp/2-M`** (`pure-vt`) | **147.5k / 0** (`166×` smaller) | **`151 KiB` `i8`** | **0-diff `kit` GOLD** | **`77.0%`** blended / **`72.3%`** pure `net:value` (CPU Pauper) |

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

## 6. Live GNN → `i8` distillation and two optimization passes

Running a 2.5M-parameter Graph Transformer at every CPU search leaf would crush simulation budgets, while training a small CPU net from single-pass game outcomes starves its value head. Distillation resolves both in four steps:

![Four-stage GPU teacher to exact-integer CPU student distillation loop](img/34-distillation-loop.svg)

1. **Train the GPU Entity GNN teacher:** Run clipped PPO on GPU to build rich board intuition and continuous per-seat win-share estimates (`v_T`).
2. **Record paired soft targets:** Pair compact student inputs (`rows/2`) with the teacher's full move-preference logits, continuous perceived win shares (`v_T`), and terminal outcomes (`z`).
3. **Distill with perceived win-rate targets:** Train a 41–151 KiB exact-integer student with Hinton policy KL (`T = 2.0`) plus continuous `v_T` / `z` value loss (the same perceived-win-rate insight as Oracle's *Lessons From AlphaZero Part 4*).
4. **Verify bit-exact parity and deploy:** Confirm 0-diff `gxnet kit` gold parity and drop the `i8` student directly into CPU `gx-search` with zero heap allocation.

### What live distillation proved (Pauper breakthrough + Commander contrast)

- **1v1 Pauper (`151 KiB` `i8` beats its own 25 MB GPU teacher on CPU):** Distilling `stage2-65k.pt` (`360k` paired states dumped in `77s`) into `pauper-mlp2-pure-vt.gxn` (**`166×` smaller**) hit **`77.0% [68.9%, 83.4%]`** blended (`w=32`, `92k leaves/s`) and **`72.3%`** on **pure neural value** (`normalise=direct`, zero heuristic signals, **`129k leaves/s` — `12×` faster than GPU GNN**) in live 128-game CPU `gx-search` vs `hbot`—matching `gorge` `i10` (`77.3%`) on CPU alone. Even the **`41 KiB` (`600×` smaller)** `mlp/1` student retained `99.92%` of the GNN's value AUC (`0.8849` vs `0.8856`) and scored **`74.2%`** blended.
- **Perceived win rate (`v_T`) decisively beats pure outcome (`z`):** On identical Pauper corpora, pure `z` overfit (`Brier 0.2184`, `AUC 0.8189`), widened `i8` quantization drift `6×`, and dropped live pure-`net:value` search to `56.6%` (`71.9%` blended, worse than heuristic alone). Distilling continuous `v_T` (`0.7 v_T + 0.3 z` or `1.0 v_T`) cut Brier to `0.1438`, pushed float↔`i8` argmax parity to **`99.2%`**, and gained **`+7.9 to +9.0 pp`** on pure neural value and **`+3.9 to +5.1 pp`** blended.
- **`normalise=direct` unlocked `+6.7 to +7.4 pp` on pure neural value:** `gx-search`'s default `shares` normaliser halves a seat every 16 material points, clipping `weights=500` on small win-share gaps; backing up calibrated integer win shares directly (`normalise=direct`) lifted every Pauper student (`65.6% → 72.3%`).
- **4-player Commander reveals the exact precondition for neural leaves:** Distilling our 4P Commander GNN (`stage1/best.pt`) into `151 KiB` `i8` transferred **`92.1%–92.5%` unseen-precon policy top-1** and cured calibration collapse (`87.1% → 8.5%` extreme predictions; unseen BinCE **`3.44 → 0.594`**, beating its own 25 MB teacher `0.625`). In live 4-top CPU search, **`151 KiB` `prior=net`** (`26.62%` / `26.04%`, best place `2.443`) matched heuristic (`26.3%–27.3%`) and edged out `545 KiB` `mlp2-main-4000-vcal` (`23.79%`) at `3.6×` smaller size and `30×` fewer distilled games. Pure `net:value` still lost (`15–19%`) even with `normalise=direct` because the 2,560-game Commander teacher's own value head was still near uniform (`Brier 0.1836` under 43% decision caps) and the `cards=0` student had `Brier 0.215`—proving distillation amplifies a sharp teacher value head (Pauper `vf=0.07`), not a noisy one (Commander `vf=1.00`).

<details>
<summary>Full numbers: live Pauper & Commander distillation tables and Optimization Passes #1 & #2</summary>

#### Live 128-Game CPU `gx-search` Pauper Distillation Matrix (`100 sims` vs `hbot`, 12 CPU threads, 0-diff `gxnet kit`)

| Student (Size) | Value Target | Offline `i8` Brier / AUC | Pure `net:value` (`w=500`) | Pure `net:value` (`direct`) | Blended (`w=32`) | CPU `leaves/s` |
|---|---|---:|---:|---:|---:|---:|
| GPU GNN Teacher (`24.8 MB`) | — | `0.1392` / `0.8856` | — | — | `71.1–73.4%` *(GPU)* | `10.7k` *(GPU)* |
| CPU `search-tree-100` (heur) | — | — | — | — | `72.3%` | `171k` |
| `pauper-mlp2-pure-z` (`151 KiB`) | `0.0 v_T + 1.0 z` | `0.2184` / `0.8189` | `56.6%` | `69.1%` | `71.9%` | — |
| `pauper-mlp2-oracle-mix` (`151 KiB`) | `0.7 v_T + 0.3 z` | `0.1438` / `0.8773` | `64.5%` | `71.9%` | **`75.8%`** | — |
| **`pauper-mlp2-pure-vt` (`151 KiB`)** | **`1.0 v_T + 0.0 z`** | `0.1465` / `0.8724` | **`65.6%`** | **`72.3%`** | **`77.0%`** | **`92k–129k`** |
| **`pauper-mlp1-oracle-mix` (`41 KiB`)** | **`0.7 v_T + 0.3 z`** | **`0.1385` / `0.8849`** | **`66.8%`** | `69.5%` | **`74.2%`** | **`63k–103k`** |

#### Optimization Pass #1 (`3f9f257e6`) + Pass #2 (`d1e4c2869`, 4 Triton 3.6 CSR kernels) on RTX PRO 6000 (GPU 0)

| Bottleneck | Baseline | After Pass #1 | After Pass #2 (Triton + VL) | Total Speedup |
|---|---|---|---|---|
| `train_ppo` (B=14.2k, 2 ep) | `13.88 s` (`mb=128`) | **`2.44 s`** (`mb=1024`, fused Adam) | `~2.44 s` | **`5.69×`** |
| `score_batch` (B=256, `bf16`) | `13,293 st/s` | `25,134 st/s` (`1.89×`, `7.35 ms`) | **`69,463 st/s`** (`3.69 ms`, `0.00e+00` drift) | **`5.23×`** |
| `score_batch` (B=64, `bf16`) | — | `6.98 ms` (`~808` ops) | **`3.40 ms`** (`~250` ops, `0` D2H syncs) | **`2.05×`** (Pass #2) |
| GPU IS-MCTS (`vl_batch=8`) | `285.6 leaves/s` | **`2,894–10,720 leaves/s`** | `10,720+ leaves/s` | **`10.1×`+** |
| `entity_distill_dump --sims 16` | — | `84.4 s` (`664 leaves/s`, `vl=1`) | **`18.9 s`** (**`3,017 leaves/s`**, `vl=8`) | **`4.47×`** |
| `distill_mlp.py` (42.4k, 6 ep) | — | `18.79 s` (`16.54 s` fit) | **`10.12 s`** (`8.23 s` fit, `100%` `i8` argmax) | **`2.01×`** fit |

*(Note: `torch.compile(dynamic=True)` was benchmarked and rejected in Pass #1 due to a 58s warmup and 3.1× dynamic-shape recompilation stall; hand-written Triton 3.6 CSR kernels eliminated the ~7 ms Python launch floor with zero warmup stall and bit-exact `0.00e+00` bf16 chunk parity.)*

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
