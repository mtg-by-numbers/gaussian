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

## Rules monitors

The fourteen rules above are about the engine's own construction. A rules monitor is about the
game: a statement the rules make of every position a game can reach, checked in plain code over
the store's fields. No monitor calls the routine it checks, and none needs a second engine.

The limit: a monitor is not independent of the engine's views. The monitors read the engine's own
`chars` (types, toughness, keywords, the copied face), `counters_in`, the replacement index's
`cant_lose` mask, `attached_to` and `is_emblem`. A mistake in one of those, a layer bug above all,
fools the engine and the monitor alike: both read the same wrong toughness and agree. A monitor
catches the engine acting wrongly on values it computed, not computing them wrongly. That is why
a second tier exists that compares positions instead of reading one (the checks that need a copy,
[below](#position-copy-checks); the observation check `R-OBS-1`, which compares what a seat is shown with the store), and
why the scenarios with their expectations stay the test of the layers.

One hook runs them: `gx_core::control::monitor`, called at the end of every `control::step` and
`control::apply`. It does nothing unless the calling thread is armed
(`gx_state::mutant::monitor::arm`), and without debug assertions the call is compiled out, exactly
as the engine points of `gx_state::mutant` are; the code remains (`control::monitor` is an ordinary
public module, and `position` can be called directly), and the whole-game tools still take the
findings table, always empty, once a decision. A release build of `step` and `apply` is
instruction for instruction what it was. An armed thread keeps, for each monitor, the first check
that saw it broken and how many did; the number of that check with the game's seed is a replayable
address.

<!-- main-table -->
| Id | What must hold | When it is checked |
|---|---|---|
| `R-OFF-1` | an answer taken from a posed list is applied without an engine error | after every `apply` |
| `R-OFF-3` | a decision whose answers cannot differ is not posed (CR 608.2d); report only | every posed decision |
| `R-OFF-4` | a posed list is not empty and repeats no answer | every posed decision |
| `R-ZON-1` | every live object is in exactly one zone list, and each list entry is live in that zone (CR 400.1); each seat keeps its number of cards | every check |
| `R-SBA-1` | no state-based condition holds (CR 704.5a, 704.5b, 704.5c, 704.5d, 704.5f, 704.5g, 704.5i, 704.5q, 704.6c, and of 704.5m the half "an Aura attached to nothing": whether its host is a legal one is not checked) | a priority decision. The clauses over permanents (704.5f, g, i, m, q) need `chars` fresh; when it is stale they are not made and `R-MON-1` counts the check. The loss clauses (704.5a to c, 704.6c) are made at every priority decision: with the replacement index fresh, its can't-lose seats are excused; with it stale (the engine reads it only for a loss it saw), a loss that holds is a finding unless some object could drop a loss, and then `R-MON-2` counts it. The token clause (704.5d) reads the store alone |
| `R-SBA-2` | a seat that left owns nothing, controls nothing and is asked nothing (CR 800.4a) | every posed decision |
| `R-MAN-2` | a pool holds no mana from an earlier step but mana an effect keeps (CR 500.5) | the first check of a step |
| `R-TRG-1` | two waiting triggers are not the same in every field (CR 603.2c); report only | every check |
| `R-TRG-2` | no trigger waits (CR 603.3b) | a priority decision |
| `R-CAP-1` | no capacity stall | after every `step` and `apply` |
| `R-CAP-1a` | the call approximated no mana answer (a declared, counted limit of the payment search; the detail is how many this call added, not the `Env`'s total); report only | after every `step` and `apply` |
| `R-DOM-1` | stored values are in their domain: seats in range, no wrapped count, no timestamp from the future, attachments name a live host that lists them back | every check (a host that is gone: a priority decision) |
| `R-CMB-1` | what is attacking or blocking is a creature on its side of the combat (CR 506.4) | a priority decision with `chars` fresh (else `R-MON-1`) |
| `R-MON-1` | a priority check could read fresh `chars`; report only | a priority decision |
| `R-MON-2` | a loss that holds could be decided: the replacement index was fresh, or nothing could drop a loss; report only | a priority decision |

`R-OFF-3`, `R-TRG-1`, `R-CAP-1a`, `R-MON-1` and `R-MON-2` only report; a report id never shares
its number with a blocking one, so a report cannot hide a blocking clause of the same run.
`R-MON-1` and `R-MON-2` are the monitors' own blind checks, counted so that "nothing found" is
never read as "everything checked". The partner contract keeps some one-option decisions, and two
waiting triggers can be equal by rule (an ability made to trigger again, CR 603.2d; one blocker
of two attackers), which the waiting rows alone cannot tell from a doubled trigger. An armed
thread keeps the first clause of each id, so a second clause of an id broken in the same run is
counted and not named. `R-CAP-1`'s detail word names the capacity that ran out.

The monitors run over every scenario and every wrong engine with `gx-ledger --monitors`
([16-scenarios](16-scenarios.md), "Rules monitors"), and over whole games in the debug builds of
`offers` and `audit` (`gx-bench`), which print one `MONITOR` line per clause with the seed and
decision that first showed it. An error of the played game is the tool's error whether or not a
monitor noted it.

Every blocking clause is shown able to fire, in one of two tests. The `monitors` test of
`gx-scenario` holds 23 registered wrong engines, each with a scenario: through the hook, the
clause must see the wrong engine, and the real engine must pass the same scenario and break
nothing. No registered wrong engine reaches the other clauses on a scenario without real cards
(`R-ZON-1` clauses 1 to 4, the loyalty clause of `R-SBA-1`, `R-DOM-1` clauses 1 to 5, the blocker
clause of `R-CMB-1`, the repeated answer of `R-OFF-4`): most would need a corrupted zone list or
stored field, and the engine points change decisions, not storage. `gx-core`'s `monitor_clauses`
test shows those on a position the real engine made, broken by one store write that no event
carried, and checks that the unbroken position breaks nothing. It is a weaker proof than a wrong
engine: it shows the clause can fire, not that some engine mistake leads to it.

## Position-copy checks

A monitor reads the one position the game is in. A position-copy check copies the store and
`derived` at a decision and compares what the copy does with what the engine said: it has a second
description of the position where a monitor has none, and it sees answers the played game never
gave. The checks live in the whole-game tools and the scenario runner, never in a core crate, and
call the engine only as a caller does: `control::apply` to answer, `legal::enumerate` to list.
Each finding carries the seed (or the scenario), the decision and the answers below it: a
replayable address.

<!-- copy-table -->
| Id | What must hold | How a copy shows it |
|---|---|---|
| `R-OFF-1` | every answer of a posed list is applied without an engine error, whatever the decision asks: priority, a mana window, a target, a mode or X, a cost's objects, attackers, blockers, a damage split, a trigger order, a replacement choice, a mulligan, a pick list | each entry is applied to its own copy: `ERROR` (`STALL` for a capacity stall), `HALT` for a frame with no handler. `TAG`: the copy lists the decision (`legal::enumerate`) and reads it again; the tag must still be the one it was posed with, or an answer by that tag is refused |
| `R-OFF-5` | an answer makes progress: afterwards the store or the question differs | `NOOP`: the copy's store is byte-equal to the position's and the same question is posed, so a caller that picks by the position alone picks it forever |
| `R-ZON-2` | an answer the engine refuses writes nothing, and a listing writes nothing | an answer to another decision's tag (`STALE`) and one past the list's end (`RANGE`) must be refused over an unchanged store; an `ERROR` line names the facets the error left changed; `WRITE`: the store after the copy's listing is not the store before it |
| `R-CH-1` | the list a decision's `Scratch` holds is the list the store gives | `LIST`: the copy lists the decision again and the entries differ |

The whole-game form is `offers --answers` (`gx-bench`, `examples/offers/topics.rs`): every
decision of a seeded Commander game, a `--lists` table or a seeded board (`--boards`), and with
`--answers-depth D` the decisions `D` answers below it, within `--answers-nodes` decisions each
(`--no-search` runs it alone, without the tool's own search).
The scenario form is `gx-ledger --copies` ([16-scenarios](16-scenarios.md), "Position-copy
checks"): every decision a scenario run reaches, on the real engine and on every wrong engine.
A list longer than the cap (64 entries) is cut to that many spread evenly over it, and the
summary counts the decisions cut and the entries left out: a sample is never silent. A scenario's
tape holds the random results of its own line, so a scenario copy draws from a seeded generator;
an answer that ends at a frame the engine has not built is counted and not judged.

What these do not see: a legal answer that is missing from a list (`R-OFF-2`, the `UNDER`
direction of `offers --boards`), and an answer that is applied without error to the wrong effect
(a scenario's expectation, or the other engine). The search of `offers` that completes every
listed cast and activation (05 "no dead end") stays: an action that only fails several answers
deep is its finding, not an answer the engine cannot take.

The `copies` test of `gx-scenario` holds one registered wrong engine for each kind of finding and
each decision topic a wrong engine reaches on a scenario without real cards (`ERROR`, `STALL`,
`NOOP` and `LIST`, 14 rows): the copy must see it, and the real engine's copies of the same
scenario must show nothing. No engine point sits in `apply`'s own checks or makes a listing
write, so `STALE`, `RANGE`, `TAG` and `WRITE` have no wrong engine; `gx-bench`'s
`offers_complete` test shows the refusal's verdict alone, and holds the real engine's known
findings on two hand-made boards (a `NOOP` and a `TAG`, each with its issue), a list that only
shrinks.
