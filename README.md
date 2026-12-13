# gaussian

**Docs site:** <https://mtg-by-numbers.github.io/gaussian/> · **[Quickstart](docs/quickstart.md)** ([HTML](https://mtg-by-numbers.github.io/gaussian/quickstart.html)) · **[Overview & modules](docs/hld/00-overview.md)** · **[Compliance](docs/compliance.md)** · **[Benchmarks](docs/bench/README.md)**

A rules-first Magic: The Gathering engine suite in Rust. Every rule of the Comprehensive Rules (pin `2026-11-06`, <!--num ledger.ids-->3,329<!--/num--> rule ids) has exactly one home module in the engine, every major architectural choice is written down before code ([`docs/hld/`](docs/hld/00-decisions.md)), and a rule counts as followed only when a passing scenario fails on a deliberately wrong mutant engine.

![gaussian suite architecture: build-time crates consume oracle-grammar into gx-prog; no_std zero-alloc core crates step games; signed-off edge crates handle replication, search, serving and proof, aligned beside specs, step loop, and gx-alloc.](docs/img/quickstart-architecture.svg)

> **Front end powered by [`oracle-grammar`](https://github.com/vishvananda/oracle-grammar):** `gaussian` does not hand-script card definitions or parse raw English inside the core. Every card enters through pinned, SHA-verified Apache-2.0 **face releases** from [`vishvananda/oracle-grammar`](https://github.com/vishvananda/oracle-grammar) (<!--num census.cards-->31,593<!--/num--> cards in census), which parses Oracle text into structured IR and refuses ambiguous cards rather than guessing; `gx-front` lowers `oracle-ir` into `gx-ir`, and `gx-compile` emits immutable `gx-prog` tables.

## Why gaussian's architecture is distinctive

- **`#![no_std]`, zero-alloc core (`gx-prog`, `gx-state`, `gx-view`, `gx-core`)**: Core crates never link `alloc` and carry `#![forbid(unsafe_code)]`. Edge crates may allocate only inside checked `alloc_scope!` scopes (`alloc/signoffs.toml`) backed by `gx-alloc`.
- **Pointer-free `Copy` store + incremental `derived`**: A four-seat game `store` fits within a const-asserted `128 KB` buffer mutated through a single `emit` door with undo marks, paired with dirty-bit-invalidated `derived` views (`gx-view`) and throwaway `Scratch` (`n2`/`n4`/`n8` layouts).
- **Spec-first TOML byte layouts & codegen**: Memory layouts (`docs/hld/layouts/*.toml`) and events (`docs/hld/spec/events.toml`) generate Rust types and offsets for Cargo and Bazel (`tools/gen/`) as well as SVG byte diagrams (`tools/spike/layout.py`).
- **One home per CR rule id + mutant-proven compliance**: Every CR rule id maps to one module (`tools/spike/check.py`) and is verified by executable `.scn` scenarios killed by injected wrong-engine mutants (`gx-ledger`).
- **Deterministic execution & Callgrind `Ir` gating**: No nondeterministic hash maps, bit-exact seeded execution and training (`gx-train`), redacted canonical blobs (`gx-blob`), and CI instruction-count regression gates (`tools/bench/`).

## Repository and crate layout

The workspace holds 23 Rust crates separated by build time, zero-alloc core, and checked edge responsibilities ([full 23-crate map](docs/quickstart.md#repository-layout)).

| Layer / directory | Contents | Start here |
|---|---|---|
| Build-time (`crates/gx-{front,ir,compile}`) | Consumes [**`oracle-grammar`**](https://github.com/vishvananda/oracle-grammar) face releases (<!--num census.cards-->31,593<!--/num--> cards), typed IR, lowering & filters -> `gx-prog` | [Quickstart](docs/quickstart.md) |
| Core (`crates/gx-{prog,state,view,core}`) | Immutable ops, `Copy` store & journal, incremental `derive()`, `act()`, control stack, layers, SBA | [Overview](docs/hld/00-overview.md) |
| Edge (`crates/gx-{alloc,blob,log,encode,oracle,...}`) | Replication blobs, bot policies/search/SIMD/ML, server/CLI/web UI, scenarios & benches | [Invariants](docs/hld/00-invariants.md) |
| Specs & proofs (`docs/`, `scenarios/`, `runs/`) | Glossary, 31 decisions (`D1`–`D31`), 26 HLD/LLD topic specs, 69 rule-group docs, `.scn` corpus | [How docs work](docs/README.md) |
| Tooling (`tools/`, `ops/`, `alloc/`, `deploy/`) | TOML codegen (`tools/gen/`), site builder (`tools/site/`), Callgrind & static ratchets | [CONTRIBUTING.md](CONTRIBUTING.md) |

## Five-minute quickstart

Clean checkouts build and test core crates right away; card-data tests skip unless `.cards/oracle-grammar/` is linked (`GX_ORACLE_REQUIRE=1` makes a missing dataset fatal). See [Quickstart](docs/quickstart.md) and [CONTRIBUTING.md](CONTRIBUTING.md) for the full guide.

```sh
# 1. Optional: fetch pinned Python/Node/.bin/bazelisk and Oracle card data (Rust uses rust-toolchain.toml)
tools/toolchain.sh fetch
bash tools/cards/fetch.sh

# 2. Test core crates (fast, no_std) and compiled card lowering
cargo test -p gx-state
cargo test -p gx-core
GX_ORACLE_REQUIRE=1 cargo test -p gx-compile

# 3. Run a rule scenario via gx-ledger, check docs & site, and run local preflight
cargo run -q -p gx-scenario --bin gx-ledger -- --files scenarios/119/a-duel-starts-at-twenty.scn
python3 tools/spike/check.py
python3 tools/site/build.py --check
tools/orch/preflight.sh --no-fetch
```

## Status and navigation

- **Status:** Plays four-seat Commander games in active buildout ([Roadmap](docs/roadmap.md), [Analytics](docs/analytics.md), [Compliance](docs/compliance.md)).
- **Docs reading path:** [Quickstart](docs/quickstart.md) -> [Invariants](docs/hld/00-invariants.md) -> [Glossary](docs/glossary.md) -> [Decisions](docs/hld/00-decisions.md) -> [Overview](docs/hld/00-overview.md).
- **Work & contributions:** GitHub issues (epics from `docs/hld/`, stories from `docs/rules/`) and [CONTRIBUTING.md](CONTRIBUTING.md).

Magic: The Gathering is a trademark of Wizards of the Coast; this project is unofficial and not affiliated with it. Licence: [Apache-2.0](LICENSE).
