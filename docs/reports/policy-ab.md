# Policy A/B: search against the heuristic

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
