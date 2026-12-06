# One turn ahead: what the search seat sees, and what measuring it fixed

*Building a bot · part 8 of 13*


How far ahead does our tree search actually look? We spent a day measuring it: how far a
simulation gets, what it assumes about hidden cards, what a game costs, and whether
scoring a position further out helps. The answer is about one turn, and buying more
simulations does not change that. Moving the point where a position is scored does.

> **The short version**
>
> - **The search sees about one turn ahead.** Almost every simulation ends in the searching
>   seat's own turn or the next seat's, and sixteen times the budget barely moves that.
> - **Scoring a position one to three turn boundaries out wins about 4 to 5 points more** of
>   the games against the base policy. Four times the simulations wins nothing.
> - **The search knows every opponent's deck list exactly and nothing about their hands.**
>   That is both more and less than a player at the table knows.
> - **The search is 99% of a search game's cost,** and 93% of the decisions inside a simulation
>   are forced passes that still pay full price.
> - **Measuring it found six engine defects:** three that cost time, two loops and one hang.
>   All six are fixed.

*Previously in this series: [One interface for many nets](24-one-interface-for-nets.md), the contract a learned net plugs into.*

For how the search works, read the [primer](13-search-primer.md) first; for its settings,
[part 5](17-search-knobs.md).

<div class="stats cols3"><a class="stat" href="#1-a-search-sees-about-one-turn-ahead"><span class="stat-q">Simulations ended by the next seat's turn</span><span class="stat-v">92%</span><span class="stat-u">at 100 simulations; 76% at 1,600</span><span class="stat-c">measured at a65b8f751</span></a><a class="stat" href="#3-scoring-a-leaf-further-out"><span class="stat-q">Scoring a leaf two turns out</span><span class="stat-v">+0.048</span><span class="stat-u">win share over the control, at 3.1 times the cost</span><span class="stat-c">measured at c50287226</span></a><a class="stat" href="#3-scoring-a-leaf-further-out"><span class="stat-q">Four times the simulations</span><span class="stat-v">-0.005</span><span class="stat-u">win share over the control, at 5.0 times the cost</span><span class="stat-c">measured at c50287226</span></a><a class="stat" href="#4-what-a-game-costs-and-where-the-time-goes"><span class="stat-q">Forced passes</span><span class="stat-v">93%</span><span class="stat-u">of the decisions a simulation's walk answers</span><span class="stat-c">measured at a65b8f751</span></a><a class="stat" href="#4-what-a-game-costs-and-where-the-time-goes"><span class="stat-q">The search's share of a game</span><span class="stat-v">99%</span><span class="stat-u">0.83 core-seconds against 0.008 for the base policy alone</span><span class="stat-c">measured at c50287226 and a65b8f751</span></a><a class="stat" href="#5-what-the-measuring-fixed"><span class="stat-q">Engine defects fixed</span><span class="stat-v">6</span><span class="stat-u">three that cost time, two loops and one hang</span><span class="stat-c">#2492 to #2519, all merged</span></a></div>

A few words used throughout. The **base policy** is the fast policy that answers every
decision the search does not own, for every seat; here it is `hbot`. A **turn boundary** is
the moment one seat's turn hands over to the next; in a four-seat game, four of them bring
play back round to the searching seat. **Win share** is the fraction of games a seat wins,
so an even share among four seats is 0.25. An **arm** is one configuration of the bot under
test, and the **control** is the arm we compare against: main's default.

<details>
<summary>Engineering notes: how it was measured</summary>

