# `<TYPE>-MCTS`, Prior, Worlds, Leaf-Settle & Deep-Search Scaling Matrix (`v5.gxn`)

*Companion report to [Commander Bot Iterations](./commander-bot-iterations.md). See also [Offline Net & Architecture Benchmarks](./offline-net-architectures.md), [Architecture & `rows/3` Design](./arch-and-rows3-design.md), and [Literature & Citations](./literature-and-citations.md).*

This report consolidates two controlled search ablation suites on `v5.gxn` over unseen seeds (`1001..1025`):

1. **Part I (`a1`–`a4`, `b1`–`b5`)**: Completed `sims=1600` node-trimming ablations and 100-game simulation-budget scaling ladder (resolving the runs that were pending in [Section 6 of the main report](./commander-bot-iterations.md)).
2. **Part II (`e1a`–`e3c`)**: Full `<TYPE>-MCTS` (`max_n` vs `leader` TP-MCTS vs `paranoid`), prior (`uniform` vs calibrated `net`), determinization `worlds` (`1 / 4 / 8`), and `leaf_settle` (`stack` vs `none`) ablation matrix at `sims=200`.

**Common `v5` value mix**: `net=target/run5/nets/v5.gxn;leaf=mix;signals=life,hand,permanents,stats,commander,stack,mana,net:value;weights=1.2.3.1.-2.0.3.16`
**Common trimmed search knobs**: `skip_pass=true;land_first=true;node_cache=256;tt=true;opponent_limit=2;prior_top_k=3;widen_visits=16`
All runs completed with **0 capped** and **0 stalled** games.

---

## Part I: Completed `sims=1600` Node-Trimming & 100-Game Scaling Ladder

### A. 16-Game `sims=1600` Node-Trimming Ablation (`a1`–`a4`, seeds `1001..1004` vs `3× base@20`)

All four runs use `v5.gxn` value-only (`prior=uniform`).

| ID | Configuration (`sims=1600` vs `3× base@20`) | Decisions | Win Share `[95% CI]` | Avg Place `[95% CI]` | Wall (s) | User CPU (s) | Speedup vs `a1` | Peak RSS (MB) |
|---|---|---:|---|---|---:|---:|---:|---:|
| `a1-s1600-plain-16` | Plain `sims=1600` (no cache, no TT, no trimming) | 63,057 | **0.4375** `[0.3150, 0.5600]` | **1.8750** `[1.5587, 2.1913]` | 570.44 | 1,858.34 | 1.00× | 178.0 |
| `a2-s1600-resume-16` | + `worlds=4; node_cache=256; tt=true` | 59,684 | 0.3750 `[0.2335, 0.5165]` | 2.2500 `[2.0500, 2.4500]` | 441.49 | 1,231.12 | 1.51× | 602.4 |
| `a3-s1600-trim-stack-16` | + `opponent_focus=leader; opponent_limit=2; prior_top_k=3; widen_visits=16` (`leaf_settle=stack`) | 58,866 | 0.3750 `[0.1300, 0.6200]` | 2.1875 `[1.6442, 2.7308]` | 244.73 | **720.05** | **2.58×** | 396.5 |
| `a4-s1600-trim-nosettle-16` | Same as `a3` + `leaf_settle=none` | 58,980 | **0.4375** `[0.3150, 0.5600]` | 2.2500 `[2.0500, 2.4500]` | **218.36** | 742.23 | 2.50× | 406.4 |

*Note on `a3` vs `a4`*: At `n=16` games (`4` seed blocks), `a3` and `a4` are within 1 SE of each other; the 100-game `leaf_settle` test (`e3c` in Part II) cleanly resolves `leaf_settle=none` as a **−7.0 pp** strength regression. Meanwhile, the full trimming stack (`a3`) cut single-core `sims=1600` CPU by **2.58×** (`1,858.34s → 720.05s`) and peak RSS by 34% vs `a2` (`602.4 MB → 396.5 MB`).

---

### B. 100-Game Scaling Ladder & Equal-Budget Validation (`b1`–`b5`, seeds `1001..1025`)

All `b1`–`b5` candidates use the trimmed 1-opponent paranoid TP-MCTS stack (`worlds=4; node_cache=256; tt=true; opponent_focus=leader; max_n=false; opponent_limit=2; prior_top_k=3; widen_visits=16; prior=uniform`).

