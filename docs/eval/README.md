# Evaluation panel: is the leaf ladder converging

The leaf a search scores its positions with is improved one stage at a time: the ladder of
[what a position is worth](../blog/25-belief-signals-mixing.md#3-the-plan-a-ladder-one-rung-at-a-time).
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
[converging or diverging](../blog/25-belief-signals-mixing.md#5-converging-or-diverging):

- **Converging:** no screen measure leaves its interval the wrong way, at least one leaves it the right
  way, and the head to head has its lower bound above an even share (a quarter of four seats). The stage
  becomes the champion.
- **Diverging:** calibration gets worse beyond its interval, or a learned stage's held-out gap widens
  while its held-out loss stops falling, or the head to head has its upper bound below an even share.
  Its key goes back and the stage is split in two.
- **Flat:** anything else. The stage stays as an arm, off.

The verdict is a report. No threshold on this page gates a merge, and no default moves because of it:
a default moves only by the owner's rule, in its own change.

## Where the numbers come from

The `eval` workflow plays the current stage on the report runners on a schedule: a small screen and
paired runs of the stage's arm against the default bot and against the champion, as
`tools/eval/stage.toml` names them. `tools/eval/panel.py` turns their output into one run document,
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
  target/release/examples/pair --candidate search-tree-25 --field hbot --seeds 1..50 --commit SHA
```
