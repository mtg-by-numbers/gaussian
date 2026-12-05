# How a search looks ahead: a primer

A search bot picks a move by trying many lines of play in its head and keeping
the one that does best. This page explains how gorge's search bots do it in a
four-seat Commander pod: the game tree, cards the bot cannot see, what "400
simulations" buys, how deep that reaches and where the time goes.

![One simulation deals a guessed world, walks the tree, adds one node, scores it once and backs the score up.](img/13-one-sim.svg)

One simulation deals a guessed world, walks down the tree grown so far, adds one
node, scores it once and adds the score to every edge it passed. The visit counts
in the picture are an illustration, not a measured decision.

<div class="stats cols3"><a class="stat" href="#3-what-400-sims-means"><span class="stat-q">Default budget</span><span class="stat-v">100</span><span class="stat-u">simulations per searched decision</span><span class="stat-c">gorge, read in code</span></a><a class="stat" href="#3-what-400-sims-means"><span class="stat-q">Commander pod bot</span><span class="stat-v">64</span><span class="stat-u">simulations per searched decision</span><span class="stat-c">gorge, read in code</span></a><a class="stat" href="#3-what-400-sims-means"><span class="stat-q">Research setting</span><span class="stat-v">400</span><span class="stat-u">simulations, "where time allows"</span><span class="stat-c">two seats, with a network; not a default</span></a><a class="stat" href="#5-how-deep-400-simulations-reach"><span class="stat-q">Tree growth</span><span class="stat-v">1 node</span><span class="stat-u">per simulation</span><span class="stat-c">gorge and dirac, read in code</span></a><a class="stat" href="#what-that-costs-in-time"><span class="stat-q">gorge, two seats</span><span class="stat-v">1.4 ms</span><span class="stat-u">per simulation at 100</span><span class="stat-c">measured by gorge, wall time</span></a><a class="stat" href="#what-that-costs-in-time"><span class="stat-q">dirac, two seats</span><span class="stat-v">52 µs</span><span class="stat-u">per simulation at 100</span><span class="stat-c">measured by gorge, wall time</span></a></div>

