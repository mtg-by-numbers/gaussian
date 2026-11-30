# The merge queue: runbook

One page for whoever lands changes or keeps the queue moving. The design and its reasons
are [`docs/hld/23-merge-queue.md`](../../docs/hld/23-merge-queue.md). **Status: design.**
Each command below works from the migration step named in its section; until cutover
(step 3) main still lands through the native queue.

```mermaid
flowchart LR
  A["label queue"] --> B{"pr check<br/>green?"}
  B -->|no| F["fix, push"] --> B
  B -->|yes| C[("batch")]
  C --> G{"gate"}
  G -->|green| M["merged"]
  G -->|red| S["split"] --> X["culprit leaves:<br/>fix, then label again"]
```

## Queue a pull request (from step 3)

```sh
gh pr ready N                          # a draft runs no checks and cannot queue
tools/ci/queue.sh add N M ...          # posts the queue command and the label, or says why it refused
tools/ci/queue.sh remove N             # takes it out, wherever it is
tools/ci/queue.sh status               # the engine, the queued pull requests in order, the pools
```

- `add` refuses a draft, a red `pr` check, and a protected path (`AGENTS.md`, "Protected
  paths") without the label `owner-ok`. Only the owner adds that label.
- Before queueing several, run `python3 tools/ci/intersect.py N M ...`. A `TEXTUAL` pair
  cannot share a batch: queue the first, rebase the second when the first has merged.
- Never push to a queued pull request. `remove`, push, wait for `pr`, `add` again.
- Never turn on auto-merge. Under the batched queue it does nothing useful, and after a
  rollback it would queue the pull request on the native queue unasked.

## Read a batch (from step 2)

```sh
python3 tools/ci/queue_stats.py --live                 # the batch in test, its members, each job's state and time
gh pr list --search 'head:mergify/merge-queue/' --json number,title,statusCheckRollup
python3 tools/ci/queue_stats.py --since 6h             # one row per finished batch, then the measures
```

A batch is a draft pull request on a `mergify/merge-queue/<id>` branch; its description
lists its members in order. Its checks are the gate's groups (`static`, `lint`,
`test N/K`, `bench N/B`) and the status `gate`, which is the only one the queue reads.

## A red batch

Do nothing first: the queue splits it and finds the culprit in at most three more runs.
Then:

| What you see | Do |
|---|---|
| a pull request left the queue, a step named in its `gate` status | fix it in its worktree, push, wait for `pr`, `queue.sh add` it again |
| it left by elimination (it was last and every other part passed) | rebase it onto main; if `pr` is green, label it once more |
| the same pull request left twice | stop; read both logs; do not label it a third time without a fix |
| `gate` pending for more than 12 minutes | a job is waiting for a runner: `ops/runner/worker.sh status` |
| every batch red on the same step | main is red, or the runners are unwell: hold the queue (below) |
| a job ended `gate: TIMEOUT` twice | hold the queue; a timeout is a runner or a too-long test, never a reason to raise a limit |

## Hold and release the queue

```sh
tools/ci/queue.sh hold "why"           # removes `queue` from every queued pull request and records the list
tools/ci/queue.sh release              # labels them again, in the recorded order
```

Hold when main is red and the fix is not ready, when runners are being restarted, and
for the whole of a cutover or rollback. A fix for a red main lands from a `hotfix/*`
branch, which goes to the front; add the label `hotfix` only if the batch in test
cannot pass without it.

## Add a runner, change a pool

```sh
ops/runner/worker.sh check BOX
ops/runner/worker.sh bootstrap BOX --runners N --labels gaussian-batch   # or gaussian-pr
ops/runner/worker.sh status BOX
gh variable set GX_BATCH_RUNS_ON --body '["self-hosted","gaussian-batch"]'
gh variable set GX_PR_RUNS_ON    --body '["self-hosted","gaussian-pr"]'
gh variable set GX_TEST_SHARDS   --body 2
```

- The pools and the shard counts are repository variables: no pull request, and the next
  run reads the new value. `gh variable list` shows what is set.
- A machine that is shared, or runs at low priority, carries the `pr` label only.
- `bootstrap` sets each runner's core budget (`GX_JOBS`: the machine's cores over its
  runner count) and builds once before the runner goes online, so its first job is warm.
- Raise a shard count when that group's 95th-percentile job time passes 6 minutes
  (`queue_stats.py` prints it). Never raise a timeout.
- At eight or more batch runners, raise `max_parallel_checks` to 2 in `.mergify.yml`
  (a pull request, owner review): the halves of a split then run side by side.

## Cutover and rollback (owner)

Both are three settings and take minutes; neither needs a pull request. The queue
configuration must already name main as a base (its own pull request, landed earlier);
`cutover` checks that first and stops if not.

```sh
tools/ci/queue.sh cutover              # prints every step and its check; changes nothing
tools/ci/queue.sh cutover --apply      # runs them; the first failed check stops it
tools/ci/queue.sh rollback --apply     # the reverse
```

| | Cutover to batches | Rollback to the native queue |
|---|---|---|
| repository variable `QUEUE_ENGINE` | `batch` | `native` |
| ruleset on main | `ops/queue/ruleset-batch.json`: requires `pr`, only the queue app updates main | `ops/queue/ruleset-native.json`: the native queue, requires `gate` |
| open pull requests | auto-merge off, label `queue` | label off, auto-merge on |
