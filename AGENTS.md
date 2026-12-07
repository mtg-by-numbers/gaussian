# AGENTS.md — gaussian

A rules-first Magic engine suite in Rust. The design docs in [`docs/`](docs/README.md)
are the spec: [`docs/hld/00-overview.md`](docs/hld/00-overview.md) (suite, crate
graph, module map), [`docs/hld/00-decisions.md`](docs/hld/00-decisions.md) (D1 to
D24; a decision beats any topic doc), [`docs/glossary.md`](docs/glossary.md) (the
only words to use). Code that disagrees with the docs is wrong, or the docs change
first.

Setup, build, test one crate, the pull request steps and the pins are in
[`CONTRIBUTING.md`](CONTRIBUTING.md); this file holds the rules agents follow and the CI
internals they operate, and does not repeat it.

Agent skills (orchestration, brief templates and worker contracts, invariants and
measurements) are indexed in [`docs/agents/README.md`](docs/agents/README.md).
The mistakes that recur, each with its evidence and rule, are in [`docs/agents/do-not.md`](docs/agents/do-not.md).

## Before a PR

Run `tools/orch/preflight.sh` while working and `tools/gate.sh` before opening a PR: see
[`CONTRIBUTING.md` section 5](CONTRIBUTING.md#5-pull-request) for the verdict lines, the size caps and what runs where.
The gate is four groups, each one CI job (`.github/workflows/gate.yml`, self-hosted runners, never
on fork PRs): `tools/gate.sh --group static|lint|test|bench [--shard I/K] [--base SHA] [--pr]`.

- `static`: the spike checks, every Python test, the generator tests, the reference client's
  checks, shell, python, deny, no-alloc, census-data.
- `lint`: clippy, `cargo fmt --check`, no-std, doctests, ratchet, bazel-test-data, fixtures.
- `test`: `bazelisk test` over the shard's crates (`--pr`: only the crates the diff touches).
- `bench`: `bench-regress` over the shard's gated rows (not in the pull request set).

Add, check or remove a CI worker box with `ops/runner/worker.sh` ([`ops/runner/README.md`](ops/runner/README.md)).

It also runs the static checks in `tools/static/`; each step prints its tier:

- **hard** (must pass): `shell` (pinned shellcheck over `tools/**/*.sh` and
  `crates/*/lint/*.sh`), `python` (`py_compile` and undefined names in `tools/`),
  `no-alloc` (no `alloc` or `std` in any core `src/` file), `deny` (`deny.toml`:
  Apache-2.0-compatible licences, crates.io only, an explicit crate allowlist),
  `no-std` (core crates build for `x86_64-unknown-none`), `doctests` (every crate),
  `bazel-test-data` (`tools/static/bazel_test_data.py`: every test source, and every
  data file it reads, is in its `gx_tests` target's `srcs`/`data`; a Cargo run cannot
  see the miss, so #1969 and #2011 were red only in the Bazel shard),
  `census-data` (`tools/build/tests/census_data_test.py`: every test that reads the
  shared lowered table is in its crate's `gx_tests(census_data = [...])`; the Bazel
  target for it ran only when a diff reached `//tools/build`, so #2016 merged without
  the listing and main went red),
  `static-fixtures` (each hard and ratchet check fails its fixture),
  `bench-regress` (the `bench` group, in the queue only: `tools/bench/regress.py` counts the gated bench rows under
  Callgrind and fails a row over its tolerance against
  `docs/hld/spec/bench-baseline.json`; one-sided, so a faster PR edits nothing; the
  baseline is owner-review only, `--refresh` writes a new one; `gate.mode = "report"`
  passes while the baseline is stale; without valgrind it skips locally, never in CI).
- **ratchet** (new violations fail): `ratchet` (`tools/static/ratchet.py`: clippy
  complexity at `clippy.toml`'s thresholds, panic lints in core lib code, files over
  800 lines, cargo-machete's unused dependencies) and `python`'s unused imports.
  Baselines in `tools/static/baseline/` are keyed by crate, file and item. Fix new
  violations in the code; never add a baseline line. A line the code no longer has
  prints `stale, remove me`: delete it in any PR.
- **hard on the pull request check, report in the merge group**: `test-times`
  (`tools/static/test_times.py`: timed-out tests, then tests over half their Bazel timeout,
  from this run's build events). A test this run executed that took over 60% of its Bazel
  timeout fails the pull request check: split it or speed it up, and a slowdown from the pull
  request is reverted, not split. The only waiver is a line in
  `tools/static/baseline/test-times-waivers.txt` (label, a ceiling in seconds, why).
- **report** (never fails): outside the gate,
  `tools/static/report.sh` (coverage per crate, cargo-mutants over the changed code,
  advisories), the `report` CI workflow.

A new workspace crate needs a `bans.allow` entry in `deny.toml` too (a third-party crate: [`CONTRIBUTING.md` section 4](CONTRIBUTING.md#4-change)).

Lanes are claimed in `tools/ci/lanes.toml` (lane name, path globs, head-branch globs); the label
rules are in [`CONTRIBUTING.md` section 4](CONTRIBUTING.md#4-change). The `lanes` step
(`tools/ci/lanes.py`) reads the claims from the base commit and the labels live, so a label added
after a failure counts on a re-run of the failed job. Add a lane to the file when it starts and drop
it when it lands. A new `Program` method gets a default body (and a line in `forward_program!`) so
lanes do not force edits in every implementor.

New test-card stubs in `gx-view`'s `repl_index::stub` and `trig_index::stub` take ids from their
CR section's block (`0xFs00..=0xFs7F` for replacement stubs and `0xFs80..=0xFsFF` for triggered
stubs, where `s` is the CR hundreds digit `1..=9`; e.g., CR 7xx uses `0xF700..=0xF7FF`), while
`0xFE00..=0xFEFF` and `0xFF00..=0xFFFE` hold the frozen legacy stubs. Each stub is one entry in
its file's `stubs!` table, and `gx-view`'s uniqueness test rejects duplicate ids, duplicate names,
cross-table collisions, and out-of-range ids.

### CI and the gate

The gate's first step (`toolchain-pin`, `tools/toolchain.sh`) fetches the pinned Python, Node and
bazelisk (`tools/toolchain.toml`, version and sha256) once per box into `~/.cache/gaussian/tools`
(`GX_TOOLS`), links them from `.bin/`, puts them first on `PATH` and checks the versions. A workflow
step that runs a tool script does the same (`eval "$(tools/toolchain.sh env)"`). The `web-client`
step builds and tests the reference client on that Node; a pass is remembered in the tools cache, so
it reruns only when the pin, the overlay or Node change.

The statuses are in [`CONTRIBUTING.md` section 5](CONTRIBUTING.md#5-pull-request). The batch's check, `gate`, runs every gated bench row (instruction
counts only, dealt over the `bench` shards; a batch that touches no benchmarked path skips them with
the reason printed). A diff of the gate's own machinery runs every test on the `pr` check. A last job,
`tools/ci/verdict.py`, joins the jobs into the one status: `success` only when every group ran and
passed; a skipped group is never green.
A push to main runs nothing, since main's head is the commit the queue just gated. Every 2 hours (and by hand, `gh workflow run gate --ref main`)
`gate.yml` runs full mode on main's head: all four groups, every crate's tests and every gated
bench row, with no commit status; the run's conclusion is the result (`gh run list --workflow gate
--event schedule --branch main --limit 1`), and a red one is the orchestrator's first priority. The `report` workflow (four jobs: coverage, mutants, advisories, bench; each
capped at 10 minutes) runs every three hours on the pool `GX_REPORT_RUNS_ON` names, over the
last three hours' changes, never cancelled; the docs site and the demo image build on
GitHub-hosted runners. The design is
`docs/hld/23-merge-queue.md`.

```mermaid
flowchart LR
  subgraph pr["pull request: status pr"]
    direction LR
    P1["static"] & P2["lint"] & P3["test: changed crates"] --> PV{{"verdict"}}
  end
  subgraph q["merge queue: status gate"]
    direction LR
    Q1["static"] & Q2["lint"] & Q3["test 1..K"] & Q4["bench 1..B"] --> QV{{"verdict"}}
  end
  pr --> q --> M["push to main: nothing"]
```

Every job has `timeout-minutes: 10`, and runs its group under `timeout --signal=TERM --kill-after=20 540`:
on that inner deadline `gate.sh` stops its step and ends `gate: TIMEOUT <group> deadline (in step <name>)`.
Raising a timeout is never the fix: split the group (more shards) or the test. Tuning is a
repository variable, never a pull request:

| Variable | Holds | Unset means |
|---|---|---|
| `GX_BATCH_RUNS_ON` | label list for full-mode jobs (merge group, scheduled and manual runs on main), as JSON | `["self-hosted","gaussian"]` |
| `GX_PR_RUNS_ON` | label list for `pr` jobs, as JSON | `["self-hosted","gaussian"]` |
| `GX_TEST_SHARDS` | number of `test` jobs in full mode (1 to 8) | 1 |
| `GX_PR_TEST_SHARDS` | number of `test` jobs on a pull request (1 to 8) | 1 |
| `GX_BENCH_SHARDS` | number of `bench` jobs (1 to 8) | 1 |
| `GX_REPORT_RUNS_ON` | label list for the `report`, `pages`, `pins` and `eval` jobs, as JSON | `GX_PR_RUNS_ON`, else `["self-hosted","gaussian"]` |
| `QUEUE_ENGINE` | `batch` makes `verdict.py` post `gate` only on a batch commit; read by `gate.yml`'s verdict step | native (a pull request run also posts `gate`) |
| `GX_SOLO_WAIT` | seconds a mixed merge group waits per attempt (0 to 210) | 180 |
| `GX_COVERAGE_RATCHET` | `report` or `fail` for `coverage.py ratchet` (`pins.yml`) | `report` |

A runner states its core budget in `GX_JOBS`; the Bazel and Cargo steps obey it.
GX_JOBS is the job budget for every build; scripts read it, then CARGO_BUILD_JOBS, then the default in tools/lib/jobs.sh.

A pipeline change lands alone. A commit that touches `.github/**`, `tools/ci/**` or `tools/gate.sh`
never shares a merge group with another pull request: the `plan` job of a merge-group run
(`tools/ci/solo.py`) reads the group's commits that main does not hold yet, and when a pipeline
change sits beside another commit it waits for the ones ahead to merge (`GX_SOLO_WAIT` seconds,
then one re-run by `retry.yml`). A group still mixed after that fails with `gate: FAIL solo ...`:
the queue removes the entry and rebuilds the ones behind. A pipeline pull request on its own
passes at once; queue it when the queue is short.

A timeout is not a red test: when every failed step or test only timed out (exit 124,
137 or 143, or Bazel's `TIMEOUT`), the group goes on and ends `gate: TIMEOUT <what>`, listed
in the job summary and at the top of the `test-times` report; any other failure still ends
it `gate: FAIL`. `retry.yml` re-runs a gate run's failed jobs once when no failed job's log
holds `gate: FAIL`: a job that ended `gate: TIMEOUT` or with no verdict at all (killed, its
runner lost), in a merge-queue run too (the `gate` status stays pending meanwhile; a second
timeout fails it). Never a `gate: FAIL`, a second attempt or a run a newer push replaced
(`tools/ci/retry_decide.py` decides and writes its reason to the job summary). Drain a runner
before restarting it.

A failed merge-group run reports itself (`.github/workflows/culprit.yml`, `tools/ci/culprit.py`):
the failing tests from the job logs, one `ready` issue per distinct test (found again by a marker,
so a repeat is a comment), and a comment on the pull request the group was built for. The queue's
groups are cumulative, so the first group that fails with every group ahead green names its own
pull request; the report says `culprit`, `behind` (a group ahead failed first) or `suspect` (a
group ahead has no result). It only reads runs and writes issues: the queue removes the entry.

## Run

The commands (`bazelisk test`, `cargo test -p <crate>`, clippy, `tools/spike/check.py`) are in
[`CONTRIBUTING.md` sections 2 and 3](CONTRIBUTING.md#2-build). Agents test the crates they changed, never `--workspace`.

Through Cargo the card-data tests skip, and say so, unless the release is linked in `.cards/oracle-grammar/`
(`tools/cards/fetch.sh`; `GX_ORACLE_REQUIRE=1` makes a missing release an error); a clean checkout runs without it.
Under Bazel the card-data release is the `@oracle_grammar` repository rule (`tools/build/oracle.bzl`), found
through `GX_ORACLE_DIR` (`--repo_env`), else the fetch cache (`GX_CARD_DATA` is a deprecated alias for one release), and checked
against `crates/gx-front/src/ogram.rs`'s pins at fetch time; a test's cache key holds the data,
not a path string.

`tools/gate.sh` installs `rust-toolchain.toml`'s Rust for the Cargo steps when it is missing; it must
equal MODULE.bazel's (Bazel 9.3.2, rules_rust 0.75.0, Rust 1.98.0). Generated code sources
`include!(env!("GX_GEN_LAYOUTS"))` (and `GX_GEN_EVENTS`); under Bazel it comes through `gx_gen`
(`tools/gen/gen.bzl`) into `gx-state`, `gx-prog` and `gx-blob`.

## Where a change goes

One crate per row of the module map; a module not in the map is added to the
module map in `docs/hld/00-overview.md` first. Each module's doc comment names its design doc.

| Kind of change | Crate |
|---|---|
| store and `derived` layouts, facets, zones, event kinds, `emit`, journal, rng, `Scratch`, `Nest` | `gx-state` (core) |
| views: `chars`, `ce`, trigger and replacement indexes, candidates, `derive` | `gx-view` (core) |
| op interpreter, `act`, frames (`control::*`), replace, trigger, mana, cost, target, legal | `gx-core` (core) |
| ops, card definitions, static tables, filters, formats | `gx-prog` (core) |
| typed IR; Oracle text to IR; IR to program | `gx-ir`, `gx-front`, `gx-compile` |
| state blob, canonical order, redaction; logs and replays; seat rows | `gx-blob`, `gx-log`, `gx-encode` |
| bot policies (the `Policy` trait, the seeded draw, baselines, registry) | `gx-policy` |
| scenarios and the CR ledger; search; evaluators | `gx-scenario`, `gx-search`, `gx-infer` |
| sessions; the browser client; reference-engine exporters and harness | `gx-server`, `gx-client`, `gx-oracle` |
| instruction-count benches; allocation sign-off and pools | `gx-bench`, `gx-alloc` |
| SIMD kernels and dispatch levels | `gx-simd` |

Dependencies follow the crate graph; no cycles (D3).

## Rules

The rules in [`CONTRIBUTING.md` section 3](CONTRIBUTING.md#3-test) (core crates `no_std`, signed-off allocation, no nondeterminism) apply; also:

- **Core crates** never link `alloc`; their smoke tests check it. An `alloc_scope!` id not in
  `alloc/signoffs.toml` fails to compile. `#![forbid(unsafe_code)]` everywhere but `gx-alloc` and `gx-simd` (its `x86` module only:
  kernels; each `unsafe` block has a SAFETY note and a scalar twin it must equal).
- **Third-party crates** only where a crate cannot exist without one; say why in its
  `Cargo.toml`. They reach Bazel through `crate_universe` (`@crates//:<name>`).
- **Copy nothing** from other engines, the CR or card text (docs/README.md rule 8).

## Protected paths (operator review; `.github/CODEOWNERS`)

The list is in [`CONTRIBUTING.md` section 4](CONTRIBUTING.md#4-change), item 3.

CODEOWNERS names `@mtg-by-numbers/maintainers`, a placeholder: the team must exist
in the GitHub organisation, with write access, before review is enforced.

A pull request that changes one of them needs the label `owner-ok`: `tools/ci/owner_ok.py` fails the gate's
`owner-ok` step over the pull requests themselves (its own on a pull request, every entry of a merge group),
naming each protected file it refuses, and the pins bot's `bot/pins` may change the derived pins only.

A pull request that touches a path the gated bench rows read (the crates `gx-bench` builds, the generator's
inputs and the layout and spec TOMLs; `python3 tools/ci/benched.py --list`) needs the label `benched=true`: the
pull request set skips the bench, so `tools/ci/benched.py` fails the `benched` step of the `pr` check without
it (`bot/pins` is exempt; the merge group and main run the bench itself). Run `tools/gate.sh --group bench` on
the head, paste the rows over +0.1% (or "all <= +0.1%") into the pull request body, add the label and re-run
the failed job; labels are read live.

## Signing

Agents sign commits and PRs with a self-generated id such as `gx-a7f3` (four hex
digits, kept for the session). Never a model or vendor name.
