# Five Generations, Twenty-Five Ablations, and One Card-Blind Policy Head: What Actually Moves the Needle in 4-Player Commander Search

**Executive verdict first:** Across **1,280 self-play games (2,347,020 searched decisions)**, **20+ controlled unseen-seed ablations**, and our first **`sims=1600` deep-search runs**, we proved two things cleanly and isolated one critical bottleneck:

1. **Our value head works, and search depth works.** Stripping out the learned policy prior and running value-only PUCT (`prior=uniform`, `w=16`) immediately wins **31.50%** `[26.3, 36.7]` (**2.338** avg place `[2.235, 2.440]`) at an equal **20 simulations/move** against our tuned search baseline (**+6.50 percentage points** over the 25% four-player null). Evaluated strictly out-of-sample on unseen seeds, the pure `v4` network already predicts the eventual table winner **50.9%** of the time (random = **25.0%**) and the strongest opponent **60.7%** of the time (random = **33.3%**) in turns `T13+`. Going deeper (`sims=1600` value-only, `a1-s1600-plain-16`) pushes win share to **43.75%** `[31.5, 56.0]` and average placement to **1.875** `[1.559, 2.191]`.
2. **A card-blind policy prior is actively masking those gains—and blind multi-round `mlp/1` + `rows/2` iteration will not fix it.** Because the `rows/2` feature encoder reduces objects to generic stats without card identity or functional spell tags, the policy head cannot tell apart spells with similar types and mana values. Using `prior=net` in PUCT misdirects the search and erases roughly **5 percentage points** of win share (`26.67%` vs `31.50%`). Meanwhile, our systems upgrades cut `gx-train` peak RAM **7.8×** (`20.94 GB → 2.67 GB`), pushed single-core eval speedup to **~1.41×**, and added **snapshot-resume MCTS (`node_cache=256`, `tt=true`)** to cut `sims=1600` replay overhead by **52.8%** (**1.51×** single-core search speedup).

---

## 1. Why 4-Player Commander Breaks Naive AlphaZero Assumptions

In two-player chess or Go, the math of self-play search is unforgivingly clean: win probability sums to `1.0`, every move alternates between two known adversaries, and both players see the entire board.

Four-player Magic: The Gathering Commander violates all three conveniences at once:

- **Four-seat parity is 25% win share and 2.500 average placement.** A bot finishing 1st, 2nd, 3rd, and 4th equally often sits at `0.250` win share and `2.500` placement. Because wins are a rare binary spike (`1` of `4` seats) while placement grades all four finishes (`1..4`), **average placement often reveals monotonic signal well before a 200-game win-share confidence interval clears 25%**.
- **Hidden information + high-branching priority windows.** Each seat holds hidden cards in hand and shuffled libraries (handled during search by determinizing `worlds` plausible hidden deals). Worse, Magic's priority system generates huge shallow branching: passing priority, sequencing land drops, tapping mana, and choosing targets can easily burn a 20-simulation search before you even survive one rotation around the table.
- **Coalition noise and the "weak opponent" chicken-and-egg trap.** In multiplayer tables, a bot that merely avoids blunders crushes weak opponents (`v5` beats the heuristic-only `hbot` at **41.00%**, and beats un-pruned `tree20` at **32.00%**). Once you test against a properly pruned search baseline—**`base = search-tree-20[skip_pass=true; land_first=true]`**, which skips forced-no-op priority passes and prioritizes land drops—superficial gains vanish. Any real net or tree improvement has to beat a disciplined tactical searcher on unseen shuffles.

![4-Player Commander progression ladder with 95% confidence intervals](./01-evolution-ladder.svg)

---

## 2. The 5-Round Self-Play Loop (`v1 → v5`) & The Immediate Plateau

We started by asking the baseline AlphaZero question: *if we run iterative self-play on symmetric 4-seat tables using a compact quantized network, does each generation climb?*

