# What a search remembers, and how it pays

Should `gx-search` recognise a position it reached by another order, choose how a spell
is paid, and tell apart two edges that only look alike? This page gives what main does,
what was measured, and the experiment that decides each plan.

<div class="stats"><a class="stat" href="#what-the-revisit-measurement-shows"><span class="stat-q">Rollout positions met again</span><span class="stat-v">3.1%</span><span class="stat-u">new actions only, 32 decisions deep</span><span class="stat-c">measured at c02cc6e23</span></a><a class="stat" href="#what-the-revisit-measurement-shows"><span class="stat-q">One full-state fingerprint</span><span class="stat-v">76-135k</span><span class="stat-u">instructions, 2.4x to 4.2x a decision</span><span class="stat-c">measured at c02cc6e23</span></a><a class="stat" href="#a-harness-cost-removed"><span class="stat-q">Rollout decision, 32 deep</span><span class="stat-v">-16%</span><span class="stat-u">instructions, a zeroed buffer removed</span><span class="stat-c">measured for 83b47a8904</span></a><a class="stat" href="#the-search-loop-on-main"><span class="stat-q">One tree simulation</span><span class="stat-v">~1 M</span><span class="stat-u">instructions, four seats</span><span class="stat-c">from the bench rows at b710c099d8</span></a></div>

