# What gorge's search taught us, and where gx-search goes

The [search primer](13-search-primer.md) ended with eleven open questions. This page
answers them from gorge's code, history and a new four-seat measurement, lists what
gorge and dirac tried that did not pay, and sketches how `gx-search` will be built.

<div class="stats"><a class="stat" href="#measured-at-four-seats"><span class="stat-q">Leaf depth at 400 sims</span><span class="stat-v">4.2</span><span class="stat-u">tree edges below the root</span><span class="stat-c">measured, gorge, four seats</span></a><a class="stat" href="#measured-at-four-seats"><span class="stat-q">The same leaf in game time</span><span class="stat-v">0.82</span><span class="stat-u">turn boundaries, 44 engine decisions</span><span class="stat-c">measured, gorge, four seats</span></a><a class="stat" href="#measured-at-four-seats"><span class="stat-q">Replayed engine steps</span><span class="stat-v">74%</span><span class="stat-u">of a simulation's steps at 400 sims</span><span class="stat-c">measured, gorge, four seats</span></a><a class="stat" href="#measured-at-four-seats"><span class="stat-q">Opponents in the tree</span><span class="stat-v">3.6x</span><span class="stat-u">fewer engine steps per simulation</span><span class="stat-c">measured at 100 sims; strength never compared</span></a></div>

## Measured at four seats

The primer's four-seat depth and cost were estimates. A small read-only driver played
gorge's own four-seat Commander acceptance game (four precon decks, game seed 1) with
one gorge search seat and the heuristic bot at the other three, and summed the search's
own counters over every searched decision but the mulligan.

<div class="stats cols3"><div class="stat"><span class="stat-q">At 64 simulations</span><span class="stat-v">2.99</span><span class="stat-u">tree edges below the root</span><span class="stat-c">measured, gorge, four seats</span></div><div class="stat"><span class="stat-q">At 100 simulations</span><span class="stat-v">3.33</span><span class="stat-u">tree edges below the root</span><span class="stat-c">measured, gorge, four seats</span></div><div class="stat"><span class="stat-q">At 400 simulations</span><span class="stat-v">4.17</span><span class="stat-u">tree edges below the root</span><span class="stat-c">measured, gorge, four seats</span></div></div>

At 400 simulations the mean leaf is about four tree edges down, as the primer guessed,
and close to its toy model's 4.4. But between two edges the base policy answers every
decision the tree does not own, so the same leaf is 44 engine decisions and most of a
turn later.

<figure class="bars">
<div class="bar hi"><span>opponents in the tree</span><span class="t"><i style="--v:0.276"></i><b>27.9</b></span></div>
<div class="bar"><span>base policy plays opponents</span><span class="t"><i style="--v:1.000"></i><b>101.1</b></span></div>
<figcaption>Engine steps per simulation at 100 sims: with opponents in the tree a simulation is 3.6 times cheaper (measured, gorge, four seats).</figcaption></figure>

With the base policy playing the opponents, each tree edge is one of the searching seat's
own decisions and whole opponent turns run between them: 101 engine steps per simulation
against 28, and the leaf 1.9 turns away against 0.7. Opponents in the tree made a
simulation cheaper, not dearer. At 400 simulations with open deck lists, max-n reached
4.03 edges and paranoid 3.76, at a similar cost per simulation.

<details>
<summary>Full numbers: the four-seat runs, 7 rows</summary>

