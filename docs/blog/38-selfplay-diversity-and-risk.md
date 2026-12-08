# Richer self-play, variable search depths, and testing a fast-crush risk signal

*Building a bot · part 18 of 18*

In [Article 36](36-commander-nets-results.md), we tracked five mirror-pod generations and watched
`S0-cf-reg` reach `42.0%` against three baseline searchers. A seed audit then exposed a quiet
bottleneck: `--rotations 4` ran four identical shuffles per seed in a mirror pod, so `1,024` raw
games held only `256` unique deck orders. This article journals four new zero-allocation self-play
knobs (`--rotations`, `temp`, `noise`, `sims_pool`), a `512`-game unique corpus (`iter5`) built in
`29` minutes wall, an eight-model Blackwell sweep over `768` unique games testing a post-turn-5
"crush fast" risk signal, and seven live `100`-game `max_n` arena evaluations.

> **The short version**
>
> - Four zero-allocation knobs landed on `side/richer-selfplay`: `--rotations 1` (four times as
>   many unique seeds per unit CPU), root visit temperature (`temp`), deterministic Dirichlet(1)
>   root prior noise (`noise`), and per-decision variable search depth (`sims_pool`, e.g.
>   `25/25/50/100/250/500`).
> - Together with the bit-exact Stage 1 entity cache (`side/stage1-cache`, `98.40%` hit rate),
>   `iter5` produced **`512` truly unique games** (`729,081` samples, `0` capped, `0` stalled) in
>   **`29m 01s` wall** (`6,882.1s` single-core `USER`, `13.4s USER / game`) across a mirror shard
>   (`iter5a`) and a mixed four-policy pod with `500`-sim spikes (`iter5b`).
> - Training on **`768` unique games** (`1,190,988` samples) unlocked model capacity offline:
>   **`S2-iter5-V0`** (`61.1k` params) set new all-time value records (`0.5626` Brier, `0.7218`
>   T1–12 Brier, `54.78%` top-1), while **`M2-rich-iter5-V7a`** (`48.6k` ISAB) set new policy
>   records (`0.6661` cross-entropy, `85.62%` top-1, `0.160 pp` Q-regret).
> - Testing the EDH "crush fast" risk signal (`V7a-crush-post5`, discounting turns past turn 5
>   toward `0.25` by `0.90^dt`) revealed a sharp negative result in live `max_n` search: shrinking
>   the four-seat simplex toward `0.25` cut mid-game `net:value` amplitude by ~`65%`, muting the
>   net inside `leaf=mix` (`34.0%` vs `38.0%` on `S0`; `26.0%` vs `34.0%` on `S2`).
> - Recording policy targets from `25`-sim fast moves alongside `250`/`500`-sim deep moves also
>   softened live `200`-sim play (`38.0%` vs `42.0%` against `3x base@20`; `21.0%` head-to-head
>   against `3x S0-cf-reg`)—the classic KataGo playout-cap lesson: train policy targets only on
>   full-depth decisions, while fast moves diversify game states and value targets.

<div class="stats cols3">
  <div><strong>512 unique</strong><span>iter5 self-play games in 29m 01s wall (0 capped, 0 stalled)</span></div>
  <div><strong>0.5626 Brier</strong><span>S2-iter5-V0 all-time OOS value best on 768 unique games</span></div>
  <div><strong>0.160 pp</strong><span>M2-rich-iter5-V7a all-time OOS policy Q-regret best</span></div>
</div>

## 1. Why mirror-pod rotations stalled, and four knobs to break symmetry

In `iter0` through `iter3`, `pair` ran every seed across all four seat rotations (`--rotations 4`).
In an evaluation against three distinct opponents, four rotations cancel seat bias; in a
four-identical-seat mirror pod, all four rotations replay the exact same four shuffles with a
deterministic search tree. Out of `1,024` recorded games, only `256` were distinct deck orders.

We added four composable, zero-allocation controls to `gx-run` and `gx-search`
(`side/richer-selfplay`, commit `ffe7ba1a9`, verified under `gx_alloc::check::arm()`):

