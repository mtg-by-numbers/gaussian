# Offline Net & Architecture Ablation Results (`gaussian` 4p Commander)

*Companion report to [Commander Bot Iterations](./commander-bot-iterations.md). See also [Architecture & `rows/3` Design](./arch-and-rows3-design.md), [MCTS Matrix & Deep-Search Scaling](./mcts-matrix.md), and [Literature & Citations](./literature-and-citations.md).*

**Date:** 2026-12-07
**Compute Budget:** Strictly enforced `<= 4 vCPU` (`taskset -c 0-3`, `CARGO_BUILD_JOBS=4`, `OMP_NUM_THREADS=4`, `MKL_NUM_THREADS=4`) on the remote training runner.

---

## 1. Executive Verdict & Promotion Recommendation

### What Earned Promotion to `gx-infer` (`i8` SIMD) + Live Play Testing

1. **Immediate Zero-Risk Promotion (Lowest Engineering Cost, Fastest `i8` Kernel — `~9 µs/eval`):**
   - **`rows/3` (CardFacts + Compiled-IR Effect Tags + Option Enrichment) + `mlp/1` (`32/64`, `41,826` inference params) + `M4` Training Recipe (`val_drop=0.35`, `val_smooth=0.15`, `val_mix=0.25` + 4 training-only auxiliary heads)** (`M4e`):
     - **OOS Brier ALL:** `0.5401` (ep 1) / `0.5734` (ep 4) vs `0.6191` / `0.7311` baseline `M0b` (**−0.0790 to −0.1577**).
     - **OOS Turn 1–12 Brier:** `0.7335` (ep 4) vs `0.7532` `M0b` and `0.7500` uniform (**breaks `<0.740`**).
     - **OOS Turn 13+ Brier:** `0.5222` (ep 1) / `0.5593` (ep 4) vs `0.6073` `M0b` (**−0.0851**).
     - **Winner Top-1% / Opp-Leader Top-1%:** `57.0% / 59.4%` vs `53.0% / 57.5%` `M0b` (**+4.0 pp / +1.9 pp**).
     - **OOS Policy (`M >= 2`, `M >= 3`):** `PolXE = 0.6824` (**−0.0205 nats** vs `0.7029` `M0b`), `Top-1 = 84.6%` (`M3: 82.3%`, **+0.5 pp**), `Argmax Q-Regret = 0.200 pp` (vs `1.864 pp` uniform).
     - **Cost:** `41,826` inference params (aux heads dropped at export), `est. ~9.0 µs/eval` AVX2 `i8`, `42.2s` 4-vCPU train wall-time.

2. **Primary Architecture Promotion (Best Early-Game Calibration + Best Stability Across Epochs — `~15 µs/eval`):**
   - **`Perceiver / ISAB` (`K=4` latents, `d=32`, `H=4` heads, `48,770` inference params) on `rows/3` + `M4` Training Recipe (`aux + val_mix=0.25`)** (`M4b`):
     - **Best Turn 1–12 Brier of ALL 18 models:** **`0.7122`** (ep 3) / `0.7182` (ep 4)—beats `0.7500` uniform by **−0.0378** and `M0b` by **−0.0410**, improving EVERY early-game bucket (`T1–4: 0.7386`, `T5–8: 0.7244`, `T9–12: 0.7112`).
     - **Zero value collapse across epochs:** Brier ALL stays rock-solid (`0.5685 → 0.5702 → 0.5724 → 0.5762` across epochs 1–4) while policy keeps converging.
     - **OOS Policy:** `PolXE = 0.6782` (**−0.0247 nats** vs `M0b`), `Top-1 = 84.6%` (`M3: 82.3%`), `Argmax Q-Regret = 0.193 pp`.
     - **Cost:** `48,770` inference params (nearly identical to `mlp/1`), strictly `O(N·K)` linear in board size `N`, `est. ~14.8 µs/eval` AVX2 `i8`, `129s` 4-vCPU train wall-time.
   - **Bonus upgrade for Policy Head:** Adding `mlp/2`'s lightweight **option-set context (`opt_ctx = [mean, max]` over legal options)**—which pushed `M2c-reg` to `PolXE = 0.6652`, `Top-1 = 85.4% (M3: 83.3%)`, `Q-Regret = 0.177 pp`—is already built into `PerceiverNet` and costs `<1 µs`.

