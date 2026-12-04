# Policy A/B

Report-only: no gate, no pinned number. Produced by the paired harness
(`cargo run --release -p gx-search --example pair`); each number below is
tagged by the commit it was measured at. Intervals are `mean +- 1.96 * sd /
sqrt(n)` over the seed blocks, beside the null a pairing with no edge gives.

## search-flat-16 against heuristic (commit 8ecd390eaa)

One `search-flat-16` seat (16 simulations, 48-decision walk) against three
`heuristic` seats, seeds 1..10, all four rotations, fixed decks.

| Measure | Value at 8ecd390eaa |
| --- | --- |
| Games | 40 played, 0 capped, 0 excluded (8ecd390eaa) |
| Win share | 0.1250, interval 0.0154 to 0.2346, null 0.25: below the null (8ecd390eaa) |
| Mean place | 2.6750, interval 2.4012 to 2.9488, null 2.5: spans the null (8ecd390eaa) |

Self-check at b45b41b560: `search-flat-16` against itself, seeds 1..4, sits at
parity (win share 0.2500, place 2.5000).

The flat strategy over the heuristic walk does not yet beat the heuristic at
this budget. The tree strategy (SR2B) is the arm the S3 yardstick needs; it
plugs into the same slot.

## search-tree against heuristic (this branch, tagged 6934a32a+filter)

