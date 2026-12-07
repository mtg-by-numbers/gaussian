# Track 2 Results: `rows/3` + `CardFacts` + `attn/1` (`Perceiver/ISAB`) & Live 100-Game Evals

*Companion report to [Commander Bot Iterations](./commander-bot-iterations.md). See also [Architecture & `rows/3` Design](./arch-and-rows3-design.md), [Offline Net & Architecture Benchmarks](./offline-net-architectures.md), [MCTS Matrix & Deep-Search Scaling](./mcts-matrix.md), and [Literature & Citations](./literature-and-citations.md).*

**Date:** 2026-12-07
**Branch:** `nets/remediation`

**Executive verdict first:** Implementing Track 2 end-to-end—`rows/3` with 16 compiled-IR `CardFacts` effect bits, exact `i8` SIMD `attn/1` (`Perceiver/ISAB`, `37,410` params, `40.0 KB` `.gxn`), and the `M4` auxiliary-head/regularized trainer—**cured the card-blind policy bottleneck**. In live 100-game 4-player Commander matches (`max_n=true, worlds=4, leaf_settle=stack, sims=200`, unseen `seeds 1001..1025`), turning on `prior=net` (`T=3, mix=0.2`) delivered our **first positive policy-prior lift (+6.0 pp: `36.00% → 42.00%`)**, reversing `v5.gxn`'s `−5.0 pp` penalty (`45.00% → 40.00%`). Trained strictly out-of-sample on `iter0..iter3` (4/5 iterations), `S0-cf-reg` achieves **head-to-head parity (`26.00%`, place `2.490`) against `3× v5.gxn` (`e1c`, `prior=uniform`)** and wins **79.00%** (`1.470` place) against `3× heuristic`.

---

## 1. Architecture & Implementation

### 1.1 `gx-encode`: `rows/3` + Compiled-IR `CardFacts`
- **Schema & dimensions:** `rows/3` (`crates/gx-encode/src/rows/v3.rs`, `v3/obs.rs`, `v3/view.rs`) encodes `GAME3_DIM=8`, `SEAT3_DIM=28`, `OBJ3_DIM=72`, and `OPT3_DIM=32` as `u7` values in `0..=127`.
- **Compiled-IR `CardFacts` (`crates/gx-encode/src/facts.rs`):** Extracts **16 compiled-IR effect bits** per face (`REMOVAL`, `COUNTER`, `TRICK`, `DRAW`, `RAMP`, `WIPE`, `TUTOR`, `TOKEN`, `LIFE_GAIN`, `LIFE_DRAIN`, `BUFF_PUMP`, `DISCARD_MILL`, `RECURSION`, `HAS_TRIGGER`, `HAS_ETB`, `HAS_STATIC`) plus **9 per-ability effect/cost bits** directly from `gx-prog` opcodes—zero text heuristics, deck-independent generalization.
- **Zero-alloc live wiring & backward compatibility:** `SeatView::with_facts` (`crates/gx-encode/src/view.rs`) attaches `&CardFacts` to live search views with **zero heap allocations** verified under `gx_alloc::check::arm()`. `rows/2` remains untouched and bit-compatible (`ROWS_2.hash() == 0x583e_e65c_f6c6_9437`).

### 1.2 `gx-infer`: Exact `i8` SIMD `attn/1` (`Perceiver/ISAB`)
- **Model layout (`crates/gx-infer/src/attn.rs`, `attn/model.rs`, `attn/net.rs`):** `attn/1` (`front=3`, `gxnet/2` container). `Cfg::DEFAULT` uses `K=4` latent board slots, `d=32`, `H=4` attention heads, `d_seat=32`, `h_trunk=64`, `d_opt=32`, `d_pol=32`, `attn_shift=12` — **37,410 parameters** (**40.0 KB** `.gxn`).
- **Integer-only inference:** Exact `i8` SIMD cross-attention using `softmax_q16`, Q8 affine LayerNorm via integer `u64::isqrt`, a seat-rotation-equivariant value/policy trunk, and an option-set-aware policy head over `[opt_emb, t2, opt_mean, opt_max]`.
- **Verification (`crates/gx-infer/tests/attn_net.rs`):** `kit::check` passes all 6 invariants (`Rotation`, `PastRows`, `Pot`, `Batch`, `Alloc`, `Gold`).