| Knob | Crate | Range & default | What it does |
|---|---|---|---|
| `--rotations N` | `gx-run` | `1..=4`, default `4` | Runs `N` seat rotations per seed (`1` gives `4x` unique shuffles per CPU-hour) |
| `temp` | `gx-search` | `0.0..=10.0` (Q16), default `0` | Samples root action proportionally to `N_i^(1/T)` and bypasses `stop_early` |
| `noise` | `gx-search` | `0.0..=1.0` (Q16), default `0` | Mixes deterministic `Exp(1)` / Dirichlet(1) exploration noise into root priors |
| `sims_pool` | `gx-search` | `1..=8` positive `u32`s, default off | Draws per-decision search depth from a `/` pool (e.g. `25/25/50/100/250/500`) |

`sims_pool` reserves scratch capacity for `max(pool)` once at seat construction and hashes the
decision seed deterministically to pick each move's simulation budget—implementing playout-cap
randomization without a single hot-path heap allocation.

![Self-play diversity knobs and corpus scaling](img/38-selfplay-knobs.svg)

## 2. Generating `iter5`: 512 unique games in 29 minutes wall

With the Stage 1 entity cache (`side/stage1-cache`, `98.40%` real-game hit rate) and
`--rotations 1 --train-all-seats`, we generated two disjoint `256`-seed shards on four CPU cores
(`taskset -c 0-3 --jobs 4`), writing directly to NVMe:

| Shard | Seeds | Pod composition | Depth pool (`sims_pool`) | `temp` / `noise` | Samples | Wall | Single-core `USER` |
|---|---|---|---|---|---|---|---|
| `iter5a` | `2001..2256` | `4x S0-cf-reg` mirror | `25/25/25/25/50/100/250` | `0.65` / `0.20` | `358,416` | `12m 05s` | `2,873.8s` (`11.2s/g`) |
| `iter5b` | `2257..2512` | Mixed 4-policy pod (`S0`, `V1`, `V6`, `v5`) | Seat 0 up to `500`; Seats 1–2 `250`; Seat 3 `100` | `0.45–0.60` / `0.15–0.20` | `370,665` | `16m 56s` | `4,008.3s` (`15.7s/g`) |
| **Total** | **`512` seeds** | **Mirror + heterogeneous 4-net pod** | **`25` to `500` sims** | **Active on all seats** | **`729,081`** | **`29m 01s`** | **`6,882.1s` (`13.4s/g`)** |

Zero games capped or stalled across all `512` games (`2,083,856` total decisions). Converting both
`.gxtrain` shards to `rows/3` tensors and metadata on NVMe took `5.5s` (`66.19M` objects, `4.40M`
options). Deduplicating `iter0..3` (`game_id % 4 == 0`, `256` unique games) and concatenating
`iter5` gave **`768` unique training games (`1,190,988` samples)** in VRAM, evaluated against the
deduplicated `iter4` holdout (`64` unique games, `124,848` samples).

## 3. Designing and testing an EDH "crush fast" risk signal

In real four-player Commander games, extending a winning position past turn five invites board
wipes, combo steals, and three-on-one table swings. Taking a shorter, higher-certainty kill line
should beat coasting through extra turns.

To test whether training targets can encode that urgency without adding second-place comfort
credit (keeping pure `1/0/0/0` win-only outcomes), we swept two time-discounted value targets on
dual RTX PRO 6000 Blackwell GPUs alongside `V0` (pure win-only) and `V1` (`[70, 20, 7, 3]`):

- **`V7a-crush-post5`**: starts from `base = 0.75 * outcome + 0.25 * root` and discounts remaining
  turns past turn 5 toward `0.25` by `0.90^dt`, where `dt = max(0, end_turn - max(turn, 5))`.
- **`V7b-crush-all`**: same simplex pull toward `0.25`, using `0.93^(end_turn - turn)` from turn 1.

All eight models trained in `3m 03s` wall across both GPUs (`20.71 GB` VRAM). `S2-iter5-V0`
(`61.1k`) set new all-time value records (`0.5626` Brier, `0.7218` T1–12 Brier, `54.78%` top-1),
while `M2-rich-iter5-V7a` (`48.6k` ISAB) set new policy records (`0.6661` cross-entropy,
`85.62%` top-1, `0.160 pp` Q-regret).

<details>
<summary>Full 8-model Blackwell GPU sweep table (768 unique train games, 64 unique holdout games)</summary>