### Setup
- **Compute & games:** 5 self-play rounds (`iter0` through `iter4`) on `5.187.38.38` (Ryzen 9 9950X), **256 symmetric 4-seat games per round** (**1,280 games**, **2,347,020 searched decisions** total) using `search-tree-20[skip_pass=true; land_first=true]`.
- **Network & trainer (`gx-train`):** `mlp/1` encoded into a **41,216-byte `int8` quantized `gxnet/2`** binary, trained with `--value mix:0.5` (blending `50%` terminal game placement/outcome and `50%` MCTS root value), cosine LR decay, and `1e-4` weight decay. Round `v1` trained 10 epochs from scratch on `iter0`; `v2..v5` warm-started for 8 epochs from the preceding weights via quantization-aware training (QAT).

| Round | Generator | Seeds | Samples | Dec / Game | Output Net | Held Val Loss | Held Pol Loss | Unif Pol Entropy | Search Top-1 Match | Int-Net Argmax Parity |
|---|---|---:|---:|---:|---|---:|---:|---:|---:|---:|
| `iter0` | Heuristic `base` | `1..64` | 440,992 | 1,722 | `v1` (10 ep) | 0.7187 *(vs 1.3863 unif)* | 0.6971 | 1.6703 nats | 898 / 1,000 | 1,000 / 1,000 |
| `iter1` | `v1` | `65..128` | 447,620 | 1,749 | `v2` (8 ep, warm) | 0.7667 | 0.6848 | — | 888 / 1,000 | 1,000 / 1,000 |
| `iter2` | `v2` | `129..192` | 470,920 | 1,840 | `v3` (8 ep, warm) | 0.8288 | 0.5912 | — | 909 / 1,000 | 1,000 / 1,000 |
| `iter3` | `v3` | `193..256` | 488,096 | 1,907 | `v4` (8 ep, warm) | 0.8113 | 0.6403 | — | 901 / 1,000 | 1,000 / 1,000 |
| `iter4` | `v4` | `257..320` | 499,392 | 1,951 | `v5` (8 ep, warm) | 0.7495 | 0.6762 | 1.7365 nats | 855 / 1,000 | 1,000 / 1,000 |

Every exported `gxnet/2` model passed `gxnet kit` with **1,000 / 1,000 exact argmax parity** between the float trainer and the `int8` integer runtime. Notably, games organically lengthened and diversified across generations: decisions per game rose **+13.3%** (`1,722 → 1,951`) and uniform policy entropy crept up (`1.6703 → 1.7365` nats).

### What Happened on Unseen-Seed Evaluation (`seeds 1001..1075`)
When we pitted the calibrated arm (`net:value` weight `w=16`, `prior=net`, `prior_temp=3.0`, `prior_mix=0.20`) against baselines and earlier versions on 300 unseen games per rung:

- **Against weak baselines, `v5` looks dominant:** `v5 vs hbot` (200g) hits **0.4100** `[0.351, 0.469]` win share and **2.175** `[2.052, 2.298]` place; `v5 vs tree20` (300g, without `skip_pass`/`land_first`) hits **0.3200** `[0.276, 0.364]` win share and **2.428** `[2.338, 2.519]` place.
- **Against `base`, strength flatlines immediately after `v1–v2`:**
  - `v1 vs base`: **0.2567** `[0.216, 0.297]`, place `2.482`
  - `v2 vs base`: **0.2667** `[0.226, 0.308]`, place `2.435`
  - `v3 vs base`: **0.2567** `[0.213, 0.300]`, place `2.477`
  - `v4 vs base`: **0.2600** `[0.220, 0.300]`, place `2.457`
  - `v5 vs base`: **0.2667** `[0.227, 0.307]`, place `2.422` `[2.339, 2.504]`
- **Head-to-head confirms the plateau:** `v5 vs v1` finishes at **0.2567** `[0.213, 0.300]` (`2.487` place), and `v5 vs v3` finishes at **0.2367** `[0.192, 0.281]` (`2.543` place).