Read from gaussian commit
[`c50287226`](https://github.com/mtg-by-numbers/gaussian/tree/c50287226986a1a92832e8e45d126ae4aa029657)
(2026-12-05). Every number is from a release build of the paired harness
(`cargo build --release -p gx-run --bin pair`), four fixed deck lists with stand-ins,
four games a seed with the measured seat in each chair once. A number tagged with another
commit was measured there and is not re-measured. The turn arm is a local branch and
is not on main; section 3 says what it adds.

</details>

## 1. A search sees about one turn ahead

We started with the simplest question: when the search plays a game forward in its head,
where does that simulation stop?

We traced the default search (100 simulations a decision) through 16 games against three
base-policy seats. At every fifth decision the search made, we froze the position and
searched it again at 400 and at 1,600 simulations, same seed, to see what a bigger budget
buys. That gave 195 positions to compare.

![At any budget most simulations end in the root's own turn or the next seat's; under 1% reach the seat's own next turn.](img/26-where-it-ends.svg)

Each bar is every simulation of a search, split by the turn it ended in. Sixteen times the
budget moves the split only one colour to the right.

- **More budget goes deeper, not further.** Sixteen times the simulations roughly doubles
  how deep the tree grows, but it still ends inside the next seat's turn. Getting back to
  the searching seat's own next turn happens in well under 1% of simulations at any budget.
- **A bigger budget rarely changes the answer.** The 1,600-simulation search chose a
  different action from the 100-simulation one about one time in ten.
- **Most decisions never reach the search at all.** A decision with only one legal action
  is answered without building a tree. Two thirds of the decisions we sampled were like that.
- **When the search does run, the choice is narrow:** usually two options, 2.7 on average,
  and never more than six.
- **Deeper trees run into a cap.** Each simulation answers at most 48 decisions on its way
  to a new position, and the deeper the tree, the more often that cap is hit first.

<details>
<summary>Engineering notes: the trace, 5 rows</summary>

The default tree arm (100 simulations, leaves settled, the `hbot` walk) was traced in 16
games against three `hbot` seats. At every fifth point where the seat searched, the same
root was searched again at 400 and 1,600 simulations with the same seed: 195 roots. Four
turn boundaries bring the game back round to the searching seat.

| Per search | 100 simulations | 400 | 1,600 |
|---|---|---|---|
| Simulations run before the gap stop, mean | 62 | 241 | 947 |
| Leaf depth in searched points, median (90th percentile) | 4 (7) | 6 (11) | 8 (15) |
| Game decisions from root to leaf, median (90th percentile) | 26 (61) | 39 (75) | 51 (86) |
| Simulations that reach the seat's own next turn | 0.03% | 0.3% | 0.7% |
| Searches that choose differently from the 100-simulation one | n/a | 5.6% | 10.8% |

- Forced decisions are never nodes: a decision with one legal action is answered by the
  walk. Of 601 sampled points, 406 had one candidate once mana abilities were set aside, so
  no tree was built there.
- A searched root is narrow: 114 of the 195 roots had two candidates; the mean is 2.7 and
  the cap is six (`MAX_CANDIDATES`).
- The walk cap is 48 decisions a simulation. A deeper tree spends them before it reaches a
  new point: 3% of walks hit the cap at 100 simulations and 13% at 1,600.

Measured at [`a65b8f751`](https://github.com/mtg-by-numbers/gaussian/tree/a65b8f751e3058b05c20b830a4770f4b87191aeb)
with a local trace, seeds 301 to 304.

</details>

## 2. It knows every list and nothing about a hand

A simulation has to play out cards the searching seat cannot see. How does it fill them in?

It does not reason about them at all. Each simulation plays in its own **world**: one full
guess at every card the seat cannot see. To make one, every opponent's hand and library are
shuffled together and dealt again, evenly, from that opponent's own hidden cards.

![What a player at the table knows against what the search assumes: the list exactly, the hand dealt again with nothing to narrow it.](img/26-knows.svg)

- **The deck list is exact.** The search has each opponent's true list, card for card. A
  player has less: at best they infer the list from the commander.
- **The hand is a blind guess.** Nothing an opponent does narrows it. Passing with mana open,
  missing a land drop, or showing a card and shuffling it away does not move the deal.
- **The honest version** would estimate the hand: which cards an opponent likely holds given
  what it has done. [Part 6](25-belief-signals-mixing.md) designs that; it is not built yet.

<details>
<summary>Engineering notes: the redeal</summary>

No belief about hidden cards is formed. The redeal is
[`gx-search::determinise`](https://github.com/mtg-by-numbers/gaussian/blob/c50287226986a1a92832e8e45d126ae4aa029657/crates/gx-search/src/determinise.rs).

</details>

## 3. Scoring a leaf further out

Section 1 showed that more simulations do not see further. So we tried the other lever: keep
the budget, and change where a position is scored.

When the tree adds a new position, the base policy first plays on until the stack is empty;
then the position (the **leaf**) is scored. Our experiment, the **turn arm**, lets the base
policy keep playing for a set number of turn boundaries before scoring.

![The control scores a leaf once the stack is empty; the turn arm has the base policy play on for N turn boundaries and scores there.](img/26-leaf-point.svg)

We first played one search seat against three base-policy seats over 100 seeds.

![One, two and three turn boundaries out win 0.395 to 0.400 against the control's 0.352; four times the simulations wins 0.347.](img/26-win-share.svg)

- **One, two and three turn boundaries out all gain about the same,** four to five points of
  win share over the control. Compared directly with each other, they cannot be told apart.
- **One turn out is the bargain.** It costs about twice the control; two out costs about
  three times.
- **A full round (four out) gains nothing measurable.**
- **More simulations alone gain nothing.** Four times the budget costs five times as much
  and lands right on the control.
- **Budget starts paying once the leaf is further out.** Two out at 400 simulations beats the
  control at 400 by about eight points, and probably beats two out at 100 too, though that
  last step is not yet clear of noise.

<details>
<summary>Engineering notes: the arm, and the seven arms against three hbot seats, 7 rows</summary>

The control is main's default: `leaf_settle: Settle::Stack`. The turn arm is one more
`Settle` variant and one arm option, 27 added lines on a local branch. It has its own cap of
160 decisions a turn boundary in place of the walk cap.

Differences, with 95% intervals: one, two and three out are +0.043, +0.048 and +0.045 over the
control. Paired against each other they do not differ: two less one is +0.005
[-0.038, +0.048]. One out costs 2.0 times the control, two out 3.1 times. Four out, a full
round: +0.015 [-0.035, +0.065]. Four times the budget costs 5.0 times as much. Two out at 400
simulations is +0.083 [+0.041, +0.124] over the control at 400; over two out at 100 it is
+0.030 [-0.012, +0.072], so that step is likely and not shown.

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

### The real test: against the arm it would replace

The base policy is a weaker opponent than any search seat, so beating it is only a screen.
The real question is whether the turn arm beats the current search. So we sat one turn-arm
seat down against three control seats.

![Against three control seats the two-turn arm wins 0.298 over 400 seeds and the one-turn arm 0.318 over 100; an even share is 0.25.](img/26-head-to-head.svg)

- **The planned 100 seeds were not enough for the two-turn arm.** Its result could still have
  been an even share.
- **300 more seeds settled it**, at about 0.30 against an even 0.25. Because we added them
  only after the first result came back inconclusive, the pooled number leans slightly in
  the arm's favour; the added block on its own is the fair confirmation.
- **The one-turn arm cleared even on its first 100 seeds,** and on those seeds it cannot be
  told apart from the two-turn arm.
- **The games were clean.** No game was capped or stalled in the 4,400 games before the
  one-turn head-to-head, which had one capped game (counted) and one game the engine
  refused (left out; section 6).

<details>
<summary>Engineering notes: the head-to-head, 4 rows</summary>

Paired on seeds 2001 to 2100, one out less two out is +0.041 [-0.009, +0.090].

| One seat of the turn arm against three control seats | Seeds | Win share, 95% interval | Over an even 0.250 |
|---|---|---|---|
| 2 out, seeds 2001 to 2100, as planned | 100 | 0.278 [0.240, 0.315] | +0.028 |
| 2 out, seeds 2101 to 2400, added after the first row | 300 | 0.305 [0.284, 0.326] | +0.055 |
| 2 out, all 400 | 400 | 0.298 [0.280, 0.316] | +0.048 |
| 1 out, seeds 2001 to 2100 | 100 | 0.318 [0.281, 0.355] | +0.068 |

The two-out rows were measured at `c50287226`, the one-out row at `c50287226` plus the
fix of #2519.

An earlier run of the first three arms, on a binary with local loop patches, had +0.072
for two out against `hbot` and 0.320 head-to-head. Between the two runs 45 commits
landed, some of which change which cards compile, so they are two draws of one comparison.

</details>

No default has changed.

## 4. What a game costs, and where the time goes

A game with a search seat costs 0.83 core-seconds at 100 simulations (section 3's
control). A game with the base policy in every seat cost 0.008 at `a65b8f751`. So the search
is 99% of a search game. Where does that time go?

![The engine step inside simulations is 58.6% of a search game's time; the derived-state pull and the legal listing are each over a third.](img/26-cost.svg)

Most of it is the engine stepping through simulations. Inside that, two jobs dominate:
recomputing the state everything else reads from (the **derived-state pull**), and listing
the legal actions at each decision. The rows overlap, because a listing includes the pulls
it makes.

The striking part is what all that work is spent on.

![Of every 100 decisions a simulation's walk answers, 93 are forced passes, and each still pays for a full legal listing and a policy ask.](img/26-forced.svg)

- **93% of the decisions inside a simulation are forced passes:** a priority pass with only
  one legal action. Each one still pays for a full legal listing and a question to the base
  policy.
- **The profile is flat.** No single accident is left in games that end. The next gains are
  structural: fewer pulls that refresh characteristics, a cheaper listing at a forced pass,
  and decoding each object once per policy ask.

<details>
<summary>Engineering notes: where the time goes, 5 rows</summary>

Sampled over 40 search games with the first three fixes of section 5 in, at
[`111955bda`](https://github.com/mtg-by-numbers/gaussian/tree/111955bda400ae29e77354465103844f3513dfc9)
plus those fixes.

| Where, as a share of game-playing time | Share | Largest part |
|---|---|---|
| Engine step inside simulations | 58.6% | holds most of the two rows below |
| Derived-state pull | 36.9% | characteristics refresh, about 21% |
| Legal listing | 35.2% | cast listing 14.3%, activation listing 7.6% |
| Policy ask (`hbot`) | 15.4% | decoding every listed object, 6.5% |
| World build, once a simulation | 14.6% | listing the root's answers again in the redealt world, 10.8% |

Forced passes: 1,891,734 of 2,036,971 walk decisions (measured at `a65b8f751`). The forced-pass
figure draws that share, 92.9%, as 93 squares of 100; its 145,237 real choices and 7.1% are
2,036,971 less 1,891,734, computed for the figure.

</details>

## 5. What the measuring fixed

Measuring a system this closely shakes things loose. Six engine defects turned up while
sections 1 to 4 were measured, and all six fixes are merged:

- **Three cost time.** Two program flags rescanned every card each time castable cards were
  listed, and one rule effect was always marked stale, so every pull rebuilt the effects
  table from scratch. Together the fixes cut about a fifth of a search game's instructions.
- **Two made games loop** until they hit the decision cap.
- **One made the engine hang** outright.

<details>
<summary>Engineering notes: the six fixes, 6 rows</summary>

| Found as | Cause | Fix | Effect |
|---|---|---|---|
| a step in the pinned bench rows | a program flag that scanned every card on each cast listing | [#2492](https://github.com/mtg-by-numbers/gaussian/pull/2492): decided once per program | real game, a decision: 17,454 to 11,970 instructions with the next row (measured at `111955bda`) |
| the same step | a second flag of the same shape | [#2492](https://github.com/mtg-by-numbers/gaussian/pull/2492) | counted in the row above |
| 1.24 million forced rebuilds in 16 games | a static whose condition reads a designation was always dirty, so every pull rebuilt the effects table | [#2493](https://github.com/mtg-by-numbers/gaussian/pull/2493): rebuilt only when what it reads moved | search games: 4,375 G to 3,501 G instructions with the rows above (measured at `111955bda`) |
| 4 to 5% of games capped | the mana window listed a `{T}` ability that left the cost unpayable (CR 601.2g, 605.3a) | [#2497](https://github.com/mtg-by-numbers/gaussian/pull/2497) | 10 capped games of 200 to 0 |
| one capped game left | a commander's mana value was counted in two zones only (CR 903.3e) | [#2494](https://github.com/mtg-by-numbers/gaussian/pull/2494): counted in every zone | 1 capped game of 160 to 0 |
| a seed that never finished | an op asked again for a cast that could not begin (CR 601.2c) | [#2519](https://github.com/mtg-by-numbers/gaussian/pull/2519) | no end to 17 s for the seed's four games |

"About a fifth" in the prose is the second time row: 4,375 G to 3,501 G instructions is a 20%
cut (measured at `111955bda`).

</details>

### Capped games were loops inside one turn

A game that ends normally takes 1,150 to 1,910 decisions. A few games instead
ran to the cap of 8,000 decisions. In each one the turn counter had stopped, and one seat
was answering the same two or three decisions over and over.

![In a capped game the engine found a cost unpayable, rolled back without telling the seat and posed the same decision again.](img/26-capped.svg)

- **The engine rolled back without saying so.** Partway through paying a cost it found the
  cost could not be paid, undid everything, and asked the same question again over a game
  state that was byte for byte the same. A policy with no memory answers the same way every
  time.
- **Both causes were in the engine.** The window for activating mana abilities offered a
  dead end, and one cost was priced differently before and after its card moved to the stack.
- **A harness guard against such loops was written but not landed.** With both causes fixed
  it never fired, so there was nothing for it to do.
- **Nothing reachable is lost.** The options removed from the window were ones whose only
  outcome was that rollback.

<details>
<summary>Engineering notes: the loops</summary>

A game that ends takes 1,150 to 1,910 decisions. The guard: 0 capped games and 0 guard
firings in 160 games and in 100 four-search-seat games, with both causes fixed. A window
option that is dropped is one whose only outcome was that rollback, so no reachable game is
lost.

</details>

### The seed that never finished was a hang

One seed of the four-turns-out arm simply never ended. The loop it was stuck in never asks
anyone a question, so the decision cap never fires.

![In the hang an op asked for a cast that could not begin, nothing was pushed, and the op ran again inside the same engine step.](img/26-hang.svg)

- **The card involved** lets a player cast a card it had earlier hidden face down in exile.
  The engine asks to cast it and runs again once that request returns.
- **When the cast could not begin,** because the spell had no legal target, nothing
  happened and the card stayed in exile. The first time round, turning the card face up happened
  to mark the job done; the second time nothing did, and the engine looped for ever.
- **How bad:** the target check ran 919 million times in five minutes for one exiled card.
  With the fix the seed's four games take 17 seconds.
- **One loose end:** the card is turned face up before the engine knows the cast is
  possible, so a refused cast leaves it revealed. That is recorded as an open rules item.

<details>
<summary>Engineering notes: the hang</summary>

The op plays the card a hideaway permanent exiled (CR 702.75a). For a nonland card it asks
the resolving frame for a cast and runs again when that returns. When the cast cannot begin
(no legal choice for a target, CR 601.2c) nothing is pushed and the card is still in exile.
The first time, turning the card face up happened to mark the op done; the second time
nothing did.

Still open: the card is turned face up before the cast is known to be possible, so a refused
cast leaves it revealed (CR 601.2e, 734.1). The 406.3a row of the
[zones rules page](../rules/400-408-zones.md) records that as open.

</details>

## 6. What is not done

What this means: the search's horizon is about one turn, and the cheapest way to see further
is to score later, not to simulate more. Scoring one or two turn boundaries out costs two
to three times as much, and wins more against both the base policy and the current search.
Several things are still open:

- **The turn arm is not on main.** Proposing it as an option, without changing the default,
  is a small change; it has not been proposed yet.
- **Not measured yet:** other deck lists, one turn out at 400 simulations, and the one-turn
  arm head to head beyond 100 seeds.
- **Two more engine defects,** found in the one-turn head-to-head, are not fixed on main:
  - A crew cost offered a creature with negative power, whose tap could only roll the
    activation back (CR 702.122a, 107.1b). One game capped.
  - A combat with 65 attackers staged 197 rows of damage where the buffer holds 184
    (CR 510.2). The engine refused the game.
- **Two structural items** are what the measurements point at: a belief over opponents'
  hands (section 2) and cheaper forced passes (section 4).

*Next in this series: [Held worlds](28-held-worlds.md) picks up the cost side: a simulation
that starts where its world left off instead of replaying its path from the root.*

<details>
<summary>Engineering notes: where it lives</summary>

- The search and its settings: `crates/gx-search/src/sim.rs` (`Config`, `Settle`), `crates/gx-search/src/tree/`.
- The settle walk: `crates/gx-search/src/sim/walk.rs` (`settle`).
- The redeal: `crates/gx-search/src/determinise.rs`.
- The paired harness and its arm names: `crates/gx-run/src/pair/` (`search_arm.rs`); run with `cargo run --release -p gx-run --bin pair`.
- The hideaway ops: `crates/gx-core/src/exec/hideaway.rs`; a cast during a resolution: `crates/gx-core/src/control/cast/resolving.rs`.
- The mana window: `crates/gx-core/src/control/activate/sacrifice.rs`.

</details>
