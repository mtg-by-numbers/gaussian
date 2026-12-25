# AGENTS.md — gaussian

A rules-first Magic engine suite in Rust. The design docs in [`docs/`](docs/README.md)
are the spec: [`docs/hld/00-overview.md`](docs/hld/00-overview.md) (suite, crate
graph, module map), [`docs/hld/00-decisions.md`](docs/hld/00-decisions.md) (D1 to
D31; a decision beats any topic doc), [`docs/glossary.md`](docs/glossary.md) (the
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
[`CONTRIBUTING.md` section 5](CONTRIBUTING.md#5-pull-request) for the verdict lines, the size rules and what runs where.
The gate is four groups, each one CI job (`.github/workflows/gate.yml`, self-hosted runners, never
on fork PRs): `tools/gate.sh --group static|lint|test|bench [--shard I/K] [--base SHA] [--pr]`.

- `static`: the spike checks, every Python test, the generator tests, the reference client's
  checks, shell, python, deny, no-alloc, census-data.
- `lint`: clippy, `cargo fmt --check`, no-std, doctests, ratchet, bazel-test-data, fixtures.
- `test`: `bazelisk test` over the shard's crates (`--pr`: only the crates the
  diff touches and their dependents).
- `bench`: `bench-regress` over the shard's gated rows (not in the pull request set; on main only on a hand run
  with `-f bench=true`: the pins workflow measures every row once a day).

Add, check or remove a CI worker box with `ops/runner/worker.sh` ([`ops/runner/README.md`](ops/runner/README.md)).
The gate also runs the static checks in `tools/static/`; each step prints its tier:

- **hard** (must pass): `shell`, `python`, `no-alloc`, `deny`, `no-std`, `doctests`,
  `bazel-test-data`, `census-data`, `static-fixtures` and `bench-regress` (full-mode runs only).
