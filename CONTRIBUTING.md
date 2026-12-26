# Contributing to gaussian

One page: set up, build, test one crate, change something and open a pull request.
The design docs are the spec ([docs/README.md](docs/README.md)); a change that
disagrees with them is wrong, or the docs change first. [AGENTS.md](AGENTS.md) holds the
rules agents follow and the CI internals; [docs/agents/README.md](docs/agents/README.md)
indexes the agent skills (orchestration, brief templates, invariants, measurements).
Use only the words in [docs/glossary.md](docs/glossary.md).

## 1. Setup

```sh
git clone https://github.com/mtg-by-numbers/gaussian && cd gaussian
bash tools/cards/fetch.sh        # card data: fetch the pinned Oracle release, link it at .cards/oracle-grammar
tools/toolchain.sh fetch         # pinned Python, Node and bazelisk, linked from .bin/
```

- **Rust** comes from `rust-toolchain.toml` (installed by `rustup` on the first `cargo` run;
  it must equal the version `MODULE.bazel` pins).
- **Card data** is the pinned release named in `crates/gx-front/src/ogram.rs`. `fetch.sh` caches it
  under `~/.cache/gaussian/oracle-grammar/` and links it; set `GX_ORACLE_DIR=/dir` to use another
  directory. Without it, tests that need card data skip (section 3).
- **Pinned tools**: `tools/toolchain.sh fetch` fills `.bin/` (gitignored) with the Python, Node and
  `bazelisk` that `tools/toolchain.toml` pins; `eval "$(tools/toolchain.sh env)"` puts them first on
  `PATH`, and `tools/gate.sh` does this itself.
- The Comprehensive Rules text is not in the tree; cite rule ids, never copy rule or card text.

## 2. Build

- **Bazel** builds the programs and runs the tests, here and in CI (`.bin/bazelisk`, Bazel 9, `rules_rust`).
  With a disk cache (`user.bazelrc`), what one worktree built or tested is not built or run again in another:
  `.bin/bazelisk build --config=bench //crates/gx-bench:offers`. A dependency goes in the crate's
  `Cargo.toml` and `BUILD.bazel` together; `tools/static/bazel_test_data.py` finds a missing `data` entry.
- **Optimised programs** need a configuration (`.bazelrc`): `bench` (thin LTO, 16 codegen units: the usual
  choice), `release` (fat LTO, one unit, slow to build: programs that play recorded or published games) or
  `fast` (no LTO: a program that only has to run). Never compare instruction counts of two of them. A program
  built this way finds the card data through `GX_ORACLE_DIR`.
- **Cargo** stays for what Bazel does not do here: `clippy`, `fmt`, `check`, rust-analyzer, a coverage run,
  the container image, the programs with no Bazel target, and the scripts under `tools/` that still call it.
  `gx-ledger` needs a debug build: its wrong engines are compiled out of an optimised one. Prefer
  `-p <crate>` to `--workspace`. Its profiles (`Cargo.toml`) are `dev` (default, line tables only; `gx-front` and `gx-blob`
  are optimised even here), `release` (fat LTO, one codegen unit), `fast`, and `profiling` (release plus line
  tables, for profilers only; published numbers never come from it).
