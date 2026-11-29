# Wave audit: wave 4, first half

| Field | Value |
|---|---|
| Kind | wave audit |
| Target | main at [`053ffec`](https://github.com/mtg-by-numbers/gaussian/commit/053ffec), PRs #228 to #237 |
| Filed | 2026-11-29 09:33 UTC |
| Verdict | **NOT READY** |

**Verdict:** NOT READY — Blockers: W4-1 (#229 F2 unfixed: applied sets lost at a second choice), W4-2 (turn-based actions and frame events bypass `act`), W4-3 (skipped turn gives the next seat two turns), W4-4 (#224 F5 unfixed: paired extra phases misordered), W4-5 (#224 F6 unfixed: priority round ends early when a passer leaves), W4-6 (#224 F3 unfixed: Choose applies each pick at once)

Since this audit, #238 fixed W4-15, W4-22 and W4-25; #240 fixed W4-3 to W4-6 and W4-17; #242 fixed W4-13. The rest are assigned.

Audited `origin/main` at 053ffec in a read-only checkout; the checkout is unchanged (`git status --short` empty). The gate passed (`gate: PASS`, 97 s, every step rc=0). Throwaway probes are under a scratch folder that is not committed (`scn/` scenarios, `probe/` crate, `gate.log`, `ledger.tsv`). "Probe" below means a run there; "read" means code reading only.

| id | severity | file:line | finding | evidence or failing input | suggested fix |
|---|---|---|---|---|---|
| W4-1 | blocker | crates/gx-core/src/control/replace.rs:125-126, 268-277 | `suspend` saves and `load` restores the applied set of the cursor row only. Rows after the cursor (children of an "instead") come back with an empty set, so a replacement applies twice to one event's descendants (CR 614.5, 616.1f). This is #229 F2; #235 did not touch this file. | Probe `scn/616/three-draw-replacements-b.scn`: two "Stub Draw Two" (@a, @b) and "Stub Draw To Life"; `DRAW p1 1`, choose @a, @b, then @a again. The third `choose @a` is accepted (no refusal) and the batch is still open (life 20, 0 GainLife). Correct: 3 choices (a, b, b), 4 gains, life 24. | Persist an applied set per unfinished row in the frame (07-replace-frame.toml first); add the three-replacement test. |
| W4-2 | blocker | crates/gx-core/src/control/step.rs:338-347, 357-366, 409-424, 428-446; turn.rs:330-334; game.rs:155-164, 412-422 | Frames call `emit` directly for the draw-step draw, untap, cleanup discard, ClearDamage, TurnBegin, StepBegin, opening hands and mulligan moves. No replacement applies and no observer can see them (D4; 07 "Skip": turn and step call `act(TurnBegin)`/`act(StepBegin)`). The only `act` callers are `exec::flush` and the Replace resume. | Probe `scn/614/draw-step-draw-is-replaced.scn` (4 seats, "Stub Draw Two" out, all pass from upkeep): 1 Draw, hand 1; expected 2. Probe `scn/614/skip-untap-step.scn` ("Stub Skip Step"): the permanent untaps, 1 Untap; expected none. | Route every turn-based action and TurnBegin/StepBegin through `act`, with the frame stage recorded before the call so a suspension resumes without repeating. |
| W4-3 | blocker | crates/gx-core/src/control/turn.rs:323-328; game.rs:344-353 | A skipped turn moves the Turn frame's active seat but not the Game frame's `start` byte, so the seat after the skipped one takes two turns in a row. No test sets `skip::TURN`. | Probe `probe_skip_turn`: seat 1 skips; turns run 0, 2, 2, 3, 0. | Write the new seat to the Game frame's `start` on a skip (or pop and let `push_next_turn` choose); add a test. |
| W4-4 | blocker | crates/gx-core/src/control/turn.rs:132-160 | Two "extra combat then extra main" pairs after main 1 run Combat_B, Main_B, Main_A, Combat_A (CR 500.8). `after_done_entry` still matches any done entry by id. #224 F5 not fixed. | Probe `probe_paired_extra_phases`: steps `[0,1,2,3, 4,5,8, 9, 9, 4,5,8, 4,5,8, 9,10,11]`. | Link each entry to its parent entry, not to a step or phase id. |
| W4-5 | blocker | crates/gx-core/src/control/priority.rs:184-191 | `passes >= live.count_ones()` ends the round when a seat that already passed leaves; the last seat never gets priority (CR 117.4). #224 F6 not fixed. | Probe `probe_passer_leaves_early`: seats 0 and 1 pass, seat 1 leaves, seat 2 passes; StepEnd goes 1 to 2 and the next decision is seat 0's in the next step. Seat 3 was skipped. | Track passed seats as a mask ANDed with live, or lower `passes` when a passer leaves. |
| W4-6 | blocker | crates/gx-core/src/control/choose.rs:205-234; step.rs:409-424 | Each pick is delivered and written at once (`deliver` → `step::receive` emits the ZoneMove); an APNAP choice applies seat by seat. Not one simultaneous batch (CR 101.4, 514.1, D4). One batch id is reused across decisions. #224 F3 not fixed. | Read. `resume` calls `deliver` before `PICKED` is bumped; `receive` emits with the batch id stored in the Step frame. | Collect picks in the frame or the choices pool; emit one batch through `act` when the last seat is done. |
| W4-7 | fix-soon | crates/gx-scenario/src/run/engine.rs:580-584; crates/gx-core/src/exec.rs:385-388, 1187-1197 | A suspended op is never restarted. The scenario engine returns `Ok(1)` with the comment "nothing is left to restart", which is false for `DRAW n>1` and for `DEAL_DAMAGE` (its `DamageDealt` comes after the flush). A scenario can pass or fail on a truncated op. | Probe `scn/614/draw-two-cards-with-a-choice.scn`: two "Stub Draw Two", `DRAW p1 2`, choose @a; 4 Draw, expected 8. The `DamageDealt` loss is read, not run. | Until Resolve restarts ops, return not-impl when the routine has work left after `Suspended`. |
| W4-8 | fix-soon | crates/gx-core/src/control/game.rs:344-345; step.rs:253-262 | A seat that left still takes its queued extra turn and still draws in its draw step (no live check; #224 F7 not fixed). | Probe `probe_extra_turn_of_departed_seat`: seat 1 leaves, turns run 0, 1 (extra), 2, 3 and seat 1 draws. Probe `probe_active_seat_leaves_mid_turn`: seat 0 leaves in upkeep and draws in the draw step. | Drop a departed seat's extra turns; gate active-seat actions on the live mask. |
| W4-9 | fix-soon | crates/gx-core/src/control/turn.rs:323 | `!extra`: a skip-turn bit never drops an extra turn; it waits for a later normal turn (CR 500.11; rest of #224 F4). | Probe `probe_skip_applies_to_extra_turn`: AddTurn and SkipNext(TURN) for seat 0; the extra turn runs and skips stays `[16,0,...]`. | Apply the bit to the seat's next turn of either kind. |
| W4-10 | fix-soon | crates/gx-view/src/repl_index.rs:680-693; crates/gx-core/src/exec.rs:1170-1172 | A shield whose recipient is a seat can never apply: shields listen on `MarkDamage`, and damage to a seat is a `LoseLife` row. The CR 615.7 split choice is not built. #229 F3 is partly fixed. | Read. | Probe damage to a seat on the kind shields listen on (07 names `DamageDealt`), or register seat shields on `LoseLife` with a damage cause. |
| W4-11 | fix-soon | crates/gx-core/src/control/replace.rs:353-371; mod.rs:768-769 | `ChoiceMade` and `FramePop` are written before `act::finish`. A phase-1 error (`Staging`, `Derive`) or a phase-3 refusal leaves the frame popped and the batch lost; `apply` is not atomic. #229 F4 is partly fixed (the entry is now checked first). | Read. | Run phase 1 on the loaded rows before the pop, or do answer, pop and finish under one mark. |
| W4-12 | fix-soon | crates/gx-core/src/act.rs:352-354, 412-420 | Leftovers of #229 F9. The batch id is taken before `suspend`, so a refused frame push still consumes it. `look_back` runs before the phase-3 mark and has no undo when phase 3 rolls back. | Read. | Take the id after the push succeeds; give `Observe` an abort call or stage look-back matches and commit them after phase 3. |
| W4-13 | fix-soon | crates/gx-core/src/act.rs:87-93, 307-323; exec.rs:481; control/env.rs:19-37 | The observe hook cannot be reached. `exec::flush` and the Replace resume hard-code `NoObserve`, and `Env` has no observer. `Observe` gets no store, `derived` or `chars`, and its LKI is a `Slot`, not the 48-byte `ChEntry` (D17). A `Draw` row's card is set in phase 3, after look-back. | `grep act_observed` finds no caller outside act.rs. | Before triggers land: put the observer (or the trigger module) in `Env`/`Ctx`, pass `g`, `d` and the pre-batch `chars`, and resolve a draw's card before phase 2. |
| W4-14 | fix-soon | crates/gx-core/src/control/replace.rs:188-201, 125-128 | The Replace frame (store) holds `applied` and `cand` as bit sets over `repl_index` entry numbers, and the action code in `ChoiceMade` is that number. Entry numbers belong to a derived view (D17: a store record never points into `derived`). It is stable today only because refresh is a full rebuild in slot order; 07's incremental pull would change replays and L1 blobs. | Read. | Key candidates and action codes by source ObjRef and definition index, or pin the canonical numbering in 07 and check it in `verify`. |
| W4-15 | fix-soon | crates/gx-scenario/src/run/engine/mutant.rs:32-36; corpus/corpus.rs:111 | 24 of the 28 `follows` ids have no mutant (only 119.3, 119.5, 400.7, 121.1 do). #228 F4 not fixed. | `gx-ledger`: follows 28; `Mutation::ALL` has 3 entries. | Make the corpus test fail when a passing scenario cites an id no mutation covers; add mutants for replacement bypass, turn-based actions and priority. |
| W4-16 | fix-soon | crates/gx-view/src/ce.rs:535-542; crates/gx-core/src/control/step.rs:426-427 | `ce::watch` has no caller in gx-core, so no duration ends in a driven turn ("until end of turn" is marked not built). | `grep "watch(" crates/gx-core/src` is empty. | Call it from cleanup, step and turn begin, and from `act`'s observe, each emitting one `CeEnd` batch. |
| W4-17 | fix-soon | crates/gx-core/src/control/priority.rs:172-176, 202-217 | `LOOP_DONE` is set once per Priority frame and not cleared on a pass, so the CR 117.5 hooks run once per frame, not before each priority (rest of #224 F6). | Read. | Clear the flag in `resume` and in `resolve_top`'s return path. |
| W4-18 | fix-soon | docs/hld/00-decisions.md:39; docs/glossary.md:92; docs/hld/04-control-stack.md:179, 207-211; 07-replacement.md:137-139, 337, 411; 05-cast-resolve.md:191-192; 09-sba.md:106; 10-combat.md:127-129, 144; 12-state-blob.md:320; 14-speed-alloc.md:169-180 | Docs are stale after the re-layout to S = 640. D8 and the glossary still say 512 and 1,024 slots. 04 says capacity 3,072 and "under 64 KB", and that Replace "pushes `Choose`" (the code poses itself, mod.rs:145-156). 04 and 07 disagree on staged-batch capacity (86/184 against 111/233); the code uses 184. 14's Scratch table totals 111,024 / 215,248 against 01 and the size test at 137,720 / 268,640. | The grep lines listed; `layout_store.rs:197-198`. | Write the numbers back, or delete the restated ones (D8). |
| W4-19 | fix-soon | crates/gx-state/src/journal.rs:9, 69, 75, 526, 683; event/emit/marks.rs:1, 60, 344, 485; emit/game.rs:24; event.rs:117, 119; zone.rs:52, 78; nest.rs:1; crates/gx-core/src/control/mod.rs:108, 258, 282; subgame.rs:1; tests in gx-state (6 files), gx-core (act_replace.rs:469, turn_walk.rs:409, step_apply.rs:5, 206), gx-blob codec.rs:263 | Old CR ids now name other rules. Rollback cites 733.1 (733 is shortcuts; illegal actions is 734, as D6 says). Restart cites 727 (now 728). Monarch 725 and initiative 726 (now 726, 727). Subgames 729 and 727.6 (now 730). Answering seat 723.5 (now 724). | The grep lines listed; mapping from docs/rules/724-730 and 733-734. `zone.rs:80` (CR 717) is unconfirmed. | Renumber; add a spike check that a cited id's group matches its topic. |
| W4-20 | later | crates/gx-core/src/act.rs:260, 417; control/replace.rs:123, 151, 354 | `act` off the fast path and the Replace resume build `Rows::EMPTY` (184 rows) and two `MAX_BODY` buffers on the stack instead of `Scratch` (D2). Every batch now opens an undo mark, so every write saves prior bytes into the mark buffer even with no caller mark. | Read. | Use `Env::staged`; measure the per-batch mark cost on the instruction bench. |
| W4-21 | later | crates/gx-core/src/replace.rs:596-598 | `MAX_DEPTH` is dead: no code raises `rows.depth`, so the "depth never exceeds 8" invariant is not enforced. | `grep depth` shows only copies. | Count nesting when routines propose events, or delete the field until then. |
| W4-22 | later | scenarios/502/untap-active-seat-only.scn:4; scenarios/514/cleanup-discards-to-hand-size.scn:4; scenarios/103/tape-seating-deals-and-both-keep.scn:5 | Ids certified on weak evidence. 502.4 and 500.3: nothing asserts that no priority was given in untap. 514.3: the same for cleanup. 103.3: only `tape-empty`; no order is checked and `events Shuffle 0` is expected. | Read. | Add an expectation for the decision's seat and step, and for library order. |
| W4-23 | nit | crates/gx-core/tests/game_env.rs:313 | The last assertion (`hand + (life != 0) >= 1`) passes for almost any outcome. | Read. | Assert the exact hand and life. |
| W4-24 | nit | scenarios/400/moved-object-is-new.scn:11; scenarios/514/damage-wears-off-in-cleanup.scn:10; scenarios/101/apnap-each-player-sacrifices.scn:23-36; tools/spike/BRIEF.md:9; tools/spike/FIX-BRIEF.md:5 | Real card names in scenarios (also the basic land names throughout); a home path in two tracked briefs. | grep. | Use made-up names; remove the paths. |
| W4-25 | nit | tools/static/baseline/ratchet.txt (`complexity:too_many_lines` for `bin/ledger.rs` `main`) | #228 F3's line is still there. It was already present at 2eb1c23 (before #228), so "new" is unconfirmed. | `git show 2eb1c23:tools/static/baseline/ratchet.txt` has both ledger lines. | Split `main` and delete the line. |

## 1. Do the review fixes hold?

| review | blocker | state | evidence |
|---|---|---|---|
| #224 F1 | EmptyPool fold missing | fixed | `emit/game.rs:37-51`; probe: `EmptyPool` emits and writes only `POOL` |
| #224 F2 | seats ignore `n_seats` | fixed | `control/mod.rs:418-422`, `550-559` |
| #224 F3 | Choose not simultaneous | not fixed | W4-6 |
| #224 F4 | SkipNext global | partly fixed | skips are per seat (`turn.rs:282`), but W4-3 and W4-9 |
| #224 F5 | turn plan misorders | not fixed | W4-4 |
| #224 F6 | Priority early end, 117.5 hooks | not fixed | W4-5, W4-17 |
| #228 F1 | 615.6 false pass | fixed | scenario now has `events DamageDealt 0`; `exec.rs:1158-1198` |
| #228 F2 | 616.1/616.2 false pass | fixed | replaced by two scenarios under `scenarios/616/` |
| #228 F3 | baseline line | not fixed | W4-25 |
| #229 F1 | prevented damage leaks DamageDealt | partly fixed | fixed for objects; seat recipients cannot be prevented (W4-10) |
| #229 F2 | applied sets wiped | not fixed | W4-1 |
| #229 F3 | shields never deplete | partly fixed | object shields deplete (`replace.rs:552-580`, `emit/shields.rs`); seats and the split are not (W4-10) |
| #229 F4 | pop before validation | partly fixed | W4-11 |
| #229 F5 | index drops entries | fixed | `repl_index.rs` `add` returns `DeriveError::Capacity` |
| #230 F1 | CeAdd write-set | fixed in spec | `events.toml:420-422`, 03:240 list `CE`, `TIMESTAMP`; no write-set test of the `CeAdd` fold found in gx-state/tests |
| #230 F2 | CONTROL_SINCE | fixed | `chars.rs:38-53` |
| #230 F3 | scope and apply interleaved | fixed | `chars.rs:447-471`: members computed before any apply |
| #230 F4 | watch reads store controller | fixed | `ce.rs:527-530` reads `chars::get` |

The three fixes whose tests came after the fix, reasoned from the #235 diff:
- **F3**: before, the shield entry's routine was "prevent all" and no `ShieldUse` fold existed. `a_finite_shield_depletes_and_ends` expects damage 1 after 3 into a 2-shield and `remaining == 0`; the old code gives damage 0. It would have failed.
- **F5**: before, `add` returned `false` and `refresh` returned `Ok`. `a_full_index_is_an_error_not_a_dropped_entry` expects `Err(...Capacity(ReplIndex))`. It would have failed.
- **F9**: before, `next_batch` ran ahead of phase 1 and `commit` had no mark. `a_batch_id_is_taken_only_when_the_batch_commits` expects life 20 and `batch_next` unchanged after a refused second row; the old code leaves life 22 and the id moved. It would have failed. Leftovers: W4-12.

## 2. Correctness of what is new
Seven inputs break it: W4-1, W4-2 (two inputs), W4-3, W4-4, W4-5, W4-7, W4-8.
- **Held up**: the decline legal list (ascending; only optional entries can be declined); the log ring after a restore (`floor` hides overwritten slots; `Ahead` for a cursor past the tail); the new folds (probe: EmptyPool, ShieldUse, GameOver, Restart, SkipNext, AddTurn write nothing outside `WRITES`); no statics or atomics in core crates.
- **Rollback across a suspended batch**: covered by `an_undo_mark_over_a_choice_rolls_back_byte_equal`; I did not break it.
- **Unconfirmed**: incremental against full layer refresh when a source's controller changes; the in-place rollback of #234 beyond its tests; mulligan edge cases when a seat leaves.

## 3. Is the ledger honest?
`gx-ledger`: 17 scenarios; follows 28, not-impl 2751, n/a 219, deferred 331; rc 0.
- **With a mutant**: 119.3, 119.5, 400.7, 121.1.
- **Certified with no mutant (24)**: 103.1, 103.3, 103.5, 117.3d, 117.4, 400.3, 500.2, 500.3, 502.3, 502.4, 503.1, 504.1, 514.1, 514.2, 514.3, 614.1, 614.1a, 614.6, 614.17c, 615.1, 615.6, 616.1, 616.1e, 616.2.
- **Certified without the rule being tested**: 502.4, 500.3, 514.3, 103.3 (W4-22).
- **Follows while the engine breaks the rule on other inputs**: 616.1 (W4-1), 117.4 (W4-5), 614.1a and 504.1 (W4-2).

## 4. Spec agreement
- **Agrees**: store 122,496 B and 244,032 B, with the const assert under 131,072 (`layout_store.rs:87-90`, `store.rs:685`); D17, 01 and 14:130; `CeAdd` write-set; the new folds.
- **Disagrees**: W4-18 (stale S = 512 numbers, 14's Scratch table, 04's Replace row and capacities) and W4-19 (old CR ids).

## 5. Invariants and gate
The gate is green; no test binary lacks `gx_alloc::install!()`; tests are armed through their helpers; I found no test that cannot fail (weakest: W4-23).

A broken change could pass through these gaps:
1. The mutation check covers 4 ids, so a scenario can cite any other rule untested.
2. The ratchet baseline is keyed by item, so a new indexing panic inside an already-listed function (`Exec::step`, `emit`, most folds) is invisible.
3. Nothing checks the doc numbers W4-18 lists.
4. No test covers a second replacement choice, a skipped turn, or a seat leaving mid-round; W4-1, W4-3 and W4-5 all pass the gate.
5. A scenario may end with a decision open and nothing flags it.

## 6. Readiness
Not enough yet. Missing or costly to change later:
1. **Observer** (W4-13): no path from `Env`, no store access, wrong LKI type, no abort.
2. **Turn-based actions outside `act`** (W4-2): "at the beginning of upkeep" and "whenever you draw" would never fire.
3. **Restart contract** (W4-7): `Exec` keeps registers and loop progress in itself; a restart at pc repeats a multi-batch op (`DRAW n`, `DEAL_DAMAGE`). Ops need an iteration register in the Resolve frame, and the Replace frame's `result` is never written back.
4. **Replace choice codes are derived indexes** (W4-14).
5. **Priority hooks** run once per frame, not per priority (W4-17).
6. **Simultaneous choices** (W4-6): the Sba legend-rule choice and APNAP need them.
7. **Durations** have no caller (W4-16).
8. **Two environments**: `Exec` takes its own `Work`, not `Env`; the scenario engine builds both.

## 7. Hygiene
- Scope phrases: no hit (`grep -F -f` over tracked files).
- Emails in tracked files: none.
- IP addresses, host names: none found.
- Home paths: tools/spike/BRIEF.md:9, tools/spike/FIX-BRIEF.md:5.
- Real card names: scenarios/400/moved-object-is-new.scn:11, scenarios/514/damage-wears-off-in-cleanup.scn:10, scenarios/101/apnap-each-player-sacrifices.scn:23-36, plus basic land names in most scenarios.
- CR rule text, card text, code from other engines: none seen in the files I read; not searched exhaustively (unconfirmed).
