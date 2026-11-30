# AGENTS.md — gaussian

A rules-first Magic engine suite in Rust. The design docs in [`docs/`](docs/README.md)
are the spec: [`docs/hld/00-overview.md`](docs/hld/00-overview.md) (suite, crate
graph, module map), [`docs/hld/00-decisions.md`](docs/hld/00-decisions.md) (D1 to
D24; a decision beats any topic doc), [`docs/glossary.md`](docs/glossary.md) (the
only words to use). Code that disagrees with the docs is wrong, or the docs change
first.

Agent skills (orchestration, brief templates and worker contracts, invariants and
measurements) are indexed in [`docs/agents/README.md`](docs/agents/README.md).

## Before a PR

```sh
tools/gate.sh                                   # the gate: last line `gate: PASS` or `gate: FAIL <step>`
```

Run it before opening a PR. A PR merges only on a green gate: CI runs the same
script (`.github/workflows/gate.yml`, self-hosted runners, never on fork PRs).
It runs the spike checks, the generator tests, `bazelisk test //...`, clippy and
`cargo fmt --check`, and fetches the pinned bazelisk into `.bin/` if missing.

Add, check or remove a CI worker box with `ops/runner/worker.sh` ([`ops/runner/README.md`](ops/runner/README.md)).

It also runs the static checks in `tools/static/`; each step prints its tier:

- **hard** (must pass): `shell` (pinned shellcheck over `tools/**/*.sh` and
  `crates/*/lint/*.sh`), `python` (`py_compile` and undefined names in `tools/`),
  `no-alloc` (no `alloc` or `std` in any core `src/` file), `deny` (`deny.toml`:
  Apache-2.0-compatible licences, crates.io only, an explicit crate allowlist),
  `no-std` (core crates build for `x86_64-unknown-none`), `doctests` (every crate),
  `static-fixtures` (each hard and ratchet check fails its fixture),
  `bench-regress` (last: `tools/bench/regress.py` counts the gated bench rows under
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
- **report** (never fails, not in the gate): `tools/static/report.sh` (coverage per
  crate, cargo-mutants over the changed code, advisories), the `report` CI job.

A new third-party crate needs a `bans.allow` entry in `deny.toml`; a new workspace
crate does too.

## Run

```sh
.bin/bazelisk test //...                        # build and test everything (Bazel 9.3.2, rules_rust 0.75.0, Rust 1.98.0)
.bin/bazelisk build --config=clippy //...       # clippy with clippy.toml, -D warnings
.bin/bazelisk build --config=rustfmt //...      # rustfmt check
cargo test --workspace                          # same tests through Cargo
cargo clippy --workspace --all-targets -- -D warnings
python3 tools/spike/check.py                    # every CR id has one home; diagrams; pinned links
```

`tools/gate.sh` fetches bazelisk into `.bin/` (gitignored), pinned by version and checksum,
and installs `rust-toolchain.toml`'s Rust for the Cargo steps; it must equal MODULE.bazel's.
Generated code is never committed: `tools/gen/` turns `docs/hld/layouts/*.toml` and
`docs/hld/spec/*.toml` into the records and event tables of `gx-state`, `gx-prog` and
`gx-blob`, through `gx_gen` (`tools/gen/gen.bzl`) under Bazel and each crate's `build.rs`
under Cargo; sources `include!(env!("GX_GEN_LAYOUTS"))` (and `GX_GEN_EVENTS`).
Box-local Bazel settings (remote or disk cache, output root) go in `user.bazelrc`
(gitignored). Pipe long output to a file under `.spike/` and read its tail.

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
| scenarios and the CR ledger; search; evaluators | `gx-scenario`, `gx-search`, `gx-infer` |
| sessions; the browser client; reference-engine exporters and harness | `gx-server`, `gx-client`, `gx-oracle` |
| instruction-count benches; allocation sign-off and pools | `gx-bench`, `gx-alloc` |

Dependencies follow the crate graph; no cycles (D3). A dependency is added to the
crate's `Cargo.toml` and its `BUILD.bazel` together.

## Rules

- **Core crates** (`gx-state`, `gx-view`, `gx-core`, `gx-prog`) are `#![no_std]` and
  never link `alloc`; their smoke tests check it.
- **Allocation is signed off.** Every test binary installs `gx_alloc::install!()`.
  On an armed thread (`gx_alloc::check::arm()`), an allocation outside an
  `alloc_scope!(id)` fails the test; an id not in `alloc/signoffs.toml` fails to compile.
- **No nondeterminism:** no `HashMap`/`HashSet`, no wall clock, no ambient
  randomness (`clippy.toml`). `#![forbid(unsafe_code)]` everywhere but `gx-alloc`.
- **Third-party crates** only where a crate cannot exist without one; say why in its
  `Cargo.toml`. They reach Bazel through `crate_universe` (`@crates//:<name>`).
- **Copy nothing** from other engines, the CR or card text (docs/README.md rule 8).

## Protected paths (operator review; `.github/CODEOWNERS`)

- store layouts: `docs/hld/layouts/`, `crates/gx-state/src/store.rs`
- event kinds and facets: `crates/gx-state/src/event.rs`, `docs/glossary.md` catalogues
- IR enums: `crates/gx-ir/src/`
- `alloc/signoffs.toml`
- the gate (`.github/`, `tools/gate.sh`) and the bench (`crates/gx-bench/src/`,
  `docs/hld/spec/bench-baseline.json`, `tools/bench/regress.py`, `run.py`, `gate-rows.json`)

CODEOWNERS names `@mtg-by-numbers/maintainers`, a placeholder: the team must exist
in the GitHub organisation, with write access, before review is enforced.

## Signing

Agents sign commits and PRs with a self-generated id such as `gx-a7f3` (four hex
digits, kept for the session). Never a model or vendor name.