| Model | Params | Target | `brier_all` | `brier_t1_12` | `rank_all` | `rank_t1_12` | `top1` | `pol_xe` | `pol_top1` | `q_regret` |
|---|---|---|---|---|---|---|---|---|---|---|
| `S0-cf-reg` (`256` uniq) | `37.4k` | `V0` | `0.5678` | `0.7285` | — | — | — | `0.6746` | `85.15%` | `0.174 pp` |
| **`S2-iter5-V0`** | `61.1k` | `V0` | **`0.5626`** | **`0.7218`** | `80.31%` | `61.01%` | **`54.78%`** | `0.6717` | `85.31%` | `0.171 pp` |
| `S0-iter5-V0` | `37.4k` | `V0` | `0.5660` | `0.7228` | `79.96%` | `60.68%` | `53.99%` | `0.6695` | `85.16%` | `0.172 pp` |
| `S0-iter5-V1` | `37.4k` | `V1` | `0.5979` | `0.7250` | **`80.36%`** | **`63.15%`** | `53.47%` | `0.6682` | `85.29%` | `0.166 pp` |
| `S2-iter5-V7a` | `61.1k` | `V7a` | `0.7059` | `0.7472` | `78.91%` | `59.78%` | `52.36%` | `0.6691` | `85.22%` | `0.171 pp` |
| `S0-iter5-V7a` | `37.4k` | `V7a` | `0.7023` | `0.7469` | `77.32%` | `61.08%` | `49.16%` | `0.6710` | `85.15%` | `0.170 pp` |
| `S0-iter5-V7b` | `37.4k` | `V7b` | `0.6872` | `0.7477` | `77.61%` | `58.16%` | `48.56%` | `0.6703` | `85.20%` | `0.171 pp` |
| `S4-iter5-V7a` | `137.7k` | `V7a` | `0.7153` | `0.7478` | `77.43%` | `56.04%` | `50.24%` | `0.6714` | `85.40%` | `0.171 pp` |
| **`M2-rich-iter5-V7a`** | `48.6k` | `V7a` | `0.6924` | `0.7468` | `76.32%` | `59.31%` | `53.18%` | **`0.6661`** | **`85.62%`** | **`0.160 pp`** |

</details>

Two scaling results jump out immediately:

1. **Capacity unlocked at `3x` unique games.** On `256` unique games, `S2` (`61.1k`) overfit and
   trailed `S0`. On `768` unique games, `S2-iter5-V0` beat `S0-iter5-V0` on every value metric
   (`0.5626` Brier, `0.7218` T1–12 Brier, `54.78%` top-1).
2. **Every `iter5` checkpoint beat `S0-cf-reg` on policy**, led by `M2-rich-iter5-V7a` (`0.6661`
   cross-entropy, `85.62%` top-1, `0.160 pp` regret) and `S0-iter5-V1` (`0.166 pp` regret).

![768-game scaling and live arena results](img/38-scaling-and-risk.svg)

## 4. Live `100`-game `max_n` arena results: two sharp negative findings

Offline metrics never get the final word. We ran seven `100`-game live `max_n` evaluations
(`seeds 1001..1025`, `--rotations 4`, `sims=200`, `worlds=4`, `leaf_settle=stack`, `prior=net`,
`0` capped, `0` stalled): five against `3x base@20` and two head-to-head against `3x S0-cf-reg`.
`S0-iter5-V0` led the new batch against `3x base@20` at `38.00%` (`S0-iter5-V1` `37.00%`,
`2.1900` place), while both `V0` and `V1` scored `21.00%` head-to-head against `3x S0-cf-reg`
(`2.5300` and `2.4900` place, spanning the `25%` null).

<details>
<summary>Full 7-run live 100-game max_n arena table (seeds 1001..1025, 4 rotations)</summary>