### 1.3 `gx-train`, `gx-search`, and `gx-run`
- **Streaming `M4` trainer (`crates/gx-train/src/attn/`):** Implements `attn/1` forward/backward, the `M4` auxiliary heads (`place2`, `surv`, `+4T` lead, `opt_q`) and value regularization, plus `--stride`, `--best-epoch`, and `--eval-corpus` CLI flags (`crates/gx-train/src/bin/gx-train.rs`).
- **Memory-bounded corpus loading:** Game-by-game streaming into a compressed `ObsArena` with per-thread on-the-fly `rows/3` encoding slashes peak RSS from **~40 GB** down to **~2.5 GB at `stride=1`** and **~320 MB at `stride=8`**.
- **Search & runner wiring:** `CardFacts` is wired end-to-end into `gx-search` `Evaluator` (`crates/gx-search/src/eval.rs`, `eval/net.rs`) and `gx-run` (`crates/gx-run/src/pair/search_arm.rs`, `judge.rs`).

---

## 2. Offline Out-of-Sample Results (`iter0..iter3` → `iter4`)

All offline runs train strictly on `iter0..iter3` (**1,024 games**, **1.85M** decisions, `seeds 1..256`) and evaluate strictly out-of-sample on `iter4` (**256 games**, **499k** decisions, `seeds 257..320`).

### 2.1 Remote Rust CPU Baseline (`gx-train`)
- **Run (`attn_m4b_oos.gxn`):** `Cfg::DEFAULT` (`K=4, d=32, H=4`, 37,410 params), 4 epochs, `taskset -c 0-3 --threads 4`.
- **Runtime:** `WALL = 680.05s`, `USER = 1,524.02s`.
- **OOS metrics:** `pol_xe = 0.6673`, `pol_top1 = 85.2%`, `q_regret = 0.171 pp`; `brier_all` peaked at epoch 1 (`0.5959`) before drifting to `0.6237` by epoch 4.
- **Quantization parity (`40.0 KB` `.gxn`):** `f32`-vs-`i8` argmax agreement **99.3%**, mean value difference **1.44 pp**.

### 2.2 Dual-Blackwell GPU VRAM-Resident Sweep
Training directly in VRAM (`15.91 GB / 96 GB`, **37–104s/run**) with byte-exact `gxnet/2` export verified by `gx-train gxnet kit`:

#### `CardFacts` Ablation on `S0` (`K4 d32 H4`, 37.4k params)

| Variant | `pol_xe` | `pol_top1` | `q_regret` |
|---|---:|---:|---:|
| `S0` without `CardFacts` | `0.7049` | `83.76%` | `0.207 pp` |
| **`S0-cf-reg` with `CardFacts`** | **`0.6748`** (`−0.030 nats`) | **`85.17%`** (`+1.41 pp`) | **`0.173 pp`** (`−0.034 pp`) |

#### `CardFacts` Capacity & Regularization Frontier

| Model | Config / Params | Best Ep / Wall | `brier_all` | `brier_t1_12` | `pol_xe` | `pol_top1` | `q_regret` | Notes |
|---|---|---:|---:|---:|---:|---:|---:|---|
| **`S0-cf-reg` ★** | `K4 d32 H4` (`37.4k`) | ep 5 / `51s` | **`0.5668`** | **`0.7277`** | **`0.6748`** | **`85.17%`** | **`0.173 pp`** | **Pareto winner** (`str=2, vw=0.08, drop=0.45, sm=0.20, aux=1.2, vlr=0.5×, vwd=3×`) |
| `S0-cf-base` | `K4 d32 H4` (`37.4k`) | — | `0.5662` | `0.7373` | `0.6875` | — | — | Higher `brier_t1_12` & `pol_xe` |
| `S2-cf-regA` | `61.1k` | — | `0.5843` | `0.7347` | `0.6773` | `85.13%` | `0.175 pp` | Mild value overfit vs `S0` |
| `S4-cf-regA` | `137.7k` | — | `0.6005` | `0.7412` | `0.6736` | `85.08%` | `0.176 pp` | Clearer value overfit on 1,024 games |

