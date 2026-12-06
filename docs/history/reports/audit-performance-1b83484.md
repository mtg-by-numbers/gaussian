# Structural performance review: main at 1b83484

| Field | Value |
|---|---|
| Kind | performance review |
| Target | main at [`1b83484`](https://github.com/mtg-by-numbers/gaussian/commit/1b83484) |
| Filed | 2026-11-29 12:05 UTC |
| Verdict | **13 structural proposals** |

**Verdict:** More than half of a pass-only transition (13,101 of 24,865 Ir) and 71% of a search step (34,999 of 49,187 Ir) is spent in `derive::pull`: it re-checks view freshness about seven times per decision and rebuilds every view over all S slots whenever any zone or turn event bumps a facet generation.

The proposals are being built; see the benchmark pages for current numbers.

All numbers are Callgrind Ir per unit at four seats, origin/main at 1b83484, differenced as `run.py` does. The suite run reproduced the committed baseline exactly (every row +0.00%). "est." marks an estimate; everything else is measured or read.

## Structural proposals, ranked by instructions saved per transition

Savings for P1 to P8 are non-overlapping and assume the rows above them have landed; standalone figures are given where they differ.

| id | severity | Path that pays | Bench and symbols | Cost now | Structural alternative | Saving (est.) | Touches | Risk |
|---|---|---|---|---|---|---|---|---|
| P1 | perf | `ce`, `chars`, `trig_index`, `repl_index` rebuilt over all S slots on any generation bump | `transition`: `trig_index::refresh` 1,720, `repl_index::refresh` 1,200, `ce::refresh` 950, `chars::refresh` 726 (0.06 to 0.09 calls per decision, so 8K to 19K per call). `search_mark`: `ce` 13,741, `chars` 9,691, `trig_index` 2,369 | 4,596 per transition; 25,801 per search step | Make refresh change-driven. `emit` appends touched slots to a dirty-slot list in `derived`. `ce` skips a moved slot that has no statics and no record. `chars` walks only listed slots. The two indexes unlink and relink the entries of slots whose `chars` entry changed, instead of memset plus a 640-slot scan. `chars` bumps its output generation only when an entry changed. | about 4,000 per transition; about 24,000 per search step | `derived` layout (dirty list and summary, about 100 to 200 B, a D8 ledger row); spec 03, 06, 07, 08; gx-state `emit` and `rollback`; gx-view | Incremental index bugs. `verify` (recompute from nothing) must be the oracle, and rollback must re-list restored slots. D4 holds, since `emit` still only marks. |
| P2 | perf | `sba_cand` rescans every slot | `sba_cand::refresh` 2,268 self plus `obj_bits` 1,721 (58 calls per decision, 640 per refresh), `legend_groups` two more S scans; about 44K per refresh | 4,003 per transition; 5,507 per search step; 88,257 per `cast_resolve` | For each dirty slot only, recompute `obj_bits` and flip its bits in the 23 sets. Keep a per-check population count for the summary. Redo legend groups only when a dirty slot is or was legendary. A library-to-hand move then changes nothing. | about 3,800 per transition; about 5,400 per search step | `derived` (23 counts); spec 09; gx-view `sba_cand.rs` | Low. Needs the dirty list from P1. |
| P3 | perf | Freshness is recomputed at every pull | `derive::pull` called 6.70 times per decision; `own_fresh` 16.57 calls at 104 each = 1,720; `pull` self 1,306; `check` 777 (116 per pull, lengths that are constants of the layout); `facts` 425; `takeable` 228 | 4,433 per transition (a fresh pull costs 570, measured in `legal`: 3 pulls = 1,710); about 3,400 per search step | One `stale: u16` view mask in `derived`. `emit` ORs a const `STALES[kind]`. `pull` is one load and test when clear. Layout checks move to const asserts. Generations stay for the decision tag. | about 3,700 per transition; about 3,000 per search step | `derived` (2 B); spec 03 "Incremental behaviour", 14; gx-state `emit` and `rollback`, gx-view `derive.rs` | Low. Rollback and blob import must set the mask. |
| P4 | perf | Legal list rebuilt at every posed decision | `legal::enumerate` 5,517: `cast::list` 3,231 (re-mins the hand per card; `potential` 1,006; `mana::plan` 230), `activate::list` called twice at 2,011; `activate::controlled` runs three times per enumerate, each a pull plus a battlefield walk | 3,859 per transition net of its pulls (1,658, counted in P3) | Build 05's designed `cast_cand` and `mana_potential` as per-seat views keyed on that seat's hand, pool, `TAPPED` and `chars` changes. A priority decision lists PASS plus the cached entries. Compute `controlled` once per enumerate at the least. | about 3,200 per transition | The `derived` regions exist (19,072 B reserved, unbuilt); spec 04, 05; gx-view, gx-core `legal`, `cast`, `activate` | Medium. A stale cache yields a wrong legal list; `nth` on a miss already exists as the check path. Real card text will raise the cost this replaces. |
| P5 | perf | Every frame byte write is a full `emit` | 8.73 emits per decision at about 365 each (`emit` self 203, fold 152). 3.79 `FrameSet`, 1.0 `SetDecision`, 1.0 `ChoiceMade`, 0.97 `PriorityTo`, 0.64 `FramePush`, about 0.3 `FramePop`: about 7.7 of 8.7 are control bookkeeping | 3,184 per transition; 4,189 per search step | (a) A control-only emit path for the six `CONTROL` kinds: no `Regions` build, no `Touched`, one generation bump. (b) Coalesce writes: Step sets pc and flags as two events; a pass is `ChoiceMade`, a 4-byte `FrameSet`, `PriorityTo`, a `LOOP_DONE` `FrameSet`, `SetDecision`. Target about 5 events at about 100. | about 1,800 per transition | Spec 03, 04 (D7); gx-state `emit/control.rs`; gx-core `control/*` | (a) low. (b) changes the `Full` log's event stream and chain hash, so golden replays move. |
| P6 | perf | `act` with no listener for the kind still runs four phases | 0.39 acts per decision (`StepBegin` 0.30, `TurnBegin`, `Draw`, discard): three pulls (`repl_index`, look-back, after-write), a 430 B `Matches` memcpy, a savepoint | 1,433 per act excluding pulls and the emit, plus 1,710 for three fresh pulls: about 3.1K per unlistened event | Keep `listened = repl.kinds | trig.kinds` as one u128. If the views are fresh and no row's kind is in it, emit directly. | 560 per transition after P3; 1,230 standalone | gx-core `act.rs` only | Low. Observers (`Observe`) must still be called. |
| P7 | perf | "Has a state trigger" recomputed at every priority | `trigger::check_state` 1,290: pull 669, `TrigIndex::live` 520 (copies the 80-byte live set, then scans it) | 621 per transition net of the pull; 1,000 at eight seats | A state-entry count in the `trig_index` header, kept by the build; the hook reads one word. | about 550 per transition | `derived` (2 B in `trig_index`); spec 08; gx-view, gx-core `trigger.rs` | Low. |
| P8 | perf | Per-slot summoning-sickness write at `TurnBegin` | `fold_turn_begin` 194 per decision = 6.4K per turn: two scans of all S slots (`clear_sick_save`, `clear_sick`), then `Touched.controlled` dirties every controlled permanent with `CONTROL_SINCE`, which `chars` reads, so `chars`, `trig_index`, `repl_index` and `sba_cand` all rebuild. It is one of the three refresh cascades per turn. | 194 direct; about 2,700 including its cascade | Stamp comparison: sick iff the slot's control-since turn equals `turn_no`, tested where it is used. `TurnBegin` writes no slot. | 190 after P1 and P2; about 2,700 standalone | Slot layout (a turn stamp in the reserve, or reuse `CONTROL_SINCE`), blob schema; spec 01, 10; gx-state, gx-view `chars` | Medium. Extra turns and control changes must restamp, and it bumps the blob schema. |
| P9 | perf | One-slot derive is O(S) | `derive_dirty1` 10,290 (17,440 at eight seats): `chars::refresh` self 8,409 for one tapped slot (scans 640 dirty masks, per-layer loops over all set words, `started.fill`) | 8,699 per one-slot refresh | The dirty list from P1; clear only what was used. | `derive_dirty1` to about 1,500 | As P1 | As P1. |
| P10 | perf | Undo record save and restore | `undo_16`: 1,030 per event. Under a mark `emit` is 421 against 285 without. Rollback is 580 per record: `read_header` 6 calls per record at 40, and `restore` round-trips the whole 64-byte slot through `slot_to_bytes` and `slot_from_bytes` | `search_mark` rollback 3,507 for 5 records | Record = store byte offset, length, prior bytes, with a trailing length so rollback walks backward once; restore is one copy; facets from a table by offset. | about 2,000 per search step; about 350 per undone event | Mark-buffer record format (store, D6); spec 03; gx-state `journal.rs`, `emit/marks.rs` | Medium. Byte-offset restore must keep the dirty marking the typed path gives. |
| P11 | perf | Fork copies dead bytes | `fork` 221,862 Ir (10,474 `perf`; 6,947 D1 misses), two whole-struct copies. Dead today: mark buffer 45,504 B with no mark open, frames above `used` (up to 3,840 B), unbuilt `mana_potential`, `cast_cand`, `seat_view` 19,584 B | 221,832 B | Region-aware fork: live prefix of the mark buffer and frames, built views only: about 153K B. With a slot high-water mark, about 125K B in a 400-card game. | about 69K Callgrind Ir and about 30% of the D1 misses per fork; `perf` instructions barely move | gx-search and gx-alloc fork routine; spec 14; no layout change | Low. A missed live region is a silent divergence; a fork-equals-copy test covers it. |
| P12 | perf | Placing triggers is quadratic | `trigger_wipe4` 2,663,481: `control::trigger::enumerate` self 521,489 (list rebuilt at each of 140 decisions), `trigger::run` self 280,358, `lki_find` 210,248 (288 linear scans of the LKI rows), `lowest_free` 126,432 (144 linear scans) | about 1.14M of 2.66M | Keep the remaining count in the `TriggerOrder` frame and list through `nth`; free-row search by word `trailing_zeros`; carry the LKI row in the match instead of re-finding it by image. | about 850K per wipe4 | `TriggerOrder` frame layout; spec 08; gx-core `control/trigger.rs`, gx-state `emit/triggers.rs` | Low to medium. |
| P13 | perf | Index regions zeroed per rebuild | `__memset` under `trig_index::refresh` 1,124 and `repl_index::refresh` 628 per transition (three fills each per rebuild); 50,968 per `cast_resolve` | 1,752 per transition | Subsumed by P1. As a stopgap, clear only the `n` used entries and touched bucket rows. | 1,600 standalone; 0 after P1 | gx-view | Low. |

Combined estimate for P1 to P8: `transition` from 24,865 to about 7,600. With P1 to P3 and P10, `search_mark` goes from 49,187 to about 14,000 to 16,000.

Answers to step 2, each place where work follows state size or is repeated per decision:
- **Proportional to S:** all five view refreshes; the `chars` dirty scan; `take_slots`; `fold_turn_begin`; `lki_find`; `lowest_free`; fork. Eight-seat confirmation: `search_mark` 78,052, `derive_dirty1` 17,440, `ce::refresh` self 21,707 against 10,927.
- **Repeated at every decision:** the freshness checks (6.7 pulls), the legal list, the state-trigger scan, the SBA summary pull, and `controlled` three times.
- **Proportional to the change:** `emit` folds, zone moves, mark saves, and frame writes (at a high constant).

## One transition (pass-only, four seats, 24,865)

By phase (inclusive):

| Phase | Ir | Notes |
|---|---:|---|
| `apply`: answer (`ChoiceMade`) | 397 | one emit |
| `apply`: `resume` (pass word `FrameSet`, `PriorityTo`) | 836 | two emits |
| `step::run` (1.30 calls) | 7,086 | `StepBegin` act 2,018; draw act 1,545 (0.03 calls, about 51K each); cleanup `sba::check` 1,382; `end_after` 918; emits 345; `give_priority` 250 |
| `turn::run` (0.36) | 2,066 | `TurnBegin` act 1,584 (0.03 calls, about 52K each) |
| `choose::run` (0.06) | 1,985 | discard act 1,536 |
| Hook before priority: `sba::check` (0.97) | 3,461 | `sba_cand` pull |
| Hook before priority: `trigger::hook` (0.97) | 1,290 | pull 669, `live` 520 |
| `LOOP_DONE` `FrameSet` and `SetDecision` | 737 | two emits |
| Pose: `legal::enumerate` | 5,517 | `cast::list` 3,231; `activate::list` twice 2,011 |
| `combat::attack::run` (0.09) | 674 | options 638 |
| `run_step` self, `frame_at`, `apply` self | 659 | |

By kind of work (sums to 24,865):

| Work | Ir | Share |
|---|---:|---:|
| View rebuilds: `sba_cand` 4,003, `trig_index` 1,720, `repl_index` 1,200, `ce` 950, `chars` 726 | 8,599 | 34.6% |
| Pull freshness and plumbing (`own_fresh`, `pull` self, `check`, `facts`, `takeable`) | 4,502 | 18.1% |
| Legal list, net of its pulls | 3,859 | 15.5% |
| `emit` and folds (8.73 events) | 3,184 | 12.8% |
| `act`'s own phases, net of pulls and emits (0.39 acts) | 559 | 2.2% |
| State-trigger check, net of pull | 621 | 2.5% |
| Frame handlers, dispatch, frame reads | 3,541 | 14.2% |

`act`'s four phases, per transition at 0.39 acts:

| Phase | Ir |
|---|---:|
| 1: replacement probe (`repl_index` pull) | 1,543 |
| 2: look-back pull | 263 |
| 3: emit rows | 464 |
| 4: after-write | 3,915 (pull 3,835) |
| Savepoint, `Matches` copy, self | about 480 |

The pulls carry the amortised rebuilds, because `act` is the first reader after a zone move.

## One search step (`search_mark`, four seats, 49,187)

| Work | Ir | Share |
|---|---:|---:|
| `ce::refresh` (400 `Program::statics` dyn calls per rebuild) | 13,741 | 27.9% |
| `chars::refresh` | 9,691 | 19.7% |
| `sba_cand::refresh` | 5,507 | 11.2% |
| `trig_index::refresh` | 2,369 | 4.8% |
| `repl_index` rebuild and pull freshness or plumbing | 3,691 | 7.5% |
| Legal list, net of pulls | 4,361 | 8.9% |
| `emit` under `Undo` (6.75 events; `PushSpell` 1,418) | 4,189 | 8.5% |
| Rollback (5 records) | 3,507 | 7.1% |
| Frame handlers (`cast::run`, `resume`, re-pose), bench loop | 2,131 | 4.3% |

- **`search_fork`** (234,468) is 221,848 of copy plus about 12.6K of `apply`.
- **`cast_resolve`** (547,693) is 221,848 of restore copy plus 325,845. Of the 325,845, view rebuilds are 227K (`sba_cand` 88K, `trig_index` 57K, `ce` 31K, `repl_index` 26K, `chars` 24.5K) and pull overhead about 31K.

## Item 4: what the reference's 17,823 buys, and the floor

From the comparison page only (I did not read dirac's code):
- dirac's figure includes legal-option generation over real compiled cards at every decision; gaussian's 24,865 lists stub cards.
- dirac's state is 42,576 B against gaussian's 221,832 B forked, so its fork is 4,590 Ir against 221,862.
- gaussian has what dirac lacks, the undo mark: 49,187 per action tried against dirac's 804,547 at a priority root.

The remaining 1.4 times is 7,042 Ir, and it is all in derive:
- 4,502 answers "is this view fresh" 6.7 times per decision.
- 8,599 is three S-proportional rebuild cascades per turn (`TurnBegin`, the draw, the cleanup discard) amortised over 32.9 decisions.
- Without those two, gaussian would sit near 11,800 (est.) on the same stub workload.

Floor for this design (est.): about 6,000 to 8,000 per posed pass decision with stub cards. A pass needs five control writes, two hook tests and a list; at about 100 per control write and a cached list that is roughly 2,000 of handlers, 500 of writes, 600 of listing, plus the amortised step and turn work. The residual tax the design keeps is D7's rule that every frame byte write is an event. Listing over real card text will add an amount I cannot estimate from this tree.

Not measured: the release build uses cargo's defaults (no `[profile]` in `Cargo.toml`), so LTO or one codegen unit might move the constants.

## Item 5: which of today's fixes cost the most, and whether recovered

I built and measured each merged commit (from `git archive`) between the two perf passes. The 691e753 row is from its committed baseline. The #263 delta includes #262, which I did not measure.

| Commit | `transition` | `search_mark` | `cast_resolve` | `trigger_wipe` | `legal` | `derive_dirty1` |
|---|---:|---:|---:|---:|---:|---:|
| 691e753 bench suite (baseline) | 58,509 | 277,379 | 1,204,525 | 2,220,733 | 8,680 | 105,670 |
| 6f9dfc9 #256 perf pass 1 | 29,261 | 73,063 | 681,015 | 1,630,287 | 7,371 | 9,616 |
| 7768729 #257 combat | 29,657 | 73,117 | 681,410 | 1,633,322 | 7,337 | 9,614 |
| ea93df5 #258 set registers | 29,858 | 73,429 | 683,076 | 1,640,216 | 7,337 | 9,634 |
| e530a33 #260 trigger, act, replacement fixes | 28,117 | 73,234 | 674,577 | 852,215 | 7,337 | 9,577 |
| 0616e9e #261 cast, activate, resolve fixes | 28,593 | 108,603 | 785,149 | 852,891 | 7,702 | 9,634 |
| 56c12ad #263 gx-state, gx-view fixes | 29,987 | 111,912 | 845,475 | 941,536 | 7,693 | 10,052 |
| 9440039 #264 leaving the game | 30,349 | 112,347 | 847,917 | 941,536 | 8,190 | 10,052 |
| 0ca4d6d #265 keywords, summoning sickness | 36,350 | 112,828 | 849,134 | 944,542 | 8,203 | 10,305 |
| 1b83484 #266 perf pass 2 | 24,865 | 49,187 | 547,693 | 854,732 | 5,796 | 10,290 |

- **#265 (keywords, summoning sickness)** cost the most on `transition`: +6,001 (+20%). Recovered by #266 (24,865 is below every earlier point). The per-slot write and its cascade remain in the structure (P8).
- **#261 (cast, activate, resolve fixes)** cost the most on search: `search_mark` +35,369 (+48%), `cast_resolve` +110,572 (+16%). Recovered by #266.
- **#263 (gx-state, gx-view fixes)**: `cast_resolve` +60,326, `trigger_wipe` +88,645, `transition` +1,394, `derive_dirty1` +418. Recovered except two rows: `trigger_wipe` ends 2,517 above its low at #260 (0.3%), and `derive_dirty1` is not recovered (10,290 against 9,616 after pass 1, +7%, from #263 and #265).
- **#257, #258, #264** cost 200 to 500 each on `transition`; #264 added 497 to `legal`. All recovered in aggregate.
- **#260** was itself a gain: `trigger_wipe` fell by 788K.
- `replace_choice` is flat throughout (51,392 to 51,468).

#266 is one commit, so I cannot say which of its parts recovered which fix. Both perf passes bought constants. The S-proportional rebuilds and per-decision re-checks that P1 to P4 target are still there, which is why each fix that added a view input or a slot write showed up multiplied.

## Files

The checkout is unchanged (`git status` clean; `target/` is the only thing written there). Everything else is in a scratch folder that is not committed:
- `bench.json`, `bench.log`: the suite run
- `*.out`: Callgrind files per bench and count
- `diff.py`, `edges.py`: differenced self, inclusive and caller-to-callee costs
- `hist.sh`, `hist.log`: the per-commit history

Code read for the proposals, under `crates/`:
- `gx-view/src/derive.rs`, `sba_cand.rs`, `ce.rs`, `chars.rs`, `trig_index.rs`, `repl_index.rs`
- `gx-state/src/event/emit/mod.rs`, `control.rs`, `marks.rs`, `triggers.rs`, `derived.rs`
- `gx-core/src/act.rs`, `trigger.rs`
- `gx-core/src/control/mod.rs`, `priority.rs`, `step.rs`, `cast.rs`, `activate.rs`, `sba.rs`, `env.rs`, `trigger.rs`
- `gx-bench/src/benches.rs`
