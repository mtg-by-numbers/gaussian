# What gorge's search taught us, and where gx-search goes

*Building a bot · part 3 of 16*

Before we wrote a line of `gx-search`, we wanted to know what our older engine's search
had already learned the hard way. The [search primer](13-search-primer.md) ended with
eleven open questions; this post answers them from gorge's code, its history and one new
four-seat measurement, lists what gorge and dirac (gorge's fast engine) tried that did not
pay, and sketches how gaussian's search will be built.

> **The short version**
>
> - At 400 simulations a four-seat search looks about four decisions ahead, but those
>   four decisions span most of a turn of play.
> - Up to three quarters of a simulation's engine work re-walks moves it has already made.
>   That replay, not the tree bookkeeping, is the cost to attack.
> - Putting the opponents in the tree made each simulation over three times cheaper,
>   not dearer. Whether it plays better was never tested.
> - A search with a weak evaluator does not improve with more simulations, and nothing
>   gorge tried could compress search into a cheap policy. So gaussian ships a search
>   that wins without a network first.
> - The open questions that need games, not code reading, become paired experiments on
>   gaussian once it plays full four-seat games.

*Previously in this series: [Copy, undo or play it out](09-search-copy-undo-playout.md),
the price of each way back to the root in gaussian.*

<div class="stats"><a class="stat" href="#measured-at-four-seats"><span class="stat-q">Leaf depth at 400 sims</span><span class="stat-v">4.2</span><span class="stat-u">tree edges below the root</span><span class="stat-c">measured, gorge, four seats</span></a><a class="stat" href="#measured-at-four-seats"><span class="stat-q">The same leaf in game time</span><span class="stat-v">0.82</span><span class="stat-u">turn boundaries, 44 engine decisions</span><span class="stat-c">measured, gorge, four seats</span></a><a class="stat" href="#measured-at-four-seats"><span class="stat-q">Replayed engine steps</span><span class="stat-v">74%</span><span class="stat-u">of a simulation's steps at 400 sims</span><span class="stat-c">measured, gorge, four seats</span></a><a class="stat" href="#measured-at-four-seats"><span class="stat-q">Opponents in the tree</span><span class="stat-v">3.6x</span><span class="stat-u">fewer engine steps per simulation</span><span class="stat-c">measured at 100 sims; strength never compared</span></a></div>

## Measured at four seats

The primer's four-seat depth and cost were estimates, so we measured them. A small
read-only driver played gorge's own four-seat Commander acceptance game (four
preconstructed decks, one fixed seed). One seat ran gorge's search, the other three ran
its heuristic bot, and the driver summed the search's own counters over every searched
decision except the mulligan.

A few words first. A **simulation** is one trip of the search: walk down the tree in one
guessed world, add one node, score it, and back the score up. A **tree edge** is one
decision the tree owns. The **base policy** is the fast bot that answers every other
decision, for every seat, during the walk. The point where a simulation stops and scores
is its **leaf**.

### Four decisions deep, most of a turn away

At 400 simulations the mean leaf sits about four tree edges below the root: 3.0 edges at
64 simulations, 3.3 at 100 and 4.2 at 400 (measured, gorge, four seats). That is what the
primer guessed, and close to its toy model's 4.4.

But between two edges the base policy answers every decision the tree does not own. So
the same leaf is 44 engine decisions and most of a turn later. gorge keeps three clocks
for depth (tree edges, engine decisions and turn boundaries), and they tell very
different stories.

![One simulation at 400 simulations on a line of engine decisions. With opponents in the tree the mean leaf is 4.2 edges, 44 engine decisions and 0.82 turns away; with the base policy playing the opponents it is 4.1 edges, 148 engine decisions and 2.5 turns away.](img/14-clocks.svg)

### Opponents in the tree made each simulation cheaper

There are two ways to handle opponents in a search. They can be nodes in the tree,
choosing for themselves, or the base policy can play them. Intuition says tree nodes cost
more. The measurement says the opposite.

With the base policy playing the opponents, each tree edge is one of the searching seat's
own decisions, and whole opponent turns run between them. A simulation then takes 101
engine steps instead of 28, and its leaf is 1.9 turns away instead of 0.7. Opponents in
the tree made a simulation 3.6 times cheaper.

