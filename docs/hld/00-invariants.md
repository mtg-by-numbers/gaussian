# Invariants

Fourteen rules every change keeps, each with the gate step or test that fails when it is
broken; an amber number means the check covers only part of the rule. The
[decisions](00-decisions.md) say how each is met.

<!-- tiles -->
1. **Core does not allocate after setup.**
    The core crates are `no_std` without `alloc`; any other allocation is a signed-off scope.

    Enforced by: gate steps `no-alloc`, `no-std`; the checking allocator in every test ([`unscoped`](../../crates/gx-alloc/tests/unscoped.rs)).

2. **Bookkeep, do not search.**
    A fact asked again and again is kept by the fold that changes it; no decision rescans the board.

    Enforced in part: [`incremental_oracle`](../../crates/gx-view/tests/incremental_oracle.rs) (no work when nothing changed); `bench-regress`. No check finds a rescan.

3. **Every write is an event.**
    Only `emit` writes the store, and each fold writes only its kind's write-set.

    Enforced by: [`write_sets`](../../crates/gx-state/tests/write_sets.rs); [`replay`](../../crates/gx-bench/tests/replay.rs) (start plus log rebuilds the store byte for byte).

4. **Deterministic.**
    Same seed and answers, same bytes: no hash maps, no wall clock; random results are events.

    Enforced by: `clippy`, with the bans in [`clippy.toml`](../../clippy.toml); [`stream_hash`](../../crates/gx-bench/tests/stream_hash.rs) pins long seeded games.

5. **Undo is exact, byte for byte.**
    Rolling back to an undo mark gives the store it had at the mark.

    Enforced by: [`rollback_catalogue`](../../crates/gx-view/tests/rollback_catalogue.rs), every event kind; [`undo_rollback`](../../crates/gx-state/tests/undo_rollback.rs).

6. **The state is one fixed-size, pointer-free buffer.**
    The store is `Copy` and sized at build; a fork is a block copy; the blob is its canonical export.

    Enforced by: [`layout_records`](../../crates/gx-state/tests/layout_records.rs), [`layout_store`](../../crates/gx-state/tests/layout_store.rs), [`fork_live`](../../crates/gx-bench/tests/fork_live.rs), [`codec`](../../crates/gx-blob/tests/codec.rs); `layout-check`.

7. **No panics, no unsafe, no unchecked indexing in core.**
    Core code returns errors and stalls; it never aborts the process.

    Enforced in part: `forbid(unsafe_code)`; the `ratchet` step fails a new panic lint in core, older ones wait in its baseline.

8. **Views are derived, incremental, and equal a rebuild.**
    `derived` refreshes only what changed and equals a rebuild from zero, after every event and rollback.

    Enforced by: [`incremental_oracle`](../../crates/gx-view/tests/incremental_oracle.rs), [`rollback_oracle`](../../crates/gx-view/tests/rollback_oracle.rs), at four and eight seats.

9. **Rules first, cited by id; a followed rule can fail.**
    Every CR id has one home; a rule follows only when a wrong engine fails its passing scenario.

    Enforced by: `spike-check`; the corpus tests [`mutation_shard_0` to `mutation_shard_7`](../../crates/gx-scenario/tests/corpus.rs) (each mutation's claims fail on its wrong engine, dealt into eight tests).

10. **A seat sees only what it may know.**
    Hidden cards leave a seat's view and every line sent to it.

    Enforced by: [`seat_view`](../../crates/gx-bench/tests/seat_view.rs) (redaction equals the seat view); [`session`](../../crates/gx-server/tests/session.rs).

11. **The server never trusts the client.**
    A client sends an option id the server listed; seat, tag and id are checked first.

    Enforced by: [`session`](../../crates/gx-server/tests/session.rs) (invalid answers change nothing); [`limits`](../../crates/gx-server/tests/limits.rs), [`web_bounds`](../../crates/gx-web/tests/web_bounds.rs).

12. **Capacity is declared; a full pool is a counted stall.**
    Every pool has a fixed size; running out is a counted capacity stall, never silent.

    Enforced by: [`stall_count`](../../crates/gx-core/tests/stall_count.rs); [`undo_rollback`](../../crates/gx-state/tests/undo_rollback.rs) (mark buffer overflow).

13. **Event kinds and the wire are append-only.**
    A new kind or message takes the next number; nothing is renumbered.

    Enforced by: [`event_catalogue`](../../crates/gx-state/tests/event_catalogue.rs) pins every kind's ordinal; [`wire_golden`](../../crates/gx-server/tests/wire_golden.rs) pins the wire's message kinds and their members against `tests/golden/wire.txt`.

14. **Published costs are measured and reproducible.**
    A published cost is an instruction count on the release build, tagged with its commit.

    Enforced by: `bench-pages`, `bench-regress`; `python3 tools/bench/run.py` re-makes gaussian's numbers; the reference-engine rows cannot be re-made from this repository (`reproducible: false`, `docs/bench/methods.md`).
