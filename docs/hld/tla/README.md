# The control protocol in TLA+

`Control.tla` states the control protocol of [04](../04-control-stack.md) as one action per row of the
control stream: which row may follow which, and what each row must carry. TLC checks it against eight
properties under small bounds and must find each of 23 seeded defects. The same actions check every
row of the engine's recorded runs: `Trace.tla` drives them from the rows ([Recorded runs](#recorded-runs)).

```mermaid
flowchart LR
  rows[("event rows")] --> control["Control.tla actions"]
  ghost["MC.tla ghost state"] --> tlc{"TLC"}
  control --> tlc
  seeds["seeded defects"] --> tlc
  tlc --> verdict["pass or counterexample"]
```

| File | Holds |
|---|---|
| `Control.tla` | the protocol state and its 79 actions, each a guard with named conjuncts and an effect |
| `MC.tla`; `MC.cfg`, `MC-wide.cfg`, `MC-live.cfg` | the rules-level state the rows do not carry (ghost variables), the properties, the fairness; the base bounds, four seats, the temporal check |
| [`tools/tla/run.py`](../../../tools/tla/run.py) | runs TLC: the base check, every seed, the mutation table; prints one table |
| `Trace.tla`, `Trace.cfg` | the trace driver: reads the lines of recorded runs, selects each line's action, takes it or records a refusal |
| [`tools/tla/project.py`](../../../tools/tla/project.py), [`validate.py`](../../../tools/tla/validate.py) | a recorded run becomes lines, one per action instance; a corpus is projected, TLC runs on its shards, the refused rows are printed by property, guard and action |

## How an action is written

Every action is `Guard /\ Effect`. A guard is an operator that gives conjunct `i` as a pair, its name and
its truth; `Holds` asks for all of them and the `Failed...` twin returns the names of those that fail, from
the same text. A trace driver that meets a row the spec refuses can so say which conjunct refused it.

```tla
G_PriorityTo_Pass(s, i) ==
  CASE i = 1 -> <<"AfterPass", mid.k = "pass.give">>                 \* P-WF
    [] i = 2 -> <<"NextLiveSeat", s = PassTo(mid.seat)>>             \* CR 117.3d, P-PRIO
PriorityTo_Pass(s) ==
  /\ Holds(LAMBDA i : G_PriorityTo_Pass(s, i), 2)
  /\ holder' = s
  /\ mid' = Idle
  /\ UNCHANGED <<frames, decision, active, stack, pending, held, left, tailOwed, over, mark>>
FailedPriorityTo_Pass(s) == Failed(LAMBDA i : G_PriorityTo_Pass(s, i), 2)
```

The loop before priority (CR 117.5) is the heart of the protocol. As actions, with the Priority frame on top:

```mermaid
flowchart TD
  top["Priority frame on top"] --> gone{"seat left?"}
  gone -- yes --> depart["FrameSet_Depart"] --> top
  gone -- no --> full{"all passed?"}
  full -- "yes, stack holds" --> resolve["FrameSet_AllPassed, FramePush_Resolve"]
  full -- "yes, stack empty" --> pop["FramePop_Priority"]
  full -- no --> due{"check due?"}
  due -- yes --> sba["FramePush_Sba"] --> top
  due -- no --> rows{"trigger waits?"}
  rows -- yes --> trig["FramePush_TriggerOrder"] --> top
  rows -- no --> done["FrameSet_LoopDone"] --> ask["SetDecision"]
```