| Opponents | Sims | Searched decisions | Sims per decision | Leaf: tree edges | Leaf: engine decisions | Leaf: turns | Engine steps per sim | Replayed | CPU per sim | Mean / p95 per decision |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| closed max-n | 64 | 69 | 62.0 | 2.99 | 37.27 | 0.788 | 34.3 | 66% | 3.3 ms | 172 / 324 ms |
| closed max-n | 100 | 116 | 91.2 | 3.33 | 31.23 | 0.688 | 27.9 | 68% | 2.8 ms | 230 / 398 ms |
| closed max-n | 400 | 123 | 353.3 | 4.17 | 43.94 | 0.817 | 39.8 | 74% | 4.0 ms | 1,457 / 3,004 ms |
| base policy plays opponents | 100 | 107 | 89.0 | 3.06 | 104.12 | 1.882 | 101.1 | 61% | 8.0 ms | 713 / 1,522 ms |
| base policy plays opponents | 400 | 79 | 351.4 | 4.13 | 148.26 | 2.519 | 144.1 | 73% | 10.8 ms | 3,952 / 9,491 ms |
| paranoid | 400 | 48 | 361.5 | 3.76 | 55.81 | 1.028 | 52.0 | 74% | 3.1 ms | 1,085 / 2,177 ms |
| max-n, open lists | 400 | 52 | 352.7 | 4.03 | 50.10 | 0.987 | 46.1 | 75% | 2.7 ms | 923 / 1,629 ms |

</details>