Code links are pinned to gaussian commit [`b710c099d8`](https://github.com/mtg-by-numbers/gaussian/tree/b710c099d80b71d46ab21aecee1adb5826e2f397);
gorge links to gorge commit [`28d54c578e`](https://github.com/adams-shaun/gorge/tree/28d54c578e2addac839f9cc5b159087290a9160e).
Every number names the commit it was measured at.


## The search loop on main

```mermaid
flowchart LR
  R{"root decision"} --> W["world: fork the root,<br/>redeal hidden cards,<br/>reseed chance"]
  W --> D["descend the tree<br/>(PUCT per acting seat)"]
  D --> K["walk with the base policy<br/>to the next searched point"]
  K --> N{"edge has<br/>a child?"}
  N -->|yes| D
  N -->|no| L["new node,<br/>score the leaf once"]:::key
  L --> B["back up the value<br/>vector to the root"]
  B -->|"next simulation"| W
```

Each simulation builds a fresh world: a fork of the root with every card the searching
seat cannot see redealt and the chance generator reseeded
([`determinise.rs:8-22`](https://github.com/mtg-by-numbers/gaussian/blob/b710c099d80b71d46ab21aecee1adb5826e2f397/crates/gx-search/src/determinise.rs#L8-L22),
[`sim.rs:175-177`](https://github.com/mtg-by-numbers/gaussian/blob/b710c099d80b71d46ab21aecee1adb5826e2f397/crates/gx-search/src/sim.rs#L175-L177)).
The tree's edges are keyed by what an action is as its actor sees it, never by a list
index, so an edge means the same action in every world
([`key.rs:1-33`](https://github.com/mtg-by-numbers/gaussian/blob/b710c099d80b71d46ab21aecee1adb5826e2f397/crates/gx-search/src/tree/key.rs#L1-L33)).
A whole attack or block declaration is one edge
([`macros.rs:1-20`](https://github.com/mtg-by-numbers/gaussian/blob/b710c099d80b71d46ab21aecee1adb5826e2f397/crates/gx-search/src/tree/macros.rs#L1-L20)).
Mana is not searched: a priority mana ability is never a candidate, and the game's
automatic payment pays every cast by one rule
([`tree.rs:28-33`](https://github.com/mtg-by-numbers/gaussian/blob/b710c099d80b71d46ab21aecee1adb5826e2f397/crates/gx-search/src/tree.rs#L28-L33),
[`autopay.rs:14-41`](https://github.com/mtg-by-numbers/gaussian/blob/b710c099d80b71d46ab21aecee1adb5826e2f397/crates/gx-core/src/control/cast/autopay.rs#L14-L41)).
The tree is a pure tree: two orders that reach one position are two nodes
([`tree.rs:43-46`](https://github.com/mtg-by-numbers/gaussian/blob/b710c099d80b71d46ab21aecee1adb5826e2f397/crates/gx-search/src/tree.rs#L43-L46)).
A 100-simulation searched decision costs about 0.10 G instructions on the four-seat
Commander roots, so one simulation is about 1 M
([`run.py:97-99`](https://github.com/mtg-by-numbers/gaussian/blob/b710c099d80b71d46ab21aecee1adb5826e2f397/tools/bench/run.py#L97-L99)).

## What the revisit measurement shows

A report-only test keyed every decision of the bench's search-sim rollouts with the
engine's loop-detection fingerprint, a hash of the whole state, hidden cards included
([`revisit_rate.rs`](https://github.com/mtg-by-numbers/gaussian/blob/b710c099d80b71d46ab21aecee1adb5826e2f397/crates/gx-bench/tests/revisit_rate.rs),
[`loops.rs:133-177`](https://github.com/mtg-by-numbers/gaussian/blob/b710c099d80b71d46ab21aecee1adb5826e2f397/crates/gx-core/src/control/loops.rs#L133-L177)):
33 roots of the fixed four-seat Commander game, 16 rollouts each.

```mermaid
xychart-beta
  title "Rollout positions met again, new actions only (measured at c02cc6e23)"
  x-axis ["8 deep, per root", "32 deep, per root", "32 deep, global"]
  y-axis "percent of lookups" 0 --> 4
  bar [0.94, 2.62, 3.08]
```

- **Within one rollout nothing repeats** (0 of 4,752 lookups 8 deep, 0 of 17,320 at 32).
- **The 80% "as run" rate is the bench, not the search.** A root with fewer than 16
  actions replays action `j mod n`, from the same root, in the same fixed world, under
  base policies that ignore their seed, so those rollouts are copies. Counting only new
  actions leaves 1 to 3%.
- **The fingerprint is dear** (measured at c02cc6e23): 76 k to 135 k instructions, 2.4x to 4.2x a 32.3 k
  rollout decision, about the cost of the whole fork.

What it does not show: these are fixed-policy rollout positions, not tree nodes of a
search that concentrates on its best lines; the key held every hidden card, so redealt
worlds could never match; and it says nothing about the payoff, which is shared
statistics, so more effective depth at the same budget. Only a game experiment can
measure that. Nor does it price an incremental hash.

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

The Commander search-sim rows zeroed a 4 KB legal-list buffer on every rollout decision
and filled only its first entries; the harness now zeroes one buffer once
([#1989](https://github.com/mtg-by-numbers/gaussian/pull/1989)). The engine did not
change; the rows stopped charging the harness's work to it.

```mermaid
xychart-beta
  title "Per rollout decision, 32 deep (measured at a8fd8ba95, 83b47a8904)"
  x-axis ["before (a8fd8ba95)", "after (83b47a8904)"]
  y-axis "instructions" 0 --> 24000
  bar [21935, 18450]
```

## The position cache: an experiment first

The question is whether sharing statistics between two orders of the same position buys
strength at an equal budget. The first step is an experiment in the real planner, at
tree nodes only, where keys are few: at most one per simulation plus one per hit.

```mermaid
flowchart TB
  P["walk reached a searched point;<br/>the edge has no child"] --> T{"table on?"}
  T -->|no| A["add a node (main today)"]
  T -->|yes| K["key the world from the<br/>searching seat's view"]
  K --> F{"same position<br/>in the table?"}
  F -->|no| I["add a node, insert its key"]
  F -->|yes, on this path| C["score a leaf (cycle)"]
  F -->|yes| L["link the edge to that node<br/>and keep descending"]:::key
```

- **Shared node, per-edge counts.** A linked edge reads the shared node's mean at once;
  exploration still uses the edge's own visits, so a popular shared child does not starve
  its other parents. Backup follows the simulation's own path. Off, the search is
  bit-identical to main.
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

```mermaid
flowchart LR
  X["experiment:<br/>100 seeds, 4 rotations"] --> G{"head to head above 0.25,<br/>or beats the default bot by more,<br/>and hit rate at least 5% at 400 sims?"}
  G -->|yes| B["build: per-seat key,<br/>signed table, bench row"]:::key
  G -->|"hit rate under 2%, or no gain<br/>even at equal simulations"| S["stop; keep the counters"]
  G -->|otherwise| M["100 more seeds, once"]
```

**The build, if the experiment pays.** A per-seat information-set key: a card the
searching seat sees counts in full, a hidden one only as the seat view shows it
([`seat_view.rs:85-92`](https://github.com/mtg-by-numbers/gaussian/blob/b710c099d80b71d46ab21aecee1adb5826e2f397/crates/gx-view/src/seat_view.rs#L85-L92));
the chance generator, timestamps and incarnations are left out; hands and the
battlefield are hashed without order, library, graveyard and stack by position. A
measurement brief then picks between two ways to compute it, and a 16-byte table entry
`{key, node, generation}` points into the existing node slab.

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

With the default of one world per simulation, two simulations differ by their deal and
chance, since the base policies use their seed only to break ties
([`heuristic.rs:193-204`](https://github.com/mtg-by-numbers/gaussian/blob/b710c099d80b71d46ab21aecee1adb5826e2f397/crates/gx-policy/src/heuristic.rs#L193-L204)).
With `K` held worlds the flat strategy would replay the pair (candidate, world) every
`lcm(n, K)` simulations, a copy counted as new evidence. The fix planned is to rotate to
the next `K` worlds once every pair has played, rather than cache a copy's result (still
a sample with no information) or vary only the policy seed (it changes only tie draws).

## Edge keys for objects that look alike

Two codes with one key are one action, the first listed kept
([`key.rs:26-27`](https://github.com/mtg-by-numbers/gaussian/blob/b710c099d80b71d46ab21aecee1adb5826e2f397/crates/gx-search/src/tree/key.rs#L26-L27)).
That is right for two copies of a card in hand. On the battlefield it merges two
same-card creatures where one carries a counter, is tapped, is summoning sick or has an
attachment, and the other's action is never searched. The fix planned folds a 16-bit
digest of public state into the key's unused bits 8 to 23: identical copies still
merge, different ones split, and every world of a root gives the same digest.

## Payment as a search option

```mermaid
flowchart LR
  P{"node: the base<br/>answer casts X"} --> B["cast X<br/>(the engine's plan)"]
  P --> A1["cast X, plan 1"]
  P --> A2["cast X, plan 2"]
  A1 --> M["tap plan 1's sources<br/>at priority, then cast"]
  M --> W["the window finds<br/>the pool pays"]:::key
```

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

gorge built the same idea: its `PaymentPlans` option offers up to three plans whose
residuals differ, the planner's own first
([`payment_plan_alts.go:8-27`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/payment_plan_alts.go#L8-L27),
[`options.go:170-176`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/options.go#L170-L176)).
Where it should matter: casting at sorcery speed while holding an instant, paying with
creatures, hands that need several colours, and second casts in a turn. A count comes
first: the share of cast decisions with two or more distinct signatures, gated at 10%
(with the engine's plan ranked below another in at least 3% of them) before the edge is
built, then a strength comparison at equal instructions as for the cache.

## Search settings and their gorge counterparts

Each behaviour below is a field of `gx-search`'s `Config`; a play-runner run file sets
them in a `[seat.search]` table (`runs/README.md`, "Search settings", holds every key).
A planned key is reserved there: a run file that sets it off its default is refused.

<details>
<summary>Full numbers: settings, defaults and gorge counterparts, 8 rows</summary>

| Run-file key | Default | What it does | gorge counterpart |
|---|---|---|---|
| `sims` | 100 | simulations per searched decision | `Sims` |
| `worlds` | 0 (one per simulation) | held worlds; planned: never replay a (candidate, world) pair | `CachedWorlds` (PIMC over K fixed deals) |
| `max_steps` (`Config::walk_cap`) | 256 | decisions one walk may answer | `MaxSteps` |
| `limit` (`Config::candidates`) | 6 | candidates per searched point | `Limit` |
| `tt`, `tt_entries` (planned) | off, 4,096 | transposition table at tree nodes, the experiment's key | none; `NodeCache` stores engine states for a fixed world, a different cache |
| `payment_plans` (planned) | 1 (the engine's plan only) | up to three plans per cast as edges | `AutoPayment` with `PaymentPlans` |
| `edge_state` (planned) | on | public-state digest in edge keys | `NameKeys` (keys new objects by name) |
| none | | root noise and move temperature | `Noise`, `Temp`: generation only, not planned |

gorge's fields are at [`options.go:144-286`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/options.go#L144-L286).

</details>

## The plan

```mermaid
flowchart TB
  X1a["X1a table at tree nodes<br/>(off by default)"] --> X1b["X1b calibration"]
  X1a --> X1c["X1c strength runs"]
  X1a --> K1["K1 edge-key digest"]
  K1 --> P1["P1 payment edge<br/>(off by default)"]
  P0["P0 count plans"] --> P1
  X1a --> P1
  D1["D1 held-world rotation"]
  X1c -->|"if it pays"| B0["B0 measure the key"] --> B1["B1 key"] --> B2["B2 table"] --> B3["B3 bench row"]
  P1 --> P2["P2 strength"]
  P2 --> P3["P3 window payment"]
```

Open decisions, none blocking the first seven briefs: the allocation sign-off for a
table inside the search's node scope (B2); a 32-byte store change, only if the
incremental hash wins (B1); a report-only bench row with the table on (B3); a cache that
outlives one decision; whether paying through the window for convoke and improvise needs
a per-seat automatic-payment bit or the walk's own answer (P3); and when either option
turns on by default.
