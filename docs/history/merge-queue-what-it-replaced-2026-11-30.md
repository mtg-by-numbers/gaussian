# What the batch queue was to replace: the native queue, measured 2026-11-30

Filed as measured and not rewritten. The design is [the batched merge queue](../hld/23-merge-queue.md);
it was declined on 2026-12-04 and main still lands through the native queue.

The native queue builds one merge group per entry and runs the whole gate on each. Its
documentation says so: merge limits "do not combine `merge_group` builds". When an entry
fails or leaves, every group behind it is rebuilt and gated again.

| Measured on 11-30, 16:40Z to 19:25Z, native queue | Value |
|---|---|
| gate runs per merged pull request | 3.08 (37 for 12) |
| runner minutes per merged pull request | 39.6 |
| queue to merge, median and 90th percentile | 28.6 and 43.5 minutes |
| longest job | 1,036 s; 35 runs over 600 s |
| batch runners busy | 83% to 86% |

Source: `python3 tools/ci/queue_stats.py --engine native --since 2026-11-30T16:40:00Z
--until 2026-11-30T19:25:00Z`, main at `cfd86e2`. The gate itself took 700 s to 963 s in
one job; `bench-regress` was 553 s to 644 s of that and `bazel-test` up to 243 s.
