---
name: invariants
description: The design invariants gaussian holds (determinism, no allocation while armed, all mutation through events, append-only event kinds, protected layouts and which changes to them are pre-approved, hidden information, no card or rule text, docs rules, published numbers), what enforces each, and the command that checks it. Use before changing engine code, layouts, specs, the gate or a docs page, and when reviewing such a change.
---

# Invariants

Each invariant below is enforced by something that fails, not by memory. Where only review enforces it, the reviewer checks it by the command given. `docs/hld/00-decisions.md` (the D-rows) is the source; this page indexes it.

![Every change meets the gate and the bench gate; a change to a protected path is either additive and goes on the wave-end list, or waits for the owner.](../../img/skill-invariants.svg)

<!-- main-table -->
<details>
<summary>Full numbers: invariants table, 18 rows</summary>

| Invariant | Enforced by | Check |
|---|---|---|
| **Determinism:** no hash maps or sets, no wall clock, no ambient randomness, no sleep in engine code; randomness only from a chance source | `clippy.toml` disallowed types and methods; the `lint-fixture` gate step proves the ban holds | `cargo clippy --workspace --all-targets -- -D warnings`; `crates/gx-alloc/lint/check.sh` |
| **No allocation while armed:** an allocation on an armed thread outside a signed-off scope fails the test; every test binary installs the checking allocator | `gx-alloc`; scope ids only from `alloc/signoffs.toml` (unknown id: compile error); `install-check` and `no-alloc` gate steps | `cargo test -q -p gx-alloc --test tests install::`; `tools/static/no_alloc.sh` |
| **Core crates are `no_std`, no `alloc`, no `unsafe`, panic-free** | the `no-std` step builds them for a target without std; ratchet panic lints in core library code | `tools/static/check.sh no-std`; `python3 tools/static/ratchet.py` |
| **All mutation goes through events** (`emit`, or `act` for anything a replacement or trigger may see); D4 | review; the incremental-view oracle tests; replay and stream-hash tests (a write outside events changes the store without a row) | `cargo test -p gx-bench --test tests stream_hash::`; `cargo test -p gx-view` |
| **Event kinds are append-only;** ordinals come from `docs/hld/spec/events.toml`, ordinary kinds stay below the reserved range; a journal-only kind goes to 128+ (D5, D24) | the generator refuses a kind in the reserved range; spec checks; stream-hash pins; CODEOWNERS on the event code and glossary catalogue | `python3 tools/spike/check.py`; `python3 -m unittest tools/gen/test_gen.py` |
| **Layouts come only from `docs/hld/layouts/*.toml`** through `tools/gen/`; never hand-written offsets | `layout-check` gate step; generated code is never committed; CODEOWNERS on layouts and `store.rs` | `python3 tools/spike/layout.py --check` |
| **Protected paths change only with the owner,** who sets the label `owner-ok`. One class passes without it: appending an IR variant at the end of an enum in `crates/gx-ir/src/`. Spending reserve bytes a layout already has and appending an event kind are approved in kind, but they touch protected files, so the pull request still needs the label. Additive changes are listed at each wave end. | the `owner-ok` step (`tools/ci/owner_ok.py`); `.github/CODEOWNERS`; the wave-end list | `python3 tools/ci/owner_ok.py --list` |
| **The bench gate:** a gated row over its tolerance fails; the baseline, tolerance, row list and mode change only with the owner | `bench-regress` gate step; the baseline is a protected path | `python3 tools/bench/regress.py` ([measurements](../measurements/SKILL.md)) |
| **Hidden information:** a seat sees only what it may know; anything sent to a seat goes through the seat view or a redacted seat blob | seat-view tests; review of every client-facing path | `cargo test -p gx-bench --test tests seat_view::`; `cargo test -p gx-blob` |
| **No card text, card names or rule text in the repo;** cite rule ids only; scenarios use invented names; card data is fetched, gitignored, never committed | review (docs rule 8); `.gitignore` keeps `.cards/` out | `tools/cards/fetch.sh` (links data locally); `git status --short` shows no `.cards` |
| **Scope:** nothing outside the engine suite is mentioned; no model, vendor, person or machine names | no CI check (the gitignored word list never reached CI, so `check.py` no longer reads it); keep the local `.spike/scope-words.txt` (never print it) | `grep -n -iFf .spike/scope-words.txt FILES` prints nothing |
| **Listeners bind loopback by default;** a listener off loopback is the owner's call: the reports name its open blockers | review; server defaults | `grep -rn "off loopback" docs/reports/` |
| **Ratchets only shrink** (file length only warns, over 750 lines): function complexity and length, argument count, panic lints, unused dependencies, open tables | `ratchet.py` and `walls.py` against their baselines; never add a line, delete a stale one | `python3 tools/static/ratchet.py`; `python3 tools/site/walls.py --check` |
| **Third-party crates only where unavoidable,** licence-compatible, from the registry | `deny.toml` allowlist (`deny` gate step) | `tools/static/check.sh deny` |
| **Docs are the spec;** a decision row beats a topic doc; code that disagrees is wrong or the doc changes first | review; `check.py` (every rule id has one home, diagrams, pinned links) | `python3 tools/spike/check.py` |
| **Published numbers** come from the optimised release build, tagged by commit; generated pages match their data | `bench-pages`, `analytics`, `roadmap` gate steps | `python3 tools/bench/page.py --check` |
| **Docs pages lead with something to look at;** long tables folded; screenshot before landing | `walls.py --check` in `check.py`; review of the screenshot | [docs-pages](../docs-pages/SKILL.md) |
| **Signing:** commits and pull requests carry an agent id, never a model or vendor name | review | the PR body's last line |

</details>

The gate, as CI runs it: `tools/gate.sh --group static|lint|test|bench` (no argument: the pull request set; last line `gate: PASS`, `gate: FAIL <step>`, `gate: SKIP <reason>` or `gate: TIMEOUT <what>`). Read its step lists in the script itself; it is the source. What runs on a pull request and on a schedule: AGENTS.md, "CI and the gate".

## Additive or sign-off?

| Change | Class |
|---|---|
| a new event kind appended after the last ordinal, below the reserved range | additive: needs the label `owner-ok`, list at wave end |
| a field placed in reserve bytes a record already has | additive: needs the label `owner-ok`, list at wave end |
| a new variant at the end of an IR enum | additive: land, list at wave end |
| a record grows, a field moves, an ordinal changes, a reserve is redrawn | owner sign-off before merge |
| the gate, the bench code or baseline, `alloc/signoffs.toml`, CODEOWNERS | owner sign-off before merge |

When unsure, it is not additive: ask ([orchestrate-tick](../orchestrate-tick/SKILL.md), "What is the owner's to decide").
