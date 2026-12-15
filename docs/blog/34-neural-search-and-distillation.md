# Neural search, quantization, and distillation

*Building a bot · part 6 of 6*

Tree search in four-seat Magic runs out of simulations long before it runs out of ideas, so a strong bot needs learned instinct to pick which lines to explore and learned judgment to score where they stop. This final part explains how neural policy and value heads work inside search, what MageZero's graph network and PPO loop taught us, and how we pack GPU-trained judgment into tiny, exact-integer CPU models.

> **The short version**
>
> - **Policy = instinct, value = judgment.** A policy head focuses 50–100 simulations on the strongest moves; a value head scores each seat's win share at leaves so the tree can stop early.
> - **Pure win/loss outcomes starve value; perceived win-rate targets fix calibration—but shallow leaves still need tactical gradient.** Training on raw Commander outcomes overfits card tables in under an epoch (`16.7%` blended leaf), while smooth targets (`mix:0.25` or teacher `v_T`) cure calibration (`ECE 0.035`, `AUC 0.735`). Yet in shallow 3-ply four-seat `max-n` search, static win-prob leaves still lose (`15.1%`) while a `147.9 KiB` soft neural prior over the heuristic leaf lifts live 4-top Commander play to **`34.38%`** (`+7.0 pp` over heuristic).
> - **MageZero is a Hierarchical Graph Transformer.** Two sparse local passes, 2 global Transformer layers, 3 routed policy heads, and 2-pass clipped PPO beat A2C by +80–100 Elo—and scale to uncapped 4-player Commander (`v3` VCal: `0.27%` caps, `92.2%` vs 3× `rnd`, `36.7%–41.4%` vs 3× `heur` on unseen precons with zero search).
> - **Exact-integer quantization loses almost nothing.** Quantized `i8` models (with or without `rows/4` card/option tables) match CPU and GPU bit-for-bit (`0` share/logit diff), and distilling smooth `v_T` targets shrinks float↔`i8` drift 6× (`99.2%` argmax parity).
> - **Distillation beats its own GPU teacher on CPU—and card tables split by generalization regime.** On fixed-pool 1v1 Pauper (`15.8%` stand-ins), adding `rows/4` card/option tables (`4096/4096`) cuts policy KL `-44.6%`, hits **`75.6%`** pure neural CPU search vs `hbot` (`+14.7 pp` over its own 100-sim GPU teacher), and wins **`53.9%` direct H2H vs heuristic `search-tree-100`** (7/8 decks, `58.0%` ex-Spy). On unseen-deck Commander, omitting card tables (`s_nocards`, `147.9 KiB`) acts as a regularizing bottleneck that beats its own 2.41M teacher (`AUC 0.735`, `Brier 0.1629`).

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

Gaussian separates what is already merged and tested on `main` (`2267a990f`) from the training lines measured on side branches.

- **Built on `main`:** Four allocation-free encoders (`rows/1` to `rows/4`, including compiled-program card abilities—never card text—and stable card keys); exact-integer `mlp/1`, flexible-width `mlp/2`, and attention (`attn/1`) architectures; bit-exact CPU-to-GPU verification tools; four-seat round-robin deck pools; native `.gxtrain.zst` zstd compression at rest (`PR #5496`, **`48×` corpus shrink**: `14.63 GB → 0.30 GB`); and three Commander stall/hang fixes including the deterministic barred-victim autopay fix (`PR #5510`, **`0` hangs across `640` live 4-top games**). Updated engine card coverage also cut 8-deck Pauper stand-ins from **`25.4% → 15.8%`** (`-37.7%`, `Rally` `5 → 2`) and expanded valid Commander precons to `109` (`88` train / `21` unseen eval).
- **Measured on side branches:** Our clean-room GPU Entity Graph Transformer (`experiments/entity-rl/`), bit-exact `rows/4` distillation + uncapped GNN VCal (`rows4-distill`), and a five-upgrade Commander `mlp/2` lift verified across 1,800 four-seat games.

<details>
<summary>Technical details: encoders, net contract, compression, and stall/autopay fixes on main, 7 rows</summary>