- Generated code is never committed: `tools/gen/` builds it from `docs/hld/layouts/*.toml` and
  `docs/hld/spec/*.toml` (each crate's `build.rs` under Cargo).
- Box-local Bazel settings go in `user.bazelrc` (gitignored). Pipe long output to a file under
  `.spike/` and read its tail.

## 3. Test

**To test the crate you changed, run `.bin/bazelisk test //crates/<crate>/...`**, as CI does. Link the
card data first (`bash tools/cards/fetch.sh`, section 1). A `(cached)` pass is a real pass of the same code.
The other commands answer other questions:

| Command | Use it for |
|---|---|
| `.bin/bazelisk test //crates/<crate>/...` | one crate while iterating (the default); `--test_filter=<file>::` for one file |
| `tools/gate.sh --group test --pr` | what CI runs on a pull request: the crates your diff touches |
| `cargo test -p <crate>` | a test that needs `--release`, a debugger, or no Bazel at all |
| `tools/repro/flake.sh <crate> <test> [N]` | does one test fail under load (N runs, `--load K`) |
| `tools/repro/build.sh` | every test binary built once, listed in a manifest, to run without Cargo |

```sh
.bin/bazelisk test //crates/gx-state/...     # one crate (the usual loop), as CI runs it
cargo test -p gx-state                       # the same through Cargo
cargo test -p gx-state --test tests <file>:: # one integration test file (each is a module of tests/main.rs)
cargo test -p gx-state --lib                 # unit tests only
cargo test --workspace                       # every crate (slow; CI does this per changed crate)
cargo clippy -p <crate> --all-targets -- -D warnings
cargo fmt --all --check
python3 tools/spike/check.py                 # every CR id has one home; diagrams; pinned links
```

- **Card-data tests** read the Oracle release. With `.cards/oracle-grammar` linked (section 1), they run;
  without it they skip. `GX_ORACLE_REQUIRE=1` turns a skip into a failure, so use it to be sure a
  card-data test ran. `GX_ORACLE_DIR` names the release directory (`GX_CARD_DATA` is a deprecated
  alias). Under Bazel, `--test_tag_filters=-card-data` drops the tests that need the data.
- A crate's integration tests are one binary: `tests/main.rs` lists every `tests/*.rs` (`files!`, in
  order), so a new file gets its line there (`tools/static/test_binaries.py`). Each file starts with
  `gx_alloc::install!();` after its `//!` doc block, and the root installs the checking allocator.
  The files share one process, so a test that reads a process-wide count (the allocator's, a view's
  probes) starts with `gx_alloc::alone!();`, which runs it in a child process of its own. On an armed thread an
  allocation outside an `alloc_scope!(id)` fails the test; the ids are in `alloc/signoffs.toml`.
- The core crates (`gx-state`, `gx-view`, `gx-core`, `gx-prog`) are `#![no_std]` and never link
  `alloc`. No `HashMap`/`HashSet`, wall clock or ambient randomness anywhere.

## 4. Change

1. **Read the design doc first.** The module map in [docs/hld/00-overview.md](docs/hld/00-overview.md)
   gives one crate per module; the table in [AGENTS.md](AGENTS.md) ("Where a change goes") maps a kind
   of change to its crate. A module not in the map is added to the map first. Decisions in
   [docs/hld/00-decisions.md](docs/hld/00-decisions.md) beat any topic doc.
2. **Test first.** Rule work cites CR ids and comes with a scenario under `scenarios/` that fails
   before your change ([docs/hld/16-scenarios.md](docs/hld/16-scenarios.md)).