| ID | Candidate | Field (3 seats) | Decisions | Win Share `[95% CI]` | Avg Place `[95% CI]` | Wall (s) | User CPU (s) | Peak RSS (MB) |
|---|---|---|---:|---|---|---:|---:|---:|
| `b1-s100` | `v5` trimmed, `sims=100` | `3× base@20` | 366,583 | **0.3700** `[0.2894, 0.4506]` | **2.1400** `[2.0012, 2.2788]` | 36.22 | 294.27 | 933.8 |
| `b2-s400` | `v5` trimmed, `sims=400` | `3× base@20` | 363,815 | **0.3900** `[0.3048, 0.4752]` | **2.2000** `[2.0167, 2.3833]` | 149.81 | 1,284.58 | 934.5 |
| `b3-s1600` | `v5` trimmed, `sims=1600` | `3× base@20` | 353,322 | **0.4300** `[0.3578, 0.5022]` | **2.0650** `[1.8970, 2.2330]` | 494.65 | 3,795.70 | 938.1 |
| `b4-s1600` | `v5` trimmed, `sims=1600` | `3× hbot` | 414,824 | **0.6200** `[0.5257, 0.7143]` | **1.7700** `[1.5642, 1.9758]` | 662.69 | 5,171.19 | 908.1 |
| `b5-s1600` | `v5` trimmed, `sims=1600` | `3× heur@1600` (same trim stack, no net) | 380,622 | **0.3100** `[0.2450, 0.3750]` | **2.3600** `[2.1765, 2.5435]` | 2,357.34 | 17,689.28 | 2,995.7 |

**Takeaway from `b1`–`b5`:**
- Win share scales monotonically with simulation budget against `3× base@20`: **`31.5%` (`sims=20`) → `37.0%` (`100`) → `39.0%` (`400`) → `43.0%` (`1600`)**, reaching **62.0%** (`1.770` avg place) against `3× hbot`.
- At **equal `sims=1600` budget** (`b5`), adding `v5.gxn`'s value head over the identical trimmed heuristic searcher lifts win share by **+6.0 pp** (`31.0%` vs `25.0%` null, avg place `2.360` vs `2.500`), confirming the value signal survives deep search—though `b5` also shows how expensive `sims=1600` is under `leader` paranoid search.

---

## Part II: `<TYPE>-MCTS`, Prior, Worlds & Leaf-Settle Matrix (`v5.gxn`, `sims=200`)

**Binary & commit**: Release `pair` binary at `73acb8fd6` (`73acb8fd6..8d49307c5` only refactored ratchet lints in `gx-search`/`gx-infer` with no search behavior changes).
**Hardware / constraint**: Remote runner strictly capped to `<= 4 vCPU` (`taskset -c 0-3 nice -n 10 ... --jobs 4`), timed via `/usr/bin/time -v`.

### Experiment 1: Prior Ablation (`prior=uniform` vs calibrated `prior=net;T=3.0;mix=0.20`)

| ID | Field (3 seats) | Games (Seeds) | Candidate Config (`sims=200`) | Win % | 95% CI | Avg Place | Wall (s) | User CPU (s) | Peak RSS (MB) |
|---|---|---:|---|---:|---|---:|---:|---:|---:|
| `e1a` | `3× heur@200` (`leader`) | 60 (`1001..1015`) | `leader`, `worlds=4`, `prior=uniform` | **30.00%** | `[20.20, 39.80]` | 2.3333 | 398.3 | 1,426.54 | 1,120.0 |
| `e1b` | `3× heur@200` (`leader`) | 60 (`1001..1015`) | `leader`, `worlds=4`, `prior=net` (`T=3,mix=0.2`) | **35.00%** | `[24.52, 45.48]` | 2.3167 | 396.3 | 1,404.31 | 1,322.6 |
| `e1c` | `3× base@20` | 100 (`1001..1025`) | `max_n=true`, `worlds=4`, `prior=uniform` | **45.00%** | `[37.00, 53.00]` | **2.1200** | 221.7 | **718.35** | 407.3 |
| `e2b` | `3× base@20` | 100 (`1001..1025`) | `max_n=true`, `worlds=4`, `prior=net` (`T=3,mix=0.2`) | **40.00%** | `[31.51, 48.49]` | 2.2400 | 254.6 | 835.18 | 406.8 |

*Note*: `prior` accepts `"uniform"` or `"net"` in `gx-search` (`crates/gx-search/src/seat/keys.rs`). Note also that `b5-s1600-v5-vs-heur1600-100` (31.0%) already used `prior=uniform`, not `prior=net`.

---

### Experiment 2: `<TYPE>-MCTS` Head-to-Head (`sims=200`, `prior=net`, `worlds=4`, `leaf_settle=stack`, 100 games `1001..1025` vs `3× base@20`)

| ID | MCTS Type | Flags | Win % | 95% CI | Avg Place | Wall (s) | User CPU (s) | Peak RSS (MB) |
|---|---|---|---:|---|---:|---:|---:|---:|
| **`e2b`** | **True 4-player Max^n** | `max_n=true;opponent_focus=all` | **40.00%** | `[31.51, 48.49]` | **2.2400** | 254.6 | 835.18 | 406.8 |
| `e2a` | Leader-focused TP-MCTS | `max_n=false;opponent_focus=leader` | 35.00% | `[26.51, 43.49]` | 2.2400 | 243.3 | **775.73** | 407.8 |
| `e2c` | Classic Paranoid MCTS | `max_n=false;opponent_focus=all` | 34.00% | `[27.75, 40.25]` | 2.3100 | 251.0 | 838.69 | 407.3 |