**The hypothesis this sparked:** Why did a net whose held-out value loss dropped to `0.71–0.75` (far below the `1.3863` four-player uniform baseline) and whose games grew richer fail to climb past `~26.7%` vs `base`? Either the `v5` value head wasn't trusted enough in search, the policy head was hurting search, the training target was noisy, or `sims=20` was simply too shallow to use the signal. So we systematically isolated every knob on `v5` (`seeds 1001..1050`, 200 games per arm vs `base`).

---

## 3. Systematic Ablations on `v5`: Finding the Hidden Saboteur

### A. Value Weight Sweep: Does the Value Head Actually Help?
Keeping the default policy prior (`prior=net, T=3.0, m=0.20`), we swept the net value weight `w` from `0` (prior only, heuristic leaf values only) up to `32`:

| Arm (`vs base`) | Games | Win Share [95% CI] | Avg Place [95% CI] | Interpretation |
|---|---:|---|---|---|
| `w = 0` *(prior only, no net value)* | 200 | **0.1900** `[0.140, 0.240]` | **2.618** `[2.515, 2.721]` | **Statistically significantly WORSE than null!** |
| `w = 8` | 200 | `0.2600` `[0.212, 0.308]` | `2.493` | Neutralizes policy harm |
| `w = 16` *(default)* | 300 | `0.2667` `[0.227, 0.307]` | `2.422` `[2.339, 2.504]` | Slight edge |
| `w = 24` | 200 | `0.2650` `[0.218, 0.312]` | `2.420` | Placement keeps improving |
| `w = 32` | 200 | `0.2600` `[0.212, 0.308]` | **2.375** `[2.261, 2.489]` | **Statistically significantly better place than 2.50!** |

Two numbers jumped off the page:
1. Average placement improved **strictly monotonically** (`2.618 → 2.493 → 2.422 → 2.420 → 2.375`) as we leaned harder on the net's value head.
2. With `w = 0`—meaning **the policy prior ran alone without the value head**—win share cratered to **19.00%** (`[0.140, 0.240]`)! That pointed straight at the prime suspect: the policy head wasn't just unhelpful; it was actively steering search into worse moves.

### B. Prior Ablation (The Breakthrough): Drop the Card-Blind Policy Prior
We tested weakening and then completely removing the policy prior (`w = 16`, `seeds 1001..1050`, 200g vs `base`):

| Prior Arm | Setting | Win Share [95% CI] | Avg Place [95% CI] |
|---|---|---|---|
| `knob-t40-m25-200` | `prior=net, T=4.0, m=0.25` | `0.2300` `[0.176, 0.284]` | `2.548` |
| `knob-uncal-200` | `prior=net, T=1.0, m=0.0` | `0.2850` `[0.235, 0.336]` | `2.445` |
| `knob-t20-m15-200` | `prior=net, T=2.0, m=0.15` | `0.3000` `[0.250, 0.351]` | `2.390` `[2.281, 2.499]` |
| **`knob-valonly-200`** | **`prior=uniform` (NO policy prior)** | **0.3150** `[0.263, 0.367]` | **2.338** `[2.235, 2.440]` |

**Dropping the policy head completely unlocked an immediate, statistically significant victory over `base` at equal 20 simulations: 31.50% win share (+6.50 pp over 25% null) and 2.338 avg placement (−0.163 places)!**

Why does a network that learns a good board evaluator simultaneously produce a harmful move prior? Look directly at what the **`rows/2`** encoder actually feeds into `mlp/1`:

- **Why the value head succeeds:** `rows/2` encodes all four seats' life totals, poison, hand counts, library/graveyard sizes, available mana, commander damage, attackers, and every visible permanent's coarse zone, controller, types, power/toughness, damage, counters, colours, and 12 basic keyword bits. That is plenty of signal to estimate who currently holds the board and resource advantage.
- **Why the policy head is card-blind:** Each candidate option row encodes only 10 coarse action-class buckets (cast, activate, attack, block, pass, etc.), prompt type, `a.value`, and the object embeddings of its subject/target/attacker—where **those object embeddings contain zero card identity, zero Oracle rules text, and zero functional tags** (ramp vs removal vs card draw vs board wipe). If your hand holds two 3-mana instants or the stack offers two targets with similar stats, the policy head literally cannot distinguish *what the card's text does*. Inside a tiny 20-sim PUCT budget, trusting a card-blind prior locks early visits onto blind guesses and wastes ~5 percentage points of the value head's real edge.

### C. Trainer Target & Replay-Window Ablations
Next we tested whether the plateau came from training targets, warm-start drift, or single-round sample narrowness (`200g` vs `base`, calibrated `prior=net` unless noted):

- **`v5-root` (`--value root`, pure search-root bootstrapping without terminal game outcomes):** collapses significantly to **0.2150** `[0.173, 0.257]` win share and **2.590** `[2.505, 2.675]` avg place. Bootstrapping off noisy 20-sim search values without game-outcome anchoring drifts away from truth.
- **`v5-mix25` (`--value mix:0.25`, heavier weight on game outcome):** **0.2800** `[0.223, 0.337]`, place `2.455`.
- **`v5-fresh` (trained fresh on `iter4` only, no warm-start):** **0.2600** `[0.214, 0.306]`, place `2.443`.
- **`v5-win4` (4-round replay window `iter1..iter4`, 1,906,028 samples across 1,024 games):** **0.2800** `[0.230, 0.330]`, place `2.435`—made possible on a single machine by our memory streaming rewrite (trained in `5m 40s` at `11.06 GB` RSS).
- **`knob-sims40-200` (`v5` at `sims=40` vs `base` at `sims=40`):** **0.2450** `[0.192, 0.298]`, place `2.408`—scaling both sides to 40 sims with the card-blind prior still enabled does not separate them cleanly.

### D. 4-Player Search-Tree Flavors: Max-n vs SP-MCTS vs Focus-Leader TP-MCTS
In 4-player games, you also have a choice about how the search tree models the *other three* seats between your turns (`200g` vs `base` on calibrated `v5`):

| Tree Flavor | What the Tree Assumes About Opponents | Win Share [95% CI] | Avg Place [95% CI] |
|---|---|---:|---:|
| **4-player max-n** (`v5-vs-base-300`, 300g) | Every seat maximizes its own 4-way share vector | `0.2667` `[0.227, 0.307]` | `2.422` `[2.339, 2.504]` |
| **SP-MCTS** (`opponent_nodes=false`) | Opponents don't branch in-tree (single-player lookahead) | `0.2550` | **2.345** `[2.199, 2.491]` |
| **`opponent_limit=2`** | Only branch the top 2 opponent threats | `0.2600` | `2.440` |
| **Paranoid TP-MCTS** (`max_n=false`, all 3 opps) | All 3 opponents form one coalition minimizing our share | `0.2650` | `2.430` |
| **1-opp focus-leader max-n** (`opponent_focus=leader`) | Model only the table leader as active, using max-n backup | `0.2700` | `2.398` |
| **1-opp paranoid TP-MCTS** (`opponent_focus=leader; max_n=false`) | Inspired by Weil et al. (*arXiv:2305.13206*): treat only the table leader as active, minimizing our score | **0.2750** `[0.222, 0.328]` | **2.350** `[2.232, 2.468]` |

Notice the crisp pattern: branching all 3 opponents' hidden choices at shallow budgets spreads visits too thin across irrelevant seats (`max-n` and `all-3 paranoid`). Collapsing adversarial modeling onto the **single table leader** (`1-opp paranoid TP-MCTS`) gives the highest win share (**0.2750**) and a statistically significant placement win (**2.350** `< 2.50`) among all tree flavors.

---

## 4. Out-of-Sample Reality Check: How Well Does the Value Head Read the Table?