Two other opponent models, measured at 400 simulations with open deck lists, landed in
the same place. **Max-n** (each opponent picks what is best for itself) reached 4.0
edges; **paranoid** (every opponent picks what is worst for us) reached 3.8, at a
similar cost per simulation.

### Most of the work is replay

Every simulation starts from the root and re-plays the moves down to where it left the
known tree. Between 61% and 75% of all engine steps were that replay. The tree
bookkeeping is cheap; walking the engine back down the same path, over and over, is not.

![Engine steps per simulation, split into replayed and new, and time per searched decision against a 2-second cap, for seven four-seat runs on gorge.](img/14-cost.svg)

The timings point the same way, though they are rough. At 64 or 100 simulations a
searched decision stays well under a hosted seat's 2-second cap. At 400 the slowest one
in twenty takes about 3 seconds, past it.

<details>
<summary>Engineering notes: the four-seat runs, 7 rows</summary>

Mean leaf depth, in tree edges below the root: 2.99 at 64 simulations, 3.33 at 100 and 4.17
at 400 (measured, gorge, four seats). With the base policy playing the opponents: 101 engine
steps per simulation against 28, and the leaf 1.9 turns away against 0.7. At 400 simulations
with open deck lists, max-n reached 4.03 edges and paranoid 3.76.

| Opponents | Sims | Searched decisions | Sims per decision | Leaf: tree edges | Leaf: engine decisions | Leaf: turns | Engine steps per sim | Replayed | CPU per sim | Mean / p95 per decision |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| closed max-n | 64 | 69 | 62.0 | 2.99 | 37.27 | 0.788 | 34.3 | 66% | 3.3 ms | 172 / 324 ms |
| closed max-n | 100 | 116 | 91.2 | 3.33 | 31.23 | 0.688 | 27.9 | 68% | 2.8 ms | 230 / 398 ms |
| closed max-n | 400 | 123 | 353.3 | 4.17 | 43.94 | 0.817 | 39.8 | 74% | 4.0 ms | 1,457 / 3,004 ms |
| base policy plays opponents | 100 | 107 | 89.0 | 3.06 | 104.12 | 1.882 | 101.1 | 61% | 8.0 ms | 713 / 1,522 ms |
| base policy plays opponents | 400 | 79 | 351.4 | 4.13 | 148.26 | 2.519 | 144.1 | 73% | 10.8 ms | 3,952 / 9,491 ms |
| paranoid | 400 | 48 | 361.5 | 3.76 | 55.81 | 1.028 | 52.0 | 74% | 3.1 ms | 1,085 / 2,177 ms |
| max-n, open lists | 400 | 52 | 352.7 | 4.03 | 50.10 | 0.987 | 46.1 | 75% | 2.7 ms | 923 / 1,629 ms |

