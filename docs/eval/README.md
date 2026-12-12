# Evaluation panel: is the leaf ladder converging

The leaf a search scores its positions with is improved one stage at a time: the ladder of
the leaf ladder, hypothesis H10 of [the search bot page](../search-bot.md#what-we-want-to-test-and-why).
This page puts the same five measures of every stage side by side, so a stage that makes things worse is
seen at once and not only by someone rereading the reports.

<!-- eval:panel -->

## What each tile measures

| Measure | What it asks | Where it comes from |
|---|---|---|
| Calibration | are the leaf's shares right about who wins | `leaf_screen`: log loss of the share vector against the winner, over sampled positions |
| Discrimination | are sibling edges ranked the way their outcomes are | `leaf_screen`: regret of the leaf's best edge against playouts from each edge |
| Head to head | does the stage's arm beat the champion before it | `pair`: win share in seat-rotated games on the same deals, with the seed-block interval; the read against the default bot sits beside it |
| Edge spread | does the leaf tell siblings apart | `leaf_screen`: the gap between a point's best and worst edge, as a share of the pot |
| Mid-stack leaves | are leaves scored with a spell still on the stack | `pair`'s tree cost line: the share of leaves scored on a stack |

## The verdict

Each stage is read against the stage before it, by the rule of
converging or diverging:

- **Converging:** no screen measure leaves its interval the wrong way, at least one leaves it the right
  way, and the head to head has its lower bound above an even share (a quarter of four seats). The stage
  becomes the champion.
- **Diverging:** calibration gets worse beyond its interval, or a learned stage's held-out gap widens
  while its held-out loss stops falling, or the head to head has its upper bound below an even share.
  Its key goes back and the stage is split in two.
- **Flat:** anything else. The stage stays as an arm, off.

The verdict is a report. No threshold on this page gates a merge, and no default moves because of it:
a default moves only by the owner's rule, in its own change.

## The rule table

`pair`'s sequential read (`--seq`) has one list of settings, `crates/gx-run/src/pair/seq/rule.rs`:
each row is a key, the flag that gives it, its type and range, its default and whether it is
built. A setting is given either as its flag or as its key in a TOML `[rule]` table that
`pair --rule FILE` reads, through the same row, so a key means the same both ways. Nothing
here is in force: the default-move rule waits on the owner's word (its design's chunk R6),
and every default below is the read `pair` made before the table existed.

```toml
[rule]                    # pair --rule FILE: the keys of a read
delta = 0.05              # the gain over 0.25 the read tests for (--seq); no read without it
start = 20                # the first block a verdict is read at
cap = 200                 # the most blocks read; a trunc read decides on the cap's block
bounds = "trunc"          # "wald" or "trunc"

[rule.gate]               # pair --rule FILE --rule-read gate: [rule]'s keys, then these over them
alpha = 0.05
beta = 0.03
accept_at = 2.879         # fitted to the cap (pair calibrate, design R1c)
cut_at = 0.5
```

- **One source.** A setting given both as a flag and in the table is refused, naming the key and
  its flag. Flags the table leaves out still apply (`--tried 3 --rule FILE`).
- **Strict.** An unknown key, a wrong type or a value out of range is refused with `file:line` and
  the key. A **reserved** key is read, its default accepted, and any other value refused with "not
  built yet", never ignored. Tables outside `[rule]`, and `[rule.NAME]` tables other than
  `--rule-read`'s, are not read.