3. **Protected paths** need the owner's `owner-ok` label on the pull request: store layouts
   (`docs/hld/layouts/`, `crates/gx-state/src/store.rs`), event kinds and facets
   (`crates/gx-state/src/event.rs`, `docs/hld/spec/events.toml`, the `docs/glossary.md` catalogues), the
   stored header's offsets (`crates/gx-state/src/event/emit/header_at.rs`), IR enums (`crates/gx-ir/src/`),
   `alloc/signoffs.toml`, the gate (`.github/`, `tools/gate.sh`, and its checks and baselines
   `tools/ci/`, `tools/static/`), `.mergify.yml` and the bench (`crates/gx-bench/src/`, its baseline
   `docs/hld/spec/bench-baseline.json`, its fixed drift reference `docs/hld/spec/bench-drift-reference.json`,
   the chained drift's reference `docs/hld/spec/widecheck-reference.json` and
   `tools/bench/gate-rows.json`, and its runners
   `tools/bench/regress.py`, `tools/bench/run.py`). The label is the owner's: open the pull
   request without it and say in the body that it needs it. The owner may let the orchestrator set
   it on a pull request an approved owner decision covers (owner 12-06), and it logs each one;
   `tools/ci/owner_ok.py` checks that the label is there, not who set it. The list lives in
   `tools/ci/owner_ok.py` (`--list`); `.github/CODEOWNERS` and this item name the same paths, and
   `tools/ci/test_owner_ok.py` fails when they drift.
   One exemption (owner 12-08, #3486): a pull request whose protected changes are only appends to
   `crates/gx-ir/src/` passes without the label. An append is a new enum variant at the end of an
   enum (never in the middle: that shifts the order, hash and index encodings after it) or a new field at the
   end of a struct that derives `Default`, with no other line changed. A rename, a removal, a
   reorder, a changed type or attribute, a new item, a new match arm or any other code change in
   `crates/gx-ir/src/`, and every other protected path, still need `owner-ok`; the `owner-ok` step
   prints which IR files it exempted and why the others were not. Appending whole `[[kind]]` blocks at
   the end of the `[[kind]]` list in `docs/hld/spec/events.toml` is exempt the same way
   ([23](docs/hld/23-merge-queue.md#ci-internals)).
4. **Lanes.** Paths that parallel lanes work on are claimed in `tools/ci/lanes.toml` (under
   `tools/ci/`, so a claim needs `owner-ok`). The `lanes` step
   fails a pull request that changes a claimed path unless its branch matches the lane's globs (for
   example `bug/*`, `chunk/*`, `cr-*`), it carries `lane:<name>`, or it carries `lane-override`.
   Add a label with `gh api -X POST repos/mtg-by-numbers/gaussian/issues/<N>/labels -f 'labels[]=lane:cr'`.
5. A new third-party crate needs a `bans.allow` entry in `deny.toml` and a reason in its `Cargo.toml`;
   a new `Program` trait method needs a default body.

## 5. Pull request

**Size** (owner decision 2026-12-19, D-SIZE-1219). One concern per pull request. The limit counts
only production lines: lines added or deleted against the merge base with `main` in
`crates/*/src/**.rs` and `crates/*/build.rs`, outside an inline `#[cfg(test)]` module. Tests
(`tests/`, `benches/`, `examples/`, `mutant/`, `*_test*.rs`), scenarios, docs, generated files, pins,
baselines and tool scripts do not count.

- Over 600 production lines warns; over 1,000 is refused. A bigger change lands as sequential pull
  requests, split by concern.
- Over 2,500 lines in all, not counting docs and pins, warns: a heavy review, so say why in the body.
  Nothing is refused on the total.
- A `.rs` file over 750 lines warns and is never refused. A hot spot is split or restructured: a file
  that 40 or more merged pull requests touched in 14 days, or that had 3 or more conflicting main
  merges (a watch list at 20 or 2; `tools/static/report.sh hotspots`). A registry file (a `mod` list,
  an enum, a table) gets a structural fix, one entry per file or distributed registration, not a split
  by length.

A local pre-push hook outside this repository enforces the limit (moving it in is #2687);
`tools/orch/preflight.sh` reports the same numbers (`size`, `cap`) without it. Never bypass the hook.
Once a month the defect rate by size (reverts, pull requests named as breaking `main`, fix-ups within
72 hours) is checked (`tools/static/defects.py`, the `defects` workflow): if pull requests over 750
production lines come out at twice the base rate, the limit goes back to 750.

**Before you open it:**

```sh
tools/orch/preflight.sh          # fast working-tree check: conflict, cap, lane, pins, fmt, ratchet, docs (--help)
tools/gate.sh                    # the pull request set: static, lint, and the tests of the changed crates and their dependents
```

`tools/gate.sh` ends with `gate: PASS`, `gate: FAIL <step>`, `gate: SKIP <reason>` or
`gate: TIMEOUT <what>`. It is the same script CI runs, one group per job
(`tools/gate.sh --group static|lint|test|bench`).

**What runs where.**

| When | Status | Runs |
|---|---|---|
| Pull request (non-draft, from this repository) | `pr` | `static`, `lint`, `test` over the crates the diff touches and those that depend on them, without the crates that only play the engine (`tools/ci/scope.py`, `PLAYERS`) |
| Every 2 hours on main (dispatched by the operator's daemon; the repository's own cron is best effort) | none (the run's conclusion is the result) | all four groups: `static`, `lint`, `test` (sharded); `bench` says SKIP unless a hand run passes `-f bench=true` |
| 07:00 UTC on main (dispatched by the operator's daemon) | none (a held row or a failed shard turns the run red and freezes merging) | `pins.yml`: every bench row measured (instruction counts, built once, then sharded into 30-minute jobs (the one exception to the 10-minute cap, D-BENCH-DAILY-1221)), the gated rows checked against their pins, the rest re-pinned once by the bot's pull request |
| Push to main | no gate and no status | `image.yml` starts on its own paths; `pins.yml` and `pages.yml` run once a day; the 2-hourly run is the backstop |

**Landing runs outside this repository.** The `pr` check is all the repository itself does: no file here
merges, dispatches the backstop or the bench run, or freezes main on red (no pull request is measured). The
operator's sweeper does (it merges a green, non-draft pull request about a minute after its check passes,
and `gh pr update-branch` is its answer to a check that is red because main moved). Nobody is asked to
review a pull request and a fork gets no check. How the pieces fit, and what the sweeper owes
(updating a branch far behind main before it merges): [docs/hld/23-merge-queue.md](docs/hld/23-merge-queue.md#who-lands-a-change-this-repository-and-the-operator-tooling).

A draft, a stacked pull request and a fork run nothing. A change to `.github/**`, `tools/ci/**`,
`tools/static/**` or `tools/gate.sh` is a pipeline change: it needs an owner look. The ratchet checks (`tools/static/ratchet.py`) fail
only on new violations: fix them in the code, never add a baseline line. Design (landing: the `pr` check, the sweeper, the gate on main; no merge queue):
[docs/hld/23-merge-queue.md](docs/hld/23-merge-queue.md).

**Opening it.** Branch from `main`, keep one logical change per pull request, and write a body that says
what changed and why, the checks you ran, and `Fixes #N` (the issue's acceptance is fully met) or
`Part of #N` with a `Left:` line (it is not). Never `Fixes` beside a `Left:`. A pull request that
approximates a rule or leaves a map row `partial` names the follow-up issue. The sweeper merges it
once its `pr` check is green; do not merge it by hand (only the operator does it). A pull request that touches
a benched path needs no label and no bench run: main is measured once a day, and a gated row over its
tolerance is traced to the pull request that raised it, which gets an issue.

**Signing.** Agents sign commits and pull requests with a self-generated id such as `gx-a7f3` (four hex
digits, kept for the session), never a model or vendor name. Human contributors use their own name.

**Issues and milestones.** Work is tracked in GitHub issues, labelled by functional area and grouped
into milestones (rule waves, seams, speed passes, CI and pins). Find or file the issue before the pull
request, and link it from the body.

## 6. Pins

Some tracked files are derived from the code: the census floors and ids, the bench baseline with the
pages generated from it, the analytics and coverage rows with their pages and charts, and the roadmap
data. **Only the pins bot writes them** (branch `bot/pins`, touching nothing else); a feature pull
request never edits them, because several pull requests in the queue would each change them from their
own base. If your change needs a floor to move, say so in the body and leave the file alone.
`python3 tools/ci/pins.py --list` prints the pinned paths and `tools/ci/pins.py --base REF` is the
check the pull request gate runs. A count on a docs page states the commit it was measured at, on the
same line, or is left out.

## 7. Experiments

An experiment is work that may not stay: a lab, a probe, a comparison run, a prototype queue. It follows one lifecycle.

- **Start with an issue** titled `Experiment: <path> - promote or remove by <date>`, with an end date.
- **Keep it in one named directory** (under `runs/` or its own subdirectory), never beside live tooling.
- **At the end date, promote or remove it.** Promote means a live row in [docs/agents/repo-map.md](docs/agents/repo-map.md)
  and its tests in the gate (the `static` group's test discovery runs any `tools/**/test_*.py`). Otherwise delete it.
- **Until then**, its repo-map row names the issue. `tools/spike/repo_map.py` (a step of `tools/spike/check.py`)
  refuses a directory with no row, so an experiment cannot hide.