3. **What NOT to Promote As-Is:**
   - **Unnormalized wide `mlp/2` (`24*EMB` raw `pool_sum + pool_max` into `Seat`)** (`M1a/b`, `M2b/c`): Despite achieving the lowest Policy XEnt (`0.6652`) and Q-Regret (`0.177 pp`), its huge unnormalized `Seat` input layer (`1,536` dims at `EMB=64`) severely memorizes the 1,024 training game outcomes (`Brier ALL = 0.69–1.03`, `T1–12 = 0.80–1.08`). Pair `mlp/2`'s option-set policy head with `Perceiver`'s softmax-normalized board encoder or `mlp/1`'s compact clamped pools, not raw `24*EMB` unnormalized pooling.
   - **Oversized capacity (`d=48/64`, `105k–415k` params) on the current 1,024-game corpus:** Overfits value faster than `42k–49k` param models (`M4b d=32` beats `M4f d=48` and `M3b d=64` on Brier ALL and T1–12). Scale width only after expanding self-play beyond 1,024 games.

---

## 2. Apples-to-Apples Dataset & Protocol (Zero Seed Leakage)

Exported directly from `run5/iter{0..4}/gen.gxtrain` via a Rust release exporter joining `o.card`, `a.face`, and `a.ability` against the exact fixed 4-deck Commander `Program` + `CardFacts` + 16 compiled-IR effect tags:

| Split | Source Files | Seeds | Games | Samples (stride 8) | Objects (mean/sample) | Options (mean/sample) | `M >= 2` | `M >= 3` | Visited Q-Regret Samples |
|---|---|---|---:|---:|---:|---:|---:|---:|---:|
| **Train** | `iter0..iter3/gen.gxtrain` | `1..256` | 1,024 | 230,954 | 19,500,484 (84.4) | 1,574,998 (6.8) | 230,954 | 182,222 | — |
| **OOS Eval** | `iter4/gen.gxtrain` | `257..320` | 256 | 62,424 | 5,661,251 (90.7) | 461,763 (7.4) | 62,424 | 50,829 | 61,817 |

- **Strict anti-leakage assertion:** `train.max_seed (256) < eval.min_seed (257)`.
- **Uniform-policy reference Q-Regret on `iter4`:** `1.864 pp` win-share regret (`E[max_a Q(a) - mean_a Q(a)]` over visited candidates).
- **Uniform-value reference Brier on `iter4`:** `0.7500`.
- **Compiled-IR `rows/3` effect-bit coverage across the 196 linked Commander cards (face 0):**
  `REMOVAL: 21`, `COUNTER: 0`, `TRICK: 0`, `DRAW: 8`, `RAMP: 7`, `WIPE: 3`, `TUTOR: 5`, `TOKEN: 22`, `LIFE_GAIN: 11`, `LIFE_DRAIN/BURN: 27`, `BUFF_PUMP: 34`, `DISCARD_MILL: 7`, `RECURSION: 2`, `HAS_TRIGGER: 88`, `HAS_ETB: 40`, `HAS_STATIC: 21`.

---

## 3. Complete 18-Model Ablation Table (OOS `iter4`, 62,424 Decisions)

Every model was trained for 4 epochs (`batch_size=256`, AdamW + cosine decay) on the exact same 230,954 train samples and evaluated on the exact same 62,424 OOS `iter4` samples. Because value and policy peak at different epochs on 1,024 games (see Section 4.1), we report **Best-Value Epoch (`BV`)** for value metrics and **Final / Best-Policy Epoch (`ep4`)** for both value stability and policy metrics.