Before betting on deeper search, we audited `v4.gxn` strictly out-of-sample on `iter4` (`seeds 257..320`, 256 games, **499,392 decisions**)—games `v4` never trained on—measuring both **all-4 winner argmax accuracy**, **3-opponent leader accuracy** (which opponent will place best/win among the three adversaries), and **4-player Brier score** (uniform random baseline = `0.750`, lower is better):

![Out-of-sample value accuracy by turn bucket and systems engineering wins](./02-value-and-systems.svg)

| Turn Bucket | Search Root (All-4 Winner) | Pure `v4` Net (All-4 Winner) | Search Root (Opp-Leader) | Pure `v4` Net (Opp-Leader) | Pure `v4` Brier *(unif = 0.750)* |
|---|---:|---:|---:|---:|---:|
| *Random baseline* | *25.0%* | *25.0%* | *33.3%* | *33.3%* | *0.750* |
| `T1–4` | 34.0% | 39.0% | 44.9% | 54.6% | 0.758 |
| `T5–8` | 33.8% | 31.3% | 46.8% | 46.4% | 0.761 |
| `T9–12` | 31.5% | 36.7% | 46.2% | 48.9% | 0.752 |
| **`T13+` *(92% of decisions)*** | **53.0%** | **50.9%** | **64.1%** *(53.2% w/ 3 live opps)* | **60.7%** *(48.1% w/ 3 live opps)* | **0.611** *(`p(winner)=0.443`)* |
| **`ALL`** | **51.4%** | **49.6%** | **62.5%** | **59.8%** *(48.2% w/ 3 live opps)* | **0.623** *(`p(winner)=0.431`)* |

Two critical insights came from this audit:
1. **The value signal is completely real where games are decided.** In `T1–12`, variance from unseen library draws keeps Brier near `0.75–0.76`. In `T13+`—which holds **92%** of all game decisions—pure `v4` gets the winner right **50.9%** of the time (more than double random!) and identifies the leading opponent **60.7%** of the time (dropping Brier to **0.611**). Even filtering strictly to board states where all 3 opponents are still alive, pure `v4` stays at **48.1%** (`T13+`) and **48.2%** (`ALL`) opponent-leader accuracy, while search root hits **53.2%**.
2. **A subtle validation-leak bug we caught:** `gx-train`'s internal `held_out(seed, rotation, 0.1)` hashed `(seed, rotation)` instead of `seed` alone. Because every seed runs 4 seat rotations of the same deck deal/shuffle, holding out 10% by `(seed, rotation)` leaked the other 3 rotations of that same shuffle into training! That didn't fool our unseen-seed `pair` ladder (`1001..1075`) or this cross-iteration `v4`-on-`iter4` (`257..320`) test, both of which are 100% seed-disjoint—confirming the value head genuinely generalizes—but fixing `held_out` to hash `seed` only is mandatory before trusting internal validation curves across rounds.

---

## 5. Systems Breakthroughs That Unblocked Multi-Round Windows & Faster Search

Two engineering bottlenecks stood between us and larger experiments: training memory (`OOM` at 2 rounds) and single-core evaluation/replay overhead. Both fell with **bit-exact numerical parity**:

- **Fused direct `SeatView → Mlp` evaluation (`0c8cb34ef`):** Previously, live search materialized an intermediate `i32` buffer via `Rows2::encode` and recomputed game/board features per seat. Fusing evaluation directly from `SeatView` and hoisting shared game/board terms out of the 4-seat loop cut an extra **−7.1%** of single-core `USER` CPU time (**~1.41×** cumulative single-core speedup) with **0-byte bit-exact JSON parity**.
- **Compact `u7` inputs + frame-by-frame `.gxtrain` streaming (`31e43e4aa`, `4377504b4`, `4fa811864`):** `gx-train` used to load full `Vec<Game>` trees and `f32` `Input` tensors into memory at once—spiking to **20.94 GB RSS** on `iter4` alone (499,392 samples) and OOM-ing on a 2-round window. Replacing `f32` inputs with `u7` bytes + an L1 lookup table and adding `gx_log::train::stream_games` to decode one game frame at a time slashed peak `iter4` RSS from **20.94 GB → 2.67 GB (a 7.8× drop)** with **100% bit-exact weight digests**, immediately unlocking the 4-round `1,906,028`-sample `v5-win4` replay window (`11.06 GB` RSS, `5m 40s` runtime).

