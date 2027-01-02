# Landing: the PR check, the sweeper and the gate on main

How a change lands on main today. There is no merge queue: the queue is off by owner
decision and is not proposed again. A change lands in three steps, and each step has one
owner.

1. **The pull request check.** `pr` runs `static`, `lint` and the tests of the crates the
   diff touches and of the crates that depend on them, but for those that only play the engine
   (`tools/ci/scope.py`, `PLAYERS`: the 2-hourly run has them), on a non-draft pull request to main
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

![Landing in three steps: the pr check, the sweeper, the full gate on main](img/23-three-steps.svg)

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

![What runs where: a pull request, main every two hours, main once a day](img/23-what-runs-where.svg)

| When | Status | Runs |
|---|---|---|
| Pull request (non-draft, to main, from this repository) | `pr` | `static`, `lint`, `test` over the crates the diff touches and those that depend on them, without `PLAYERS` |
| Every 2 hours on main (dispatched by the operator's daemon; the cron `41 */2 * * *` is best effort), and by hand from main | none; the run's conclusion is the result | all four groups: `static`, `lint`, `test` (sharded), every crate, empty base; `bench` is one job that says SKIP unless a hand run passes `-f bench=true`. A `schedule` run of a commit whose newest full run was a complete success runs no group and says so (`tools/ci/passed.py`; a red, cancelled, timed-out or partial run never counts, and a failed lookup runs the gate); a hand run, the daemon's dispatch included, always runs |
| 07:00 UTC on main (dispatched by the operator's daemon; `pins.yml` has no cron), and again on each new head while a failed run holds merging | none; a held row or a failed shard turns the run red and freezes merging | `pins.yml`'s bench: every row (`GX_PINS_BENCH_SHARDS` jobs), the gated rows checked against their pins and the drift reference, the rest re-pinned once by the bot's pull request; and the chained drift: every merge since the ledger's last that changes `play` (up to `GX_DRIFT_SHARDS` jobs) |
| Push to main | none; no gate runs | `image.yml` (only when `deploy/docker/**` changes) |

A draft, a stacked pull request (its base is not main) and a fork run nothing. A new push
cancels the pull request's run before it. The check tests the pull request's own head, not
the merge with main, so what it proves is narrower than the full gate: the backstop exists
because a green `pr` can still break main once merged.

The backstop run is read with `gh run list --workflow gate --event schedule --branch main
--limit 1`. One such run at a time (concurrency group `gate-schedule`, never cancelled).

## When something is red

![A red job: a timeout is run once more, a failed check needs a fix](img/23-red-job.svg)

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
| `test` | `bazel test`, sharded by crate, a crate heavier than a fair share by its test targets; on main also the targets of `MAIN_ONLY` in `tools/ci/shard.py` (the payment check's full deal) | changed crates and their dependents |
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

**Scheduled report (`report.yml`).** Every 3 hours on main, `tools/static/report.sh` runs
sequentially (holding one runner at a time, every job capped at 10 minutes, keeping Cargo's `target/`
across runs): `mutants` (two sequential 6-mutant shards over the last 3 hours
of core changes, merged by `mutants-summary` into the `mutants-summary` artifact), `advisories`,
`checkers-build` (builds `gx-template`, `offers` and `gx-bench` in Cargo's `fast` profile with
`CARGO_INCREMENTAL=0` for sccache and `RUST_MIN_STACK=33554432` to avoid an LLVM `ScalarEvolution`
stack overflow on `gx-scenario`, and uploads the binaries), and `checkers` (downloads those binaries
and runs `gx-template` relations, the `offers` dead-end check, and the Commander views check: one
summary line each, a `NEW` line for any finding absent from the previous run's `checkers` artifact, and
a counted `SKIP` when card data is missing). Running next to nothing turns a job and the run red
(#6579): under 25% of a mutant shard tested, a missing
binary, or 0 checker steps ran. Findings never do. Line coverage is measured by `pins.yml`
([25](25-coverage.md)).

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

**Unchanged tree.** Every group of `tools/gate.sh` ends with the step `tree-unchanged` (#6664): the
tracked files that differ from `HEAD`, with their contents' hashes, are read when the script starts
and again at the end, and a difference fails the run naming each file. A tree that was already dirty
passes as long as no step writes to it; untracked files are not read.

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
re-pin; the next daily bench run measures it, since `crates/gx-ir/` is a benched path.
The event kinds' spec, `docs/hld/spec/events.toml`, is exempt the same way for one change (#5504):
whole `[[kind]]` blocks added at the end of the file. The step requires the head's text to begin with
the base's and, parsed, to differ only by new entries at the end of the `[[kind]]` list. A rename of
a protected file counts both its names.
The files it judges are those of the head against the base branch as it is at the time of the run
(the compare API, `base...head`), not the pull request's own file list, which can still name files
main gained after the pull request opened (#5514). At that API's cap of 300 files both lists count.

**`test-times`** (`tools/static/test_times.py`): timed-out tests, then tests over half their
Bazel timeout, from the run's build events; over 60% fails the `pr` check and is a report in a
full-mode run. The time the machine kept it waiting for a processor (other programs, or the limit on all CI jobs
together) is taken off first (#6697): `tools/build/own_time.py`, which `.bazelrc` puts before every
test, ends the test's log with its own time, the threads that were ready and the load. A test that runs
more threads than its `RUST_TEST_THREADS` waits on its own account, and a log without that line counts
the whole time. A waiver is a line in `tools/static/baseline/test-times-waivers.txt` (label, a
ceiling in seconds, why).

**Timeouts and retry.** A timeout is not a red test: when every failed step or test only timed
out (exit 124, 137 or 143, or Bazel's `TIMEOUT`), the group goes on and ends
`gate: TIMEOUT <what>`; any other failure ends `gate: FAIL`. A deadline in the test step names the
tests then running and their age (`tools/ci/running.py`). Each job runs its group under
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

The batched merge queue that was designed, measured and declined on 2026-12-04 has moved to
[its history page](../history/merge-queue-batch-design.md). Do not propose it again.

### Runbook

There is no queue to run. The commands of the declined design moved with it, to the
[history page's runbook](../history/merge-queue-batch-design.md#runbook).