Read from gorge at commit `28d54c578e` (2026-12-01). Every claim about gorge links
its source at that commit. "Toy" marks a number from a small model on this page,
not from gorge. **Added** marks what the [follow-on article](14-search-lessons-and-direction.md)
measured or corrected on 2026-12-04; its open-question answers are summarised
[at the end](#8-open-questions-and-their-answers). Search terms are in the
[glossary](../glossary.md#tree-search).

## Words used below

<details>
<summary>Full numbers: words used below, 22 rows</summary>

| Term | Meaning | Example |
|---|---|---|
| decision | A moment where the rules engine asks one seat to choose. | "You have priority: pass, cast the creature, or activate." |
| candidate | One answer the search weighs; gorge keeps at most six, the base policy's own answer first. | pass, cast creature, cast removal |
| tree | The search's memory of the lines it has tried, from the current decision down. | root, "cast creature", "A passes", "target A's blocker" |
| search root | The node for the real decision being answered now. | my priority in my main phase |
| node | One decision point in the tree, with counters for every line through it. | after I cast the creature, A's chance to respond |
| edge | One candidate taken at a node; it leads to the next node. | "A passes" |
| leaf | Where one simulation stops and is scored. | the new node that simulation added |
| searchable node | A decision of a searched kind with at least two candidates. | ordering triggers is not one |
| simulation | One trip from the search root down the tree in one world: add one node, score it once, back the score up. | "400 sims" is 400 trips |
| budget | How much search one decision may spend, counted in simulations, never seconds. | 100 per searched decision |
| deadline | A wall-clock cap a host adds on top of the budget; when it fires, gorge plays the base policy's answer. | 2 s per decision on a hosted table |
| visit count | How many simulations went through a node or edge. | "creature: 212 of 400" |
| prior | The search's starting guess of each candidate's promise, as shares adding to 1. | no network: five candidates, 0.2 each |
| PUCT | The rule that picks an edge: its value so far plus a bonus for what the prior likes and few simulations tried. | worked in section 1 |
| value | How likely a seat is to win from a position, 0 to 1. | 1 won, 0 lost, 0.5 draw or no idea |
| value vector | One value per seat. | me 0.41, A 0.22, B 0.17, C 0.20 |
| base policy | The fast rule-based bot that answers every decision the tree does not own. | it plays the opponents by default |
| world | One complete guess of every card the seat cannot see, agreeing with all it has seen. | A holds these six cards; every library is in this order |
| redeal | gaussian's word for making a world ([glossary](../glossary.md#speed-and-allocation)); gorge's version keeps the public board and known cards and shuffles the rest. | A's six cards become six other possible cards |
| honest | The search never reads a card its seat could not see. | section 2 |
| strategy fusion | Planning as if you will know the hidden cards at a later choice. | section 2 |
| rollout | Playing on with a fixed fast policy and scoring where it stops ([glossary](../glossary.md#speed-and-allocation)). | section 7 |

</details>

Named methods: **PIMC** (perfect-information Monte Carlo) searches a few worlds as
if every card were face up and adds up the answers. **IS-MCTS** (information-set
Monte Carlo tree search) keeps one tree, deals a new world per simulation and
counts a candidate only where it is legal. **Paranoid** and **max-n** model
opponents as all against you, or each for itself.

## 1. A game tree is every way the game can go from here

A decision's possible answers are edges; each leads to a position with a decision
of its own, for whichever seat acts next. In Commander that is often not you: a
spell resolves only after every seat passes in a row (CR 117.4).

![In a four-seat pod, "I cast a creature" is three opponents' decisions deep before the board changes.](img/13-four-seat-tree.svg)

So "I cast a creature" is three opponents' decisions deep before the board changes,
and each opponent chooses with cards you cannot see. The whole tree is far out of
reach: random four-seat play on dirac, measured at `2872018f7b`, offered 3.5 options
per priority decision, 6.1 per attack pick and 13.8 per "choose"
([`2026-11-28-edh4-instruction-profile.md:52-62`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/design/2026-11-28-edh4-instruction-profile.md#L52-L62)), and gorge has seen
one decision with 388 options ([`options.go:230-232`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/options.go#L230-L232)).

### Monte Carlo tree search repeats one cheap step

![Monte Carlo tree search repeats four steps: select, expand one node, evaluate it once, back up.](img/13-steps.svg)

Select the best-scoring edges down to an untried one; expand it into one new node;
evaluate that node once; back the score up every edge passed. When the budget is
spent, play the root's most-visited edge. gorge's loop does exactly this, with no
rollouts ([`tree.go:384-399`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/tree.go#L384-L399), [`tree.go:692-719`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/tree.go#L692-L719)).

### UCT and PUCT: how the walk picks an edge

Write Q for a candidate's mean score, n for its visits, N for its parent's visits and
P for its prior.

| Rule | Score | Who uses it |
|---|---|---|
| UCT | Q + c · √(ln N / n) | classic MCTS |
| PUCT | Q + c · P · √N_avail / (1 + n) | AlphaZero; gorge and dirac |

gorge sets c = 1.5; an untried candidate counts as its parent's Q minus 0.1; N_avail
counts only simulations in which the candidate was legal, this one included
([`tree.go:309-320`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/tree.go#L309-L320), [`options.go:447-452`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/options.go#L447-L452)). Ties go to
candidate 0, the base policy's answer.

Worked example: after 100 simulations, which candidate does the 101st take
(N_avail = 101)?

| Candidate | n | Q | PUCT, uniform prior | PUCT, prior .6 / .3 / .1 | UCT, c = 1.41 |
|---|---:|---:|---:|---:|---:|
| Cast the creature | 60 | 0.55 | 0.632 | 0.698 | 0.942 |
| Cast removal | 25 | 0.52 | 0.713 | **0.694** | 1.127 |
| Hold up a trick | 15 | 0.47 | **0.784** | 0.564 | **1.254** |

With no network both rules try the least-tried candidate next. With a prior that likes
the creature, PUCT keeps checking the creature: the prior steers a small budget. The
arithmetic is this page's; the formula is gorge's.

### Four seats need a value per seat

![With four seats one value is not enough: what B prefers depends on B's own chances, so each seat gets its own.](img/13-paranoid-maxn.svg)

With two seats one number is enough. With four it is not: when B chooses whom to
attack, what B prefers depends on B's own chances. The vectors in the picture are
illustrative.

By default gorge's search plays every opponent decision with the base policy, so it
finds a best reply to that bot ([`options.go:287-290`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/options.go#L287-L290)). With opponent
nodes on, selection there reads 1 - Q, which is paranoid; MaxN backs up a vector and
each opponent maximises its own entry ([`options.go:291-331`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/options.go#L291-L331)). The
vector holds four seats ([`tree.go:97-101`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/tree.go#L97-L101)).

Without a network the leaf vector is a softmax of each seat's heuristic score
([`env.go:1060-1066`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/env.go#L1060-L1066)). A network needs a value head with one output
per seat plus "nobody wins" ([`valuevec.go:8-12`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/dirac/neteval/valuevec.go#L8-L12)); a one-number head
split evenly is paranoid under max-n's name, so gorge refuses it
([`options.go:324-330`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/options.go#L324-L330)).

### "MageZero-style" search is AlphaZero's loop with a rules engine as the simulator

![The network gives the search its prior and value, and learns both from the search's own games.](img/13-az-loop.svg)

A network gives the prior and the value; it learns from the search's own games (the
prior from root visit shares, the value from results); a new network plays only if
it beats the old one. In Magic the simulator is a full rules engine, which is what
makes the recipe expensive ([`2026-09-27-alphazero-mcts-design.md:17-20`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/design/2026-09-27-alphazero-mcts-design.md#L17-L20)).

<details>
<summary>Full numbers: which parts gorge has, 7 rows</summary>

| Piece | In gorge? | Where |
|---|---|---|
| PUCT tree, one node per simulation, value at the leaf, no rollouts | yes, in gorge and dirac | [`tree.go:1-13`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/tree.go#L1-L13), [`doc.go:1-21`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/dirac/search/doc.go#L1-L21) |
| Network prior over candidates; value head as the leaf | yes | [`env.go:953-973`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/env.go#L953-L973) |
| Visit-count records for training | yes | [`seat.go:226-234`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/seat.go#L226-L234) |
| Root noise; moves drawn by visits on turns 1-4 | yes | [`options.go:181-191`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/options.go#L181-L191), [`seat.go:35-40`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/seat.go#L35-L40) |
| Forced playouts, playout-cap randomisation, cheaper decided-game searches | yes | [`options.go:359-377`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/options.go#L359-L377), [`pcr.go:10-33`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/pcr.go#L10-L33) |
| A value per seat from the network | yes, in dirac's evaluator | [`valuevec.go:8-40`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/dirac/neteval/valuevec.go#L8-L40) |
| The self-play, training and gating commands | not in the gorge repository | [`2026-09-27-alphazero-mcts-design.md:3-5`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/design/2026-09-27-alphazero-mcts-design.md#L3-L5) |

</details>

When the loop ran, it plateaued after about seven generations, and more simulations at
play time paid more than more training ([`az-loop.md:7-10`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/az-loop.md#L7-L10),
[`az-loop.md:121-163`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/az-loop.md#L121-L163)).

## 2. Hidden cards: search a guessed world, many times over

A search that reads the real hidden cards plays differently: in gorge's leak test a
search that could see them chose differently on 5 of 6 probe positions, and the fair
searches did not move at all ([`search.md:64`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/search.md#L64)). So every
simulation plays in a **world**.

![A redeal keeps everything the seat has seen and reshuffles only what it cannot see.](img/13-redeal.svg)

### Two ways to use many worlds: PIMC and IS-MCTS

![PIMC searches a few worlds face up and adds the answers; IS-MCTS deals a fresh world per simulation through one tree.](img/13-pimc-ismcts.svg)

gorge's default is IS-MCTS: a fresh redeal per simulation through one shared tree,
with the legality rule built into selection ([`redeal.go:71-74`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/redeal.go#L71-L74),
[`tree.go:314-320`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/tree.go#L314-L320)). One tree can serve every world because an edge is
named by what the action means, not by engine object numbers
([`tree.go:34-37`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/tree.go#L34-L37)). It also has K round-robin worlds through one tree,
and PIMC over K fixed deals ([`cachedworlds.go:7-17`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/cachedworlds.go#L7-L17)).

Measured on two seats: in a benchmark of agreement with strong human players,
IS-MCTS cost 2.8-3.6 times one-world PIMC and scored within noise of it
([`search.md:45-60`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/search.md#L45-L60)). Without a network, one deal per decision
was within noise of a fresh deal per simulation
([`2026-09-28-spellbench-agent-design.md:1438-1444`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/design/2026-09-28-spellbench-agent-design.md#L1438-L1444)). **Added:** with a
network the two results that exist disagree; see the
[follow-on](14-search-lessons-and-direction.md#the-open-questions-answered), Q4.

### Strategy fusion: planning as if you will peek later

![Searching each world face up credits you with the right later choice in every world, one you could never make blind.](img/13-fusion.svg)

PIMC searches each world face up, so it credits you with the right later choice for
each world, a choice you can never make blind. The numbers in the picture are
invented. In gorge's shared tree your later decision is one node for every world,
so fusion is avoided for your own moves
([`2026-09-27-alphazero-mcts-design.md:136-141`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/design/2026-09-27-alphazero-mcts-design.md#L136-L141)); the PIMC mode
brings it back ([`redeal.go:71-74`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/redeal.go#L71-L74) calls the world count "the
strategy-fusion knob").

### Non-locality: past play is evidence about hidden cards

If A held two blue mana open and let your big spell resolve, a person reads "A
probably holds no counterspell". A uniform deal gives A one just as often. gorge's
tree search deals uniformly and reads no behaviour
([`redeal.go:53-62`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/redeal.go#L53-L62)); an older search replayed the game in each
proposed world and rejected worlds that did not reproduce what was seen
([`sample.go:182`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/searchprobe/sample.go#L182)), which assumes opponents play like the base
policy ([`2026-09-27-alphazero-mcts-design.md:40`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/design/2026-09-27-alphazero-mcts-design.md#L40)).

### Single observer or multiple observers

gorge's search is one tree and one walk per simulation
([`tree.go:400-411`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/tree.go#L400-L411)): single-observer IS-MCTS. An opponent's edges are
named by card behind an `opp:` prefix, and its prior reads that opponent's view of the
world ([`env.go:610-617`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/env.go#L610-L617)). **Added:** an opponent's candidates are
also built from its own hand in that world, so a card is offered only where that seat
holds it; what pools across worlds is the value of each named action
([`env.go:619-680`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/env.go#L619-L680)).

### gorge's redeal, exactly

<details>
<summary>Full numbers: what a redeal keeps and deals, 7 rows</summary>

| What | Treatment | Where |
|---|---|---|
| Public board, zone sizes, my own hand | kept | [`redeal.go:53-62`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/redeal.go#L53-L62) |
| Cards the seat knows: seen going into a library, revealed, a top it may look at | kept in place ("pinned") | [`redeal.go:697-801`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/searchprobe/redeal.go#L697-L801) |
| Each opponent's hand and library; my library order | dealt uniformly from the list minus every card seen | [`redeal.go:57-60`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/redeal.go#L57-L60) |
| Opponents' deck lists, closed variants | each world draws a list from a belief | [`azredeal.go:141-150`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azredeal/azredeal.go#L141-L150) |
| Future randomness: shuffles, coin flips | re-seeded per world | [`world.go:54-58`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/world.go#L54-L58) |
| Face-down and other identity-hidden public objects | not redealt | [`redeal.go:64-69`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/redeal.go#L64-L69) |
| A pool the list cannot explain, or an unpinned hidden card | refused: the base policy answers, counted | [`options.go:474-480`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/options.go#L474-L480) |

</details>

A test checks the honesty: swap an opponent's real hidden cards for others and every
seed still deals the same worlds ([`redeal_test.go:211`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/redeal_test.go#L211)).

### Seeds: every world is a pure function of the decision

![Every random number comes from one seed chain, game to seat to decision to world, so a search can be replayed.](img/13-seeds.svg)

The seed chain runs game seed, seat seed, decision seed, then one seed per world, per
simulation's chance and per base-policy stream
([`search.go:405-416`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/search.go#L405-L416), [`redeal.go:134-139`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/redeal.go#L134-L139),
[`env.go:45-58`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/env.go#L45-L58)). gaussian's own [seeding contract](../seeding.md) has the
same shape, with domain tags for simulations and redeals.

### The honest root: even the bot's own copy of the game is a redeal

![On a hosted table the bot searches a redealt copy and never touches the live engine.](img/13-honest-root.svg)

The host redeals the live position once per decision and hands the bot that copy
([`honestroot.go:30-52`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/searchseat/honestroot.go#L30-L52)); the search redeals again per simulation.
A refusal at either step plays the base policy's answer and is counted; it never
falls back to the real cards ([`seat.go:360-367`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/seat.go#L360-L367)).

### What the redeal does not model

- **Inference from opponents' play:** a pass with open mana changes nothing.
- **What my play reveals:** no seat forms a belief about my hand from my actions
  (**Added:** confirmed in code, see the [errata](14-search-lessons-and-direction.md#what-the-primer-got-wrong)).
- **dirac knows less:** it keeps the seat's hand and public zones, not the known-card
  tracker ([`doc.go:95-99`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/dirac/search/doc.go#L95-L99)).
- **The price:** on two seats at 1,600 simulations, knowing the opponent's list was
  worth +0.6 points and its hand +2.8 ([`az-loop.md:161`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/az-loop.md#L161));
  honesty cost 10.7 points at 25 simulations and 10.6 at 100 without a network
  ([`2026-09-28-spellbench-agent-design.md:1436-1438`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/design/2026-09-28-spellbench-agent-design.md#L1436-L1438)).

## 3. What "400 sims" means

400 simulations for one searched decision: 400 worlds, 400 walks down one shared tree,
at most 400 new nodes, then the most-visited option. No gorge bot defaults to 400; it
is the research pages' setting "where the time budget allows"
([`search.md:10`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/search.md#L10)).

The budget is simulations per searched decision; a decision the tree does not own
costs none. A host adds a 2-second deadline per searched decision
([`bot_policy.go:78-90`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/server/host/bot_policy.go#L78-L90)); benches and training run without one, so
their answers depend only on the seeds ([`search.go:205-217`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/search.go#L205-L217)).

<details>
<summary>Full numbers: where the budget is set, 9 rows</summary>

| Where | Simulations | Source |
|---|---|---|
| Any az seat's default | 100 | [`options.go:110-113,447-452`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/options.go#L110-L113) |
| `az-redeal`, the hosted search bot | 100, stops once the leader cannot be caught | [`azredeal.go:77-92`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azredeal/azredeal.go#L77-L92) |
| `az-closed-maxn`, the Commander pod bot | 64 | [`closedmaxn.go:23-31`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azredeal/closedmaxn.go#L23-L31) |
| dirac's search default | 100, with opponents in the tree | [`options.go:327-332`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/dirac/search/options.go#L327-L332) |
| Per decision kind | any | [`seat.go:28-34`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/seat.go#L28-L34) |
| Cheap self-play searches | `CheapSims` | [`pcr.go:134-157`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/pcr.go#L134-L157) |
| Searches once a game looks decided | `DecidedSims` | [`seat.go:101-118`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/seat.go#L101-L118) |
| Mulligan, closed bots | 32 deals per candidate, played to turn 10 | [`azredeal.go:175-190`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azredeal/azredeal.go#L175-L190) |
| Research recommendation | 400 or more | [`search.md:10`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/search.md#L10) |

</details>

<details>
<summary>Full numbers: what one simulation does, 6 rows</summary>

| Step | What happens | Cost | Where |
|---|---|---|---|
| 1 Fork | Copy the root position into a private engine. | gorge: one clone into recycled arrays; dirac: one memory copy | [`redeal.go:146-171`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/redeal.go#L146-L171) |
| 2 Redeal | Deal this simulation's world; re-seed future randomness. | about the clone's cost again | [`2026-09-28-spellbench-agent-design.md:1445-1447`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/design/2026-09-28-spellbench-agent-design.md#L1445-L1447) |
| 3 Walk | PUCT at each tree node; the base policy answers everything between. | every edge from the root replayed, plus the base policy's moves | [`env.go:459-608`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/env.go#L459-L608) |
| 4 Expand | The first edge not in the tree gets a node. | one node | [`tree.go:580-596`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/tree.go#L580-L596) |
| 5 Evaluate | One value for the leaf, from a formula or a network. | one evaluation; network priors add calls (2.82 per simulation on dirac) | [`net-width.md:176`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/net-width.md#L176) |
| 6 Back up | Add the value to every edge on the path. | a few additions per level | [`tree.go:614-665`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/tree.go#L614-L665) |

</details>

gorge's search never rolls a world back: every simulation starts from a fresh copy,
and a failed world is discarded and counted ([`tree.go:390-394`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/tree.go#L390-L394)).
**Added:** confirmed; nothing in the search undoes or restores. gaussian's undo
marks are the alternative ([Copy, undo or play it out](09-search-copy-undo-playout.md)).

### What that costs in time

<div class="stats cols3"><div class="stat"><span class="stat-q">At 25 simulations</span><span class="stat-v">989 µs</span><span class="stat-u">per simulation</span><span class="stat-c">gorge, two seats, wall time</span></div><div class="stat"><span class="stat-q">At 100 simulations</span><span class="stat-v">1,411 µs</span><span class="stat-u">per simulation</span><span class="stat-c">gorge, two seats, wall time</span></div><div class="stat"><span class="stat-q">At 1,000 simulations</span><span class="stat-v">1,736 µs</span><span class="stat-u">per simulation</span><span class="stat-c">gorge, two seats, wall time</span></div></div>

Cost per simulation grows with the budget, because a deeper tree means a longer
replay ([`bots.md:60-67`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/performance/bots.md#L60-L67)). dirac's rows are 44.6, 52.4 and
70.9 µs at the same budgets.

<details>
<summary>Full numbers: what a search costs, 9 rows</summary>

| Engine and setting | Sims | Per simulation | Per decision | Source |
|---|---:|---:|---:|---|
| gorge, two seats, heuristic leaf | 25 / 100 / 1,000 | 989 / 1,411 / 1,736 µs | 24.7 / 141 / 1,737 ms | [`bots.md:60-67`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/performance/bots.md#L60-L67) |
| dirac, two seats, heuristic leaf | 25 / 100 / 1,000 | 44.6 / 52.4 / 70.9 µs | 1.11 / 5.23 / 70.7 ms | [`bots.md:62-64`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/performance/bots.md#L62-L64) |
| dirac, two seats, network | 400 | about 135-175 µs (this page's arithmetic) | 54-70 ms | [`gnn.md:55-61`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/gnn.md#L55-L61) |
| gorge, four seats, closed max-n | 32 | about 1.7 ms | 54 mean, 86 p95 | [`closedmaxn.go:23-31`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azredeal/closedmaxn.go#L23-L31) |
| same | 64 | about 1.6 ms | 105 / 181 | same |
| same | 100 | about 1.8 ms | 183 / 279 | same |
| gorge, two seats, `az-redeal` (**Added:** corrected; it was listed as four seats) | 100 | | 247 / 465 | [`azredeal.go:51-52`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azredeal/azredeal.go#L51-L52) |
| gorge, four seats, `az-redeal`, a loaded machine | 100 | about 17.7 ms (core time) | 1.77 core-s | [`azredeal.go:52`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azredeal/azredeal.go#L52) |
| gorge, four seats, 400 sims | 400 | 1.8-2 ms (estimate) | 0.7-0.8 s (estimate; **Added:** measured higher, see the follow-on) | arithmetic over the rows above |

</details>

### How 400 simulations split across worlds

![A budget can walk many worlds once each, or a few worlds many times; gorge's default is one world per simulation.](img/13-worlds.svg)

With the default, 400 simulations walk 400 worlds once each through one tree. The pod
bot can deal fewer ([`gorged.go:536`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/server/gorged/gorged.go#L536)).

### Choosing the move: 400 visits over five options

The first simulation scores the search root itself; after that each simulation adds
one visit to one root option ([`tree.go:395-396`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/tree.go#L395-L396)). The move is the
most-visited option, ties to option 0 ([`tree.go:692-701`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/tree.go#L692-L701)).

<figure class="bars">
<div class="bar"><span>Pass</span><span class="t"><i style="--v:0.313"></i><b>47</b></span></div>
<div class="bar hi"><span>Cast creature</span><span class="t"><i style="--v:1.000"></i><b>150</b></span></div>
<div class="bar"><span>Remove blocker</span><span class="t"><i style="--v:0.753"></i><b>113</b></span></div>
<div class="bar"><span>Hold a trick</span><span class="t"><i style="--v:0.213"></i><b>32</b></span></div>
<div class="bar"><span>Activate</span><span class="t"><i style="--v:0.387"></i><b>58</b></span></div>
<figcaption>Toy: the best option, cast creature, takes the most of 400 visits, and every other option keeps some.</figcaption></figure>

Toy: five options with true win rates 0.50, 0.58, 0.54, 0.45 and 0.48, each score that
rate plus noise of up to ±0.3, PUCT with c = 1.5, uniform prior, first-play urgency 0.1,
as in [`tree.go:309-373`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/tree.go#L309-L373). Not a gorge decision.

<details>
<summary>Full numbers: toy root visits by budget, 4 rows</summary>

| Budget | Pass | Cast creature | Remove blocker | Hold a trick | Activate | Played | Early stop at |
|---:|---:|---:|---:|---:|---:|---|---:|
| 25 | 4 | 5 | 6 | 5 | 5 | remove blocker (wrong: noise decides) | none |
| 100 | 18 | 22 | 28 | 14 | 18 | remove blocker (wrong) | 95 |
| 400 | 47 | 150 | 113 | 32 | 58 | cast creature | 373 |
| 1,600 | 125 | 1,065 | 198 | 88 | 124 | cast creature | 1,096 |

</details>

- **Self-play only:** on turns 1-4 the move is drawn by visits and the root prior gets
  noise ([`seat.go:35-40`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/seat.go#L35-L40)).
- **dirac options:** pick by Q, or a cautious lower bound on Q
  ([`options.go:196-201`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/dirac/search/options.go#L196-L201)); research adopted c = 0.5 with that bound.
- **Early stop:** the hosted bot stops once the leader's lead exceeds the simulations
  left ([`earlystop.go:3-30`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/earlystop.go#L3-L30)).
- **Deadline:** checked between simulations; if it fires, the base policy's answer is
  played ([`search.go:360-371`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/search.go#L360-L371)).

## 4. Is the search efficient? The bookkeeping is; the engine work is not

Almost all of a simulation is the rules engine replaying the same line from the root
and extending it by one step.

| Efficient | Not efficient |
|---|---|
| dirac's tree: arrays sized once, no pointers, no allocation ([`search.go:370-393`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/dirac/search/search.go#L370-L393)) | replay from the root every simulation: 82% of dirac's tree edges are replays ([`net-width.md:175`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/net-width.md#L175)) |
| batched leaves with virtual loss, off by default ([`batch.go:5-27`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/dirac/search/batch.go#L5-L27)) | the node cache cannot help a fresh world per simulation ([`gnn.md:51`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/gnn.md#L51)) |
| lazy priors: exact, 10.5% less time ([`gnn.md:119`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/gnn.md#L119)) | cost per simulation grows with the budget ([`bots.md:62-67`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/performance/bots.md#L62-L67)) |
| one network call gives a node's prior and value ([`env.go:267-290`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/env.go#L267-L290)) | wide decisions: cutting to six can drop a strong play ([`options.go:206-211`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/options.go#L206-L211)) |
| recycled memory and early stop ([`redeal.go:146-151`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/redeal.go#L146-L151)) | gorge forks are copies: a clone, then the event log on first write ([`2026-09-27-alphazero-mcts-design.md:157-162`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/design/2026-09-27-alphazero-mcts-design.md#L157-L162)) |

gorge's own tree is pointer-based and grows by allocation
([`tree.go:247-255`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/tree.go#L247-L255)). Four-seat steps are dear: about 1.0 M instructions
per dirac transition (measured at `2872018f7b`), two-thirds of a priority decision spent listing options
([`2026-11-28-edh4-instruction-profile.md:35-41`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/design/2026-11-28-edh4-instruction-profile.md#L35-L41)).

### Where a dirac simulation's time goes

<figure class="bars">
<div class="bar hi"><span>Engine stepping</span><span class="t"><i style="--v:1.000"></i><b>41%</b></span></div>
<div class="bar"><span>Network priors</span><span class="t"><i style="--v:0.659"></i><b>27%</b></span></div>
<div class="bar"><span>Base policy</span><span class="t"><i style="--v:0.390"></i><b>16%</b></span></div>
<div class="bar"><span>New world</span><span class="t"><i style="--v:0.098"></i><b>4%</b></span></div>
<div class="bar"><span>Leaf value</span><span class="t"><i style="--v:0.073"></i><b>3%</b></span></div>
<div class="bar"><span>Other</span><span class="t"><i style="--v:0.220"></i><b>9%</b></span></div>
<figcaption>Stepping the engine is the largest share of a dirac simulation's CPU; the network's priors come second (two seats, 200 sims).</figcaption></figure>

CPU profile from [`gnn.md:87`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/gnn.md#L87); "Other" is the remainder
(**Added:** the source lists no "other"; 41 + 27 + 16 + 4 + 3 = 91).

## 5. How deep 400 simulations reach

Each simulation adds at most one node, so a 400-simulation tree has at most 401 nodes
([`tree.go:390-392`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/tree.go#L390-L392); dirac sizes its node array to the budget plus two,
[`search.go:382`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/dirac/search/search.go#L382)). Spread over four to six options per node, that is
only a few levels.

<figure class="bars">
<div class="bar"><span>depth 1</span><span class="t"><i style="--v:0.026"></i><b>4</b></span></div>
<div class="bar"><span>depth 2</span><span class="t"><i style="--v:0.103"></i><b>16</b></span></div>
<div class="bar"><span>depth 3</span><span class="t"><i style="--v:0.340"></i><b>53</b></span></div>
<div class="bar"><span>depth 4</span><span class="t"><i style="--v:0.769"></i><b>120</b></span></div>
<div class="bar hi"><span>depth 5</span><span class="t"><i style="--v:1.000"></i><b>156</b></span></div>
<div class="bar"><span>depth 6</span><span class="t"><i style="--v:0.327"></i><b>51</b></span></div>
<figcaption>Toy: 400 simulations over four options per node reach only six levels, and most nodes sit at depths 4 and 5.</figcaption></figure>

Toy: every node has the same options and a uniform prior; each child's true value
moves up to ±0.15 from its parent's and each score adds noise up to ±0.15; PUCT
c = 1.5. It shows the shape, not a measurement: the mean simulation stops 4.4 levels
down.

<details>
<summary>Full numbers: toy depth by options and budget, 9 rows</summary>

| Options per node | Simulations | Mean depth | Deepest | Principal line |
|---:|---:|---:|---:|---:|
| 3 | 100 | 3.6 | 5 | 4 |
| 3 | 400 | 5.4 | 8 | 7 |
| 3 | 1,600 | 7.7 | 11 | 9 |
| 4 | 100 | 3.2 | 5 | 3 |
| 4 | 400 | 4.4 | 6 | 5 |
| 4 | 1,600 | 6.1 | 8 | 7 |
| 6 | 100 | 2.8 | 4 | 3 |
| 6 | 400 | 3.9 | 6 | 4 |
| 6 | 1,600 | 5.0 | 7 | 6 |

</details>

**Added, measured:** at four seats with opponents in the tree, gorge's mean leaf sits
about four tree edges below the root at 400 simulations, but most of a turn later in
game time, because the base policy plays dozens of decisions between edges. Numbers
and method are in the [follow-on](14-search-lessons-and-direction.md#measured-at-four-seats).

A tree edge is one searched decision; between two edges the base policy may make many
moves. gorge keeps three depth clocks apart: engine decisions, tree edges and turn
boundaries ([`options.go:509-515`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/options.go#L509-L515)).

- **Cut:** each simulation stops at the node it adds ([`tree.go:384-399`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/tree.go#L384-L399)).
- **Game over** scores 1, 0 or 0.5; a stuck world is a draw ([`env.go:923-940`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/env.go#L923-L940)).
- **Step cap:** 1,000 base-policy moves per simulation ([`options.go:122-124`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/options.go#L122-L124));
  dirac caps a path at 256 edges ([`search.go:17`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/dirac/search/search.go#L17)).
- **Leaf without a network:** life + 2 × hand size + permanents (land 3, other 10,
  creature 10 + 2 × (power + toughness)), minus the strongest living opponent's score,
  squashed by 1 / (1 + e^(−x/20)) ([`env.go:1002-1042`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/env.go#L1002-L1042),
  [`env.go:1147-1184`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/env.go#L1147-L1184)).
- **Discount:** shrink deep values toward 0.5; off by default ([`options.go:245-251`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/options.go#L245-L251)).

## 6. Between your decisions, the base policy plays

Only searchable nodes enter the tree. The default kinds are priority, attackers,
blockers and a single target ([`options.go:48-51`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/options.go#L48-L51)); a fuller set adds
modes, "may" triggers, small choices and multi-target picks
([`options.go:16-32`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/options.go#L16-L32)). The base policy's own answer must be a candidate,
and candidates are capped at six ([`options.go:119-121`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/options.go#L119-L121)).

![Between two tree edges the base policy answers every decision the tree does not own.](img/13-walk.svg)

Everything else (ordering triggers, paying mana, a window where only "pass" is legal)
is answered inside the walk by the base policy, from random streams seeded the same in
every simulation ([`env.go:214-219`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/env.go#L214-L219)).

### After the real move, the tree is thrown away

![Every search starts from a fresh root; no tree statistics carry over to the next decision.](img/13-no-reuse.svg)

Every search builds a fresh root node ([`tree.go:400-404`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/tree.go#L400-L404)). Tree reuse was
left out on purpose ([`2026-09-27-alphazero-mcts-design.md:151-153`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/design/2026-09-27-alphazero-mcts-design.md#L151-L153)); only
memory is carried ([`seat.go:178-188`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/seat.go#L178-L188)). dirac has two opt-in exceptions,
Replan and Reuse ([`instkeys.go:28-43`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/dirac/search/instkeys.go#L28-L43)).

## 7. Rollouts: play the game out instead of estimating it

![gorge scores a leaf once with its value function and never plays it out.](img/13-rollout.svg)

gorge's tree search scores each leaf once and never plays it out
([`tree.go:1-8`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/tree.go#L1-L8)). The design's reason: "search whose rollouts are the
baseline is capped at the baseline" ([`2026-09-27-alphazero-mcts-design.md:36`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/design/2026-09-27-alphazero-mcts-design.md#L36)).

| Who rolls out | How | Cost per decision | Where |
|---|---|---|---|
| The search teacher, a PIMC search | 8 worlds; up to 6 candidates played to the end of the turn by the base policy | 664 ms mean, 2.2 s p95 | [`searchseat.go:185-196`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/searchseat/searchseat.go#L185-L196) |
| sb-search | 16 redealt worlds (4 hosted), top 3 candidates, a turn horizon | 219 ms mean | [`sbsearch.go:1-41`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/spellbench/sbsearch/sbsearch.go#L1-L41) |
| Mulligan search, closed bots | 32 deals per candidate, played to turn 10 | about 400 ms per ask | [`azredeal.go:175-190`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azredeal/azredeal.go#L175-L190) |
| `dirac.Rollout` | fork and play with any picker until over or capped | no allocation | [`driver.go:42-115`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/dirac/driver.go#L42-L115) |

One rollout is one random future, so its score is noisy; gorge pairs candidates on the
same worlds and seeds ("common random numbers",
[`rollout.go:312-313`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/searchprobe/rollout.go#L312-L313)). Measured against the plain bot, the tree
search won 70.5% at 100 simulations; the search teacher scored 53.7% against a 50.4%
control in a different test ([`search.md:20-22`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/search.md#L20-L22)).

## Limiting the search tree

![Every way to limit the tree either spends the budget better or shrinks what it must cover.](img/13-strategies.svg)

Every strategy either spends the budget better or shrinks what it must cover.

- **Budget cap:** stop after N simulations, which caps nodes at N
  ([`options.go:110-124`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/options.go#L110-L124)).
- **Prior steering:** PUCT tries first what the prior likes ([`tree.go:41-45`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/tree.go#L41-L45)).
- **Candidate cut and searched kinds:** a few kinds, at most six candidates; whole
  attack and block declarations as candidates ([`options.go:206-225`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/options.go#L206-L225)).
- **Progressive widening:** add candidates as visits grow. Not found in gorge: the
  top-six cut is fixed.
- **Depth cut plus leaf value:** score the new node; an optional discount, which the
  human-agreement benchmark ran at 0.99 per decision ([`search.md:39`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/search.md#L39)).
- **Reuse:** gorge left tree reuse out; it has no transposition table, which across
  worlds would leak ([`net-width.md:93`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/net-width.md#L93)).
- **Playout-cap randomisation:** in self-play most searches are cheap and unrecorded; a
  training-cost tool, not a strength tool ([`pcr.go:10-33`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/pcr.go#L10-L33)).
- **Hidden-information handling:** PIMC or IS-MCTS over redealt worlds (section 2).

Poker programs solve hidden information with counterfactual regret minimisation. It
does not fit Commander: the hidden state is far too big to enumerate, the two-player
guarantee fails at four, the action space is wide and uneven, and a game runs to
hundreds of decisions. What carries over is the leak lesson: the evaluator reads only a
view masked to what the seat may see ([`search.go:153-155`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/search.go#L153-L155)).

### Pitfalls

- **Strategy fusion:** PIMC credits plans that need to see the cards (section 2).
- **Leaks:** a search that sees hidden cards plays differently ([`search.md:64`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/search.md#L64)).
- **Too few worlds:** one world makes the tree confident about cards nobody has seen.
- **Four players with one number:** a scalar turns the opponents into one team.
- **Weak leaf scores:** with a heuristic leaf, agreement with strong players stayed flat
  from 100 to 10,000 simulations; with a trained leaf win rate grew
  ([`search.md:56-68`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/search.md#L56-L68)). gaussian's design for the
  leaf, as signals over a belief, is [page 25](25-belief-signals-mixing.md).
- **Noise:** 400 simulations over five options is about 80 each if spread evenly, and
  PUCT does not spread them evenly.
- **A search against a bot:** with the base policy playing opponents, the search finds a
  best reply to that bot ([`2026-09-28-spellbench-agent-design.md:1421-1423`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/design/2026-09-28-spellbench-agent-design.md#L1421-L1423)).
- **The deadline breaks repeatability:** how many simulations finish under load is not
  reproducible ([`search.go:205-217`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/search.go#L205-L217)).

### What large projects did

| Project | What kept search affordable | gorge |
|---|---|---|
| AlphaGo (2016) | policy network steers, value network plus fast rollouts at leaves | prior and value from a network; no rollouts |
| AlphaZero (2017) | one network for prior and value, PUCT, no rollouts, root noise | the same shape ([`tree.go:1-13`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/tree.go#L1-L13)) |
| KataGo (2019) | playout-cap randomisation, forced playouts, extra training targets | the first two ([`options.go:359-377`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/options.go#L359-L377)) |
| MuZero (2019) | learns its own model of the rules and searches inside it | not this: the real rules engine is the model |
| Poker programs (2017-2020) | regret minimisation over abstracted games | not transferable to four-seat Magic |

## 8. Open questions, and their answers

The primer ended with eleven questions. **Added:** the
[follow-on](14-search-lessons-and-direction.md#the-open-questions-answered) answers each
from gorge's code, history and a four-seat measurement, or designs the experiment.

<!-- main-table -->

| # | Question | Short answer |
|---|---|---|
| 1 | How deep does a 400-simulation Commander search go? | about 4 tree edges, most of a turn in game time (measured) |
| 2 | Does max-n beat paranoid at four seats? | never measured; an experiment is designed |
| 3 | Are opponents in the tree worth their cost? | never A/B tested; cost and depth measured |
| 4 | Fresh world per simulation or a few fixed worlds? | no network: no difference; with one: mixed |
| 5 | What does honesty cost in Commander? | unknown at four seats; 10.7 points at two |
| 6 | Base policy, tree node or the same search for opponents? | a design choice; evidence favours nodes |
| 7 | Is replay the cost to attack? | yes: most engine steps are replays |
| 8 | Which decision kinds matter? | priority first; measured at two seats only |
| 9 | Does inferring hands from play pay? | at most +2.8 at two seats; parked in gorge |
| 10 | Where does a per-seat value target come from? | the game result per seat; data volume unknown |
| 11 | What budget fits a 2-second cap at four seats? | 64 to 100 on gorge; far more on a cheap engine |

## Sources

<details>
<summary>Full numbers: code and document locations, 14 rows</summary>

| Topic | Location, gorge at `28d54c578e` |
|---|---|
| Tree loop, selection, backup, move | [`tree.go:309-373`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/tree.go#L309-L373), [`tree.go:400-467`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/tree.go#L400-L467), [`tree.go:614-665`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/tree.go#L614-L665), [`tree.go:692-719`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/tree.go#L692-L719) |
| Knobs and counters | [`options.go:104-394`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/options.go#L104-L394), [`options.go:456-596`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/options.go#L456-L596) |
| Entry point, deadline, seeds, max-n | [`search.go:196-399`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/search.go#L196-L399), [`search.go:405-439`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/search.go#L405-L439) |
| Walk, base policy, opponent nodes, leaf | [`env.go:459-608`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/env.go#L459-L608), [`env.go:619-680`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/env.go#L619-L680), [`env.go:864-1067`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/env.go#L864-L1067) |
| Worlds | [`redeal.go:12-200`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/redeal.go#L12-L200), [`cachedworlds.go:7-78`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/cachedworlds.go#L7-L78), [`nodecache.go:3-200`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/nodecache.go#L3-L200) |
| Seat: budget, playout caps, early stop | [`seat.go:23-119`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/seat.go#L23-L119), [`pcr.go:10-157`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/pcr.go#L10-L157), [`earlystop.go:1-49`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/earlystop.go#L1-L49) |
| Hosted bots | [`azredeal.go:44-190`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azredeal/azredeal.go#L44-L190), [`closedmaxn.go:14-137`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azredeal/closedmaxn.go#L14-L137) |
| Honest root and its seed | [`honestroot.go:30-66`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/searchseat/honestroot.go#L30-L66), [`env.go:33-58`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/env.go#L33-L58) |
| Redealer, sampler, flat rollouts | [`redeal.go:18-213`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/searchprobe/redeal.go#L18-L213), [`rollout.go:214-368`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/searchprobe/rollout.go#L214-L368) |
| Search teacher and sb-search | [`search.go:33-63`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/search/search.go#L33-L63), [`sbsearch.go:1-41`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/spellbench/sbsearch/sbsearch.go#L1-L41) |
| dirac port | [`doc.go:1-123`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/dirac/search/doc.go#L1-L123), [`options.go:62-332`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/dirac/search/options.go#L62-L332), [`batch.go:5-328`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/dirac/search/batch.go#L5-L328) |
| dirac rollout; value vector | [`driver.go:42-115`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/dirac/driver.go#L42-L115), [`valuevec.go:8-60`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/dirac/neteval/valuevec.go#L8-L60) |
| Host deadline and flags | [`bot_policy.go:78-90`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/server/host/bot_policy.go#L78-L90), [`gorged.go:535-536`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/server/gorged/gorged.go#L535-L536) |
| Design and measurements | [`2026-09-27-alphazero-mcts-design.md`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/design/2026-09-27-alphazero-mcts-design.md), [`2026-09-28-spellbench-agent-design.md:1388-1459`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/design/2026-09-28-spellbench-agent-design.md#L1388-L1459), [`bots.md:30-93`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/performance/bots.md#L30-L93), [`search.md`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/search.md), [`gnn.md:43-129`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/research/gnn.md#L43-L129) |

</details>

Next: [What gorge's search taught us, and where gx-search goes](14-search-lessons-and-direction.md).
Before it: [Copy, undo or play it out](09-search-copy-undo-playout.md), what one step
of a search costs each way in gaussian.