| Area | Built on `main` (`2267a990f`) | Key details |
|---|---|---|
| Encoders (`gx-encode`) | `rows/1`–`rows/4`, `SeatView::extra` | `rows/3` (`8 / 28 / 72 / 32`) carries IR `CardFacts`; `rows/4` adds 31-bit `card_key` |
| Models (`gx-infer`) | `uniform/1`, `mlp/1`, `mlp/2`, `attn/1` | `mlp/2` supports variable `emb`/`hid` widths and hashed `cards`/`opts` tables |
| Parity & export (`gx-train`) | `gxnet/2`, `GOLD` digests, `gxnet kit`, `eval-corpus` | `policy_shift_min(k)` prevents Q16 shift overflow for wide heads |
| Corpus tools (`gx-run`) | `--deck-pool`, `--deck-split`, `--deck-holdout` | Generates balanced 4-seat round-robin Commander training records |
| Compression at rest (`gx-log`, `gx-run`, `gx-train`) | `ZstdWriter`, transparent `.gxtrain.zst` (`#5496`) | `--jobs`-deterministic; shrinks corpora `48.3×` (`14.63 GB → 0.30 GB`); `.gxdistill.zst` `48–89×` |
| Stall & autopay fixes (`gx-view`, `gx-core`) | `MAX_SLOT_ABILITIES = 64`, `is_noop_mod_pt`, barred-victim autopay (`#5510`) | Eliminated `18/18` view stalls, `6/6` staging stalls, and `Gilded Goose`+Food infinite autopay (`seed=30041` hang → `1.19s`; `0/640` live hangs) |
| Deck coverage (`origin/main`) | Updated Pauper & Commander pools | Pauper stand-ins `25.4% → 15.8%` (`Rally 5 → 2`); Commander `109` valid precons (`88` train / `21` unseen eval, `5` zero-stand-in) |

</details>

### Measured plateaus: 1v1 Pauper (`gorge` vs. Entity GNN) and 4-player Commander

To set a concrete 1v1 yardstick, we ran our clean-room GPU Entity GNN to true plateau (`81,920` games) on the exact same 8-deck Pauper grid as `gorge/dirac`'s 1-hour-from-zero run (`scratch1h`, `82,125` games, up to 100-sim MCTS during training):