| ID / Model | Feats | Reg / Aux | Params | Train Wall / CPU (4 vCPU) | 1c FP32 / Est `i8` | **BV Brier ALL** | **BV T1–12** (`1-4 / 5-8 / 9-12`) | **BV T13+** | **Win / OppL Top-1%** | **ep4 Brier ALL / T1–12** | **ep4 PolXE (`M>=2`)** | **ep4 Top-1% (`M2 / M3`)** | **ep4 Q-Regret** |
|---|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| **Uniform Ref** | — | — | 0 | — | — | `0.7500` | `0.7500` | `0.7500` | `25.0% / 33.3%` | `0.7500 / 0.7500` | — | — | `1.864 pp` |
| **M0a** `mlp/1 16/32` | `r2` | base | 11,058 | 37s / 128s | 76 / 2.6 µs | 0.6117 (e1) | 0.7549 (`747/749/762`) | 0.5991 | 54.0% / 57.9% | 0.6558 / 0.7591 | 0.7085 | 83.8% / 81.4% | 0.211 pp |
| **M0b** `mlp/1 32/64` *(v5 base)* | `r2` | base | 39,522 | 83s / 279s | 87 / 7.6 µs | 0.6191 (e1) | 0.7532 (`752/748/758`) | 0.6073 | 53.0% / 57.5% | 0.7311 / 0.7769 | 0.7029 | 84.1% / 81.8% | 0.200 pp |
| **M1a** `mlp/2 32/64` | `r2` | base | 105,186 | 99s / 333s | 121 / 15.4 µs | 0.7883 (e1) | 0.7792 (`727/724/837`) | 0.7891 | 50.2% / 54.6% | 0.8664 / 0.9388 | 0.6930 | 84.7% / 82.4% | 0.193 pp |
| **M1b** `mlp/2 64/128` | `r2` | base | 411,074 | 189s / 655s | 368 / 56.2 µs | 0.8556 (e1) | 0.9043 (`817/843/979`) | 0.8514 | 49.5% / 53.0% | 0.9168 / 0.9988 | 0.6905 | 84.7% / 82.4% | 0.191 pp |
| **M2a** `mlp/1 32/64` | **`r3`** | base | 41,826 | 71s / 251s | 147 / 9.0 µs | 0.7251 (e1) | 0.8605 (`799/813/916`) | 0.7132 | 50.2% / 54.4% | 0.8234 / 0.8640 | 0.6830 | 84.5% / 82.2% | 0.200 pp |
| **M2b** `mlp/2 32/64` | **`r3`** | base | 107,490 | 70s / 264s | 129 / 16.8 µs | 0.9380 (e1) | 0.9214 (`789/842/1.02`) | 0.9395 | 46.1% / 50.9% | 1.0279 / 1.0176 | 0.6773 | 84.8% / 82.6% | 0.190 pp |
| **M2c** `mlp/2 64/128` | **`r3`** | base | 415,682 | 193s / 670s | 171 / 59.0 µs | 0.9327 (e1) | 0.9290 (`807/897/995`) | 0.9330 | 47.6% / 48.6% | 0.9880 / 1.0817 | 0.6714 | 85.2% / 83.1% | 0.181 pp |
| **M2b-reg** `mlp/2 32/64` | **`r3`** | reg | 107,490 | 156s / 501s | 124 / 16.8 µs | 0.7564 (e4) | 0.8965 (`804/883/938`) | 0.7441 | 44.7% / 48.2% | 0.7564 / 0.8965 | 0.6697 | 85.2% / 83.1% | 0.182 pp |
| **M2c-reg** `mlp/2 64/128` | **`r3`** | reg | 415,682 | 171s / 612s | 176 / 59.0 µs | 0.6931 (e1) | 0.8021 (`768/796/819`) | 0.6835 | 50.0% / 53.6% | 0.6972 / 0.8744 | **0.6652** | **85.4% / 83.3%** | **0.177 pp** |
| **M3c** `Perceiver K4 d32` | `r2` | reg | 47,234 | 122s / 484s | 274 / 13.5 µs | 0.5808 (e1) | 0.7297 (`742/736/721`) | 0.5677 | 52.1% / 56.9% | 0.6250 / 0.7447 | 0.6930 | 84.4% / 82.1% | 0.199 pp |
| **M3a** `Perceiver K4 d32` | **`r3`** | reg | 48,770 | 147s / 560s | 268 / 14.8 µs | 0.5706 (e1) | 0.7240 (`749/729/712`) | 0.5571 | 52.9% / 55.8% | 0.6246 / 0.7434 | 0.6769 | 84.5% / 82.2% | 0.192 pp |
| **M3b** `Perceiver K8 d64` | **`r3`** | reg | 181,762 | 319s / 1163s | 326 / 61.5 µs | 0.5924 (e1) | 0.7234 (`738/730/714`) | 0.5809 | 52.1% / 55.2% | 0.6928 / 0.7513 | 0.6741 | 84.5% / 82.3% | 0.191 pp |
| **M4a** `Perceiver K4 d32` | **`r3`** | reg+aux | 48,902 | 129s / 509s | 286 / 14.8 µs | 0.5759 (e1) | 0.7249 (`741/726/719`) | 0.5628 | 53.0% / 56.4% | 0.6312 / 0.7408 | 0.6800 | 84.5% / 82.2% | 0.198 pp |
| **M4b** `Perceiver K4 d32` ★ | **`r3`** | reg+aux+mix | 48,902 | 129s / 510s | 284 / 14.8 µs | 0.5685 (e1) | **0.7122** (e3) / `7204` (e1) | 0.5551 | 54.5% / 56.3% | **0.5762 / 0.7182** | 0.6782 | 84.6% / 82.3% | 0.193 pp |
| **M4f** `Perceiver K4 d48` | **`r3`** | reg+aux+mix | 104,838 | 184s / 701s | 301 / 30.0 µs | 0.5917 (e1) | 0.7313 (`737/738/725`) | 0.5794 | 51.3% / 54.1% | 0.6196 / 0.7497 | 0.6763 | 84.6% / 82.3% | 0.194 pp |
| **M4c** `mlp/2 32/64` | **`r3`** | reg+aux | 107,750 | 54s / 210s | 131 / 16.8 µs | 0.6473 (e1) | 0.8175 (`764/795/852`) | 0.6323 | 51.9% / 54.7% | 0.6719 / 0.8335 | 0.6737 | 84.9% / 82.7% | 0.184 pp |
| **M4d** `mlp/1 32/64` | **`r3`** | reg+aux | 42,086 | 42s / 163s | 94 / 9.0 µs | 0.5596 (e1) | 0.7819 (`768/763/801`) | 0.5401 | 55.8% / **60.1%** | 0.5960 / 0.7792 | 0.6835 | 84.4% / 82.2% | 0.203 pp |
| **M4e** `mlp/1 32/64` ★ | **`r3`** | reg+aux+mix | 42,086 | 42s / 164s | 96 / 9.0 µs | **0.5401** (e1) | 0.7335 (e4) / `7443` (e1) | **0.5222** | **57.0%** / 59.4% | **0.5734 / 0.7335** | 0.6824 | 84.6% / 82.3% | 0.200 pp |

