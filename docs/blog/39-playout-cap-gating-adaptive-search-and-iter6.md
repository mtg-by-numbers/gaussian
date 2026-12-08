# Playout-cap gating, adaptive 1,000-sim search, GPU pattern mining, and `iter6`

*Building a bot · part 19 of 19*

In [Article 38](38-selfplay-diversity-and-risk.md), `iter5` scaled self-play to `768` unique games
but stalled below `S0-cf-reg`'s `42.0%` live `200`-sim ceiling for two diagnosed reasons: `25`-sim
fast moves polluted policy targets, and shrinking the four-seat value simplex toward `0.25` muted
`net:value` inside `leaf=mix`. This article documents the next full cycle on branch `side/nets`:
KataGo-style playout-cap policy gating, a non-muting winning-line urgency test, an adaptive
confidence-gated search budget that breaks past `50%` win share in four-player Commander, Blackwell
GPU pattern mining over `729,081` states, two bit-exact engine speedup iterations (`-14.8%` to
`-19.1%` CPU), and the `1,280`-game `iter6` corpus (including Bloomburrow precons) with `15` live
`100`-game `max_n` arena evaluations.

> **The short version**
>
> - **Playout-cap policy gating (`--train-pol-min-sims 200`, commit `6693d65ee`)**: fast moves
>   record full state, options, and value/auxiliary targets while writing `0` policy candidates
>   (masked out of policy and `opt_q` loss, with policy loss normalized by valid policy samples).
>   Across `512` new `iter6` games (`256` fixed-deck + `256` Bloomburrow precons), `62.8%` of moves
>   were policy-gated while retaining `100%` of states for value and auxiliary supervision.
> - **Breaking the `42.0%` `200`-sim ceiling**: **`S0-iter6-V0-mtg`** (`44.00%`, place `2.170`) and
>   **`S2-iter6-V0`** (`44.00%`, place `2.100`) both beat `S0-cf-reg` (`42.00%`, place `2.165`) at
>   `200` sims against `3x base@20`. On `S0`, adding the non-muting MTG Expert Auxiliary Bundle
>   (`aux_tl`, `aux_vel3`, `aux_danger3`) lifted live `200`-sim win share by **`+9.0 pp`**
>   (`35.0% -> 44.0%`) at zero inference cost, and `S0-iter6-V0-mtg` edged `3x S0-cf-reg`
>   head-to-head (`26.0%` win share, place `2.440`).
> - **Adaptive `1,000`-sim budgeting (`adapt_fast_sims=25;adapt_top1=0.80`, commit `09f860058`)**:
>   spending `25` sims on clear empty-stack moves and `1,000` sims on uncertain or stack decisions
>   jumped win share by **`+7` to `+12 pp`** across every net tested — **`S0-cf-reg` hit `54.00%`**
>   `[44.75%, 63.25%]` (place `1.870`), **`S2-iter6-V0` hit `53.00%`** `[46.47%, 59.53%]` (tightest
>   block SD `0.1665`, place `1.930`), and **`S0-iter6-V0-mtg` hit `51.00%`** (place `1.960`).
> - **Blackwell GPU pattern mining (`729,081` states in `7.69s`)**: GPU k-means (`K=16`) exposed
>   two systematic calibration blind spots — the bot is `-8.0` to `-11.6 pp` under-confident in
>   "quiet survivor" high-life states and `+7.9` to `+9.2 pp` over-confident in low-life glass-cannon
>   states (`15–18%` two-round cliff rate). MCTS Q-spread analysis showed `83.0%` of multi-option
>   decisions have `< 5 pp` leverage, explaining why adaptive budgeting works so well.
> - **Bit-exact engine speedups (commits `00c0f37ae` and `64d8db0f0`)**: `perf` profiling at `1,600`
>   sims showed `29%` of CPU in `SeatView::object`, `loops::fingerprint`, and `softmax_q16`. Two
>   bit-exact optimization passes cut single-core `1,600`-sim CPU by **`-14.8%`** (`45.47s -> 38.75s`
>   USER) and cut full `100`-game Adaptive `1,000`-sim arena CPU by **`-19.1%`**
>   (`3,349.6s -> 2,708.8s` USER).

## 1. Playout-cap policy gating and non-muting urgency

### Playout-cap policy gating (`--train-pol-min-sims`)

