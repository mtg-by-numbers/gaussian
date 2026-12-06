*Building a bot, part 9 of 14*

# Held worlds: a simulation that starts where its world left off

Our tree search spends more than half its time doing work it has already done. Every simulation
guesses the hidden cards afresh and then replays its whole path from the top of the tree, so the
moves an earlier simulation already played get played again. This page is about letting a
simulation pick up where its world left off, and about the one question that decides whether
that is safe: does it change how the bot plays?

> **The short version**
>
> - Replaying known paths is 58% of the search seat's work at 100 simulations (measured at `81a3d865b`).
> - Three new search keys fix it together: hold a few worlds, seed each world's random draws once, and resume from a saved point.
> - Holding a few worlds changes how the seat plays. Resuming inside them changes nothing at all: every game is identical, decision by decision.
> - Resume cuts the seat's instructions by up to 47% (measured at `3fc761daa`).
> - A seat with four held worlds played as well as the default on fresh seeds, but no default has changed: that call is the owner's.

![Measured at 81a3d865b, replaying known paths is 58% of a search seat's instructions. Today a simulation deals a fresh world and replays about 3.5 known edges before it plays a new one; in a held world with resume it restores the deepest point its world reached and plays on.](img/28-replay.svg)

<div class="stats"><a class="stat" href="#4-what-it-costs"><span class="stat-q">The search seat, 100 simulations, 4 held worlds</span><span class="stat-v">&minus;46.8%</span><span class="stat-u">174.6 M to 92.9 M instructions a searched decision, resume off to on</span><span class="stat-c">Callgrind, the same 16 games, measured at 3fc761daa</span></a><a class="stat" href="#why-it-is-exact"><span class="stat-q">Games resume changed</span><span class="stat-v">0</span><span class="stat-u">of 32 at each of 4, 8 and 16 held worlds, and of 1,200 at 8</span><span class="stat-c">every decision hash equal, resume on and off</span></a><a class="stat" href="#5-does-a-seat-with-held-worlds-play-as-well"><span class="stat-q">One seat, 4 held worlds, 100 simulations</span><span class="stat-v">0.258</span><span class="stat-u">win share (0.240 to 0.276) against three default seats, fresh seeds</span><span class="stat-c">1,198 games, bar set before the run: lower end above 0.23</span></a><a class="stat" href="#6-what-is-open"><span class="stat-q">Defaults changed</span><span class="stat-v">None</span><span class="stat-u">all three keys are off; the seats here opt in</span><span class="stat-c">a held-world default is the owner&rsquo;s decision</span></a></div>

Previously in this series: [One turn ahead](26-one-turn-ahead.md) measured what the search
seat sees and what a game costs. Next: [Where the search loses](29-where-the-search-loses.md).

<details>
<summary>Engineering notes: what this page was read from</summary>

Read from gaussian commit
[`6bc552d7e`](https://github.com/mtg-by-numbers/gaussian/tree/6bc552d7e89728965c2dabcf5b8faf7a15730a5e)
(2026-12-06). The keys are #2624 (`world_seeds`) and #2645 (`node_cache`); `worlds` was built in
#2046. Every number is from the pair harness (`gx-run`'s `pair` example) on the four m1 lists
with stand-ins, built from the prototype branch at `3fc761daa` (base `3de9266f9`) with a local
hash probe that is not on main; the default arm was also built from `3de9266f9` itself.

The figure above: the 58% and 17.9% are part 2's measure of the search seat at `81a3d865b`;
"everything else", 24%, is the remainder, 100 &minus; 58 &minus; 17.9 (the walks and plays after
new edges, the leaves, and the root of each search). The 3.5 and 0.9 edges are part 2's averages
a non-trivial search.

</details>

## 1. Why a simulation replays

A tree search answers a decision by trying it out many times. Each try, a **simulation**, walks
down the tree in one **world** (a full guess at every card the searching seat cannot see), adds
one new node, scores it, and passes the score back up. At 100 simulations the default search
deals a fresh world for every simulation, about 64 of them a search.

Picture the bot deciding whether to spend its turn on a cheap removal spell or hold mana for a
counter. Simulation 30 wants to look one step deeper under "hold the mana", a line simulations
5, 12 and 21 already walked. It cannot reuse their work: it deals itself a new guess at the
opponents' hands and plays "hold the mana", the opponents' replies and everything else on that
line again, from the root, before it reaches anything new.

Measured at `81a3d865b`, a non-trivial search ran about 63 simulations, and each replayed about
3.5 edges it already knew for every 0.9 new ones. That replaying was 58% of the search seat's
instructions, with dealing worlds another 17.9%
([part 2 of cheaper decisions](27-cheaper-decisions-2.md#3-the-search-seat) has the full map).

Two things stand between a simulation and a state an earlier one already reached:

- **Its world is new**, so the state is not the same state.
- **Its random draws are its own.** Even in the same world, the quick policies that play out the
  rest of a line (the **walk policies**) draw from the simulation's own seed, so the same path
  need not reach the same state.

<details>
<summary>Engineering notes: what one simulation does, and the replay numbers</summary>

Each simulation of the default search does four things: it restores every seat's walk policy,
deals a world (a copy of the root with every card the searching seat cannot see redealt), plays
the tree's edges from the root to a new node, and walks on to score a leaf. A child the tree
already has is reached again by playing its edge again, in a world dealt again. At `81a3d865b`
a non-trivial search ran 63.5 simulations, each replaying about 3.5 known edges for 0.9 new
ones; the walks after replayed edges were 43.5% of the search seat, their edge plays most of the
rest of the 58%, and world builds 17.9% ([part 2, section 3](27-cheaper-decisions-2.md#3-the-search-seat)).

</details>

## 2. Three keys, and which one changes play

A **key** here is a named setting of the search, off unless a seat turns it on. Three of them
work together:

- **Hold a few worlds** (`worlds = K`). Deal K worlds once per search and reuse them: simulation
  `j` plays world `j mod K`. This *does* change play: the seat now reasons over K guesses at the
  hidden cards instead of about 64.
- **Seed by world** (`world_seeds`). A walk's random draws are seeded by its world, not by its
  simulation. With one world a simulation, as today, that is the same thing, so it changes
  nothing. With held worlds it matters only where a walk breaks a tie at random.
- **Resume** (`node_cache = N`). Keep the state at each searched point a held world reaches, and
  start later simulations in that world from the deepest one. Against the same search with the
  other two keys on, it changes nothing: the same tree, node by node, and the same choice.

![Three keys. Holding K worlds changes play. Seeding by world changes nothing at worlds = 0 and moved one search's statistics in 1,200 games at K = 8. Resume is exact against the other two.](img/28-layers.svg)

So "held worlds do not change how the seat plays" is true of resume and false of holding the
worlds. Resume needs both other keys: with a fresh deal each simulation there is no earlier state
of that deal to return to, and with a seed each simulation a replay of the same path can break a
tie differently.

That splits the work into two clean questions. Does a seat with K held worlds play as well as the
default? That needs games (section 5). Does resume then make that seat cheaper without changing
a single game? That needs a proof and a cost count (sections 3 and 4).

<details>
<summary>Engineering notes: the three keys, how each was checked, and why one seed a world</summary>

| Key | What it does | What it changes in play | Checked by |
|---|---|---|---|
| `worlds = K` (built, #2046) | deals K worlds a search and copies them after; simulation `j` plays world `j mod K` | **Play changes**: K hidden-card samples a search instead of about 64 | every one of 32 games differs from the default (`3fc761daa`) |
| `world_seeds` (#2624) | a simulation's walk-policy seed is its world's, not its own | **Nothing at `worlds = 0`**, where the world index is the simulation's. At `worlds = K`, only where a walk policy draws: a target tie in the heuristic | tests on every root; 1,200 games at K = 8: every decision equal, one search's statistics moved |
| `node_cache = N` (#2645) | keeps the state at the searched points a held world reaches, and resumes later simulations of that world from the deepest | **Nothing**, against the same search with the other two keys: the same tree, node by node, and the same choice | tests on every root under three walk policies (and, in #2656, under the search's other settings); 32 games at each K, and 1,200 at K = 8, every hash equal |

Why a seed per world and not per (world, path): every draw is already indexed by its position on
the path (the decision's ordinal), so one seed per world gives one draw per (world, position).
A hash of the path would decorrelate sibling subtrees, a statistical choice, not one exactness
needs.

</details>

## 3. How resume works

A **snapshot** is a saved copy of the game as one held world stood at one point in the tree, with
everything needed to carry on from there: the game state itself (about 225 KB at four seats),
every seat's walk policy, two counters for how far along the path it is, and the point's list of
legal moves.

![A simulation in a held world descends through the points its world saved, without playing, then restores the deepest and plays on.](img/28-resume.svg)

A simulation in a held world walks down the tree exactly as before, choosing an edge at each
node. But instead of playing that edge, it first asks: did an earlier simulation in this world
already save the point it leads to? If so, it steps there without playing anything. At the first
edge with no snapshot it **goes live**, once: it copies the deepest snapshot back into the world
and plays on as usual, saving each new point it reaches while there is room.

In the removal-or-counter example, simulation 30 now skips straight to the saved "hold the mana"
point of its world and spends its effort only on the step below it.

<details>
<summary>Engineering notes: what a snapshot holds, its key, and the descent step by step</summary>

A snapshot is the state one held world stood in at a searched point: the store and its
derived block (a live-bytes fork, about 225 KB at four seats), every seat's walk policy, two
path counters (the policy ordinal and the walk cap spent), and the point's legal list and
candidates. Its key is the snapshot it was played from (or the world's root) and the tree edge,
so a node two paths share under the transposition table gets one snapshot per path.

A simulation in a world that is already held does the tree's work at each node as before
(visit, select, the candidate lookup) and then, instead of playing the edge, looks for the
snapshot under (current snapshot, edge). If there is one, and the tree would descend to an
existing child there, it takes the child and the snapshot's point and moves on without playing.
At the first edge with no snapshot it goes live, once: it copies the current snapshot back
into the world (or, at the root, copies the held deal), clears the cached list's tag, restores
the walk policies and counters, and plays on as before. Each searched point it then reaches live
is saved, while slots last: at most `N` a search and 64 a world, `N` at most 256.

</details>

### Why it is exact

"Exact" means the search with resume builds the very same tree, visit for visit, and makes the
very same choice as the search without it. Five facts make that true:

1. **A snapshot is a byte copy**, and restoring it is the same copy back.
2. **Nothing else leaks across.** The engine's scratch area carries nothing from one decision to
   the next but a cached list, and restoring clears it, just as a held world's copy already does.
3. **The random draws repeat.** With world seeds, everything a walk policy's answer depends on is
   a function of the world and the path, and the snapshot carries the policy's memory and both
   path counters.
4. **The tree does the same steps in the same order**; only the world's play between them is
   skipped, and the snapshot holds its result.
5. **Anything new is done live.** Every time the tree needs to look at the world (a new child,
   a shared node, a cycle, a point that diverged, a leaf, the path cap), the simulation goes live
   first. Leaf values are always computed live.

The tests compare every root of the test tree with resume on and off, under three walk policies,
several world counts and pool sizes. Breaking any one of four details on purpose makes them fail.
In real games, resume on and off produced the same decision at every step of 32 games at each of
4, 8 and 16 held worlds, and of 1,200 games at 8.

<details>
<summary>Engineering notes: the exactness tests and the deliberate breaks</summary>

The five points above in the code's terms: (1) a snapshot is a byte copy of the live store and
derived block; (2) the scratch area carries nothing across a decision but the cached list, whose
tag restore clears; (3) with world seeds, every input to a walk policy's answer is a function of
the world and the path, and the snapshot carries the policy memory and both path counters; (4)
the descent makes the same tree calls in the same order; (5) every case where the tree reads the
world (a new child, a transposition probe, a cycle, a diverged point, a leaf, the path cap) goes
live first.

`tests/held_worlds.rs` compares every root of the tree fixture with resume on and off: every
node's visits and value sum, every edge and its children, and the outcome but its work
counters, at 1, 3 and 8 worlds and pools of 2 and 256 slots, under the heuristic walk, the
`hbot` walk, and a control walk that answers from its memory and a seed draw. Four deliberate
breaks each fail it: restoring without the walk policies, without the walk cap spent, without the
ordinal, or without clearing the tag. A further test, in #2656 (open, tests only), runs
the same comparison with the search's other settings turned on one group at a time: the
transposition table, payment plans, skipped passes, a single diverged child, widening with the
gap stop and opponent nodes off, a turn settle with a short walk cap, and two opponents without a
settle; every one is exact.

</details>

## 4. What it costs

Because resume changes no game, its saving can be measured exactly: play the same games with it
on and off and count the search seat's instructions. With 4 held worlds at 100 simulations, a
searched decision went from about 175 million instructions to about 93 million, 47% less
(measured at `3fc761daa`).

![Search-seat instructions a searched decision as a share of the default's: resume takes 4 held worlds at 100 simulations from 89% to 47%, 8 from 90% to 57%, 16 from 84% to 67%, measured at 3fc761daa.](img/28-cost.svg)

Read each row on its own: the hollow and filled dots are the same games. Rows with different
numbers of worlds, and the default, play different games, so compare across rows only loosely.

- **Where the cut comes from.** At 4 worlds a search walked about half as many decisions with
  resume (from 383 to 188); the copies that buy it grew from about 2% to about 10% of the seat's
  instructions (measured at `3fc761daa`).
- **More worlds, less to skip.** With about 63 simulations a search, each of 4 worlds is played
  about 16 times, but each of 16 worlds only about 4 times. Fewer simulations find a point their
  world already reached, and the saved slots are shared sixteen ways. The cut falls from 46.8% to
  20.8% (measured at `3fc761daa`).
- **At 25 simulations the tree is shallow**, about five nodes a search, so there is little to
  skip: 21.4% at 4 worlds, 4.0% at 8 (measured at `3fc761daa`).
- **Holding worlds alone also moves cost**, mostly in dealing worlds, but those rows play
  different games, so this page does not put a number on it.

<details>
<summary>Engineering notes: how the count was taken, and the full numbers</summary>

The count is Callgrind's instructions inside the search seat's answer (`SearchArm::answer`), one
search seat against three `hbot` seats, seeds 331 to 334 (16 games an arm), divided by the
searched decisions, those where the seat had more than one choice, measured at `3fc761daa`. Resume on and off play the
same games (every decision hash equal), so the two numbers in a row compare exactly. Rows of
different K, and the default, play different games, so read them across only loosely.

- **Where the cut comes from** (measured at `3fc761daa`). At 100 simulations and 4 worlds, a search walked 383 decisions
  without resume and 188 with it: 74.6 tree edges a search were taken from a snapshot instead of
  played, from 36.2 snapshots saved and 20.2 restores. The copies that buy it rose from 2.2% to
  9.7% of the seat's instructions.
- **More worlds, less to skip** (measured at `3fc761daa`). A search runs about 63 simulations, so a world is played about 16
  times a search at 4 worlds and about 4 at 16, so at 16 fewer simulations find a point an earlier one in their world reached, and the
  pool is shared sixteen ways. The cut falls from 46.8% to 20.8%.
- **Holding worlds alone also moves cost** (measured at `3fc761daa`), chiefly in world builds (14.1% of the default seat at
  100 simulations, 3.4% at 4 held worlds), but those rows play different games, so this page does
  not give that a number.

The figure's shares are each row's millions over its default's (196.5 M at 100 simulations,
41.7 M at 25), read from the same Callgrind runs as the table.

</details>

<details>
<summary>Millions of search-seat instructions a searched decision, resume off and on: 7 rows</summary>

| Simulations | Held worlds | Without resume (millions) | With resume | Cut | Searched decisions |
|---|---|--:|--:|--:|--:|
| 100 | none (default) | 196.5 | | | 1,029 |
| 100 | 4 | 174.6 | 92.9 | 46.8% | 1,343 |
| 100 | 8 | 176.9 | 112.7 | 36.3% | 1,046 |
| 100 | 16 | 166.0 | 131.5 | 20.8% | 1,112 |
| 25 | none (default) | 41.7 | | | 959 |
| 25 | 4 | 35.9 | 28.2 | 21.4% | 922 |
| 25 | 8 | 43.7 | 41.9 | 4.0% | 998 |

All at `3fc761daa`, resume with a pool of 256 slots; 16 held worlds at 25 simulations was not run.

</details>

## 5. Does a seat with held worlds play as well?

Resume is free of risk; holding worlds is not. A search that reasons over 4 guesses at the
hidden cards instead of about 64 could plausibly play worse. So the test is a four-player game:
one seat with held worlds against three default seats, about 1,200 games an arm. An equal seat
wins a quarter of the time. The bar, set before the run: the low end of the win share's 95%
interval must be above 0.23.

That bar is strict. A seat exactly as strong as the default fails it about half the time, so a
fail reads "not shown to play as well", not "weaker".

![Win share of one seat with held worlds against three default seats: every arm near 0.25; every lower bound above 0.23 but 16 held worlds at 100 simulations, at 0.221.](img/28-strength.svg)

- **At 25 simulations**, the owner's fast setting, every number of worlds clears the bar, and
  every interval holds 0.25. The seat seeded per simulation scores exactly what the seat seeded
  per world scores, as it must: all 1,200 of its games were the same games.
- **At 100 simulations**, the arm chosen before the run (16 worlds, the best at 25) does not
  clear it: 0.240, with 0.221 at the low end. That is "not shown", not "weaker".
- **Four worlds at 100 simulations** cleared it, but it was added after looking, which is how
  false positives happen. So it was run again on fresh seeds, with the bar set first: 0.258
  (0.240 to 0.276) over 1,198 games. It clears.
- **What it does not say:** which number of worlds is best, or that held worlds are stronger.
  Every interval holds 0.25; the test can only fail to show a loss.

<details>
<summary>Engineering notes: the paired test, the seeds and the stalls</summary>

The bar was set before the run, as for the earlier paired tests: one seat with held worlds
against three default seats at the same simulations, seeds 2801 to 3100 (300 blocks of four
games, the seat in each chair once, 1,200 games an arm), and the lower end of the win share's
95% interval above 0.23.

All measured at `3fc761daa`, seeds 2801 to 3100 unless the row says; no game capped, and none
stalled but the two noted here. The arms with world seeds also had resume on; resume changes no
game (section 3), so they are the arms of held worlds and world seeds.

At 100 simulations the arm set before the run was K = 16, the best lower bound at 25. K = 4 was
added after the 25-simulation run, so it was run again on fresh seeds 3101 to 3400, set before
that run. Two games of one seed stalled for want of capacity in the played game, the stalls of
#1994, and were left out: hence 1,198 games.

</details>

<details>
<summary>Win share and place of every arm: 7 rows</summary>

| Arm, one seat against three default seats | Win share (95%) | Place (95%) | Clears 0.23 |
|---|--:|--:|---|
| 25 simulations: 4 held worlds | 0.253 (0.235 to 0.270) | 2.50 (2.46 to 2.54) | yes |
| 25: 8 held worlds | 0.249 (0.231 to 0.267) | 2.51 (2.47 to 2.54) | yes |
| 25: 16 held worlds | 0.255 (0.240 to 0.270) | 2.49 (2.46 to 2.53) | yes |
| 25: 8 held worlds, a seed a simulation | 0.249 (0.231 to 0.267) | 2.51 (2.47 to 2.54) | yes |
| 100: 16 held worlds (set before the run) | 0.240 (0.221 to 0.259) | 2.54 (2.50 to 2.58) | **no** |
| 100: 4 held worlds (added after the 25 run) | 0.250 (0.232 to 0.268) | 2.51 (2.47 to 2.55) | yes |
| 100: 4 held worlds, fresh seeds 3101 to 3400 (set before the run) | 0.258 (0.240 to 0.276) | 2.48 (2.45 to 2.52) | yes |

</details>

## 6. What is open

- **No default changed.** All three keys are off, and every seat on main plays as it did before.
  Making 4 held worlds with resume the default seat is the owner's decision, not this page's: by
  the rule set in advance, the 100-simulation arm chosen before the run did not clear the bar, and
  the one that did was chosen after looking and then confirmed once on fresh seeds.
- **The hosted seat cannot ask for it yet.** The seat settings table does not list every key, and
  does not yet check that resume is only turned on with the other two.
- **Wall time was not measured.** Every cost here is an instruction count. A full pool of
  snapshots is about 58 MB a searcher, and an instruction count does not see the cache misses of
  reading it back.
- **Which points to keep.** Slots go first come, first kept. Keeping deep points over shallow
  ones, or sharing slots unevenly between worlds, was not tried.
- **A seed per (world, path).** Not needed for exactness and not measured for strength.

<details>
<summary>Engineering notes: the open items in detail</summary>

- **No default changed.** `worlds`, `world_seeds` and `node_cache` are all off, and every
  seat on main plays as it did before #2624.
- **The run file and the hosted seat.** The pair arms read `-held<K>`, `-wseed` and
  `-resume<N>`; the seat key table keeps `node_cache` reserved and has no `world_seeds` row yet.
  `node_cache` needs `worlds` in 1 to 64 and `world_seeds`, a rule between keys that the table
  does not check today; until it does, a search given it without the others runs without it and
  says so (`resume_unarmed`).
- **Wall time.** A pool of 256 snapshots is about 58 MB a searcher, and Callgrind does not count
  the cache misses of reading it back; wall time was not measured on a quiet machine.
- **Which points to keep.** Slots go first come, first kept, at most 64 a world. At 16 worlds the
  pool fills sooner and resume saves less.

</details>

<details>
<summary>Engineering notes: where it lives</summary>

Paths at `6bc552d7e`, under `crates/` unless said.

- `gx-search/src/sim.rs`: `Config::worlds`, `world_seeds`, `node_cache`; `seed_index`.
- `gx-search/src/sim/world.rs`: the held ring (`World::hold`, `World::build`, `holds`).
- `gx-search/src/tree/select.rs` (`run`, `arm_resume`) and `tree/select/sim.rs` (`simulate`,
  `go_live`, `save_point`): the descent; `tree/select/resume.rs`: the snapshot pool.
- `gx-search/tests/held_worlds.rs`: the exactness tests and the control walk.
- `gx-run/src/pair/search_arm.rs`: the arm suffixes `-held<K>`, `-wseed`, `-resume<N>`.

</details>

## What it means, and what's next

The search was paying twice for most of what it learned. Holding a few worlds and resuming inside
them stops that, and the cleanest part of the result is the split: the change that could hurt
play (fewer guesses at the hidden cards) is separated from the change that saves the time
(resume), and the second is proved not to touch a single game. Whether held worlds become the
default is now a question of strength alone, and the evidence so far says "no loss shown".

Next in the series, [Where the search loses](29-where-the-search-loses.md) asks where the
search's remaining mistakes come from: not the hidden cards, it turns out, but its opponents'
choices.

## References

- [One turn ahead](26-one-turn-ahead.md) and [part 2 of cheaper decisions](27-cheaper-decisions-2.md):
  the search seat's measure and where its instructions go.
- [What makes the search fast](17-search-knobs.md): every knob of the search, `worlds` among them.
- [Allocation](../hld/14-speed-alloc.md): the live-bytes fork, the scratch area, and the
  `search.fork` sign-off a snapshot pool is allocated under.