*Notes:* `base` = `val_w=0.25, wd=1e-2, val_drop=0, val_smooth=0`; `reg` = `val_w=0.15, wd=2e-2, val_drop=0.35, val_smooth=0.15`; `aux` = 4 training-only heads (`place2` λ=0.5, `surv` λ=0.25, `+4T lead` λ=0.3, `opt_q` λ=0.25); `mix` = `0.75 * shares + 0.25 * root_val`. `est i8` = calibrated from analytical MACs at `N=60, M=8` (`25 µs / 1M MACs`, matching `mlp/1` AVX2 `i8`). Auxiliary heads add only `132–260` training-only parameters and `0` inference parameters.

---

## 4. Key Scientific Takeaways

### 4.1 The 1,024-Game Value-Memorization Bottleneck
- `iter0..iter3` contains **230,954 strided samples** from only **1,024 games** (~225 correlated frames per game sharing one terminal `shares` vector).
- Without value regularization (`val_drop=0.35`, `val_smooth=0.15`, `val_mix=0.25`) or scale-normalized pooling, **every richer feature set (`rows/3`) and larger architecture (`mlp/2`) overfits value even within Epoch 1** (e.g., `M2b` jumps to `0.9380` Brier ALL on ep 1 and `1.0279` on ep 4), while **policy** (which has 230,954 distinct decision targets) improves monotonically across all 4 epochs.
- Adding **`val_drop=0.35 + val_smooth=0.15 + 4 aux heads + val_mix=0.25`** completely cured value overfitting:
  - On `mlp/1 + rows/3` (`M2a` → `M4e`): Brier ALL dropped from **`0.7251 → 0.5401`** (**−0.1850**), Winner Top-1% jumped **`50.2% → 57.0%`**, Opp-Leader Top-1% jumped **`54.4% → 59.4%`**, and ep 4 Brier dropped **`0.8234 → 0.5734`**.
  - On `Perceiver K=4, d=32 + rows/3` (`M4b`): Brier ALL stayed flat at **`0.5685 → 0.5762`** across all 4 epochs.

