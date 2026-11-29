# Wave audit: wave 4, second half

| Field | Value |
|---|---|
| Kind | wave audit |
| Target | main at [`4cc6029`](https://github.com/mtg-by-numbers/gaussian/commit/4cc6029), PRs #238 to #254 |
| Filed | 2026-11-29 10:50 UTC |
| Verdict | **NOT READY** |

**Verdict:** NOT READY — Blockers: W4B-1 (a triggered ability's effect is lost when its batch meets a replacement choice), W4B-2 (a sorcery can be cast in any step), W4B-3 (legal list 85x and transition 13x to 26x slower than the baseline: per-slot scans that rebuild `Store::regions`)

Since this audit, #256 fixed W4B-3 (the legal-list regression). The rest are assigned.

Audited origin/main at 4cc6029 in the read-only checkout; `git status --short` is empty at the end. Probes, logs and the bench output are under a scratch folder that is not committed (`scn/`, `probe/`, `gate.log`, `bench.json`, `bench.log`, `check.out`). "Probe" means a run there; "read" means code reading only. The ledger tool wrote its gitignored report file inside the audit checkout.

| id | severity | file:line | finding | evidence or failing input | suggested fix |
|---|---|---|---|---|---|
| W4B-1 | blocker | crates/gx-core/src/control/resolve.rs:94-104; crates/gx-core/src/trigger.rs:676-688 | A triggered ability with no compiled routine resolves through `trigger::resolve`, which ignores `Acted::Suspended` and emits `PopStack` anyway. The Resolve handler then calls `cx.pop()`, which removes the `Replace` frame just pushed. The effect never happens and no decision is posed. Same class as REVIEW-main F3, on the trigger path. | Probe `scn/603/trigger-effect-meets-a-choice.scn`: "Stub No Creatures" (draw a card) with "Stub Draw Two" and "Stub Draw To Life" under p1; p1 pass, p2 pass. Engine: PopStack 1, Draw 0, GainLife 0, hand 0, next decision is p1 priority; one more FramePush and FramePop than the control. Control without the two replacements: Draw 1, hand 1. | Return the suspension to the Resolve frame: keep the frame, record that the effect was proposed, pop the stack object only after the `Replace` frame finishes. Add this scenario. |
| W4B-2 | blocker | crates/gx-core/src/control/cast.rs:129-133 | Sorcery timing checks only "active seat and empty stack", never the main phase. A sorcery is listed and castable in upkeep, draw, combat and end step. No test or scenario covers sorcery timing. | Probe `scn/307/sorcery-in-upkeep.scn`: `turn p1 upkeep`, `p1 cast @s target p2` is accepted and `zone @s stack` passes. | Also require the current step to be a main phase; add the scenario with a refusal expected. |
| W4B-3 | blocker | crates/gx-core/src/control/cast.rs:144; crates/gx-core/src/control/activate.rs:97-105, 151-182, 451-475; crates/gx-core/src/control/priority.rs:351-353; crates/gx-state/src/event/emit/mod.rs:403-443 | `castable` calls `activate::potential` once per hand card. `potential` visits every slot (0..S) and each visit calls `ability_of`, which calls `g.regions()` and rebuilds the roughly 40-field `Regions` struct. `activate::list` does the same scan twice per priority decision. This runs on every posed priority decision (`legal::fill`). | Bench (Callgrind, base d817554): legal@4 8,680 to 742,300 (+8,452%); legal@8 8,680 to 1,473,820; transition@4 58,509 to 788,041; transition@8 57,300 to 1,518,351; cast_resolve@4 +366%; search_mark@4 +334%. Top symbols of transition@4: `Store::regions` 76.2%, `activate::potential` 13.7%, `activate::list` 2.8%. | Cheapest: compute `potential` once per `cast::list` call (it depends only on the seat) and pass the cells to `castable`; in `potential` and `list` take `regions()` once and walk the battlefield zone segment, not 0..S; in `candidates` walk only the zones the spec names. Proper: the maintained `mana_potential` and `cast_cand` views (05). |
| W4B-4 | fix-soon | crates/gx-core/src/control/resolve.rs:53, 177-189, 204-205 | A dead register is stored in the frame as the value `u32::MAX`. A live register that holds `u32::MAX` (for example -1) comes back dead after any suspension, so every later op that reads it is skipped. | Probe `scn/608/resolve-minus-one-register.scn`: `SUB r1, #0, #1; DRAW ctx.controller, #1; ADD r2, r1, #5; GAIN_LIFE ctx.controller, r2` with a replacement choice on the draw: life 21, expected 25. The control without the choice passes at 24. | Keep the dead mask in the frame (a byte in `flags` or `aux`), not in the value. |
| W4B-5 | fix-soon | crates/gx-core/src/control/activate.rs:445-475 | `potential` counts only the first mana ability of each source, so a cast payable through a second ability is not listed. The code comment declares this stand-in. | Probe `probe/tests/mana_probe.rs::probe_second_ability_pays_but_is_the_cast_listed`: source with abilities [G, R], spell `{R}`: codes are pass and two MANA, `cast_listed=false`. | Union every zero-cost mana ability per source with a matching test (Hall), or land `mana_potential`. |
| W4B-6 | fix-soon | crates/gx-core/src/control/step.rs:230, 504-510 | `cleanup_gives_priority` is still a stub that returns false, with the comment "the Sba and TriggerOrder frames are not built". They are built. CR 514.3a is never applied: no state-based action check and no trigger placement in cleanup. | Read. The ledger has 514.3a as not-impl. | Run the 117.5 hooks in cleanup and give priority when either acted; repeat cleanup. |
| W4B-7 | fix-soon | crates/gx-view/src/repl_index.rs:622; trig_index.rs:454; chars.rs:634, 648; crates/gx-core/src/act.rs:268, 446; crates/gx-core/src/trigger.rs:88-108, 263-272, 279-297, 410, 590-595; crates/gx-core/src/control/sba.rs:95; crates/gx-core/src/control/trigger.rs:37-62 | Work that is per slot or per decision where 14 asks for incremental or per event (list in question 4). | derive_dirty1: 105,675 Ir at four seats and 208,025 at eight for one tapped slot; it scales with S, not with the dirty count (unchanged from the baseline). | See question 4. **Status (w6-fix3): partly fixed.** Every walk that ran to S now runs to a slot high-water mark (01 "Slot high-water mark"): the dirty-summary and `chars`-moves walks, `take_slots`, `chars`' full R, the full rebuilds of `ce`, `trig_index`, `repl_index`, the `sba_cand` object sets and the legend groups (item 7's S squared is now over the mark), and the fork. Item 6 was fixed under W4B-10. Items 2 and 3 (stack buffers in `act`, `sba`) are REVIEW-main F25, still open; items 4 and 5 (`check_state`, pending-area scans) are open. |
| W4B-8 | fix-soon | crates/gx-scenario/src/run/engine/mutant.rs (`Mutation::ALL`); scenarios/103/tape-seating-deals-and-both-keep.scn | Several `follows` ids share one coarse mutant ("the feature is absent"), so the mutant cannot tell them apart. 103.3 still checks no library order and expects `events Shuffle 0`. | `NoReplacements` names 614.1, 614.1a, 614.6, 614.10, 614.17c, 615.1, 615.6; `PassIgnored` names 117.3d, 117.4, 500.2; `NoTriggers` names 603.2, 603.6c; `SbaSkipped` names 704.2, 704.5a. | One mutant per id that breaks only that rule; assert library order for 103.3. **Status (w6-fix3): found fixed.** `Mutation::ALL` now gives each coarse mutant one id (`PassIgnored` 117.4, `NoReplacements` 614.6 and 615.6, `SbaSkipped` 704.5a; `mutant.rs:264-274`), and the 103.3 scenario asserts which card is left in each library (`library p1 @m1`, `library p2 @t8`). |
| W4B-9 | fix-soon | `tools/spike/check.py` output; for example crates/gx-state/src/journal.rs:9, 69, 75, 537, 694; event/emit/marks.rs:1, 60, 369, 534; crates/gx-core/src/control/mod.rs:108, 263, 287; priority.rs:1; subgame.rs:1 | W4-19 is not fixed: 36 CR cites under `crates/` still use ids from before the renumbering. The check now prints them as "review, not a failure". | `check.out`: "36 CR cites under crates/ in the renumbered groups 713 to 733". | Renumber; make the check fail. |
| W4B-10 | fix-soon | docs/hld/04-control-stack.md:178-183; crates/gx-core/src/control/cast.rs:14, 25; sba.rs module doc; control/trigger.rs:17-20, 95; size.rs:44; docs/hld/layouts/04-frame-resolve.toml:14; crates/gx-core/src/exec.rs:252-253; priority.rs:172-174, 337-339; resolve.rs:278 | Spec and code disagree. 04's table says `Cast`, `Activate` and `Sba` do not pose decisions ("pushes Choose"); the code poses them itself. 04 gives `TriggerOrder` a per-row index payload of 336 B; the code pushes that size with an empty body and never reads it. The `aux` note says DEAL_DAMAGE uses it; exec says no op does. cast.rs:25 says stage 3 is not built. Stale comments in priority.rs and resolve.rs ("beyond 48"). | Read. | Write the code's behaviour back to 04, or shrink the `TriggerOrder` frame to its header. |
| W4B-11 | later | crates/gx-core/src/control/resolve.rs:83, 111; crates/gx-core/src/trigger.rs:648-660 | Activated and triggered abilities on the stack are told apart only by `stack_source != 0`. `still_holds` (the intervening "if") runs for activated abilities too, reading a trigger definition indexed by the routine id. | Read. Harmless with today's stubs; wrong once a card has both. | A stack-object kind bit. |
| W4B-12 | later | crates/gx-core/src/control/cast.rs:199-215 | The cast listing copies at most 64 hand cards (in zone order, before sorting); cards past 64 are never offered. | Read. | Walk the segment directly. |
| W4B-13 | later | crates/gx-core/src/control/activate.rs:369, 400-401 | A mana ability's `ctx.active` is the priority holder, not the active seat. The suspended op's pc and batch count are kept in one byte each (`min(255)`). | Read. | Read the header's active seat; widen or refuse routines over 255 ops. |
| W4B-14 | later | crates/gx-core/src/act.rs:462-467, 484-486 | Phase 4 runs after the mark closes, so a phase-4 failure returns an error with the batch committed (W4-12 leftover). Damage results read no keyword: deathtouch, lifelink, infect and wither do nothing, and a battle takes marked damage (REVIEW-main F7 is partly fixed). | Read. | Assign the signature keyword bits; keep phase 4 under the mark or make it infallible. |
| W4B-15 | later | crates/gx-core/src/control/resolve.rs:172; crates/gx-core/src/control/mod.rs:736-749 | `apply` has no mark of its own: an exec error mid-resolution leaves earlier batches emitted and the frame in place. | Read (exec.rs:162-163 states it). Whether 04 promises atomic `apply` is unconfirmed. | Decide the contract in 04; if atomic, open a mark in `apply`. |
| W4B-16 | later | crates/gx-core/src/trigger.rs:548-587 | `delay` and `reflexive` have no caller outside tests: no op creates a delayed or reflexive trigger. | grep finds callers only in `tests/trigger_observe.rs`. | Wire the `DELAY` op when it lands. |
| W4B-17 | nit | scenarios/704/zero-life-loses.scn:9-11; scenarios/704/two-seats-lose-in-one-batch.scn:9-12 | A real basic land name in new scenarios. | grep. | Use a made-up name. |
| W4B-18 | nit | crates/gx-core/tests/game_env.rs:331 | W4-23 remains: the last assertion passes for almost any outcome. | Read. | Assert exact hand and life. |

## 1. Do the previous round's fixes hold?

| source | blocker | state | evidence |
|---|---|---|---|
| W4-1 / F2 | applied sets lost at a second choice | fixed | old probe `three-draw-replacements-b.scn`: the third `choose @a` is refused; `three-draw-replacements.scn` passes |
| W4-2 | turn-based actions bypass `act` | fixed | old probes `draw-step-draw-is-replaced.scn` and `skip-untap-step.scn` pass; new `scn/614/draw-step-choice.scn` (a choice in the draw step) passes |
| W4-3 / F9 | skipped turn gives two turns | fixed | `probe_skip_turn`: turns 0, 2, 3, 0, 1; `probe_skip_applies_to_extra_turn`: no extra turn, skip bits cleared |
| W4-4 | paired extra phases misordered | fixed | `probe_paired_extra_phases`: steps 4,5,8,9 three times, then 10, 11 |
| W4-5 | round ends early when a passer leaves | fixed | `probe_passer_leaves_early`: seat 3 gets the decision, StepEnd count unchanged |
| W4-6 | Choose applies each pick at once | fixed | scenarios/514/cleanup-discards-to-hand-size.scn expects `zone @a hand` after the first pick and passes; choose.rs "collect, then deliver once" |
| F1 | eight-seat `chars` refresh fails | fixed | chars.rs:58 `MAX_WORDS = n8::SET_WORDS`; gx-view/tests/derive_fixes.rs uses `n8::Store` |
| F3 | Replace resume double-executes, drops triggers | fixed for routines; not fixed on the trigger-stub path | new probes `resolve-draw-two-suspensions.scn` and `batch-suspends-twice.scn` pass; W4B-1 |
| F4 | failed emit leaves partial writes | fixed | emit/counters.rs:151-161 and emit/seats.rs:52-61 save before any write (read) |
| F5 | `sba_cand` flags unused seats | fixed | sba_cand.rs:137, 465 bound by `n_seats` (read) |
| F6 | noncombat commander damage counted | fixed | emit/objects.rs:110-111 checks the combat flag (read) |
| F7 | DEAL_DAMAGE breaks 120.3 | partly fixed | one batch, loyalty removal, per-recipient prevention: probe `scn/120/damage-batch-mixed.scn` passes. Keywords not read (W4B-14) |
| F8 | seat shields never match; LOST_ALL ignored | fixed | repl_index.rs:702 `DAMAGE_KIND = DamageDealt`; :747 skips `LOST_ALL` (read) |
| F10 | priority not returned to the active seat | fixed | resolve.rs:259-276; scenarios/601 expects `decision p1 priority main1` |
| F11 | start game doubles life | fixed | game.rs:108-110 `GameSetup` sets life with no `GainLife` (read) |

## 2. Correctness of what is new
- **Breaks**: W4B-1, W4B-2, W4B-4, W4B-5, each with its input above.
- **Held up under probes**:
  - A wrong-colour mana ability in the mana window rolls the whole cast back: source untapped, pool 0, stack 0, hand restored, every slot's status and incarnation equal, the same 10-entry decision posed again (`mana_probe.rs`).
  - `DRAW 2` restarted after two suspensions, with a later op reading a target register (`resolve-draw-two-suspensions.scn`).
  - A two-row batch with a choice on each row (`batch-suspends-twice.scn`).
  - A spell that exiles itself mid-resolution still finishes and the active seat gets priority (`spell-exiles-itself.scn`).
  - One damage batch to a shielded creature, a creature, a seat and a planeswalker (`damage-batch-mixed.scn`).
  - Four triggers at four seats: the active seat's goes on the stack first and the last seat's resolves first (`scn/603/apnap-four-seats.scn`: after one round p1 is at 20 and the others at 19, with p2 active).
  - A state trigger pends again after it resolves.
- **Read only**: cleanup priority (W4B-6); legend choice and the one-batch Sba pass; target and choice runs freed in the leave-stack fold (emit/cast.rs:310-367, emit/choice.rs:99-131).
- **Unconfirmed**: delayed triggers beyond the crate's own test; a suspension in cleanup; X and divide beyond the crate's tests; a seat leaving mid-cast.

## 3. Is the ledger honest?
`gx-ledger`: 35 scenarios; follows 47, partial 0, not-impl 2732, n/a 219, deferred 331; rc 0.
- The counting rule is honest: a passing scenario counts only for ids a mutant it fails on names. 117.3c, 117.3b and 608.2b are cited by passing scenarios and stay not-impl. 307.1, 514.3a, 603.4, 603.8 and 605.1a are not-impl, so the ledger does not claim what W4B-2 and W4B-6 break.
- By mutant family, would a real engine bug be caught?
  - Life, draw, zone identity (119.3, 119.5, 121.1, 400.3, 400.7): yes, each mutant breaks one rule.
  - Replacement: only "no replacement source at all" and "choice ignored". A partial bug is caught only where the expectations are tight: 614.6 and 615.6 are (`graveyard 0`, `DamageDealt 0`); 614.1 and 614.17c are unconfirmed.
  - Triggers: `BatchSplit` (603.10a) and `BatchTriggerPerObject` (603.2c) are specific; `NoTriggers` is coarse.
  - State-based actions: per-check mutants are specific (704.5d to 704.5q); 704.2 shares `SbaSkipped` with 704.5a.
  - Priority and steps: the step mutants rewrite the turn cursor and the scenarios assert the decision's step, so 500.3, 502.4, 503.1 and 514.3 are now tested.
  - Casting: `FreeCast`, `TargetIgnored`, `SpellExiled` are specific.
- `follows` ids whose scenario or mutant does not really test the cited rule: 103.3 (no order checked). Sharing a coarse mutant, so the id's own content is not isolated: 614.1, 614.1a, 614.10, 614.17c, 615.1, 117.3d, 500.2, 603.2, 603.6c, 704.2.
- 616.1 is `follows` while the trigger path drops a 616.1 choice (W4B-1).

## 4. Performance
- **Cause of the regression**: W4B-3. #251 added the per-slot scans; each iteration rebuilds `Store::regions`. Nothing else moved: every other bench is within 1% of the baseline.
- **Cheapest correct fix**: hoist `potential` out of the per-card loop, call `regions()` once per scan, walk the battlefield segment instead of 0..S.
- **Other per-slot or per-decision work**:
  1. `repl_index` and `trig_index` refresh is a full rebuild whenever dirty, and `chars::refresh` loops all S slots twice; `act` pulls `repl_index` once and `trig_index` twice per batch.
  2. `Matches::EMPTY` (about 4.2 KB) is built twice per batch (act.rs:446, trigger.rs:410); `Rows::EMPTY` on every batch off the fast path, and damage always leaves it (act.rs:250-254, 268).
  3. `sba::check` zeroes a `MAX_BODY` buffer before it reads the summary (sba.rs:95).
  4. `trigger::check_state` runs before every priority and scans the index's live entries; `on_stack` scans the trigger records per state entry; the `NO_CREATURES` condition scans every slot.
  5. `any_pending`, `rows_of` and `placing` scan the whole pending area per seat per trigger put; `batch_seen` scans it per candidate.
  6. `TriggerOrder` pushes a 336-byte zeroed frame per placement and uses none of it.
  7. `sba::open_legend` is S squared when a legend candidate exists.
- `trigger_wipe4` is still `waiting`: 36 triggers per seat stall on LKI rows (`LKI_ROWS = 3S/20`, store.rs:151).

## 5. Spec agreement
- **Agrees**: `StackWord` 64 and `DropTurn` 65 (03:256-257, events.toml:548, 636); `GameSetup` writes TURN, CONTROL, GAME, LIFE; `CeAdd` writes CE, TIMESTAMP; Resolve 56 B with `iter` and `aux` (04-frame-resolve.toml:4, 12, 14); `MODE` 0x3A and `TARGET_SHARE` 0xA1 in the overflow group (02:611, 674; gx-prog op/code.rs:392, 477); `check.py`: 3329/3329 ids homed, 0 problems.
- **Disagrees**: W4B-10.
- **Unconfirmed**: the folds' real write-sets for `StackWord` and `DropTurn` against `WRITES`; the Choose pick-set size (size.rs returns 24, 04 says 104); the Replace run layout.

## 6. Invariants and gate
- Gate: `gate: PASS`, 118 s, every step rc=0 (`gate.log`).
- Core crates: `#![no_std]` and `forbid(unsafe_code)` present; the `no-alloc` and `no-std` steps pass. The ratchet baseline lost 5 lines since 053ffec and gained none.
- Arming: every new gx-core test file calls `arm()` (cast_resolve 8, trigger_observe 12, sba_frame 6, turn_act 8, cast_announce 5, activate_mana 3 of 4, damage_batch 2 of 3). exec_ops has 24 tests and one `arm()` call; whether a helper arms the rest is unconfirmed.
- Tests that cannot fail: W4B-18 only.
- A broken change could pass through these gaps:
  1. No test covers a trigger effect meeting a choice, sorcery timing by step, a negative register across a suspension, or a second mana ability; W4B-1, 2, 4 and 5 all pass the gate.
  2. The bench never gates, so an 85x regression merged.
  3. The CR-cite check prints and passes (W4B-9).
  4. Nothing checks 04's frame table against the code.
  5. The ratchet is keyed by item, so a new panic path inside a listed function is invisible.

## 7. Readiness for wave 5
- **Combat**: the damage interface is ready (`exec::damage(src, to, n, combat)` through `act`, one batch, per-recipient prevention). Keyword results are missing (W4B-14); `declare_attackers` and `attackers_declared` are stubs; no summoning-sickness check for `{T}`.
- **Multiplayer**: APNAP placement and leaving mid-round hold. `placing` walks all layout seats, not live ones (control/trigger.rs:67-79); whether a departed seat's pending trigger is still put is unconfirmed. The LKI row capacity stalls on a large wipe.
- **Commander**: nothing yet. `castable` is hand-only (cast.rs:121-125), `commit` hard-codes the hand as the source zone (cast.rs:417), `locked_total` takes no increase (cast.rs:107-109), and no command-zone return replacement exists. The combat-only commander damage fold is in place.
- **`mana_potential` and `cast_cand`**: both are direct scans today. Turning them into views later means changing `castable`, the mana window, `x_max` and both listings together; W4B-3 and W4B-5 are that debt.
- **Mana-ability rule**: the 605.1a bit is supplied by whoever builds the program (`mana_bit` takes four booleans); nothing derives it from the ops until gx-compile exists.
- **Costly later**: the dead-register encoding (W4B-4); the missing stack-object kind (W4B-11); the trigger-stub resolve path separate from routines (W4B-1); cleanup priority (W4B-6); permanent spells have no resolution path (a card with no `Spell` cannot be cast).
- **Linked abilities**: no code in gx-core. LKI is written at pend; no op reads it yet.

## 8. Hygiene
- Scope words (`grep -F -f`, tracked files): no hit.
- Emails, home paths, addresses, host names: none.
- Real card names: scenarios/704/zero-life-loses.scn:9-11; scenarios/704/two-seats-lose-in-one-batch.scn:9-12. Basic land names also appear in crates/gx-prog/tests/table_names.rs:12-107 (a type table test; whether intended is unconfirmed).
- CR rule text, card text, other engines' code: none seen in the files read; not searched exhaustively (unconfirmed).