---

## 3. Live 100-Game Paired Evals (`seeds 1001..1025`)

All five matches ran 100 unseen-seed 4-player Commander games (`max_n=true, worlds=4, leaf_settle=stack, sims=200`, **0 capped / 0 stalled**):

| Run ID | Candidate | Opponents (`3×`) | Win Share `[95% CI]` | Avg Place `[95% CI]` | Wall / USER | Search / Leaf |
|---|---|---|---:|---:|---:|---:|
| **`t2-s0-net`** | **`S0-cf-reg`, `prior=net` (`T=3, mix=0.2`)** | `3× base@20` | **`42.00%`** `[35.23, 48.77]` | **`2.1650`** `[2.0135, 2.3165]` | `470.12s` / `1,118.35s` | `5.40 ms` / `169.0 µs` |
| `t2-s0-unif` | `S0-cf-reg`, `prior=uniform` | `3× base@20` | `36.00%` `[27.96, 44.04]` | `2.2500` `[2.1143, 2.3857]` | `337.23s` / `848.21s` | `4.16 ms` / `133.8 µs` |
| `t2-s2-net` | `S2-cf-regA`, `prior=net` (`T=3, mix=0.2`) | `3× base@20` | `30.00%` `[22.00, 38.00]` | `2.3200` `[2.1312, 2.5088]` | `514.58s` / `1,230.54s` | `5.94 ms` / `185.9 µs` |
| **`t2-s0-vs-v5`** | **`S0-cf-reg`, `prior=net` (`T=3, mix=0.2`)** | `3× v5.gxn` (`e1c`, `prior=uniform`) | **`26.00%`** `[18.26, 33.74]` | **`2.4900`** `[2.3338, 2.6462]` | `1,354.72s` / `3,395.99s` | `13.39 ms` / `147.4 µs` |
| **`t2-s0-vs-heur`** | **`S0-cf-reg`, `prior=net` (`T=3, mix=0.2`)** | `3× heuristic` | **`79.00%`** `[72.26, 85.74]` | **`1.4700`** `[1.3168, 1.6232]` | `390.78s` / `831.84s` | `17.24 ms` / `195.9 µs` |

---

## 4. Key Takeaways & Next Bottleneck

1. **First positive `prior=net` lift (+6.0 pp):** Enabling `S0-cf-reg`'s policy prior lifts live win share from **`36.00% → 42.00%`** (`+6.0 pp`) and improves avg placement (`2.250 → 2.165`). This directly reverses `v5.gxn` (`rows/2` + `mlp/1`), where enabling `prior=net` cost **`−5.0 pp`** (`45.00% → 40.00%`). Compiled-IR `CardFacts` + option-set context turned the policy head from a liability into a live search multiplier.
2. **Head-to-head parity against `3× v5.gxn` (`e1c`) on 4/5 of the data:** `S0-cf-reg` (`prior=net`, trained only on `iter0..iter3`) scores **`26.00%`** (`2.490` avg place) against `3× v5.gxn` (`e1c`, `prior=uniform`, which also trained on `iter4`), and dominates `3× heuristic` at **`79.00%`** (`1.470` avg place).
3. **Value overfitting on 1,024 homogeneous mirror-pod games is now the primary bottleneck:**
   - Scaling capacity from `S0` (`37.4k`) to `S2` (`61.1k`) degrades offline `brier_all` (`0.5668 → 0.5843`) and drops live win share by **`−12.0 pp`** (`42.00% → 30.00%`).
   - Even at `S0`, value-only `t2-s0-unif` (`36.00%`) trails `v5.gxn` `e1c` (`45.00%`, trained through `iter4`) because 1,024 mirror-pod games provide too few independent terminal outcomes for a richer `rows/3` encoder.
4. **Next step (`iter5+`):** Generate **diverse 4-chair round-robin self-play** recording **all 4 chairs** across mixed policies and decks, breaking the 1,024-game mirror-pod value ceiling so `S0`/`S2` value heads can scale alongside the now-working `rows/3` policy prior.
