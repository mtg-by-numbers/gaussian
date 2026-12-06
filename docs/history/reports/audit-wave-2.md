# Wave audit: wave 2

| Field | Value |
|---|---|
| Kind | wave audit |
| Target | main at [`805e1147`](https://github.com/mtg-by-numbers/gaussian/commit/805e1147), PRs #200 to #212 |
| Filed | 2026-11-29 07:19 UTC |
| Verdict | **NOT READY** |

**Verdict: NOT READY.** One blocker: gx-state has no door for the control stack (F1). Everything else is fix-soon or lower.

The gate passes on this commit (`gate: PASS`, 92 s, 35 of 35 Bazel tests). Probe tests back the findings (`probe.rs`, `log.rs`, `prog.rs`, not committed); nothing in the worktree was changed.

Paths below are relative to the repository root.

## Findings

| id | severity | file:line | finding | evidence or failing input | suggested fix |
|---|---|---|---|---|---|
| F1 | blocker | `crates/gx-state/src/event/emit.rs:73-108`, `:1005-1046`, `:1252-1325`, `:1147` | gx-core cannot build the control stack on today's `emit`. `Regions` has no `frames` field. `FOLDED` has none of `FramePush`, `FramePop`, `FrameSet`, `SetDecision`, `ChoiceMade`, `PriorityTo`, `TurnBegin`, `StepBegin`, `StepEnd`, `PushAbility`, `PopStack`; each returns `Unsupported`. `Restore` refuses `region::CONTROL`. Rollback restores only the 16-byte control header, so frame bytes written above the mark stay. | Probe `p06`: open a mark, write 16 bytes into `g.frames`, set `control.used = 16`, roll back. Result: `control restored true, store byte-equal false`. This breaks 03's invariant "rollback gives a byte-identical store". | Land one gx-state PR before the wave: `frames` in `Regions`; folds for the control and turn kinds; rollback zeroes `frames[mark.used..used]`; decide whether caller marks (`Undo`) journal frame writes (see F2). Folds are private to one 1,372-line file, so parallel agents will collide there; split folds per event group first. |
| F2 | fix-soon | `docs/hld/04-control-stack.md` (Decisions, "Writes to frames"); `emit.rs:1323` | `Undo` mode cannot undo a whole transition as 03 says ("search undoes a transition in place"). Frame events save no prior bytes, on the grounds that nothing below the marking frame is written. A caller mark has no marking frame: a transition writes and pops frames below `top` (the pass counter, a popped `Priority`). | By reading; no frame fold exists to run. `unconfirmed` by test. | Under caller marks, journal frame writes as `region::CONTROL` records and make `Restore` accept them. |
| F3 | fix-soon | `docs/hld/04-control-stack.md:148` vs `crates/gx-state/src/store.rs` (`control`, `frames`) and 01's ledger row "control 16 B + 6 B x S" | 04 puts a 40-byte turn plan between the control header and the frame bytes. The store has no such region, and the ledger does not count it. `AddTurn`, `AddStep` and `SkipNext` write `TURN_PLAN` with no bytes to write. | `grep -n -i "turn plan" docs/hld/01-store-identity-zones.md crates/gx-state/src/*.rs` returns nothing. | Give it a ledger row (40 B of the 1,984 free) or state that it lives in the `Game` frame. |
| F4 | fix-soon | `crates/gx-log/src/replay.rs` (`apply`, `Draw` arm); `crates/gx-state/src/zone.rs:630` | Replay panics on a logged `Draw` whose seat nibble is not below N. `Event::new` sets seat 15 by default. `Parts::draw` and the public `Store::draw` index `seats[seat]` unchecked. | Probe `l01`: `Record::new(St::EMPTY)`, `record(&Event::new(EventKind::Draw, 0))`, `replay`. Result: panic "index out of bounds: the len is 4 but the index is 15" at `zone.rs:630`. | Check the seat in `Parts::draw` and return an error; replay returns `BadRow`. |
| F5 | fix-soon | `crates/gx-log/src/replay.rs` (`apply`) | Replay does not go through `emit`, so it cannot replay what `emit` records. It skips the tallies, ignores `Draw`'s object, and refuses `Create`, `Shuffle`, `Tap` and every other kind. The module comment says "until `emit` lands"; `emit` landed in #212. | Probe `l02`: emit one `Draw`, record it, `verify` gives `Err(Store)` (the `DRAWS` tally differs). A `Create` row gives `Unsupported { index: 0, kind: 0 }`. | Rebuild `replay` on `emit::<Full, _, _>` with a `Tape` source and the shuffle order from the tape. |
| F6 | fix-soon | `crates/gx-log/src/log.rs` (end of file) | `FullRing` does not implement `gx_state::journal::FullLog`; the impl is commented out ("enable when FullLog lands"). `emit::<Full, FullRing, _>` does not compile, so `Full` plus rollback is tested only against a 64-row test double (`crates/gx-state/tests/emit_folds.rs:416`). | Read the file; `grep -n "impl .*FullLog" crates/gx-log/src` finds only the comment. | Uncomment the impl and add one test that emits, rolls back and compares the chain hash. |
| F7 | fix-soon | `emit.rs:1335-1372` (`rollback`), `:854-925` (`fold_shuffle`) | Keep records (CR 733.1) do not keep a random result. (a) A kept `Shuffle` from `Tape` or `Search` needs its order in `payload`, which is `Scratch` and does not survive a decision (D2); rollback fails after restoring bytes. (b) A kept `Shuffle` from `Rng` is redrawn from the restored generator, so an un-kept `Chance` before it changes the order. | Probe `p04`: rollback returns `Err(BadOperand(Shuffle))` and the library is back in pre-mark order. Probe `p05`: kept order `[1,7,0,3,4,6,5,2]`, after rollback `[6,0,2,3,4,7,1,5]`, rollback returned `Ok(1)`. | Store a kept shuffle's order in the keep record (or the tape) and re-emit kept random rows as recorded results, not live draws. |
| F8 | fix-soon | `emit.rs:1280-1289` (`Restore`, `region::HEADER`) | Rollback sets no dirty bit for header-region facets. After a view has consumed the bits, a rolled-back `SeatLeaves` leaves the seat clean; only the generation rises. gx-view's pull-based derive reads these bits. | Probe `p09`: seat 2 dirty after emit `0x4000000000`; clear `dirty`; roll back; seat 2 dirty `0x0`, left mask back to 0. | In the `HEADER` arm, set dirty on the seats whose `SEAT_STATUS` bits changed. |
| F9 | fix-soon | `docs/hld/03-events-journal.md:645`, `docs/hld/01-store-identity-zones.md` (cut 3: "about 24 B per event") vs `emit.rs:441-489` | The mark buffer holds 39 zone moves, not "about 60", because `journal_move` saves the whole 64-byte slot (104 B per move). A 99-card shuffle takes 3,208 of 4,088 B. Under `Undo`, a board wipe of 40 permanents or a four-seat "discard and draw seven" (56 moves) stalls. Cut 3 (4 KB to 2 KB) would halve this. | Probe `p03`: `zone moves under one mark before stall: 39, head 4056`; `shuffle of 99 under a mark: bytes used 3208 of 4088`. | Correct both docs; do not take cut 3; save only the slot bytes a move changes, or size the buffer from a measured four-seat game. |
| F10 | fix-soon | `crates/gx-state/src/zone.rs` (`ZoneClass::LeaveOther`, `classify`) vs `docs/hld/03-events-journal.md:308-322` | The code has 14 zone-move classes; 03 lists 13 and no `LeaveOther`. Battlefield to command or stack is `LeaveOther` in code and `ToCommand`/`ToStack` in 03. 03 says a leaves-the-battlefield entry sits in `Die` and the three `Leave*` classes, which would miss a commander going to the command zone. | Read `classify`: `(K::Battlefield, _) => ZoneClass::LeaveOther`. | Write `LeaveOther` back into 03 and its "sits in" rule. |
| F11 | fix-soon | `emit.rs:613-622` vs `docs/hld/spec/events.toml:220-224` and 03 row 23 | `MarkDamage` sets `DEATHTOUCHED` from `flags` bit 0; the spec and 03 list no `flags` operand. `ZoneMove` with cause `Create` reads card, face and owner from `b` (`emit.rs:513`); 03 row 0 lists no `b`. | Read both. | Add the operands to 03 and `events.toml`. |
| F12 | fix-soon | `crates/gx-state/src/journal.rs` (`region::FULL = 12`, `push_full`) vs 03 "Data" and `docs/hld/layouts/03-undo-rec.toml` | 03 lists region codes 0 to 11 and says the `Full` journal mark lives "in gx-log, beside the ring". The code stores it in the store's mark buffer as a region-12 record (24 B of the 4,088). A fork then carries a mark that points into another game's ring; `FullRing::restore` panics if that ring is shorter. | `grep -n -i "full\|12" docs/hld/layouts/03-undo-rec.toml` returns nothing. The fork panic is `unconfirmed`. | Document region 12, or move the mark to gx-log as 03 says. |
| F13 | later | `crates/gx-state/src/rng.rs` (module doc) vs `docs/hld/03-events-journal.md:450-451` | Tape encoding differs: 03 says one u32 word per `Chance` value and per shuffle position; the code writes `head, bound, value` and `head, n, order`. | Read both. | Update 03. |
| F14 | later | `emit.rs:491-532`; `zone.rs` (`reset_transient`) | `Create` cannot make a token or a copy: no operand carries the `TOKEN` or `COPY` status bit or `base`. | Probe `p11`: created object has status `0x0`. | Add the bits to `Create`'s payload before tokens land. |
| F15 | later | `emit.rs:1112-1129` (`emit_batch`) | A batch that fails at row i leaves rows before it applied and the batch id spent. With no mark open nothing can undo it. Documented in the function comment. | Probe `p10`: `Err((1, Stale(..))); store unchanged false`. | gx-core validates the whole batch first, or opens a mark around phase 3. |
| F16 | later | `zone.rs` (`move_slot`, `from == to`) | A `ZoneMove` whose destination is the current zone ignores its position: library top to library bottom leaves the order unchanged and bumps the incarnation. 01 line 387 specifies the no-segment-change part only for exile and command. | Probe `p02`: order before `[0,1,2]`, after `[0,1,2]`. | Reject a non-default position on a same-zone move, or reposition. |
| F17 | later | `crates/gx-state/src/event.rs` (`bucket`) | 60 of 64 bucket ids are used, where 03 says "about 50". Four are left; one more zone-move class costs one, a listened kind one. | Probe `p01`: `bucket COUNT 60 of 64`. | Correct 03; decide the limit before adding kinds. |
| F18 | later | `journal.rs` (`MarkHandle`, `resolve`) | A stale handle equals a new one opened at the same head, so `close(stale)` closes the new mark. | Probe `p07`: `stale handle equals new handle: true; close(stale) = Ok(())`. | Put a small generation in the handle's spare byte. |
| F19 | later | `zone.rs` (`next_incarnation`) | A u16 incarnation wraps: after 65,535 moves of one slot the first ObjRef resolves again. | Probe `p08`: `ObjRef { slot: 0, incarnation: 1 } resolves again: Some(0)`. | Count it as a capacity stall at the wrap, as 01's failure modes imply. |
| F20 | later | `tools/gate.sh`; `crates/gx-state/tests/smoke.rs` | Gate gaps. (a) "no `alloc`" is a text search of `lib.rs` only; `extern crate alloc;` in a submodule passes. (b) Doctests run only for gx-alloc. (c) No step builds with `verify` on or for a target without `std`. (d) The scenario check does not validate event or decision names, so a typo stays "dry". | Read `smoke.rs` and the BUILD files. Evasion (a) is `unconfirmed` by test. | Add a `cargo build --target thumbv7em-none-eabi` (or similar) step for the four core crates. |
| F21 | nit | `crates/gx-log/src/replay.rs` (`encode_move`, `cause_from_u8`) | Duplicates `zone::pack_dest` and `Cause::from_u8`; `encode_move(FromTop(0xFFFF))` decodes as `Bottom`, where `pack_dest` clamps. | Read both. | Use gx-state's functions. |
| F22 | nit | `crates/gx-scenario/src/dsl.rs` (`tokens`, header parse) | `#` starts a comment only at a token start (`life p1 20#x` is an integer error); a second `seats` or `format` line silently wins while a second `scenario` or `source` is rejected. | Read the code; not run. `unconfirmed`. | Reject duplicates; document the comment rule in 16. |

## Questions

**1. Spec agreement.**
- Layouts and totals agree: store 63,552 B (N=4) and 122,688 B (N=8), `derived` 77,840 and 155,296, `Scratch` 111,024 and 215,248 (probe `p01` against D17 and 01's ledger; 14 not compared line by line).
- Event kinds, facets and write-sets: `spec_check.py` holds `events.toml` to 03 and ran green in the gate. I did not re-derive it. Disagreements found in behaviour: F10, F11, F12, F13, and `K_FRAME` exists in code but not in 03's mask table.
- Op catalogue: `tests/op_catalogue.rs` parses 02 and compares the table; it passed. I did not compare by hand.
- Other disagreements: F3 (turn plan), F9 (mark-buffer numbers), F17 (bucket count).

**2. Correctness.**
- Bugs found: F4, F5, F7, F8, F14 to F19.
- Checked and clean: mark-buffer overflow leaves the store unchanged (`p03`); the op encoding round-trips through encode, decode, text and parse for 1,208 instructions over every opcode with no mismatch (`g01`); `below` is unbiased by reading; the chain hash is as documented.
- The existing seeded rollback test covers byte-equal restore for the folded kinds; I did not extend it.
- The `Full` ring is unbounded pages, not a ring; no bug found beyond F6 and F12.

**3. Invariants.** They hold.
- The four core crates are `#![no_std]`, `#![forbid(unsafe_code)]`, with no `std::`, `alloc::` or `extern crate` in `src/`.
- No `HashMap`, `HashSet`, `Instant`, `SystemTime` or ambient randomness in `crates/` or `tools/` outside the lint fixture.
- Every test file has `gx_alloc::install!()`. The two scopes used (`log.ring`, `alloc.test.ring`) are in `alloc/signoffs.toml`.
- Not armed: `layout_store.rs`, `gen.rs`, `op_roundtrip.rs`, `op_catalogue.rs`, `op_golden.rs`, `chain_hash.rs` and the gx-scenario tests.
- Tests with no assertion: `full_log_signatures` in `crates/gx-log/tests/full_ring.rs` (compile-only); the other three flagged are `should_panic`.
- Tests reading process-wide scope counters take a `SERIAL` mutex; I found no race.

**4. Gate and CI.** Each step runs what it claims, and CI runs the same script. Gaps are in F20. The largest: nothing proves the core crates build without `std`.

**5. Hygiene.** Not audited (see below).

**6. Readiness.**
- gx-core: not enough. See F1, F2, F3. Also `emit` takes loose `(store, derived, log, payload)` arguments, not 03's `Game<J>`, and writes no LKI record although `MOVE` bumps the `LKI` generation.
- gx-view: workable but awkward. `DerivedRegions` has no way to clear dirty bits and no bump for the 16 view generations (`bump` takes a u64 facet set); a view must write `Derived.dirty` and `generations` bytes directly. F8 is a real stale-view risk.
- Capacity for a four-seat Commander game:
  - Undo mark buffer: 39 zone moves. Enough for a cast, not for an `Undo`-mode transition (F9).
  - Bucket ids: 60 of 64 (F17).
  - Frame stack: 3,072 B, less 40 if the turn plan goes there (F3); 04's own figure is an 86-event staged batch beside an `Sba` frame.
  - Store: 1,984 B free at four seats.
  - `unconfirmed`, by arithmetic only: 512 slots leave 112 for tokens, stack abilities and copies after 400 cards; 64 pending rows and 64 LKI rows look small for a board wipe with several death triggers.

## Not audited

- Question 5 in full: CR text, card text, code from other engines, host names, IP addresses, emails, and the scope-words list. No grep was run.
- gx-alloc internals (`check.rs`, `pool.rs`, `je.rs`) and doc 14 beyond the size totals.
- `tools/gen` output against each layout TOML by hand (relied on `gen-tests` and `layout_records.rs`).
- gx-scenario's `ledger.rs` and doc 16's grammar against the parser.
- The n8 layout's behaviour (only its sizes).
