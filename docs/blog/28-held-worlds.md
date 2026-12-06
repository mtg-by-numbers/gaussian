# Held worlds: a simulation that starts where its world left off

A tree search at 100 simulations deals about 64 hidden-card worlds a search, one a simulation,
and replays each simulation's path from the root in its own fresh world. Replaying known paths
is 58% of the search seat's instructions (measured at `81a3d865b`). This page adds three keys
that together let a simulation start from the deepest point its world has already reached, and
says exactly which of them change how the seat plays: holding a few worlds does; resuming inside
them does not.

![Three keys: holding K worlds changes play; seeding a walk by its world changes nothing at the default; resuming is exact against the other two.](img/28-layers.svg)

<div class="stats"><a class="stat" href="#4-what-it-costs"><span class="stat-q">The search seat, 100 simulations, 4 held worlds</span><span class="stat-v">&minus;46.8%</span><span class="stat-u">174.6 M to 92.9 M instructions a searched decision, resume off to on</span><span class="stat-c">Callgrind, the same 16 games, measured at 3fc761daa</span></a><a class="stat" href="#why-it-is-exact"><span class="stat-q">Games resume changed</span><span class="stat-v">0</span><span class="stat-u">of 32 at each of 4, 8 and 16 held worlds, and of 1,200 at 8</span><span class="stat-c">every decision hash equal, resume on and off</span></a><a class="stat" href="#5-does-a-seat-with-held-worlds-play-as-well"><span class="stat-q">One seat, 4 held worlds, 100 simulations</span><span class="stat-v">0.258</span><span class="stat-u">win share (0.240 to 0.276) against three default seats, fresh seeds</span><span class="stat-c">1,198 games, bar set before the run: lower end above 0.23</span></a><a class="stat" href="#6-what-is-open"><span class="stat-q">Defaults changed</span><span class="stat-v">None</span><span class="stat-u">all three keys are off; the seats here opt in</span><span class="stat-c">a held-world default is the owner&rsquo;s decision</span></a></div>