---

## 6. Going Deep: `sims = 1,600` & Snapshot-Resume MCTS

Once `knob-valonly-200` proved the value head works when freed from `rows/2`'s blind prior, the obvious next question was **horizon depth**: *how far into a 4-player table cycle does `sims=20` actually see, and what happens at `sims=1,600`?*

![Shallow vs deep search comparison, replay trimming, and multi-generation roadmap](./03-tree-and-verdict.svg)

We ran 16-game unseen-seed matches (`seeds 1001..1004`) comparing `v5` value-only (`prior=uniform`) at **`sims=1600`** against `base` (`sims=20`):

| Metric (`sims=1600` valonly vs `base` @ `20`) | `sims=20` *(ref)* | `a1-s1600-plain-16` *(untrimmed)* | `a2-s1600-resume-16` *(`worlds=4; node_cache=256; tt=true`)* | Delta (`a2` vs `a1`) |
|---|---:|---:|---:|---:|
| **Win share `[95% CI]`** | `0.3150` *(valonly @ 20s)* | **0.4375** `[0.315, 0.560]` | **0.3750** `[0.234, 0.517]` | Still strong (`n=16`) |
| **Avg placement `[95% CI]`** | `2.338` *(valonly @ 20s)* | **1.875** `[1.559, 2.191]` | **2.250** `[2.050, 2.450]` | Both sig. `< 2.50` |
| **Tree depth (`median / p90`)** | `2 / 4` | `9 / 17` (**4.5×** deeper) | **`10 / 19`** (**5×** deeper) | **+1 / +2** |
| **Sims reaching seat's next turn** | `4.0%` | `11.4%` *(of 9.18M sims)* | **`13.6%`** | **+2.2 pp** |
| **User CPU (`CPU-s` / 16g)** | — | `1,858.3 CPU-s` *(116.1/game)* | **`1,231.1 CPU-s`** | **−33.8% (1.51× faster)** |
| **Wall clock** | — | `570.4 s` | **`441.5 s`** | **−22.6%** |
| **Walked decisions / search** | — | `3,537.9` | **`2,415.1`** | **−31.7%** |
| **Replayed from root / search** | — | `2,220.0` (**62.7%** of work!) | **`1,047.3`** | **−52.8%!** |
| **Edges resumed / search** | — | `0` | **`1,264.4`** *(59.9 snaps, 219.3 restores)* | Eliminates root replay |
| **Transposition Table (`TT`) hits** | — | `0%` | **`7.3%`** *(590,944 / 8,130,992)* | Catches DAG repeats |
| **Peak RSS** | — | `178 MB` | `602 MB` | `+424 MB` for snapshots |

### What `a1` and `a2` Proved Together
1. **Horizon depth transforms play quality.** At `sims=20`, median lookahead depth is **2** (`p90 = 4`), and **only 4.0%** of simulations even make it around the 4-seat table back to your next turn. At `sims=1600`, median depth jumps **4.5×–5×** (`9–10` median / `17–19` p90), **11.4%–13.6%** of simulations reach your next turn, and `v5` crushes `base` at **43.75% win share / 1.875 avg place** (`a1`).
2. **Naive deep search burns 62.7% of its CPU replaying history.** In `a1-s1600-plain-16`, out of `3,537.9` walked decisions per search, **`2,220.0` (62.7%)** were pure deterministic replay from the root just to reach the frontier node—plus **`4.40` settle decisions per leaf**.
3. **Snapshot-resume fixes the replay tax and reaches deeper.** Enabling `node_cache=256`, `tt=true`, and `worlds=4` in `a2-s1600-resume-16` saved `59.9` state snapshots and performed `219.3` restores per search, resuming **`1,264.4` edges directly** instead of replaying from root. That slashed replayed decisions by **52.8%** (`2,220.0 → 1,047.3`), cut single-core CPU by **33.8%** (`1,858.3 → 1,231.1 CPU-s`, a **1.51×** speedup), caught **7.3%** transposition-table hits, and actually pushed search deeper (`10 med / 19 p90`, **13.6%** reaching next turn).