| Candidate | Opponent | Win share (95% t-CI) | Mean place | Decisions | Wall / `USER` |
|---|---|---|---|---|---|
| `S0-cf-reg` (`run5` champ) | `3x base@20` | `42.00%` | `2.1650` | — | — |
| `S0-iter5-V0` | `3x base@20` | `38.00%` `[30.63%, 45.37%]` | `2.2650` | `348,145` | `3m 03s` / `577.3s` |
| `S0-iter5-V1` | `3x base@20` | `37.00%` `[26.63%, 47.37%]` | `2.1900` | `342,722` | `2m 59s` / `584.5s` |
| `S0-iter5-V7a` | `3x base@20` | `34.00%` `[25.64%, 42.36%]` | `2.3150` | `356,012` | `3m 16s` / `623.5s` |
| `S2-iter5-V0` | `3x base@20` | `34.00%` `[27.42%, 40.58%]` | `2.3400` | `360,814` | `3m 47s` / `723.5s` |
| `S2-iter5-V7a` | `3x base@20` | `26.00%` `[18.42%, 33.58%]` | `2.4300` | `352,818` | `3m 22s` / `682.3s` |
| `S0-iter5-V0` | `3x S0-cf-reg` | `21.00%` `[16.12%, 25.88%]` | `2.5300` | `391,500` | `12m 04s` / `2,378.1s` |
| `S0-iter5-V1` | `3x S0-cf-reg` | `21.00%` `[15.29%, 26.71%]` | `2.4900` | `384,882` | `11m 30s` / `2,278.3s` |

</details>

Both gaps trace directly to two clean, fixable mechanisms:

1. **Why `V7a-crush-post5` lost `−4 pp` on `S0` and `−8 pp` on `S2`:** shrinking the four-seat
   probability simplex toward `0.25` by `0.90^dt` shrinks mid-game `net:value` contrast by ~`65%`
   (`0.90^10 = 0.35`). Inside `leaf=mix` (where `net:value` carries fixed weight `16` alongside
   hand-written heuristic signals), compressing the net's output amplitude simply **mutes the
   neural net relative to the heuristic**. Worse, games got slightly *longer* (`356,012` decisions
   vs `342,722` for `S0-iter5-V1`). A fast-crush risk signal must preserve full win-probability
   contrast—either via a separate auxiliary `turns_left` head or an explicit search-side urgency
   bonus on winning lines—never by shrinking the probability simplex toward uniform.
2. **Why `iter5` trailed `S0-cf-reg` in `200`-sim live play despite beating it offline:** `57%`
   of decisions in `iter5a` ran at `25` sims with `worlds=2`, `temp=0.65`, and `noise=0.20`, and
   `pair --train-record` recorded **every** decision's root visit distribution into `pol.f32`.
   In KataGo's playout-cap randomization, fast (`25`-sim) moves advance the game cheaply to
   diversify states and value targets, while **only full-depth (`200`–`500` sim) decisions** write
   policy targets. Mixing `25`-sim visit counts into the policy target diluted high-sim move
   quality.

## 5. What comes next

The path forward from these two findings is concrete:

- **Gate policy recording on full-depth searches** (`sims >= threshold`, e.g. `200+`) so `25`-sim
  fast moves diversify game trees without polluting `pol.f32`.
- **Replace simplex compression with an explicit urgency signal:** keep `V0`/`V1` calibrated on the
  full `[0, 1]` simplex and predict `turns_left` as an auxiliary head (or apply a small turn-depth
  urgency tie-breaker inside `max_n` backup) to crush opponents quickly without muting `net:value`.
- **Expand to 16-deck Bloomburrow + fixed round-robin pods** using `--rotations 1` and
  `sims_pool`, so `S2` (`61.1k`) and `M2-rich` (`48.6k`) translate their offline scaling gains
  into live arena strength.

<details>
<summary>Repro commands and branch map</summary>

- Code branch (pushed): `origin/side/richer-selfplay` (`ffe7ba1a9`, `+639 / -24` lines across
  `gx-search` and `gx-run`) and `origin/side/stage1-cache` (`6b1bedf7e`, bit-exact Stage 1 cache).
- Self-play corpus (NVMe): `target/iter5/iter5a.gxtrain` (`256` mirror games, seeds `2001..2256`)
  and `target/iter5/iter5b.gxtrain` (`256` mixed-pod games, seeds `2257..2512`).
- Sweep script & results: `.spike/gpu-lab/run_iter5_sweep.py`, `.spike/gpu-lab/iter5_results.json`,
  and `.spike/gpu-lab/nets_iter5/*.gxn`.
- Live arena logs: `target/eval_iter5/*-vs-{base,champ}.{json,log}`.

</details>
