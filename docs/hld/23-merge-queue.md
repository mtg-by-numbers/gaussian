# Landing: the PR check, the sweeper and the gate on main

How a change lands on main today. There is no merge queue: the queue is off by owner
decision and is not proposed again. A change lands in three steps, and each step has one
owner.

1. **The pull request check.** `pr` runs `static`, `lint` and the tests of the crates the
   diff touches and of every crate that depends on them, on a non-draft pull request to main
   from this repository.
2. **The sweeper.** A sweeper merges every non-draft pull request whose own `pr` check is
   green, every 60 seconds. It updates a pull request's branch only when GitHub reports it
   `CONFLICTING`. It is operator tooling that runs outside this repository; nothing in
   the repository merges a pull request.
3. **The backstop gate on main.** Every 2 hours the full gate (all four groups, every
   crate's tests; the `bench` group says SKIP unless a hand run asks for it) runs on main's
   head. A red run is the orchestrator's first priority. Once a day (07:00 UTC) the pins workflow
   measures every bench row on main instead, and a failed run freezes merging (see "The bench,
   once a day" below).

Open pull requests are capped at 15. Landing does not live in this repository alone: the next
section says what this repository does and what operator tooling does. Terms: [glossary](../glossary.md#landing). The
10-minute cap on every job and the gate's groups are unchanged
([The gate in groups](#the-gate-in-groups)).

## Who lands a change: this repository and the operator tooling

This repository checks a change; it does not land one. A clean clone with the self-hosted
runners attached produces a `pr` status and nothing more: no workflow, script or setting in
the tree merges a pull request. The acts below are done by the operator's tooling (a private
repository), under the operator's authority, and a reader of the tree cannot see their code.

<details>
<summary>Full numbers: who does each act, 8 rows</summary>

| Act | Done by | In this repository |
|---|---|---|
| Run `static`, `lint` and the crates' tests, one status `pr` | `gate.yml` on a self-hosted runner (never a fork) | yes: `tools/gate.sh`, `tools/ci/verdict.py` |
| Judge protected paths, lanes, ratchets, bench tolerance and drift | the gate's steps, run from the base commit's copy | yes (`tools/ci/`, `tools/static/`, `tools/bench/regress.py`) |
| **Merge** a green pull request (every 60 s) | the sweeper | no |
| Measure the bench and every merge's cost on main once a day, freeze merging on a failed run, find the merge behind a held row, file its issue and the day's drift retro | the operator's daemon (dispatches `pins.yml`; reads its `bench-held` artifact; measures midpoints with `bench-sha.yml`) | the measuring, the pins and the held list: `pins.yml`, `tools/bench/regress.py` |
| Dispatch the backstop gate on main every 2 hours | the operator's daemon (`gh workflow run gate --ref main`) | the cron in `gate.yml` is best effort: it fired 23 times in about 130 slots in the week of the 12-19 audit |
| Freeze merging and revert on a red main | the sweeper and the orchestrator | no |
| Refuse a push over 1,000 production lines; warn over 600, over 2,500 lines in all and on a file over 750 (D-SIZE-1219) | a pre-push hook outside the tree (#2687); `tools/orch/preflight.sh` reports the same (`size`, `cap`) | partly |
| Hold the owner's `owner-ok` | the repository owner; the label is read, its setter is not (the code-owner team does not exist yet) | the check only |

</details>

So "every 2 hours" and "the sweeper merges" are properties of the operator's setup, not of
the repository. What a contributor sees on a pull request: one `pr` status; open to merge took a median of 15
minutes in the week of the audit; green merges it within about a minute, whatever paths it touches (no pull
request is measured since 12-21); red because main moved gets `gh pr update-branch`,
not a re-run; no human review is requested or enforced; a fork gets no check. Anyone who runs
the gate elsewhere needs the runner image, the card-data release (`tools/cards/fetch.sh`) and
their own merger.

### Crossed pull requests: the contract the sweeper owes

Two pull requests that are green alone and red together recurred four times (#3806, #4721,
#5155, #5635); on 12-12 main failed lint for 1 h 40 min before a full run saw it. The `pr`
check tests the pull request's own head, so it cannot see this. The two fixes are:

1. **Update a branch that is far behind before merging it** (operator tooling). Before the
   sweeper merges a pull request, it counts the merges on main since the head's `pr` check began;
   when the count is more than N (proposal: 10, the median number of merges between gated
   commits), it runs `gh pr update-branch`, waits for the new `pr` check and then merges. This
   closes the window, costs one extra check on the stale few, and needs the merge count at
   merge time, which only the merger has.
2. **Run `lint` and the tests on main's head after merges** (this repository). A push-triggered
   gate would run up to 420 times a day against jobs of up to 10 minutes; it would have to cancel
   itself and so would rarely finish, which is the backstop's job already.

The first is smaller and is the choice. It is **not implemented**: the sweeper is outside this
repository, so this page is its specification (tracked in #6217).
Until it is, the 2-hourly gate on main is the only net, and a `fixes-main` pull request that names
two crossed changes is the signal that the net was needed.

## What runs where

| When | Status | Runs |
|---|---|---|
| Pull request (non-draft, to main, from this repository) | `pr` | `static`, `lint`, `test` over the crates the diff touches and those that depend on them |
| Every 2 hours on main (dispatched by the operator's daemon; the cron `41 */2 * * *` is best effort), and by hand from main | none; the run's conclusion is the result | all four groups: `static`, `lint`, `test` (sharded), every crate, empty base; `bench` is one job that says SKIP unless a hand run passes `-f bench=true` |
| 07:00 UTC on main (dispatched by the operator's daemon; `pins.yml` has no cron), and again on each new head while a failed run holds merging | none; a held row or a failed shard turns the run red and freezes merging | `pins.yml`'s bench: every row (`GX_PINS_BENCH_SHARDS` jobs), the gated rows checked against their pins and the drift reference, the rest re-pinned once by the bot's pull request; and the chained drift: every merge since the ledger's last that changes `play` (up to `GX_DRIFT_SHARDS` jobs) |
| Push to main | none; no gate runs | `pins.yml` (census, stream, coverage and the M1 floors; never the bench; only when the push touches `crates/**`, `Cargo.lock`, `tools/cards/**`, `tools/gen/**`, `tools/bench/**`, `tools/coverage/**`, `scenarios/**`, `alloc/**` or the toolchain files), `pages.yml` (publishes the docs site), `image.yml` (only when `deploy/docker/**` changes) |

A draft, a stacked pull request (its base is not main) and a fork run nothing. A new push
cancels the pull request's run before it. The check tests the pull request's own head, not
the merge with main, so what it proves is narrower than the full gate: the backstop exists
because a green `pr` can still break main once merged.

The backstop run is read with `gh run list --workflow gate --event schedule --branch main
--limit 1`. One such run at a time (concurrency group `gate-schedule`, never cancelled).

## When something is red

<details>
<summary>Full numbers: what to do when red, 6 rows</summary>

| What you see | Do |
|---|---|
| a `pr` check red because of main (main moved, or main is red) | `gh pr update-branch N`; never re-run the check |
| a `pr` check red on the pull request's own change | fix it on the branch and push |
| a job ended `gate: TIMEOUT`, or lost its runner | `retry.yml` re-runs it once; a second timeout is a failure; raising a timeout is never the fix |
| a pull request is `CONFLICTING` | the sweeper updates it; if that fails, rebase by hand |
| the backstop gate on main is red | find the pull request that broke it from the failing step and the commits since the last green run, and land the fix first |
| the open-pull-request cap (15) is reached | land or close before opening another |

</details>

## What the workflows still hold (kept, unused)

The repository still carries the machinery of the earlier design, kept and not deleted.
Nothing below is how a change lands now.

<details>
<summary>Full numbers: machinery kept and unused, 6 rows</summary>

| Where | What it holds | State |
|---|---|---|
| `.github/workflows/gate.yml` | a `merge_group` trigger, and the plan, solo and base steps for a merge group | the ruleset `main: merge queue` is `disabled`, so no merge group is created |
| `.github/workflows/culprit.yml`, `autorebase.yml`, `autorebase-event.yml` | the report on a failed merge-group run; re-arming auto-merge | removed; no longer in `.github/workflows/` |
| `.mergify.yml` | the batched queue's rules, scoped to the lab branch `queue-lab` | never widened to main |
| `ops/queue/`, `tools/ci/queue.sh`, `queue_stats.py`, `solo.py`, `group_base.py` | the rulesets, runbook tools and measures | kept for the record |
| ruleset `queue-lab` | active on the lab branch only | |

</details>

Repository variables the earlier design set, and that still read: `GX_BATCH_RUNS_ON` (now
the pool of the backstop run), `GX_SOLO_WAIT` (0), `QUEUE_ENGINE` (unset). A variable's
current value is `gh variable list`.

## The gate in groups

`tools/gate.sh --group NAME [--shard I/K]` runs one group and ends with a verdict line.
With no argument it runs the `pr` set, which is what a contributor runs before opening a
pull request. The shard counts are repository variables; a test proves that for any count
the shards of a group are disjoint and cover it.

| Group | What it runs | In `pr` |
|---|---|---|
| `static` | toolchain, spike and layout checks, every Python test, shell, deny, web client | all |
| `lint` | clippy, fmt, no-std, doctests, ratchet, fixtures | all |
| `test` | `bazel test`, sharded by crate | changed crates and their dependents |
| `bench` | the gated rows in `tools/bench/gate-rows.json`, `Ir` only (on main: a hand run with `bench=true`) | not run |

Every job has `timeout-minutes: 10` and an inner deadline of 9 that prints a verdict. The one
exception is the pins bench's build and shard jobs (`bench-build`, `bench`): `timeout-minutes: 30`, inner
deadlines of 25 and 26 that print `gate: TIMEOUT` or `gate: FAIL` (owner 12-21, D-BENCH-DAILY-1221: the bench
runs on its own, off the pull request path, and a failure stops the pipeline, so a shard may take 30 minutes rather than be split under 10; `tools/static/workflows.py` `EXCEPTIONS` names exactly
these two jobs). A
group is split (more shards) when its 95th-percentile time passes 6 minutes. The `pr`
check does not run the bench. Its `benched` step (`tools/ci/benched.py`) reports a pull
request that touches a benchmarked path; it fails nothing, and no label is needed.

**The bench, once a day** (owner 12-21, gaussian-ops D-BENCH-3X-1221, then D-BENCH-DAILY-1221). Until 12-21 opsd
measured the head and merge base of every pull request that touched a benched path and held its
merge until then (`benched=true`). The per-decision rows it measured never reached code that only
whole games run: #6518 raised `real_cmdr_whole@4` by 29.8% and `cmdr_mix@4` by 12.2% while every
gated row moved under 0.1% (the pins bot's baseline measured at `f4317bf799` against the one before it),
and since neither row was gated the bot re-pinned both at the new level. Now no pull request is measured or held (opsd's live key `bench.gaussian.per_pr` switches
the old rule back on). Once a day at 07:00 UTC (the quietest merge hour of the week to 12-21) opsd dispatches `pins.yml`, whose bench
jobs, and only they, may run 30 minutes; a failed run (a shard that failed or timed out, or a held row)
freezes merging until a re-run on a newer main passes, and a `fixes-main` pull request still merges. GitHub's schedule is
not used, because it fired a fraction of its slots (#3019; 23 of about 130 in the week of the 12-19
audit) while opsd's backstop dispatch has kept time. The run builds `gx-bench` once (`bench-build`, `tools/bench/buildonce.py`: the shards take the binary from a
per-key cache on the box and measure at once), measures every row in shards (the rows the bench skips are not
dealt; one shard per report runner, 5 by default, each about 3 minutes (its rows run in parallel; `BENCH_WALL_FACTOR` and `BENCH_PLAN_WALL` in `tools/ci/shard.py` keep a shard's estimate within 25 of its 30 minutes)) and re-pins once (the bot's pull request); `tools/bench/due.py` never makes a push run
measure (`PUSH_BENCH`). The gated rows are the engine rows plus, since 12-21, the whole-game and
Commander table rows (`real_cmdr_whole@4`, `cmdr_mix@4`, `cmdr_tokens@4`), the search-tree rows and
the Commander search-sim rows, at the default 2.0% tolerance: Callgrind counts repeat exactly at one
commit (`spread` 0), and the smallest baseline-to-baseline moves of these rows are under 0.03% (the
baselines in `docs/bench/history.json` through the one measured at `f88fc0f3c1`). A
gated row over its tolerance, or `DRIFTED` past its fixed reference, keeps its old pin, turns the run
red and goes up in the `bench-held` artifact (`held.json`); opsd measures the first-parent merges
between the pin's commit and the run with `bench-sha.yml`, bisects them to the one that raised the
row (it must be shown over and its parent within), and files an issue naming that pull request
(`area/bench`, `kind/perf`, milestone Speed passes). The baseline is never edited to hide a row. A
whole-game row whose game changed (another count of decisions a unit, or other play hashes) says so
beside its verdict, with its cost per decision, so a rules fix that lengthens the game is told from
slower code; the owner decides. A row no gate reads still re-pins, and one that rose over tolerance
is listed in the bot's pull request body.

**The chained drift, in the same run** (#4348, `tools/bench/drift.py`, `docs/bench/deck-cost-drift.md`).
The per-pull-request limits of the fast, wide check cannot stop creep, so the daily run also measures every merge
to main since the ledger's last, its parent against itself over the check's 300 games, and chains the ratios since
the owner's reference (`docs/hld/spec/widecheck-reference.json`, the commit the bench's drift reference names).
`drift-plan` deals the merges that change `play` (877 in the week to 12-21, 18 to 251 a day) in order into runs of
at most 20, one per `drift` shard (at most `GX_DRIFT_SHARDS`, 8 when unset; 30-minute jobs); each shard builds its
commits incrementally in a source directory kept on its runner, shares builds through the box cache, and plays
each once (a warm merge took 48 s, median). A day with more than the shards hold carries the rest: the ledger
stops before them, the plan and the retro list them, and the next run measures them first. `drift-retro` appends
the ledger and uploads the retro, from which opsd files or updates one retro issue a day when the drift since the
last retro is over 0.1%.

Pools and shard counts are repository variables (`GX_PR_RUNS_ON`, `GX_BATCH_RUNS_ON`,
`GX_TEST_SHARDS`, `GX_PR_TEST_SHARDS`, `GX_BENCH_SHARDS`); a change is a setting, never a
pull request, and the next run reads it. Runner hosts are added with
`ops/runner/worker.sh`.

## CI internals

Moved from `AGENTS.md` (issue #2680, D29). The tiers and steps the gate prints, the toolchain
pin and the retry rule, as they run on the `pr` check and the backstop run.

**Toolchain.** The gate's first step (`toolchain-pin`, `tools/toolchain.sh`) fetches the pinned
Python, Node and bazelisk (`tools/toolchain.toml`, version and sha256) once per box into
`~/.cache/gaussian/tools` (`GX_TOOLS`), links them from `.bin/`, puts them first on `PATH` and
checks the versions. A workflow step that runs a tool script does the same
(`eval "$(tools/toolchain.sh env)"`). The `web-client` step builds and tests the reference client
on that Node; a pass is remembered in the tools cache, so it reruns only when the pin, the overlay
or Node change.

**Hard steps.** `shell` (pinned shellcheck over `tools/**/*.sh` and `crates/*/lint/*.sh`),
`python` (`py_compile` and undefined names in `tools/`), `no-alloc` (no `alloc` or `std` in any
core `src/` file), `deny` (`deny.toml`: Apache-2.0-compatible licences, crates.io only, an
explicit crate allowlist), `no-std` (core crates build for `x86_64-unknown-none`), `doctests`
(every crate), `install-check` (in `lint`: `gx-alloc`'s `install::` check that every test and bench
file installs `gx_alloc::install!()`), `bazel-test-data` (`tools/static/bazel_test_data.py`: every test source, and every
data file it reads, is in its `gx_tests` target's `srcs`/`data`), `census-data`
(`tools/build/tests/census_data_test.py`: every test that reads the card-data release — including
`gx-scenario` tests playing real cards through a scenario — is listed in its
crate's `gx_tests(census_data = [...])`),
`static-fixtures` (each hard and ratchet check fails its fixture), `bench-regress` (the `bench`
group, in full-mode runs only: `tools/bench/regress.py` counts the gated bench rows under
Callgrind and fails a row over its tolerance against `docs/hld/spec/bench-baseline.json`;
one-sided; the baseline is owner-review only, `--refresh` writes a new one; a row also fails as
`DRIFTED` when it is more than `drift_pct` (3.0) over its count in the fixed
`docs/hld/spec/bench-drift-reference.json`, which only the owner moves (`--set-reference`), so
small re-pins cannot add up past the limit; `gate.mode = "report"`
passes while the baseline is stale; without valgrind it skips locally, never in CI).

**Scheduled report (`report.yml`).** Every 3 hours on main, `tools/static/report.sh` runs four
report-only jobs sequentially (9-minute inner deadline each): `coverage`, `mutants` (over the last
3 hours of changes), `advisories`, and `checkers` (`gx-template` relations, the `offers` dead-end
check, and the Commander views check: one summary line each, a `NEW` line for any finding absent
from the previous run's `checkers` artifact, and a counted `SKIP` when card data is missing). The
checkers build in Cargo's `fast` profile (no fat LTO) and are the one part that fails: a missing
binary or 0 steps ran turns the job and the run red (#6579); findings never do.

**Fast, wide check (`widecheck.yml`).** On a non-draft pull request to main from this repository whose
diff touches what `play` is built from (the paths `tools/ci/benched.py` names), on the report pool,
`tools/bench/widecheck.py ci` builds `play` at the merge commit's first parent and at the merge commit
(`fast` profile; a build of the same inputs comes from the box cache `~/.cache/gaussian/widecheck`) and
plays 300 real Commander games of the 12 precons at fixed seeds on both, one process per game under
`perf stat`. Over the games whose play hash is the same it flags the corpus total over +2%, a deck over
+10% and one game over +25%; a game whose play changed is advisory; a game it cannot compare (one side
only, an error or a timeout, unplayed by its 420-second deadline, newly capped or broken) is a flag. It
prints the 10 games that rose most with their replay commands (`docs/bench/deck-cost.md`). A diff whose
build inputs are the same on both sides ends QUIET before fetching anything. Report-only: no status, not
in the `pr` verdict, its step always ends green and says what happened; it becomes blocking once a week of
runs shows no false alarm (#4348). The per-deck table on the same page is the `pins` workflow's `deck-cost`
job, once a day; a failed build or table turns that run red and the next dispatch tries again.

**Monthly defect check (`defects.yml`).** On the 1st of each month, `tools/static/report.sh defects`
(`tools/static/defects.py`) prints the defect rate of the last 30 days' merged pull requests by
production lines: reverted, named as breaking main, or named by a fix within 72 hours, read from the
pull requests' own text. `BACK-TO-750` (those over 750 production lines bad at twice the base rate or
more) sends the limit back to 750 (owner decision 2026-12-19, D-SIZE-1219); `TOO-FEW` means under 20
of them. Report only, never a required check.

**Policy checks run from the base.** `owner-ok`, `lanes`, `benched`, the `ratchet` with its
baseline, and the verdict job's `verdict.py` run the base commit's copy, not the pull request's
(#3492, tracker A3): `tools/gate.sh`'s `policy-base` step builds `.spike/policy-base/<base sha>/`,
this checkout as symlinks with the base's `tools/ci/` and `tools/static/`, and the verdict job checks
out the base. A pull request that edits a check is judged by the one it replaces; its own runs once
it merges. A check the base lacks does not run until then; a base that does not resolve fails the
step; a run with no base (the backstop on main) runs its own commit's. `tools/gate.sh` and
`gate.yml` themselves still come from the pull request: they are protected paths, and the
`owner-ok` that guards them runs from the base, but a pull request that rewrites `gate.sh` decides
whether that check runs at all.

**Ratchet.** `tools/static/ratchet.py`: clippy complexity at `clippy.toml`'s thresholds, panic
lints in core lib code, function-level limits (`fn_limits.py`), cargo-machete's unused dependencies.
A file over 750 lines is a warning only (owner decision 2026-12-19, D-SIZE-1219); the hot-spot
report (`tools/static/hotspots.py`, report tier) names the files to split.

**`owner-ok`** (`tools/ci/owner_ok.py`): a pull request that changes a protected path passes
with the label `owner-ok`, as the pins bot's `bot/pins` changing only the derived pins, or (owner
12-08, #3486) when every protected path it changes is a file under `crates/gx-ir/src/` that only
appends to the IR: new enum variants (only at the end of the enum: a variant in the middle would shift the derived
order, hash and index encodings of those after it) and new
fields at the end of a struct that derives `Default`. The step reads each such file at the merge
base and at the head through the contents API, checks each enum and struct body of the head is its
base body plus whole new variants or trailing fields, puts the base bodies back, and requires the
result to be the base file token for token (comments included, whitespace aside). Anything else, a
rename, a removal, a reorder, a changed type or attribute, an edited comment, a new item, a changed
line of code (a new match arm included), an added, removed or renamed file or a read that fails,
needs the label; the step prints `exempt` or `not exempt` with the reason for every IR file. An
append changes `IR_VERSION` (a hash of the sources, computed at build time) and needs no derived
re-pin; the next of the three daily bench runs measures it, since `crates/gx-ir/` is a benched path.

**`test-times`** (`tools/static/test_times.py`): timed-out tests, then tests over half their
Bazel timeout, from the run's build events; over 60% fails the `pr` check and is a report in a
full-mode run. A waiver is a line in `tools/static/baseline/test-times-waivers.txt` (label, a
ceiling in seconds, why).

**Timeouts and retry.** A timeout is not a red test: when every failed step or test only timed
out (exit 124, 137 or 143, or Bazel's `TIMEOUT`), the group goes on and ends
`gate: TIMEOUT <what>`; any other failure ends `gate: FAIL`. Each job runs its group under
`timeout --signal=TERM --kill-after=20 540`. `retry.yml` re-runs a gate run's failed jobs once
when no failed job's log holds `gate: FAIL`, in the backstop run and the `pr` check alike (a
second timeout fails it); never a `gate: FAIL`, a second attempt or a run a newer push replaced
(`tools/ci/retry_decide.py` decides and writes its reason to the job summary). Drain a runner
before restarting it.

**Two-seat build** (planned, D30). The `lint` group gains a clippy lane over the workspace with
`--features gx-state/two-seat` in its own target directory, and the `test` group a
`two_seat_test` target for each of `gx-search`, `gx-run`, `gx-policy` and one `gx-core` game,
built under a Bazel transition that sets the `two_seat` flag, so one `bazel test` runs both
modes. The `pr` check runs those targets when the diff touches `gx-state`, `gx-view`, `gx-core`,
`gx-search`, `gx-run` or `gx-policy`. A static check fails any `Cargo.toml` or `BUILD.bazel` that
enables `two-seat` as a dependency feature. The second configuration's runner minutes are
measured when the lane lands; a shard near 60% of its timeout is split, never given more time.

**Variables.** `GX_BATCH_RUNS_ON` (the backstop run's pool), `GX_BENCH_RUNS_ON` (`bench-sha`, opsd's measurement of one commit, now the midpoints of its culprit search: dedicated runners so it never queues behind `pr` jobs; default `GX_BATCH_RUNS_ON`), `GX_PR_RUNS_ON`, `GX_TEST_SHARDS`
(1 to 8), `GX_PR_TEST_SHARDS`, `GX_BENCH_SHARDS`, `GX_REPORT_RUNS_ON` (`report`, `pages`, `pins`
and `eval`; default `GX_PR_RUNS_ON`), `GX_COVERAGE_RATCHET` (`report` or `fail`, `pins.yml`).
Unused since the queue is off: `QUEUE_ENGINE` (`batch` makes `verdict.py` post `gate` only on a
batch commit; unset means a pull request run also posts `gate`) and `GX_SOLO_WAIT` (seconds a
mixed merge group waited per attempt, 0 to 210; default 180). `tools/ci/solo.py` made a pipeline
change that touches `.github/**`, `tools/ci/**` or `tools/gate.sh` wait to land alone, and
`culprit.yml` (`tools/ci/culprit.py`, both since removed) reported a failed merge-group run.

## Earlier design (not in use)

Everything below is the batched merge queue the repository designed and measured, and did
not adopt: the batch queue was declined on 2026-12-04, and the native queue that main
used before has since been turned off. It is kept
as the record of what was weighed. Do not read it as the landing process, and do not
propose it again.

![overview](img/23-overview.svg)

### What it replaces

The native queue builds one merge group per entry and runs the whole gate on each, and rebuilds
every group behind an entry that fails or leaves. Measured on 11-30 against it: 3.08 gate runs
and 39.6 runner minutes per merged pull request, a median of 28.6 minutes from queue to merge
(from the 2026-11-30 measurement record).

### Decisions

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
| L6 | **The gate is groups, one job each.** `static`, `lint`, `test` and `bench`; `static` and `lint` run their steps in parallel lanes (one lint lane per Cargo target directory), and `test` and `bench` take a shard count, a repository variable, with crates and gated rows dealt heaviest first to the lightest shard by recorded cost (`tools/ci/shard.py`, `tools/ci/shard-cost.json`). A group is split when its 95th-percentile time passes 6 minutes. Every job has `timeout-minutes: 10` and an inner deadline of 9 that prints a verdict (the pins bench jobs: 30, D-BENCH-DAILY-1221). | One job cannot stay under ten minutes as the suite grows. Raising a timeout is never the fix. |
| L7 | **One verdict.** A last job posts the status (`pr` on a pull request, `gate` and `pr` on a batch): `success` only when every group ran and passed, `failure` on any failed check. A group may be skipped only by a rule that prints its reason. | An aggregate that accepts a skipped job as green lets an untested batch merge. |
| L8 | **A timeout is not a red test.** A job that timed out or lost its runner is re-run once, alone; the status stays pending meanwhile. A failed check is never re-run. The queue's own whole-batch retry is off. | Retrying whole batches doubles the cost of every real failure. Not retrying sends a lost runner into a split that ejects the batch's last member unheard. |
| L9 | **Two runner pools, named by repository variables.** `GX_BATCH_RUNS_ON` and `GX_PR_RUNS_ON` hold the label lists the batch jobs and the `pr` jobs run on; changing a pool is a settings change, never a pull request. A low-priority runner on a shared machine serves `pr` only. Each runner states its core budget, `GX_JOBS`, and every build obeys it. | One pool let draft and stacked pull requests hold the queue's runners, and let a starved runner time out batches. |
| L10 | **Hotfix.** A `hotfix/*` branch goes to the front of the next batch. Only the label `hotfix` interrupts a running batch, and only when main is red. | If every hotfix branch interrupts, a run of small fixes cancels more batches than it lands. |
| L11 | **Bench: every gated row, in the batch.** `Ir` only, rows across the `bench` shards, skipped when the batch's diff touches no benchmarked path. The five-row `queue` list and the after-merge run go away. The pull request check does not run the bench: its `benched` step (`tools/ci/benched.py`) only reports, and opsd merges a pull request that touches a benchmarked path only after it measured the head itself (a new head is measured again). It then adds the label `benched=true`; an author never adds it. | Five rows in the queue and the rest after the merge finds a regression only once it is on main. |
| L12 | **Squash, one commit per pull request, in batch order.** After a batch merges, main's tree must equal the gated tree; the monitor checks it. | One merge commit per batch keeps the tested commit itself but loses the one-commit-per-change history. |
| L13 | **Never fix forward on the queue.** A queued pull request is not pushed to. A culprit leaves, is fixed and checked on its own, and is queued again; one that leaves twice stops for a person. | Pushing to a queued pull request restarts every batch that holds it. |
| L14 | **Tuning, cutover and rollback are settings, not code.** Pools and shard counts are repository variables ([below](#settings)). One variable picks which status a pull request needs, and one ruleset edit swaps the queues ([Migration](#migration-and-rollback)). The gate workflow serves both queues at all times. | A cutover that needs a workflow change cannot be undone inside one batch's time. |

### Intersecting pull requests

Two pull requests intersect when landing one can change the other's result. The grade
says what the queue does about it.

![Intersecting pull requests](img/23-intersecting-pull-requests.svg)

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

### The gate on a batch

![The gate on a batch](img/23-the-gate-on-a-batch.svg)

`tools/gate.sh --group NAME [--shard I/K]` runs one group and ends with the same verdict
line as today. With no argument it runs the `pr` set, which is what a contributor runs
before opening a pull request. The shard counts are repository variables; a test proves
that for any count the shards of a group are disjoint and cover it.

| Group | Steps of today's gate | Measured, one job | In `pr` |
|---|---|---|---|
| `static` | toolchain, spike and layout checks, every Python test, shell, deny, web client | about 60 s | all |
| `lint` | clippy (two builds), fmt, install check, no-std, doctests, ratchet, fixtures | about 60 s warm | all |
| `test` | `bazel test`, 288 tests | 138 s to 243 s | changed crates and their dependents |
| `bench` | 10 gated rows in `tools/bench/gate-rows.json` (`b0efcfb2f`), `Ir` only | 223 s, measured when the list held 17 rows | not run |

`test` shards by crate, so one crate compiles in one job. With one shard each, four jobs
finish in about four minutes on three runners. A cold runner is warmed when it is set
up, never by a longer timeout.

### The pull request check

`pr` runs `static`, `lint` and the tests of the crates the diff touches and of those that
depend on them, on `gaussian-pr` runners, for non-draft pull requests to main from this repository. A
draft, a stacked pull request (its base is not main) and a fork run nothing here. The
target is under five minutes; a new push cancels the run before it.

The check keeps a red change out of a batch, where it would cost a split. It is not the
gate: it tests an older main, and only the changed crates and their dependents.

### When a batch is red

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

### Holding the queue

A hold is one verb, `tools/ci/queue.sh hold "why"`, and `release` undoes it; neither is
done by hand. Under the batch engine the hold records the labelled pull requests in order
and takes the label off. Under the native engine it sets the repository variable
`GX_QUEUE_HOLD` to the reason, records every queue entry in position order and then every
other open non-draft pull request with auto-merge on, takes each out of the queue and
turns its auto-merge off. The record is a file outside the repository.

![Holding the queue](img/23-holding-the-queue.svg)

The variable is what keeps the queue empty while held. Two jobs put pull requests in the
queue by themselves, and both read it: the auto-rebase job re-arms and queues nothing and
labels no removal as an ejection, and the pins workflow still pushes `bot/pins` but does
not put its pull request on auto-merge. `release` gives each recorded pull request
auto-merge again in the recorded order, with no merge method (the queue sets it), a
second apart; one whose checks are already green is queued at once. It passes over a
pull request that is closed, merged, a draft or labelled `needs-owner`, then unsets the
variable and removes the record. A pull request that a person arms during a hold is not
stopped: `queue.sh status` prints the variable, and whoever queues reads it first.

### Runners and capacity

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

#### Settings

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
| `GX_BENCH_SHARDS` | number of `bench` jobs (the gate's hand run, and opsd's `bench-sha` measurements) | 4 since 12-21: 31 gated rows; one shard of 15 took 471 s |
| `QUEUE_ENGINE` | `native` or `batch` | `native` |
| `GX_RED_FIRST_TIER` | tier of the pull request `red-first` step (`hard` blocks on `none-red` and on a new scenario the guard finds unguarded; set by the owner after the report-only week) | `report` (never blocks) |

</details>

`GX_PR_TEST_SHARDS` (default 1) sets the number of `test` jobs on a pull request run; a group uses `GX_TEST_SHARDS`.

One more variable, `GX_QUEUE_HOLD`, is written only by `queue.sh hold` and `release`
([above](#holding-the-queue)): it holds the reason for a hold, and unset means no hold.

### Migration and rollback

![Migration and rollback](img/23-migration-and-rollback.svg)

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

### Measures and the go or no-go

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

Commands for each of these are in the [Runbook](#runbook).

### Runbook

<details>
<summary>Commands: queue a pull request, read a batch, a red batch, hold, runners, cutover</summary>

The commands work from the migration step each heading names; until the cutover (step 3) main
lands through the native queue. `tools/ci/queue.sh` runs against `queue-lab`.

#### Queue a pull request (from step 3)

```sh
gh pr ready N                    # a draft runs no checks, cannot queue
tools/ci/queue.sh add N M ...    # queue them, or say why not
tools/ci/queue.sh remove N       # take it out, wherever it is
tools/ci/queue.sh status         # engine, queued in order, pools
```

- `add` refuses a draft, a red `pr` check, and a protected path (`AGENTS.md`, "Protected
  paths") without the label `owner-ok`. Only the owner adds that label.
- Before queueing several, run `python3 tools/ci/intersect.py N M ...`. A `TEXTUAL` pair
  cannot share a batch: queue the first, rebase the second when the first has merged.
- Never push to a queued pull request (L13). `remove`, push, wait for `pr`, `add` again.
- Never turn on auto-merge: under the batched queue it does nothing useful, and after a
  rollback it would queue the pull request on the native queue unasked.

#### Read a batch (from step 2)

```sh
python3 tools/ci/queue_stats.py --live       # the batch in test, job by job
python3 tools/ci/queue_stats.py --since 6h   # one row per batch, then the measures
gh pr list --search 'head:mergify/merge-queue/' --json number,title,statusCheckRollup
```

A batch is a draft pull request on a `mergify/merge-queue/<id>` branch; its description
lists its members in order. Its checks are the gate's groups (`static`, `lint`,
`test N/K`, `bench N/B`) and the status `gate`, which is the only one the queue reads.

#### A red batch

Do nothing first: the queue splits it and finds the culprit in at most three more runs
([When a batch is red](#when-a-batch-is-red)). Then:

| What you see | Do |
|---|---|
| a pull request left the queue, a step named in its `gate` status | fix it in its worktree, push, wait for `pr`, `queue.sh add` it again |
| it left by elimination (it was last and every other part passed) | rebase it onto main; if `pr` is green, label it once more |
| the same pull request left twice | stop; read both logs; do not label it a third time without a fix |
| `gate` pending for more than 12 minutes | a job is waiting for a runner: `ops/runner/worker.sh status` |
| every batch red on the same step | main is red, or the runners are unwell: hold the queue (below) |
| a job ended `gate: TIMEOUT` twice | hold the queue; a timeout is a runner or a too-long test, never a reason to raise a limit |

#### Hold and release

```sh
tools/ci/queue.sh hold "why"     # take every queued pull request out, keep the order
tools/ci/queue.sh release        # put them back in that order
```

How the verbs follow the engine: [Holding the queue](#holding-the-queue). Never dequeue or
re-arm by hand. Hold when main is red and the fix is not ready, when runners are being
restarted, and for the whole of a cutover or rollback. A fix for a red main lands from a
`hotfix/*` branch (L10).

#### Add a runner, change a pool

```sh
ops/runner/worker.sh check BOX
ops/runner/worker.sh bootstrap BOX --runners N --labels gaussian-batch
ops/runner/worker.sh status BOX
gh variable set GX_BATCH_RUNS_ON --body '["self-hosted","gaussian-batch"]'
gh variable set GX_PR_RUNS_ON    --body '["self-hosted","gaussian-pr"]'
gh variable set GX_TEST_SHARDS   --body 2
```

- Pools and shard counts are repository variables ([Settings](#settings)): no pull request,
  and the next run reads the new value. `gh variable list` shows what is set.
- The other label is `gaussian-pr`; a shared or low-priority machine carries that one only.
- `bootstrap` sets each runner's core budget (`GX_JOBS`: the machine's cores over its
  runner count) and builds once before the runner goes online, so its first job is warm.
- Raise a shard count when that group's 95th-percentile job time passes 6 minutes
  (`queue_stats.py` prints it). Never raise a timeout.
- At eight or more batch runners, raise `max_parallel_checks` to 2 in `.mergify.yml`
  (a pull request, owner review): the halves of a split then run side by side.

#### Cutover and rollback (owner)

Three settings each, minutes, no pull request; the queue configuration must already name
main as a base, and `cutover` checks that first and stops if not.

```sh
tools/ci/queue.sh cutover            # print every step and its check; change nothing
tools/ci/queue.sh cutover --apply    # run them; the first failed check stops it
tools/ci/queue.sh rollback --apply   # the reverse
```

| | Cutover to batches | Rollback to the native queue |
|---|---|---|
| repository variable `QUEUE_ENGINE` | `batch` | `native` |
| ruleset on main | `ops/queue/ruleset-batch.json`: requires `pr`, only the queue app updates main | `ops/queue/ruleset-native.json`: the native queue, requires `gate` |
| open pull requests | auto-merge off, label `queue` | label off, auto-merge on |

</details>
