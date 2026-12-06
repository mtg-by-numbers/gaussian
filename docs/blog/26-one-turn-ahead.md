# One turn ahead: what the search seat sees, and what measuring it fixed

The tree search was measured for a day: how far a simulation gets, what it assumes about
hidden cards, what a game costs, and whether scoring a leaf further out helps. Scoring it
two turn boundaries out is worth about 5 points of win share. The measuring also found
three accidents that cost time, two loops and one hang in the engine. For how the search
works, read the [primer](13-search-primer.md) first; for its settings, [page 17](17-search-knobs.md).

```mermaid
xychart-beta
    title "Win share against three hbot seats, at c50287226"
    x-axis ["control, 100 sims", "two turns out, 100 sims", "control, 400 sims"]
    y-axis "Win share (even is 0.25)" 0 --> 0.5
    bar [0.352, 0.400, 0.347]
```

Read from gaussian commit
[`c50287226`](https://github.com/mtg-by-numbers/gaussian/tree/c50287226986a1a92832e8e45d126ae4aa029657)
(2026-12-05). Every number is from a release build of the paired harness
(`cargo build --release -p gx-run --example pair`), four fixed deck lists with stand-ins,
four games a seed with the measured seat in each chair once. A number tagged with another
commit was measured there and is not re-measured. The two-turn arm is a local branch and
is not on main; section 3 says what it adds.

## 1. A search sees about one turn ahead

The default tree arm (100 simulations, leaves settled, the `hbot` walk) was traced in 16
games against three `hbot` seats. At every fifth point where the seat searched, the same
root was searched again at 400 and 1,600 simulations with the same seed: 195 roots.

```mermaid
xychart-beta
    title "Where a simulation ends, 100 simulations, at a65b8f751"
    x-axis ["same turn", "1 boundary", "2 boundaries", "3 boundaries", "4 or more"]
    y-axis "Share of simulations, %" 0 --> 60
    bar [43.3, 48.7, 7.1, 0.9, 0.03]
```

Four turn boundaries bring the game back round to the searching seat. Almost no
simulation gets there, at any budget.

| Per search | 100 simulations | 400 | 1,600 |
|---|---|---|---|
| Simulations run before the gap stop, mean | 62 | 241 | 947 |
| Leaf depth in searched points, median (90th percentile) | 4 (7) | 6 (11) | 8 (15) |
| Game decisions from root to leaf, median (90th percentile) | 26 (61) | 39 (75) | 51 (86) |
| Simulations that reach the seat's own next turn | 0.03% | 0.3% | 0.7% |
| Searches that choose differently from the 100-simulation one | n/a | 5.6% | 10.8% |

- **Sixteen times the budget doubles the depth.** It still ends inside the next seat's
  turn, and it changes the chosen action in about one search in ten.
- **Forced decisions are never nodes.** A decision with one legal action is answered by
  the walk. Of 601 sampled points, 406 had one candidate once mana abilities were set
  aside, so no tree was built there.
- **A searched root is narrow.** 114 of the 195 roots had two candidates; the mean is 2.7
  and the cap is six (`MAX_CANDIDATES`).
- **The walk cap is 48 decisions a simulation.** A deeper tree spends them before it
  reaches a new point: 3% of walks hit the cap at 100 simulations and 13% at 1,600.

Measured at [`a65b8f751`](https://github.com/mtg-by-numbers/gaussian/tree/a65b8f751e3058b05c20b830a4770f4b87191aeb)
with a local trace, seeds 301 to 304.

## 2. It knows every list and nothing about a hand

No belief about hidden cards is formed. Each simulation plays in a world where every
opponent's hand and library are dealt again, evenly, from that opponent's own hidden
cards ([`gx-search::determinise`](https://github.com/mtg-by-numbers/gaussian/blob/c50287226986a1a92832e8e45d126ae4aa029657/crates/gx-search/src/determinise.rs)).

- **The list is exact.** The search has each opponent's true list card for card. That is
  more than a player has, who can at best infer the list from the commander.
- **The hand is unknown and nothing narrows it.** A pass with mana open, a missed land
  drop or a card shown and shuffled away does not move the deal.
- **What an honest version needs** is the hand: which cards an opponent holds given what
  it has done. [Page 25](25-belief-signals-mixing.md) designs that; it is not built.

## 3. Scoring a leaf two turns out

Section 1 says more simulations do not reach further. This section moves the point where
a leaf is scored instead. The base policy plays on from the new node until a number of
turn boundaries have passed, and the leaf is read there.

```mermaid
flowchart LR
  N["new node"] --> S["settle the stack"]
  S --> C["score: control"]:::key
  S --> T["play N turns on"]
  T --> L["score: turn arm"]:::key
```

The control is main's default: `leaf_settle: Settle::Stack`. The turn arm is one more
`Settle` variant and one arm option, 27 added lines on a local branch. It has its own
cap of 160 decisions a turn boundary in place of the walk cap.

| Arm, against three `hbot` seats, seeds 51 to 150 | Win share, 95% interval | Paired difference from the control | Core-seconds a game |
|---|---|---|---|
| Control, 100 simulations | 0.352 [0.314, 0.391] | n/a | 0.83 |
| Two turn boundaries out, 100 simulations | 0.400 [0.365, 0.435] | +0.048 [+0.003, +0.092] | 2.57 |
| Control, 400 simulations | 0.347 [0.314, 0.381] | -0.005 [-0.041, +0.031] | 4.17 |

- **The gain costs 3.1 times the control.** Four times the simulations costs 5.0 times as
  much and lands on the control.
- **Paired directly,** two turns out less the 400-simulation control is +0.052 [+0.010, +0.095].
- **`hbot` is a weaker field than the search arm.** The table is a screen, so the arm was
  then set against the arm it would replace.

| One seat of the turn arm against three control seats | Seeds | Win share, 95% interval | Over an even 0.250 |
|---|---|---|---|
| Seeds 2001 to 2100, as planned | 100 | 0.278 [0.240, 0.315] | +0.028 |
| Seeds 2101 to 2400, added after the first row | 300 | 0.305 [0.284, 0.326] | +0.055 |
| All 400 | 400 | 0.298 [0.280, 0.316] | +0.048 |

- **The planned 100 seeds did not settle it.** Their interval includes an even share.
- **The 300 added seeds do.** They were added because the first row was inconclusive, so
  the pooled row leans slightly in the arm's favour. The added block alone is the fair
  confirmation.
- **No game was capped or stalled** in the 2,800 games of this section.

An earlier run of the same seeds, on a binary with local loop patches, had +0.072 against
`hbot` and 0.320 head-to-head. Between the two runs 45 commits landed, some of which
change which cards compile, so they are two draws of one comparison. One, three and four
turn boundaries were tried only in that earlier run: +0.040, +0.058 and, on 75 seeds, -0.023.

No default has changed.

## 4. What a game costs, and where the time goes

A search game costs 0.83 core-seconds at 100 simulations (section 3's control). A game
with `hbot` at every seat cost 0.008 at `a65b8f751`, so the search is 99% of a search game.

| Where, as a share of game-playing time | Share | Largest part |
|---|---|---|
| Engine step inside simulations | 58.6% | holds most of the two rows below |
| Derived-state pull | 36.9% | characteristics refresh, about 21% |
| Legal listing | 35.2% | cast listing 14.3%, activation listing 7.6% |
| Policy ask (`hbot`) | 15.4% | decoding every listed object, 6.5% |
| World build, once a simulation | 14.6% | listing the root's answers again in the redealt world, 10.8% |

The rows overlap, because a listing includes the pulls it makes. Sampled over 40 search
games with the fixes of section 5 in, at
[`111955bda`](https://github.com/mtg-by-numbers/gaussian/tree/111955bda400ae29e77354465103844f3513dfc9)
plus those fixes.

- **93% of the decisions a walk answers are forced passes:** a priority pass with one
  legal action, 1,891,734 of 2,036,971 (measured at `a65b8f751`). Each pays for a full
  legal listing and a policy ask.
- **The profile is flat.** No single accident is left in games that end. The next gains
  are structural: fewer pulls that refresh characteristics, a cheaper listing at a forced
  pass, one object decode per ask.

## 5. What the measuring fixed

Six defects turned up while the numbers above were taken. Five are merged and one is in review.

<details>
<summary>Full numbers: the six fixes, 6 rows</summary>

| Found as | Cause | Fix | Effect |
|---|---|---|---|
| a step in the pinned bench rows | a program flag that scanned every card on each cast listing | [#2492](https://github.com/mtg-by-numbers/gaussian/pull/2492): decided once per program | real game, a decision: 17,454 to 11,970 instructions with the next row (measured at `111955bda`) |
| the same step | a second flag of the same shape | [#2492](https://github.com/mtg-by-numbers/gaussian/pull/2492) | counted in the row above |
| 1.24 million forced rebuilds in 16 games | a static whose condition reads a designation was always dirty, so every pull rebuilt the effects table | [#2493](https://github.com/mtg-by-numbers/gaussian/pull/2493): rebuilt only when what it reads moved | search games: 4,375 G to 3,501 G instructions with the rows above (measured at `111955bda`) |
| 4 to 5% of games capped | the mana window listed a `{T}` ability that left the cost unpayable (CR 601.2g, 605.3a) | [#2497](https://github.com/mtg-by-numbers/gaussian/pull/2497) | 10 capped games of 200 to 0 |
| one capped game left | a commander's mana value was counted in two zones only (CR 903.3e) | [#2494](https://github.com/mtg-by-numbers/gaussian/pull/2494): counted in every zone | 1 capped game of 160 to 0 |
| a seed that never finished | an op asked again for a cast that could not begin (CR 601.2c) | [#2519](https://github.com/mtg-by-numbers/gaussian/pull/2519), in review | no end to 17 s for the seed's four games |

</details>

### Capped games were loops inside one turn

A game that ends takes 1,150 to 1,910 decisions. A capped game stopped its turn counter
and had one seat repeat the same two or three decisions to the cap of 8,000.

```mermaid
flowchart LR
  P["decision posed"] --> A["seat answers"]
  A --> F{"cost payable?"}:::decision
  F -->|yes| G["game goes on"]
  F -->|no| R["roll back"]
  R --> P
```

- **The engine rolled back without asking,** and posed the same decision over a store
  that was byte for byte the same. A policy with no memory answers as it did.
- **Two causes, both in the engine.** The mana window offered a dead end, and a cost was
  priced differently before and after its card moved to the stack.
- **A harness guard was written and not landed.** With both causes fixed it never fired:
  0 capped games and 0 guard firings in 160 games and in 100 four-search-seat games.
- **A window option that is dropped** is one whose only outcome was that rollback, so no
  reachable game is lost.

### The seed that never finished was a hang

One seed of the four-turn arm did not end. The loop it was in poses no decision, so the
decision cap never fires.

```mermaid
flowchart LR
  H["play the hidden card"] --> C["ask for a cast"]
  C --> B{"cast can begin?"}:::decision
  B -->|yes| D["card is cast"]
  B -->|no| H
```

- **The op** plays the card a hideaway permanent exiled (CR 702.75a). For a nonland card
  it asks the resolving frame for a cast and runs again when that returns.
- **When the cast cannot begin** (no legal choice for a target, CR 601.2c) nothing is
  pushed and the card is still in exile. The first time, turning the card face up
  happened to mark the op done; the second time nothing did.
- **Measured:** the target test ran 919 million times in five minutes for one exiled
  card. With the fix the seed's four games take 17 seconds.
- **Still open:** the card is turned face up before the cast is known to be possible, so
  a refused cast leaves it revealed (CR 601.2e, 734.1). #2519 records that as open in
  the 406.3a row of the [zones rules page](../rules/400-408-zones.md).

## 6. What is not done

- **The turn arm is not on main.** Proposing it as an arm, with no default flip, is a
  small change; it has not been proposed.
- **Not measured on main:** one, three and four turn boundaries, other deck lists, larger
  budgets, and a turn arm with more simulations.
- **A belief over hands** (section 2) and **cheaper forced passes** (section 4) are the
  two structural items the measurements point at.

<details>
<summary>Where it lives</summary>

- The search and its settings: `crates/gx-search/src/sim.rs` (`Config`, `Settle`), `crates/gx-search/src/tree/`.
- The settle walk: `crates/gx-search/src/sim/walk.rs` (`settle`).
- The redeal: `crates/gx-search/src/determinise.rs`.
- The paired harness and its arm names: `crates/gx-run/src/pair/` (`search_arm.rs`); run with `cargo run --release -p gx-run --example pair`.
- The hideaway ops: `crates/gx-core/src/exec/hideaway.rs`; a cast during a resolution: `crates/gx-core/src/control/cast/resolving.rs`.
- The mana window: `crates/gx-core/src/control/activate/sacrifice.rs`.

</details>