- **`gorge/dirac` `scratch1h` (`602k` params: `87.0%` hashed card table, `13.0%` trunk):** reached **`77.3% [69.4%, 83.7%]`** vs `hbot` at 100 sims (`i8`: `72.7%`, `i9`: `71.1%`, `i10`: `77.3%` in `48.6 min`).
- **Our Entity GNN PPO (zero MCTS in training, zero card hash table, `25.4%` stand-in cards in Gaussian's Pauper pool):** reached **`73.4% [65.2%, 80.3%]`** (`94W/33L/1C`, decided `74.0%`) at `65,536` games (`100 sims`, `c_puct=0.50` matching `gorge`)—beating `gorge` `i8` and `i9` in 20% fewer games—and **`71.1% [62.7%, 78.2%]`** at `81,920` games (`c_puct=1.25`, `+13.3 pp` over 0-sim at `10,720 leaves/s`), confirming a true plateau within overlapping 95% CIs of `gorge`.
- **Why the remaining `-3.9 to -6.2 pp` gap:** (1) 0-sim PPO self-play value calibration (`0.449` log-loss / `0.874` AUC vs `gorge`'s BCE early-stopped `0.352` / `0.916`); (2) `25.4%` stand-in cards (`122/480` slots; `Rally` with only 5 stand-ins caused over half our 0-sim losses); (3) multi-turn synergy decks (`Wildfire`, `Spy`) lag without search-in-the-loop targets; and (4) `c_puct=0.50` (`+4.7 pp`) plus decision caps (`-0.6 to -1.6 pp`).

In **4-player Commander** across `87` training precons and **`21` strictly unseen eval precons** (null win share = `25.0%`), the two model families plateau in very different places:

- **`main` `mlp/2` (`rows/4`, `545 KiB`, `3,999` iter-0 `search-tree-50` games, stall rate down `7.9×` to `0.475%`):** Default `--value outcome` memorizes the `4,096` card rows in under 1 epoch (unseen Brier `0.3269`), crashing blended-leaf search to `16.67%`. Switching to **`vcal` (`--value mix:0.25 --value-weight 0.15 --weight-decay 0.02`)** cures memorization completely (unseen Brier `0.1847–0.1866`, matching the 50-sim heuristic ceiling `0.1833`) and rescues blended-leaf search from **`16.67% → 30.56%`** (`+13.9 pp`). Value plateaus by `600–1,800` games, policy still climbs at `4,000` games (`79.2% → 80.8%`), and live 4-top search plateaus around **`~25–27%`** (`96/192` width adds zero OOS gain).
- **4-player Entity GNN (`2.41M` params, 4-seat cross-entropy value head, `0-sim` PPO):** Breaks decisively past `mlp/2`'s `~25–27%` ceiling **with zero search**. With capped games (`stage1/best.pt`, `2,560g`), it hit **`75.8%`** vs 3× `rnd`, **`41.4%`** (`43.0%` at `3,072g`) vs 3× `heur`, and **`20.3%`** vs 3× `hbot`. Simply lifting the decision cap (`max-decisions=8000`, unregularized `v2`) dropped cap rates from `35–43% → 0.29%`—removing accidental label smoothing so the value head memorized early-game training deck IDs (`10×` train→eval CatCE gap, `heur` WR crashing `41.4% → 25.8%`). Adding **VCal regularization (`v3`: `AdamW wd=0.01`, `vf_label_smooth=0.25`, `vf_coef=0.20`, `epochs=1`, `4,096g`)** kept `0.27%` caps (`0.00%` Stage 2), lifted unseen 128-game `rnd` WR to **`92.2%`** (`36.7%` vs 3× `heur`, `15.6%` vs 3× `hbot`), cut extreme teacher predictions **`9×`** (`63.7% → 7.1%`), and cut BinCE **`-56%`** (`1.531 → 0.666`).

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
| `stage2/best.pt` (capped, `lr=1e-4`) | 3,072 | `35–43%` | — | `72.7%` | **`43.0%`** | `15.6%` |
| `v2` uncapped unreg (`wd=0`, `ep=2`) | 4,096 | `0.29%` | `63.7%` / `1.531` *(overfit)* | — | `25.8%` | — |
| **`v3` uncapped VCal (`wd=0.01`, `ls=0.25`)** | **4,096** | **`0.27%`** | **`7.1%` / `0.666`** (`9×` fewer ext.) | **`92.2%`** | `36.7%` | `15.6%` |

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
| `Entity GNN` (`d=128, 4h`) | ~1.92M / ~0.58M `FeatureVocab` | `bf16` GPU | `0.00e+00` bf16 drift | **`73.4%`** (100s Pauper) / **`92.2%` rnd · `36.7–41.4%` heur** (0s Cmdr) |
| **Distilled `s_nocards`** (`cards=0`) | **147.5k / 0** (`166×` smaller) | **`147.9 KiB` `i8`** | **0-diff `kit` GOLD** | **`34.38%`** live Cmdr soft prior (`+7.0 pp`), **`AUC 0.735`** (`77.0%` blend Pauper) |
| **Distilled `s2`** (`rows/4` `4k/4k`) | **147.5k / `4k`+`4k` tables** | **`i8` (`gxnet/2`)** | **0-diff `kit` GOLD** | **`75.6%`** pure CPU Pauper (`+14.7 pp` > teacher), **`53.9%`** H2H vs heur |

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

1. **Train the GPU Entity GNN teacher:** Run clipped PPO on GPU (with VCal `AdamW wd=0.01` + `vf_label_smooth=0.25` for uncapped 4-seat pods) to build rich board intuition and continuous per-seat win-share estimates (`v_T`).
2. **Record paired soft targets:** Stream-compress compact student observations (`rows/2` or `rows/4`) into `.gxdistill.zst` (`48–89×`) alongside the teacher's full move-preference logits, continuous perceived win shares (`v_T`), and terminal outcomes (`z`).
3. **Distill with perceived win-rate targets:** Train a `41–151 KiB` (`cards=0`) or `rows/4`-table exact-integer student with Hinton policy KL (`T = 2.0`) plus continuous `v_T` / `z` value loss (the same perceived-win-rate insight as Oracle's *Lessons From AlphaZero Part 4*).
4. **Verify bit-exact parity and deploy:** Confirm 0-diff `gxnet kit` gold parity (`7/7` `rows/4` tests exact) and drop the `i8` student directly into CPU `gx-search` with zero heap allocation.

### What live distillation proved (Pauper `rows/4` breakthrough + Commander bottleneck)

- **Fixed-pool 1v1 Pauper (`15.8%` stand-ins) + `rows/4` card/option tables beats both its GPU teacher and heuristic search on CPU:** On the earlier `25.4%`-stand-in engine, a `151 KiB` `cards=0` student (`pauper-mlp2-pure-vt.gxn`, `166×` smaller than its 25 MB teacher) already hit **`77.0%`** blended (`w=32`, `92k leaves/s`) and **`72.3%`** pure neural value (`normalise=direct`, `129k leaves/s` — `12×` faster than GPU GNN). After engine card coverage cut Pauper stand-ins to **`15.8%`** (`Rally 5 → 2`), the stale GPU teacher (`stage2-65k.pt`) slipped to `60.9%` (`100-sim`), whereas distilling into `rows/4` with hashed card and option tables (**`s2`: `cards=4096, opts=4096, table-wd=0.02`**) cut holdout policy KL **`-44.6%`** (`0.1043 → 0.0578`, `pol_top1` `93.6% → 96.0%`), lifted live `0-sim` play `+6.3 pp` (`52.2%` on 256g, matching the GPU GNN's `53.1%` at `223×` CPU speed), lifted 256-game **pure neural CPU search vs `hbot` to `75.6%`** (**`+14.7 pp`** over its own 100-sim GPU teacher), and won **256-game direct H2H against heuristic `search-tree-100` at `53.9%`** (`136W/116L/4C`, winning 7/8 decks; **`58.0%`** ex-Spy, with `blend w=32` ahead of `pure_direct` `47.7%` by `+6.2 pp` H2H).
- **Perceived win rate (`v_T`) beats pure outcome (`z`), while shallow VL-batched `MCTS-24` hurts distillation:** Pure `z` overfit (`Brier 0.2184`, `AUC 0.8189`), widened `i8` quantization drift `6×`, and dropped live pure-`net:value` search to `56.6%`, whereas `v_T` cut Brier to `0.1438` and pushed float↔`i8` argmax parity to **`99.2%`** (with `normalise=direct` unlocking `+6.7 to +7.4 pp` on pure neural value). Trying to enrich Pauper targets with shallow VL-batched `MCTS-24` (`--sims 24 --vl-batch 8 --worlds 4`, only 3 waves across 4 worlds) degraded teacher value from **`Brier 0.1513 / AUC 0.8625`** (`0-sim` `V_raw`) down to **`Brier 0.1956 / AUC 0.7611`** (`root_q`) and produced `45.1%` noisy 1-hot `pi` targets (`-8.2 pp` on 128g `pure_direct`). MCTS distillation requires deeper trees (`sims >= 64–100`, `vl_batch <= 4`).
- **Fixed-pool card tables vs. unseen-deck Commander generalization (the `s_nocards` bottleneck):** Card/option tables shine on fixed-pool 1v1 Pauper, where every eval card appears in training. On **21 strictly unseen Commander precons**, `rows/4` card tables (`s_cards4k`, `s_cards4k_opts4k`) re-memorized training-deck card IDs (`Brier 0.1876 / 0.1834`, `AUC 0.641 / 0.660`), while omitting card tables (**`s_nocards.gxn`, `147.9 KiB`, `cards=0`**) acted as a structural bottleneck that **beat its own 2.41M uncapped `v3` GPU teacher**: unseen **`Brier 0.1629`** (beating uniform `0.1875` and teacher `0.2231`), **`BinCE 0.4949`**, **`AUC 0.735`** (`+0.128` over teacher; early `0.599` / mid `0.739` / late `0.841`), **`ECE 0.035`**, **`Top-1 45.2%`**, and **`pol_top1 93.05%`**.
- **640-game live 4-top Commander search (`0` hangs) proves shallow 3-ply tactical gradient—not calibration—blocks static win-prob leaves:** Deployed as a soft neural prior (`prior=net;prior_temp=2;prior_mix=0.15`) over the heuristic leaf, `s_nocards.gxn` hit **`34.38% [27.11%, 41.64%]`** (**`+7.0 pp`** over heuristic `27.40%`, mean place `2.347`). Yet **pure neural value leaves (`normalise=direct`) still lost (`15.1%` vs `heur 61.4%`)** even with textbook calibration (`ECE 0.035`, `AUC 0.735`)—proving that in shallow 50-sim `max-n` search (median depth `3`), a smooth win-probability leaf lacks the local tactical gradient needed to punish 1–2 ply blunders.
- **Clear next lever past `80%` on CPU Pauper:** Retrain the 1v1 Pauper GNN teacher fresh on the `15.8%`-stand-in engine (recovering the `-12.5 pp` card-semantics shift on `stage2-65k.pt`), then distill its `0-sim` `V_raw` + logits into a `rows/4` `4096/4096` `i8` student.

<details>
<summary>Full numbers: live Pauper (25.4% &amp; 15.8% stand-ins), uncapped Commander VCal distillation, and Optimization Passes #1 &amp; #2</summary>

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

*(Note: `torch.compile(dynamic=True)` was benchmarked and rejected in Pass #1 due to a 58s warmup and 3.1× dynamic-shape recompilation stall; hand-written Triton 3.6 CSR kernels eliminated the ~7 ms Python launch floor with zero warmup stall and bit-exact `0.00e+00` bf16 chunk parity.)*

</details>

## Sources

<details>
<summary>Engineering notes: code, commits, and design documents, 8 rows</summary>

| Component | Location / Commit | Notes |
|---|---|---|
| Search evaluator, `NET_UNIT`, `direct` | [`crates/gx-search/src/eval.rs`](../../crates/gx-search/src/eval.rs) | `NET_UNIT = 65_536`; `direct` normaliser |
| `rows/3`, `rows/4`, `SeatView::extra` | [`crates/gx-encode/src/rows.rs`](../../crates/gx-encode/src/rows.rs) | `00cbe30f3` (`#5335`), `22-encoders.md` |
| Exact `mlp/1`, `mlp/2`, `attn/1`, `kit` | [`crates/gx-infer/src/mlp.rs`](../../crates/gx-infer/src/mlp.rs) | `gxnet/2` contract and `GOLD` digests |
| QAT, `policy_shift_min`, `eval-corpus` | [`crates/gx-train/src/quant.rs`](../../crates/gx-train/src/quant.rs) | `ec6326839` (`#5331`), `eval_corpus.rs` |
| Native `.gxtrain.zst` compression at rest | [`crates/gx-log/src/train/zst.rs`](../../crates/gx-log/src/train/zst.rs) | `cc059d41a` (`#5496`), `48.3×` shrink |
| Barred-victim autopay fix (Commander hangs) | [`crates/gx-core/src/control/activate/chosen.rs`](../../crates/gx-core/src/control/activate/chosen.rs) | `8ef3040e0` (`#5510`), `0/640` live hangs |
| Round-robin `--deck-pool` and stall fixes | [`crates/gx-run/src/pair/pool.rs`](../../crates/gx-run/src/pair/pool.rs) | `4404ad8a7` (`#5334`), `87f0f18d2` (`#5339`) |
| Side branches & open hypothesis ledger | [The search bot and its nets](../search-bot.md) | Route A (`mlp-v2-cmdr`), Route B (`entity-rl`, `rows4-distill`) |

</details>

---

*Series index: [All articles](README.md) · Previous: [Cheaper decisions, same games, part 3](30-cheaper-decisions-3.md) · Current status: [The search bot and its nets](../search-bot.md).*
