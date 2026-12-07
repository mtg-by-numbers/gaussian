# First trained nets: calibrating the tree, a two-round loop, and where the CPU went

*Building a bot · part 14 of 15*

[Article 34 on `side/nets`](https://github.com/mtg-by-numbers/gaussian/blob/6852ad2ec/docs/blog/34-nets-plug-in.md)
left every piece of the net track wired up and zero trained nets measured in play. This article
reports the first trained nets in four-player Commander, the three traps that sank them on first
contact, the two-round self-play loop that got them working, and what single-core profiling
showed about where the time actually goes.

> **The short version**
>
> - Dropping a trained net straight into the tree lost games (`0.190` against the plain search).
>   Three traps caused it: a policy head too sharp for 20 simulations, a value weight that drowned
>   out tactical deltas like playing a land, and a quantisation cliff in the policy layer.
> - Calibrating the prior (temperature `3.0`, uniform floor `0.20`) and holding `net:value` at
>   weight `16` beside the hand-written counts turned the net positive on unseen seeds: `0.295`
>   against the default search (`+0.045`) and `0.280` against the same search with `skip_pass` and
>   `land_first` (`+0.030`), with zero capped or stalled games.
> - Two rounds of four-player self-play (256 games, 483,384 samples) produced `v1` and
>   warm-started `v2`. `v2` reaches `0.380` against three heuristic bots (`+0.130`, clear of
>   zero) and edges `v1` head-to-head (`0.265`, interval across `0.25`).
> - Single-core profiling showed that AVX-512 matrix multiplies were only `2.1%` of self-play CPU.
>   The real cost was board-to-tensor conversion (`26.3%`), playout rules (`21.3%`), and
>   per-simulation determinisation (`9.4%`).
> - Threading (`pair --jobs N`) scales wall time across cores with bit-identical output, but it is
>   not a CPU speedup. Five single-core fixes cut steady-state single-core CPU by `23.5%`
>   (`1.74` to `1.33` CPU-seconds a game, `1.31x` per core) with bit-for-bit identical games.

*Previously in this series: [Cheaper decisions, same games, part 3](30-cheaper-decisions-3.md),
and on `side/nets`, [Nets that plug in](https://github.com/mtg-by-numbers/gaussian/blob/6852ad2ec/docs/blog/34-nets-plug-in.md).*

![Win share of one seat at a four-player table on unseen seeds 101 to 150. Uncalibrated arms lose (0.120 to 0.230). With calibrated prior and weight 16, v1 scores 0.310 against the same-knobs search, v2 scores 0.295 against the default search, 0.280 against the same-knobs search, 0.265 against v1, and 0.380 against three heuristic bots.](img/35-results.svg)

<div class="stats cols3"><a class="stat" href="#2-a-two-round-commander-loop"><span class="stat-q">v2 against three heuristic bots</span><span class="stat-v">0.380</span><span class="stat-u">win share (0.290 to 0.470), place 2.24; +0.130 over null</span><span class="stat-c">100 games, seeds 101 to 125, at 7fd24dee3</span></a><a class="stat" href="#2-a-two-round-commander-loop"><span class="stat-q">v2 against the default search</span><span class="stat-v">0.295</span><span class="stat-u">win share (0.236 to 0.354), +0.045 over null</span><span class="stat-c">200 games, seeds 101 to 150, at 7fd24dee3</span></a><a class="stat" href="#2-a-two-round-commander-loop"><span class="stat-q">Pure neural lift (same knobs)</span><span class="stat-v">+0.030</span><span class="stat-u">0.280 (0.232 to 0.328) for v2; 0.310 for v1</span><span class="stat-c">200 games, seeds 101 to 150, at 7fd24dee3</span></a><a class="stat" href="#3-where-the-single-core-cpu-went"><span class="stat-q">Single-core self-play CPU</span><span class="stat-v">&minus;23.5%</span><span class="stat-u">1.74 to 1.33 CPU-s a game (1.31x per core), bit-exact</span><span class="stat-c">--jobs 1, 8 games, at 6501df4d1</span></a><a class="stat" href="#2-a-two-round-commander-loop"><span class="stat-q">Two-round self-play corpus</span><span class="stat-v">483,384</span><span class="stat-u">samples from 256 games, 0 capped, 0 stalled</span><span class="stat-c">seeds 1 to 64, all four seats</span></a><a class="stat" href="#1-three-traps-before-a-net-could-win"><span class="stat-q">Integer net against trainer</span><span class="stat-v">1,000 / 1,000</span><span class="stat-u">exact policy agreement on held-out decisions</span><span class="stat-c">gxnet kit on v1 and v2</span></a></div>

<details>
<summary>Engineering notes: branch, commits and measurement rules</summary>

Measured on the remediation branch `nets/remediation` off `origin/side/nets` (`6852ad2ec`,
2026-12-06), across five commits: broad remediation (`d22d43f18`), `land_first` cherry-pick
(#2968, `e038b5fed`), trainer quantisation and weight decay (`bfa76db1b`), prior calibration and
parallel `pair --jobs` (`7fd24dee3`), and single-core CPU cuts (`6501df4d1`). Every game runs on
the four fixed m1 Commander decks, four games a seed with the candidate in each chair once, cap
20,000 decisions. Every default remains byte-identical; every net and search key is opt-in.

</details>

## 1. Three traps before a net could win

When the first trained `mlp/1` net (`v1`) went straight into a 20-simulation search against the
plain `search-tree-20` baseline on unseen seeds, it lost: `0.190` win share where `0.250` is
even. Three distinct traps sat between a clean training curve and a net that actually helps the
tree.

### Trap 1: a sharp prior starves a 20-simulation tree

A trained policy head is confident. On a typical decision its top option takes around `90%` of
the softmax mass and the second option takes `2%`. Inside PUCT, an unvisited child starts at the
parent's mean value (first-play urgency). When the first few visits return similar scores, the
value spread is flat and the prior dominates: all 20 simulations pile onto option 0, turning the
tree into a greedy policy lookup.

Two integer-exact knobs fix this: a logit **temperature** (`prior_temp`, softening the peak) and
a **uniform floor** (`prior_mix`, guaranteeing every legal option a minimum share). At
`prior_temp = 3.0` and `prior_mix = 0.25`, the same `v1` prior lifted win share from `0.190` to
`0.230` without changing a single weight.

Progressive widening (`prior_top_k = 3`, `widen_visits = 6`) went the other way, dropping to
`0.150` (clear below `0.250`). Because `rows/2` does not carry card identities yet, the policy
head can mis-rank a specific spell; hiding everything past the top three options starves the
search of the move it needed to discover.

### Trap 2: an overweighted value drowns out tactical deltas

Using `net:value` as the sole leaf signal (`weights = 64`) sank win share to `0.120` (place
`3.11`). Replaying the games showed why: the net seat skipped **seven times** more offered land
drops (`789` against `116`). Even blended beside the hand-written counts, weights `64` and `32`
still lost (`0.200` and `0.190`).

At `weight = 16`, a 25% win-share swing adds `±4` material points—enough to steer four-player
threat assessment without drowning out a crisp tactical gain like playing a land (`+6` points).
Pairing that with `land_first = true` (from #2968: play the base bot's land drop rather than
searching it) at play time—while keeping `land_first` **off** during self-play recording so the
training corpus still sees real land decisions—pushed `v1` above `0.250`.

### Trap 3: the policy quantisation cliff

Before the fix, the policy output layer used a fixed quantisation shift of 16. During
quantisation-aware training (QAT), policy weights grew large enough to clip hard against that
fixed scale, creating a sharp loss jump the moment QAT turned on.

Selecting `Layer::Policy`'s shift dynamically in `6..=16` (with tightened bias headroom) and
rescaling to Q16 in `Mlp::policy` removed the cliff. Paired with decoupled AdamW weight decay
(`1e-4`), both `v1` and `v2` transitioned smoothly from float to QAT and passed `gxnet kit` with
`1,000 / 1,000` exact policy agreement between the integer net and the trainer's integer pass
(matching search's most-visited move on `906 / 1,000` held-out decisions).

<details>
<summary>Engineering notes: calibration keys, dynamic shift and remediation fixes</summary>

- **Prior calibration (`7fd24dee3`).** Added `prior_temp` (`0.1..=100.0`, stored as Q16
  `prior_temp_q16`, default `1.0`) and `prior_mix` (`0.0..=1.0`, stored as Q16 `prior_mix_q16`,
  default `0.0`) to `[seat.eval]` in `crates/gx-search/src/eval/net.rs` and `src/seat/keys.rs`.
  All arithmetic is integer-exact so every SIMD tier gives the same bits; defaults keep existing
  eval hashes unchanged.
- **Dynamic policy shift & AdamW (`bfa76db1b`).** `crates/gx-train/src/quant.rs` picks the
  policy layer's shift in `6..=16`, and `crates/gx-infer/src/mlp/model.rs` rescales to Q16
  (a no-op at shift 0 or 16). Added `--weight-decay` (decoupled AdamW) and a `land_first` guard
  in `gx-run/src/pair/train.rs` that warns if root land plays are skipped during recording.
- **Pre-loop remediation (`d22d43f18`).** Fixed 15 latent issues across the net crates before
  running the loop, including `stack_word::UNCHOSEN` bounds and `zone::END` counter-spill checks
  in `gx-encode`, 2nd-lane AVX2 guard in `gx-simd`, `O(N)` `softmax_q16` in `gx-infer`,
  recording real `root_prior` and `--train-all-seats` in `gx-run`, symmetric rounding for
  `net_points` in `gx-search`, and active-sample head loss averaging + forward-only held-out
  eval in `gx-train`.

</details>

## 2. A two-round Commander loop

With all three traps cleared, we ran a two-round four-player self-play loop end to end in native
Rust, recording all four seats (`--train-all-seats`) at 40 simulations a decision and evaluating
on unseen seeds `101..150` at 20 simulations.

![Two-round Commander self-play loop: Round 0 plays 128 games with search-tree-40 and trains v1.gxn; Round 1 plays 128 games with v1.gxn at 40 simulations and warm-starts v2.gxn over both rounds (483,384 samples); both nets pass gxnet kit and enter the unseen-seed ladder.](img/35-loop.svg)

Round 0 played 128 games (seeds `1..32`, `513,276` decisions, `649 MB` `.gxtrain`) with
`search-tree-40[skip_pass=true]` and trained `v1.gxn` for 10 epochs (6 float, 4 QAT, cosine
learning rate `0.002`, weight decay `1e-4`, value target `mix:0.5`). Round 1 played 128 games
(seeds `33..64`, `495,108` decisions, `664 MB`) with `v1.gxn` at `sims = 40`, `net:value` weight
`16`, `prior_temp = 3.0`, `prior_mix = 0.25`, and `land_first` off, then warm-started `v2.gxn`
from `v1.gxtw` over both rounds (`483,384` samples, 8 epochs: 4 float + 4 QAT, lr `0.001`).

Both nets export to `41,216` bytes (`v1.gxn`, `v2.gxn`), pass `gxnet kit` with `1,000 / 1,000`
int-vs-file agreement, and produce zero capped or stalled games across every evaluation run.

On the unseen-seed ladder (`seeds 101..150`), the calibrated `v2` arm reads cleanly:

- **Against three heuristic bots (`hbot`, 100 games):** `0.380` win share (`0.290` to `0.470`),
  place `2.24` (`2.037` to `2.443`)—`+0.130` over the `0.250` null, clear of zero, and close
  to the default `search-tree-20` reference (`0.390`, place `2.13`).
- **Against default `search-tree-20` (200 games):** `0.295` (`0.236` to `0.354`), place `2.49`.
- **Against the same-knobs search (`skip_pass=true;land_first=true`, 200 games):** `0.280`
  (`0.232` to `0.328`), place `2.455`—pure neural lift on identical search settings (`v1` scored
  `0.310` and place `2.330`, clearing the place null, on the first 100 games).
- **Head-to-head `v2` against `v1` (200 games):** `0.265` (`0.208` to `0.322`), place `2.49`.

Be honest about the intervals: `v2` against `hbot` clears `0.250` cleanly, and every calibrated
arm sits above `0.250` against search, but at 200 games the `95%` intervals against
`search-tree-20` (`0.236` to `0.354`) and `v1` (`0.208` to `0.322`) still cross `0.250`. Two
rounds of 128 games prove the loop learns and transfers; separating `+0.03` to `+0.045` cleanly
takes larger seed blocks and more iterations.

<details>
<summary>Full numbers: all 16 unseen-seed evaluation runs, 16 rows</summary>

Every run at `7fd24dee3` on fixed m1 Commander decks, 0 capped and 0 stalled games. `base`
abbreviates `search-tree-20[skip_pass=true;land_first=true]`. `cal(v)` abbreviates
`base` plus `net=v;leaf=mix;signals=life,hand,permanents,stats,commander,stack,mana,net:value;weights=1.2.3.1.-2.0.3.16;prior=net;prior_temp=3.0;prior_mix=0.20`.

| Run | Candidate | Field | Games | Win share (95% CI) | Place (95% CI) |
|---|---|---|---:|---|---|
| `v1-purenet` | `v1`, `net:value` alone (`w=64`), `T=3`, `mix=0.25` | `search-tree-20` | 100 | `0.1200` (`0.045`–`0.195`) | `3.110` (`2.878`–`3.342`) |
| `v1-widen-vs-tree20` | `v1`, `prior=net`, `T=3`, `mix=0.20`, `top_k=3`, `widen=6` | `search-tree-20` | 100 | `0.1500` (`0.093`–`0.207`) | `2.860` (`2.670`–`3.050`) |
| `v1-uncal` | `v1`, `prior=net` (uncalibrated) | `search-tree-20` | 100 | `0.1900` (`0.119`–`0.261`) | `2.710` (`2.523`–`2.897`) |
| `v1-blend32` | `v1`, `net:value` (`w=32`), `T=3`, `mix=0.25` | `search-tree-20` | 100 | `0.1900` (`0.114`–`0.266`) | `2.660` (`2.450`–`2.870`) |
| `v1-blend64-land` | `v1`, `net:value` (`w=64`), `T=4`, `mix=0.25`, `land_first` | `search-tree-20` | 100 | `0.2000` (`0.137`–`0.263`) | `2.700` (`2.508`–`2.892`) |
| `v1-prior-vs-base` | `base` + `v1`, `prior=net`, `T=4`, `mix=0.25` | `base` | 100 | `0.2100` (`0.149`–`0.271`) | `2.670` (`2.501`–`2.839`) |
| `v1-cal` | `v1`, `prior=net`, `T=3`, `mix=0.25` | `search-tree-20` | 100 | `0.2300` (`0.150`–`0.310`) | `2.750` (`2.580`–`2.920`) |
| `v1-vs-hbot` | `v1`, `prior=net`, `T=3`, `mix=0.20`, `top_k=3`, `widen=6` | `hbot` | 100 | `0.2600` (`0.200`–`0.320`) | `2.370` (`2.243`–`2.497`) |
| `v1-full-vs-tree20` | `cal(v1)` | `search-tree-20` | 100 | `0.2800` (`0.203`–`0.357`) | `2.450` (`2.248`–`2.652`) |
| `v1-vs-base` | `cal(v1)` | `base` | 100 | `0.3100` (`0.219`–`0.401`) | `2.330` (`2.171`–`2.489`) |
| `v1-armd-vs-hbot` | `cal(v1)` | `hbot` | 100 | `0.3500` (`0.256`–`0.444`) | `2.310` (`2.133`–`2.487`) |
| `tree20-vs-hbot` | `search-tree-20` (reference) | `hbot` | 100 | `0.3900` (`0.296`–`0.484`) | `2.130` (`1.920`–`2.340`) |
| `v2-vs-hbot-100` | `cal(v2)` | `hbot` | 100 | `0.3800` (`0.290`–`0.470`) | `2.240` (`2.037`–`2.443`) |
| `v2-vs-tree20-200` | `cal(v2)` | `search-tree-20` | 200 | `0.2950` (`0.236`–`0.354`) | `2.490` (`2.340`–`2.640`) |
| `v2-vs-base-200` | `cal(v2)` | `base` | 200 | `0.2800` (`0.232`–`0.328`) | `2.455` (`2.336`–`2.574`) |
| `v2-vs-v1-200` | `cal(v2)` | `cal(v1)` | 200 | `0.2650` (`0.208`–`0.322`) | `2.490` (`2.369`–`2.611`) |

</details>

## 3. Where the single-core CPU went

Adding threads (`pair --jobs N`, with buffered seed-ordered `Trainer::merge` and a fix for
cross-game `Derived` cache aliasing in `Trainer::start`) cuts wall-clock time across cores while
producing bit-for-bit identical `.gxtrain` SHA-256 digests (`--jobs 4` equals `--jobs 1`). That
is horizontal scaling, not a speedup: it uses more CPU, not less.

To make each core faster, we ran `perf` on single-core self-play (`--jobs 1`) on a Ryzen 9 9950X
with AVX-512 VNNI. The profile was stark: the actual neural network matrix multiplies took only
**2.1%** of self-play CPU. Almost all the time went into feeding the net, redoing
determinisation, and stepping the rules engine.

![Single-core self-play CPU breakdown and steady-state CPU-seconds before and after five single-core cuts: AVX-512 VNNI matmuls are 2.1%, board-to-tensor is 26.3%, playout rules are 21.3%, and determinisation is 9.4%. Steady-state CPU drops from 13.89 to 10.62 CPU-seconds for 8 games (-23.5%).](img/35-profile.svg)

We attacked the top single-core bottlenecks across `7fd24dee3` and `6501df4d1`, verifying every
cut against bit-for-bit identical game output:

1. **Specialised front end (`gx-infer`).** Replaced generic column-dispatch loops in
   `front::objects`, `front::game`, `front::seat`, and `front::option` with straight-line feature
   extraction, and hoisted `narrow(w.ctx)` out of the four-seat loop in `Mlp::trunk`. Just
   specialising `write_object` cut `Mlp::run` from `15.95%` down to `5.95%` of self-play CPU.
2. **Six-field object reads (`gx-view`, `gx-encode`).** `SeatView::object` (previously `8.72%`)
   was decoding full 56-byte `ChEntry` records only to read six fields, and running repeated
   `% n` seat divisions. Adding `chars::view_fields`, division-free `rel_of`/`abs_of`, and fast
   paths for zero counters, zero attachments, and no top card removed the wasted decode work.
3. **Per-search determinisation cache (`gx-search`).** `Redeal::world_of` previously re-ran
   `adopt::pinned`, zone walks, and `units.sort_unstable()` on every simulation. Caching the
   root's determinisation layout per `SeatRoot` cut `write_units` from `2.28%` to under `0.8%`.
4. **Word-wide row adoption (`gx-view`).** `patch::diff_bytes` with an inline 7-word `eq56`
   check in `adopt_row` eliminated libc `bcmp` calls and roughly 500 `codec::decode` calls per
   simulation.
5. **Single-pass mana signal (`gx-search`).** Merged `Signal::Mana` into the single
   Battlefield/Stack pass in `eval::signals::read`, plus trainer-side cuts: inlining
   `f32::spec::fold` in `gx-simd` to remove SSE2 spills in AVX2/AVX-512 `gemm`, reusing
   `QScratch` in `gx-train` (eliminating 18 `Vec` allocations a sample in QAT), and using
   hardware `round_ties_even()` instead of libc `roundf`.

Measured on one core (`--jobs 1`, `seeds 101..102`, 8 Commander games with `v2.gxn`, zero-diff
JSON output), total `USER` CPU dropped from `16.43 s` to `13.16 s`. Subtracting the `2.54 s`
one-time program link leaves steady-state self-play CPU down from `13.89 s` (`1.74` CPU-s a
game) to `10.62 s` (`1.33` CPU-s a game): **`−23.5%` single-core CPU-seconds (`1.31x` per
core)**, measured at `6501df4d1`.

<details>
<summary>Engineering notes: single-core benchmark and exact files changed</summary>

- **Single-core measurement (`6501df4d1` vs `7fd24dee3`).** `pair --jobs 1 --seeds 101..102`
  (8 games) with `cal(v2)` against `search-tree-20` on Ryzen 9 9950X (AVX-512 VNNI). Both
  builds produced identical game counts and byte-identical JSON. Steady-state CPU subtracts the
  measured `2.54 s` one-time program link overhead (`16.43 − 2.54 = 13.89 s` vs
  `13.16 − 2.54 = 10.62 s`).
- **Bit-exact parallel `pair --jobs N` (`7fd24dee3`).** `crates/gx-run/src/pair/par.rs` schedules
  seeds dynamically and buffers per-seed `Trainer` outputs for deterministic seed-order
  `Trainer::merge`. Fixing `*self.dv = Dv::ZERO;` in `Trainer::start` removed cross-game
  `Derived` cache aliasing, giving identical `.gxtrain` SHA-256 (`dd17a8ac...`) at `--jobs 1`
  and `--jobs 4`.
- **Single-core hotspot commits (`6501df4d1`).** `crates/gx-view/src/chars/{codec.rs,patch.rs}`,
  `src/adopt.rs`; `crates/gx-encode/src/view/{board.rs,object.rs,view.rs}`;
  `crates/gx-infer/src/mlp/{front.rs,model.rs}`; `crates/gx-search/src/{determinise.rs,deal.rs,seat/root.rs,sim/world.rs,eval/signals.rs}`.

</details>

## 4. What is still on the table

Four large single-core and playing-strength opportunities remain open:

1. **Direct `SeatView` to `Mlp` inference.** Even after specialising the front end, live search
   still materialises an intermediate `i32` `Obs` table in `Rows2::encode` only for `Mlp::run` to
   immediately re-read and compress it to `u8` features. Fusing `SeatView -> Mlp` for live
   inference (while keeping `Rows2` for `.gxtrain` recording) removes the whole intermediate copy.
2. **Batched GEMM and persistent workers in `gx-train`.** The trainer currently processes one
   sample at a time (GEMV, poor weight-cache reuse) and spawns fresh OS threads per minibatch.
   Batching `M` samples into one GEMM over a persistent worker pool will cut training CPU-seconds
   directly.
3. **Playout rules cost (`21.3%` of self-play CPU).** `gx-core` (`activate::walk_words`,
   `costs::fits`, `cast::list_with`) and `gx-view` (`derive::refresh_closure`,
   `sba_cand::refresh`) remain the largest untouched block once board encoding shrinks.
4. **Breaking the `rows/2` card-blindness ceiling.** `rows/2` does not yet carry printed card
   facts, ability/mode/face indices, or target controller seat. Designing `rows/3` and `mlp/2`—and
   scaling self-play beyond two 128-game rounds—is what will tell us how far a learned net can
   pull ahead of the hand-written leaf.

*Next in this series: [Commander nets: a results log](36-commander-nets-results.md), five
generations, deep search, a matrix of search types, and a card-aware encoder tried offline.*
