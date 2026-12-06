# Where the search loses: not hidden cards, but its opponents' choices

The tree search wins about a third of its games against three default bots, and four times the
simulations buy it little. This page asks why, one question at a time: does the leaf tell moves
apart, does the search improve on its leaf, is it short of information, is its model of the
opponents wrong. The answers are barely, no, no and no. The one change that helped is to stop
searching the opponents' choices: +0.0525 win share at 100 simulations on fresh seeds. It costs
2.4 times the CPU a game, and this page says where that goes.

![Paired win-share differences: seeing hidden cards, a matched opponent model and four times the simulations are not separated from zero; not searching opponents' choices is positive in all five runs and separated in four; removing the no-attack option does not help.](img/29-arms.svg)

<div class="stats cols3"><a class="stat" href="#6-what-helps-not-searching-the-opponents-choices"><span class="stat-q">Opponents' choices not searched, 100 simulations</span><span class="stat-v">+0.0525</span><span class="stat-u">win share (+0.028 to +0.077), 0.330 to 0.383, against three default bots</span><span class="stat-c">400 fresh seeds, measured at 1db8b10aa</span></a><a class="stat" href="#4-is-it-short-of-information"><span class="stat-q">Seeing every hidden card</span><span class="stat-v">&minus;0.009</span><span class="stat-u">win share (&minus;0.036 to +0.019) over the plain search, 25 simulations</span><span class="stat-c">200 seeds, measured at 13a0127b5</span></a><a class="stat" href="#2-does-the-leaf-tell-moves-apart"><span class="stat-q">The leaf one move ahead, less the default bot's answer</span><span class="stat-v">&minus;0.0003</span><span class="stat-u">win share lost a decision (&minus;0.0028 to +0.0021): the same answer</span><span class="stat-c">298 points, measured at 064db006a</span></a><a class="stat" href="#3-does-the-search-improve-on-its-leaf"><span class="stat-q">Same choice at 25 and 100 simulations</span><span class="stat-v">420 of 480</span><span class="stat-u">sampled points; neither beats its own leaf</span><span class="stat-c">measured at a43dbb436</span></a><a class="stat" href="#what-it-costs"><span class="stat-q">CPU a game, opponents not searched</span><span class="stat-v">2.4&times;</span><span class="stat-u">2.72 s against 1.14 s: 2.2 times the decisions walked a game</span><span class="stat-c">a loaded machine, measured at 1db8b10aa</span></a><a class="stat" href="#8-what-comes-next"><span class="stat-q">Defaults changed</span><span class="stat-v">None</span><span class="stat-u">every arm here is opt-in</span><span class="stat-c">moving a default is the owner&rsquo;s decision</span></a></div>

Read from gaussian commit
[`65c4237bb`](https://github.com/mtg-by-numbers/gaussian/tree/65c4237bb966d9077a735a28488878114419b7de)
(2026-12-06). Two tools answer the questions: a **screen**, which scores single decisions
offline (`gx-run`'s `leaf_screen` example, with the search's own choice added in #2601), and
**paired games** (`gx-run`'s `pair` example), which play whole games. Every game is on the four
m1 lists with stand-ins, one search seat against three bots, four games a seed with the search
seat in each chair once. Each number carries the commit it was measured at; three of them are
local builds, named where they are used.

## 1. Two ways to ask

**A screen** plays a few hundred decisions to their ends. At sampled points of games where every
seat is the default bot (`hbot`), it takes up to six candidate moves (the bot's own answer first),
and for each one plays the game out many times from the same re-dealt worlds: the hidden cards
dealt again from what the answering seat may know, the candidate applied, and a bot playing every
seat to the end. A candidate's **truth** is the answering seat's mean win share over those
playouts. A way of picking a move then has a **regret** at the point: the best candidate's truth
less the picked one's. The screen reports the mean regret over the points where the candidates'
truths differ, and that mean less the default bot's own, with a 95% interval from resampling seeds.

**Paired games** play the arm and its plain search on the same seeds, with the same opponents.
The reported number is the arm's win share less the plain search's, a mean over seeds with a
95% interval (1.96 standard deviations of the per-seed difference over the square root of the
seeds). Place is read the same way; place 1 is best, so a negative place difference is better.

A screen is cheap and says where a gap is. Paired games are dear and say whether closing it wins.
Section 7 is what happens when the first is read as the second.

## 2. Does the leaf tell moves apart?

The search scores a simulation's end with a static **leaf**: six signals of the position (life,
cards in hand, permanents, their stats, commander damage, a spell on the stack), weighed and
settled first by letting the bot answer until the stack is empty. One move ahead, the leaf is a
way of picking a move: apply each candidate, score the position, take the best.

Seeds 2701 to 2740 gave 480 points with two to six candidates (3.73 on average). At 16 playouts a
candidate, 247 points had candidates whose truths differ; at 64, 298.

| How the move is picked | Regret, 16 playouts (247 points) | 64 playouts (298 points) | Picks the best, 64 |
|---|--:|--:|--:|
| The default leaf (played, settled) | 0.050 | 0.0230 | 46% |
| The default bot's own answer | 0.047 | 0.0234 | 45% |
| Uniformly at random | 0.055 | 0.0278 | 39% |

Measured at `064db006a`; the leaf without the settle and the plain leaf score 0.0227 and 0.0219
at 64 playouts.

- **One move ahead, the leaf is the bot's answer.** Its regret less the bot's is &minus;0.0003
  (&minus;0.0028 to +0.0021). It scores every candidate the same at 72 of the 298 points, and at
  129 without the settle.
- **There is little to find a decision.** Random play loses 0.028 a decision and the bot's answer
  0.023; the bot's answer is 0.10 or more short of the best at 12 of 298 points. The best
  candidate's lead is itself inflated, since it is the top of up to six noisy estimates.
- **Most of what 16 playouts found was noise.** At 16, 48 moves beat the bot's answer by 2 games
  in 16 or more. At 64, 10 of 955 do, at 9 points, and none by 4 in 16. The default leaf ranks 2
  of those 10 above the bot's answer.

**Reweighting does not help.** The screen was run again at 32 playouts with 34 weight rows of the
six signals (the default among them), the rows chosen on seeds 2701 to 2720 (136 points) and
checked on 2721 to 2740 (144). None ranks candidates better than the bot's own answer: the best row
on the first half scores &minus;0.0001 on the second (&minus;0.0056 to +0.0056), measured at
`064db006a`. Calibration moves a little: with commander damage weighed 0, the leaf's Brier score
over 6,264 positions is 0.520, against 0.534 for the default (0.75 for equal shares). What the
leaf lacks is not in the weights of these six signals.

## 3. Does the search improve on its leaf?

![Regret less the default bot's answer: under default-bot playouts the leaf and the search at 25 and 100 simulations all hold zero; under heuristic playouts all three are better than the bot's answer, the search no better than its leaf.](img/29-screen.svg)

The same 480 points, at 64 playouts, with the tree also searching each point at 25 and at 100
simulations, and the playouts played twice: once by the default bot, and once by the simpler
heuristic bot, so that a move which pays off only with play the default bot would not find can
show. Measured at `a43dbb436` with #2601's screen.

- **Under the default bot's playouts the search adds nothing.** At 25 and 100 simulations its
  regret less the bot's is &minus;0.0024 (&minus;0.0061 to +0.0010) and &minus;0.0025
  (&minus;0.0063 to +0.0010).
- **Under the heuristic's playouts there are real gaps,** and the search finds some: 51 moves beat
  the bot's answer by 2 games in 16 or more, at 42 points. The search picks 13 of them at 25
  simulations and 15 at 100, and keeps the bot's answer at 20 and 19 of the 42 points. Its regret
  less the bot's, &minus;0.0091 and &minus;0.0107, is the leaf's one move ahead, &minus;0.0081
  (&minus;0.0155 to &minus;0.0006), within the intervals.
- **The budget changes little.** 25 and 100 simulations choose the same move at 420 of 480
  points, under either playout bot.

So what the search gets right, its leaf already got right one move ahead. What it misses comes
from the leaf and the walk, not the budget, which fits the paired games of
[one turn ahead](26-one-turn-ahead.md): 25, 50, 100 and 400 simulations win about the same.

## 4. Is it short of information?

Research arms (#2649, the `clair-` arms, which only the pair harness and the screen parse) give the
search what it should not have. **Sees hands** deals every opponent's hand as it is and redeals
only the other hidden cards; **sees everything** deals nothing, so the library order is known too
(future shuffles are not). Paired at 25 simulations against the plain search, both against three
default bots, seeds 4001 to 4200 (200 seeds, 800 games an arm), built at `13a0127b5`, a local
build of the arms on main's `8cbfa378f`:

| Arm, against the plain search | Win share difference (95%) | Place difference (95%) |
|---|--:|--:|
| Sees hands | &minus;0.016 (&minus;0.043 to +0.010) | +0.003 (&minus;0.051 to +0.057) |
| Sees everything | &minus;0.009 (&minus;0.036 to +0.019) | &minus;0.031 (&minus;0.087 to +0.025) |
| Sees everything, both at 100 simulations | +0.019 (&minus;0.011 to +0.049) | &minus;0.071 (&minus;0.129 to &minus;0.013) |
| 100 simulations, not 25 | +0.021 (&minus;0.006 to +0.049) | &minus;0.058 (&minus;0.119 to +0.004) |

At 25 simulations perfect information buys nothing measurable. At 100 it improves place a little
(separated) and win share not separated from zero. The search is not limited by what it cannot see.

A third arm tried to measure judgement: a leaf valued by playing the game to its end from the leaf,
in the simulation's world. It is not an oracle. With two playouts a leaf it scores &minus;0.115
(&minus;0.176 to &minus;0.054) against the plain search over 50 seeds: a playout to the end gives a win or a loss, and at 25
simulations a candidate gets two to five leaves, so the tree follows noise. The static leaf's dense
signals are what steer it.

## 5. Is the opponent model the gap?

The search's walk plays every seat with the default bot. Against three heuristic bots, an arm whose
walk plays each opponent as the heuristic bot (the model matched to the table) scores +0.006
(&minus;0.018 to +0.030) over the plain search, place &minus;0.014 (&minus;0.057 to +0.030), same
seeds and build. A walk that knows how the opponents play is worth nothing measurable.

## 6. What helps: not searching the opponents' choices

By default an opponent's choice in the tree is a node like the searching seat's own: up to six
candidates, each assumed to be chosen to maximise that opponent's leaf. The arm suffix `-opp1`
(`opponent_limit = 1`) keeps one candidate there, the walk's own answer, so the opponent plays as
the walk would and every branch of the tree is the searching seat's.

| Run, `-opp1` against the plain search | Win share difference (95%) | Place difference (95%) |
|---|--:|--:|
| 25 simulations, three default bots | +0.039 (+0.009 to +0.068) | &minus;0.089 (&minus;0.151 to &minus;0.028) |
| 25 simulations, three heuristic bots | +0.048 (+0.015 to +0.080) | &minus;0.069 (&minus;0.133 to &minus;0.006) |
| 100 simulations, three default bots | +0.058 (+0.026 to +0.090) | &minus;0.141 (&minus;0.208 to &minus;0.074) |
| 25 simulations, 400 seeds 4001 to 4400, built at `15f3e8167` | +0.021 (&minus;0.000 to +0.043) | &minus;0.044 (&minus;0.088 to &minus;0.001) |
| **Confirmation:** 100 simulations, fresh seeds 1000001 to 1000400, main `1db8b10aa` | **+0.0525 (+0.028 to +0.077)** | **&minus;0.084 (&minus;0.135 to &minus;0.033)** |

The first three rows are 200 seeds at `13a0127b5`; against the heuristic bots, the matched opponent
model on top of `-opp1` gains +0.004 more (&minus;0.028 to +0.036). The fourth is a later local build (`15f3e8167`), so its
seeds overlap the first rows' and its engine differs. Every estimate is positive, four of five
separate from zero, and place is better, separated from zero, in all five.

The confirmation was run on main, on seeds never used before, at the default 100 simulations,
against three default bots: the plain search wins 0.330 of its games (0.311 to 0.349), the arm
0.383 (0.361 to 0.404), 1,600 games each, none capped or stalled.

Why it helps is a reading, not a measurement: a max-n tree assumes every opponent finds its best
reply against the searching seat, which a default bot does not, so the search plays too carefully.

### What it costs

The confirmation's runs were timed (`/usr/bin/time`, user plus system CPU) at nice 19 on a machine
loaded with other work, so the seconds are loose and the ratio is the reading. The counters are
the pair harness's own, summed over the 1,600 games of each arm, measured at `1db8b10aa`.

| Per game | Plain search | `-opp1` | Ratio |
|---|--:|--:|--:|
| CPU seconds | 1.136 | 2.722 | 2.40 |
| Game decisions | 1,621 | 1,653 | 1.02 |
| Searches by the search seat | 212.1 | 193.8 | 0.91 |
| Decisions walked inside searches | 61,846 | 134,179 | 2.17 |
| Leaves scored | 4,276 | 5,434 | 1.27 |

The games are not longer. The cost is in the walks: 24.7 decisions walked a leaf against 14.5,
and more leaves a search (28.0 against 20.2), measured at `1db8b10aa`. The code says why the walks are longer. A walk
stops at every searched point of any seat; with `-opp1` an opponent's point keeps one candidate,
so the simulation lists it, plays that answer and walks on, instead of making the point a node
and scoring a leaf there. A simulation therefore runs on to the searching seat's own next choice.
Why more leaves a search are scored (the gap stop ending a search later, or something else) is not
yet explained, and the cost has not been counted in instructions.

## 7. A screen finding that failed in real games

A per-decision screen of the search against the default bot's own answer, its playouts continued
by the default bot, found one weak spot that showed everywhere: at attack declarations, the search's
"declare no attack" option lost about 0.12 games an instance against the bot's attack (&minus;0.22
to &minus;0.03, 40 games), chosen in about 13% of searched attack declarations.

A local arm removed that option. Over 400 seeds (4001 to 4400, built at `15f3e8167`):

- Against the plain search: &minus;0.009 (&minus;0.025 to +0.006). No difference.
- With opponents not searched, against `-opp1` alone: &minus;0.020 (&minus;0.038 to &minus;0.002).
  Removing it hurts.

An early read at 125 seeds said &minus;0.052 and was noise. The finding was withdrawn. The screen
continues every game with the default bot, so a move the default bot would make looks better than
it is: the judge favours its own attacks. The heuristic playouts of section 3 lean the other way;
there, even random picks beat the default bot's answer (regret 0.0463 against 0.0492). A screen
tells where to look; only paired games say whether a change wins.

## 8. What comes next

- **New signals.** No weighting of today's six ranks moves better than the default bot, so the
  leaf needs information it does not have, ordered by what each adds on the screen and then
  tested in paired games.
- **A belief that uses what opponents did not cast.** Every re-dealt world gives an opponent any
  card it has not shown, including one it would have cast already. On a screen of the clairvoyant
  arms, what seeing cards gained was in combat; a belief consistent with the opponents' play is the candidate.
- **The cost of `-opp1`,** counted in instructions, and why a search scores more leaves.
- **`-opp1` as a candidate for the default.** The owner's rule for moving a default is a gate at 25
  simulations, then a confirmation at 100 on fresh seeds, and a guard that it is no worse against
  three default bots. The confirmation above is that kind of run, but the rule is not yet in force
  and `-opp1` has not been run through it.

No default changed: `opponent_limit` is 6 on main, and every arm here is opt-in. Moving it is the
owner's decision, not this page's.

<details>
<summary>Where it lives</summary>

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
