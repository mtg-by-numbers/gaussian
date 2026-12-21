# The control protocol in TLA+

`Control.tla` states the control protocol of [04](../04-control-stack.md) as one action per row of the
control stream: which row may follow which, and what each row must carry. TLC checks it against eight
properties under small bounds and must find each of 23 seeded defects. The same actions are what a
recorded run of the engine will be checked against, row by row.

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
| `Control.tla` | the protocol state and its 65 actions, each a guard with named conjuncts and an effect |
| `MC.tla` | the rules-level state the rows do not carry (ghost variables), the properties, the fairness |
| `MC.cfg`, `MC-wide.cfg`, `MC-live.cfg` | the base bounds, four seats, the temporal check |
| [`tools/tla/run.py`](../../../tools/tla/run.py) | runs TLC: the base check, every seed, the mutation table; prints one table |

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
| `FramePush` | `FramePush_Turn`, `_Step`, `_Declare`, `_Priority`, `_Resolve`, `_Sba`, `_TriggerOrder`, `_Replace`, `_Cast` (a Cast or an Activate frame under an undo mark), `_Mana` (an Activate frame of a mana ability), `_Choose` |
| `FramePop` | `FramePop_Turn`, `_Step`, `_Declare`, `_Priority`, `_Resolve`, `_Sba`, `_TriggerOrder`, `_Replace`, `_Cast`, `_Mana`, `_Choose` |
| `FrameSet` on a Priority frame | `FrameSet_Depart`, `_Pass`, `_AllPassed`, `_Acted`, `_Flags`, `_Special`, `_LoopDone`, `_Quiet`, `_Unquiet` |
| `FrameSet` on a TriggerOrder frame | `FrameSet_Bound`, `FrameSet_Round` |
| `SetDecision` | `SetDecision` |
| `ChoiceMade` | `ChoiceMade_Keep`, `_Pass`, `_Act`, `_Order`, `_Entry`, `_Pick`, `_Withdrawn` |
| `PriorityTo` | `PriorityTo_Active`, `_Pass`, `_Actor`, `_HolderLeft` |
| `TurnBegin`, `StepBegin`, `StepEnd` | `TurnBegin`, `StepBegin`, `StepEnd` |
| `PushSpell`, `PushAbility` | `PushStack` (a cast or an activation), `PushAbility_Trigger` |
| `PopStack`, or a spell's move off the stack | `LeaveStack_Resolved`, `LeaveStack_Cease` |
| `CastCommitted` | `CastCommitted` |
| `TriggerPend` | `TriggerPend` |
| `TriggerPut` | `TriggerPut_Put`, `TriggerPut_Drop` |
| `SeatLeaves` | `SeatLeaves` |
| `TailOwed` | `TailOwed_Set`, `TailOwed_Clear` |
| `GameOver` | `GameOver` |
| `MarkOpen`, `MarkClose` | `MarkOpen`, `MarkClose` |
| a rollback to the undo mark (no row: the journal is cut) | `Rollback` |
| any other rules event | `Effect` |
| a concession (a session command, no row) | `Concede` |
| `SbaChecked`, a `FrameSet` on any other frame | none: not protocol state |

## Where each parameter comes from

An action's parameters are fields of its row or of the frame the row writes. The driver picks the action by
the row's kind, the kind of the top frame and, for `ChoiceMade`, the class of the action code.

<details>
<summary>Full numbers: parameters by action, 16 rows</summary>

| Action | Parameter | Read from |
|---|---|---|
| `SetDecision(seat, ans, kind, n)` | all four | the decision record the row writes: seat, answering seat, kind, count |
| `ChoiceMade_Act(class)` | `class` | the class of the row's action code: cast, activate, mana ability, special action |
| `ChoiceMade_Entry(e)` | `e` | the entry at the chosen index of the Replace frame's candidate list |
| `FramePush_Turn(a)` | `a` | the active seat of the pushed Turn frame |
| `FramePush_Cast(kind)` | `kind` | the pushed frame's kind, Cast or Activate |
| `FramePush_Replace(d)` | `d` | the decider in the pushed frame's body |
| `FramePush_Choose(s)` | `s` | the pushed frame's seat |
| `PriorityTo_*(s)` | `s` | the row's seat |
| `FrameSet_*(w)` on a Priority frame | `w` | the frame's four bytes after the write: pass counter, live seats, loop-done flag, quiet mark |
| `PushAbility_Trigger(s)`, `TriggerPut_Put(s)`, `TriggerPut_Drop(s)` | `s` | the controller in the row |
| `TriggerPend(s)` | `s` | the controller in the row |
| `SeatLeaves(s, cause)` | both | the row's seat and cause (lose, concede) |
| `LeaveStack_Cease(j)` | `j` | the stack position of the object the row names (the driver keeps object id to position) |
| `GameOver(w)` | `w` | the row's winners |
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

## Engine points

The engine's debug builds carry 1,906 named engine points; each makes one decision of the engine wrong. Most
are about costs, targets, combat or card text and are below this model. Those about the protocol are ready
seeds.

| Engine points | Count | Which |
|---|---|---|
| seeded here, found by TLC | 16 | the `point` rows of the seed table |
| expressible with the state the model has, not yet seeded | 11 | `departed-triggers-kept`, `concession-next-seat-leaves`, `last-seat-draws`, `all-leavers-win`, `leave-ends-game`, `untap-gives-priority`, `mana-ability-priority-to-active`, `mana-ability-check-deferred`, `reversal-passes-priority`, `zero-life-waits-for-empty-stack`, `triggers-wait-for-next-step` |
| need a property the model does not state | 1 | `stack-resolves-bottom-first` (the model resolves the top object by construction) |
| not expressible: the model has no such state | the rest | combat (`attack-triggers-after-priority`, `block-triggers-wait-for-damage`, `begin-combat-priority-to-next`), the turn plan (`active-leave-ends-turn`, the `end-turn-` points), mulligans, and every point about a cost, a target, mana or a card's text |

## What is loose, and what is left out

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

- The turn plan's inserted steps and extra turns; the cleanup step's own check and repeat (CR 514.3a), so in
  the model a state-based action or a trigger that arises in cleanup waits for the next step with priority.
- Replacement of `TurnBegin`, `StepBegin` or `CastCommitted` (a skipped step or turn), and Replace frames
  hosted by a Step, a Turn or a Cast frame.
- A trigger's own target and mode choices; a mana ability activated inside a cast's payment; nested undo marks.
- The draw for a mandatory loop (CR 733.4); "can't lose" effects; a seat controlled by another (CR 724).
- Capacity stalls and the refusals of `apply` (a stale tag, an index out of range).
- A game entered mid-turn by a scenario: the model starts at the mulligans.

## Run

```sh
python3 tools/tla/run.py                          # base check, then every seed
python3 tools/tla/run.py --mutations --liveness   # also the mutation table and the temporal check
python3 tools/tla/run.py --wide --coverage        # also four seats; states by action
python3 tools/tla/run.py --only stale             # one run by name
python3 tools/tla/test_run.py                     # the runner's own tests (no Java)
```

The runner needs Java 11 or newer. It fetches `tla2tools.jar` (release 1.7.4, sha256 pinned in the script)
into `$GX_TLA_TOOLS` when missing, works in `$GX_TLA_META` so TLC's state files stay out of the repository,
and exits 1 when the base check fails or a seed is not caught.