- **ratchet** (new violations fail): `ratchet` (`tools/static/ratchet.py`) and `python`'s unused
  imports. Baselines in `tools/static/baseline/` are keyed by crate, file and item. Fix new
  violations in the code; never add a baseline line. A line the code no longer has prints
  `stale, remove me`: delete it in any PR (with `owner-ok`: `tools/ci/` and `tools/static/`, the
  gate's checks and baselines, are protected paths).
- **`test-times`** (hard on the pull request check): a test that took over 60% of its Bazel timeout,
  less the time the machine kept it waiting for a processor, fails it; split or speed up the test (a slowdown from the PR is reverted). The only waiver is a line in
  `tools/static/baseline/test-times-waivers.txt`.
- **report** (never fails): `tools/static/report.sh`, the `report` workflow (its `mutants` and
  `checkers` jobs fail only when they run next to nothing).

What each step checks, and why: [`docs/hld/23-merge-queue.md`, CI internals](docs/hld/23-merge-queue.md#ci-internals).
A crate's integration tests link into one Cargo binary and a few Bazel ones: a new `tests/<name>.rs` gets
its line in the crate's `tests/main.rs` (`files!`, in order), and a BUILD file never declares `rust_test`
(`gx_tests` and `gx_unit_test`, `tools/build/tests.bzl`); `tools/static/test_binaries.py` (`test-binaries`,
hard) refuses a test binary of its own.
A new workspace crate needs a `bans.allow` entry in `deny.toml` too (a third-party crate: [`CONTRIBUTING.md` section 4](CONTRIBUTING.md#4-change)).

Lanes are claimed in `tools/ci/lanes.toml` (lane name, path globs, head-branch globs); the label
rules are in [`CONTRIBUTING.md` section 4](CONTRIBUTING.md#4-change). The `lanes` step
(`tools/ci/lanes.py`) reads the claims from the base commit and the labels live. Add a lane to the
file when it starts and drop it when it lands. A new `Program` method gets a default body (and a line
in `forward_program!`) so lanes do not force edits in every implementor.

New test-card stubs in `gx-view`'s `repl_index::stub` and `trig_index::stub` take ids from their
CR section's block (`0xFs00..=0xFs7F` for replacement stubs and `0xFs80..=0xFsFF` for triggered
stubs, where `s` is the CR hundreds digit `1..=9`; e.g., CR 7xx uses `0xF700..=0xF7FF`), while
`0xFE00..=0xFEFF` and `0xFF00..=0xFFFE` hold the frozen legacy stubs. Each stub is one entry in
its file's `stubs!` table, and `gx-view`'s uniqueness test rejects duplicate ids, duplicate names,
cross-table collisions, and out-of-range ids.

### CI and the gate

There is no merge queue (off by owner decision, D29; do not propose it). A change lands in three steps
([`docs/hld/23-merge-queue.md`](docs/hld/23-merge-queue.md)):

1. **The `pr` check**, on a non-draft pull request to main from this repository: `static`, `lint` and
   the tests of the crates the diff touches and of every crate that depends on them (a diff of the gate's
   own machinery runs every test).
   `tools/ci/verdict.py` joins the jobs into the one status: `success` only when every group ran and
   passed; a skipped group is never green. It does not run the bench, and nothing measures a pull request:
   main is measured once a day (see Protected paths).
2. **The sweeper** (operator tooling, outside this repository) merges every non-draft pull request
   that is green on its own `pr` check, every 60 seconds, and updates a branch only when it is
   `CONFLICTING`. A `pr` check that is red because of main gets `gh pr update-branch`, never a re-run.
   Open pull requests are capped at 15.
3. **The backstop on main**: every 2 hours (and by hand, `gh workflow run gate --ref main`) `gate.yml`
   runs all four groups and every crate's tests, with no commit status (its `bench` group says SKIP unless
   a hand run passes `-f bench=true`); a red
   run (`gh run list --workflow gate --event schedule --branch main --limit 1`) is the orchestrator's
   first priority. A push to main runs no gate and posts no status; it starts only `pins.yml` (when the
   diff touches the bench's inputs), `pages.yml` (the docs site) and `image.yml` (when
   `deploy/docker/**` changes).

Every job has `timeout-minutes: 10` and ends with a `gate:` verdict line (one exception, below). A timeout is not a red test:
it ends `gate: TIMEOUT <what>` and `retry.yml` re-runs it once; any other failure ends `gate: FAIL` and
is never re-run. Raising a timeout is never the fix: split the group (more shards) or the test. The one exception (owner 12-21, D-BENCH-DAILY-1221): `pins.yml`'s `bench-build` and `bench` shard jobs have `timeout-minutes: 30`, because the bench runs once a day, off the pull request path, and a failure stops the pipeline; `tools/static/workflows.py` names them and caps nothing else above 10. Pools
and shard counts are repository variables (`GX_PR_RUNS_ON`, `GX_BATCH_RUNS_ON`, `GX_TEST_SHARDS`,
`GX_PR_TEST_SHARDS`, `GX_BENCH_SHARDS`), a setting and never a pull request. A runner states its core
budget in `GX_JOBS`; the Bazel and Cargo steps obey it. The toolchain pin, the retry rule and the
variable table are in the CI internals section of the design doc.

## Run

Tests and optimised programs go through Bazel, whose cache every worktree and the CI runners on a box share:
`bazelisk test //crates/<crate>/...` and `bazelisk build --config=bench //crates/gx-bench:offers`. Cargo is for clippy,
`fmt` and what has no Bazel target. The commands and the three program configurations are in
[`CONTRIBUTING.md` sections 2 and 3](CONTRIBUTING.md#2-build). Agents test the crates they changed, never the whole workspace.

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

No pull request is measured and none waits for the bench (owner 12-21, gaussian-ops D-BENCH-3X-1221): a green
`pr` check merges. The `benched` step still says when a pull request touches a path the gated bench rows read
(`python3 tools/ci/benched.py --list`); it only reports, and the label `benched=true` is not needed. Main is
measured once a day (07:00 UTC, D-BENCH-DAILY-1221): opsd dispatches `pins.yml`, which measures every row,
gated ones included (the engine rows, the whole-game and Commander table rows, the search-tree and Commander
search-sim rows), and re-pins once a run. A gated row over its tolerance keeps its old pin and turns the run red;
opsd then searches the merges since the pin for the one that raised it, and files an issue naming that pull
request (area/bench, kind/perf). Never edit the baseline to hide one. An author never runs the bench for a
pull request.

## Signing

Agents sign commits and PRs with a self-generated id such as `gx-a7f3` (four hex
digits, kept for the session). Never a model or vendor name.