The follow-up node-trimming runs (`a3-s1600-trim-stack-16` and `a4-s1600-trim-nosettle-16`) and the 100-game scaling ladder (`b1`–`b5`) have since completed and are documented in full in [MCTS Matrix & Deep-Search Scaling](./mcts-matrix.md): the full trimming stack cut `sims=1600` single-core CPU by **2.58×** (`1,858.3 → 720.1 CPU-s`), `v5` scaled monotonically from **37.0% (`sims=100`) → 39.0% (`400`) → 43.0% (`1600`)** vs `3× base@20` (**62.0%** vs `3× hbot`, **31.0%** at equal `sims=1600` vs `3× heur@1600`), and switching to true 4-player **`max_n=true` + `prior=uniform`** at just `sims=200` reached **45.0%** (`2.120` avg place) at **5.3× less CPU** than `leader@1600`.

---

## 7. Honest Verdict: Should We Keep Running `1,600`-Sim Generations?

> *"If we keep doing 1,600-sim tuned runs over multiple generations, are we seeing movement in the net that says keep going?"*

Here is the direct, unvarnished engineering answer:

### 1. With the current `mlp/1` + card-blind `rows/2` encoder alone: **NO.**
Do **not** blindly run 50–100 generations of self-play on `rows/2`. Our `v1 → v5` ladder already ran 1,280 games / 2.35M decisions and proved that a 41 KB `int8` network over card-blind features saturates by iteration `1–2` (`25.67% → 26.67%` vs `base`), and its policy head *degrades* search by roughly `5 pp` whenever `prior=net` is turned on. Simply feeding it more iterations on the same blind feature layout will only re-fit the same representation ceiling.

### 2. **YES to 1–2 distilled rounds from trimmed `sims=1600` self-play** (as an immediate bridge).
`sims=1600` games are qualitatively cleaner training data (`43.75%` win share, `1.875` avg place, `11.4%–13.6%` full-turn horizon lookahead vs `4.0%` at `sims=20`). Running **1 to 2 rounds** of trimmed `sims=1600` self-play (`prior=uniform`, `node_cache=256`, `opponent_focus=leader; max_n=false`), training a **value-focused** net (after fixing `held_out` to split strictly by `seed`, not `(seed, rotation)`), is worth doing once to see how much sharper value estimates get when trained on deep-lookahead targets instead of noisy 20-sim games.

### 3. Where the **Real Multi-Generation Edge** Lives Next (Ranked)

1. **Card-aware option & hand encoding (`rows/3`) — Priority #1:**
   This is the single biggest bottleneck in the project. Today, `rows/2` tells the net a spell's colour, mana value, and coarse types, leaving the policy head blind to *what the card actually does*. Exposing functional tags or learned card embeddings (mana cost breakdown, card type/role, power/toughness, removal/ramp/draw/board-wipe/tutor signals) to option and hand rows will flip the policy head from a **−5 pp liability** into a genuine AlphaZero-style search multiplier—letting MCTS prune branches meaningfully and climb across generations.
2. **Value-only (`prior=uniform`) + stronger opponent baseline (`sims=1600` trimmed / 1-opp paranoid TP-MCTS):**
   Breaks the "weak opponent" ceiling cleanly, giving training targets generated against a table leader that actually models multi-turn responses.
