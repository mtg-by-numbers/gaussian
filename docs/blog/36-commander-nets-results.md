# Commander nets: a results log

*Building a bot · part 16 of 16*

[First trained nets](35-first-trained-nets.md) got a small net to win a little in four-player
Commander. This page reports what came after: five generations of self-play, deep search at 1,600
simulations a decision, a matrix of search types, and 18 net designs trained offline on the same
games. It is a living page. Each new batch of experiments adds a section and a row to the
[results log](#results-log) at the end; earlier sections stay as they were measured.

> **The short version**
>
> - **The card-blind net stops climbing after one or two generations.** Against the tuned search
>   `base`, generations `v1` to `v5` score between `0.257` and `0.267`, every interval across
>   `0.25`. Its value head reads the table well; its move prior costs about 5 points of win share.
> - **Turning the prior off and searching deeper pays.** At 1,600 simulations `v5` sees about
>   five times deeper and wins `0.430` against three `base` seats over 100 games (`0.370` at 100
>   simulations, `0.390` at 400), and `0.620` against three heuristic bots.
> - **A deep search spent 62.7% of its walk replaying the path from the root.** Resuming saved
>   points and trimming the tree cut the CPU of a 1,600-simulation game by `2.58x`.
> - **The search type matters more than the budget.** Max-n search with no prior wins `0.450` at
>   200 simulations, for 5.3 times less CPU than the 1,600-simulation ladder rung.
> - **Offline, a card-aware encoding (`rows/3`) plus value regularisation gives the best nets.**
>   Two small designs, `M4e` and `M4b`, are the ones to promote; neither has played a live game yet.

*Previously in this series: [First trained nets](35-first-trained-nets.md), three traps in play,
a two-round loop, and where the single-core CPU went.*

<div class="stats cols3"><a class="stat" href="#1-the-generation-ladder-and-what-the-prior-costs"><span class="stat-q">v5 against base, prior off</span><span class="stat-v">0.315</span><span class="stat-u">win share (0.263 to 0.367) at 20 simulations; 0.267 with the prior on</span><span class="stat-c">200 games, seeds 1001 to 1050</span></a><a class="stat" href="#2-deep-search-seeing-round-the-table"><span class="stat-q">v5 at 1,600 simulations against base</span><span class="stat-v">0.430</span><span class="stat-u">win share (0.358 to 0.502), place 2.065</span><span class="stat-c">100 games, seeds 1001 to 1025</span></a><a class="stat" href="#2-deep-search-seeing-round-the-table"><span class="stat-q">CPU of a 1,600-simulation search</span><span class="stat-v">2.58x</span><span class="stat-u">less: 1,858 to 720 CPU-seconds for 16 games</span><span class="stat-c">resume, held worlds and trimming, one core</span></a><a class="stat" href="#3-the-search-type-matrix-at-200-simulations"><span class="stat-q">Max-n, no prior, 200 simulations</span><span class="stat-v">0.450</span><span class="stat-u">win share (0.370 to 0.530), at 718 CPU-seconds</span><span class="stat-c">100 games, 5.3 times less CPU than 1,600</span></a><a class="stat" href="#4-offline-nets-18-models-on-held-out-games"><span class="stat-q">Best value Brier, held-out games</span><span class="stat-v">0.540</span><span class="stat-u">M4e; 0.619 for the v5 design, 0.750 for a uniform guess</span><span class="stat-c">62,424 decisions from 256 unseen games</span></a><a class="stat" href="#4-offline-nets-18-models-on-held-out-games"><span class="stat-q">Best early-game Brier</span><span class="stat-v">0.712</span><span class="stat-u">M4b, turns 1 to 12; 0.753 for the v5 design</span><span class="stat-c">below 0.750 in turns 1&ndash;4, 5&ndash;8 and 9&ndash;12</span></a></div>

## How to read the numbers

Every game is four-player Commander on four fixed decks. One seat is the **candidate**; the other
three seats are the **field**. Each seed is played four times, with the candidate in each chair
once, so a seed block of 25 gives 100 games.

- **Win share** is the fraction of games the candidate wins. With four seats, an even share is
  `0.25`. **Place** is the candidate's average finishing place, `1` to `4`; even is `2.50`.
  Place often shows a difference before win share does, because it grades all four finishes.
- **Intervals** are 95% intervals as the reports give them. An interval that crosses `0.25`
  (or `2.50`) does not separate the candidate from even. At 16 games they are wide: up to
  `0.13` to `0.62`.
- **Unseen seeds.** Self-play used seeds `1` to `320`; every game in play below uses seeds from
  `1001`, which no net trained on.
- **Brier** scores a net's guess of who wins: the sum, over the four seats, of the squared
  difference between the guessed win chance and the outcome (`1` for the winner, `0` for the
  others). Lower is better. Guessing `0.25` for every seat scores `0.750`.
- **Held-out games** for the offline nets: they train on the games of seeds `1` to `256` and are
  scored on the games of seeds `257` to `320`, which share no deal with the training set.

The fields: **`base`** is `search-tree-20[skip_pass=true;land_first=true]`, the tuned 20-simulation
search; **`tree20`** is the same search without those two knobs; **`hbot`** is the heuristic bot;
**`heur@N`** is the trimmed search of section 2 at `N` simulations with no net. `base@20` means
`base` at its usual 20 simulations.

<details>
<summary>Engineering notes: where these numbers come from</summary>

Every number on this page is copied from the five reports in
[`docs/reports/commander-bot-iterations/`](https://github.com/mtg-by-numbers/gaussian/tree/78fe2a050b5227b20ebdcffe0ba966d2d8869de4/docs/reports/commander-bot-iterations)
on `side/nets` at `78fe2a050` (2026-12-07):
[the iterations report](https://github.com/mtg-by-numbers/gaussian/blob/78fe2a050b5227b20ebdcffe0ba966d2d8869de4/docs/reports/commander-bot-iterations/commander-bot-iterations.md),
[the search matrix](https://github.com/mtg-by-numbers/gaussian/blob/78fe2a050b5227b20ebdcffe0ba966d2d8869de4/docs/reports/commander-bot-iterations/mcts-matrix.md),
[the offline net benchmark](https://github.com/mtg-by-numbers/gaussian/blob/78fe2a050b5227b20ebdcffe0ba966d2d8869de4/docs/reports/commander-bot-iterations/offline-net-architectures.md),
[the `rows/3` design](https://github.com/mtg-by-numbers/gaussian/blob/78fe2a050b5227b20ebdcffe0ba966d2d8869de4/docs/reports/commander-bot-iterations/arch-and-rows3-design.md),
and [the reading list](https://github.com/mtg-by-numbers/gaussian/blob/78fe2a050b5227b20ebdcffe0ba966d2d8869de4/docs/reports/commander-bot-iterations/literature-and-citations.md).
None of it is re-measured here. The search matrix ran the release `pair` binary at `73acb8fd6`
on at most 4 vCPU; the offline benchmark ran on at most 4 vCPU. All play runs finished with zero
capped and zero stalled games. The net keys, search keys, `rows/3` exporter and offline trainer
live on `side/nets` or beside it; main's defaults are unchanged.

</details>

## 1. The generation ladder, and what the prior costs

Five rounds of self-play, 256 four-seat games a round (1,280 games, 2,347,020 searched decisions),
each played by `base` or by the previous net, trained `v1` to `v5`: the same small `mlp/1` net
(41,216 bytes as `int8`) on `rows/2`, the board encoding of part 14. Every exported integer net
picked the same move as its trainer on 1,000 of 1,000 test decisions. Then each generation played 300 games against
three `base` seats on unseen seeds, with the calibrated prior of part 14 on.

![Win share of one net seat against three seats of a field, with 95% intervals; even is 0.25. Against base, the five generations score 0.257, 0.267, 0.257, 0.260 and 0.267, every interval across 0.25. v5 scores 0.237 against v3, 0.257 against v1, 0.320 against tree20 and 0.410 against hbot. Against base, the prior alone scores 0.190, the prior with net value 0.267, a softer prior 0.300, and no prior with net value 0.315.](img/36-ladder.svg)

The ladder is flat. `v1` scores `0.257` and `v5` scores `0.267`, and every interval crosses
`0.25`. Head to head, `v5` does no better than `v1` (`0.257`) or `v3` (`0.237`). Against weaker
fields `v5` looks strong (`0.410` against `hbot`, `0.320` against `tree20`), which is why a weak
field is no test.

The net's two heads behave differently. Raising the weight of the **value head** (the net's guess
of who wins) improved place at every step, from `2.618` with no net value to `2.375` at weight 32,
which is clear of `2.50`. With the value head off and the **prior** (the net's guess of the
best move) running alone, win share fell to `0.190`, clear below even. Turning the prior off and
keeping the value head gave `0.315` (`0.263` to `0.367`), place `2.338`: clear of even at the same
20 simulations. That is about 5 points more than `0.267` with the prior on.

Read that 5 points with care: the `0.267` row is 300 games on seeds 1001 to 1075, the `0.315` row
200 games on seeds 1001 to 1050, and the two intervals overlap. Nor does every prior setting fall
in line: temperature 2 with a floor of 0.15 scored `0.300`, temperature 4 with a floor of 0.25
scored `0.230`.

Why the prior hurts: `rows/2` describes a card by its zone, types, colours, mana value, power and
toughness, and 12 keyword bits, and an option by one of 10 coarse action classes. It carries
nothing about what a card does. Two three-mana instants, one removal and one card draw, look the
same to the policy head. The value head needs less: life totals, hand sizes, mana and the board
are enough to say who is ahead. Out of sample (`v4` scored on the games that made `v5`, 499,392
decisions), the net names the eventual winner `50.9%` of the time in turns 13 and later, where
`92%` of decisions fall (a guess is right `25%` of the time); its Brier there is `0.611`. In
turns 1 to 12 it is no better than a uniform guess (`0.752` to `0.761`).

<details>
<summary>Engineering notes: the other v5 arms, and a held-out bug</summary>

All against three `base` seats, 200 games, seeds 1001 to 1050, unless noted.

| Arm | Win share (95% CI) | Place |
|---|---|---|
| value weight 0, prior alone | `0.190` (`0.140`–`0.240`) | `2.618` (`2.515`–`2.721`) |
| value weight 8 | `0.260` (`0.212`–`0.308`) | `2.493` |
| value weight 16, the default (300 games) | `0.267` (`0.227`–`0.307`) | `2.422` (`2.339`–`2.504`) |
| value weight 24 | `0.265` (`0.218`–`0.312`) | `2.420` |
| value weight 32 | `0.260` (`0.212`–`0.308`) | `2.375` (`2.261`–`2.489`) |
| prior temperature 4, floor 0.25 | `0.230` (`0.176`–`0.284`) | `2.548` |
| prior uncalibrated (temperature 1, no floor) | `0.285` (`0.235`–`0.336`) | `2.445` |
| prior temperature 2, floor 0.15 | `0.300` (`0.250`–`0.351`) | `2.390` (`2.281`–`2.499`) |
| no prior, value weight 16 | `0.315` (`0.263`–`0.367`) | `2.338` (`2.235`–`2.440`) |
| trained on search-root value only | `0.215` (`0.173`–`0.257`) | `2.590` (`2.505`–`2.675`) |
| trained with game outcome weighted 0.75 | `0.280` (`0.223`–`0.337`) | `2.455` |
| trained fresh on the last round only | `0.260` (`0.214`–`0.306`) | `2.443` |
| trained on four rounds (1,906,028 samples) | `0.280` (`0.230`–`0.330`) | `2.435` |
| both sides at 40 simulations | `0.245` (`0.192`–`0.298`) | `2.408` |
| search: no opponent nodes | `0.255` | `2.345` (`2.199`–`2.491`) |
| search: two opponents branch | `0.260` | `2.440` |
| search: paranoid, all three opponents | `0.265` | `2.430` |
| search: max-n, leader only | `0.270` | `2.398` |
| search: paranoid, leader only | `0.275` (`0.222`–`0.328`) | `2.350` (`2.232`–`2.468`) |

Two systems changes made the four-round arm possible: streaming training frames one game at a
time with byte-sized inputs cut the trainer's peak memory on one round from 20.94 GB to 2.67 GB
(`7.8x`, bit-identical weights), and evaluating the net straight from the seat view cut a further
7.1% of single-core CPU (about `1.41x` cumulative).

The trainer's own validation split hashed `(seed, rotation)`, so the other three chair rotations
of a held-out deal leaked into training. The unseen-seed ladder and the `v4`-on-`iter4` audit are
seed-disjoint and unaffected; the split must hash the seed alone before its curves are trusted.

</details>

## 2. Deep search: seeing round the table

With the prior off, the next question was depth. A seat's next turn is a full lap away: three
other turns first. At 20 simulations the tree's median depth is 2 decisions and only 4.0% of
simulations get round to the seat's next turn. At 1,600 simulations (16 games, seeds 1001 to
1004, `v5` with no prior against three `base@20` seats) the median depth is 9, and 11.4% get there.

![At 20 simulations the tree's median depth is 2 decisions and its 90th percentile 4, and 4.0% of simulations reach the searching seat's next turn, a full lap of three other turns away. At 1,600 simulations, plain, depth is 9 and 17 and 11.4% reach it; with resume and held worlds, 10 and 19 and 13.6%.](img/36-depth.svg)

The plain 1,600-simulation seat (`a1`) won `0.4375` (`0.315` to `0.560`) with place `1.875`.
It was also slow, and a trace showed why: of the 3,537.9 decisions a search walked, 2,220.0
(62.7%) were replays of the path from the root to reach the node being expanded. This is the
replay tax that [held worlds](28-held-worlds.md) measured at 100 simulations.

Turning on held worlds, the node cache and the transposition table (`a2`: `worlds=4`,
`node_cache=256`, `tt=true`) resumed 1,264.4 edges a search from saved points instead of
replaying them. Replayed decisions fell by 52.8%, CPU by 33.8% (`1.51x`), and the tree went a
little deeper (median 10, 13.6% reaching the next turn). Trimming the tree on top (`a3`: focus
on the leading opponent, two opponents at most, the top three prior moves, progressive widening
at 16 visits) brought it to `2.58x` less CPU than `a1`, 720 CPU-seconds for the 16 games.

![Decisions walked in one search at 1,600 simulations. Plain (a1) walks 3,537.9, of which 2,220.0 are replayed from the root. With resume (a2) it walks 2,415.1, of which 1,047.3 are replayed, and resumes 1,264.4 edges instead. CPU for the 16 games on one core: a1 1,858 CPU-seconds, a2 1,231 (1.51x), the trimmed a3 720 (2.58x), and a4 without leaf settling 742 (2.50x).](img/36-replay.svg)

At 16 games the win shares of `a1` to `a4` (`0.375` to `0.4375`) cannot be told apart; `a3`'s
interval runs from `0.13` to `0.62`. The CPU numbers are the result of these four runs, not the
win shares.

The trimmed search then went to 100 games a rung (seeds 1001 to 1025). Against three `base@20`
seats, win share rose with the budget: `0.370` at 100 simulations, `0.390` at 400, `0.430` at
1,600 (`0.358` to `0.502`, place `2.065`). Against three `hbot` seats it won `0.620`. Against three
seats running the same trimmed search at 1,600 simulations with no net (`heur@1600`), it won
`0.310` (`0.245` to `0.375`), place `2.360`: the net's value head still adds about 6 points when
both sides search deep.

![Win share of one v5 seat at 100, 400 and 1,600 simulations against three base seats at 20: 0.370, 0.390 and 0.430, at 294, 1,285 and 3,796 CPU-seconds. A max-n search at 200 simulations scores 0.450 at 718 CPU-seconds. At 1,600 simulations v5 scores 0.620 against three hbot seats and 0.310 against three seats of the same search without the net. The 20-simulation point, 0.315, is from a different 200-game seed set.](img/36-scaling.svg)

The intervals of neighbouring rungs overlap; the ladder is monotonic, not yet separated. The
20-simulation point is the no-prior arm of section 1, on a different seed block and search
setting, so it is drawn apart from the line.

<details>
<summary>Engineering notes: the deep-search runs</summary>

`a1` to `a4`: 16 games, seeds 1001 to 1004, `v5` with no prior against three `base@20` seats.

| Run | Setting | Win share (95% CI) | Place (95% CI) | Wall s | User CPU s | Peak RSS |
|---|---|---|---|---:|---:|---:|
| `a1` | plain 1,600 | `0.4375` (`0.315`–`0.560`) | `1.875` (`1.559`–`2.191`) | 570.4 | 1,858.3 | 178 MB |
| `a2` | + `worlds=4; node_cache=256; tt=true` | `0.375` (`0.234`–`0.517`) | `2.250` (`2.050`–`2.450`) | 441.5 | 1,231.1 | 602 MB |
| `a3` | + leader focus, `opponent_limit=2`, `prior_top_k=3`, `widen_visits=16` | `0.375` (`0.130`–`0.620`) | `2.188` (`1.644`–`2.731`) | 244.7 | 720.1 | 397 MB |
| `a4` | `a3` with `leaf_settle=none` | `0.4375` (`0.315`–`0.560`) | `2.250` (`2.050`–`2.450`) | 218.4 | 742.2 | 406 MB |

In `a2`, each search saved 59.9 snapshots and made 219.3 restores; 7.3% of transposition-table
lookups hit (590,944 of 8,130,992).

`b1` to `b5`: 100 games, seeds 1001 to 1025, trimmed search with leader focus (paranoid, leader
only), no prior.

| Run | Sims | Field | Win share (95% CI) | Place (95% CI) | User CPU s |
|---|---:|---|---|---|---:|
| `b1` | 100 | 3 `base@20` | `0.370` (`0.289`–`0.451`) | `2.140` (`2.001`–`2.279`) | 294.3 |
| `b2` | 400 | 3 `base@20` | `0.390` (`0.305`–`0.475`) | `2.200` (`2.017`–`2.383`) | 1,284.6 |
| `b3` | 1,600 | 3 `base@20` | `0.430` (`0.358`–`0.502`) | `2.065` (`1.897`–`2.233`) | 3,795.7 |
| `b4` | 1,600 | 3 `hbot` | `0.620` (`0.526`–`0.714`) | `1.770` (`1.564`–`1.976`) | 5,171.2 |
| `b5` | 1,600 | 3 `heur@1600` | `0.310` (`0.245`–`0.375`) | `2.360` (`2.177`–`2.544`) | 17,689.3 |

User CPU is for the whole match, field included, which is why `b5`, with four deep searchers, costs
the most.

</details>

## 3. The search-type matrix at 200 simulations

Section 2's ladder used one search type: paranoid with the leader only, which was best at 20
simulations. At 200 simulations (100 games, seeds 1001 to 1025, `v5` against three `base@20`
seats) the matrix varied one knob at a time: the search type, the prior, the number of
determinised **worlds** (guesses at the hidden cards), and **leaf settling** (letting the base
policy empty the stack before a leaf is scored).

![Win share at 200 simulations with 95% intervals and user CPU-seconds for the match. Search type with the prior on: max-n 0.40, leader focus 0.35, paranoid 0.34. Under max-n: no prior 0.45 at 718 CPU-seconds, prior on 0.40 at 835. Worlds: 1 world 0.36, 4 worlds 0.40, 8 worlds 0.40 at 961. Leaf settling off: 0.33 at 589. Against three heur@200 seats over 60 games under leader focus: no prior 0.30, prior on 0.35.](img/36-matrix.svg)

- **Search type.** With the prior on, [max-n](13-search-primer.md) (each opponent picks what is
  best for itself) won `0.40`, against `0.35` for leader focus and `0.34` for paranoid. At 20
  simulations, focusing on the leader had been best (section 1); with ten times the budget there
  are enough visits to branch all three opponents.
- **Prior.** Under max-n, no prior won `0.45` (`0.37` to `0.53`, place `2.12`) against `0.40` with
  the prior, and used 14% less CPU, since it skips the policy pass on every expanded node. That
  is the best row of the page: on the same seeds as the 1,600-simulation rung (`0.43`), for 718
  CPU-seconds against 3,796, 5.3 times less. The two intervals overlap; the cost does not.
- **Leaf settling** is needed. Without it the seat saves 29.5% of CPU and loses 7 points (`0.33`
  against `0.40`): a leaf scored with a spell still on the stack is a noisy leaf.
- **Worlds.** One world saves 18% of CPU and loses 4 points (`0.36`). Eight worlds match four on
  win share (`0.40`) with a better place (`2.15` against `2.24`) for 15% more CPU. Four is the
  sweet spot.

One row points the other way: against three `heur@200` seats under leader focus (60 games), the
prior won `0.35` and no prior `0.30`. At 60 games the two intervals overlap almost entirely;
it is a reason to test the prior again once it can see cards, not a result.

<details>
<summary>Engineering notes: the matrix runs</summary>

Common to all: `v5` value mix (`net:value` weight 16 beside the hand-written signals),
`skip_pass=true; land_first=true; node_cache=256; tt=true; opponent_limit=2; prior_top_k=3;
widen_visits=16`; the prior, where on, at temperature 3.0 and floor 0.20.

| Run | Field | Games | Setting | Win share (95% CI) | Place | User CPU s | Peak RSS |
|---|---|---:|---|---|---:|---:|---:|
| `e1a` | 3 `heur@200`, leader | 60 | leader, 4 worlds, no prior | `0.30` (`0.202`–`0.398`) | `2.333` | 1,426.5 | 1,120 MB |
| `e1b` | 3 `heur@200`, leader | 60 | leader, 4 worlds, prior | `0.35` (`0.245`–`0.455`) | `2.317` | 1,404.3 | 1,323 MB |
| `e1c` | 3 `base@20` | 100 | max-n, 4 worlds, no prior | `0.45` (`0.370`–`0.530`) | `2.120` | 718.4 | 407 MB |
| `e2a` | 3 `base@20` | 100 | leader focus, prior | `0.35` (`0.265`–`0.435`) | `2.240` | 775.7 | 408 MB |
| `e2b` | 3 `base@20` | 100 | max-n, 4 worlds, prior | `0.40` (`0.315`–`0.485`) | `2.240` | 835.2 | 407 MB |
| `e2c` | 3 `base@20` | 100 | paranoid, all opponents, prior | `0.34` (`0.278`–`0.403`) | `2.310` | 838.7 | 407 MB |
| `e3a` | 3 `base@20` | 100 | max-n, 1 world, prior | `0.36` (`0.290`–`0.430`) | `2.310` | 683.6 | 224 MB |
| `e3b` | 3 `base@20` | 100 | max-n, 8 worlds, prior | `0.40` (`0.325`–`0.475`) | `2.150` | 961.3 | 411 MB |
| `e3c` | 3 `base@20` | 100 | max-n, 4 worlds, prior, no leaf settle | `0.33` (`0.269`–`0.392`) | `2.280` | 589.2 | 408 MB |

</details>

## 4. Offline nets: 18 models on held-out games

Self-play is slow; training is not. So the next question went offline: given the games already
played, which encoding, which net shape and which training recipe predict best? Every model
trained for 4 epochs on the same 230,954 decisions from the 1,024 games of seeds 1 to 256, and was
scored on the same 62,424 decisions from the 256 games of seeds 257 to 320. Value is scored by
Brier; the policy by its cross-entropy against the search's choice, lower is better.

The axes of the study:

- **Encoding.** `rows/2` is the encoding the live net uses. `rows/3` adds what a card does: 16
  effect tags read from each card's compiled program (removal, draw, ramp, wipe, tutor and so on),
  printed power and toughness for cards off the battlefield, counters split by kind, and options
  that say which ability, face and mode they use, what they cost and what they target. The
  exporter that builds it is offline only; `gx-encode` does not have it yet.
- **Shape.** `mlp/1` is the live net's shape (about 40,000 parameters). `mlp/2` adds wider
  pooling and lets each option see the other options. **Perceiver** lets 4 learned slots attend
  over every object on the board, so its cost grows linearly with the board.
- **Recipe.** `reg` adds value dropout, label smoothing and stronger weight decay; `aux` adds four
  training-only heads (final place, survival, the lead four turns on, and each option's search
  value), dropped at export; `mix` blends the search's root value into the target at `0.25`.

![rows/3 adds to every row of rows/2. Seat rows gain 8 features (28 in all): commander casts, untapped lands and mana sources, board power and toughness, creature count and two ranks. Object rows gain 24 (72 in all): printed power and toughness off the battlefield, 16 effect tags, mana production, counters by kind and two keyword summaries. Option rows gain 16 (32 in all): pass, keep and mulligan apart, the ability, face and mode, cost and mana left, speed, loyalty sign and target relations. Of 196 cards, the tags fire: removal 21, counter 0, trick 0, draw 8, ramp 7, wipe 3, tutor 5, token 22, life gain 11, drain or burn 27, pump 34, discard or mill 7, recursion 2, trigger 88, enters trigger 40, static 21.](img/36-rows3.svg)

The main finding is about the data, not the nets. 1,024 games give about 225 sampled decisions
a game, all sharing one outcome, so a value head can memorise games instead of learning
positions. Without regularisation, every richer encoding and every bigger net got worse on value
from the first epoch: `mlp/1` on `rows/3` scored `0.725` against `0.619` on `rows/2`, and the wide
`mlp/2` scored `0.79` to `0.94`, worse than a uniform guess. The policy, which has 230,954
distinct targets, kept improving through epoch 4.

![Eighteen models on one held-out set: value Brier against policy cross-entropy, lower is better on both. The wide mlp/2 models have the best policy and the worst value (0.69 to 0.94). The Perceiver models and the regularised mlp/1 models on rows/3 sit lowest; M4e has the best value Brier, 0.540, and M4b 0.569. From epoch 1 to epoch 4, M2b's value Brier grows from 0.94 to 1.03 and M0b's from 0.62 to 0.73, while M4b holds at 0.57 to 0.58 and M4e moves from 0.54 to 0.57.](img/36-models.svg)

The recipe cures it. Adding `reg`, `aux` and `mix` to `mlp/1` on `rows/3` took value Brier from
`0.725` to `0.540` and winner accuracy from `50.2%` to `57.0%`. Two models are the ones to promote:

- **`M4e`**: `mlp/1` on `rows/3` with the full recipe. Best value Brier of all 18 (`0.540` at its
  best epoch, `0.573` at epoch 4, against `0.619` and `0.731` for the `v5` design, `M0b`); late-game
  Brier `0.522`; winner named `57.0%` of the time. Policy cross-entropy `0.682` against `0.703`.
  41,826 parameters at inference, an estimated 9 µs an evaluation in `int8`.
- **`M4b`**: Perceiver (4 slots, width 32) on `rows/3` with the full recipe. Best early-game Brier
  of all 18 (`0.712` in turns 1 to 12, below `0.750` in every early bucket) and the steadiest value
  across epochs (`0.569` to `0.576`). Policy cross-entropy `0.678`. 48,770 parameters at inference,
  an estimated 15 µs.

What not to promote: the wide `mlp/2` as it stands. It has the best policy (`M2c-reg`: `0.665`,
top-1 `85.4%`) but its unnormalised pooling memorises outcomes (value Brier `0.69` to `1.03`).
Its option-to-option context is worth keeping beside a Perceiver or `mlp/1` board encoder. And
not the bigger nets (105,000 to 415,000 parameters): on 1,024 games they overfit value sooner than
the 42,000 to 49,000 parameter ones. Scale width after there are more games.

Two cautions. These are offline scores: neither winner has played a game, and a better Brier is
not yet a better win share. And the speeds are estimates from multiply counts, not measured
`int8` runs.

<details>
<summary>Engineering notes: all 18 models</summary>

`BV`: the epoch with the best value Brier. Turn buckets are turns 1 to 12 and 13 on. `est i8` is
estimated from multiply-accumulate counts at 60 objects and 8 options.

| Model | Shape | Rows | Recipe | Params | Est `i8` | BV Brier all | BV turns 1–12 | BV turns 13+ | Winner / leader top-1 | Ep 4 Brier all | Ep 4 policy XE |
|---|---|---|---|---:|---:|---:|---:|---:|---|---:|---:|
| `M0a` | `mlp/1` 16/32 | 2 | base | 11,058 | 2.6 µs | 0.6117 | 0.7549 | 0.5991 | 54.0% / 57.9% | 0.6558 | 0.7085 |
| `M0b` | `mlp/1` 32/64, the `v5` design | 2 | base | 39,522 | 7.6 µs | 0.6191 | 0.7532 | 0.6073 | 53.0% / 57.5% | 0.7311 | 0.7029 |
| `M1a` | `mlp/2` 32/64 | 2 | base | 105,186 | 15.4 µs | 0.7883 | 0.7792 | 0.7891 | 50.2% / 54.6% | 0.8664 | 0.6930 |
| `M1b` | `mlp/2` 64/128 | 2 | base | 411,074 | 56.2 µs | 0.8556 | 0.9043 | 0.8514 | 49.5% / 53.0% | 0.9168 | 0.6905 |
| `M2a` | `mlp/1` 32/64 | 3 | base | 41,826 | 9.0 µs | 0.7251 | 0.8605 | 0.7132 | 50.2% / 54.4% | 0.8234 | 0.6830 |
| `M2b` | `mlp/2` 32/64 | 3 | base | 107,490 | 16.8 µs | 0.9380 | 0.9214 | 0.9395 | 46.1% / 50.9% | 1.0279 | 0.6773 |
| `M2c` | `mlp/2` 64/128 | 3 | base | 415,682 | 59.0 µs | 0.9327 | 0.9290 | 0.9330 | 47.6% / 48.6% | 0.9880 | 0.6714 |
| `M2b-reg` | `mlp/2` 32/64 | 3 | reg | 107,490 | 16.8 µs | 0.7564 | 0.8965 | 0.7441 | 44.7% / 48.2% | 0.7564 | 0.6697 |
| `M2c-reg` | `mlp/2` 64/128 | 3 | reg | 415,682 | 59.0 µs | 0.6931 | 0.8021 | 0.6835 | 50.0% / 53.6% | 0.6972 | 0.6652 |
| `M3c` | Perceiver 4, d32 | 2 | reg | 47,234 | 13.5 µs | 0.5808 | 0.7297 | 0.5677 | 52.1% / 56.9% | 0.6250 | 0.6930 |
| `M3a` | Perceiver 4, d32 | 3 | reg | 48,770 | 14.8 µs | 0.5706 | 0.7240 | 0.5571 | 52.9% / 55.8% | 0.6246 | 0.6769 |
| `M3b` | Perceiver 8, d64 | 3 | reg | 181,762 | 61.5 µs | 0.5924 | 0.7234 | 0.5809 | 52.1% / 55.2% | 0.6928 | 0.6741 |
| `M4a` | Perceiver 4, d32 | 3 | reg+aux | 48,902 | 14.8 µs | 0.5759 | 0.7249 | 0.5628 | 53.0% / 56.4% | 0.6312 | 0.6800 |
| `M4b` | Perceiver 4, d32 | 3 | reg+aux+mix | 48,902 | 14.8 µs | 0.5685 | 0.7122 (ep 3) | 0.5551 | 54.5% / 56.3% | 0.5762 | 0.6782 |
| `M4f` | Perceiver 4, d48 | 3 | reg+aux+mix | 104,838 | 30.0 µs | 0.5917 | 0.7313 | 0.5794 | 51.3% / 54.1% | 0.6196 | 0.6763 |
| `M4c` | `mlp/2` 32/64 | 3 | reg+aux | 107,750 | 16.8 µs | 0.6473 | 0.8175 | 0.6323 | 51.9% / 54.7% | 0.6719 | 0.6737 |
| `M4d` | `mlp/1` 32/64 | 3 | reg+aux | 42,086 | 9.0 µs | 0.5596 | 0.7819 | 0.5401 | 55.8% / 60.1% | 0.5960 | 0.6835 |
| `M4e` | `mlp/1` 32/64 | 3 | reg+aux+mix | 42,086 | 9.0 µs | 0.5401 | 0.7443 (0.7335 at ep 4) | 0.5222 | 57.0% / 59.4% | 0.5734 | 0.6824 |

Params count the training-only heads; at export `M4e` has 41,826 and `M4b` 48,770. A uniform guess
scores Brier `0.7500` everywhere and an argmax regret of `1.864` points; the 18 models range
`0.177` to `0.211`. Recipes: `base` value weight 0.25, weight decay 1e-2; `reg` value weight 0.15,
weight decay 2e-2, value dropout 0.35, smoothing 0.15; `aux` heads weighted 0.5 (place), 0.25
(survival), 0.3 (lead four turns on) and 0.25 (option value); `mix` target `0.75` outcome +
`0.25` root value.

</details>

## 5. What comes next

In the order the reports rank them:

1. **`rows/3` in the engine.** Add the 16 effect tags to `CardFacts` in `gx-encode`, build
   `rows/3` and its fused evaluation in `gx-infer`, then play `M4e` live under max-n at 200
   simulations, prior on against prior off. This is the test of whether a card-aware prior turns
   the 5-point loss of section 1 into a gain.
2. **The training recipe in `gx-train`.** The four auxiliary heads and the value regularisation,
   all computable from the existing training logs, and the held-out split by seed alone.
3. **One or two distilled rounds from deep search.** Trimmed self-play at 1,600 simulations with
   no prior, training a value-first net, to see how much cleaner deep-search targets make the value
   head. The matrix suggests max-n at 200 simulations as the cheaper generator to try beside it. Not many rounds on `rows/2`: section 1 shows that ladder is flat.
4. **The Perceiver in `gx-infer`** (`M4b`'s shape, with the option-to-option context of `mlp/2`)
   for the generation after that, and a wider net only once there are more than 1,024 games.

The reports' [reading list](https://github.com/mtg-by-numbers/gaussian/blob/78fe2a050b5227b20ebdcffe0ba966d2d8869de4/docs/reports/commander-bot-iterations/literature-and-citations.md)
maps each of these to published work, among them policy targets that stay sound at small budgets
and running full searches on only a fraction of self-play moves.

## Results log

One row per batch of experiments, dated by when its report landed. **Writers of later
experiments: add a section above this one for your batch, and append a row here; leave the
earlier rows and sections as they were measured.**

<details>
<summary>Results log: 8 batches, 2026-12-06 to 2026-12-07</summary>

| Date | Batch | Games | Headline | Section |
|---|---|---|---|---|
| 2026-12-06 | Generations `v1`–`v5`: five self-play rounds, then each against three `base` seats | 1,280 self-play; 300 a rung | Flat: `0.257` to `0.267`, every interval across `0.25` | [1](#1-the-generation-ladder-and-what-the-prior-costs) |
| 2026-12-06 | `v5` knobs: value weight, prior, training target, search type, at 20 simulations | 200 an arm | No prior: `0.315` (`0.263`–`0.367`); prior alone: `0.190` | [1](#1-the-generation-ladder-and-what-the-prior-costs) |
| 2026-12-06 | `v4` value audit on the games that made `v5` | 256 (499,392 decisions) | Winner named `50.9%` in turns 13 on; Brier `0.611` | [1](#1-the-generation-ladder-and-what-the-prior-costs) |
| 2026-12-06 | 1,600 simulations, plain and with resume (`a1`, `a2`) | 16 each | `0.4375`; replay `−52.8%`, CPU `1.51x` less | [2](#2-deep-search-seeing-round-the-table) |
| 2026-12-07 | Trimming at 1,600 simulations (`a3`, `a4`) | 16 each | CPU `2.58x` less than `a1` | [2](#2-deep-search-seeing-round-the-table) |
| 2026-12-07 | Scaling ladder (`b1`–`b5`) | 100 each | `0.370` / `0.390` / `0.430` at 100 / 400 / 1,600; `0.620` against `hbot`; `0.310` at equal budget | [2](#2-deep-search-seeing-round-the-table) |
| 2026-12-07 | Search-type matrix at 200 simulations (`e1a`–`e3c`) | 60 or 100 each | Max-n, no prior: `0.450` at 5.3 times less CPU; no leaf settle `−7` points | [3](#3-the-search-type-matrix-at-200-simulations) |
| 2026-12-07 | Offline nets `M0`–`M4`: 18 models, `rows/2` and `rows/3` | 1,024 train; 256 held out | `M4e` Brier `0.540`; `M4b` early-game Brier `0.712` | [4](#4-offline-nets-18-models-on-held-out-games) |

</details>

*Next in this series: the next batch of experiments, added to this page.*