Read from gaussian commit
[`6bc552d7e`](https://github.com/mtg-by-numbers/gaussian/tree/6bc552d7e89728965c2dabcf5b8faf7a15730a5e)
(2026-12-06). The keys are #2624 (`world_seeds`) and #2645 (`node_cache`); `worlds` was built in
#2046. Every number is from the pair harness (`gx-run`'s `pair` example) on the four m1 lists
with stand-ins, built from the prototype branch at `3fc761daa` (base `3de9266f9`) with a local
hash probe that is not on main; the default arm was also built from `3de9266f9` itself.

## 1. Why a simulation replays

Each simulation of the default search does four things: it restores every seat's walk policy,
deals a world (a copy of the root with every card the searching seat cannot see redealt), plays
the tree's edges from the root to a new node, and walks on to score a leaf. A child the tree
already has is reached again by playing its edge again, in a world dealt again. At `81a3d865b`
a non-trivial search ran 63.5 simulations, each replaying about 3.5 known edges for 0.9 new
ones; the walks after replayed edges were 43.5% of the search seat, their edge plays most of the
rest of the 58%, and world builds 17.9% ([part 2, section 3](27-cheaper-decisions-2.md#3-the-search-seat)).

Two things stand between a simulation and the state an earlier one already reached. Its world
is new, so the state is not the same state; and even in the same world, its walk policies draw
from a seed of their own, so the same path need not reach the same state.

## 2. Three keys and what each changes

| Key | What it does | What it changes in play | Checked by |
|---|---|---|---|
| `worlds = K` (built, #2046) | deals K worlds a search and copies them after; simulation `j` plays world `j mod K` | **Play changes**: K hidden-card samples a search instead of about 64 | every one of 32 games differs from the default (`3fc761daa`) |
| `world_seeds` (#2624) | a simulation's walk-policy seed is its world's, not its own | **Nothing at `worlds = 0`**, where the world index is the simulation's. At `worlds = K`, only where a walk policy draws: a target tie in the heuristic | tests on every root; 1,200 games at K = 8: every decision equal, one search's statistics moved |
| `node_cache = N` (#2645) | keeps the state at the searched points a held world reaches, and resumes later simulations of that world from the deepest | **Nothing**, against the same search with the other two keys: the same tree, node by node, and the same choice | tests on every root under three walk policies (and, in #2656, under the search's other settings); 32 games at each K, and 1,200 at K = 8, every hash equal |

So "held worlds do not change how the seat plays" is true of resume and false of holding the
worlds. Resume needs both other keys: with a deal a simulation there is no earlier state of
that deal, and with a seed a simulation a replayed path can draw a different tie. The
measured question is therefore whether a seat with K held worlds plays as well as the default
(section 5); resume then makes that seat cheaper without changing a game.

Why a seed per world and not per (world, path): every draw is already indexed by its position on
the path (the decision's ordinal), so one seed per world gives one draw per (world, position).
A hash of the path would decorrelate sibling subtrees, a statistical choice, not one exactness
needs.

## 3. How resume works

![A simulation in a held world descends through the points its world saved, without playing, then restores the deepest and plays on.](img/28-resume.svg)

A **snapshot** is the state one held world stood in at a searched point: the store and its
derived block (a live-bytes fork, about 225 KB at four seats), every seat's walk policy, two
path counters (the policy ordinal and the walk cap spent), and the point's legal list and
candidates. Its key is the snapshot it was played from (or the world's root) and the tree edge,
so a node two paths share under the transposition table gets one snapshot per path.

A simulation in a world that is already held does the tree's work at each node as before
(visit, select, the candidate lookup) and then, instead of playing the edge, looks for the
snapshot under (current snapshot, edge). If there is one, and the tree would descend to an
existing child there, it takes the child and the snapshot's point and moves on without playing.
At the first edge with no snapshot it **goes live**, once: it copies the current snapshot back
into the world (or, at the root, copies the held deal), clears the cached list's tag, restores
the walk policies and counters, and plays on as before. Each searched point it then reaches live
is saved, while slots last: at most `N` a search and 64 a world, `N` at most 256.

### Why it is exact

1. A snapshot is a byte copy of the live store and derived block, and restoring it is the same
   copy back.
2. The scratch area carries nothing across a decision but the cached list, whose tag restore
   clears, as a held world's copy already does.
3. With world seeds, every input to a walk policy's answer is a function of the world and the
   path, and the snapshot carries the policy memory and both path counters.
4. The descent makes the same tree calls in the same order; only the world's play between them
   is skipped, and its result is what the snapshot holds.
5. Every case where the tree reads the world (a new child, a transposition probe, a cycle, a
   diverged point, a leaf, the path cap) goes live first. Leaf values are always computed live.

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

## 4. What it costs

![Search-seat instructions a searched decision as a share of the default's: resume takes 4 held worlds at 100 simulations from 89% to 47%, 8 from 90% to 57%, 16 from 84% to 67%, measured at 3fc761daa.](img/28-cost.svg)

The count is Callgrind's instructions inside the search seat's answer (`SearchArm::answer`), one
search seat against three `hbot` seats, seeds 331 to 334 (16 games an arm), divided by the
searched decisions, those where the seat had more than one choice, measured at `3fc761daa`. Resume on and off play the
same games (every decision hash equal), so the two numbers in a row compare exactly. Rows of
different K, and the default, play different games, so read them across only loosely.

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

</details>

All at `3fc761daa`, resume with a pool of 256 slots; 16 held worlds at 25 simulations was not run.

- **Where the cut comes from** (measured at `3fc761daa`). At 100 simulations and 4 worlds, a search walked 383 decisions
  without resume and 188 with it: 74.6 tree edges a search were taken from a snapshot instead of
  played, from 36.2 snapshots saved and 20.2 restores. The copies that buy it rose from 2.2% to
  9.7% of the seat's instructions.
- **More worlds, less to skip.** A search runs about 63 simulations, so a world is played about 16
  times a search at 4 worlds and about 4 at 16, so at 16 fewer simulations find a point an earlier one in their world reached, and the
  pool is shared sixteen ways. The cut falls from 46.8% to 20.8%.
- **At 25 simulations the tree is shallow** (about five nodes a search), so there is little to
  skip: 21.4% at 4 worlds, 4.0% at 8.
- **Holding worlds alone also moves cost,** chiefly in world builds (14.1% of the default seat at
  100 simulations, 3.4% at 4 held worlds), but those rows play different games, so this page does
  not give that a number.

## 5. Does a seat with held worlds play as well?

The bar was set before the run, as for the earlier paired tests: one seat with held worlds
against three default seats at the same simulations, seeds 2801 to 3100 (300 blocks of four
games, the seat in each chair once, 1,200 games an arm), and the lower end of the win share's
95% interval above 0.23. A seat exactly as strong as the default fails that bar about half the
time, so a fail reads "not shown to play as well", not "weaker".

![Win share of one seat with held worlds against three default seats: every arm near 0.25; every lower bound above 0.23 but 16 held worlds at 100 simulations, at 0.221.](img/28-strength.svg)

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

All measured at `3fc761daa`, seeds 2801 to 3100 unless the row says; no game capped, and none stalled but the two noted below.
The arms with world seeds also had resume on; resume changes no game (section 3), so they are
the arms of held worlds and world seeds.

- **At 25 simulations,** the owner's fast setting, every K clears the bar, and every interval
  holds 0.25. The seat with a seed a simulation scores exactly what the seat with world seeds
  scores, as it must: all 1,200 of its games were the same games.
- **At 100 simulations,** the arm chosen before the run (the best lower bound at 25, K = 16)
  does not clear it: 0.240, with 0.221 at the low end. That reads "not shown to play as well",
  not "weaker". K = 4 clears it, but it was added after the 25-simulation run, so it was run
  again on fresh seeds, set before that run: 0.258 (0.240 to 0.276) over 1,198 games, which clears it. (Two games of one seed stalled for want of capacity in the played game, the stalls of #1994, and were left out.)
- **What it does not say:** which K is best, or that held worlds are stronger. Every interval
  holds 0.25; the test can only fail to show a loss.

## 6. What is open

- **No default changed.** `worlds`, `world_seeds` and `node_cache` are all off, and every
  seat on main plays as it did before #2624. Making 4 held worlds with resume the default seat is
  the owner's decision, not this page's: by the measured rule, at 100 simulations the arm
  set before the run did not clear the bar, and the arm that did was chosen after looking and
  then confirmed once on fresh seeds.
- **The run file and the hosted seat.** The pair arms read `-held<K>`, `-wseed` and
  `-resume<N>`; the seat key table keeps `node_cache` reserved and has no `world_seeds` row yet.
  `node_cache` needs `worlds` in 1 to 64 and `world_seeds`, a rule between keys that the table
  does not check today; until it does, a search given it without the others runs without it and
  says so (`resume_unarmed`).
- **Wall time.** Every cost here is an instruction count. A pool of 256 snapshots is about 58 MB a
  searcher, and Callgrind does not count the cache misses of reading it back; wall time was not
  measured on a quiet machine.
- **Which points to keep.** Slots go first come, first kept, at most 64 a world. At 16 worlds the
  pool fills sooner and resume saves less; keeping deep points over shallow ones, or sharing slots
  unevenly, was not tried.
- **A seed per (world, path).** Not needed for exactness and not measured for strength.

<details>
<summary>Where it lives</summary>

Paths at `6bc552d7e`, under `crates/` unless said.

- `gx-search/src/sim.rs`: `Config::worlds`, `world_seeds`, `node_cache`; `seed_index`.
- `gx-search/src/sim/world.rs`: the held ring (`World::hold`, `World::build`, `holds`).
- `gx-search/src/tree/select.rs` (`run`, `arm_resume`) and `tree/select/sim.rs` (`simulate`,
  `go_live`, `save_point`): the descent; `tree/select/resume.rs`: the snapshot pool.
- `gx-search/tests/held_worlds.rs`: the exactness tests and the control walk.
- `gx-run/src/pair/search_arm.rs`: the arm suffixes `-held<K>`, `-wseed`, `-resume<N>`.

</details>

## References

- [One turn ahead](26-one-turn-ahead.md) and [part 2 of cheaper decisions](27-cheaper-decisions-2.md):
  the search seat's measure and where its instructions go.
- [What makes the search fast](17-search-knobs.md): every knob of the search, `worlds` among them.
- [Allocation](../hld/14-speed-alloc.md): the live-bytes fork, the scratch area, and the
  `search.fork` sign-off a snapshot pool is allocated under.
