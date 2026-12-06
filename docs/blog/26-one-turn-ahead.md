# One turn ahead: what the search seat sees, and what measuring it fixed

The tree search was measured for a day: how far a simulation gets, what it assumes about
hidden cards, what a game costs, and whether scoring a leaf further out helps. Scoring it
one to three turn boundaries out is worth 4 to 5 points of win share against the base
policy, and more simulations alone are worth nothing. The measuring also found three
accidents that cost time, two loops and one hang in the engine. For how the search works,
read the [primer](13-search-primer.md) first; for its settings, [page 17](17-search-knobs.md).

![At any budget most simulations end in the root's own turn or the next seat's; under 1% reach the seat's own next turn.](img/26-where-it-ends.svg)

Each bar is every simulation of a search, split by the turn it ended in. Sixteen times
the budget moves the split one colour to the right.

<div class="stats cols3"><a class="stat" href="#1-a-search-sees-about-one-turn-ahead"><span class="stat-q">Simulations ended by the next seat's turn</span><span class="stat-v">92%</span><span class="stat-u">at 100 simulations; 76% at 1,600</span><span class="stat-c">measured at a65b8f751</span></a><a class="stat" href="#3-scoring-a-leaf-further-out"><span class="stat-q">Scoring a leaf two turns out</span><span class="stat-v">+0.048</span><span class="stat-u">win share over the control, at 3.1 times the cost</span><span class="stat-c">measured at c50287226</span></a><a class="stat" href="#3-scoring-a-leaf-further-out"><span class="stat-q">Four times the simulations</span><span class="stat-v">-0.005</span><span class="stat-u">win share over the control, at 5.0 times the cost</span><span class="stat-c">measured at c50287226</span></a><a class="stat" href="#4-what-a-game-costs-and-where-the-time-goes"><span class="stat-q">Forced passes</span><span class="stat-v">93%</span><span class="stat-u">of the decisions a simulation's walk answers</span><span class="stat-c">measured at a65b8f751</span></a><a class="stat" href="#4-what-a-game-costs-and-where-the-time-goes"><span class="stat-q">The search's share of a game</span><span class="stat-v">99%</span><span class="stat-u">0.83 core-seconds against 0.008 for the base policy alone</span><span class="stat-c">measured at c50287226 and a65b8f751</span></a><a class="stat" href="#5-what-the-measuring-fixed"><span class="stat-q">Engine defects fixed</span><span class="stat-v">6</span><span class="stat-u">three that cost time, two loops and one hang</span><span class="stat-c">#2492 to #2519, all merged</span></a></div>

Read from gaussian commit
[`c50287226`](https://github.com/mtg-by-numbers/gaussian/tree/c50287226986a1a92832e8e45d126ae4aa029657)
(2026-12-05). Every number is from a release build of the paired harness
(`cargo build --release -p gx-run --example pair`), four fixed deck lists with stand-ins,
four games a seed with the measured seat in each chair once. A number tagged with another
commit was measured there and is not re-measured. The turn arm is a local branch and
is not on main; section 3 says what it adds.

## 1. A search sees about one turn ahead

The default tree arm (100 simulations, leaves settled, the `hbot` walk) was traced in 16
games against three `hbot` seats. At every fifth point where the seat searched, the same
root was searched again at 400 and 1,600 simulations with the same seed: 195 roots.

Four turn boundaries bring the game back round to the searching seat. The figure at
the top of the page counts them: almost no simulation gets there, at any budget.

| Per search | 100 simulations | 400 | 1,600 |
|---|---|---|---|
| Simulations run before the gap stop, mean | 62 | 241 | 947 |
| Leaf depth in searched points, median (90th percentile) | 4 (7) | 6 (11) | 8 (15) |
| Game decisions from root to leaf, median (90th percentile) | 26 (61) | 39 (75) | 51 (86) |
| Simulations that reach the seat's own next turn | 0.03% | 0.3% | 0.7% |
| Searches that choose differently from the 100-simulation one | n/a | 5.6% | 10.8% |

- **Sixteen times the budget doubles the depth.** It still ends inside the next seat's
  turn, and it changes the chosen action in about one search in ten.
- **Forced decisions are never nodes.** A decision with one legal action is answered by
  the walk. Of 601 sampled points, 406 had one candidate once mana abilities were set
  aside, so no tree was built there.
- **A searched root is narrow.** 114 of the 195 roots had two candidates; the mean is 2.7
  and the cap is six (`MAX_CANDIDATES`).
- **The walk cap is 48 decisions a simulation.** A deeper tree spends them before it
  reaches a new point: 3% of walks hit the cap at 100 simulations and 13% at 1,600.

Measured at [`a65b8f751`](https://github.com/mtg-by-numbers/gaussian/tree/a65b8f751e3058b05c20b830a4770f4b87191aeb)
with a local trace, seeds 301 to 304.

## 2. It knows every list and nothing about a hand

No belief about hidden cards is formed. Each simulation plays in a world where every
opponent's hand and library are dealt again, evenly, from that opponent's own hidden
cards ([`gx-search::determinise`](https://github.com/mtg-by-numbers/gaussian/blob/c50287226986a1a92832e8e45d126ae4aa029657/crates/gx-search/src/determinise.rs)).

- **The list is exact.** The search has each opponent's true list card for card. That is
  more than a player has, who can at best infer the list from the commander.
- **The hand is unknown and nothing narrows it.** A pass with mana open, a missed land
  drop or a card shown and shuffled away does not move the deal.
- **What an honest version needs** is the hand: which cards an opponent holds given what
  it has done. [Page 25](25-belief-signals-mixing.md) designs that; it is not built.

## 3. Scoring a leaf further out

Section 1 says more simulations do not reach further. This section moves the point where
a leaf is scored instead.

![The control scores a leaf once the stack is empty; the turn arm has the base policy play on for N turn boundaries and scores there.](img/26-leaf-point.svg)

The control is main's default: `leaf_settle: Settle::Stack`. The turn arm is one more
`Settle` variant and one arm option, 27 added lines on a local branch. It has its own
cap of 160 decisions a turn boundary in place of the walk cap.

![One, two and three turn boundaries out win 0.395 to 0.400 against the control's 0.352; four times the simulations wins 0.347.](img/26-win-share.svg)

- **One, two and three turn boundaries out gain the same:** +0.043, +0.048 and +0.045
  over the control. Paired against each other they do not differ: two less one is +0.005
  [-0.038, +0.048].
- **One is the cheap point.** It costs 2.0 times the control, where two costs 3.1 times.
- **A full round gains nothing measurable:** +0.015 [-0.035, +0.065].
- **More simulations alone gain nothing.** Four times the budget costs 5.0 times as much
  and lands on the control.
- **Budget pays once the leaf is further out.** Two out at 400 simulations is +0.083
  [+0.041, +0.124] over the control at 400. Over two out at 100 it is +0.030
  [-0.012, +0.072], so that step is likely and not shown.

<details>
<summary>Full numbers: seven arms against three hbot seats, 7 rows</summary>

| Arm, seeds 51 to 150 | Simulations | Win share, 95% interval | Paired difference from the control at 100 | Core-seconds a game |
|---|---|---|---|---|
| Control: score once the stack is empty | 100 | 0.352 [0.314, 0.391] | n/a | 0.83 |
| Score 1 turn boundary out | 100 | 0.395 [0.359, 0.431] | +0.043 [-0.004, +0.089] | 1.63 |
| 2 out | 100 | 0.400 [0.365, 0.435] | +0.048 [+0.003, +0.092] | 2.57 |
| 3 out | 100 | 0.398 [0.354, 0.441] | +0.045 [-0.007, +0.097] | 3.33 |
| 4 out, a full round | 100 | 0.367 [0.334, 0.401] | +0.015 [-0.035, +0.065] | 3.63 |
| Control | 400 | 0.347 [0.314, 0.381] | -0.005 [-0.041, +0.031] | 4.17 |
| 2 out | 400 | 0.430 [0.393, 0.467] | +0.077 [+0.038, +0.117] | 9.59 |

Four games a seed, 400 games a row. The control rows and two out at 100 were measured at
`c50287226`. The other four rows were measured at `c50287226` plus the fix of
[#2519](https://github.com/mtg-by-numbers/gaussian/pull/2519), without which one seed of
the four-out arm never ends (section 5). A control chunk replayed with that fix is the
same, field for field. The four later rows' costs were taken on a busier machine.

</details>

`hbot` is a weaker field than the search arm, so that chart is a screen. The arm was
then set against the arm it would replace: one seat of it against three control seats.

![Against three control seats the two-turn arm wins 0.298 over 400 seeds and the one-turn arm 0.318 over 100; an even share is 0.25.](img/26-head-to-head.svg)

- **The planned 100 seeds did not settle the two-turn arm.** Their interval includes an
  even share.
- **The 300 added seeds do.** They were added because the first row was inconclusive, so
  the pooled row leans slightly in the arm's favour. The added block alone is the fair
  confirmation.
- **The one-turn arm clears even on its first 100 seeds.** Paired on those seeds, one out
  less two out is +0.041 [-0.009, +0.090], so the two are not told apart.
- **No game was capped or stalled** in the 4,400 games above this line. The one-turn
  head-to-head had one capped game, which is counted, and one game the engine refused,
  which is left out (section 6).

<details>
<summary>Full numbers: the head-to-head, 4 rows</summary>

| One seat of the turn arm against three control seats | Seeds | Win share, 95% interval | Over an even 0.250 |
|---|---|---|---|
| 2 out, seeds 2001 to 2100, as planned | 100 | 0.278 [0.240, 0.315] | +0.028 |
| 2 out, seeds 2101 to 2400, added after the first row | 300 | 0.305 [0.284, 0.326] | +0.055 |
| 2 out, all 400 | 400 | 0.298 [0.280, 0.316] | +0.048 |
| 1 out, seeds 2001 to 2100 | 100 | 0.318 [0.281, 0.355] | +0.068 |

The two-out rows were measured at `c50287226`, the one-out row at `c50287226` plus the
fix of #2519.

</details>

An earlier run of the first three arms, on a binary with local loop patches, had +0.072
for two out against `hbot` and 0.320 head-to-head. Between the two runs 45 commits
landed, some of which change which cards compile, so they are two draws of one comparison.

No default has changed.

## 4. What a game costs, and where the time goes

A search game costs 0.83 core-seconds at 100 simulations (section 3's control). A game
with `hbot` at every seat cost 0.008 at `a65b8f751`, so the search is 99% of a search game.

![The engine step inside simulations is 58.6% of a search game's time; the derived-state pull and the legal listing are each over a third.](img/26-cost.svg)

The rows overlap, because a listing includes the pulls it makes. Sampled over 40 search
games with the first three fixes of section 5 in, at
[`111955bda`](https://github.com/mtg-by-numbers/gaussian/tree/111955bda400ae29e77354465103844f3513dfc9)
plus those fixes.

<details>
<summary>Full numbers: where the time goes, 5 rows</summary>

| Where, as a share of game-playing time | Share | Largest part |
|---|---|---|
| Engine step inside simulations | 58.6% | holds most of the two rows below |
| Derived-state pull | 36.9% | characteristics refresh, about 21% |
| Legal listing | 35.2% | cast listing 14.3%, activation listing 7.6% |
| Policy ask (`hbot`) | 15.4% | decoding every listed object, 6.5% |
| World build, once a simulation | 14.6% | listing the root's answers again in the redealt world, 10.8% |

</details>

- **93% of the decisions a walk answers are forced passes:** a priority pass with one
  legal action, 1,891,734 of 2,036,971 (measured at `a65b8f751`). Each pays for a full
  legal listing and a policy ask.
- **The profile is flat.** No single accident is left in games that end. The next gains
  are structural: fewer pulls that refresh characteristics, a cheaper listing at a forced
  pass, one object decode per ask.

## 5. What the measuring fixed

Six defects turned up while sections 1 to 4 were measured. All six fixes are merged.

<details>
<summary>Full numbers: the six fixes, 6 rows</summary>

| Found as | Cause | Fix | Effect |
|---|---|---|---|
| a step in the pinned bench rows | a program flag that scanned every card on each cast listing | [#2492](https://github.com/mtg-by-numbers/gaussian/pull/2492): decided once per program | real game, a decision: 17,454 to 11,970 instructions with the next row (measured at `111955bda`) |
| the same step | a second flag of the same shape | [#2492](https://github.com/mtg-by-numbers/gaussian/pull/2492) | counted in the row above |
| 1.24 million forced rebuilds in 16 games | a static whose condition reads a designation was always dirty, so every pull rebuilt the effects table | [#2493](https://github.com/mtg-by-numbers/gaussian/pull/2493): rebuilt only when what it reads moved | search games: 4,375 G to 3,501 G instructions with the rows above (measured at `111955bda`) |
| 4 to 5% of games capped | the mana window listed a `{T}` ability that left the cost unpayable (CR 601.2g, 605.3a) | [#2497](https://github.com/mtg-by-numbers/gaussian/pull/2497) | 10 capped games of 200 to 0 |
| one capped game left | a commander's mana value was counted in two zones only (CR 903.3e) | [#2494](https://github.com/mtg-by-numbers/gaussian/pull/2494): counted in every zone | 1 capped game of 160 to 0 |
| a seed that never finished | an op asked again for a cast that could not begin (CR 601.2c) | [#2519](https://github.com/mtg-by-numbers/gaussian/pull/2519) | no end to 17 s for the seed's four games |

</details>

### Capped games were loops inside one turn

A game that ends takes 1,150 to 1,910 decisions. A capped game stopped its turn counter
and had one seat repeat the same two or three decisions to the cap of 8,000.

![In a capped game the engine found a cost unpayable, rolled back without telling the seat and posed the same decision again.](img/26-capped.svg)

- **The engine rolled back without asking,** and posed the same decision over a store
  that was byte for byte the same. A policy with no memory answers as it did.
- **Two causes, both in the engine.** The mana window offered a dead end, and a cost was
  priced differently before and after its card moved to the stack.
- **A harness guard was written and not landed.** With both causes fixed it never fired:
  0 capped games and 0 guard firings in 160 games and in 100 four-search-seat games.
- **A window option that is dropped** is one whose only outcome was that rollback, so no
  reachable game is lost.

### The seed that never finished was a hang

One seed of the four-turn arm did not end. The loop it was in poses no decision, so the
decision cap never fires.

![In the hang an op asked for a cast that could not begin, nothing was pushed, and the op ran again inside the same engine step.](img/26-hang.svg)

- **The op** plays the card a hideaway permanent exiled (CR 702.75a). For a nonland card
  it asks the resolving frame for a cast and runs again when that returns.
- **When the cast cannot begin** (no legal choice for a target, CR 601.2c) nothing is
  pushed and the card is still in exile. The first time, turning the card face up
  happened to mark the op done; the second time nothing did.
- **Measured:** the target test ran 919 million times in five minutes for one exiled
  card. With the fix the seed's four games take 17 seconds.
- **Still open:** the card is turned face up before the cast is known to be possible, so
  a refused cast leaves it revealed (CR 601.2e, 734.1). The 406.3a row of the
  [zones rules page](../rules/400-408-zones.md) records that as open.

## 6. What is not done

- **The turn arm is not on main.** Proposing it as an arm, with no default flip, is a
  small change; it has not been proposed.
- **Not measured:** other deck lists, one turn boundary out at 400 simulations, and a
  head-to-head for the one-turn arm beyond 100 seeds.
- **Two more engine defects, found by the one-turn head-to-head, are not fixed on main.**
  - A crew cost offered a creature of negative power whose tap could only roll the
    activation back (CR 702.122a, 107.1b): one game capped.
  - A combat of 65 attackers staged 197 rows of damage where the buffer holds 184
    (CR 510.2): the engine refused the game.
- **A belief over hands** (section 2) and **cheaper forced passes** (section 4) are the
  two structural items the measurements point at.

<details>
<summary>Where it lives</summary>

- The search and its settings: `crates/gx-search/src/sim.rs` (`Config`, `Settle`), `crates/gx-search/src/tree/`.
- The settle walk: `crates/gx-search/src/sim/walk.rs` (`settle`).
- The redeal: `crates/gx-search/src/determinise.rs`.
- The paired harness and its arm names: `crates/gx-run/src/pair/` (`search_arm.rs`); run with `cargo run --release -p gx-run --example pair`.
- The hideaway ops: `crates/gx-core/src/exec/hideaway.rs`; a cast during a resolution: `crates/gx-core/src/control/cast/resolving.rs`.
- The mana window: `crates/gx-core/src/control/activate/sacrifice.rs`.

</details>
