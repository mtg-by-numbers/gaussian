# Literature & Citation Synthesis: 4-Player Commander Neural-MCTS (`gaussian`)

*Companion report to [Commander Bot Iterations](./commander-bot-iterations.md). See also [MCTS Matrix & Deep-Search Scaling](./mcts-matrix.md), [Architecture & `rows/3` Design](./arch-and-rows3-design.md), and [Offline Net & Architecture Benchmarks](./offline-net-architectures.md).*

**Already referenced in `docs/hld/` and `docs/blog/`:**
- **Weil et al. (2023)** ([arXiv:2305.13206](https://arxiv.org/abs/2305.13206)) — *Know Your Enemy* (TP-MCTS / SP-MCTS in Pommerman; inspired `gaussian`'s 1-opp focus-leader paranoid TP-MCTS).
- **Wu (2019)** ([arXiv:1902.10565](https://arxiv.org/abs/1902.10565)) — *KataGo* (Playout Cap Randomization & forced playouts cited in `13-search-primer.md`).
- **Cowling et al. (2012)** — IS-MCTS / PIMC (conceptual baseline in `13-search-primer.md`).
- **Max-n & Paranoid** — classical multiplayer backups (`13-search-primer.md`, `14-search-lessons-and-direction.md`, `25-belief-signals-mixing.md`).

---

## 1. Multiplayer MCTS, Low-Sim Budgets & Hidden Information

### 1.1 Low-Simulation Policy Improvement (Critical for `sims=20..64` & Policy Training)
- **Danihelka, Guez, Schrittwieser, Silver (ICLR 2022)** — *Policy Improvement by Planning with Gumbel* ([OpenReview](https://openreview.net/forum?id=bERaNdoegnO))
  - **Core finding:** Standard PUCT + visit-count targets **fail to guarantee policy improvement** at small simulation budgets (like `sims=20`), where most legal actions get 0–1 visits and Dirichlet/prior noise dominates.
  - **Mechanism:** Root action selection uses **Gumbel-Top-k** sampling without replacement + **Sequential Halving**; the policy head is trained on **completed Q-values** ($\sigma(\text{logits} + \text{scale}\cdot \text{completed\_Q})$) rather than raw visit counts $N(a)/\sum N$, substituting the root value $v_\pi$ for unvisited actions.
  - **Why it matters for `gaussian`:** Directly explains why `v5` with `prior=net` degraded search at `sims=20` and why visit-count distillation is noisy. Even with a card-aware `rows/3` encoder, **Sequential Halving + completed-Q policy targets** yields guaranteed policy improvement at `sims=16..64` without needing `sims=1600` on every move.

### 1.2 Multiplayer Opponent Modeling & Tree Compression
- **Weil, Czech, Meuser, Kersting (2023)** — *Know your Enemy: Investigating MCTS with Opponent Models in Pommerman* ([arXiv:2305.13206](https://arxiv.org/abs/2305.13206))
  - Shows why collapsing 4-player search to **1-opponent TP-MCTS** (modeling only the primary threat) beats full multiplayer branching under tight budgets (`sims=20`).
- **Schadd & Winands (2011)** — *Best Reply Search for Multiplayer Games* ([IEEE TCIAIG 2011](https://doi.org/10.1109/TCIAIG.2010.2102759)) & **Esser, Gras, Winands, Schadd, Lanctot (2013)** — *Improving Best-Reply Search (BRS+)* ([CG 2013 / Maastricht](https://dke.maastrichtuniversity.nl/m.winands/documents/BRS+_CG2013.pdf))
  - Instead of branching all 3 opponents (Max-n) or letting all 3 cooperate against you (Paranoid), **BRS** lets only *one* opponent reply per ply (the one with the strongest counter-move). **BRS+** fixes invalid skipped turns by substituting fast heuristic/policy moves for the non-focused opponents—exact theoretical justification for `gaussian`'s `opponent_focus=leader` + fast moves for the other 2 seats.
- **Nijssen & Winands (2011)** — *Enhancements for Multi-Player Monte-Carlo Tree Search* ([CG 2010 / Springer](https://doi.org/10.1007/978-3-642-17928-8_22)) & **Sturtevant (2008)** — *An Analysis of UCT in Multi-Player Games* ([ICGA / CG 2008](https://doi.org/10.1007/978-3-540-87608-3_4))
  - Analyzes UCT convergence to mixed-strategy equilibria in multiplayer games vs Max-n pure-strategy anomalies, and compares **Paranoid-MCTS, Max-n-MCTS, and BRS-MCTS**. (In `gaussian`'s [MCTS matrix](./mcts-matrix.md), true 4-player **Max-n** beat both Paranoid and Leader-focused TP-MCTS by +5–6 pp at `sims=200`.)
- **Petosa & Balch (2019)** — *Multiplayer AlphaZero* ([arXiv:1910.13012](https://arxiv.org/abs/1910.13012))
  - Extends AlphaZero to $N$-player general-sum games using a vector value head $v \in \mathbb{R}^N$ (matching `gaussian`'s 4-seat share vector) and shows that **ranking/placement-shaped value targets** stabilize multiplayer self-play compared to binary winner-only targets.
- **Bakhtin et al. (Science 2022, Meta AI)** — *Human-level play in the game of Diplomacy (Cicero)* ([Science / DOI](https://doi.org/10.1126/science.ade9097))
  - Uses **piKL-regularized equilibrium search** (KL-anchoring opponent policies toward a human/prior blueprint) to prevent paranoid/spiteful equilibria in 7-player general-sum games. Relevant if `gaussian` later sees kingmaking or overly defensive paranoid play.

### 1.3 Imperfect Information & MTG-Specific Search
- **Cowling, Powley, Whitehouse (2012)** — *Information Set Monte Carlo Tree Search* ([IEEE TCIAIG](https://doi.org/10.1109/TCIAIG.2012.2200894), [PDF](https://eprints.whiterose.ac.uk/75048/))
  - **SO-ISMCTS** (Single-Observer) vs **MO-ISMCTS** (Multi-Observer): pools statistics across determinizations in one information-set tree, avoiding PIMC's information dilution and reducing strategy fusion.
- **Cowling, Ward, Powley (2012)** — *Ensemble Determinization in MCTS for the Imperfect Information Card Game Magic: The Gathering* ([IEEE TCIAIG](https://doi.org/10.1109/TCIAIG.2012.2204883), [PDF](https://eprints.whiterose.ac.uk/75049/))
  - Directly tests determinized MCTS in MTG; shows **move-pruning of forced/trivial priority decisions** + **ensemble determinization** are decisive in MTG's priority-heavy tree.
- **Rebstock, Solinas, Sturtevant, Buro (2024)** — *GO-MCTS: Transformer Based Planning in the Observation Space* ([arXiv:2404.13150](https://arxiv.org/abs/2404.13150))
  - Plans in observation space via a small generative model on 4-player Hearts and 3-player Skat to bypass PIMC strategy fusion; a strong reference for **belief-conditioned opponent action sampling**.

---

## 2. Neural Architectures for CCGs, Entity-Token Games & `int8` CPU Inference

### 2.1 Card Identity & Functional Grounding (Fixing `rows/2` Card-Blindness)
- **Xia, Yang, Ruan, Xing, Xu (ECAI 2023)** — *Cardsformer: Grounding Language to Learn a Generalizable Policy in Hearthstone* ([DOI: 10.3233/FAIA230581](https://doi.org/10.3233/FAIA230581))
  - Encodes card Oracle/rules text offline into dense semantic vectors so the policy distinguishes spells with identical mana cost/type (e.g. removal vs draw vs ramp) and generalizes zero-shot to unseen cards.
- **Bertram, Fürnkranz, Müller (2024)** — *Learning With Generalised Card Representations for "Magic: The Gathering"* ([arXiv:2407.05879](https://arxiv.org/abs/2407.05879))
  - Combines structured MTG metadata (mana pips, types, P/T) with pretrained text embeddings via Siamese/contrastive representation learning.
  - **CPU-quantized takeaway for `gaussian`:** You do **not** run a language model at search time. Precompute static per-`CardDef` functional vectors (compiled `gx-ir` opcodes/effect tags like `ramp / draw / spot_removal / wipe / counter / tutor / burn / token / pump`) at load time. Lookup is $O(1)$ per visible object—zero extra inference compute.

### 2.2 Permutation-Invariant Entity Encoders & Pointer/Cross-Attention Policy Heads
- **Lee, Lee, Kim, Kosiorek, Choi, Teh (ICML 2019)** — *Set Transformer* ([arXiv:1810.00825](https://arxiv.org/abs/1810.00825))
  - **Hidden gem for CPU `int8` SIMD:** Full self-attention over $N=40\text{–}100$ MTG permanents is $O(N^2)$, too slow for CPU MCTS leaves. **ISAB (Induced Set Attention Block)** uses $M \ll N$ learned inducing points (e.g., $M=4\text{ or }8$), reducing complexity to **$O(N \cdot M)$** while remaining scale-invariant in $N$ and modeling pairwise entity interactions. (Validated in `gaussian`'s [offline benchmark](./offline-net-architectures.md): `Perceiver/ISAB K=4, d=32` achieved the best `T1–12` Brier of `0.7122` at `~15 µs/eval`.)
- **Vinyals et al. (Nature 2019)** — *Grandmaster level in StarCraft II (AlphaStar)* ([Nature / DOI](https://doi.org/10.1038/s41586-019-1724-z)) & **Vinyals, Fortunato, Jaitly (NeurIPS 2015)** — *Pointer Networks* ([arXiv:1506.03134](https://arxiv.org/abs/1506.03134))
  - **Entity Transformer + Cross-Attention / Pointer Action Head:** Each legal action option attends to (or takes a bilinear dot-product with) the contextualized embeddings of its **subject card**, **target entity**, and **global board summary**.
- **ByteDance AI Lab (IEEE CoG 2023)** — *Mastering Strategy Card Game (Hearthstone) with Improved Techniques* ([arXiv:2303.05197](https://arxiv.org/abs/2303.05197))
  - Decomposes variable card-game actions into structured `(action_type, source_entity, target_entity)` with strict legal action masking and entity-level representations.
- **NNUE-style Incremental / Factorized `int8` CPU Evaluation (Nasu 2018 / Stockfish NNUE)**
  - For `gaussian`'s `i8` SIMD budget: a **1-layer ISAB ($M=4\text{–}8$, $d=32\text{–}64$)** + **factored option scorer** `score(opt) = MLP([global_ctx, action_kind, ctx_embed(subject), ctx_embed(target)])` runs in `~10–15 µs` in `int8` AVX2/NEON and scales linearly in object count $N$.

---

## 3. Training Signal, Auxiliary Targets & Early-Game Calibration

### 3.1 Playout Cap Randomization & Auxiliary Targets (Solving `T1–T12` Noise)
- **Wu (2019)** — *Accelerating Self-Play Learning in Go (KataGo)* ([arXiv:1902.10565](https://arxiv.org/abs/1902.10565))
  - **Playout Cap Randomization (PCR):** Run **full search** (e.g. `sims=400–800`) on ~20–25% of moves (record policy target **only** on full-search moves) and **fast search** (`sims=20–40`) on ~75–80% of moves (record value/auxiliary targets on *all* moves). Cuts self-play cost **3–4×** while keeping deep policy targets.
  - **Policy Target Pruning + Forced Playouts:** Strips low-visit noise from root visit distributions so the policy head doesn't fit MCTS exploration artifacts.
  - **Short-Horizon & Board-State Auxiliary Heads:** Dense auxiliary targets give immediate gradient signal in `T1–T12`:
    1. **Short-horizon return / delta-board value** (predict board/life/mana lead `+4` turns ahead).
    2. **Final placement / rank distribution** (4-class finish rank `1st..4th` per seat, not just winner share).
    3. **Survival horizon & option Q-advantage** (predict elimination turn and per-option MCTS Q-delta).

### 3.2 Asymmetric / Privileged-Information Training for Hidden-Info Card Games
- **Li et al. (2020, MSRA)** — *Suphx: Mastering Mahjong with Deep Reinforcement Learning* ([arXiv:2003.13590](https://arxiv.org/abs/2003.13590))
  - **Oracle Guiding + Global Reward Prediction:** In 4-player hidden-info Mahjong, training a value/reward predictor with privileged access to hidden hands (or annealing hidden features out during training) dramatically sharpens early-game credit assignment.
- **Yang et al. (NeurIPS 2022)** — *PerfectDou: Dominating DouDizhu with Perfect Information Distillation* ([arXiv:2203.16406](https://arxiv.org/abs/2203.16406))
  - **Perfect-Training-Imperfect-Execution (PTIE):** During self-play training, an auxiliary **oracle critic** sees all 4 hands/top-of-libraries to produce low-variance value targets; the deployed `int8` network sees only legal `SeatView` observations and distills the oracle critic's expectation over hidden deals.

### 3.3 Categorical / Distributional Value Loss
- **Farebrother et al. (ICML 2024, DeepMind)** — *Stop Regressing: Training Value Functions via Classification for Scalable Deep RL* ([arXiv:2403.03950](https://arxiv.org/abs/2403.03950))
  - Replacing MSE regression with **HL-Gauss** (Gaussian-smoothed categorical cross-entropy over scalar bins) consistently improves calibration, robustness to noisy multiplayer targets, and scaling as network capacity grows past `41 KB`.

---

## 4. Concrete, Testable Hypotheses for `gaussian` (Ranked by Expected Leverage)

| # | Hypothesis / Experiment | Literature Backing | Implementation Cost in `gaussian` | Success Metric & Current Status |
|---|---|---|---|---|
| **H1** | **Card-Aware `rows/3` via Static `i8` Card-Tag / IR-Effect Embeddings + Entity-Option Binding:** Add precomputed per-`CardDef` functional vectors (compiled from `gx-ir` opcodes + mana pips + roles) into every visible object & option row. | *Cardsformer* (ECAI 23), *Bertram et al.* (2407.05879), *ByteDance HS* (2303.05197) | **Low–Medium** (zero runtime LLM cost; $O(1)$ lookup table; fits `gxnet/2` `i8` SIMD) | **Offline validated:** cut `iter4` PolXE by −0.020 to −0.038 nats and Q-Regret to `0.177 pp`. Next: live `prior=net` vs `prior=uniform` test. |
| **H2** | **Playout Cap Randomization (PCR) + Gumbel Sequential Halving / Completed-Q Policy Targets:** Generate self-play with 20% full searches (`sims=400–800`) and 80% fast searches (`sims=20–40`). Train policy head *only* on full-search moves using Gumbel completed-Q targets; train value head on all moves. | *KataGo* (1902.10565), *Gumbel MuZero* (ICLR 22) | **Low–Medium** (search-loop & trainer-only; zero inference cost) | 3–4× faster deep self-play; positive win-share climb from `gen1 → gen3` vs `base`. |
| **H3** | **Compact `i8` Set-Attention (`ISAB`, $K=4\text{–}8$) + Cross-Attention Option Scorer:** Upgrade `mlp/1` to a 1-layer Inducing-Point Set Attention Block ($O(N\cdot K)$) so permanents/hand cards interact pairwise before scoring each legal option. | *Set Transformer* (1810.00825), *AlphaStar* (Nature 19) | **Medium** (new `gxnet/2` arch; linear $O(N\cdot K)$ in `i8` SIMD) | **Offline validated:** `Perceiver K=4, d=32` (`M4b`) achieved best `T1–12` Brier (`0.7122`) and zero epoch drift at `~15 µs/eval`. |
| **H4** | **Early-Game Calibration via Dense Auxiliary Heads (Short-Horizon + Placement) & Regularization:** Add training-only auxiliary heads predicting (a) 4-seat placement rank `1..4`, (b) survival horizon, (c) `+4T` board/life lead, and (d) option Q-delta; optionally add PTIE / HL-Gauss. | *KataGo* (1902.10565), *Suphx* (2003.13590), *PerfectDou* (2203.16406), *Farebrother et al.* (2403.03950) | **Low** (training-only heads = **zero** inference overhead) | **Offline validated:** `T1–12` Brier dropped to `0.7122` (`M4b`) / `0.7335` (`M4e`), and `T13+` Brier dropped to `0.5222` (`M4e`). |
| **H5** | **Multiplayer Opponent Modeling (`Max-n` vs `BRS+` / `leader` TP-MCTS) + `SO-ISMCTS`:** Compare `max_n=true`, `opponent_focus=leader`, and dynamic BRS+ threat selection across `sims=200..1600` and `worlds=4..8`. | *BRS+* (Esser et al. 2013), *Weil et al.* (2305.13206), *Cowling et al.* (2012) | **Low** (extends existing `opponent_focus` in `gx-search`) | **Live validated (`sims=200`):** `max_n=true` + `prior=uniform` hit **45.0%** vs `3× base@20` at 5.3× less CPU than `leader@1600`. |
