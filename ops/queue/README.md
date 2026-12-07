# ops/queue

Not in use: the merge queue is off, and landing is the `pr` check, a sweeper and a 2-hourly gate on main
([`docs/hld/23-merge-queue.md`](../../docs/hld/23-merge-queue.md)). These files are kept for the record.

The rulesets the merge queue's cutover and rollback apply (`tools/ci/queue.sh cutover|rollback`):
`ruleset-native.json` and `ruleset-batch.json`. The design and its runbook are
[`docs/hld/23-merge-queue.md`](../../docs/hld/23-merge-queue.md#runbook).