3. **Scaling network capacity + seed-disjoint multi-round windows:**
   Once `rows/3` supplies real card-level signal for the net to exploit, scaling beyond `41 KB` `mlp/1` over 4-round replay windows (`1.91M` samples) is now effortless on a single box (`11.06 GB` peak RSS via `u7` streaming) without changing the hardware budget.

---

## 8. Follow-up Results & Companion Reports

Subsequent ablations and offline architecture benchmarks validated each pillar of the roadmap above:

- **[Track 2 Results: `rows/3` + `CardFacts` + `attn/1` (`Perceiver/ISAB`) & Live 100-Game Evals](./track2-perceiver-results.md)** — End-to-end Rust implementation of `rows/3` + 16 compiled-IR `CardFacts` bits, exact `i8` SIMD `attn/1` (`Perceiver/ISAB`, `37.4k` params, `40.0 KB` `.gxn`), streaming `M4` trainer (`~40 GB → ~2.5 GB` RSS at `stride=1`), Blackwell GPU sweeps (`S0-cf-reg`: `brier_all 0.5668`, `brier_t1_12 0.7277`, `pol_xe 0.6748`), and five 100-game live `max_n=true` evals delivering our **first positive `prior=net` lift (+6.0 pp: `36.0% → 42.0%` vs `3× base@20`)**, **head-to-head parity (`26.0%`, place `2.490`) vs `3× v5.gxn` (`e1c`)**, and **`79.0%` vs `3× heuristic`**.
- **[MCTS Matrix & Deep-Search Scaling (`a1`–`a4`, `b1`–`b5`, `e1a`–`e3c`)](./mcts-matrix.md)** — Completed `sims=1600` node-trimming (**2.58×** CPU speedup) and 100-game scaling ladder (**43.0%** vs `base@20`, **62.0%** vs `hbot`, **31.0%** vs `heur@1600`), plus the `sims=200` `<TYPE>-MCTS` matrix proving true 4-player **`max_n=true` + `prior=uniform`** hits **45.0%** (`[37.0%, 53.0%]`) at **5.3× less CPU** than `leader@1600`, `leaf_settle=stack` is mandatory (`−7.0 pp` without it), and `worlds=4` is the CPU/strength sweet spot.
- **[Offline Net & Architecture Benchmarks (`M0`–`M4`, 18 Models)](./offline-net-architectures.md)** — Strictly seed-disjoint (`iter0..iter3` train → `iter4` OOS eval) benchmark of `rows/2` vs `rows/3`, `mlp/1`, `mlp/2`, `Perceiver/ISAB`, and zero-self-play auxiliary heads + regularization. Diagnosed the 1,024-game value-memorization bottleneck and promoted two `~42k–49k`-param winners: **`M4e` (`mlp/1` + `rows/3` + aux + mix, `~9 µs` `i8`)** (`Brier ALL 0.5401`, `T1–12 0.7335`, `Winner Top-1 57.0%`) and **`M4b` (`Perceiver K=4, d=32` + `rows/3` + aux + mix, `~15 µs` `i8`)** (best early-game **`T1–12` Brier `0.7122`** and zero value drift across epochs).
- **[Architecture & `rows/3` Design](./arch-and-rows3-design.md)** — Line-by-line audit of `rows/2` bottlenecks, compiled-IR `CardFacts` effect-bit specification (`16` functional tags), `rows/3` feature deltas, `mlp/2` / `attn/1B` (`Perceiver/ISAB`) `i8` SIMD designs, and the four zero-self-play auxiliary heads (`place2`, `surv`, `+4T` lead, `opt_q`).
- **[Literature & Citations](./literature-and-citations.md)** — Synthesis of multiplayer MCTS (`Gumbel MuZero`, `BRS+`, `TP-MCTS`, `SO-ISMCTS`), CCG entity representations (`Cardsformer`, `Set Transformer / ISAB`, `AlphaStar`), and training signals (`KataGo` PCR/aux heads, `Suphx`, `PerfectDou`, `HL-Gauss`), mapped to hypotheses `H1`–`H5`.