How it was taken: gorge at [`28d54c578e`](https://github.com/adams-shaun/gorge/tree/28d54c578e2addac839f9cc5b159087290a9160e),
built optimised (`go build -trimpath`, Go 1.26.3), one game per row, one process per row
(`GOMAXPROCS=1`). The counts are exact and repeat run to run. The times are not
gate-grade: the machine's load was 53 to 85 on 32 cores, so they are given only to show
direction. The counters are gorge's ([`options.go:509-515`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/options.go#L509-L515)).

## The open questions, answered

<!-- main-table -->

| # | Question | Answer | Basis |
|---|---|---|---|
| 1 | How deep does a 400-simulation Commander search go? | 4.2 tree edges, 44 engine decisions, 0.82 turn boundaries (mean leaf) | measured above |
| 2 | Does max-n beat paranoid at four seats? | never compared in play; both are built, the pod bot ships max-n | gorge code and history; experiment below |
| 3 | Are opponents in the tree worth their cost? | they cut engine steps per simulation 3.6 times; strength never A/B tested | measured above |
| 4 | Fresh world per simulation or a few fixed worlds? | no network: no difference; with one, 2 worlds +3.2 points at equal time, 8 cached worlds lost | [`search.md:124`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/search.md#L124), [`gnn.md:50`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/gnn.md#L50), two seats |
| 5 | What does honesty cost in Commander? | unknown at four seats; 10.7 points at two seats without a network, +2.8 for the hand with one | [`2026-09-28-spellbench-agent-design.md:1436-1438`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/design/2026-09-28-spellbench-agent-design.md#L1436-L1438), [`az-loop.md:161`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/az-loop.md#L161) |
| 6 | Base policy, tree node or the same search for opponents? | tree nodes with max-n; the same search is unaffordable | design call, from 2 and 3 |
| 7 | Is replay the cost to attack? | yes: 61-75% of four-seat engine steps re-walk known edges | measured above; [`gnn.md:51`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/gnn.md#L51) |
| 8 | Which decision kinds matter? | priority first (16.8 points when randomised), then targets and blocks; mana taps never | two seats; four-seat frequency measured |
| 9 | Does inferring hands from play pay? | at most part of +2.8 points at two seats; the sampler starved; parked | [`az-loop.md:161`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/az-loop.md#L161) |
| 10 | Where does a per-seat value target come from? | the result per seat, plus "nobody wins"; how many games is unknown | [`valuevec.go:8-40`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/dirac/neteval/valuevec.go#L8-L40) |
| 11 | What budget fits a 2-second cap at four seats? | on gorge 64 to 100; 400 broke the cap at p95 under load | measured above; [`closedmaxn.go:23-31`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azredeal/closedmaxn.go#L23-L31) |

Questions 2, 3, 4 and 5 need games, not code reading. Each is one paired experiment:
the same search seat in two arms, the heuristic bot at the other seats, the same seeds,
the seat rotated through all four places. Seeing a 3-point difference at a 25% win share
takes about 3,300 games per arm (an estimate: 95% confidence, power 0.8), so they belong
on the cheapest engine that can play the decks.

### What the primer got wrong

- **A two-seat cost listed as four-seat.** gorge's `az-redeal` registry entry carries
  247 ms mean and 465 ms p95 from a two-seat run of 09-29; its four-seat note beside
  them says 1.77 core-seconds per decision, about 17.7 ms a simulation
  ([`azredeal.go:51-52`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azredeal/azredeal.go#L51-L52)).
- **"Rarely the end of the turn."** The leaf is usually most of a turn away (above).
- **"Only without a network."** Two with-network results on world count exist (question 4).
- **"Only through the prior."** An opponent node also knows its own hand through its
  candidate list, built from its hand in each world ([`env.go:619-680`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/env.go#L619-L680)).
- **dirac's defaults differ from gorge's.** dirac's search puts opponents in the tree by
  default ([`options.go:327-332`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/dirac/search/options.go#L327-L332)).

## Lessons from gorge and dirac

The five that shape gx-search most:

1. **A weak leaf makes more simulations worthless.** With the heuristic leaf, agreement
   with strong players was flat from 100 to 10,000 simulations; with a trained leaf, win
   rate grew to about 1,600 ([`search.md:8`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/search.md#L8), [`search.md:59`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/search.md#L59)).
   So gaussian does not tune budgets before it has a trained leaf.
2. **Search beat every way of compressing it.** Nine attempts to distil search into a
   cheap policy reproduced the base policy; the training loop plateaued after seven
   generations while more search kept paying ([`az-loop.md:7-10`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/az-loop.md#L7-L10)).
   So the first product is a search that wins with no network.
3. **Replay from the root is most of the work, and snapshots cannot fix it while every
   simulation has a new world** ([`gnn.md:51`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/gnn.md#L51)). So worlds per
   decision and resume are designed together.
4. **A scalar value under max-n is paranoid in disguise**, and gorge now refuses it
   ([`options.go:324-330`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/options.go#L324-L330)). So gaussian's value is a vector from the first
   commit.
5. **A wall-clock deadline makes answers depend on load**
   ([`search.go:205-217`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/search.go#L205-L217)). So the budget is simulations, and a hosted cap
   only falls back to the base policy.

<details>
<summary>Full numbers: what gorge or dirac did, what it cost, what gaussian does, 14 rows</summary>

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

</details>

## Where gx-search is headed

`gx-search` today is three empty modules. gaussian already has what gorge had to retrofit:
a stateless [seed contract](../seeding.md) with tags for simulations and redeals, per-slot
known masks for honest redeals ([store and zones](../hld/01-store-identity-zones.md)),
undo marks and a two-buffer fork ([Copy, undo or play it out](09-search-copy-undo-playout.md)),
and a policy type that cannot see hidden cards ([policies](../hld/26-policies.md)).

<figure class="strip"><ol>
<li><b>S0, S1</b><span>bench and counters; redeal and leak test</span></li>
<li><b>S2</b><span>tree core with the heuristic leaf</span></li>
<li class="hi"><b>S3</b><span>strength gates; waits on M1, four precons playing full games</span></li>
<li><b>S4 to S6</b><span>resume and held worlds; network leaf, once the hold lifts; hosted seat</span></li>
<li><b>S7</b><span>the self-play loop</span></li>
</ol><figcaption>gx-search is built in eight stages; strength gates come before the network leaf, the hosted seat and self-play.</figcaption></figure>

- **The shape:** one shared tree for the searching seat (single-observer IS-MCTS), edges
  keyed by what an action means; opponents as tree nodes choosing for themselves (max-n)
  over a per-seat value vector; the base policy answers every other decision; priority,
  whole attack and block declarations, and single targets searched first.
- **Before M1:** a tree-simulation bench with its counters (S0), the honest redeal and a
  four-seat leak test (S1), and the tree core with a heuristic per-seat leaf (S2). None of
  these needs full precon games.
- **After M1:** strength gates in paired four-seat games (S3) settle questions 2 to 5 on
  gaussian; efficiency work (S4) resumes walks inside held worlds instead of replaying
  from the root.
- **After the network hold lifts:** a prior and a per-seat value head (S5), then a gated
  self-play loop (S7).
- **Measured in instructions, never wall time:** cost per tree simulation by stage,
  replay share, leaf depth on gorge's three clocks, zero allocations outside the search
  pools, byte-identical results on fixed roots.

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