How it was taken: gorge at [`28d54c578e`](https://github.com/adams-shaun/gorge/tree/28d54c578e2addac839f9cc5b159087290a9160e),
built optimised (`go build -trimpath`, Go 1.26.3), the acceptance game at game seed 1, one
game per row, one process per row (`GOMAXPROCS=1`). The counts are exact and repeat run to
run. The times are not gate-grade: the machine's load was 53 to 85 on 32 cores, so they are
given only to show direction. The counters are gorge's ([`options.go:509-515`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/options.go#L509-L515)).

The figures are drawn from this table. In the clocks figure the edge dots are spaced evenly
(the counters give counts, not positions), and the dashed turn lines are spaced at the mean
engine decisions per turn, leaf engine decisions over leaf turns (43.94 / 0.817 = 53.8 and
148.26 / 2.519 = 58.9). In the cost figure the solid part of each bar is engine steps per
simulation times the replayed share.

</details>

## The open questions, answered

Here are the primer's eleven questions with what we now know. Some are settled by
measurement, some by reading gorge's code and history, and four need games we have not
played yet.

<!-- main-table -->

| # | Question | Answer | How we know |
|---|---|---|---|
| 1 | How deep does a 400-simulation Commander search go? | 4.2 tree edges, 44 engine decisions, 0.82 turn boundaries (mean leaf) | measured above |
| 2 | Does max-n beat paranoid at four seats? | never compared in play; both are built, the pod bot ships max-n | gorge's code and history; an experiment is designed |
| 3 | Are opponents in the tree worth their cost? | they cut engine steps per simulation 3.6 times; strength never A/B tested | measured above |
| 4 | Fresh world per simulation or a few fixed worlds? | no network: no difference; with one, 2 worlds +3.2 points at equal time, 8 cached worlds lost | gorge's research notes, two seats |
| 5 | What does honesty cost in Commander? | unknown at four seats; 10.7 points at two seats without a network, +2.8 for the hand with one | gorge's design notes and research |
| 6 | Base policy, tree node or the same search for opponents? | tree nodes with max-n; the same search is unaffordable | design call, from 2 and 3 |
| 7 | Is replay the cost to attack? | yes: 61-75% of four-seat engine steps re-walk known edges | measured above; gorge's research |
| 8 | Which decision kinds matter? | priority first (16.8 points when randomised), then targets and blocks; mana taps never | two seats; four-seat frequency measured |
| 9 | Does inferring hands from play pay? | at most part of +2.8 points at two seats; the sampler starved; parked | gorge's research |
| 10 | Where does a per-seat value target come from? | the result per seat, plus "nobody wins"; how many games is unknown | dirac's code |
| 11 | What budget fits a 2-second cap at four seats? | on gorge 64 to 100; 400 broke the cap at p95 under load | measured above; gorge's code |

Two words in that table need a sentence each. A **world** is one full guess at every card
the searching seat cannot see. **Honesty** is searching only such guesses instead of
peeking at the real hidden cards; its cost is the win rate given up by not cheating.

<details>
<summary>Engineering notes: the source behind each answer, 11 rows</summary>

| # | Basis |
|---|---|
| 1 | measured above |
| 2 | gorge code and history; experiment below |
| 3 | measured above |
| 4 | [`search.md:124`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/search.md#L124), [`gnn.md:50`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/gnn.md#L50), two seats |
| 5 | [`2026-09-28-spellbench-agent-design.md:1436-1438`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/design/2026-09-28-spellbench-agent-design.md#L1436-L1438), [`az-loop.md:161`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/az-loop.md#L161) |
| 6 | design call, from 2 and 3 |
| 7 | measured above; [`gnn.md:51`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/gnn.md#L51) |
| 8 | two seats; four-seat frequency measured |
| 9 | [`az-loop.md:161`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/az-loop.md#L161) |
| 10 | [`valuevec.go:8-40`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/dirac/neteval/valuevec.go#L8-L40) |
| 11 | measured above; [`closedmaxn.go:23-31`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azredeal/closedmaxn.go#L23-L31) |

</details>

### Four questions need games, not code

Questions 2, 3, 4 and 5 cannot be answered by reading code. Each one is a paired
experiment: the same search seat in two versions, the heuristic bot at the other three
seats, the same seeds for both, and the search seat rotated through all four places at the
table.

They are not cheap. Seeing a 3-point difference when a seat wins a quarter of its games
takes about 3,300 games per arm. So they belong on the cheapest engine that can play the
decks, which is gaussian once it plays full four-seat games.

<details>
<summary>Engineering notes: the experiment size</summary>

About 3,300 games per arm to see a 3-point difference at a 25% win share is an estimate at
95% confidence and power 0.8.

</details>

### What the primer got wrong

Measuring also caught five mistakes in the primer.

- **A two-seat cost was listed as four-seat.** The timing quoted for the pod bot came from
  a two-seat run; its four-seat cost is far higher.
- **"Rarely the end of the turn."** The leaf is usually most of a turn away, as above.
- **"Only without a network."** Two results on how many worlds to use were measured with a
  network too (question 4).
- **"Only through the prior."** An opponent's node also knows its own hand, because its
  list of candidate moves is built from its hand in each world.
- **dirac's defaults differ from gorge's.** dirac's search puts opponents in the tree by
  default.

<details>
<summary>Engineering notes: the corrections, with sources</summary>

- gorge's `az-redeal` registry entry carries 247 ms mean and 465 ms p95 from a two-seat run
  of 09-29; its four-seat note beside them says 1.77 core-seconds per decision, about
  17.7 ms a simulation
  ([`azredeal.go:51-52`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azredeal/azredeal.go#L51-L52)).
- An opponent node's candidate list is built from its hand in each world
  ([`env.go:619-680`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/env.go#L619-L680)).
- dirac's opponents-in-tree default:
  [`options.go:327-332`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/dirac/search/options.go#L327-L332).

</details>

## Lessons from gorge and dirac

gorge and dirac ran many search experiments. Five of their lessons shape gx-search more than any
others, and each one turns directly into a design choice.

![Five lessons from gorge and dirac, each paired with the design choice it forces in gx-search.](img/14-lessons.svg)

1. **A weak leaf makes more simulations worthless.** With the heuristic evaluator at the
   leaf, agreement with strong players stayed flat from 100 to 10,000 simulations. With a
   trained evaluator, win rate kept growing to about 1,600. So gaussian does not tune
   budgets before it has a trained leaf.
2. **Search beat every way of compressing it.** Nine attempts to *distil* search (train a
   cheap policy to copy its choices) only reproduced the base policy. The training loop
   plateaued after seven generations, while more search kept paying. So the first product
   is a search that wins with no network.
3. **Replay from the root is most of the work**, and snapshots cannot fix it while every
   simulation gets a new world. So how many worlds a decision uses, and how a walk resumes
   inside one, are designed together.
4. **A single value under max-n is paranoid in disguise.** If the tree keeps one number for
   "how good is this for us", every opponent ends up minimising it. gorge now refuses that
   pairing. So gaussian's value is a vector, one number per seat, from the first commit.
5. **A wall-clock deadline makes answers depend on load.** The same position gets a
   different move on a busy machine. So the budget is counted in simulations, and a hosted
   time cap only falls back to the base policy.

Beyond those five, gorge and dirac left a longer list of smaller habits that each cost
something: knob results reported without their settings, networks promoted on a loss
number that anti-predicted play, a hand-inference sampler that starved late in games,
searching mana taps for no gain, results kept in notes and lost. The folded notes below
list all fourteen, with what each cost and what gaussian does instead.

<details>
<summary>Engineering notes: sources for the five lessons</summary>

1. [`search.md:8`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/search.md#L8), [`search.md:59`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/search.md#L59).
2. [`az-loop.md:7-10`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/az-loop.md#L7-L10).
3. [`gnn.md:51`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/gnn.md#L51).
4. A scalar value under max-n: gorge refuses it at [`options.go:324-330`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/options.go#L324-L330).
5. The wall-clock deadline: [`search.go:205-217`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/search.go#L205-L217).

</details>

<details>
<summary>Engineering notes: what gorge or dirac did, what it cost, what gaussian does, 14 rows</summary>

| gorge or dirac did | It cost | gaussian does |
|---|---|---|
| reported a knob result without its configuration | the cpuct finding flipped between two searches ([`search.md:128-129`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/search.md#L128-L129)) | every result row carries its configuration, seat count and commit |
| promoted networks by holdout loss | loss anti-predicted play five times ([`net-width.md:164`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/net-width.md#L164)) | promotes only by a play gate |
| tried a network about 1,000 times dearer per game | lost at equal time ([`gnn.md:84-89`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/gnn.md#L84-L89)) | gates networks at equal instructions per decision |
| defaulted to a fresh world per simulation | IS-MCTS cost 2.8-3.6 times PIMC for no measured gain ([`search.md:60`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/search.md#L60)) | makes worlds per decision a measured parameter |
| built a sampler that reads opponents' behaviour | it starved late in games and was parked | deals uniformly from the per-slot known masks |
| searched mana taps | three times the searched decisions, no gain | never searches mana windows |
| let the base policy play opponents in gates | it flatters every arm ([`2026-09-28-spellbench-agent-design.md:1421-1423`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/design/2026-09-28-spellbench-agent-design.md#L1421-L1423)) | gates against more than one opponent kind |
| tracked what the seat knows beside the engine | most refused roots in Commander decks came from one missed "look at the top" grant | reads the engine's own known masks |
| cloned a pointer graph, then copied the event log | about 385 KB on first write ([`2026-09-27-alphazero-mcts-design.md:157-162`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/design/2026-09-27-alphazero-mcts-design.md#L157-L162)) | forks two fixed buffers; journals under undo marks |
| pooled engines to save allocation | 1% slower; removed | requires byte-identical output before reading a speed-up |
| grew the tree by allocation (dirac fixed it) | allocations per action tried ([`tree.go:247-255`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/tree.go#L247-L255)) | index-linked slabs sized from the budget |
| keyed a search seed on the event log's length | the two engines' seeds parted | keys on the decision ordinal ([seeding](../seeding.md)) |
| kept results in notes | records lost ([`search.md:15-16`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/search.md#L15-L16)) | commits every result as JSON with its command |
| grew about 290 lines of opt-in knobs | two engines, two defaults ([`options.go:104-394`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/options.go#L104-L394)) | one configuration record, one default |

IS-MCTS is one shared tree over many worlds; PIMC searches a few worlds face up and sums
their root answers ([glossary](../glossary.md#tree-search)).

</details>

## Where gx-search is headed

Today `gx-search` is three empty modules. But gaussian already has the pieces gorge had to
retrofit later: a seed contract that gives every simulation and every redeal its own
reproducible random stream; a record of exactly which hidden cards each seat may know, so a
guessed world never leaks a card; cheap undo and a fast copy of the whole game; and a policy
type that cannot see hidden cards at all.

<figure class="strip"><ol>
<li><b>S0, S1</b><span>bench and counters; redeal and leak test</span></li>
<li><b>S2</b><span>tree core with the heuristic leaf</span></li>
<li class="hi"><b>S3</b><span>strength gates; waits on M1, four precons playing full games</span></li>
<li><b>S4 to S6</b><span>resume and held worlds; network leaf, once the hold lifts; hosted seat</span></li>
<li><b>S7</b><span>the self-play loop</span></li>
</ol><figcaption>gx-search is built in eight stages; strength gates come before the network leaf, the hosted seat and self-play.</figcaption></figure>

**The shape.** One shared tree for the searching seat, with edges keyed by what an action
means rather than by its position in a list. Opponents are tree nodes that choose for
themselves (max-n), scored by a value per seat. The base policy answers every other
decision. Priority, whole attack and block declarations, and single targets are searched
first.

**Before the first milestone (M1, four preconstructed decks playing full games).** A bench
that counts the cost of one tree simulation (S0), the honest redeal and a four-seat test
that no hidden card leaks (S1), and the tree core with a heuristic leaf per seat (S2). None
of these needs full games.

**After M1.** Strength gates in paired four-seat games (S3) settle questions 2 to 5 on
gaussian. Efficiency work (S4) resumes walks inside held worlds instead of replaying from
the root: the biggest cost this post found.

**After the network hold lifts.** A network prior and a per-seat value head (S5), then a
gated self-play loop (S7).

**Measured in instructions, never wall time.** Cost per tree simulation by stage, the
replay share, leaf depth on gorge's three clocks, zero allocations outside the search's
memory pools, and byte-identical results on fixed roots.

<details>
<summary>Engineering notes: the building blocks and the search shape</summary>

What gaussian already has: a stateless [seed contract](../seeding.md) with tags for
simulations and redeals, per-slot known masks for honest redeals
([store and zones](../hld/01-store-identity-zones.md)), undo marks and a two-buffer fork
([Copy, undo or play it out](09-search-copy-undo-playout.md)), and a policy type that cannot
see hidden cards ([policies](../hld/26-policies.md)).

The shape in the glossary's words: single-observer IS-MCTS, edges keyed by what an action
means; opponents as tree nodes (max-n) over a per-seat value vector; the base policy answers
every other decision.

</details>

## What it means

The search gaussian builds is shaped less by what worked in gorge than by what did not.
The leaf is only four decisions deep but most of a turn away, so the quality of the leaf
evaluator matters more than the simulation count. Most of the engine's work is replay, so
the next big saving is not a faster tree but a way to stop walking back from the root. And
the questions that only games can answer wait for the engine that can play them cheaply.

*Next in this series: [What a search remembers, and how it pays](15-search-memory-and-payment.md),
on recognising positions reached by another route and choosing how to pay for a spell
inside the search.*

## References

- [How a search looks ahead: a primer](13-search-primer.md): the terms and the method, with
  every figure.
- [Copy, undo or play it out](09-search-copy-undo-playout.md): the measured price of each
  way back to the root in gaussian.
- [Lessons from gorge and dirac](01-gorge-lessons.md): the engine-wide lessons this page
  narrows to search.
- gorge's research pages at the pinned commit: [`search.md`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/search.md),
  [`az-loop.md`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/az-loop.md), [`gnn.md`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/gnn.md),
  [`net-width.md`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/net-width.md).