- **Recorded.** The result document then carries `"rule": {"path", "read", "fnv1a64"}` after
  `command`: the file, the read, and an FNV-1a hash of the table read (`[rule]`'s keys with the
  read's over them, in key order). Without `--rule` the document is as before.

<!-- main-table -->
| Key | Flag | Meaning | Default | Built |
|---|---|---|---|---|
| `delta` | `--seq` | The gain over the null the read tests for, above 0 and below 0.75; without it there is no read, and a setting of the read is refused | none | built |
| `tried` | `--tried` | Arms tried in the family: the accept side reads `alpha / tried` (Wald's `ln((1 - beta) tried / alpha)`) | `1` | built |
| `alpha` | `--seq-alpha` | The false-accept rate, before the division by `tried`, above 0 and below 1 | `0.05` | built |
| `beta` | `--seq-beta` | The false-reject rate; Wald's reject bound is `ln(beta / (1 - alpha))` for both shapes | `0.05` | built |
| `start` | `--seq-start` | The first block a verdict is read at; at most `cap` | `10` | built |
| `cap` | `--seq-cap` | The most blocks read | none: the seed range | built |
| `bounds` | `--seq-bounds` | `"wald"`: flat bounds, undecided at the cap. `"trunc"`: `accept_at` before the cap, and on the cap's block accept iff the ratio is above `cut_at`; needs `cap` within the seed range | `"wald"` | built |
| `accept_at` | `--seq-accept-at` | `trunc`'s fitted accept bound, in log-likelihood-ratio units, above the reject bound | none | built |
| `cut_at` | `--seq-cut-at` | `trunc`'s cut on the cap's block, above the reject bound | none | built |
| `statistic` | `--seq-statistic` | What the read decides on: `"win"` (win share) or `"place"` (mean place, read for a fall: `delta` is the fall, 0.15 in the rule's design) | `"win"` | built |
| `null` | `--seq-null` | The statistic's null | `0.25` (`2.5` for place) | built |
| `place_win_margin` | `--seq-place-win-margin` | With `statistic = "place"`: the compound read, which also reads win share for no worse than 0.25 less this (H0 0.25 - margin against H1 0.25, the same bounds); it rejects at either half's first reject and accepts once both have. The document's `seq` adds `win_half` | none | built |
| `stall_policy` | `--stall-policy` | `"drop-game"`: a stalled game leaves its seed's block, the others kept. `"drop-seed"`: the seed's whole block is dropped (every arm's, with `--seats`), the seed counts toward `cap`, and the document lists `dropped_seeds`. Needs no `delta` | `"drop-game"` | built |
| `stall_worst_fill` | `--seq-stall-worst-fill` | An accept must also hold with each dropped block read as the statistic's worst value (win share 0, place 4), in seed order; a reject needs no such check | `false` | built |

An A/A run seats an arm against itself on other seeds: `NAME@twin` is the arm `NAME` with every
seed it is given salted (`arm::TWIN_SALT`), so `--candidate X --field X@twin` reads two equal arms
that differ by luck, where `X` against `X` scores exactly the null.

A flag is `--seq-` and its key with `-` for `_`, but `--seq` (`delta`), `--tried` and
`--stall-policy`. `tools/eval/stage.toml` holds the rule's reads, commented out until R6.

## Where the numbers come from

The `eval` workflow plays the current stage on the report runners on a schedule: a small screen and
paired runs of the stage's arm against the default bot and against the champion, as
`tools/eval/stage.toml` names them, with the four deck lists it plays (`lists` and `decks`).
`tools/eval/run.py` fails the job when no part of the panel was produced. `tools/eval/panel.py` turns their output into one run document,
adds it to the stages the previous run carried, and uploads the set as the run's artifact. The pages build
downloads the newest one and draws this page from it; with none, each tile says there is no run yet.
Position sets, playouts and any trained weights stay on the runner: only the summary travels, and no
number here is typed by hand. The runs on a runner are small, so their intervals are wide; the larger
runs a stage is decided by are in the [reports](../reports/README.md).

## Depth and cost

A cheaper walk or settle buys simulations with depth, so an arm is also read by how deep its leaves
reach and what a game costs. The tree cost line `pair` prints carries, per arm, the median and 90th
percentile of a scored leaf's depth in searched points and in game decisions from the root, and the
share of scored simulations whose leaf stands in the seat's next turn. `tools/eval/core_seconds.py`
runs a `pair` command under `/usr/bin/time` and divides its CPU seconds by the games and decisions the
run printed:

```sh
python3 tools/eval/core_seconds.py --json target/eval/cost.json -- \
  target/release/pair --candidate search-tree-25 --field hbot --seeds 1..50 --commit SHA
```

## The ladder

`tools/eval/ladder.py` plays every bot arm against the fixed ladder in `tools/eval/ladder.toml` (a
fixed weak field can be exploited, so the rungs hold the heuristic bot and search arms; they never
change because an arm did well) and prints one report: win share, capped share, CPU seconds a game
and peak memory for each arm by rung, each arm's worst rung, and, against today's default, the
head-to-head read, the paired difference over seed blocks in the `hbot` field, the CPU ratio and the
`D25:` line (`pass`, `fail` or `not separated`; under 50 blocks it prints `too few blocks for a
verdict`). A finished result is reused, so a stopped run resumes.

```
python3 tools/eval/ladder.py --bin target/release/pair --arm 'search-tree-100[x=1]' \
    --seeds 1..50 --jobs 8 --commit "$(git rev-parse HEAD)" --out target/ladder
```

Options: `--rungs A,B` plays only those rungs (commas inside `[...]` do not split); `--fixed-decks`
(or `lists = "fixed"` in the config) leaves out `--lists`, `--decks` and `--standins` so `pair` plays
its built-in fixed decks, the games of the earlier studies; `--record DIR` is passed on to every run
for the mistake counters. The seeds are cut into chunks (`--chunk N` seeds, config `chunk`), each its
own `pair` run with a time limit (`--timeout S`, config `timeout`), played in turn over every arm and
rung so the CPU ratio of two arms compares them under the same load. A stopped run starts again at
its first unfinished chunk; a chunk that times out is listed in the report and in `ladder.json`
(`timed_out`), never dropped in silence, and the run then exits 1.

Name `search-tree-100` (today's default) among the arms to get the paired read; `--out` is under
`target/`. The report is also written to `DIR/ladder.json`; results are not kept in the repository.