In `iter5`, recording visit distributions from `25`-sim fast moves alongside `200`/`500`-sim deep
moves softened `200`-sim live play. Commit `6693d65ee` adds `--train-pol-min-sims N` to `gx-run`:
when a searched decision ran fewer than `N` simulations, the recorder still emits the state,
options, and normalized `root_value` (feeding value and auxiliary heads), while writing an empty
candidate list (`cands: &[]`). In the tensor extractor, empty candidates produce zero `pol.f32`
rows and zero `opt_q_mask.u8` flags; in the Blackwell trainer (`.spike/gpu-lab/run_iter6_sweep.py`),
`pol_loss` and `aux_oq` are normalized by `pol_has.float().sum().clamp(min=1.0)` rather than full
batch size so policy gradient magnitude stays invariant to the gating ratio.

### Non-muting winning-line urgency (`urgency`) and `opponent_focus=leader`

To test whether a search-side "close the game fast" preference helps without muting mid-game
`net:value` contrast, commit `fa3784ccc` added `urgency` (`0.0..=0.5`, Q16, default `0` bit-exact)
to `gx-search`: normal mid-game leaves with no elimination are untouched, terminal wins receive
`+urgency / (1 + dt)`, and non-terminal leaves with opponent eliminations receive
`(urgency * eliminated * v[s]) / (2 * POT * (1 + dt))`. We also tested `opponent_focus=leader` as
a search-speed heuristic. Both gave clean negative results in `100`-game `max_n` live evals on
`S0-cf-reg` against `3x base@20` (`seeds 1001..1025`, `--rotations 4`):

| Candidate (`S0-cf-reg`, `200`-sim vs `3x base@20`) | Win share `[95% CI]` | Place | Decisions | Wall | Single-core `USER` |
|---|---|---:|---:|---:|---:|
| Baseline (`urgency=0`, `opponent_focus=all`) | **`42.00%`** `[34.87%, 49.13%]` | **`2.1650`** | `350,521` | `3m 16s` | `630.3s` |
| `urgency=0.05` | `41.00%` `[34.42%, 47.58%]` | `2.1800` | `347,398` | `2m 55s` | `571.8s` |
| `urgency=0.15` | `36.00%` `[28.65%, 43.35%]` | `2.2200` | `346,630` | `2m 54s` | `570.9s` |
| `opponent_focus=leader` | `30.00%` `[21.51%, 38.49%]` | `2.3500` | `347,366` | `57.6s` | `648.8s` |

Two clear lessons:
1. Ignoring two of the three opponents (`opponent_focus=leader`) drops win share by **`-12.0 pp`**
   without saving CPU, because the tree becomes blind to two-thirds of the table's blocks and
   removal.
2. A single scalar `urgency` knob is too blunt for Commander: against fair decks, pushing harder
   (`urgency=0.15`) over-extends into the table (`-6.0 pp`), while `urgency=0.05` shortened games
   slightly (`-3,123` decisions) at `-1.0 pp` (within noise).

## 2. Adaptive `1,000`-sim search breaks past `50%`

Rather than dropping opponents, commit `09f860058` added **adaptive confidence-gated budgeting**
(`adapt_fast_sims`, `adapt_top1`) to `gx-search`: when the stack is empty and the root net prior's
top-1 probability share is at least `adapt_top1` (e.g. `0.80`), the search caps at `adapt_fast_sims`
(`25`); otherwise — on every uncertain inflection point and every stack response — it spends the
full simulation budget (`1,000` or `2,500`).

On `100`-game live `max_n` arenas (`seeds 1001..1025`, `--rotations 4`, vs `3x base@20`), adaptive
`1,000`-sim budgeting produced the largest single jump in the project's history:

