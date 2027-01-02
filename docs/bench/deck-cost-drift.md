# The chained drift: what every merge to main cost

A limit per pull request cannot stop creep: at about 90 merges a day, +2% each halves speed in 35 merges and
+0.5% each in 139. So every merge to main is measured too, its parent against itself (`HEAD^1` to `HEAD`) over the
fast, wide check's 300 games ([deck-cost.md](deck-cost.md)), and the ratio over the games whose play is the same on
both sides is kept: like for like, so a merge that re-deals games does not move it. Multiplied in order, these ratios
give the drift since any commit, however many games changed along the way. A merge that changes nothing `play` is
built from costs exactly nothing and is not built; one that was not measured is listed as such and left out of the
product, never counted as free. Two builds of the same source agree to 0.0005% on the corpus (measured at
`3994324895` and `bd33ad308b`), so a day of about 90 merges chains to well under 0.01% of noise.

## Once a day

opsd dispatches the `pins` workflow once a day at 07:00 UTC (gaussian-ops D-BENCH-DAILY-1221). Its `drift-plan`
job lists the first-parent merges since the ledger's last that change what `play` is built from and deals them, in
order, into contiguous runs of at most 20, one per `drift` shard (at most `GX_DRIFT_SHARDS`, 8 by default; each a
30-minute job). Each shard builds every commit of its run incrementally in a source directory kept on its runner
between days, takes a build the box cache already holds, puts each new one there, and plays each build once: as the
head of one merge and the base of the next. A warm merge took 48 s (median; 71 s at the 90th percentile, a loaded
machine at 8 jobs), so 20 fit a shard with time left for its first build. The `drift-retro` job appends the
shards' records to [`deck-cost-merges.json`](deck-cost-merges.json) (the last 30 days; older merges fold into one
product), rewrites the section below and uploads the day's retro for opsd. A day with more merges than the shards
hold says so in both jobs and in the retro: the ledger stops before the first merge that did not fit, and the next
run measures it first.

The retro (`retro.md`, `retro.json`) holds the drift since the last retro and since the reference, every merge since
the last retro by cost, the 10 that cost most with the command that replays and profiles each, and for each merge
over +0.5% why the pull request check let it through (under its threshold, play changed so the check called it
advisory, an accepted rule cost, or not measured). opsd files one retro issue a day, or updates the open one, when
the drift since the last retro is over 0.1%. A rule fix whose cost is accepted carries the label `accepted-cost` and
a body line `Accepted cost: <rule id>`: it still counts in the drift and is listed apart. The reference commit is the
owner's, in `docs/hld/spec/widecheck-reference.json`: the commit the bench's drift reference names.

<!-- deck-cost-drift:begin (generated) -->
Measured at `d7f73b2143` on 2027-01-02: the chained drift since the reference `8d689d0b3b` is **+5.790%** over 665 merges (278 measured, 222 not measured and left out). Each merge's figure is its exact instruction ratio over the games whose play is the same (`tools/bench/drift.py`).

<details>
<summary>The 10 merges that cost most since the reference</summary>

| merge | cost | accepted rule cost |
|---|--:|---|
| #7067 | +1155.103% |  |
| #7023 | +17.456% |  |
| #6748 | +0.513% |  |
| #7076 | +0.500% |  |
| #7261 | +0.308% |  |
| #7234 | +0.302% |  |
| #6993 | +0.275% |  |
| #7017 | +0.250% |  |
| #7092 | +0.243% |  |
| #7240 | +0.229% |  |

</details>
<!-- deck-cost-drift:end -->

To measure a run of merges by hand (each commit built in turn in one source directory, each build played once):

```sh
python3 -I tools/bench/drift.py chain --from SHA --to origin/main --src .spike/drift-src --records .spike/drift.jsonl
python3 -I tools/bench/drift.py ledger --records .spike/drift.jsonl --retro .spike/retro --page docs/bench/deck-cost-drift.md
```
