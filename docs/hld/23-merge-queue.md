# The batched merge queue

How a change lands on main: a pull request passes a short check, joins a **queue batch**
of up to eight (a batch, on this page), and the batch pays for the full gate once. No
test is cut to go faster, and no job runs for more than ten minutes. Terms:
[glossary](../glossary.md#landing); day-to-day commands: [runbook](24-queue-runbook.md).

**Status:** the gate in four groups with one verdict (L6, L7), the ten-minute cap (L6),
the bench in the batch (L11) and the tools (`tools/ci/queue.sh`, `lab.sh`, `queue_stats.py`,
`scope.py`, `intersect.py`, `shard.py`) are built. The batch queue's configuration is scoped to
the lab branch `queue-lab`; main's queue is still the native one, described under
[What it replaces](#what-it-replaces), until the cutover ([Migration](#migration-and-rollback)).

```mermaid
flowchart LR
  PR["pull request"] --> C{{"pr check<br/>under 5 min"}}
  C -->|"label queue"| B["batch<br/>of up to 8"]:::key
  B --> G{{"gate, once:<br/>parallel jobs"}}
  G -->|green| M[("main")]:::store
  G -->|red| S["split,<br/>test halves"]
  S --> G
```

## What it replaces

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

## Decisions

A row here binds the configuration and the workflows. L1 to L14 are landing decisions;
they sit beside the lead decisions D1 to D24, which they never override.

<!-- main-table -->
| # | Decision | Alternative, and why not |
|---|---|---|
| L1 | **Engine.** The Mergify app's queue replaces the native `merge_queue` rule. It builds one branch for a batch, runs checks once on it, and splits a red batch itself. | The native queue with a larger group size still dispatches one build per entry. A queue written here would be a second product to build, test and keep. |
| L2 | **Two steps.** A pull request's own check, `pr`, admits it to the queue; the batch's check, `gate`, decides the merge. A push to main is not gated again: its tree is the batch's tree. | One step (the full gate on every pull request) is what costs three runs per merge today. |
| L3 | **Batch size 8, wait 2 minutes, one batch tested at a time.** Batches are cumulative and in queue order (`serial` mode). | Size 10 gains under 10% at the expected red rate and makes a split one round longer. Speculative batches need a second suite's worth of runners (L9). |
| L4 | **Entry is explicit.** `tools/ci/queue.sh add` posts the queue command and the label `queue` on a non-draft pull request to main whose `pr` check is green. A pull request touching a protected path also needs the label `owner-ok`. Removing `queue` takes it out. | Queueing every green pull request would land work that waits on an owner decision. |
| L5 | **Intersection has three grades** ([below](#intersecting-pull-requests)). Textual: never in one batch. Shared file: fixed in the file's shape, so it stops conflicting. Shared crate: allowed in a batch, measured per batch. | Keeping every crate-sharing pair apart would leave batches of one: most engine changes reach `gx-core`. |
| L6 | **The gate is groups, one job each.** `static`, `lint`, `test` and `bench`; `static` and `lint` run their steps in parallel lanes (one lint lane per Cargo target directory), and `test` and `bench` take a shard count, a repository variable, with crates and gated rows dealt heaviest first to the lightest shard by recorded cost (`tools/ci/shard.py`, `tools/ci/shard-cost.json`). A group is split when its 95th-percentile time passes 6 minutes. Every job has `timeout-minutes: 10` and an inner deadline of 9 that prints a verdict. | One job cannot stay under ten minutes as the suite grows. Raising a timeout is never the fix. |
| L7 | **One verdict.** A last job posts the status (`pr` on a pull request, `gate` and `pr` on a batch): `success` only when every group ran and passed, `failure` on any failed check. A group may be skipped only by a rule that prints its reason. | An aggregate that accepts a skipped job as green lets an untested batch merge. |
| L8 | **A timeout is not a red test.** A job that timed out or lost its runner is re-run once, alone; the status stays pending meanwhile. A failed check is never re-run. The queue's own whole-batch retry is off. | Retrying whole batches doubles the cost of every real failure. Not retrying sends a lost runner into a split that ejects the batch's last member unheard. |
| L9 | **Two runner pools, named by repository variables.** `GX_BATCH_RUNS_ON` and `GX_PR_RUNS_ON` hold the label lists the batch jobs and the `pr` jobs run on; changing a pool is a settings change, never a pull request. A low-priority runner on a shared machine serves `pr` only. Each runner states its core budget, `GX_JOBS`, and every build obeys it. | One pool let draft and stacked pull requests hold the queue's runners, and let a starved runner time out batches. |
| L10 | **Hotfix.** A `hotfix/*` branch goes to the front of the next batch. Only the label `hotfix` interrupts a running batch, and only when main is red. | If every hotfix branch interrupts, a run of small fixes cancels more batches than it lands. |
| L11 | **Bench: every gated row, in the batch.** `Ir` only, rows across the `bench` shards, skipped when the batch's diff touches no benchmarked path. The five-row `queue` list and the after-merge run go away. The pull request check does not run the bench, so its `benched` step (`tools/ci/benched.py`) fails a pull request that touches a benchmarked path unless it carries the label `benched=true`, which the author adds after running the bench on the head. | Five rows in the queue and the rest after the merge finds a regression only once it is on main. |
| L12 | **Squash, one commit per pull request, in batch order.** After a batch merges, main's tree must equal the gated tree; the monitor checks it. | One merge commit per batch keeps the tested commit itself but loses the one-commit-per-change history. |
| L13 | **Never fix forward on the queue.** A queued pull request is not pushed to. A culprit leaves, is fixed and checked on its own, and is queued again; one that leaves twice stops for a person. | Pushing to a queued pull request restarts every batch that holds it. |
| L14 | **Tuning, cutover and rollback are settings, not code.** Pools and shard counts are repository variables ([below](#settings)). One variable picks which status a pull request needs, and one ruleset edit swaps the queues ([Migration](#migration-and-rollback)). The gate workflow serves both queues at all times. | A cutover that needs a workflow change cannot be undone inside one batch's time. |

## Intersecting pull requests

Two pull requests intersect when landing one can change the other's result. The grade
says what the queue does about it.

```mermaid
flowchart TB
  P["two queued<br/>pull requests"] --> T{"merge cleanly<br/>in order?"}
  T -->|no| H["later one is held;<br/>rebase after the first"]
  T -->|yes| F{"same shared<br/>file?"}
  F -->|yes| X["fix the file's shape"]:::key
  F -->|no| K{"affected crates<br/>overlap?"}
  K -->|yes| B["same batch,<br/>recorded"]
  K -->|no| I["same batch,<br/>independent"]
```

| Grade | Test | What happens |
|---|---|---|
| textual | `git merge-tree` of the later head onto the earlier fails | the queue holds the later one and drops it when the earlier merges; `tools/ci/intersect.py` reports the pair before either is queued |
| shared file | both touch a file on the shared list: census pins, `conformance.rs`, `gate-rows.json`, `alloc/signoffs.toml`, a docs index, a ratchet baseline | the file is reshaped: floors instead of exact pins, one line per entry in sorted order, one file per item |
| shared crate | the crates each one affects overlap, by `cargo metadata`: a changed crate and everything that depends on it | batched together; the batch record carries the overlap count |

The affected-crate sets come from one module, `tools/ci/scope.py`. It generalises the
path set that `bench-regress` already uses to decide whether a diff can move a count
(`tools/bench/paths.py`), so the bench skip, the `pr` check's test list and the
intersection report agree by construction.

A second phase may let batches that share no scope run and merge side by side
(`parallel` mode). It waits on two things: runners for two suites, and proof that the
scopes are independent, which the checks that read docs and code together do not yet
allow.

## The gate on a batch

```mermaid
flowchart LR
  subgraph jobs["one batch, jobs side by side"]
    direction TB
    S["static:<br/>tool tests, text checks"]
    L["lint:<br/>clippy, fmt, no-std, ratchet"]
    T["test 1..K:<br/>Bazel, by crate"]
    N["bench 1..B:<br/>gated rows, Ir"]
  end
  S & L & T & N --> V{{"verdict"}}:::key
  V -->|"every group passed"| OK["status gate:<br/>success"]
  V -->|"a check failed"| NO["status gate:<br/>failure"]
  V -->|"timeout, first attempt"| R["re-run that job"]
  R --> V
```

`tools/gate.sh --group NAME [--shard I/K]` runs one group and ends with the same verdict
line as today. With no argument it runs the `pr` set, which is what a contributor runs
before opening a pull request. The shard counts are repository variables; a test proves
that for any count the shards of a group are disjoint and cover it.

| Group | Steps of today's gate | Measured, one job | In `pr` |
|---|---|---|---|
| `static` | toolchain, spike and layout checks, every Python test, shell, deny, web client | about 60 s | all |
| `lint` | clippy (two builds), fmt, install check, no-std, doctests, ratchet, fixtures | about 60 s warm | all |
| `test` | `bazel test`, 288 tests | 138 s to 243 s | changed crates only |
| `bench` | 17 gated rows, `Ir` only | 223 s | not run |

`test` shards by crate, so one crate compiles in one job. With one shard each, four jobs
finish in about four minutes on three runners. A cold runner is warmed when it is set
up, never by a longer timeout.

## The pull request check

`pr` runs `static`, `lint` and the tests of the crates the diff touches, on
`gaussian-pr` runners, for non-draft pull requests to main from this repository. A
draft, a stacked pull request (its base is not main) and a fork run nothing here. The
target is under five minutes; a new push cancels the run before it.

The check keeps a red change out of a batch, where it would cost a split. It is not the
gate: it tests an older main and only the changed crates.

## When a batch is red

The queue cuts a red batch into parts and tests each on top of the parts before it. The
parts ahead of the first red one merge; the red part is cut again until one pull request
is left. A batch of eight with one culprit costs three more gate runs.

<details>
<summary>Full numbers: what the queue does in each case, 6 rows</summary>

| Case | Action |
|---|---|
| a check failed | split; the culprit leaves the queue with the failing step named |
| a job timed out or lost its runner | that job re-runs once (L8); a second timeout is a failure |
| culprit found by elimination | its `pr` check re-runs on a rebased head; green means one more turn in the queue |
| the same pull request leaves twice | it stops for a person; nothing re-queues it |
| main is red | the fix lands from a `hotfix/*` branch; the label `hotfix` if the running batch cannot pass |
| the runners are unwell | pause the queue; do not let timeouts eject pull requests |

</details>

## Holding the queue

A hold is one verb, `tools/ci/queue.sh hold "why"`, and `release` undoes it; neither is
done by hand. Under the batch engine the hold records the labelled pull requests in order
and takes the label off. Under the native engine it sets the repository variable
`GX_QUEUE_HOLD` to the reason, records every queue entry in position order and then every
other open non-draft pull request with auto-merge on, takes each out of the queue and
turns its auto-merge off. The record is a file outside the repository.

```mermaid
flowchart LR
  H["hold: why"] --> V[("GX_QUEUE_HOLD<br/>= reason")]:::key
  H --> F["record order,<br/>dequeue, disarm"]
  V -.->|"read"| A["auto-rebase:<br/>re-arms nothing"]
  V -.->|"read"| P["pins: pushes,<br/>does not arm"]
  F --> R["release: re-arm<br/>in order"]
  R --> U["variable unset,<br/>record removed"]
```

The variable is what keeps the queue empty while held. Two jobs put pull requests in the
queue by themselves, and both read it: the auto-rebase job re-arms and queues nothing and
labels no removal as an ejection, and the pins workflow still pushes `bot/pins` but does
not put its pull request on auto-merge. `release` gives each recorded pull request
auto-merge again in the recorded order, with no merge method (the queue sets it), a
second apart; one whose checks are already green is queued at once. It passes over a
pull request that is closed, merged, a draft or labelled `needs-owner`, then unsets the
variable and removes the record. A pull request that a person arms during a hold is not
stopped: `queue.sh status` prints the variable, and whoever queues reads it first.

## Runners and capacity

A merged pull request costs runner time twice: its own `pr` check, and its share of a
batch. With batches of eight the `pr` check is the larger cost, so it gets its own
runners and its own budget.

| Per merged pull request | Runner minutes |
|---|---|
| `pr` check, three jobs | about 4 |
| share of one batch gate (about 10 runner minutes over 8) | about 1.3 |
| share of splits, at one red batch in three | about 1.2 |

One batch is tested at a time while the batch runners number fewer than two suites'
jobs: two suites on one pool halve each other and neither finishes sooner. With eight
batch runners the setting becomes two, which lets the two halves of a split run side by
side. Runner hosts are added with `ops/runner/worker.sh`; their names stay in local
configuration.

### Settings

Everything an operator tunes is a repository variable, read by the workflows at run
time. Unset, each falls back to today's behaviour, so the workflows can land before any
variable exists. Only the batch size, the wait and the parallel-check count live in the
queue's own configuration file and change by pull request.

<details>
<summary>Full numbers: settings, 6 rows</summary>

| Variable | Holds | Unset means |
|---|---|---|
| `GX_BATCH_RUNS_ON` | label list for batch jobs, as JSON | `["self-hosted","gaussian"]` |
| `GX_PR_RUNS_ON` | label list for `pr` jobs, as JSON | `["self-hosted","gaussian"]` |
| `GX_TEST_SHARDS` | number of `test` jobs | 1 |
| `GX_BENCH_SHARDS` | number of `bench` jobs | 1 |
| `QUEUE_ENGINE` | `native` or `batch` | `native` |
| `GX_RED_FIRST_TIER` | tier of the pull request `red-first` step (`hard` blocks on `none-red`; set by the owner after the report-only week) | `report` (never blocks) |

</details>

`GX_PR_TEST_SHARDS` (default 1) sets the number of `test` jobs on a pull request run; a group uses `GX_TEST_SHARDS`.

One more variable, `GX_QUEUE_HOLD`, is written only by `queue.sh hold` and `release`
([above](#holding-the-queue)): it holds the reason for a hold, and unset means no hold.

## Migration and rollback

```mermaid
flowchart LR
  A["1 split gate,<br/>native queue"] --> B["2 lab branch:<br/>batches, synthetic"]
  B --> C{"go or no-go,<br/>with numbers"}:::key
  C -->|go| D["3 cutover:<br/>variable, ruleset"]
  D --> E["4 first waves,<br/>watched"]
  D -.->|"rollback, minutes"| A
```

1. **Split gate under the native queue.** The grouped gate, the `pr` set, runner roles
   and the ten-minute caps land first. The native queue keeps working and already gets
   the shorter gate.
2. **Lab.** The queue configuration lands scoped to a branch `queue-lab`, cut from main.
   Synthetic pull requests ride real batches there: docs-only, single-crate, a batch of
   one, a pair that passes apart and fails together, a textual conflict, a culprit in a
   batch of eight, a forced timeout, a hotfix, a protected path, a draft, and a merge by
   hand that the ruleset must refuse. Main is not touched.
3. **Cutover**, after the go decision. First a pull request widens the configuration's
   base to main; it lands through the native queue and does nothing by itself, because no
   pull request to main can take the label while `QUEUE_ENGINE` is `native`. Then, with
   the native queue empty, three settings: the variable becomes `batch`, the ruleset
   loses its `merge_queue` rule and gains the app as a bypass actor, and open pull
   requests trade auto-merge for the label. `tools/ci/queue.sh cutover` prints and
   checks each step.
4. **Rollback** is the same three settings reversed (`tools/ci/queue.sh rollback`). The
   gate workflow answers `merge_group` events throughout, so the native queue works the
   moment its rule is back.

Under `batch` the ruleset requires `pr`, restricts updates of main to bypass actors, and
names the queue app as the only one. The queue asks every batch for `gate` before it
merges, and a pull request's own head never carries `gate`, so a green `pr` alone lands
nothing.

## Measures and the go or no-go

`tools/ci/queue_stats.py` reads batches, jobs and merges through the forge's API and
writes one row per batch. The lab's rows decide the cutover; the first real waves are
judged on the same rows.

<details>
<summary>Full numbers: go or no-go measures, 8 rows</summary>

| Measure | Go when |
|---|---|
| longest job in any run | under 600 s, every run; one breach is a no-go |
| pull requests per batch, when four or more wait | 4 or more on average |
| gate runs per merged pull request | 0.5 or fewer (3.08 measured before) |
| red batches with a real culprit | the culprit left, the rest merged, no other pull request left |
| forced timeout | re-run once, no split |
| main's tree after each batch | equal to the gated tree, every batch |
| queue to merge, median | 15 minutes or less (28.6 measured before) |
| runner use, batch runners | reported; no threshold in the lab |

</details>

Commands for each of these are in the [runbook](24-queue-runbook.md).
