# Quickstart

`gaussian` is a rules-first Magic: The Gathering engine suite in Rust where every rule of the Comprehensive Rules (pin `2026-11-06`, <!--num ledger.ids-->3,329<!--/num--> ids) maps to exactly one module and counts as followed only when a passing scenario fails on a deliberately wrong engine. The runtime splits into a `no_std`, zero-allocation core operating on pointer-free `Copy` state and checked edge crates for replication, search, serving, and verification.

![gaussian suite architecture: build-time crates consume oracle-grammar into gx-prog; no_std zero-alloc core crates step games; signed-off edge crates handle replication, search, serving and proof, aligned beside specs, step loop, and gx-alloc.](img/quickstart-architecture.svg)

> **Front end powered by [`oracle-grammar`](https://github.com/vishvananda/oracle-grammar):** `gaussian` never hand-scripts card definitions or parses raw English inside the runtime. Every card enters through pinned, immutable, SHA-verified **face releases** from [`vishvananda/oracle-grammar`](https://github.com/vishvananda/oracle-grammar) (Apache-2.0), which parses Oracle text into structured `oracle-ir` and refuses ambiguous text rather than guessing; `gx-front` absorbs schema churn into `gx-ir`, and `gx-compile` emits immutable 8-byte `gx-prog` ops ([02](hld/02-ir-program-filters.md)).

## Repository layout

Top-level directories separate card compilation and core simulation (`crates/`) from specifications (`docs/`), executable rule proofs (`scenarios/`), and CI or analysis tooling (`tools/`). For the full directory map and sub-tool inventory, see [repo-map.md](agents/repo-map.md).

| Path | Holds | Details |
|---|---|---|
| `crates/` | 23 Rust workspace crates across build-time, core, and edge tiers | [Overview](hld/00-overview.md) |
| `docs/` | [Glossary](glossary.md), [lead decisions](hld/00-decisions.md), 26 HLD/LLD topic specs, 69 CR rule-group docs | [How docs work](README.md) |
| `scenarios/`, `runs/` | `.scn` rule-proof corpus (per CR section) and benchmark/bot run specs | [Scenarios](hld/16-scenarios.md) |
| `tools/`, `ops/`, `deploy/` | Byte-layout & codegen (`tools/gen/`), site builder, Callgrind benches, static gates, runners | [Benchmarks](bench/README.md) |
| `.cargo/`, `alloc/`, `.github/` | Cargo config/profiles, signed-off allocation scopes (`alloc/signoffs.toml`), CI workflows | [Landing & CI](hld/23-merge-queue.md) |

All 23 workspace crates follow a strict acyclic dependency graph ([`Cargo.toml`](../Cargo.toml), [decision D3](hld/00-decisions.md)). Core crates (`no_std`) never link `alloc`, `#![forbid(unsafe_code)]` applies across the workspace except `gx-alloc` and `gx-simd`'s isolated `x86` kernels, and edge crates allocate only inside checked `alloc_scope!` scopes.

<!-- main-table -->
| Tier | Crate | Target | Role | Doc |
|---|---|---|---|---|
| Build | `gx-front` | `std` | Lowers [**`oracle-grammar`**](https://github.com/vishvananda/oracle-grammar) face releases into typed IR | [02](hld/02-ir-program-filters.md) |
| Build | `gx-ir` | `std` | Typed card definition and ability intermediate representation | [02](hld/02-ir-program-filters.md) |
| Build | `gx-compile` | `std` | IR lowering, filter compilation, static program table emitter | [02](hld/02-ir-program-filters.md) |
| Core | `gx-prog` | `no_std` | Immutable 8-byte `op` words, card definitions, filters, formats | [02](hld/02-ir-program-filters.md) |
| Core | `gx-state` | `no_std` | `Copy` store (`n2`/`n4`/`n8`), event kinds, journal, PRNG, `Scratch` | [01](hld/01-store-identity-zones.md) |
| Core | `gx-view` | `no_std` | Incremental `derive()`, `chars`, CE, trigger & replacement indexes | [06](hld/06-layers.md) |
| Core | `gx-core` | `no_std` | Interpreter, `act()`, control stack, layers, replacement, SBA | [04](hld/04-control-stack.md) |
| Edge | `gx-alloc` | `std` | `alloc_scope!` sign-off enforcement and `jemalloc` memory pools | [14](hld/14-speed-alloc.md) |
| Edge | `gx-blob` | `std` | Canonical state blobs, schema evolution, seat redaction | [12](hld/12-state-blob.md) |
| Edge | `gx-log` | `std` | Event logs, deterministic replays, `gxchain64`, training rows | [03](hld/03-events-journal.md) |
| Edge | `gx-encode` | `std` | Numeric seat observation rows for policies and neural evaluators | [22](hld/22-encoders.md) |
| Edge | `gx-oracle` | `opt std` | Reference-engine exporters and cross-engine intent adapters | [12](hld/12-state-blob.md) |
| Edge | `gx-policy` | `std` | `Policy` trait, seeded draws, baseline bots (`hbot`), registry | [26](hld/26-policies.md) |
| Edge | `gx-search` | `std` | Rollout and tree search over engine forks with settled leaves | [27](hld/27-decision-api.md) |
| Edge | `gx-infer` | `std` | Native `mlp/1` evaluator used by policies and search | [22](hld/22-encoders.md) |
| Edge | `gx-simd` | `std` | Exact integer SIMD kernels with scalar reference twins | [14](hld/14-speed-alloc.md) |
| Edge | `gx-train` | `std` | Bit-reproducible native MLP trainer across thread counts | [22](hld/22-encoders.md) |
| Edge | `gx-server` | `std` | Seated game tables, hosted bots, wire protocol (`gx-server`) | [17](hld/17-wire-protocol.md) |
| Edge | `gx-client` | `std` | Terminal client (`gx-play`) and protocol client adapters | [17](hld/17-wire-protocol.md) |
| Edge | `gx-web` | `std` | HTTP and Server-Sent Events bridge for the browser client | [21](hld/21-web-client.md) |
| Edge | `gx-scenario` | `std` | Scenario DSL runner, CR ledger (`gx-ledger`), mutant killing | [16](hld/16-scenarios.md) |
| Edge | `gx-bench` | `std` | Deterministic Callgrind `Ir` benches, `play`, `offers` checker | [14](hld/14-speed-alloc.md) |
| Edge | `gx-run` | `std` | Paired match harness (`pair`), replay checks, mistake analysis | [26](hld/26-policies.md) |

## Architecture and dataflow

`gaussian` separates card compilation (done ahead of time at build or load) from transition execution so the runtime core handles only compact integers and bitsets. A game state consists of an immutable `Program`, a mutable `store`, incrementally maintained `derived` views, and a scratchpad `Scratch`.

```mermaid
flowchart TD
  PRG["gx-prog tables"]:::store --> CORE["gx-core step and act"]:::key
  ST["gx-state Copy store"]:::store -->|"Read facets"| VW["gx-view derive"]:::engine
  VW -->|"Read views"| CORE
  CORE -->|"Replace and emit"| ST
  CORE -->|"Pose decision"| EDGE["gx-policy / gx-search"]:::decision
  ST -->|"Canonical snapshot"| BLOB["gx-blob / gx-encode"]:::data
```

1. **Card compilation ([`oracle-grammar`](https://github.com/vishvananda/oracle-grammar) -> `gx-front` -> `gx-ir` -> `gx-compile` -> `gx-prog`)**: Upstream [**`oracle-grammar`**](https://github.com/vishvananda/oracle-grammar) parses Oracle text into pinned **face releases** (covering <!--num census.cards-->31,593<!--/num--> unique cards in the census); `gx-front` lowers accepted readings into typed `gx-ir`, and `gx-compile` emits fixed 8-byte `op` words, filters, and immutable card definitions (`gx-prog`).
2. **One transition (`step()` / `act()`)**: `gx-core` executes ability `op` sequences against frames on the `control stack`, runs `CR 614` replacement effects, and mutates state exclusively through `emit` in `gx-state`.
3. **Incremental refresh (`derive()`)**: Each `emit` call updates compact store facets and sets dirty bits instead of eagerly recomputing continuous effects (`CR 613`); `gx-view` recomputes only invalidated slices of `chars`, trigger indexes, and replacement indexes when read.
4. **Crossing the edge**: Forks clone `store` and `derived` directly without touching `Scratch`; `gx-blob` serializes redacted, order-canonical state snapshots for clients, replays (`gx-log`), search evaluators (`gx-encode` / `gx-infer`), and lockstep reference-engine comparisons (`gx-oracle`).

## Core patterns and invariants

Fourteen architectural invariants ([`00-invariants.md`](hld/00-invariants.md)) and thirty-one lead decisions ([`00-decisions.md`](hld/00-decisions.md)) govern every change in the repository.

| Pattern | Enforcing mechanism | Where to read |
|---|---|---|
| Zero-alloc `no_std` core | Core `#![no_std]` crates never link `alloc`; edge crates require `alloc_scope!` (`alloc/signoffs.toml`) | [I1](hld/00-invariants.md#i1), [I7](hld/00-invariants.md#i7), [14](hld/14-speed-alloc.md) |
| Pointer-free `Copy` store | 4-seat `store` stays `<= 128 KB` (const-asserted), pointer-free, mutated only via `emit` + undo marks | [I3](hld/00-invariants.md#i3), [I5](hld/00-invariants.md#i5), [I6](hld/00-invariants.md#i6), [01](hld/01-store-identity-zones.md) |
| Spec-first byte layouts | `docs/hld/layouts/*.toml` and `spec/events.toml` drive `tools/gen/` Rust codegen and SVG byte maps | [I6](hld/00-invariants.md#i6), [D1, D19](hld/00-decisions.md) |
| Mutant-proven rule coverage | Every CR id has one home module (`tools/spike/check.py`); `follows` requires a passing scenario killed by a mutant | [I9](hld/00-invariants.md#i9), [16](hld/16-scenarios.md) |
| Determinism & `Ir` ratchet | No nondeterministic maps; Callgrind `Ir` gating and static ratchets reject silent regressions | [I4](hld/00-invariants.md#i4), [I14](hld/00-invariants.md#i14), [Benchmarks](bench/README.md) |

- **Compile-time table-size layouts (`D30`)**: `gx-state` builds `n2` (two-seat, 320 slots), `n4` (four-seat Commander default, within 128 KB), and `n8` (eight-seat) in the same core library with zero runtime seat-count branches on hot paths.
- **Bit-exact training and canonical blobs**: `gx-train` guarantees reproducible weights regardless of worker thread count, while `gx-blob` canonicalizes object ordering and strips hidden information before shipping state across players or engines.

## Five-minute quickstart

Clean checkouts run unit tests on the core crates immediately without external downloads; card-data tests skip cleanly unless `.cards/oracle-grammar/` is linked (`GX_ORACLE_REQUIRE=1` turns a missing release into a hard error). See [`CONTRIBUTING.md`](../CONTRIBUTING.md) for full prerequisites and PR workflow details.

### 1. Fetch pinned tools and card data

```sh
# Install pinned Python, Node, and .bin/bazelisk (Rust comes from rust-toolchain.toml)
tools/toolchain.sh fetch

# Optional: fetch and link Oracle data under .cards/oracle-grammar/
bash tools/cards/fetch.sh
```

### 2. Test core and compile crates

```sh
# Core store, layouts, facets, events, and journal (no_std)
cargo test -p gx-state

# Engine interpreter, layers, replacement, triggers, SBA, and legal actions
cargo test -p gx-core

# Require linked Oracle data and test lowering across card definitions
GX_ORACLE_REQUIRE=1 cargo test -p gx-compile
```

If `.bin/bazelisk` is installed via `tools/toolchain.sh fetch`, you can also verify hermetic Bazel targets (`//crates/gx-state:...`, `//crates/gx-core:...`).

### 3. Run scenarios and inspect the CR ledger

```sh
# Run one rule-proof scenario through gx-ledger
cargo run -q -p gx-scenario --bin gx-ledger -- \
  --files scenarios/119/a-duel-starts-at-twenty.scn

# Run the entire scenario corpus without mutation checks
cargo run -p gx-scenario --bin gx-ledger -- --run-only
```

### 4. Run repo checks and preview the docs site

```sh
# Verify CR rule homing (3,329 ids), anchors, and doc formatting
python3 tools/spike/check.py

# Check site build, folds, nav lengths, and published numbers
python3 tools/site/build.py --check

# Build preview HTML under .spike/site/ (skipping live wave API calls)
WAVES_FILE=/dev/null python3 tools/site/build.py .spike/site

# Run fast local preflight checks over working-tree changes
tools/orch/preflight.sh --no-fetch
```

## Where to read next

Follow this sequence to go from high-level guarantees down to bytes and benchmarks:

| Step | Page | Why read it |
|---|---|---|
| 1 | [Invariants](hld/00-invariants.md) | The 14 invariants (`I1`–`I14`) every commit preserves and what enforces each |
| 2 | [Lead decisions](hld/00-decisions.md) & [Glossary](glossary.md) | Canonical vocabulary and architectural decisions (`D1`–`D31`) that win over topic docs |
| 3 | [Overview and modules](hld/00-overview.md) | Full 109-row module map, `act`/`emit`/`derive` loop, and store memory map |
| 4 | [Speed and allocation](hld/14-speed-alloc.md) & [Scenarios](hld/16-scenarios.md) | Hot-region layout, `Scratch`, `alloc_scope!`, and scenario/mutant proving |
| 5 | [Compliance](compliance.md), [Roadmap](roadmap.md), & [Benchmarks](bench/README.md) | Live CR rule coverage, active buildout milestones, and Callgrind `Ir` numbers |