### 4.2 Why `Perceiver / ISAB` (`K=4, d=32`) Crushed Turn 1–12 Brier (`0.7122`)
- Compare `M3c` (`Perceiver K=4, d=32` on **`rows/2`**) vs `M0b` (`mlp/1` on `rows/2`): even **without `rows/3` and without aux heads**, Perceiver dropped T1–12 Brier from **`0.7532 → 0.7297`** (`−0.0235`) and ALL Brier from **`0.6191 → 0.5808`** (`−0.0383`).
- Adding `rows/3` + `aux + mix` (`M4b`) pushed T1–12 Brier down to **`0.7122`** (ep 3) / `0.7182` (ep 4)—beating uniform `0.7500` in **every single early-game turn bucket** (`T1–4: 0.7386`, `T5–8: 0.7244`, `T9–12: 0.7112`).
- **Mechanism:** Commander boards grow 4×–5× from T1–12 (`15–30` objects) to T13+ (`90–140` objects). `pool_sum` with a fixed shift (`>> 3`) suffers severe activation-magnitude shift across game phases. Perceiver's **softmax-normalized cross-attention (`K=4` latents ← `N` objects) + LayerNorm** is strictly scale-invariant in `N`, eliminating phase shift and preventing seat-layer memorization.

### 4.3 `rows/3` Was the #1 Lever for Policy Quality
- Holding architecture fixed on `mlp/1 32/64` (`M0b` → `M2a`): **`rows/3` alone** cut Policy XEnt by **−0.0200 nats** (`0.7029 → 0.6830`) and lifted `M >= 3` Top-1 by `+0.4 pp`.
- Holding architecture fixed on `Perceiver K=4, d=32` (`M3c` → `M3a`): **`rows/3` alone** cut Policy XEnt by **−0.0161 nats** (`0.6930 → 0.6769`) and cut Q-Regret (`0.199 → 0.192 pp`).
- Combining **`rows/3` + `mlp/2` option-set context (`opt_ctx`)** (`M2c-reg`) pushed Policy XEnt down to **`0.6652`** (**−0.0377 nats** vs `M0b`), `Top-1` to **`85.4%` (`M3: 83.3%`, +1.5 pp)**, and `Argmax Q-Regret` to **`0.177 pp`** (**−11.5% relative regret** vs `M0b`, and **10.5× lower** than `1.864 pp` uniform).

---

## 5. Exact Reproduction Commands (Remote 4-vCPU Runner)

```bash
# PROBE: a checkout of the offline architecture probe (the exporter crate and bench.py),
# kept outside this repository; RUNS: the run directory holding the self-play iterations.
# 1. Build Rust offline rows/3 + CardFacts + aux exporter
cd "$PROBE/exporter"
taskset -c 0-3 env CARGO_BUILD_JOBS=4 cargo build --release

# 2. Export strictly seed-disjoint train (iter0..iter3, seeds 1..256) & OOS eval (iter4, seeds 257..320)
export GX_ORACLE_DIR="$GAUSSIAN/.cards/oracle-grammar"   # GAUSSIAN: this checkout; the pinned release (crates/gx-front/src/ogram.rs)
taskset -c 0-3 ./target/release/arch-exporter "$PROBE"/data/train 8 \
  "$RUNS"/iter{0,1,2,3}/gen.gxtrain
taskset -c 0-3 ./target/release/arch-exporter "$PROBE"/data/eval 8 \
  "$RUNS"/iter4/gen.gxtrain

# 3. Reproduce baseline (M0b) and the two promoted winners (M4e & M4b)
PY="$PROBE/venv/bin/python"
BENCH="$PROBE/bench.py"
RUN="taskset -c 0-3 env OMP_NUM_THREADS=4 MKL_NUM_THREADS=4 OPENBLAS_NUM_THREADS=4 $PY $BENCH"

# Baseline M0b (mlp/1 32/64, rows/2)
$RUN --name M0b_mlp1_32_64_r2 --arch mlp1 --emb 32 --hid 64 --epochs 4 --lr 1e-3 --wd 1e-2 --val-w 0.25

# Winner 1 (Fastest drop-in, ~9 us i8): M4e (mlp/1 32/64, rows/3 + aux + val_mix=0.25)
$RUN --name M4e_mlp1_32_64_r3_auxmix --arch mlp1 --emb 32 --hid 64 --rows3 --aux \
  --epochs 4 --lr 1e-3 --wd 2e-2 --val-w 0.15 --val-drop 0.35 --val-smooth 0.15 --val-mix 0.25

# Winner 2 (Best T1-12 Brier 0.7122 & zero value drift, ~15 us i8): M4b (Perceiver K=4, d=32, rows/3 + aux + val_mix=0.25)
$RUN --name M4b_perceiver_k4_d32_r3_auxmix --arch perceiver --hid 32 --k-latents 4 --heads 4 --rows3 --aux \
  --epochs 4 --lr 1e-3 --wd 2e-2 --val-w 0.15 --val-drop 0.35 --val-smooth 0.15 --val-mix 0.25
```