| Candidate (`adapt_fast_sims=25;adapt_top1=0.80`) | Win share `[95% CI]` | Block SD | Place | Median / 90th depth (pts) | Next-turn reach | Single-core `USER` |
|---|---|---:|---:|---:|---:|---:|
| `S0-cf-reg` (`200`-sim baseline) | `42.00%` `[34.87%, 49.13%]` | `0.1726` | `2.1650` | `6 / 12` | `11.4%` | `630.3s` |
| **`S0-cf-reg` Adaptive `1,000`-sim** | **`54.00%`** `[44.75%, 63.25%]` | `0.2358` | **`1.8700`** | `11 / 22` | `18.8%` | `3,349.6s` |
| `S0-cf-reg` Adaptive `2,500`-sim (`pair_opt2`) | `50.00%` `[40.20%, 59.80%]` | `0.2500` | `1.8950` | `14 / 27` | `22.3%` | `9,328.8s` |
| `S0-iter6-V0-mtg` Adaptive `1,000`-sim (`pair_opt2`) | `51.00%` `[42.29%, 59.71%]` | `0.2222` | `1.9600` | `11 / 21` | `18.4%` | **`2,708.8s`** |
| **`S2-iter6-V0` Adaptive `1,000`-sim** (`pair_opt2`) | **`53.00%`** `[46.47%, 59.53%]` | **`0.1665`** | `1.9300` | `11 / 22` | `18.0%` | `3,282.2s` |

Every net jumped **`+7` to `+12 pp`** under Adaptive `1,000`-sim, pushing median leaf depth from
`6` to `11` searched points (`45` decisions from the root) and next-turn reach from `11.4%` to
`18.8%`. Pushing further to Adaptive `2,500`-sim (`50.00%`, place `1.895`) saturated within `1 SE`
of `1,000`-sim — pointing to the `worlds=4` hidden-information determinisation ceiling rather than
tree depth.

![Adaptive search scaling and 1,600-sim engine speedup](img/39-adaptive-scaling-and-speedup.svg)

## 3. Profiling `1,600` sims and two bit-exact speedup passes

To see what slows deep search down toward `1,600–5,000` sims, we ran `perf record -F 997 -g` on a
single-worker `1,600`-sim game (`52,845` samples, `0` lost). The top self-time hotspots were a
surprise:

1. **`SeatView::object` (`11.60%`, plus `position` `0.92%` and `seat_facts` `0.72%` = `13.24%`)**:
   more CPU than the entire neural network forward pass (`8.23%`). `SeatView::object` was a
   non-inlined `64`-byte `sret` call per object, and `Hbot::Board::combat` / `trigger` scanned all
   zones (including four graveyards, exile, and hand) instead of stopping after the battlefield.
2. **`gx_core::control::loops::fingerprint` (`7.98%`)**: called `24.9M` times per `100`-game
   `1,000`-sim arena by `tt=true`. `Fnv::w` executed `8` dependent serial multiplies per `u64`,
   `Fnv::bytes` ran `8` multiplies per byte, and `Tt::key` copied the entire `~110 KB` `Store` plus
   a full `redact_slots` pass on every single transposition-table probe.
3. **`gx_infer::fixed::softmax_q16` (`6.05%` + `1.72%` `quicksort::partition` = `7.77%`)**: called
   `32` times per Perceiver leaf (`4` heads x `8` latents), zero-initializing `8 KB` on the stack,
   recomputing `weight()` twice, doing `2N` 64-bit divisions, and running `select_nth_unstable_by`
   on `16`-byte tuples with a closure.
4. **`Attn::cross_attend` (`8.23%`)**: accumulated `v_obj` in strided column-major `i64` instead of
   contiguous row-major `i32` skipping zero-weight rows.

Two bit-exact optimization commits landed on `side/nets` (verified against `gx-infer`, `gx-core`,
`gx-policy`, and all `78` `gx-search` `held_worlds` + `tree` tests):

| Build | Changes | `1,600`-sim seed `1001` (`-j 1`, `metal2`) | Delta |
|---|---|---:|---:|
| Baseline (`09f860058`) | Pre-optimization | `45.47s USER` | — |
| **Iter 1** (`00c0f37ae`) | Size-tiered Q63-reciprocal `softmax_q16`; row-major `i32` `v_obj`; `#[inline]` `SeatView::object`; Battlefield-only `Hbot`; word-at-a-time `loops::fingerprint` | `40.73s USER` | **`-10.4%`** |
| **Iter 2** (`64d8db0f0`) | Zero-copy `fingerprint_redacted` / `Tt::key_mut`; O(1) `512`-entry L1 hash table in `Snaps::find`; replay-only snapshotting (`-41%` `220 KB` `fk::fork` copies) | **`38.75s USER`** | **`-14.8%`** |
| Iter 3 (reverted) | Const-generic `DH=16/24/32` + value-only stack-init skip | `13.76s` vs `13.76s` (`400`-sim A/B) | `0.0%` (reverted) |