One handler of the engine writes several rows. The variable `mid` says which rows the running handler still
owes (after a pass: the counter's `FrameSet`, then `PriorityTo`), so each row is one step and a missing or
reordered row is a refused step.

The protocol state is a function of the rows. No variable of `Control.tla` needs a guess when the actions are
driven from a recorded run, so a refused row has one cause. What the rows do not carry (a state-based action
is due, a seat is at a losing condition, which entries apply) lives in `MC.tla` and only limits which rows
the model offers.

## Event kinds and actions

The kinds are those of [`events.toml`](../spec/events.toml). A kind with several actions is written in
several places of the protocol; the action's suffix says where.

<!-- main-table -->
| Event kind | Actions in `Control.tla` |
|---|---|
| `FramePush` | `FramePush_Turn`, `_Step`, `_Declare`, `_Priority`, `_Resolve`, `_Sba`, `_SbaCleanup`, `_TriggerOrder`, `_TriggerOrderCleanup`, `_Replace`, `_Cast` (a Cast or an Activate frame under an undo mark), `_Mana` (an Activate frame of a mana ability or a special action), `_Choose` |
| `FramePop` | `FramePop_Turn`, `_Step`, `_Declare`, `_Priority`, `_Resolve`, `_Sba`, `_TriggerOrder`, `_Replace`, `_Cast`, `_Mana`, `_Choose` |
| `FrameSet` on a Priority frame | `FrameSet_Depart`, `_Pass`, `_AllPassed`, `_Acted`, `_Flags`, `_Special`, `_LoopDone`, `_LoopAgain`, `_Quiet`, `_Unquiet` |
| `FrameSet` on a TriggerOrder frame | `FrameSet_Bound`, `FrameSet_Round` |
| `FrameSet` of the seat a Choose or Replace frame asks | `FrameSet_Seat` |
| `SetDecision` | `SetDecision` |
| `ChoiceMade` | `ChoiceMade_Keep`, `_Mulligan`, `_Pass`, `_Act`, `_Mana`, `_Order`, `_Entry`, `_Pick`, `_Withdrawn` |
| `PriorityTo` | `PriorityTo_Active`, `_Pass`, `_Actor`, `_HolderLeft` |
| `TurnBegin`, `StepBegin`, `StepEnd` | `TurnBegin`, `StepBegin`, `StepEnd` |
| `PushSpell`, `PushAbility`, `CopyStack` | `PushStack` (a cast or an activation), `PushAbility_Trigger`, `PushCopy` |
| `PopStack`, or a spell's move off the stack | `LeaveStack_Resolved`, `LeaveStack_Cease`, `LeaveStack_Other` (countered, or moved by an effect) |
| `CastCommitted` | `CastCommitted` |
| `TriggerPend` | `TriggerPend` |
| `TriggerPut` | `TriggerPut_Put`, `TriggerPut_Drop`, `TriggerPut_Return` (a one-shot row, done unplaced) |
| `SeatLeaves` | `SeatLeaves` |
| `TailOwed` | `TailOwed_Set`, `TailOwed_Clear` |
| `GameOver` | `GameOver`, `GameOver_Effect` (an effect ends the game, or a loop no player can stop) |
| `SkipNext` that ends the turn or the combat phase | `SkipNext_End` |
| `MarkOpen`, `MarkClose` | `MarkOpen`, `MarkClose` |
| a rollback to the undo mark (no row: the journal is cut) | `Rollback` |
| any other rules event | `Effect`; `Note` for a bookkeeping row of an Sba pass (it performs nothing) |
| a concession (a session command, no row) | `Concede` |
| a call of the engine returns (no row) | `Return` |
| `SbaChecked`, a `FrameSet` on any other frame | none: not protocol state |

## Where each parameter comes from

An action's parameters are fields of its row or of the frame the row writes. The driver picks the action by
the row's kind, the kind of the top frame and, for `ChoiceMade`, the class of the action code.

<details>
<summary>Full numbers: parameters by action, 24 rows</summary>

| Action | Parameter | Read from |
|---|---|---|
| `SetDecision(seat, ans, kind, n)` | all four | the decision record the row writes: seat, answering seat, kind, count |
| `ChoiceMade_Act(class)` | `class` | the class of the row's action code: cast, activate, mana ability, special action |
| `ChoiceMade_Entry(e)` | `e` | the entry at the chosen index of the Replace frame's candidate list |
| `FramePush_Turn(a)` | `a` | the active seat of the pushed Turn frame |
| `FramePush_Step(n)` | `n` | the step id of the pushed Step frame (the engine's 0 to 11, plus one) |
| `FramePush_Declare(c)` | `c` | the pushed frame's kind: 1 attackers, 2 blockers, 3 combat damage |
| `FramePush_Mana(s)` | `s` | the pushed Activate frame's seat |
| `FrameSet_Seat(s)` | `s` | the frame's seat byte after the write |
| `FramePush_Cast(kind)` | `kind` | the pushed frame's kind, Cast or Activate |
| `FramePush_Replace(d)` | `d` | the decider in the pushed frame's body |
| `FramePush_Choose(s)` | `s` | the pushed frame's seat |
| `PriorityTo_*(s)` | `s` | the row's seat |
| `FrameSet_*(w)` on a Priority frame | `w` | the frame's four bytes after the write: pass counter, live seats, loop-done flag, quiet mark |
| `PushAbility_Trigger(s)`, `PushCopy(s)` | `s` | the controller in the row |
| `TriggerPut_Put(s)`, `TriggerPut_Drop(s)`, `TriggerPut_Return(s)` | `s` | the controller of the pending row the `TriggerPut` names (the driver keeps row to controller) |
| `TriggerPend(s)` | `s` | the controller in the pending record the row stages |
| `SeatLeaves(s, cause)` | both | the row's seat and cause (lose, concede) |
| `LeaveStack_Cease(j)`, `LeaveStack_Other(j)` | `j` | the stack position of the object the row names (the driver keeps object id to position) |
| `GameOver(w)`, `GameOver_Effect(w)` | `w` | the row's winners |
| `SkipNext_End(on)` | `on` | the row's flag: the ending begins, or is over |
| `Return(what)` | `what` | how the call returned: with a decision, or with the game over |
| `Concede(s)` | `s` | the session command's seat |
| every other action | none | the row's kind and the top frame's kind select it |

</details>

## Properties

Each property is one or more invariants of `MC.tla` (the temporal ones aside), held by the guard conjuncts
that carry its name in `Control.tla`. The rules are paraphrased; the ids are the Comprehensive Rules'.

<details>
<summary>Full numbers: properties, 8 rows</summary>

| Property | Says | Invariants | Main guards |
|---|---|---|---|
| P-PRIO | The seat asked is the one the rules name: the active seat after a step begins or an object resolves, the actor after a cast or an activation, the next seat in turn order after a pass (CR 117.3a to 117.3d). No seat is asked once all have passed in succession, and a round of passes ends only when all have (CR 117.4). | `PrioRight`, `PrioNotAllPassed`, `RoundSound` | `HolderIsActive`, `NextLiveSeat`, `TheActor`, `AllPassed`, the `Word` of `FrameSet_Pass` and `FrameSet_Depart` |
| P-SBA | No seat has priority while a state-based action is due; the check repeats until a pass performs nothing (CR 704.3, 117.5). | `SbaBeforePrio` | `FrameReady` (loop done), `NotQuiet`, the `Word` of `FrameSet_Flags`, `_Special`, `_Depart`, `_Quiet`, `_Unquiet` |
| P-TRIG | No seat has priority while a trigger waits; one round's puts are in APNAP order, each controller ordering its own; a trigger that arrives during a round waits for the next (CR 603.3, 603.3b). | `TrigBeforePrio`, `ApnapOrder` | `NothingPending`, `ApnapSeat`, `RoundNotBegun`, `PutOwed`, `RoundDone` |
| P-REPL | The affected seat chooses among the entries that apply, and an entry applies once to an event (CR 616.1, 616.1f, 614.5). | `ReplDecider`, `ReplOnce` | `RightSeat`, `AppliedOnce`, `DeciderLive` |
| P-LEAVE | A seat leaves once. No decision waits on a seat that left, or while an object or a trigger of a leaver remains, or while the rest of a departure is owed, or when one seat is left. The game ends once and names the seats left (CR 800.4a, 800.4d, 800.4h, 104.2a, 104.4a). | `LeaveOnce`, `AnswererLive`, `DeciderLive`, `LeaversCleared`, `TailFirst`, `GameEnds`, `OverOnce`, `OverRight` | `NotLeftYet`, `Answerer`, `SeatLive`, `LeaversGone`, `DepartureDone`, `NoTailOwed`, `TwoLive`, `OneSeatLeft`, `Winners` |
| P-OPT | A question has an option. A question the rules answer alone is not asked: one trigger is put unasked, one applicable entry applies unasked ([27](../27-decision-api.md), CR 603.3b, 616.1). | `Options` | `Options` (`PoseCount`), `Offered` |
| P-WF | The frame stack nests as [04](../04-control-stack.md)'s table allows, the decision belongs to the top frame, an open undo mark has its frame, one object resolves at a time. `TypeOK` and `GhostOK` check the model's own variables. | `TypeOK`, `GhostOK`, `WellFormed` | the first conjunct of every guard (which frame is on top, which row the handler owes) |
| P-PROG | The engine never stalls: every state but a finished game has a next row (deadlock check), a decision or the end of the game is always reached, and a handler writes all its rows (temporal, under weak fairness of the engine's actions). | `Progress`, `HandlersFinish` | `StepLeft`, `DeclareOwed`, `PriorityDone`, the handler order in `mid` |

</details>

P-OPT is exact for three kinds of question: ordering triggers, a replacement choice and a state-based
choice need two options. For a priority decision one option (pass) is legal. For the choices of a cast, a
Choose frame and a declaration the count comes from the cards, so the model asks only that it is at least
one.

## Seeded defects

A seed is a name in the constant `Defects`; with the name on, one guard or one effect takes the shape of a
past defect. The base check runs with the set empty. `point` marks a seed that is an engine point of the
same name in the engine's debug builds, `shape` one that has no engine point.

A concession is the departure most seeds use. Its rows, in order:

```mermaid
flowchart LR
  concede["Concede"] --> undo["Rollback, own cast"]
  undo --> leaves["SeatLeaves"]
  leaves --> owed["TailOwed 1"]
  owed --> rest["cease and drop rows"]
  rest --> clear["TailOwed 0"]
  clear --> last{"one seat left?"}
  last -- yes --> over["GameOver"]
  last -- no --> withdrawn["ChoiceMade, withdrawn"]
  over --> withdrawn
```

Three seeds carry issue numbers. `stale-seat-leaves` is #424: a seat staged to lose by an Sba pass concedes
while the pass waits on a choice, and the pass then writes its stale `SeatLeaves`. `leave-keeps-quiet` and
`leave-keeps-loop-done` have the shape #5908 and #2990 describe (a state-based check, and a trigger put,
one pass late after a concession). Both issues were closed as not reproduced on main, so these two seeds
re-introduce a described shape, not a defect that was fixed.

<details>
<summary>Full numbers: seeded defects, 23 rows</summary>

| Seed | From | What goes wrong | TLC reports | Trace length | Distinct states | Wall |
|---|---|---|---|---|---|---|
| `stale-seat-leaves` | #424 | an Sba pass writes `SeatLeaves` for a seat that conceded while the pass waited on a choice | caught: `LeaveOnce` | 26 | 7,869 | 3s |
| `leave-keeps-quiet` | #5908 | the departure step keeps the quiet mark: the state-based check is skipped once after a seat leaves | caught: `SbaBeforePrio` | 29 | 12,924 | 4s |
| `leave-keeps-loop-done` | #2990 | the departure step keeps the loop-done flag: neither the check nor the trigger put runs before the next priority | caught: `SbaBeforePrio` | 25 | 6,260 | 3s |
| `round-needs-an-extra-pass` | point | a round of passes needs one pass more than there are live seats | caught: `PrioNotAllPassed` | 32 | 20,163 | 5s |
| `empty-stack-ends-before-last-pass` | point | with the stack empty the step ends one pass early | caught: `RoundSound` | 26 | 7,972 | 3s |
| `pass-skips-seat` | point | a pass hands priority two seats on and counts two | caught: `PrioRight` | 23 | 4,740 | 3s |
| `cast-passes-priority` | point | after a cast the next seat receives priority, not the caster | caught: `PrioRight` | 29 | 12,277 | 4s |
| `resolve-passes-priority` | point | after a resolution the seat after the active seat receives priority | caught: `PrioRight` | 44 | 60,513 | 15s |
| `step-passes-priority` | point | a step gives priority to the seat after the active seat | caught: `PrioRight` | 19 | 3,322 | 3s |
| `passes-not-corrected` | shape | the pass counter is not lowered for a seat that passed and then left | caught: `RoundSound` | 35 | 29,026 | 7s |
| `sba-check-needs-stack` | point | state-based actions are checked only while the stack holds an object | caught: `SbaBeforePrio` | 19 | 3,416 | 2s |
| `sba-pass-not-repeated` | point | a pass that performed something still marks the frame quiet: the check does not repeat | caught: `SbaBeforePrio` | 23 | 5,073 | 3s |
| `triggers-wait-for-a-pass` | point | waiting triggers are put only once the holder has passed | caught: `TrigBeforePrio` | 19 | 3,289 | 2s |
| `trigger-during-put-joins-order` | point | a trigger that arrives during a round joins that round | caught: `ApnapOrder` | 24 | 5,471 | 4s |
| `replace-decider-active` | point | the active seat makes every replacement choice | caught: `ReplDecider` | 19 | 3,341 | 2s |
| `loaded-runs-lose-applied-sets` | point | an entry already applied to the event is offered and chosen again | caught: `ReplOnce` | 22 | 4,207 | 3s |
| `choice-stays-with-leaver` | point | a choice of a seat that left is still answered by that seat | caught: `AnswererLive` | 25 | 6,328 | 3s |
| `leaver-keeps-objects` | point | a leaver's objects stay on the stack and its triggers stay pending | caught: `LeaversCleared` | 24 | 5,195 | 3s |
| `game-goes-on` | point | the game does not end when one seat is left | caught: `GameEnds` | 14 | 1,779 | 2s |
| `two-left-ends-game` | point | the game ends while two seats are left | caught: `OverRight` | 7 | 117 | 1s |
| `one-option-order` | shape | a seat is asked to order one trigger | caught: `Options` | 19 | 3,368 | 3s |
| `one-candidate-replacement-asks` | shape | a replacement choice is asked with one entry left | caught: `Options` | 23 | 4,602 | 3s |
| `empty-pick-list` | shape | a Choose frame asks with no option | caught: `Options` | 41 | 49,808 | 15s |

</details>

## Mutations

A property that no change can break is decoration. Each row is one line of the spec edited in a copy (the
edit is in `tools/tla/run.py`), and what TLC then reports.

<details>
<summary>Full numbers: mutations, 24 rows</summary>

| Mutation | Property | The edit | TLC reports | Trace length |
|---|---|---|---|---|
| `push-priority-any-holder` | P-PRIO | `FramePush_Priority` no longer needs the holder to be the active seat | caught: `PrioRight` | 49 |
| `step-ends-before-all-pass` | P-PRIO | `FramePop_Priority` no longer needs every seat to have passed | caught: `RoundSound` | 17 |
| `loop-runs-after-all-passed` | P-PRIO | the loop before priority runs on though the round is complete | caught: `PrioNotAllPassed` | 32 |
| `ask-before-loop-is-done` | P-SBA | a priority decision no longer needs the loop-done flag | caught: `TrigBeforePrio` | 18 |
| `hook-ignores-quiet-mark` | P-SBA | the quiet-mark write also sets the loop-done flag | caught: `TrigBeforePrio` | 21 |
| `special-action-keeps-loop-done` | P-SBA | a special action no longer clears the loop-done flag | caught: `TrigBeforePrio` | 22 |
| `loop-skips-the-check` | P-SBA | the loop ends though a state-based action is due (the ghost guard of `M_LoopDone` in `MC.tla`) | caught: `SbaBeforePrio` | 19 |
| `loop-done-with-rows-pending` | P-TRIG | `FrameSet_LoopDone` no longer needs the pending rows gone | caught: `TrigBeforePrio` | 19 |
| `any-seat-puts-next` | P-TRIG | any seat with a row may put next | caught: `ApnapOrder` | 24 |
| `entry-chosen-again` | P-REPL | `ChoiceMade_Entry` accepts an applied entry | caught: `ReplOnce` | 22 |
| `any-seat-asked` | P-REPL | `SetDecision` accepts any seat | caught: `PrioRight` | 18 |
| `left-seat-leaves-again` | P-LEAVE | `SeatLeaves` accepts a seat that left | caught: `LeaveOnce` | 40 |
| `any-answerer` | P-LEAVE | `SetDecision` accepts any answering seat | caught: `AnswererLive` | 8 |
| `left-seat-asked` | P-LEAVE | `SetDecision` accepts a seat that left | caught: `DeciderLive` | 22 |
| `departure-ends-early` | P-LEAVE | `TailOwed_Clear` no longer needs the leaver's objects gone | caught: `Deadlock` | 31 |
| `handlers-run-while-tail-owed` | P-LEAVE | handlers run while the rest of a departure is owed | caught: `TailFirst` | 47 |
| `last-seat-is-asked` | P-LEAVE | handlers run with one seat left | caught: `GameEnds` | 14 |
| `game-over-twice` | P-LEAVE | `GameOver` may be written again | caught: `OverOnce` | 14 |
| `any-winners` | P-LEAVE | `GameOver` accepts any winners | caught: `OverRight` | 13 |
| `any-option-count` | P-OPT | `SetDecision` accepts any count | caught: `Options` | 2 |
| `choose-frame-anywhere` | P-WF | a Choose frame is pushed over any frame | caught: `WellFormed` | 2 |
| `resolve-pops-with-object` | P-WF | the Resolve frame pops with its object still on the stack | caught: `WellFormed` | 40 |
| `priority-frame-never-pops` | P-PROG | the Priority frame never pops | caught: `Deadlock` | 30 |
| `no-step-gives-priority` | P-PROG | no step gives priority | caught: `Progress` | 68 |

</details>

The three edits of `Control.tla` under P-SBA are reported through `TrigBeforePrio`: they skip the whole
loop, and the counterexample with a waiting trigger is as short as the one with a state-based action due.
`SbaBeforePrio` itself is broken by `loop-skips-the-check` and by four seeds.

Two guards hold some properties, and then one removal does not reach the invariant. Ending a departure
early (`departure-ends-early`) stalls at the next decision's own `LeaversGone` conjunct, so the deadlock
check reports it; the seed `leaver-keeps-objects` removes both and breaks `LeaversCleared`. A put by a seat
with no row stalls the same way, so the mutation `any-seat-puts-next` lets any seat with a row put.

## Bounds and numbers

TLC 2026.12.16 (a build of release 1.8.0), 4 workers, on a shared machine (load about 80 of 96 threads), breadth-first, deadlock check on.

| Config | Seats | Steps of a turn | Budget | States generated | Distinct | Depth | Wall |
|---|---|---|---|---|---|---|---|
| `MC.cfg` | 3 | 4 | 2 | 870,180 | 691,830 | 231 | 151s |
| `MC-wide.cfg` | 4 | 4 | 1 | 651,513 | 532,222 | 328 | 143s |
| `MC-live.cfg` | 3 | 4 | 1 | 64,828 | 53,350 | 217 | 62s |

- **Seats: 3** in the base check. Fewer cannot show APNAP order among non-active seats, a game that goes on
  after a seat leaves, or a pass counter corrected for a leaver. The wide check has 4, the game's own count.
- **Steps**: untap (no priority), main, attack (a declaration, then priority), cleanup (no priority): one
  step of each kind the protocol tells apart. Turns are not bounded: the state space is finite without it.
- **Budget: 2** optional events in one behaviour: an action other than a pass, a trigger, a state-based
  action coming due, a seat reaching a losing condition, a Replace or Choose frame, a question of a cast or
  a declaration. Every seed needs at most two. Concessions are free: any live seat may concede at any decision.
- **Trigger rows: 2** waiting at once (two controllers, or one controller ordering two). **Entries: 3** per
  replacement choice (the least that lets a chosen entry be offered again).
- **Growth**: at budget 1, from 3 seats to 4 the distinct states grow 10.0 times (53,350 to 532,222); at 3 seats, from budget 1 to 2 they grow 13.0 times (53,350 to 691,830). Four seats at budget 2 would by these ratios have about 7 million states: a run was stopped after 6 minutes at 970,266 distinct states and depth 59, with no violation.

The temporal check runs at budget 1. It checks `Progress` and `HandlersFinish` under weak fairness of the
engine's actions taken together; the players' answers and concessions are not fair, so a decision may wait
forever. At the base bounds (budget 2) the same two properties were checked once: no
violation, 691,830 distinct states, 18 minutes.

Every action of `MC.tla` fires in the base check. "States generated" is how often the action fired;
"distinct" counts the states it was first to reach, so the stuttering `M_Done` has none.

<details>
<summary>Full numbers: states by action in the base check, 69 rows</summary>

| Action | Distinct states | States generated |
|---|---|---|
| `MCInit` | 1 | 1 |
| `M_Act` | 4,464 | 4,596 |
| `M_Acted` | 2,580 | 3,324 |
| `M_AllPassed` | 2,265 | 2,265 |
| `M_Bound` | 2,130 | 2,130 |
| `M_CastCommitted` | 3,720 | 3,720 |
| `M_Cease` | 1,836 | 5,112 |
| `M_Concede` | 75,111 | 75,111 |
| `M_Depart` | 5,816 | 10,662 |
| `M_Done` | 0 | 45,271 |
| `M_Drop` | 120 | 189 |
| `M_EffectDue` | 2,007 | 6,677 |
| `M_EffectLosing` | 9,432 | 14,043 |
| `M_Entry` | 12,291 | 22,086 |
| `M_Flags` | 3,555 | 4,845 |
| `M_GameOver` | 63,792 | 63,843 |
| `M_Keep` | 93 | 165 |
| `M_LeaveStack` | 4,256 | 5,007 |
| `M_LoopDone` | 9,737 | 13,371 |
| `M_MarkClose` | 3,720 | 5,382 |
| `M_MarkOpen` | 2,628 | 2,628 |
| `M_Order` | 330 | 330 |
| `M_Pass` | 9,522 | 19,836 |
| `M_Pend` | 10,167 | 21,513 |
| `M_Perform` | 1,958 | 2,001 |
| `M_Pick` | 155 | 4,383 |
| `M_PopCast` | 1,802 | 3,720 |
| `M_PopChoose` | 41 | 1,404 |
| `M_PopDeclare` | 1,513 | 2,238 |
| `M_PopMana` | 1,544 | 1,662 |
| `M_PopPriority` | 3,412 | 3,444 |
| `M_PopReplace` | 5,418 | 7,362 |
| `M_PopResolve` | 3,354 | 5,169 |
| `M_PopSba` | 8,729 | 13,236 |
| `M_PopStep` | 11,162 | 11,501 |
| `M_PopTriggerOrder` | 1,269 | 1,824 |
| `M_PopTurn` | 2,799 | 2,799 |
| `M_PushCast` | 2,628 | 2,628 |
| `M_PushChoose` | 864 | 864 |
| `M_PushDeclare` | 2,019 | 2,154 |
| `M_PushMana` | 1,116 | 1,116 |
| `M_PushPriority` | 2,101 | 5,060 |
| `M_PushReplace` | 1,572 | 1,572 |
| `M_PushResolve` | 1,834 | 2,265 |
| `M_PushSba` | 4,105 | 4,260 |
| `M_PushStack` | 2,578 | 2,628 |
| `M_PushStep` | 11,097 | 11,097 |
| `M_PushTrigger` | 3,096 | 3,096 |
| `M_PushTriggerOrder` | 1,516 | 3,312 |
| `M_PushTurn` | 2,734 | 2,890 |
| `M_Put` | 2,470 | 3,096 |
| `M_Quiet` | 2,628 | 2,691 |
| `M_Rollback` | 283 | 6,552 |
| `M_Round` | 498 | 498 |
| `M_SeatLeaves` | 84,899 | 85,335 |
| `M_SetDecision` | 34,530 | 34,530 |
| `M_SetPass` | 9,522 | 9,522 |
| `M_Special` | 742 | 1,662 |
| `M_StepBegin` | 7,407 | 11,097 |
| `M_StepEnd` | 11,501 | 11,501 |
| `M_TailClear` | 83,124 | 83,547 |
| `M_TailSet` | 79,721 | 81,252 |
| `M_ToActive` | 1,643 | 4,788 |
| `M_ToActor` | 1,097 | 1,290 |
| `M_ToHolderLeft` | 824 | 1,932 |
| `M_ToNext` | 8,774 | 9,522 |
| `M_TurnBegin` | 2,734 | 2,734 |
| `M_Unquiet` | 0 | 222 |
| `M_Withdrawn` | 49,444 | 82,617 |

</details>

## Recorded runs

Every row of a recorded run is checked by TLC against the actions above. `tools/tla/project.py` turns a
run into lines, one per action instance; `Trace.tla` reads them, picks each line's action from its family
and the protocol state, and takes it when its guard holds. A line whose guard fails is a refused row, printed
with the names of the conjuncts that failed.

```mermaid
flowchart LR
  trace[("recorded run")] --> project["project.py"]
  project --> lines[("lines, ndjson")]
  lines --> driver["Trace.tla"]
  control["Control.tla actions"] --> driver
  driver --> tlc{"TLC"}
  tlc --> table["refused rows, by guard"]
```

There is no second copy of the next-state relation: the projector selects and never judges, and the
driver calls the same `X` and `FailedX` the model check uses. TLC never fails on a bad trace: each line has
one successor, and the last line read is counted against the file (`validate.py` fails a shard that was
not read to its end).

| Corpus | Runs | Rows | Checked in full | Adopted | Dropped | Refused rows (runs), first per run | Refused rows (runs), all |
|---|---:|---:|---:|---:|---:|---|---|
| soak (288 whole games, four seats) | 288 | 6,045,513 | 4,156,647 | 0 | 1,888,866 | 0 in 0 | 0 in 0 |
| scenarios | 4,080 | 807,813 | 484,674 | 119,896 | 203,243 | 3 in 3 | 3 in 3 |
| templates | 3,390 | 326,399 | 157,889 | 92,302 | 76,208 | 0 in 0 | 0 in 0 |
| relations (scenarios turned and padded) | 10,778 | 2,190,241 | 1,328,845 | 332,086 | 529,310 | 12 in 12 | 12 in 12 |
| wrong engines (831 engine points) | 1,448 | 295,224 | 179,929 | 45,260 | 70,035 | 71 in 71 | 106 in 71 |

The real engine's four corpora hold 9,369,966 rows, 6,128,055 of them checked in full. Its only refused
rows are one class: the Resolve frame of one ability pops while the ability is still on the stack
(`ObjectLeftStack` of `FramePop_Resolve`, CR 608.2n), 3 scenarios and their 12 relations. The soak, where
every call is the engine's own, has none. On the wrong engines 46 of 831 engine points have a refused trace
that the real engine does not share on the same scenario, 14 of the 16 that are seeds here among them.

### What a line is

A line has a family (`a`), a frame or cause kind (`k`), a seat (`s`), the Priority frame's word
(`p`, `l`, `d`, `q`), a count (`n`), the row's index and source line (`r`, `g`), how many rows it covers
(`c`) and whether a harness wrote it (`h`). The driver selects the action by the family, the top frame and
which rows the running handler still owes (`mid`).

<details>
<summary>Full numbers: line families, 22 rows</summary>

| Family | From | Selects |
|---|---|---|
| `Begin`, `End` | the trace's header and end line | the driver's own: a new run starts from the initial state |
| `Start`, `Push`, `Pop` | `FramePush`, `FramePop` | the `FramePush_` and `FramePop_` action of the frame's kind; a Step frame pushed in cleanup hosts `_SbaCleanup` and `_TriggerOrderCleanup` |
| `SetP` | `FrameSet` on a Priority frame | by `mid`: `FrameSet_Pass`, `_Acted`, `_Flags`, `_Special`, `_Quiet`; else by the frame: `_Depart`, `_AllPassed`, `_LoopAgain`, `_LoopDone`; `_Unquiet` when the frame is not on top |
| `SetT` | `FrameSet` of the TriggerOrder frame's bound | `FrameSet_Bound`, `FrameSet_Round` |
| `SetS` | `FrameSet` of a Choose or Replace frame's seat | `FrameSet_Seat` |
| `Ask` | `SetDecision` | `SetDecision` |
| `Ans` | `ChoiceMade` | by the class of the action code: `ChoiceMade_Pass`, `_Keep`, `_Mulligan`, `_Act`, `_Mana`, `_Order`, `_Entry`, `_Pick`, `_Withdrawn` |
| `Prio` | `PriorityTo` | by `mid`: `PriorityTo_Pass`, `_Actor`, `_Active`; else `_HolderLeft` |
| `TurnBegin`, `StepBegin`, `StepEnd` | the same kinds | the same actions; the row's seat and step are checked against the frame |
| `PushSpell`, `PushAbility`, `PushCopy` | `PushSpell`, `PushAbility`, `CopyStack` | `PushStack`, `PushAbility_Trigger`, `PushCopy` |
| `LeaveStack` | `PopStack`, or a `ZoneMove` of an object on the stack | `LeaveStack_Resolved` (the resolving object), `_Cease` (a leaver's), `_Other` |
| `CastCommitted`, `MarkOpen`, `MarkClose` | the same kinds; a mark under the action's own is dropped | the same actions |
| `Pend` | `TriggerPend` | `TriggerPend` |
| `Put`, `Drop` | `TriggerPut` by its cause | `TriggerPut_Put`, `_Drop`, `_Return` (a one-shot row) |
| `SeatLeaves`, `TailOwed`, `GameOver` | the same kinds | `SeatLeaves`, `TailOwed_Set`, `_Clear`, `GameOver`, `GameOver_Effect` |
| `Ending` | `SkipNext` that ends the turn or the combat phase | `SkipNext_End` |
| `Effect` | every other rules event; neighbours are one line | `Effect`, or `Note` for a bookkeeping row of an Sba pass |
| `Save`, `Undo`, `Rollback` | a rollback of the journal (see below) | the driver's snapshot and restore; `Rollback` |
| `Concede`, `Blocked` | a `leave` call; `Blocked` when it returned having written nothing | `Concede`; `Blocked` must fail `Concede` for the one reason a concession waits (another seat's open action) |
| `Ret` | a call's return | `Return` for a decision or the game's end |
| `Settle` | the scenario harness's settle call begins | the driver's own (see below) |
| `Unknown` | a kind the reader does not know | refused (`UnknownRow`) |

</details>

### Adopted, dropped, opaque

- **Checked in full**: every row inside the engine's own calls `step`, `apply`, `leave` and `start`, and
  the scenario harness's `settle` call, which runs the engine's own handlers. The soak is checked in full.
- **Adopted** (`h` 1): rows a harness wrote and that are no move of the game: a scenario's setup before
  play, an injected position, an op run directly, and anything written while no Game frame is at the bottom.
  The state takes the row's effect. Three things are still checked: a pop pops the top frame, a kind is
  known, and a question left by the call asks the seat its Choose or Replace frame names and has options.
- **Settle** (`h` 2): after an op the scenario harness reopens the loop before priority and withdraws the
  decision the op made stale. The driver has three steps of its own for it: the rest of a departure the op
  began may be written, the reopening write must be the frame's word with both loop marks clear, and a
  withdrawal needs a decision. Every other row of the call is checked in full.
- **Dropped**: rows that are not protocol state, by one table in `project.py`, each with its reason and
  counted.
- **Opaque**: the inside of a Cast or an Activate frame (its stages, payments and the undo marks under the
  action's own), of a Declare frame, of a Choose frame, of mulligans, and which entries a Replace frame
  offers. The frame is pushed and popped by the protocol; its body is not read.

<details>
<summary>Full numbers: dropped rows of the real engine's corpora, 8 rows</summary>

| Dropped | Rows |
|---|---:|
| a `FrameSet` of another frame's stage or registers (the spec infers each frame's stage from the rows that follow; it does not read the stage byte) | 2,082,139 |
| `SaveLine`: journal bookkeeping under an open undo mark | 359,246 |
| a `PushSpell` written and cut at once: the option listing asks whether a spell could be cast | 218,531 |
| `StackWord`: a stack object's targets and choice pools, card values | 24,470 |
| an undo mark opened under the action's own (a payment inside a cast) | 13,076 |
| `EmptyBatch`: a batch that wrote nothing | 87 |
| `SbaChecked`: the check read its flags | 65 |
| a `FrameSet` of the TriggerOrder frame's stage or held bit (not the round's bound) | 13 |

</details>

A frame's body is cut at 64 staged words in a recorded row. No action parameter lies past the cut: the
farthest the projector reads is the decider of a Replace frame, word 20 at four seats and word 40 at eight.

### Rollbacks

The journal is cut back at a rollback ([03](../03-events-journal.md)). The projector keeps every row it
cuts: each is checked in the order it was written, with a `Save` line before the first row a rollback will
cut and an `Undo` line at the rollback, where the driver restores the protocol state it saved. A rollback to
the action's own undo mark is the spec's `Rollback` (CR 734.1). So a wrong row inside an attempt that was
later undone is still refused. Two shapes are dropped and counted instead: a `PushSpell` written and cut at
once, and the undo marks under the action's own.

### What the recorded runs added

The spec was written from the design docs. The engine's runs showed where the documented protocol is
wider than the spec was; each row below widened one guard, kept its name and its property, and is not
explored by the model where the last column says so (a ghost guard of `MC.tla` keeps the model's bounds).

<details>
<summary>Full numbers: guards the recorded runs widened, 20 rows</summary>

| Guard (action) | Was | Now | Rule | In the model |
|---|---|---|---|---|
| `NextInTurnOrder`, now `ActiveLive` (`FramePush_Turn`) | the next seat in turn order | any live seat | CR 500.7: extra turns | turn order (ghost) |
| `StepLeft` (`FramePush_Step`) | the turn's next step | the step the row names | CR 103.8, 508.8, 510.4: steps a turn leaves out | in order (ghost) |
| `StepEnded` (`FramePop_Step`) | the step ended | or it never began | CR 614.10: a skipped step | ended only (ghost) |
| `StepAtBegin` (`StepBegin`) | a pushed step | or the cleanup step again | CR 514.3a | not explored |
| `StepGivesPriority` (`FramePush_Priority`) | not untap, not cleanup | cleanup too, once something happened in it | CR 514.3a | not explored |
| `DeclareDone` (`FramePush_Priority`, `PriorityTo_Active`) | a declaring step has declared | only the attack step must | CR 509.1 with nothing to declare | attack step only, as before |
| `AllPassed` (`FramePop_Priority`) | every seat passed | or the turn or combat is being ended | CR 725.1 | not explored |
| `EventPoint` (`Effect`) | a step's actions, a resolution, an Sba pass, a cast's choices | also the game's start, a turn between steps, a step's begin, a declaration, a Choose, Replace or TriggerOrder frame, the open loop | costs, mulligans, turn-based actions, hooks | the old points (ghost) |
| `PosingFrame` (`SetDecision`) | one kind per frame | a TriggerOrder frame also asks a put trigger's choices; a Declare frame also asks a choice; a resolution asks directly | CR 603.3d, 608.2 | one kind (ghost) |
| `RightSeat` (`SetDecision`) | mulligans in seat order; a cast asks its seat | any seat yet to keep; a cast or a resolution may ask another seat | CR 103.5, 700.2 | as before (ghost) |
| `FrameReady` (`SetDecision`) | a cast asks at its choices | a copy's frame and an activation also ask earlier | CR 707.10c, 602.2 | as before (ghost) |
| `Options` (`SetDecision`) | a mulligan decision has two options | one or two | a seat at zero cards can only keep | two (ghost) |
| `HostProposes` (`FramePush_Replace`) | a resolution, or an Sba pass at its choice | any frame that proposes an event batch; an Sba pass again for a later batch | [07](../07-replacement.md) | as before (ghost) |
| `DeciderLive`, now `DeciderSeat` (`FramePush_Replace`) | the decider is live | the decider is a seat; the question's own `SeatLive` and `Answerer` still hold | CR 800.4h | live (ghost) |
| `ControllerLive`, now `ControllerSeat` (`TriggerPend`) | a live seat | any seat; a leaver's row is dropped before the next decision (`LeaversGone`) | CR 800.4d | live (ghost) |
| `LeftSeat` (`TriggerPut_Drop`) | the row's seat left | or its trigger has no legal target, or a resolution removes it | CR 603.3d, 725.1a | a leaver's rows (ghost) |
| `DepartureDone` (`FramePop_Sba`) | no object and no row of a leaver | no object of a leaver; its rows go at the trigger hook | CR 800.4a | as before (ghost) |
| `ActionBegins`, `Committed`, `RefusedOrLeaving` (`MarkOpen`, `MarkClose`, `Rollback`) | a cast or an activation from a priority decision, or in a resolution | also a mana ability or a special action, and actions begun in a Choose, Replace or Declare frame | CR 605.3a, 116.2 | as before (ghost) |
| `ResolveOnTop`, now `HostOnTop` (`FramePush_Choose`) | over a Resolve frame | over any frame that can ask | [04](../04-control-stack.md) nesting | Resolve only (ghost) |
| `NotOver`, `TwoLive`, `NoTailOwed` (`LeaveStack_Resolved`, `FramePop_Resolve`) | handlers stop when the game ends or a departure's rest is owed | a resolution that made a seat lose still ends | CR 608.2n before CR 800.4a | as before (ghost) |

</details>

`Concede` no longer needs a pending decision (`AtDecision`): a scenario may concede between two calls. The
model still concedes only at a decision.

Thirteen actions exist only for recorded runs and the model never fires them: `ChoiceMade_Mulligan`,
`ChoiceMade_Mana`, `FramePush_SbaCleanup`, `FramePush_TriggerOrderCleanup`, `FrameSet_LoopAgain`,
`FrameSet_Seat`, `TriggerPut_Return`, `LeaveStack_Other`, `PushCopy`, `Note`, `SkipNext_End`,
`GameOver_Effect` and `Return`. Each needs state the model does not bound (redraws, the cleanup step's
repeat, copies, effects that end the turn or the game) or is the driver's bookkeeping. Their guards are
checked by the recorded runs alone.

### Run it

```sh
python3 tools/tla/validate.py --corpus soak=DIR --corpus scenarios=DIR   # the tables
python3 tools/tla/validate.py --corpus scenarios=DIR --resync            # every refusal of a run, not the first
python3 tools/tla/validate.py --corpus scenarios=DIR --strict            # exit 1 on a refused row
python3 tools/tla/project.py --stats TRACE.ndjson.gz                     # one run's counts
python3 tools/tla/test_project.py && python3 tools/tla/test_validate.py  # the tests
```

A corpus is a folder of traces in the recorder's decoded line shape. Runs are cut into shards of at most
200,000 lines, one seat count per shard, and at most 8 JVMs run at once. The soak's 6 million rows take
38 seconds of wall time in 22 shards; the largest JVM held 759 MiB. `Trace.tla` reads its lines with the
`Json` module of the CommunityModules release pinned in `run.py`. `test_validate.py` runs TLC on three
hand-written traces when Java and the jars are on the machine: the engine's round of priority is accepted, and
two wrong ones are refused at `AllPassed` and at `RightSeat`.

## Engine points

The engine's debug builds carry 1,906 named engine points; each makes one decision of the engine wrong. Most
are about costs, targets, combat or card text and are below this model. Those about the protocol are ready
seeds.

| Engine points | Count | Which |
|---|---|---|
| seeded here, found by TLC | 16 | the `point` rows of the seed table; the recorded runs of 14 of them are refused too |
| expressible with the state the model has, not yet seeded | 11 | `departed-triggers-kept`, `concession-next-seat-leaves`, `last-seat-draws`, `all-leavers-win`, `leave-ends-game`, `untap-gives-priority`, `mana-ability-priority-to-active`, `mana-ability-check-deferred`, `reversal-passes-priority`, `zero-life-waits-for-empty-stack`, `triggers-wait-for-next-step` |
| need a property the model does not state | 1 | `stack-resolves-bottom-first` (the model resolves the top object by construction) |
| not expressible: the model has no such state | the rest | combat (`attack-triggers-after-priority`, `block-triggers-wait-for-damage`, `begin-combat-priority-to-next`), the turn plan (`active-leave-ends-turn`, the `end-turn-` points), mulligans, and every point about a cost, a target, mana or a card's text |

The table is about the model. The recorded runs of the wrong engines are a second test of the same
guards: of the 831 engine points under the engine's control folder, 46 have a run with a refused row that
the real engine does not have on the same scenario. Among them are 10 of the 11 points of the second row
(not `zero-life-waits-for-empty-stack`), `stack-resolves-bottom-first`, and the combat and end-of-turn
points the last row names. Two seeds are not refused in their recorded runs: `sba-check-needs-stack`
(whether a state-based action is due is not in the rows) and `loaded-runs-lose-applied-sets` (which entries
applied is in the Replace frame's body, which the projector does not read).

Of the 85 points whose site is in the protocol's own files (priority, state-based actions, triggers,
replacement, departure, game, turn, step), 28 are refused. The other 57 are not, for these reasons:

| Why a point is not refused | Points |
|---|---:|
| not visible: the lines the spec reads are the same as the real engine's (the branch changes values only) | 8 |
| loose by design: an option count, a seat or a step that comes from the cards or the turn plan | 17 |
| loose by design: both engines take an allowed path (whether a state-based action, a trigger or a question exists is a value) | 30 |
| the difference is inside a scenario's harness call (adopted) | 2 |

## What is loose, and what is left out

This section is about the model (`MC.tla`): what it explores. `Control.tla` states more than the model
explores; [What the recorded runs added](#what-the-recorded-runs-added) lists it.

Loose (the frame exists so the stack stays well formed, its inside is not modelled):

- **Mulligans**: each live seat is asked once, in seat order, and keeps. No redraw, no bottom.
- **Combat**: one opaque Declare frame in the attack step asks the active seat and pops. No blockers, no
  damage steps, no combat triggers of their own.
- **Choose and Declare frames** may pop without asking, and a Choose frame may ask any number of times.
- **The Sba pass** asks about its batch as a whole and hosts at most one Replace frame.
- **Split departure**: only the bracket `TailOwed` 1, the rest's rows, a Replace frame that may ask while the
  rest is owed, `TailOwed` 0. The Sba pass's own departures write no `TailOwed`.
- **Effect** stands for every rules event. In an Sba frame any `Effect` marks the pass as having performed.

Left out:

- The turn plan's inserted and skipped steps and extra turns; the cleanup step's own check and repeat
  (CR 514.3a); a turn or a combat phase ended by an effect (CR 725). The recorded runs check these.
- Replace frames hosted by a Step, a Declare or a Cast frame; a trigger's own target and mode choices; a
  mana ability activated inside a cast's payment; copies on the stack. The recorded runs check these.
- Replacement of `TurnBegin`, `StepBegin` or `CastCommitted` by a Replace frame hosted by a Turn frame;
  nested undo marks (dropped from recorded runs too).
- "Can't lose" effects; a seat controlled by another (CR 724). The draw for a mandatory loop (CR 733.4) is
  an action for recorded runs only.
- Capacity stalls and the refusals of `apply` (a stale tag, an index out of range).
- A game entered mid-turn by a scenario: the model starts at the mulligans.

## Run

```sh
python3 tools/tla/run.py                          # base check, then every seed
python3 tools/tla/run.py --mutations --liveness   # also the mutation table and the temporal check
python3 tools/tla/run.py --wide --coverage        # also four seats; states by action
python3 tools/tla/run.py --only stale             # one run by name
python3 tools/tla/test_run.py                     # the runner's own tests (no Java)
python3 tools/tla/validate.py --corpus NAME=DIR   # recorded runs: see "Recorded runs"
```

The runner needs Java 11 or newer. It fetches `tla2tools.jar` (release 1.7.4, sha256 pinned in the script)
into `$GX_TLA_TOOLS` when missing, works in `$GX_TLA_META` so TLC's state files stay out of the repository,
and exits 1 when the base check fails or a seed is not caught.