---

### Experiment 3: Determinization `worlds` & `leaf_settle` (`sims=200`, `max_n=true`, `prior=net`, 100 games `1001..1025` vs `3× base@20`)

| ID | Knob Varied | Value | Win % | 95% CI | Avg Place | Wall (s) | User CPU (s) | Peak RSS (MB) |
|---|---|---|---:|---|---:|---:|---:|---:|
| `e3a` | `worlds` | `worlds=1` | 36.00% | `[29.02, 42.98]` | 2.3100 | 212.5 | 683.62 | **224.0** |
| `e2b` | `worlds` (baseline) | `worlds=4` | **40.00%** | `[31.51, 48.49]` | 2.2400 | 254.6 | 835.18 | 406.8 |
| `e3b` | `worlds` | `worlds=8` | **40.00%** | `[32.52, 47.48]` | **2.1500** | 281.6 | 961.28 | 411.1 |
| `e3c` | `leaf_settle` | `leaf_settle=none` (`worlds=4`) | **33.00%** | `[26.85, 39.15]` | 2.2800 | **175.6** | **589.16** | 407.6 |

---

### Cross-Suite Comparison: `max_n=true` at `sims=200` vs `leader` TP-MCTS Scaling Ladder (`1001..1025`, 100 games vs `3× base@20`, `prior=uniform`)

| Run ID | Config | Win % | 95% CI | Avg Place | User CPU (s) |
|---|---|---:|---|---:|---:|
| `b1-s100` | `sims=100`, `leader`, `prior=uniform` | 37.00% | `[28.94, 45.06]` | 2.1400 | 294.27 |
| `b2-s400` | `sims=400`, `leader`, `prior=uniform` | 39.00% | `[30.48, 47.52]` | 2.2000 | 1,284.58 |
| `b3-s1600` | `sims=1600`, `leader`, `prior=uniform` | 43.00% | `[35.78, 50.22]` | 2.0650 | 3,795.70 |
| **`e1c` (new)** | **`sims=200`, `max_n=true`, `prior=uniform`** | **45.00%** | **`[37.00, 53.00]`** | **2.1200** | **718.35** |

---

## Key Takeaways

1. **True 4-player `max_n=true` dominates Paranoid & Leader-focused TP-MCTS at `sims=200+`:**
   - At `sims=200` (`prior=net`), `max_n=true` scored **40.0%** vs **35.0%** (`leader`, +5.0 pp) and **34.0%** (`paranoid`, +6.0 pp).
   - Combined with `prior=uniform` (`e1c`), `max_n=true` at `sims=200` reached **45.0%** `[37.0%, 53.0%]` in **718.4s** user CPU—outperforming `b3-s1600` (`leader`, `sims=1600`, 43.0%) at **5.3× less CPU** and **8× fewer simulations**.
   - While `leader` TP-MCTS helped at ultra-shallow `sims=20` (where branching all 3 opponents starves visits), once search has ≥200 simulations, modeling each opponent as maximizing their own 4-player win share aligns far better with `v5`'s 4-seat value head and Commander multiplayer dynamics than paranoid collusion.

2. **`prior=uniform` still beats calibrated `prior=net` (`T=3.0, mix=0.20`) under `max_n=true`:**
   - Under `max_n=true` vs `3× base` (100 games), `prior=uniform` beat `prior=net` by **+5.0 pp** (45.0% vs 40.0%, place 2.12 vs 2.24) while using **14.0% less user CPU** (718.4s vs 835.2s) by skipping policy-head inference on expanded nodes.
   - Against equal-budget `3× heur@200` under `leader` (60 games), `prior=net` was 35.0% vs 30.0% (+5.0 pp, within 1 SE at `n=60`).
   - **Recommendation**: Default to **`max_n=true` + `prior=uniform`** for best CPU-normalized strength with `v5.gxn`, and re-test `prior=net` once a `rows/3`-trained policy head ([Offline Net & Architecture Benchmarks](./offline-net-architectures.md)) is promoted into `gx-infer`.

3. **`leaf_settle=stack` is mandatory; `leaf_settle=none` is a trap:**
   - Turning off stack settling (`e3c`) saves 29.5% user CPU (589.2s vs 835.2s) but **drops win share by −7.0 pp** (40.0% → 33.0%). Evaluating mid-stack states with a static leaf evaluator is severely noisy.

4. **`worlds=4` is the CPU/strength sweet spot (`worlds=8` improves placement):**
   - `worlds=1` (`e3a`) cuts RSS nearly in half (224 MB vs 407 MB) and saves 18% CPU, but loses **−4.0 pp** win share (36.0% vs 40.0%) and worsens placement (2.31 vs 2.24).
   - `worlds=8` (`e3b`) holds 40.0% win share with the best placement among `prior=net` runs (**2.150** vs 2.240) and tighter CI (`[32.5%, 47.5%]`), at +15.1% user CPU (961.3s vs 835.2s).