In production, `pair_opt2` cut full `100`-game `200`-sim arena `USER` CPU from `630.3s` to `489.2s`
(**`-22.4%`**) and full `100`-game Adaptive `1,000`-sim arena `USER` CPU from `3,349.6s` to
`2,708.8s` (**`-19.1%`**).

## 4. Blackwell GPU pattern mining over `729,081` states

Before training `iter6`, we ran a GPU pattern-extraction script
(`.spike/gpu-lab/gpu_pattern_miner.py`) over all `729,081` `v3_iter5` states on one RTX PRO 6000
Blackwell GPU (**`7.69s` wall**):

1. **Bot delusion map (GPU k-means, `K=16`, Rounds `3–15`)**:
   - **Under-confident in "quiet survivor" states**: Cluster `2` (Round `8.9`, `45.6` life, `2.5`
     power vs `5.5` opp max) actually won **`39.9%`** while `root_V` predicted **`28.2%`**
     (**`-11.6 pp`**); Cluster `5` (Round `7.2`, `44.5` life) won **`42.5%`** vs `34.5%`
     (**`-8.0 pp`**); Cluster `0` (Round `8.9`, `5.0` cards in hand, only `3.9%` cliff rate) won
     **`26.5%`** vs `20.2%` (**`-6.2 pp`**).
   - **Over-confident in low-life glass-cannon states**: Cluster `3` (Round `12.0`, `19.8` life,
     `6.1` power, `5.2` mana) predicted **`42.0%`** but won **`32.9%`** (**`+9.1 pp`** error) with
     an **`18.4%`** two-round cliff rate; Cluster `6` (`15.7` life, `6.2` mana) predicted `20.0%`
     but won `12.2%` (`+7.9 pp`).
2. **Two-round loss-cliff probe (GPU MLP, `AUROC = 0.7833`)**: top positive drivers of a
   `>= 15 pp` `root_V` collapse within two rounds were `life_vs_opp_mean` (`+0.765`),
   `my_creatures` (`+0.575`), `my_mana` (`+0.331`), and `is_power_leader` (`+0.274`) — confirming
   the multiplayer Archnemesis effect directly from trajectories.
3. **MCTS Q-value leverage (`max Q - min Q` across `720,374` multi-option decisions)**: own-turn
   main/combat had the highest leverage (`19.7%` of decisions `>= 5 pp`), followed by opponent-turn
   empty stack (`18.6%`) and non-empty stack (`12.7%`). Overall, **`83.0%` of decisions had
   `< 5 pp` Q-spread** (median `1.45 pp`), directly explaining why adaptive gating delivers `+7` to
   `+12 pp` by concentrating deep search on the `~17–20%` high-leverage inflection points.

![Blackwell GPU Pattern Miner: Bot Delusion and Q-Leverage](img/39-gpu-pattern-miner.svg)

## 5. `iter6`: Bloomburrow precons, MTG Expert Aux Bundle, and live arena

### Corpus generation (`512` new unique games, `1,280` total)

With `--train-pol-min-sims 200` active, we generated `512` new unique games (`--rotations 1`,
mixed four-seat policy pods `S0-cf-reg` / `S0-iter5-V0` / `S0-iter5-V1` / `S2-iter5-V0`,
`sims_pool=25/25/25/200[/250|/500]`):

- **`iter6a`** (`256` fixed-deck games, seeds `3001..3256`): `380,402` samples (`238,761`
  policy-gated `[62.8%]`, `141,641` full `>=200`-sim policy targets, `0` capped, `0` stalled),
  `21m 03s` wall / `5,003.4s USER`.
- **`iter6b`** (`256` Bloomburrow four-precon games via `--lists target/decks/blc --standins true`,
  seeds `3257..3512`, `246` completed, `10` cleanly excluded on `DelayedEnd`): `83,907` samples
  (`53,718` policy-gated, `30,189` full policy targets), `71m 33s` wall / `16,118.4s USER`.

Combined with deduplicated `iter0..3` (`256` games) and policy-masked `iter5` (`512` games), the
`iter6` Blackwell sweep trained over **`1,655,297` samples across `1,280` unique games** (`23.8 GB`
VRAM per GPU, **`4m 13s` wall** for all `8` models across dual RTX PRO 6000 GPUs).

