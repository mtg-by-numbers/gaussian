# What each Commander deck costs

What it costs the engine to play each of the 12 precons that are at least 95% supported, measured on real
games with the heuristic bot (`hbot`) at every seat, so a deck that plays far dearer than the others is named
and profiled. An outlier is a reason to profile, not a failure ([#4348](https://github.com/mtg-by-numbers/gaussian/issues/4348)).
The same games, fewer of them, are the fast, wide check on a pull request: it plays them at the pull request's
base and at its head and flags the big rises the per-decision bench rows cannot see.

## The decks

The 12 decks are named by their file ids, never by name: the committed Oracle id lists
`crates/gx-bench/tests/m1/{001,002,004,005,093,094,095,096}.ids.tsv` and
`tools/bench/widecheck/{003,087,098,117}.ids.tsv` (count, Oracle id, section). A card that does not compile
yet is played by a stand-in of the same type and mana value inside the commander's colours; the table says
how many each deck has. The lists are in the repository so a run needs nothing from the machine but the card
data release: CI gets the same games on any runner, and a list only changes in a reviewed pull request.

## The per-deck table, once a day

Each deck plays at all four seats (a mirror table, so the other decks at the table do not move its figure),
with automatic payment, at fixed seeds. The count is the user instructions of the `play` process (release
build) less those of the same table stopped before its first decision, which leaves out the card pool, the
deck links and the deal. Instructions rank the decks; wall time is not taken, because the machine is shared.

Each deck plays 1,280 seeds, 20 to a process. At 640 seeds the standard error of a deck's instructions per
decision was 0.2% to 1.9% (measured at `09e68cb531`; the dearest tails, decks 005 and 093, are the widest), so
1,280 keeps every deck near 1.3% or under, far inside the spread between decks. The run takes about a minute on 8
cores. A game that hits a cap, stalls or breaks is replayed alone and its count taken out of its block: one
loop to the decision cap costs as much as a hundred games.

<!-- deck-cost:begin (generated) -->
Measured at `09e68cb531` on 2026-12-21: each deck at all four seats (`hbot`, automatic payment), seeds 1 to 1,280, 15,342 games, release `play`, user instructions less the table's setup (`tools/bench/widecheck.py daily`). Multiples are of the median deck; a deck is flagged at a robust z over 3.5 (log scale, median and 1.4826 x MAD over the decks) on cost per game or per decision, with the factor that drives it. No deck is flagged; the dearest per game is 117 at 1.82x the median. The median deck, measured at `09e68cb531`: 57.3k instructions a decision, 126M a game (the absolute figures of every deck are in the data file).

<details>
<summary>The 12 decks, dearest per game first</summary>

Games that hit a cap or stalled (`capped`) and games that ended in an error or a panic (`broken`) are replayed alone and left out of the figures.

| deck | stand-ins | games | capped | broken | turns/game | decisions/turn | per decision (x median) | per turn (x) | per game (x) | z (decision) | flag |
|---|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|---|
| 117 | 3 | 1,280 | 0 | 0 | 49.4 | 54.2 | 1.50 | 1.74 | 1.82 | +2.0 |  |
| 087 | 4 | 1,280 | 0 | 0 | 50.0 | 46.3 | 1.62 | 1.61 | 1.70 | +2.3 |  |
| 005 | 0 | 1,279 | 0 | 1 | 56.7 | 45.0 | 1.13 | 1.09 | 1.30 | +0.6 |  |
| 004 | 0 | 1,280 | 0 | 0 | 40.5 | 55.6 | 1.13 | 1.35 | 1.15 | +0.6 |  |
| 098 | 0 | 1,277 | 3 | 0 | 39.4 | 47.0 | 1.34 | 1.35 | 1.12 | +1.4 |  |
| 093 | 0 | 1,280 | 0 | 0 | 42.7 | 48.8 | 1.09 | 1.14 | 1.03 | +0.4 |  |
| 095 | 1 | 1,266 | 0 | 14 | 50.5 | 46.6 | 0.91 | 0.91 | 0.97 | -0.4 |  |
| 094 | 1 | 1,280 | 0 | 0 | 39.4 | 46.2 | 0.85 | 0.85 | 0.71 | -0.7 |  |
| 001 | 0 | 1,280 | 0 | 0 | 38.0 | 47.0 | 0.83 | 0.84 | 0.67 | -0.9 |  |
| 003 | 0 | 1,280 | 0 | 0 | 36.4 | 46.0 | 0.88 | 0.87 | 0.67 | -0.6 |  |
| 002 | 0 | 1,280 | 0 | 0 | 29.7 | 44.1 | 0.90 | 0.85 | 0.53 | -0.5 |  |
| 096 | 0 | 1,280 | 0 | 0 | 35.4 | 44.4 | 0.73 | 0.69 | 0.52 | -1.5 |  |

</details>
<!-- deck-cost:end -->

Its data file [`deck-cost.json`](deck-cost.json) keeps one run a day, the newest 120. To re-make both:

```sh
cargo build --release -p gx-bench --bin play
python3 -I tools/bench/widecheck.py daily --bin target/release/play --out .spike/deck-cost \
  --data docs/bench/deck-cost.json --page docs/bench/deck-cost.md
```

## The fast, wide check on a pull request

`tools/bench/widecheck.py ci --base SHA` builds `play` at the base and at the head (the `fast` profile, about a
minute each at 4 jobs; a build of the same inputs is taken from the runner box's cache) and plays 300 games at fixed
seeds on both: each deck's mirror table for 16 seeds, six fixed mixed pods of four decks in four seat orders
for 4 seeds, and each deck's mirror once with a search seat (tree search, 16 simulations) at seat 0. Each game
is its own process, less its table's setup, so every game has its own count, exact to about 1,000 instructions
in 160 million. Playing the corpus takes about 13 seconds a side on 8 cores; with both builds the check took
163 seconds on #6518, and about a minute and a half when the base build is in the cache. The `fast` profile's counts differ
from release, but both sides use it and only their ratio is read: on #6518 the two profiles flag the same decks
within a point (below).

Only games whose play hash is the same on both sides drive the flags: the same game on both sides compares
instructions, like for like. It flags:

| What | Over |
|---|--:|
| the corpus total, over the games whose play is the same | +2% |
| one deck, over its mirror games whose play is the same | +10% |

A single game's rise is a pointer, never a flag: a game over +25% with the same play is named, with its replay
command, so the cost can be found, but the corpus and deck lines carry the verdict. One game's count rises for
reasons a rule fix brings (a longer combat, one more trigger) and would turn every such fix red.

A game whose play changed is compared per decision and printed as advisory (`play changed`), never a flag: two
different games differ in cost per decision for reasons that are not cost. Every game it cannot compare is a
flag, never a silent drop: a game on one side only, a process that failed or timed out on either side, a game
that now ends in a cap, a stall, an error or a panic where the base's ended, and a game whose table setup has
no count. Each process has a time limit (30 seconds and 10 a game), and the whole run a deadline (420 seconds
from the start, builds included): what has not started by then is flagged as unplayed, and what finished is
still compared.

It prints the 10 games that rose most, each with the command that replays it under `perf stat` or Callgrind:
`python3 -I tools/bench/widecheck.py replay KEY --bin PLAY [--callgrind]`.

It is report-only: `ci` exits 0 on a flag unless `--blocking` is passed. It becomes blocking once a week of
runs on pull requests shows no false alarm.

Why it exists: the gated bench rows play fixed positions, decision by decision. A change that costs only in
whole games, because the positions that pay it never come up in a fixed row, passes them. The change merged
as #6518 re-listed every hand cast when a mana ability's condition was read: whole-game rows rose 12% to 30%
and every per-decision row less than 0.1%. On the commits just before and after it, this check flags:

| Profile | Corpus | Deck 087 | Deck 098 | Deck 117 | Games over +25% (pointers) |
|---|--:|--:|--:|--:|--:|
| `fast` | +7.56% | +30.23% | +24.59% | +23.46% | 36 |
| release | +7.76% | +30.96% | +24.64% | +23.33% | 36 |

Every one of the 300 games kept its play, so every one drives the flags. Across two docs-only commits, each side
built on its own, it stays quiet: the corpus at +0.00% and no game past +0.04%. (A diff that changes nothing `play` is built from ends before building: QUIET.)

## Drift: every merge's cost, chained

The per-pull-request limits above cannot stop creep: many merges each under the line add up. Every merge to main
is also measured once a day, its parent against itself over the same 300 games, and the ratios are chained since a
fixed reference: [deck-cost-drift.md](deck-cost-drift.md) has the method, the running total and the merges that
cost most.
