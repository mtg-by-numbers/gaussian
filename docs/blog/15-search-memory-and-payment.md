# What a search remembers, and how it pays

*Building a bot · part 4 of 13*


A game tree search spends its budget learning which moves are good. This article asks
three questions about where that learning leaks: should the search recognise a position
it already reached by another order of moves, should it choose how a spell is paid, and
should it tell apart two actions that only look alike?

> **The short version**
>
> - Rollouts almost never meet a position twice: about 3% of the time once copies are
>   discounted, and checking costs more than the decision it might save.
> - So the position cache is an experiment with a stop rule, not a feature: it is built
>   only if it wins games at an equal budget.
> - A held-world search used to replay the same deal and count it as new evidence; it now
>   moves to fresh deals.
> - Two creatures from the same card can differ (one has a counter); edge keys now tell
>   them apart.
> - How a spell is paid can be a search choice: at most three plans, deduplicated by what
>   they leave untapped.

*Previously in this series: [What gorge's search taught us](14-search-lessons-and-direction.md), the primer's open questions answered and where gx-search goes.*

<div class="stats"><a class="stat" href="#what-the-revisit-measurement-shows"><span class="stat-q">Rollout positions met again</span><span class="stat-v">3.1%</span><span class="stat-u">new actions only, 32 decisions deep</span><span class="stat-c">measured at c02cc6e23</span></a><a class="stat" href="#what-the-revisit-measurement-shows"><span class="stat-q">One full-state fingerprint</span><span class="stat-v">76-135k</span><span class="stat-u">instructions, 2.4x to 4.2x a decision</span><span class="stat-c">measured at c02cc6e23</span></a><a class="stat" href="#a-harness-cost-removed"><span class="stat-q">Rollout decision, 32 deep</span><span class="stat-v">-16%</span><span class="stat-u">instructions, a zeroed buffer removed</span><span class="stat-c">measured for 83b47a8904</span></a><a class="stat" href="#the-search-loop-on-main"><span class="stat-q">One tree simulation</span><span class="stat-v">~1 M</span><span class="stat-u">instructions, four seats</span><span class="stat-c">from the bench rows at b710c099d8</span></a></div>

## The search loop on main

`gx-search` is gaussian's tree search. Each **simulation** is one trip through the tree:
it deals a fresh guess at the hidden cards (a **world**), walks down the tree to a point
it has not tried, scores that position once, and carries the score back to the top.

<figure class="strip"><ol>
<li><b>Fork a world</b><span>redeal hidden cards, reseed chance</span></li>
<li><b>Descend the tree</b><span>PUCT per acting seat</span></li>
<li><b>Walk</b><span>base policy to the next searched point</span></li>
<li class="hi"><b>New node</b><span>score the leaf once; the cache would look here</span></li>
<li><b>Back up</b><span>the value vector to the root</span></li>
</ol><figcaption>Each simulation forks a fresh world, descends, walks to one new node and backs up its value; mana is never searched.</figcaption></figure>

Four design choices matter for this article:

- **An edge is an action as its actor sees it**, not a position in a list, so one edge
  means the same action in every dealt world. A whole attack or block is one edge.
- **Between tree points, a base policy plays.** The **base policy** is the fast,
  rule-of-thumb bot that answers every decision the tree does not own.
- **Mana is not searched.** The engine's automatic payment pays every spell by one rule.
- **The tree is a pure tree.** Two move orders that reach the same position are two
  separate nodes, each learning on its own.

One simulation costs about a million instructions on the four-seat Commander test games,
so a searched decision at 100 simulations is about 0.1 billion.

<details>
<summary>Engineering notes: the search loop on main</summary>

Code links are pinned to gaussian commit [`b710c099d8`](https://github.com/mtg-by-numbers/gaussian/tree/b710c099d80b71d46ab21aecee1adb5826e2f397);
gorge links to gorge commit [`28d54c578e`](https://github.com/adams-shaun/gorge/tree/28d54c578e2addac839f9cc5b159087290a9160e).
Every number names the commit it was measured at.

- Each simulation builds a fresh world: a fork of the root with every card the searching
  seat cannot see redealt and the chance generator reseeded
  ([`determinise.rs:8-22`](https://github.com/mtg-by-numbers/gaussian/blob/b710c099d80b71d46ab21aecee1adb5826e2f397/crates/gx-search/src/determinise.rs#L8-L22),
  [`sim.rs:175-177`](https://github.com/mtg-by-numbers/gaussian/blob/b710c099d80b71d46ab21aecee1adb5826e2f397/crates/gx-search/src/sim.rs#L175-L177)).
- The tree's edges are keyed by what an action is as its actor sees it, never by a list
  index ([`key.rs:1-33`](https://github.com/mtg-by-numbers/gaussian/blob/b710c099d80b71d46ab21aecee1adb5826e2f397/crates/gx-search/src/tree/key.rs#L1-L33)).
  A whole attack or block declaration is one edge
  ([`macros.rs:1-20`](https://github.com/mtg-by-numbers/gaussian/blob/b710c099d80b71d46ab21aecee1adb5826e2f397/crates/gx-search/src/tree/macros.rs#L1-L20)).
- Mana is not searched: a priority mana ability is never a candidate, and the game's
  automatic payment pays every cast by one rule
  ([`tree.rs:28-33`](https://github.com/mtg-by-numbers/gaussian/blob/b710c099d80b71d46ab21aecee1adb5826e2f397/crates/gx-search/src/tree.rs#L28-L33),
  [`autopay.rs:14-41`](https://github.com/mtg-by-numbers/gaussian/blob/b710c099d80b71d46ab21aecee1adb5826e2f397/crates/gx-core/src/control/cast/autopay.rs#L14-L41)).
- The tree is a pure tree: two orders that reach one position are two nodes
  ([`tree.rs:43-46`](https://github.com/mtg-by-numbers/gaussian/blob/b710c099d80b71d46ab21aecee1adb5826e2f397/crates/gx-search/src/tree.rs#L43-L46)).
- A 100-simulation searched decision cost about 0.10 G instructions on the four-seat
  Commander roots when the note was written, so one simulation was about 1 M; the bench's
  four-seat 100-simulation tree row now reads <!-- pin search_tree_cmdr_s100@4 now G3 -->0.045<!-- /pin --> G a decision and
  <!-- pin search_tree_cmdr_s100@4 now M2/100 -->0.45<!-- /pin --> M a simulation (the newest baseline)
  ([`run.py:97-99`](https://github.com/mtg-by-numbers/gaussian/blob/b710c099d80b71d46ab21aecee1adb5826e2f397/tools/bench/run.py#L97-L99)).

</details>

## What the revisit measurement shows

Before building a memory for repeated positions, we counted how often positions repeat.
A report-only test stamped every decision of the bench's rollouts with the engine's
**fingerprint**, a hash of the whole game state (the same one loop detection uses), and
counted matches: 33 starting positions of a fixed four-seat Commander game, 16 rollouts
from each. (A **rollout** is the stretch of game the base policy plays out after a
search's first move.)

![Within one rollout no position repeats; across rollouts the 80% as-run rate is copies, and new actions repeat 1 to 3% of the time. A fingerprint costs 2.4 to 4.2 times a rollout decision (measured at c02cc6e23).](img/15-revisit.svg)

The first number looked exciting and was wrong:

- **Within one rollout, nothing repeats.** Not once in about 22,000 lookups.
- **The 80% "as run" rate is the bench, not the search.** A start with fewer than 16
  legal actions cycles back through them in the same fixed world, under base policies
  that ignore their seed, so those rollouts are exact copies.
- **Counting only new actions, positions repeat 1 to 3% of the time.**
- **Checking is dear.** One fingerprint costs 2.4x to 4.2x a whole rollout decision,
  about as much as forking the game (measured at c02cc6e23).

What the test cannot say is just as important. These were fixed-policy rollout
positions, not the tree nodes of a search that concentrates on its best lines. The key
held every hidden card, so two differently dealt worlds could never match. And it says
nothing about the payoff, which is sharing statistics, so seeing deeper at the same
budget. Only a game experiment measures that.

<details>
<summary>Engineering notes: the revisit test</summary>

The test is [`revisit_rate.rs`](https://github.com/mtg-by-numbers/gaussian/blob/b710c099d80b71d46ab21aecee1adb5826e2f397/crates/gx-bench/tests/revisit_rate.rs);
the fingerprint is the engine's loop-detection hash, hidden cards included
([`loops.rs:133-177`](https://github.com/mtg-by-numbers/gaussian/blob/b710c099d80b71d46ab21aecee1adb5826e2f397/crates/gx-core/src/control/loops.rs#L133-L177)).
It keyed every decision of the bench's search-sim rollouts: 33 roots of the fixed
four-seat Commander game, 16 rollouts each.

- Within one rollout nothing repeats (0 of 4,752 lookups 8 deep, 0 of 17,320 at 32).
- A root with fewer than 16 actions replays action `j mod n`, from the same root, in the
  same fixed world, under base policies that ignore their seed, so those rollouts are
  copies. Counting only new actions leaves 1 to 3%.
- The fingerprint is dear (measured at c02cc6e23): 76 k to 135 k instructions, 2.4x to
  4.2x a 32.3 k rollout decision, about the cost of the whole fork.
- It does not price an incremental hash.

</details>

<details>
<summary>Full numbers: revisit rates and costs, 7 rows</summary>

| Measure | 8 deep | 32 deep |
|---|---:|---:|
| Repeats within one rollout | 0 / 4,752 | 0 / 17,320 |
| Per root, as run | 80.11% | 80.48% |
| Global, as run | 80.11% | 80.57% |
| Per root, new actions only | 0.94% (9 / 954) | 2.62% (91 / 3,472) |
| Global, new actions only | 0.94% | 3.08% (107 / 3,472) |
| Distinct positions | 945 | 3,365 |
| Chance generator left out of the key | same rates (no shuffle in the window) | same |

Cost, Callgrind without cache simulation, differenced: one fingerprint 76 k to 135 k
instructions; one rollout decision 32.3 k; a fork child and its first answer 128 k. All
measured at `c02cc6e23`.

</details>

## A harness cost removed

Measuring the fingerprint turned up an unrelated cost. The Commander search benchmark
wiped a 4 KB list buffer clean on every rollout decision, then used only its first few
entries. Wiping it once instead made a rollout decision about 16% cheaper on the bench.
The engine did not change; the bench stopped charging its own housekeeping to the engine.

![A rollout decision 32 deep fell from 21,935 instructions (measured at a8fd8ba95) to 18,450 (measured at 83b47a8904), 16% less, once the harness stopped zeroing a 4 KB buffer every decision.](img/15-harness-cost.svg)

<details>
<summary>Engineering notes: the harness fix</summary>

The Commander search-sim rows zeroed a 4 KB legal-list buffer on every rollout decision
and filled only its first entries; the harness now zeroes one buffer once
([#1989](https://github.com/mtg-by-numbers/gaussian/pull/1989)). A rollout decision
32 deep was 21,935 instructions before (measured at a8fd8ba95) and 18,450 after
(measured at 83b47a8904): 3,485 fewer, 16%. These two numbers were drawn in the previous
version of this figure; the share is 3,485 / 21,935.

</details>

## The position cache: an experiment first

A **transposition** is one position reached by two different move orders: play A then B,
or B then A, and the board ends up the same. Today the tree learns that position twice,
once down each path. A **position cache** (a transposition table) would let both paths
share one node and pool what they learn.

![Today two orders reach the same position as two nodes; with the table, the second edge links to the shared node while each edge keeps its own visit count. The visit counts are illustrative.](img/15-cache.svg)

The revisit numbers say repeats are rare and checking is costly, so the cache is tried
as an experiment in the real search, switched off by default, before anything is built
for keeps. It looks up positions only at new tree nodes, where lookups are few: at most
one per simulation, plus one per hit.

- **One shared node, separate edge counts.** A linked edge reads the shared node's
  average at once, but exploration still uses the edge's own visits, so a popular shared
  child does not starve its other parents. With the table off, the search is
  bit-for-bit the same as main.
- **A key that ignores what the seat cannot see.** Each simulation deals fresh hidden
  cards, so a key that included them would never match. The experiment hides them before
  hashing. The key costs about a fifth to a quarter of a simulation, charged to the
  experiment.
- **A fair fight.** The table must win games at an equal instruction budget: if it makes
  a decision dearer, it gets fewer simulations.

The stop rule is set before the first game:

| After 100 seeds, 4 rotations | Then |
|---|---|
| head to head above 0.25, or beats the default bot by more, and a hit rate of at least 5% at 400 simulations | build: per-seat key, signed table, bench row |
| a hit rate under 2%, or no gain even at equal simulations | stop, keep the counters |
| anything between the two | 100 more seeds, once; decide on the pooled result |

If the experiment pays, the built version keys a position the way one seat sees it:
cards that seat can see count in full, hidden ones only as the seat sees them.

<details>
<summary>Engineering notes: the experiment and the build</summary>

<figure class="strip"><ol>
<li><b>A walk reaches a new point</b><span>the edge has no child; table off, main adds a node</span></li>
<li><b>Key the world</b><span>from the searching seat's view</span></li>
<li class="hi"><b>Look it up</b><span>found elsewhere: link the edge and keep descending; on this path: a cycle, score a leaf; not found: add and insert</span></li>
</ol><figcaption>At a new tree node the experiment keys the world and, when the table holds it, links the edge to the shared node.</figcaption></figure>

- **Shared node, per-edge counts.** Backup follows the simulation's own path. Off, the
  search is bit-identical to main.
- **The experiment's key** copies the world, hides what the searching seat cannot see,
  clears the chance generator and takes the fingerprint. Without the masking no two
  simulations could match, since each is a fresh deal. Its cost, about 20 to 25% of a
  simulation, is charged to the experiment, and it hashes the battlefield in order, so
  its hit rate is a lower bound.
- **Equal instructions.** Callgrind prices a searched decision with the table off and on;
  the on arm gets `S_on = S x Ir_off / Ir_on` simulations. Each matchup is also run at
  equal simulations, the bound a cheaper key could reach.
- **Measures:** hit rate, depth reached, how often the chosen move changes, and win share
  in paired four-seat games against the default bot and head to head
  ([`pair`](https://github.com/mtg-by-numbers/gaussian/blob/b710c099d80b71d46ab21aecee1adb5826e2f397/crates/gx-search/examples/pair/main.rs#L1-L36)).
- The figure's visit counts (12, 5, 17) are illustrative, not measured.

**The build, if the experiment pays.** A per-seat information-set key: a card the
searching seat sees counts in full, a hidden one only as the seat view shows it
([`seat_view.rs:85-92`](https://github.com/mtg-by-numbers/gaussian/blob/b710c099d80b71d46ab21aecee1adb5826e2f397/crates/gx-view/src/seat_view.rs#L85-L92));
the chance generator, timestamps and incarnations are left out; hands and the
battlefield are hashed without order, library, graveyard and stack by position. A
measurement brief then picks between two ways to compute it, and a 16-byte table entry
`{key, node, generation}` points into the existing node slab.

</details>

<details>
<summary>Full numbers: the two ways to keep the key, 6 rows</summary>

| | Periodic walk at a new node | Incremental hash in event apply |
|---|---|---|
| When it is paid | once per new node (one per simulation, plus hits) | on every event of every walk, and of every game unless switched off by a store flag |
| Estimated cost (not measured) | 50 k instructions with a word-wise mixer | 50 to 400 a event; about 15 k to 120 k a simulation |
| Survives the redeal | recomputed anyway | yes for the searching seat (its word leaves out what the redeal changes) |
| Undo and fork | nothing to restore | the words are journaled store bytes: undo restores them, a fork copies them |
| Store change | none | 32 bytes, one word per seat: the 64-byte store header has no free byte |
| Wins when | keys are needed only at new nodes | a later search keys at every walked decision |

</details>

## Duplicate simulations

A cheaper relative of the cache fixes a real waste. By default every simulation deals its
own world, so no two simulations are the same. But the search can also hold a small
fixed set of worlds and cycle through them, and the flat strategy (which tries each
candidate move in turn, without a tree) then hit a snag: once every pairing of candidate
and world had been played, it started over and replayed them. A replay of a fixed policy
in a fixed world is a copy, yet it was counted as fresh evidence.

![Three candidates and two held worlds: before, sims 7 to 12 replayed pairs already played; now they move on to worlds 3 and 4.](img/15-worlds.svg)

Now, once every pair has played, the next block of simulations moves on to the next set
of worlds: a fresh deal each time. Two other fixes were weighed and dropped: caching a
copy's result (a copy carries no information either way) and varying only the policy's
seed (it changes only how ties are broken).

<details>
<summary>Engineering notes: held-world rotation</summary>

With the default of one world per simulation, two simulations differ by their deal and
chance, since the base policies use their seed only to break ties
([`heuristic.rs:193-204`](https://github.com/mtg-by-numbers/gaussian/blob/b710c099d80b71d46ab21aecee1adb5826e2f397/crates/gx-policy/src/heuristic.rs#L193-L204)).
With `K` held worlds the flat strategy used to replay the pair (candidate, world) every
`lcm(n, K)` simulations, a copy counted as new evidence. It now rotates to the next `K`
worlds once every pair has played (`flat::world_for`), rather than cache a copy's result
(still a sample with no information) or vary only the policy seed (it changes only tie
draws).

Before: with `K = 2` and three candidates, six sims fill every pair and the seventh replays
(candidate a, world 1), a copy counted as new evidence. Now: once every pair has played, the
next sims move to the next `K` worlds. The figure's cells follow `flat::world_for`:
simulation `j` (from 0) plays candidate `j % n` in world `(j / lcm(n, K)) * K + j % K`.

</details>

## Edge keys for objects that look alike

The tree names an action by what it is, so that two copies of the same card in hand are
one choice, searched once. That is right in hand. On the battlefield it goes wrong: two
creatures from the same card, one tapped or carrying a counter, collapse into one edge,
and the second one's action is never searched.

![Today two same-card creatures, one with a counter, share one key and the second is never searched; the plan adds a public-state digest so they get two keys.](img/15-edge-keys.svg)

The fix, planned here and since built (on by default), folds a short digest of each object's public state (counters, tapped,
summoning sickness, attachments) into the key. Identical copies still merge, different
ones split, and every dealt world of a position gives the same digest, so an edge still
means one thing across worlds.

<details>
<summary>Engineering notes: the edge-key digest</summary>

Two codes with one key are one action, the first listed kept
([`key.rs:26-27`](https://github.com/mtg-by-numbers/gaussian/blob/b710c099d80b71d46ab21aecee1adb5826e2f397/crates/gx-search/src/tree/key.rs#L26-L27)).
That is right for two copies of a card in hand. On the battlefield it merges two
same-card creatures where one carries a counter, is tapped, is summoning sick or has an
attachment, and the other's action is never searched. The fix planned folds a 16-bit
digest of public state into the key's unused bits 8 to 23: identical copies still
merge, different ones split, and every world of a root gives the same digest.

| Two same-card creatures, one with a counter | Edge keys |
|---|---|
| today | one key `K`: the second creature's action is never searched |
| planned | `K + digest 1` and `K + digest 2`: a 16-bit public-state digest in bits 8 to 23 |

</details>

## Payment as a search option

Which lands you tap matters. Pay for a creature with your only blue source and the
counterspell in your hand is dead for the turn; pay with the creature that taps for mana
and it cannot attack. Today the engine pays every spell by one fixed rule, and the search
never questions it. The plan was to offer a few ways to pay as separate search edges; it is
now built as a setting that is off by default.

![Two basic lands and a mana creature pay a two-mana spell three ways, but the two plans that tap the creature leave the same position, so they are one edge. A plan is applied by tapping its sources first; the cast then finds the mana in the pool.](img/15-payment.svg)

- **A plan is a set of sources, never a tap order.** Tapping A then B is the same plan as
  B then A, and it is one edge, as a whole attack is.
- **Applied by tapping first.** The search taps the plan's sources while it holds
  priority, and the spell then finds the mana already in the pool. No engine change is
  needed.
- **Deduplicated by what is left.** Two plans that leave the same untapped, public board
  are one edge. Two identical basic lands give one choice; a land against a mana creature
  gives two.
- **Bounded.** The engine's own plan first, then at most two alternatives ranked by what
  they leave open, and only for the spell the base policy already chose to cast.

gorge, the earlier engine this project learnt from, built the same idea: up to three
plans whose leftovers differ, its planner's own first. Where it should matter: casting at
sorcery speed while holding an instant, paying with creatures, hands that need several
colours, and the second spell of a turn. A count comes first: if fewer than one cast in
ten has a real choice, the edge is not built.

<details>
<summary>Engineering notes: payment plans</summary>

<figure class="strip"><ol>
<li class="hi"><b>Cast X, with a plan</b><span>the engine's plan, plan 1 or plan 2: one macro edge each</span></li>
<li><b>Tap the plan's sources</b><span>at priority, mana abilities (CR 605.3a)</span></li>
<li><b>The cast's window</b><span>finds the pool pays; a shortfall is paid by the engine's rule</span></li>
<li><b>A surplus empties</b><span>at the end of the step (CR 500.4)</span></li>
</ol><figcaption>A payment plan is one edge: tap its sources first, and the cast's own payment finds the mana already in the pool.</figcaption></figure>

| Plans | Edges |
|---|---|
| tap A then B, or tap B then A | one: a plan is the set {A, B}, never a tap order |
| pay with basic land 1, or with basic land 2 | one: the same signature, one land tapped and one left |
| pay with a mana creature, or with a land | two: different signatures never transpose |

- **A plan is a set of sources, never a tap order**, with the ability chosen for a source
  that can make more than one colour. It is one macro edge, as a declaration is.
- **Applied by tapping first.** Mana abilities may be activated whenever their controller
  has priority (CR 605.3a), and the cast's window then finds the pool pays the total
  (CR 601.2g-h); a shortfall is paid by the engine's rule, a surplus empties at the end
  of the step (CR 500.4). No engine change, and it works in automatic-payment games.
- **Deduplicated by what is left.** A plan's key is a signature of the sources after
  paying: each source's card, yield, creature status and public state, with whether it is
  tapped, and no slot number. Two identical basic lands give one signature; a mana
  creature against a land, or a land with another ability, give two.
- **Bounded.** The engine's own plan first, then at most two alternatives ranked by what
  they leave (instant-speed cards still castable, other castable cards, untapped
  creatures, mana left), only for the cast the base policy chose. The node's cap of six
  candidates is unchanged.
- **With the cache:** plans that leave the same public state already share an edge; plans
  that differ leave different positions, so they never transpose into each other.
- The figure's board (two basic lands and a mana creature paying two generic mana) is an
  illustration of the signature rule, not a measured game.

gorge's `PaymentPlans` option offers up to three plans whose residuals differ, the
planner's own first
([`payment_plan_alts.go:8-27`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/payment_plan_alts.go#L8-L27),
[`options.go:170-176`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/options.go#L170-L176)).
The count: the share of cast decisions with two or more distinct signatures, gated at 10%
(with the engine's plan ranked below another in at least 3% of them) before the edge is
built, then a strength comparison at equal instructions as for the cache.

</details>

## Search settings and their gorge counterparts

Every behaviour above is a setting a run file can turn, and a setting for a feature that
is not built yet is refused rather than silently ignored, so an experiment can never
think it tested something it did not. Payment plans (one to three), the position-cache
experiment, edge digests and held worlds are all built and playable; the cache's size
and a few rollout options are reserved.

<details>
<summary>Engineering notes: how settings are read</summary>

Each behaviour below is a field of `gx-search`'s `Config`, set from a `[seat.search]`
table in a play-runner run file (`runs/README.md`, "Search settings"). A key for a feature
that is not built is read and refused with `file:line` unless it holds its default, so a
run never ignores a setting. `policy = "search"` selects the seat that plays the table.

Built, and playable at any value in range: `strategy`, `sims`, `worlds`, `max_steps`, `limit`,
`cpuct`, `max_n`, `opponent_nodes`, `opponent_limit`, `skip_pass`, `payment_plans` (1 to 3), `tt`, `edge_state` and
`[game] autopay`. Reserved, refused unless at the default: `tt_entries`, `dedupe_rollouts`,
`rollout_random`, and the rest listed in `runs/README.md`. A hosted search seat in the server takes
`tt`, `edge_state`, `opponent_nodes`, `opponent_limit` and `skip_pass`, and still refuses a
`payment_plans` above 1.

</details>

<details>
<summary>Full numbers: settings, defaults and gorge counterparts, 12 rows</summary>

| Run-file key | Default | What it does | gorge counterpart |
|---|---|---|---|
| `sims` | 100 | simulations per searched decision | `Sims` |
| `worlds` | 0 (one per simulation) | held worlds; the flat strategy never replays a (candidate, world) pair | `CachedWorlds` (PIMC over K fixed deals) |
| `max_steps` | 256 | decisions one walk may answer (`Config::walk_cap`) | `MaxSteps` |
| `limit` | 6 | candidates per searched point (`Config::candidates`) | `Limit` |
| `cpuct` | 1.25 | PUCT's exploration constant | `CPUCT` |
| `opponent_nodes` | true | opponents' searched points are tree nodes; `false` lets the base policy answer them | `OpponentNodes` |
| `opponent_limit` | 6 | candidates an opponent's node keeps; `1` is no node at all | none |
| `skip_pass` | false | a priority point outside a main phase with an empty stack where the base passes is played, not searched | `SkipPass` |
| `tt` (`tt_entries` reserved) | false, 4,096 | transposition table at tree nodes, the experiment's key | none; `NodeCache` stores engine states for a fixed world, a different cache |
| `payment_plans` | 1 (the engine's plan only) | up to three plans per cast as edges | `AutoPayment` with `PaymentPlans` |
| `edge_state` | on | public-state digest in edge keys | `NameKeys` (keys new objects by name) |
| `noise`, `temp` (reserved) | false, 0.0 | root noise and move temperature | `Noise`, `Temp`: generation only, not planned |

gorge's fields are at [`options.go:144-286`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/options.go#L144-L286).

</details>

## What it means, and what's next

The measuring changed the plan. A position cache sounded like an obvious win; the numbers
say repeats are rare and checking is costly, so it has to earn its place in games before
it is built properly. Two smaller leaks were real and are cheap to plug: replayed held
worlds and look-alike objects sharing an edge, both since fixed. Payment is the most
game-relevant of the three, and it starts with a count of how often a cast has a real
choice at all.

Work runs in five lanes: the cache experiment, the cache build (only if the experiment
pays), edge keys, payment, and held worlds. None of the open questions blocks the first
steps.

*Next in this series: [What makes the search fast](17-search-knobs.md), every setting that decides
how much work one searched decision does.*

<details>
<summary>Engineering notes: the plan, 5 rows</summary>

| Lane | Briefs, in order | Starts after |
|---|---|---|
| Position-cache experiment | X1a table at tree nodes (off by default), then X1b calibration and X1c strength runs | nothing |
| Position-cache build | B0 measure, B1 key, B2 table, B3 bench row | X1c, and only if it pays |
| Edge keys | K1 edge-key digest | X1a |
| Payment | P0 count plans; P1 payment edge (off by default), P2 strength, P3 window pay | P1 waits on K1 and P0 |
| Held worlds | D1 held-world rotation | nothing |

Open decisions, none blocking the first seven briefs: the allocation sign-off for a
table inside the search's node scope (B2); a 32-byte store change, only if the
incremental hash wins (B1); a report-only bench row with the table on (B3); a cache that
outlives one decision; whether paying through the window for convoke and improvise needs
a per-seat automatic-payment bit or the walk's own answer (P3); and when either option
turns on by default.

</details>