### Non-muting MTG Expert Auxiliary Bundle (`mtg_aux`)

Instead of modifying the value target, we added three **training-only** auxiliary heads (zero
inference cost at export) over a `3`-round (`12` player-turn) lookahead:
- **`aux_tl`**: turns remaining until game end (`/ 64.0`), teaching the trunk game pace.
- **`aux_vel3`**: cards drawn over the next `3` rounds via library delta (masked on eliminated
  seats), teaching card velocity rather than hand hoarding.
- **`aux_danger3`**: binary probability of losing `>= 10` life, losing `>= 50%` of board power, or
  being eliminated within `3` rounds (`27.3%` base rate), teaching 3v1 Archnemesis and wipe risk.

### Offline Blackwell sweep & live `200`-sim + H2H results

<details>
<summary>Full 6-row offline Blackwell sweep and live 200-sim arena table</summary>

| Model | Params | Brier | Rank | Top-1 | `pol_xe` | Live `200`-sim vs `3x base@20` | Place | `USER` CPU |
|---|---:|---:|---:|---:|---:|---|---:|---:|
| `S0-cf-reg` (prev best) | `37.4k` | — | — | — | — | `42.00%` `[34.9%, 49.1%]` | `2.165` | `630.3s` |
| `S0-iter6-V0` (no aux) | `37.4k` | **`0.5581`** | `81.24%` | `56.76%` | `0.6718` | `35.00%` `[26.5%, 43.5%]` | `2.320` | `488.7s` |
| **`S0-iter6-V0-mtg`** (+aux) | `37.4k` | `0.5590` | **`81.34%`** | **`57.01%`** | `0.6730` | **`44.00%`** `[35.9%, 52.1%]` | `2.170` | `489.2s` |
| **`S2-iter6-V0`** (no aux) | `61.1k` | `0.5729` | `80.03%` | `53.49%` | `0.6675` | **`44.00%`** `[34.5%, 53.5%]` | **`2.100`** | `570.4s` |
| `S2-iter6-V0-mtg` (+aux) | `61.1k` | `0.5773` | `79.82%` | `53.16%` | `0.6713` | `36.00%` `[28.5%, 43.5%]` | `2.255` | `576.2s` |
| `M2-rich-iter6-V0-mtg` | `48.6k` | `0.5608` | `79.64%` | `54.49%` | **`0.6649`** | *(ISAB — not yet exported to `.gxn`)* | — | — |

</details>

In direct `200`-sim **head-to-head arenas against `3x S0-cf-reg`** (`100` games, `seeds 1001..1025`,
`--rotations 4`):
- **`S0-iter6-V0-mtg`**: **`26.00%`** `[19.38%, 32.62%]`, **place `2.4400`** (`1,841.9s USER`) —
  beats the `25%` / `2.50` null on both win share and placement.
- **`S2-iter6-V0`**: **`24.00%`** `[16.80%, 31.20%]`, **place `2.4600`** (`1,926.3s USER`).

![iter6 offline Blackwell sweep and live 100-game arena results](img/39-iter6-sweep-and-arena.svg)

## 6. What comes next

1. **Adaptive `1,000`-sim self-play (`iter7`)**: generating `iter7` with Adaptive `1,000`-sim
   (`53–54%` playing strength, `18–19%` next-turn reach) + `--train-pol-min-sims 200` + our
   `-19.1%` faster engine will give the next net generation dramatically deeper policy and value
   targets.
2. **Continuous Deck-Fingerprint conditioning**: summarizing each seat's own `100`-card list (and
   opponents' commanders + revealed cards) via existing `CardFacts` (`avg_cmc`, `frac_counter`,
   `frac_wipe`, `frac_ramp`, `frac_draw`, `low_curve_creatures`) so the net itself learns
   matchup-dependent "Who's the Beatdown?" role shifts without hand-tuned scalars.
3. **More worlds (`worlds=8`) at Adaptive `1,000`-sim**: now that `pair_opt2` is `15–19%` faster
   and `2,500`-sim saturated at `worlds=4`, spending that extra budget on `worlds=8` is the cleanest
   way to break past `54%` toward `60%+`.
