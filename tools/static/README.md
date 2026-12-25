# tools/static

Static checks: fast, no build. Every few-second check that reads the source tree or a
BUILD file lives here, and each one runs from a `tools/gate.sh` step (the tiers are the
gate's: `hard` must pass, `ratchet` fails only on a new violation, `report` never fails).
Lanes also run the cheap ones from [`../orch/preflight.sh`](../orch/preflight.sh).

## The checks

| script | tier | what it refuses |
|---|---|---|
| `check.sh shell` | hard | a shellcheck finding in `tools/**/*.sh`, `ops/runner/*.sh`, `crates/*/lint/*.sh` |
| `check.sh no-std` | hard | a core crate that does not build for `x86_64-unknown-none` |
| `check.sh doctests` | hard | a failing doctest, in any crate |
| `check.sh deny` | hard | a licence, registry or crate outside `deny.toml` |
| `pycheck.py` | hard, ratchet | Python that does not compile or reads an undefined name (hard); an unused import (ratchet) |
| `workflows.py` | hard | a workflow that does not parse, or a job with no `timeout-minutes: 10` |
| `no_alloc.sh` | hard | `alloc` or `std` in any core crate's `src/`, not only `lib.rs` |
| `typebits.py` | hard | a card-type bit constant copied by hand instead of imported from `gx_compile::layout::types` |
| `review_cites.py` | hard | a comment or doc that cites a review document that is not in the tree (#573); a one-sided KNOWN list holds the sites an open slice still removes |
| `test_binaries.py` | hard | a `rust_test` in a BUILD or `.bzl` file other than `tools/build/tests.bzl`; a crate whose Cargo tests are not one binary (`autotests = false`, one `[[test]]` at `tests/main.rs`, whose `files!` list names every `tests/*.rs` in order); a `[[bench]]` |
| `bazel_test_data.py` | hard | a test source, or a data file it reads, that its Bazel target cannot see |
| [`../build/tests/census_data_test.py`](../build/tests/census_data_test.py) | hard | a test that reads the shared lowered table and is not named in its crate's `gx_tests(census_data = [...])` |
| `version_literals.py` | hard (as `test_version_literals.py`, run by the `pytests` step) | a test that restates a version literal: `assert_eq!(<path>::VERSION, "<name>/<n>")` or `assert_eq!(<expr>.version, "<name>/<n>")`, and in any crate a test that writes out the text of a non-test `const *VERSION*` or `const *PIN*` string (#2741, #3292) |
| `ratchet.py` | ratchet | one more function over `clippy.toml`'s thresholds or `fn_limits.py`'s function-level limits (>80 lines, nesting >4, cognitive complexity >25), a new panic lint in core, an unused dependency; a new full `Body { .. }` literal with no `..Default::default()` (`struct_literals.py`); warns on `.rs` files over 750 lines (#3876) |
| `test_times.py` | hard on the pull request, report in the merge group | a test that timed out, or took over 60% of its Bazel timeout, less the time the machine kept it waiting for a processor (`tools/build/own_time.py`, #6697) |
| `mutants_report.py` | report | summarises a `cargo-mutants` run for `report.sh` |
| `report.sh` | report | line coverage of one of 12 fixed groups of crates (by hand: the `report` workflow leaves coverage to `pins.yml`), diff mutants (two sequential 6-mutant shards in `report.yml`, merged by `mutants_report.py --merge`), advisories and the three checkers (`checkers-build` with `CARGO_INCREMENTAL=0` and `RUST_MIN_STACK=33554432`, then `gx-template --relations`, `offers`, `gx-bench --cmdr-table check`; one summary line each, a `NEW` line for a finding the last run's artifact lacked, a counted `SKIP` without card data; #4377, #4458): findings never fail; coverage fails on timeout, error or 0 lines measured, mutants when under 25% of a shard was tested, and checkers on a missing binary or 0 steps ran (#6579) |
| `headroom.py` | report | lists the `.rs` files within 50 lines of the 750-line warning, and those over it (`--cap`, `--margin`, `--json`); also `report.sh headroom` |
| `hotspots.py` | report | the `.rs` files that 40+ merged pull requests touched or that had 3+ conflicting main merges in 14 days (split or restructure; registry-like files need a structural fix), and a watch list at 20 or 2 (`--fetch`, `--json`; owner decision 2026-12-19, D-SIZE-1219); also `report.sh hotspots` |
| `defects.py` | report | monthly: the defect rate (reverts, pull requests named as breaking main, fixes naming one within 72 hours) of the last 30 days' merged pull requests by production lines; `BACK-TO-750` when those over 750 are bad at twice the base rate or more (`--days`, `--json`; owner decision 2026-12-19, D-SIZE-1219); also `report.sh defects` and the monthly `defects` workflow |
| `diffbudget.py` | report | counts net-new logic lines against `--base` after git moved-code detection (`--color-moved=zebra`, `-M -C`), excluding deletions, tests, `#[cfg(test)]`, `scenarios/`, `docs/` and generated pins (#3876) |
| `expect_guard.py` | hard (pull request) | a pull request that removes or replaces an `[expect]` fact of an existing scenario fails unless its body has `Expectation changed: <rule id> <why>` (#6213) |
| `clones.py` | hard | token-level clone detector over added non-test Rust code against `--base`; fails on a new clone of 50+ normalized tokens, naming the original to extend (#3876) |
| `engine_headroom.py` | report | free opcodes, listened kinds, internal kinds and count bits, with additions and weeks left from the git history (`--report`, `--days`); warns at 48, 16, 32 and 4 free; the `engine-headroom` gate step |
| `ir_match_census.py` | report | per IR enum (`Effect`, `Cond`, `Keyword`, `Prop`): the files and functions in `crates/*/src` that match it, split exhaustive and wildcard (`--per-fn`, `--json`, `--write` for `docs/hld/spec/ir-match-census.json`, the "before" of #2740; not held fresh); tested by `test_ir_match_census.py`, run by the `pytests` step |
| `fixtures.sh` | hard | proves each check above can fail, over `fixtures/` |
| `tools.sh` | — | fetches the pinned shellcheck, cargo-deny and cargo-machete |

Baselines live in `baseline/`, keyed by crate, file and item. A ratchet baseline only
shrinks: fix new violations in the code, never add a line, and delete a line the code no
longer has (`stale, remove me`).

## bazel_test_data.py: the listing a Cargo run cannot see

`gx_tests` ([`../build/tests.bzl`](../build/tests.bzl)) declares one `rust_test` per
`crates/*/tests/*.rs` and builds that target's `srcs` from three things only:

```
[src] + glob(["tests/<name>/**/*.rs"]) + extra_srcs.get(name, [])
```

Cargo sees the whole crate, so a test can pass locally and be red only in CI's Bazel
shard. Both shapes shipped on 12-04:

- `crates/gx-policy/tests/hbot_strength.rs` read a helper through
  `#[path = "hbot/harness.rs"]` and had no `extra_srcs` entry, so its target could not
  compile it (`couldn't read crates/gx-policy/tests/hbot/harness.rs`, #1969).
- `crates/gx-scenario/tests/core_link_mutants.rs` called `ledger::root()` and had no
  `data` entry, so the ledger's repo root was not in the sandbox (#2011).

`bazel_test_data.py` reads the crate's `BUILD.bazel` and `tests/*.rs` and fails on:

- a `#[path = "X"]` whose resolved file is neither under the test's own directory
  (`tests/<name>/`, which the per-test glob already names) nor in `extra_srcs[name]`;
- `ledger::root`, `ledger::inputs` or a `scenarios/<cr>/<name>.scn` path without the
  test named in `data`;
- an open of the pinned oracle-grammar release (`ogram::default_dir`,
  `ogram::Release::open`, the `.cards/oracle-grammar` directory) without the test in
  `card_data`, or a read of the shared lowered table (`lower::cached`,
  `lower::verdicts`, `Index::open`) without it in `census_data`;
- a module file (`mod x;`, `#[path = "X"]`) that a listed source of a target declares and that
  target's `srcs` do not hold: the `rust_*` rules and each `gx_tests` file (#6694). It reads text,
  and a rule's `srcs` it cannot follow are not checked.

The last two exempt a test that handles an absent release: every skip path prints
`ogram::ABSENT` and returns, which is the release's documented contract, so such a test
also skips in the sandbox instead of failing. The tests on main that take that path and
are therefore not listed in `card_data` are `gx-bench`'s `real_case` and `real_class`,
`gx-compile`'s `chosen_value`, and `gx-front`'s `case_layout`, `chosen_value`,
`class_layout` and `locate`: each was added after the listing and is unlisted today, so
it reports nothing in CI. Listing one is a one-line `card_data` entry.

The BUILD file is read by a small tolerant parser (`gx_tests`' literals are lists,
dicts, strings, `glob(...)` and the names of top-level assignments). A `gx_tests` value it cannot
follow reads as unlisted, so the check fails closed.

```sh
python3 tools/static/bazel_test_data.py            # the tree
python3 tools/static/bazel_test_data.py --root D   # a fixture tree
python3 tools/static/test_bazel_test_data.py       # its unit tests
```

Each miss prints as a copy-pasteable fix:

```
crates/gx-policy/tests/hbot_strength.rs: missing extra_srcs["hbot_strength"] = ["tests/hbot/harness.rs"] in crates/gx-policy/BUILD.bazel (tests/hbot/harness.rs is not in the test's srcs)
```

## census_data_test.py: the same listing, on every pull request

[`../build/tests/census_data_test.py`](../build/tests/census_data_test.py) reads every
crate's `gx_tests(census_data = [...])` and `tests/**/*.rs`. A test that reads the lowered
table through the cache (`lower::cached(`, `lower::cached_with_verdicts(`,
`lower::verdicts(`, `Index::open(`, `real::load(`, `Pool::load()` and their callers) must be
named in `census_data`, or Bazel hands it neither the shared census nor
`GX_CENSUS_RUNFILE` and it can only skip.

It is a Bazel test too (`//tools/build:census_data_test`), and that was not enough: a
target runs only when the diff affects it, so #2016 (a new
`crates/gx-front/tests/copy_of.rs`) and the pull requests before it merged with the listing
missing, and a `tools/` pull request found it. The `census-data` step of the gate's `static`
group and [`../orch/preflight.sh`](../orch/preflight.sh) run it on every pull request, and it
takes under a second.

```sh
python3 tools/build/tests/census_data_test.py            # the tree
python3 tools/build/tests/census_data_test.py --root D   # a fixture tree
```

`fixtures.sh` proves it can fail over
[`fixtures/census-unlisted/`](fixtures/census-unlisted): a crate whose test calls
`lower::verdicts(` and whose BUILD lists no `census_data`.
