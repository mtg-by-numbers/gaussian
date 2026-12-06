# Where the search loses: not hidden cards, but its opponents' choices

*Building a bot · part 10 of 13*


Our tree search wins about a third of its games at a four-player table against three default
bots, and four times the thinking buys it little. So we went looking for where it loses, one
suspect at a time. Three of the four usual suspects were innocent; the one change that helped
was to stop the search from planning against its opponents' every reply.

> **The short version**
>
> - One move ahead, the search's position score (its **leaf**) picks the same move the default
>   bot does. Reweighting it does not help: what it lacks is information, not tuning.
> - The full search, at 25 or 100 simulations, is no better than its own leaf one move ahead.
> - Letting it see every hidden card, or telling it exactly how its opponents play, gains
>   nothing measurable.
> - Not searching the opponents' choices lifts its win share from 0.330 to 0.383 on fresh seeds,
>   at 2.4 times the CPU a game.
> - A cheap per-decision test pointed at a fix that lost in real games. Only whole games decide.

*Previously in this series: [Held worlds](28-held-worlds.md), a simulation that starts where its world left off.*

![The investigation in five rows: the leaf picks what the default bot picks; the search is no better than its leaf; seeing every hidden card and a matched opponent model gain nothing; not searching the opponents' choices gains 0.05 win share at 2.4 times the CPU.](img/29-questions.svg)

<div class="stats cols3"><a class="stat" href="#what-helped-stop-searching-the-opponents-choices"><span class="stat-q">Opponents' choices not searched, 100 simulations</span><span class="stat-v">+0.0525</span><span class="stat-u">win share (+0.028 to +0.077), 0.330 to 0.383, against three default bots</span><span class="stat-c">400 fresh seeds, measured at 1db8b10aa</span></a><a class="stat" href="#would-seeing-the-hidden-cards-help"><span class="stat-q">Seeing every hidden card</span><span class="stat-v">&minus;0.009</span><span class="stat-u">win share (&minus;0.036 to +0.019) over the plain search, 25 simulations</span><span class="stat-c">200 seeds, measured at 13a0127b5</span></a><a class="stat" href="#does-the-leaf-tell-moves-apart"><span class="stat-q">The leaf one move ahead, less the default bot's answer</span><span class="stat-v">&minus;0.0003</span><span class="stat-u">win share lost a decision (&minus;0.0028 to +0.0021): the same answer</span><span class="stat-c">298 points, measured at 064db006a</span></a><a class="stat" href="#does-the-search-beat-its-own-leaf"><span class="stat-q">Same choice at 25 and 100 simulations</span><span class="stat-v">420 of 480</span><span class="stat-u">sampled points; neither beats its own leaf</span><span class="stat-c">measured at a43dbb436</span></a><a class="stat" href="#what-it-costs"><span class="stat-q">CPU a game, opponents not searched</span><span class="stat-v">2.4&times;</span><span class="stat-u">2.72 s against 1.14 s: 2.2 times the decisions walked a game</span><span class="stat-c">a loaded machine, measured at 1db8b10aa</span></a><a class="stat" href="#what-it-means-and-whats-next"><span class="stat-q">Defaults changed</span><span class="stat-v">None</span><span class="stat-u">every arm here is opt-in</span><span class="stat-c">moving a default is the owner&rsquo;s decision</span></a></div>

## The puzzle

In [one turn ahead](26-one-turn-ahead.md) we found that giving the search 25, 50, 100 or 400
**simulations** (trips down its tree, each ending in a scored position) wins about the same
number of games. A search that does not improve with more thinking is stuck on something other
than effort. There are four obvious places to look:

1. **The leaf.** At the end of every simulation the search scores the position with a static
   **leaf**: six signals (life, cards in hand, permanents, their power and toughness, commander
   damage, a spell on the stack), weighed together after letting the bot answer until the stack
   is empty. If the leaf cannot tell a good move from a bad one, no amount of search will.
2. **The search itself.** Perhaps the tree adds nothing to what the leaf already knows.
3. **Hidden information.** The search deals a **world**, a guess at every card it cannot see,
   for each simulation. Bad guesses could mislead it.
4. **The opponent model.** Inside its tree the search assumes how each opponent will play. A
   wrong assumption could steer it badly.

We tested each one directly, and then tried the change that the last test suggested.

## Two ways to ask

We used two instruments, one cheap and one dear.

A **screen** scores single decisions offline. At sampled moments of games played by four
default bots, it takes up to six candidate moves (the bot's own answer first) and plays each one
out many times to the end of the game, from the same re-dealt worlds. A candidate's **truth** is
how often the deciding seat wins from it. A way of picking moves then has a **regret** at that
moment: how much win share it gives up against the best candidate. Lower is better, and the
number that matters is a method's regret less the default bot's own.

**Paired games** play whole games instead: the change under test (an **arm**) and the plain
search play the same seeds against the same opponents, and we read the difference in **win
share** (the fraction of games won) with a 95% interval.

A screen is cheap and says where a gap is. Paired games are expensive and say whether closing it
wins. We will see below what happens when the first is read as the second.

<details>
<summary>Engineering notes: sources, tools and how the intervals are computed</summary>

Read from gaussian commit
[`65c4237bb`](https://github.com/mtg-by-numbers/gaussian/tree/65c4237bb966d9077a735a28488878114419b7de)
(2026-12-06). The screen is `gx-run`'s `leaf_screen` example, with the search's own choice added
in #2601; paired games are `gx-run`'s `pair` example. Every game is on the four m1 lists with
stand-ins, one search seat against three bots, four games a seed with the search seat in each
chair once. Each number carries the commit it was measured at; three of them are local builds,
named where they are used.

The screen samples points of games where every seat is the default bot (`hbot`). For each
candidate it re-deals the hidden cards from what the answering seat may know, applies the
candidate, and lets a bot play every seat to the end. A candidate's truth is the answering
seat's mean win share over those playouts; regret at a point is the best candidate's truth less
the picked one's. The screen reports the mean regret over the points where the candidates'
truths differ, and that mean less the default bot's own, with a 95% interval from resampling
seeds.

Paired games report the arm's win share less the plain search's, a mean over seeds with a 95%
interval (1.96 standard deviations of the per-seed difference over the square root of the
seeds). Place is read the same way; place 1 is best, so a negative place difference is better.

</details>

## Does the leaf tell moves apart?

Used one move ahead, the leaf is itself a way of picking moves: apply each candidate, score the
result, take the best. We scored that against the default bot's own answer and against picking
at random, over a few hundred decisions.

The answer: **one move ahead, the leaf is the default bot.** Its regret is the bot's to within
a few ten-thousandths of a game, and at about a quarter of the decisions it scores every
candidate exactly the same.

That is less damning than it sounds, because there is little to find. Even picking at random
gives up under 3% of a game a decision, and the bot's answer is a tenth of a game or more short
of the best at only 12 of 298 decisions. Some of the apparent gaps were noise, too: with 16
playouts a candidate, 48 moves seemed to beat the bot's answer clearly; with 64 playouts only 10
of 955 still did.

**Reweighting does not help.** We tried 34 different weightings of the six signals, picked the
best on half the decisions and checked it on the other half. None ranks candidates better than
the bot's own answer. Some weights make the leaf's win estimates a little better calibrated, but
that does not turn into better choices. Whatever the leaf is missing is not in the weights of
these six signals.

<details>
<summary>Engineering notes: the leaf screen, regret by method and the reweighting run</summary>

Seeds 2701 to 2740 gave 480 points with two to six candidates (3.73 on average). At 16 playouts a
candidate, 247 points had candidates whose truths differ; at 64, 298.

| How the move is picked | Regret, 16 playouts (247 points) | 64 playouts (298 points) | Picks the best, 64 |
|---|--:|--:|--:|
| The default leaf (played, settled) | 0.050 | 0.0230 | 46% |
| The default bot's own answer | 0.047 | 0.0234 | 45% |
| Uniformly at random | 0.055 | 0.0278 | 39% |

Measured at `064db006a`; the leaf without the settle and the plain leaf score 0.0227 and 0.0219
at 64 playouts.

- One move ahead, the leaf's regret less the bot's is &minus;0.0003 (&minus;0.0028 to +0.0021).
  It scores every candidate the same at 72 of the 298 points, and at 129 without the settle.
- Random play loses 0.028 a decision and the bot's answer 0.023; the bot's answer is 0.10 or more
  short of the best at 12 of 298 points. The best candidate's lead is itself inflated, since it
  is the top of up to six noisy estimates.
- At 16 playouts, 48 moves beat the bot's answer by 2 games in 16 or more. At 64, 10 of 955 do,
  at 9 points, and none by 4 in 16. The default leaf ranks 2 of those 10 above the bot's answer.
- Reweighting: the screen was run again at 32 playouts with 34 weight rows of the six signals
  (the default among them), the rows chosen on seeds 2701 to 2720 (136 points) and checked on
  2721 to 2740 (144). The best row on the first half scores &minus;0.0001 on the second
  (&minus;0.0056 to +0.0056), measured at `064db006a`. With commander damage weighed 0, the
  leaf's Brier score over 6,264 positions is 0.520, against 0.534 for the default (0.75 for
  equal shares).

</details>

## Does the search beat its own leaf?

Next we ran the full tree search on the same 480 decisions, at 25 and at 100 simulations, and
played the candidates out twice: once with the default bot finishing the game, and once with a
simpler heuristic bot. The second run matters because a move that only pays off against play
the default bot would never find can show up there.

![Regret less the default bot's answer: under default-bot playouts the leaf and the search at 25 and 100 simulations all hold zero; under heuristic playouts all three are better than the bot's answer, the search no better than its leaf.](img/29-screen.svg)

- **When the default bot finishes the games, the search adds nothing.** The leaf, and the
  search at both budgets, all sit on the default bot's answer.
- **When the heuristic bot finishes them, there are real gaps, and the search finds some.** At
  42 decisions some move beat the bot's answer clearly; the search picked one of those moves
  about a third of the time. But its regret is the leaf's one move ahead, within the intervals.
- **The budget barely changes the choice.** 25 and 100 simulations pick the same move at 420 of
  480 decisions.

So what the search gets right, its leaf already got right one move ahead. What it misses comes
from the leaf and the way it walks the game forward, not from the budget. That fits the whole
games of [one turn ahead](26-one-turn-ahead.md).

<details>
<summary>Engineering notes: the search screen</summary>

The same 480 points, at 64 playouts, with the tree also searching each point at 25 and at 100
simulations, and the playouts played twice: once by the default bot, once by the heuristic bot.
Measured at `a43dbb436` with #2601's screen.

- Under the default bot's playouts, the search's regret less the bot's is &minus;0.0024
  (&minus;0.0061 to +0.0010) at 25 simulations and &minus;0.0025 (&minus;0.0063 to +0.0010) at
  100.
- Under the heuristic's playouts, 51 moves beat the bot's answer by 2 games in 16 or more, at 42
  points. The search picks 13 of them at 25 simulations and 15 at 100, and keeps the bot's answer
  at 20 and 19 of the 42 points. Its regret less the bot's, &minus;0.0091 and &minus;0.0107, is
  the leaf's one move ahead, &minus;0.0081 (&minus;0.0155 to &minus;0.0006), within the
  intervals.
- 25 and 100 simulations choose the same move at 420 of 480 points, under either playout bot.

</details>

## Would seeing the hidden cards help?

To test whether the search is starved of information, we let it cheat. Two research arms give
it what it should not have: one sees every opponent's hand; the other sees everything, library
order included (though not the results of future shuffles). Each played 800 games against the
plain search, at a table with three default bots.

**Perfect sight buys nothing measurable.** At 25 simulations, seeing every hidden card changed
win share by &minus;0.009, well inside the noise; seeing hands alone did no better. At 100
simulations it improved the seat's average finishing place a little, but not its win share. The
search is not limited by what it cannot see.

A third arm tried to measure judgement instead: score each leaf by playing the game to its end
from there, in the simulation's world. That did much worse, about 0.12 win share below the plain
search. A single playout to the end gives only a win or a loss, and with two to five leaves per
candidate the tree chases noise. The static leaf's many small signals are what steer it.

<details>
<summary>Engineering notes: the clairvoyant arms</summary>

Research arms (#2649, the `clair-` arms, which only the pair harness and the screen parse).
**Sees hands** deals every opponent's hand as it is and redeals only the other hidden cards;
**sees everything** deals nothing, so the library order is known too (future shuffles are not).
Paired at 25 simulations against the plain search, both against three default bots, seeds 4001
to 4200 (200 seeds, 800 games an arm), built at `13a0127b5`, a local build of the arms on main's
`8cbfa378f`:

| Arm, against the plain search | Win share difference (95%) | Place difference (95%) |
|---|--:|--:|
| Sees hands | &minus;0.016 (&minus;0.043 to +0.010) | +0.003 (&minus;0.051 to +0.057) |
| Sees everything | &minus;0.009 (&minus;0.036 to +0.019) | &minus;0.031 (&minus;0.087 to +0.025) |
| Sees everything, both at 100 simulations | +0.019 (&minus;0.011 to +0.049) | &minus;0.071 (&minus;0.129 to &minus;0.013) |
| 100 simulations, not 25 | +0.021 (&minus;0.006 to +0.049) | &minus;0.058 (&minus;0.119 to +0.004) |

At 100 simulations perfect information improves place a little (separated) and win share not
separated from zero.

The playout leaf, with two playouts a leaf, scores &minus;0.115 (&minus;0.176 to &minus;0.054)
against the plain search over 50 seeds; at 25 simulations a candidate gets two to five leaves.

</details>

## Is its picture of the opponents wrong?

Inside its tree, the search plays every other seat as if it were the default bot. So we sat it
at a table of three heuristic bots and gave it an arm whose tree plays each opponent as the
heuristic bot: a model matched exactly to the table.

**Knowing how the opponents play is worth nothing measurable:** +0.006 win share, inside the
noise, and no change in finishing place.

<details>
<summary>Engineering notes: the matched opponent model</summary>

Against three heuristic bots, the matched-model arm scores +0.006 (&minus;0.018 to +0.030) win
share over the plain search, place &minus;0.014 (&minus;0.057 to +0.030), same seeds (4001 to
4200) and build (`13a0127b5`).

</details>

## What helped: stop searching the opponents' choices

The model of *how* opponents play did not matter. What did matter is *how much* the tree thinks
on their behalf.

By default, an opponent's choice in the tree is a node just like the searching seat's own: up to
six candidate replies, each assumed to be chosen to maximise that opponent's own score. This is
the **max-n** opponent model. The arm we tried keeps a single candidate at an opponent's choice,
the answer the walk would play anyway, so every branch of the tree is the searching seat's own.

![Left: by default every seat's choice is a node, up to six candidates at an opponent's point, and a walk stops at the next searched point of any seat. Right: with one candidate, the opponent's answer is played and walked past, and a simulation runs on to the searching seat's next choice.](img/29-opp1.svg)

It is the only change in this study that won, and it won every time we ran it:

![Paired win-share differences: seeing hidden cards, a matched opponent model and four times the simulations are not separated from zero; not searching opponents' choices is positive in all five runs and separated in four; removing the no-attack option does not help.](img/29-arms.svg)

The decisive run was a confirmation on main, at the default 100 simulations, on 400 seeds never
used before, against three default bots: the plain search won **0.330** of its games, the arm
**0.383**, 1,600 games each, none capped or stalled. That is a gain of about five games in a
hundred, and the seat's finishing place improved too.

Why does it help? Our reading, not a measurement: a max-n tree assumes every opponent finds its
best reply against the searching seat. A default bot does not, so the search plays too
carefully, spending its simulations guarding against replies that never come.

<details>
<summary>Engineering notes: the `-opp1` runs</summary>

The arm suffix `-opp1` (`opponent_limit = 1`) keeps one candidate at an opponent's point, the
walk's own answer, so the opponent plays as the walk would.

| Run, `-opp1` against the plain search | Win share difference (95%) | Place difference (95%) |
|---|--:|--:|
| 25 simulations, three default bots | +0.039 (+0.009 to +0.068) | &minus;0.089 (&minus;0.151 to &minus;0.028) |
| 25 simulations, three heuristic bots | +0.048 (+0.015 to +0.080) | &minus;0.069 (&minus;0.133 to &minus;0.006) |
| 100 simulations, three default bots | +0.058 (+0.026 to +0.090) | &minus;0.141 (&minus;0.208 to &minus;0.074) |
| 25 simulations, 400 seeds 4001 to 4400, built at `15f3e8167` | +0.021 (&minus;0.000 to +0.043) | &minus;0.044 (&minus;0.088 to &minus;0.001) |
| **Confirmation:** 100 simulations, fresh seeds 1000001 to 1000400, main `1db8b10aa` | **+0.0525 (+0.028 to +0.077)** | **&minus;0.084 (&minus;0.135 to &minus;0.033)** |

The first three rows are 200 seeds at `13a0127b5`; against the heuristic bots, the matched
opponent model on top of `-opp1` gains +0.004 more (&minus;0.028 to +0.036). The fourth is a
later local build (`15f3e8167`), so its seeds overlap the first rows' and its engine differs.
Every estimate is positive, four of five separate from zero, and place is better, separated from
zero, in all five.

Confirmation: the plain search wins 0.330 of its games (0.311 to 0.349), the arm 0.383 (0.361 to
0.404), 1,600 games each.

</details>

### What it costs

The win is not free. A game with the opponents' choices unsearched costs about **2.4 times the
CPU**: roughly 2.7 seconds against 1.1.

![Per game, as a ratio to the plain search: CPU 2.40 times, decisions walked inside searches 2.17 times, leaves scored 1.27 times, game decisions and searches about the same.](img/29-cost.svg)

The games are not longer, and the seat does not search more often. The cost is in the walks.
When an opponent's choice is a node, a simulation stops there and scores the position. When it
is not, the simulation plays the opponent's one answer and walks on, all the way to the
searching seat's own next choice. Each scored position now sits about 25 decisions down the
road instead of 15. A search also scores more positions, and we do not yet know why.

<details>
<summary>Engineering notes: the cost counters</summary>

The confirmation's runs were timed (`/usr/bin/time`, user plus system CPU) at nice 19 on a
machine loaded with other work, so the seconds are loose and the ratio is the reading. The
counters are the pair harness's own, summed over the 1,600 games of each arm, measured at
`1db8b10aa`.

| Per game | Plain search | `-opp1` | Ratio |
|---|--:|--:|--:|
| CPU seconds | 1.136 | 2.722 | 2.40 |
| Game decisions | 1,621 | 1,653 | 1.02 |
| Searches by the search seat | 212.1 | 193.8 | 0.91 |
| Decisions walked inside searches | 61,846 | 134,179 | 2.17 |
| Leaves scored | 4,276 | 5,434 | 1.27 |

24.7 decisions walked a leaf against 14.5, and more leaves a search (28.0 against 20.2),
measured at `1db8b10aa`. The code says why the walks are longer: a walk stops at every searched
point of any seat; with `-opp1` an opponent's point keeps one candidate, so the simulation lists
it, plays that answer and walks on, instead of making the point a node and scoring a leaf there.
Why more leaves a search are scored (the gap stop ending a search later, or something else) is
not yet explained, and the cost has not been counted in instructions.

The figure's ratios are the table's per-game counters divided; nothing in it is measured afresh.

</details>

## A screen finding that failed in real games

One more lesson, and a cautionary one. A per-decision screen of the search against the default
bot's own answer found what looked like a clear weak spot. When declaring attackers, the search
sometimes chose to attack with nothing, and those choices seemed to lose about an eighth of a
game each compared with the bot's attack. It happened in about one searched attack declaration
in eight.

So we built an arm that removes the "no attack" option. In real games it did not help: against
the plain search there was no difference, and combined with unsearched opponents it made things
slightly worse. An early read on fewer seeds had suggested a big loss; that was noise too. We
withdrew the finding.

The reason is the judge. The screen finishes every game with the default bot, so a move the
default bot would make looks better than it is: the judge favours its own attacks. The heuristic
playouts lean the other way; there, even random picks beat the default bot's answer. **A screen
tells you where to look; only paired games say whether a change wins.**

<details>
<summary>Engineering notes: the no-attack arm</summary>

The screen's playouts were continued by the default bot. The "declare no attack" option lost
about 0.12 games an instance against the bot's attack (&minus;0.22 to &minus;0.03, 40 games),
chosen in about 13% of searched attack declarations.

A local arm removed that option. Over 400 seeds (4001 to 4400, built at `15f3e8167`):

- Against the plain search: &minus;0.009 (&minus;0.025 to +0.006). No difference.
- With opponents not searched, against `-opp1` alone: &minus;0.020 (&minus;0.038 to
  &minus;0.002). Removing it hurts.

An early read at 125 seeds said &minus;0.052 and was noise. Under the heuristic playouts of the
search screen, random picks have regret 0.0463 against the default bot's 0.0492.

</details>

## What it means and what's next

The search is not losing for lack of effort, sight or a model of its opponents. It loses because
its leaf knows little more than the default bot does, and because it plans too hard against
opponents who do not play their best. That points to four next steps:

- **New signals for the leaf.** No weighting of today's six ranks moves better than the default
  bot, so the leaf needs information it does not have. Each candidate signal will be ranked by
  what it adds on the screen, then tested in paired games.
- **A smarter guess at hidden cards.** Every dealt world can give an opponent any card it has not
  shown, including one it would already have cast. On a screen of the clairvoyant arms, what
  seeing cards gained was in combat. A guess consistent with what opponents chose not to do is
  the candidate.
- **The cost of not searching opponents,** counted in instructions, and why a search scores
  more positions.
- **Not searching opponents as the default.** The owner's rule for moving a default is a gate at
  25 simulations, then a confirmation at 100 on fresh seeds, and a guard that it is no worse
  against three default bots. The confirmation above is that kind of run, but the rule is not yet
  in force and `-opp1` has not been run through it.

No default changed: `opponent_limit` is 6 on main, and every arm here is opt-in. Moving it is the
owner's decision, not this page's.

*Next in this series: [Cheaper decisions, same games](23-cheaper-decisions.md), the first of three
parts on making a decision cost less without changing a single game.*

<details>
<summary>Engineering notes: where it lives</summary>

Paths at `65c4237bb`, under `crates/` unless said.

- `gx-run/examples/leaf_screen/main.rs`: the screen; `--search` and `--playout-policy` (#2601).
- `gx-search/src/clair.rs` and `gx-run/src/pair/clair_arm.rs`: the clairvoyant sights, the playout
  leaf and the `clair-` arms (#2649).
- `gx-search/src/sim.rs` (`Config::opponent_limit`, `opponent_nodes`) and
  `gx-search/src/tree/select/sim.rs` (`advance`, `point`): an opponent's point with one candidate.
- `gx-run/src/pair/search_arm.rs`: the `-opp<N>` and `-w<row>` suffixes.

</details>

## References

- [What a position is worth](25-belief-signals-mixing.md): the leaf's signals, belief and mixing.
- [One turn ahead](26-one-turn-ahead.md): how far a simulation gets, and what a budget buys.
- [What makes the search fast](17-search-knobs.md): `opponent_limit` and the other knobs.
- [Held worlds](28-held-worlds.md): the paired-test bar used there and the rule for a default.