One `search-tree-<sims>` seat (SR2B's tree, 48-decision walk) against three
`heuristic` seats, all four rotations, fixed decks. Two changes sit in these
runs beside S3's value rescale: a priority mana ability (action class `0x20`)
is never a searched candidate, because the base policy pays mana (D1 (b)) and
activating one keeps priority, so such an edge spent the budget without ever
reaching the opponents' actions. A point whose list holds only a pass and mana
abilities is one candidate, which the walk applies instead of searching.

Numbers are tagged `6934a32a+filter`: measured on 6934a32a0 with the
candidate filter this section describes and nothing else (a lane commits
nothing; the landing commit is that tree). Reproduce with
`cargo run --release -p gx-search --example pair`.

| Arm, seeds | Games | Win share (null 0.25) | Mean place (null 2.5) |
| --- | --- | --- | --- |
| search-tree-100, 1..10 | 40, 0 capped, 0 stalled | 0.0750 [0.0002, 0.1498], below (6934a32a+filter) | 2.7500 [2.4074, 3.0926], spans (6934a32a+filter) |
| search-tree-100, 11..50 | 160, 0 capped, 0 stalled | 0.0312 [0.0053, 0.0572], below (6934a32a+filter) | 2.8438 [2.7082, 2.9793], worse (6934a32a+filter) |
| search-tree-400, 1..10 | 40, 0 capped, 0 stalled | 0.0500 [-0.0153, 0.1153], below (6934a32a+filter) | 2.6250 [2.2883, 2.9617], spans (6934a32a+filter) |

Cost per search (the harness's tree cost row; the time is the run's wall time
less a heuristic-only run's over the same seeds, on one core of the dev box:
107.1 s less 1.8 s over 50,061 searches for the first row, 154.4 s less 0.9 s
over 13,429 for the second):

| Arm | Nodes | Decisions walked | Replayed | Time per search |
| --- | --- | --- | --- | --- |
| search-tree-100 (seeds 11..50) | 47.9 | 133.7 | 230.0 | about 2.1 ms (6934a32a+filter) |
| search-tree-400 (seeds 1..10) | 200.4 | 788.0 | 1657.1 | about 11 ms (6934a32a+filter) |

Fewer nodes per search than the S3 rows because a point that held only a pass
and a mana ability is no longer searched at all, and no node holds a mana
edge. PUCT still concentrates: on the tree test's 10 roots at 100 simulations
the mean top-edge share is 0.855 against a uniform 0.395 (6934a32a+filter).

The tree still loses to the heuristic at both budgets, though less: over seeds
11..50 the win share rose from 0.0125 to 0.0312 and the mean place from 2.8937
to 2.8438 (6934a32a+filter). The cost row's count of choices that differ from
the heuristic's is 6,071 of 50,061 searches over seeds 11..50, by the base
code's class and the chosen code's (`legal::class`, high nibble):
`0x10->0x00` 3,880, `0x30->0x00` 1,029, `0x00->0x40` 480, `0x00->0x30` 259,
`0x10->0x30` 148, `0x30->0x30` 86, `0x50->0x50` 65, `0x70->0xf0` 41,
`0xf0->0x70` 38, `0x10->0x40` 22, `0x30->0x40` 13, `0x80->0xf0` 8,
`0x70->0x70` 2 (6934a32a+filter). Pass to a mana ability is gone: it was
37,318 of the S3 counts. The land counts too, and for the same reason as
before: in 3,880 searches the heuristic played a land and the tree passed
instead, because the leaf values a card in hand at 2 and a land on the
battlefield at 1, so a land drop scores as a loss.

What is left is the leaf, which is an owner decision: a land and a played
card are worth at least the card in hand, and the S3 experiment below (the
leaf's hand weight at 0) is the measure of how much that is worth.

<details>
<summary>Before: the S3 rows at 85481eb33a, when a mana ability was a candidate</summary>

One `search-tree-<sims>` seat (SR2B's tree, 48-decision walk) against three
`heuristic` seats, all four rotations, fixed decks. Before these runs the tree
rescales each node's values to their span before PUCT (S3). With the leaf's
differences between actions near 1% of the pot, the visits had stayed near
uniform: on the tree test's 10 roots at 100 simulations, the mean top-edge
share was 0.428 against a uniform 0.420 before the rescale and 0.838 after it
(85481eb33a).

| Arm, seeds | Games | Win share (null 0.25) | Mean place (null 2.5) |
| --- | --- | --- | --- |
| search-tree-100, 1..10 | 40, 0 capped, 0 stalled | 0.0250 [-0.0240, 0.0740], below (85481eb33a) | 2.7500 [2.4074, 3.0926], spans (85481eb33a) |
| search-tree-100, 11..50 | 160, 2 capped, 0 stalled | 0.0125 [-0.0022, 0.0272], below (85481eb33a) | 2.8937 [2.7549, 3.0326], worse (85481eb33a) |
| search-tree-400, 1..10 | 40, 1 capped, 0 stalled | 0.0625 [-0.0033, 0.1283], below (85481eb33a) | 2.7375 [2.4059, 3.0691], spans (85481eb33a) |

Cost per search (the harness's tree cost row; the time is the run's wall time
less a heuristic-only run's over the same seeds, on one core of the dev box):

| Arm | Nodes | Decisions walked | Replayed | Time per search |
| --- | --- | --- | --- | --- |
| search-tree-100 (seeds 11..50) | 100.1 | 131.3 | 311.2 | about 2.4 ms (85481eb33a) |
| search-tree-400 (seeds 1..10) | 397.0 | 719.1 | 1699.1 | about 10 ms (85481eb33a) |

The tree loses to the heuristic at both budgets. The cost row's count of
choices that leave the heuristic's shows why. Over seeds 11..50:

- In 3,908 searches the heuristic played a land and the tree passed instead.
  The leaf values a card in hand at 2 and a land on the battlefield at 1, so a
  land drop scores as a loss.
- In 37,318 searches the heuristic passed and the tree activated a mana
  ability with priority instead. This keeps priority, so the walk's horizon
  never sees the opponents act.

Experiment (85481eb33a with the leaf's hand weight set to 0, not committed):
`search-tree-100`, seeds 1..10, 40 games (3 capped), win share 0.2958
[0.1333, 0.4583] (spans the null), mean place 2.1000 [1.7617, 2.4383]
(better than the null). The leaf, not the tree, is what holds the search
back. Next:

- a land and a played card are worth at least the card in hand in the leaf;
- mana abilities with priority leave the searched candidates (D1 (b): mana
  belongs to the base policy).

Then re-run this table.

</details>
