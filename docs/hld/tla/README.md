# The control protocol in TLA+

`Control.tla` states the control protocol of [04](../04-control-stack.md) as one action per row of the
control stream: which row may follow which, and what each row must carry. TLC checks it against eight
properties under small bounds and must find each of 27 seeded defects. The same actions check every
row of the engine's recorded runs: `Trace.tla` drives them from the rows ([Recorded runs](#recorded-runs)).

This spec was written from the engine's control flow, so it says what the engine does, and its seeded
defects measure nothing about bugs it would find. The modules written from the rules, each compared with
the engine and the other sources, are in [`rules/`](rules/) (how:
[`tools/tla/rules/README.md`](../../../tools/tla/rules/README.md)).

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
| `Control.tla` | the protocol state and its 78 actions, each a guard with named conjuncts and an effect |
| `MC.tla`; `MC.cfg`, `MC-b3.cfg`, `MC-order.cfg`, `MC-wide.cfg`, `MC-live.cfg` | the rules-level state the rows do not carry (ghost variables), the properties, the fairness; the base bounds, the deep and the ordering bounds, four seats, the temporal check |
| [`tools/tla/run.py`](../../../tools/tla/run.py) | runs TLC: the base, deep and ordering checks, every seed, the mutation table; prints one table |
| `Trace.tla`, `Trace.cfg` | the trace driver: reads the lines of recorded runs, selects each line's action, takes it or records a refusal |
| [`tools/tla/project.py`](../../../tools/tla/project.py), [`validate.py`](../../../tools/tla/validate.py) | a recorded run becomes lines, one per action instance; a corpus is projected, TLC runs on its shards, the refused rows are printed by property, guard and action |

## Terms of this folder

The pages of this folder use the [glossary](../../glossary.md)'s words (frame, decision, pass counter, undo
mark, tail-owed bit, event batch, APNAP order). The words below are this folder's own, or are used by a
design doc without a glossary row; each names the doc that uses it.

<details>
<summary>Terms of this folder: 11 rows</summary>

| Term | Meaning | Used by |
|---|---|---|
| quiet mark | the bit of a `Priority` frame that an `Sba` pass sets as it pops having performed nothing: the state-based check is not run again until a row clears it (CR 704.3) | [04](../04-control-stack.md) |
| loop-done flag | the bit of a `Priority` frame that says CR 117.5's loop (the state-based check, then the trigger put) has finished since the last row that could change its answer; a priority decision is posed only while it is set | [04](../04-control-stack.md), [13](../13-multiplayer.md) |
| decider | the seat a `Replace` frame names to choose among the entries that apply to an event (CR 616.1) | [07](../07-replacement.md) |
| answerer | the seat that answers a decision: the seat asked, or the next live seat in turn order when the seat asked has left (CR 800.4h) | [04](../04-control-stack.md), [13](../13-multiplayer.md) |
| rest of a departure | the rows a leaving seat still owes after its first batch, while the tail-owed bit is set (CR 800.4a) | [13](../13-multiplayer.md) |
| engine point | one named place in the engine that a debug build can switch to a deliberately wrong behaviour, so a scenario or a check can be shown to catch it | [16](../16-scenarios.md) |
| seeded defect (seed) | a name in the spec's `Defects` constant that gives one guard or effect the shape of a past defect or of an engine point; TLC must report it | this folder |
| mutation | one line of the spec edited in a copy, to show that a property can fail | this folder |
| ghost variable, ghost guard | a variable of `MC.tla` that holds rules-level state the rows do not carry (is a state-based action due, who has passed), and a conjunct over one; they limit what the model's environment offers and never feed a protocol variable | this folder |
| recorded run | one game or scenario written as a trace: every row of the `Full` journal in order, with the engine's calls and returns | this folder |
| refused row | a row of a recorded run whose action's guard fails in `Trace.tla`; printed with the conjuncts that failed | this folder |

</details>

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
<summary>Full numbers: parameters by action, 25 rows</summary>

| Action | Parameter | Read from |
|---|---|---|
| `SetDecision(seat, ans, kind, n)` | all four | the decision record the row writes: seat, answering seat, kind, count |
| `ChoiceMade_Act(class)` | `class` | the class of the row's action code: cast, activate, mana ability, special action |
| `ChoiceMade_Entry(e, by)` | `e` | the row's entry id when the Replace frame's candidate set holds it; else no entry (the answer declines, or names a choice that is not an entry) |
| every answer (`ChoiceMade_Keep(by)` to `_Pick(by)`) | `by` | the seat that sent the answer. The row does not carry it: a recorded run passes the decision's answerer, so `ByAnswerer` holds there by construction and only the model check tests it |
| `FramePush_Turn(a)` | `a` | the active seat of the pushed Turn frame |
| `FramePush_Step(n)` | `n` | the step id of the pushed Step frame (the engine's 0 to 11, plus one) |
| `FramePush_Declare(c)` | `c` | the pushed frame's kind: 1 attackers, 2 blockers, 3 combat damage |
| `FramePush_Mana(s)` | `s` | the pushed Activate frame's seat |
| `FrameSet_Seat(s)` | `s` | the frame's seat byte after the write |
| `FramePush_Cast(kind)` | `kind` | the pushed frame's kind, Cast or Activate |
| `FramePush_Replace(d, ev, ap)` | all three | the pushed frame's body: the decider; the event (its batch id and the cursor of the batch's row); the set of entries already applied to it |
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
| P-PRIO | The seat asked is the one the rules name: the active seat after a step begins or an object resolves, the actor after a cast or an activation, the next seat in turn order after a pass (CR 117.3a to 117.3d). No seat is asked once all have passed in succession, and a round of passes ends only when all have (CR 117.4). No seat has priority in the untap step (CR 502.4). | `PrioRight`, `PrioNotAllPassed`, `RoundSound`, `CounterIsPassed`, `PriorityStep` | `HolderIsActive`, `NextLiveSeat`, `TheActor`, `AllPassed`, `StepGivesPriority`, the `Word` of `FrameSet_Pass` and `FrameSet_Depart` |
| P-SBA | No seat has priority while a state-based action is due; the check repeats until a pass performs nothing (CR 704.3, 117.5); the triggers are put after the check. | `SbaBeforePrio`, `CheckBeforePut` | `FrameReady` (loop done), `NotQuiet`, the `Word` of `FrameSet_Flags`, `_Special`, `_Depart`, `_Quiet`, `_Unquiet` |
| P-TRIG | No seat has priority while a trigger waits; one round's puts are in APNAP order, each controller ordering its own; a trigger that arrives during a round waits for the next (CR 603.3, 603.3b). | `TrigBeforePrio`, `ApnapOrder` | `NothingPending`, `ApnapSeat`, `RoundNotBegun`, `PutOwed`, `RoundDone` |
| P-REPL | The affected seat chooses among the entries that apply, and an entry applies once to an event: a frame takes one answer, and the event's next frame carries what was applied (CR 616.1, 616.1f, 614.5). | `ReplDecider`, `ReplOnce` | `RightSeat`, `AppliedOnce`, `AppliedCarried`, `FrameReady` (one answer a frame) |
| P-LEAVE | A seat leaves once, and a concession removes the seat that conceded and undoes no other seat's open action. No decision waits on a seat that left, or while an object or a trigger of a leaver remains, or while the rest of a departure is owed (a replacement choice that the rest itself waits on aside), or when one seat is left. The answerer answers. The game ends once and names the seats left; seats that lose together leave together (CR 800.4a, 800.4d, 800.4h, 104.2a, 104.4a, 734.1). | `LeaveOnce`, `LeaverConcedes`, `BystanderMarkKept`, `LosersGathered`, `LosersTogether`, `AnswerByAnswerer`, `AnswererLive`, `DeciderLive`, `LeaversCleared`, `TailFirst`, `GameEnds`, `OverOnce`, `OverRight` | `NotLeftYet`, `DeparturePoint`, `NoBystanderMark`, `ByAnswerer`, `Answerer`, `SeatLive`, `LeaversGone`, `DepartureDone`, `NoTailOwed`, `TwoLive`, `OneSeatLeft`, `Winners` |
| P-OPT | A question has an option. A question the rules answer alone is not asked: one trigger is put unasked, one applicable entry applies unasked ([27](../27-decision-api.md), CR 603.3b, 616.1). A question that waits has an answer its answerer can give. | `Options`, `Answerable` | `Options` (`PoseCount`), `Offered` |
| P-WF | The frames of the turn nest in one way, and Choose, Replace and a mana ability's frame sit above a frame that can need them ([04](../04-control-stack.md)); the decision belongs to the top frame, an open undo mark has its frame, one object resolves at a time. `TypeOK` and `GhostOK` check the model's own variables. | `TypeOK`, `GhostOK`, `WellFormed` | the first conjunct of every guard (which frame is on top, which row the handler owes) |
| P-PROG | The engine never stalls: every state but a finished game has a next row (deadlock check), a decision or the end of the game is always reached, and a handler writes all its rows (temporal, under weak fairness of the engine's actions). | `Progress`, `HandlersFinish` | `StepLeft`, `DeclareOwed`, `PriorityDone`, the handler order in `mid` |

</details>

An invariant that only says again what one guard says adds no evidence beyond the guard's own mutation,
and one that holds only because a ghost guard keeps the model's environment in line is an assumption about
the engine, not a result. The fold says which is which.

<details>
<summary>Full numbers: how each invariant holds, 27 rows</summary>

| Invariant | Property | How it holds | Broken by |
|---|---|---|---|
| `PrioRight` | P-PRIO | proved from protocol guards (the ghost `expect` is written by the answers only) | `cast-passes-priority`, `resolve-passes-priority`, `step-passes-priority`, `push-priority-any-holder` |
| `PrioNotAllPassed` | P-PRIO | proved | `round-needs-an-extra-pass`, `loop-runs-after-all-passed` |
| `RoundSound` | P-PRIO | proved | `empty-stack-ends-before-last-pass`, `step-ends-before-all-pass` |
| `CounterIsPassed` | P-PRIO | proved (the frame's counter against the ghost set of seats that passed) | `pass-not-counted`, `pass-skips-seat`, `passes-not-corrected` |
| `PriorityStep` | P-PRIO | restates `StepGivesPriority` | `untap-gives-priority` |
| `SbaBeforePrio` | P-SBA | assumed: the ghost guards of `M_LoopDone` and `M_PopSba` (whether a state-based action is due is not in the rows) | 4 seeds, `loop-skips-the-check` |
| `CheckBeforePut` | P-SBA | assumed: the ghost guard of `M_PushTriggerOrder` | `hook-puts-before-the-check` |
| `TrigBeforePrio` | P-TRIG | proved | `triggers-wait-for-a-pass`, 4 mutations |
| `ApnapOrder` | P-TRIG | proved | `trigger-during-put-joins-order`, `any-seat-puts-next`, `any-seat-orders` (`MC-order.cfg`) |
| `ReplDecider` | P-REPL | restates `RightSeat` | `replace-decider-active`, `any-seat-asked` |
| `ReplOnce` | P-REPL | proved from `AppliedOnce` and `AppliedCarried` (the ghost keeps the event's true applied set) | `loaded-runs-lose-applied-sets`, `entry-chosen-again` |
| `LeaveOnce` | P-LEAVE | restates `NotLeftYet` | `stale-seat-leaves`, `left-seat-leaves-again` |
| `LeaverConcedes` | P-LEAVE | restates `DeparturePoint` | `concession-next-seat-leaves` |
| `BystanderMarkKept` | P-LEAVE | restates `NoBystanderMark` | `concession-undoes-another-seats-action` |
| `LosersGathered` | P-LEAVE | assumed: a ghost guard of `M_SeatLeaves` | `pass-removes-an-unstaged-seat` |
| `LosersTogether` | P-LEAVE | assumed: a ghost guard of `M_GameOver` | `last-loser-wins` |
| `AnswerByAnswerer` | P-LEAVE | restates `ByAnswerer` | `any-seat-answers` |
| `AnswererLive` | P-LEAVE | restates `Answerer` | `choice-stays-with-leaver`, `any-answerer` |
| `DeciderLive` | P-LEAVE | restates `SeatLive` | `left-seat-asked` |
| `LeaversCleared` | P-LEAVE | proved (two guards: the departure's end and the question's own) | `leaver-keeps-objects` |
| `TailFirst` | P-LEAVE | restates `NoTailOwed` | `handlers-run-while-tail-owed` |
| `GameEnds` | P-LEAVE | restates `TwoLive` | `game-goes-on`, `last-seat-is-asked` |
| `OverOnce` | P-LEAVE | restates `NotOver` | `game-over-twice` |
| `OverRight` | P-LEAVE | proved | `two-left-ends-game`, `any-winners` |
| `Options` | P-OPT | restates `Options` | 3 seeds, `any-option-count` |
| `Answerable` | P-OPT | proved (the count asked against the answers' own `Offered`) | `one-option-pick-refused` |
| `WellFormed` | P-WF | proved | `handler-runs-under-a-decision`, `resolve-pops-with-object` |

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
while the pass waits on a choice, and the pass then writes its stale `SeatLeaves` (the issue's second half,
the rest run again by the departure step, is not modelled). `leave-keeps-loop-done` has the shape #5908
and #2990 both describe: after a concession at a priority decision the state-based check, and the trigger
put, come one pass late. Both issues were closed as not reproduced on main, so the seed re-introduces a
described shape, not a defect that was fixed. `leave-keeps-quiet` is the neighbouring shape with no issue:
it needs a concession inside CR 117.5's loop, after a quiet pass.
`concession-undoes-another-seats-action` is #433: a concession rolled back every other seat's open cast.

<details>
<summary>Full numbers: seeded defects, 27 rows</summary>

| Seed | From | What goes wrong | TLC reports | Trace length | Distinct states | Wall |
|---|---|---|---|---|---|---|
| `stale-seat-leaves` | #424 | an Sba pass writes `SeatLeaves` for a seat that conceded while the pass waited on a choice | caught: `LeaveOnce` | 25 | 18,175 | 4s |
| `leave-keeps-quiet` | shape | the departure step keeps the quiet mark: the state-based check is skipped once after a seat leaves | caught: `SbaBeforePrio` | 28 | 26,981 | 5s |
| `leave-keeps-loop-done` | #5908, #2990 | the departure step keeps the loop-done flag: neither the check nor the trigger put runs before the next priority | caught: `SbaBeforePrio` | 25 | 17,787 | 4s |
| `round-needs-an-extra-pass` | point | a round of passes needs one pass more than there are live seats | caught: `PrioNotAllPassed` | 32 | 45,893 | 8s |
| `empty-stack-ends-before-last-pass` | point | with the stack empty the step ends one pass early | caught: `RoundSound` | 26 | 21,557 | 4s |
| `pass-skips-seat` | point | a pass hands priority two seats on and counts two | caught: `CounterIsPassed` | 21 | 11,880 | 3s |
| `cast-passes-priority` | point | after a cast the next seat receives priority, not the caster | caught: `PrioRight` | 29 | 30,339 | 5s |
| `resolve-passes-priority` | point | after a resolution the seat after the active seat receives priority | caught: `PrioRight` | 44 | 117,409 | 20s |
| `step-passes-priority` | point | a step gives priority to the seat after the active seat | caught: `PrioRight` | 19 | 9,266 | 2s |
| `passes-not-corrected` | shape | the pass counter is not lowered for a seat that passed and then left | caught: `CounterIsPassed` | 29 | 29,376 | 6s |
| `pass-not-counted` | shape | a pass does not raise the pass counter | caught: `CounterIsPassed` | 21 | 11,572 | 3s |
| `sba-check-needs-stack` | point | state-based actions are checked only while the stack holds an object | caught: `SbaBeforePrio` | 19 | 9,337 | 3s |
| `sba-pass-not-repeated` | point | a pass that performed something still marks the frame quiet: the check does not repeat | caught: `SbaBeforePrio` | 23 | 14,866 | 4s |
| `triggers-wait-for-a-pass` | point | waiting triggers are put only once the holder has passed | caught: `TrigBeforePrio` | 19 | 9,402 | 3s |
| `trigger-during-put-joins-order` | point | a trigger that arrives during a round joins that round | caught: `ApnapOrder` | 24 | 15,890 | 4s |
| `replace-decider-active` | point | the active seat makes every replacement choice | caught: `ReplDecider` | 8 | 225 | 1s |
| `loaded-runs-lose-applied-sets` | point | the next frame of an event starts with nothing applied: an entry already applied is offered and chosen again | caught: `ReplOnce` | 13 | 2,544 | 1s |
| `choice-stays-with-leaver` | point | a choice of a seat that left is still answered by that seat | caught: `AnswererLive` | 27 | 23,248 | 5s |
| `any-seat-answers` | shape | an answer is taken from a seat that is not the decision's answerer | caught: `AnswerByAnswerer` | 3 | 6 | 0s |
| `concession-next-seat-leaves` | point | a concession removes the seat after the one that conceded | caught: `LeaverConcedes` | 4 | 14 | 1s |
| `concession-undoes-another-seats-action` | #433 | a concession is accepted while another seat's cast is open, and rolls it back | caught: `BystanderMarkKept` | 24 | 15,757 | 3s |
| `leaver-keeps-objects` | point | a leaver's objects stay on the stack and its triggers stay pending | caught: `LeaversCleared` | 23 | 5,040 | 2s |
| `game-goes-on` | point | the game does not end when one seat is left | caught: `GameEnds` | 14 | 3,396 | 2s |
| `two-left-ends-game` | point | the game ends while two seats are left | caught: `OverRight` | 7 | 166 | 1s |
| `one-option-order` | shape | a seat is asked to order one trigger | caught: `Options` | 19 | 9,691 | 3s |
| `one-candidate-replacement-asks` | shape | a replacement choice is asked with one entry left | caught: `Options` | 16 | 5,460 | 2s |
| `empty-pick-list` | shape | a Choose frame asks with no option | caught: `Options` | 41 | 92,666 | 17s |

</details>

## Mutations

A property that no change can break is decoration. Each row is one line of the spec edited in a copy (the
edit is in `tools/tla/run.py`), and what TLC then reports. Four rows edit a ghost guard of `MC.tla`: they
show that an assumed invariant is not empty, not that the engine keeps it.

<details>
<summary>Full numbers: mutations, 30 rows</summary>

| Mutation | Property | The edit | TLC reports | Trace length |
|---|---|---|---|---|
| `push-priority-any-holder` | P-PRIO | `FramePush_Priority` no longer needs the holder to be the active seat | caught: `PrioRight` | 49 |
| `step-ends-before-all-pass` | P-PRIO | `FramePop_Priority` no longer needs every seat to have passed | caught: `RoundSound` | 17 |
| `loop-runs-after-all-passed` | P-PRIO | the loop before priority runs on though the round is complete | caught: `PrioNotAllPassed` | 32 |
| `ask-before-loop-is-done` | P-SBA | a priority decision no longer needs the loop-done flag | caught: `TrigBeforePrio` | 18 |
| `hook-ignores-quiet-mark` | P-SBA | the quiet-mark write also sets the loop-done flag | caught: `TrigBeforePrio` | 21 |
| `special-action-keeps-loop-done` | P-SBA | a special action no longer clears the loop-done flag | caught: `TrigBeforePrio` | 22 |
| `loop-skips-the-check` | P-SBA | the loop ends though a state-based action is due (the ghost guard of `M_LoopDone` in `MC.tla`) | caught: `SbaBeforePrio` | 19 |
| `hook-puts-before-the-check` | P-SBA | the trigger hook runs though a state-based action is due (the ghost guard of `M_PushTriggerOrder` in `MC.tla`) | caught: `CheckBeforePut` | 19 |
| `untap-gives-priority` | P-PRIO | the untap step gives priority | caught: `PriorityStep` | 14 |
| `any-seat-orders` | P-TRIG | any seat with two rows is asked to order them (`MC-order.cfg`) | caught: `ApnapOrder` | 21 |
| `loop-done-with-rows-pending` | P-TRIG | `FrameSet_LoopDone` no longer needs the pending rows gone | caught: `TrigBeforePrio` | 19 |
| `any-seat-puts-next` | P-TRIG | any seat with a row may put next | caught: `ApnapOrder` | 24 |
| `entry-chosen-again` | P-REPL | `ChoiceMade_Entry` accepts an applied entry | caught: `ReplOnce` | 13 |
| `any-seat-asked` | P-REPL | `SetDecision` accepts any seat | caught: `ReplDecider` | 8 |
| `left-seat-leaves-again` | P-LEAVE | `SeatLeaves` accepts a seat that left | caught: `LeaveOnce` | 40 |
| `any-answerer` | P-LEAVE | `SetDecision` accepts any answering seat | caught: `AnswererLive` | 8 |
| `left-seat-asked` | P-LEAVE | `SetDecision` accepts a seat that left | caught: `DeciderLive` | 22 |
| `pass-removes-an-unstaged-seat` | P-LEAVE | the Sba pass removes a seat it did not find at a losing condition (a ghost guard of `M_SeatLeaves`) | caught: `LosersGathered` | 18 |
| `last-loser-wins` | P-LEAVE | the game ends inside the pass before every loser has left (a ghost guard of `M_GameOver`) | caught: `LosersTogether` | 25 |
| `departure-ends-early` | P-LEAVE | `TailOwed_Clear` no longer needs the leaver's objects gone | caught: `Deadlock` | 24 |
| `handlers-run-while-tail-owed` | P-LEAVE | handlers run while the rest of a departure is owed | caught: `TailFirst` | 17 |
| `last-seat-is-asked` | P-LEAVE | handlers run with one seat left | caught: `GameEnds` | 14 |
| `game-over-twice` | P-LEAVE | `GameOver` may be written again | caught: `OverOnce` | 13 |
| `any-winners` | P-LEAVE | `GameOver` accepts any winners | caught: `OverRight` | 12 |
| `any-option-count` | P-OPT | `SetDecision` accepts any count | caught: `Options` | 16 |
| `handler-runs-under-a-decision` | P-WF | handlers run while a decision waits for its answer | caught: `WellFormed` | 28 |
| `resolve-pops-with-object` | P-WF | the Resolve frame pops with its object still on the stack | caught: `WellFormed` | 40 |
| `one-option-pick-refused` | P-OPT | a pick with one option is not accepted | caught: `Answerable` | 23 |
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

TLC 2026.12.16 (a build of release 1.8.0), 4 workers, on a shared machine (load 40 to 140 on 128 threads), breadth-first, deadlock check on.

| Config | Seats | Steps of a turn | Budget | Trigger rows | States generated | Distinct | Depth | Wall |
|---|---|---|---|---|---|---|---|---|
| `MC.cfg` | 3 | 4 | 2 | 2 | 1,492,629 | 1,134,765 | 228 | 222s |
| `MC-b3.cfg` | 3 | 1 | 3 | 0 | 2,713,063 | 2,004,956 | 144 | 328s |
| `MC-order.cfg` | 2 | 1 | 3 | 3 | 166,808 | 124,186 | 92 | 18s |
| `MC-wide.cfg` | 4 | 4 | 1 | 2 | 1,295,005 | 1,033,818 | 324 | 266s |
| `MC-live.cfg` | 3 | 4 | 1 | 2 | 105,960 | 84,922 | 214 | 91s |

- **Seats: 3** in the base check. Fewer cannot show APNAP order among non-active seats, a game that goes on
  after a seat leaves, or a pass counter corrected for a leaver. The wide check has 4, the game's own count.
- **Steps**: untap (no priority), main, attack (a declaration, then priority), cleanup (no priority): one
  step of each kind the protocol tells apart. Turns are not bounded: the state space is finite without it.
  The deep and the ordering checks have a turn of one step (main), so a third optional event fits.
- **Budget: 2** optional events in one behaviour: an action other than a pass, a trigger, a state-based
  action coming due, a seat reaching a losing condition, a Replace or Choose frame, a question of a cast or
  a declaration. Every seed needs at most two. Concessions are free: any live seat may concede at any decision.
- **The deep check** (`MC-b3.cfg`: budget 3, no trigger rows) reaches what two events cannot: a seat loses
  inside a resolution, its object leaves the stack and the Resolve frame pops while the rest of the
  departure is owed (first at depth 43), and a replacement choice is posed above that resolution with the
  leaver's object still on the stack (depth 45). **The ordering check** (`MC-order.cfg`: 2 seats, budget 3,
  3 trigger rows) reaches a seat ordering two triggers while the other seat's row waits; at the base bounds
  that never happens, and "each controller orders its own" was unchecked there.
- **Trigger rows: 2** waiting at once (two controllers, or one controller ordering two). **Entries: 3** per
  replacement choice (the least that lets a chosen entry be offered again).
- **Growth**: at budget 1, from 3 seats to 4 the distinct states grow 12.2 times (84,922 to 1,033,818); at
  3 seats, from budget 1 to 2 they grow 13.4 times (84,922 to 1,134,765). Four seats at budget 2 would by
  these ratios have about 14 million states and was not run.

The temporal check runs at budget 1. It checks `Progress` and `HandlersFinish` under weak fairness of the
engine's actions taken together; the players' answers and concessions are not fair, so a decision may wait
forever. At the base bounds (budget 2) the same two properties were checked once by hand on this spec: no
violation, 1,134,765 distinct states, 26 minutes.

Every action of `MC.tla` but one fires in the base check. `M_EventOver` does not: it ends a replacement
event whose host can propose no frame any more, which needs two departures while a rest waits on a choice,
and with three seats the second departure ends the game (the four-seat check deadlocks at depth 13 without
it). "States generated" is how often the
action fired; "distinct" counts the states it was first to reach, so the stuttering `M_Done` has none.

<details>
<summary>Full numbers: states by action in the base check, 71 rows</summary>

| Action | Distinct states | States generated |
|---|---|---|
| `MCInit` | 1 | 1 |
| `M_Act` | 6,024 | 6,156 |
| `M_Acted` | 3,252 | 4,104 |
| `M_AllPassed` | 3,153 | 3,153 |
| `M_Bound` | 3,408 | 3,408 |
| `M_CastCommitted` | 4,834 | 4,896 |
| `M_Cease` | 2,180 | 5,922 |
| `M_Concede` | 128,193 | 128,193 |
| `M_Depart` | 6,905 | 12,210 |
| `M_Done` | 0 | 82,708 |
| `M_Drop` | 174 | 513 |
| `M_EffectDue` | 2,353 | 7,942 |
| `M_EffectLosing` | 11,378 | 16,321 |
| `M_Entry` | 45,630 | 45,630 |
| `M_EventOver` | 0 | 0 |
| `M_Flags` | 4,779 | 6,405 |
| `M_GameOver` | 114,873 | 115,083 |
| `M_Keep` | 198 | 354 |
| `M_LeaveStack` | 4,027 | 5,391 |
| `M_LoopDone` | 11,148 | 14,625 |
| `M_MarkClose` | 4,896 | 7,344 |
| `M_MarkOpen` | 3,408 | 3,408 |
| `M_Order` | 330 | 330 |
| `M_Pass` | 10,860 | 22,788 |
| `M_Pend` | 11,808 | 25,602 |
| `M_Perform` | 1,889 | 2,295 |
| `M_Pick` | 192 | 17,109 |
| `M_PopCast` | 2,183 | 4,896 |
| `M_PopChoose` | 24 | 1,404 |
| `M_PopDeclare` | 1,796 | 3,123 |
| `M_PopMana` | 1,927 | 2,052 |
| `M_PopPriority` | 2,818 | 3,522 |
| `M_PopReplace` | 34,948 | 93,420 |
| `M_PopResolve` | 3,396 | 5,337 |
| `M_PopSba` | 16,446 | 52,827 |
| `M_PopStep` | 11,495 | 11,807 |
| `M_PopTriggerOrder` | 1,993 | 2,604 |
| `M_PopTurn` | 2,934 | 2,934 |
| `M_PushCast` | 3,804 | 3,804 |
| `M_PushChoose` | 864 | 864 |
| `M_PushDeclare` | 2,840 | 3,015 |
| `M_PushMana` | 1,506 | 1,506 |
| `M_PushPriority` | 2,486 | 5,954 |
| `M_PushReplace` | 6,936 | 12,066 |
| `M_PushReplaceNext` | 30,330 | 30,330 |
| `M_PushResolve` | 2,611 | 3,153 |
| `M_PushSba` | 5,296 | 5,436 |
| `M_PushStack` | 3,754 | 3,804 |
| `M_PushStep` | 11,223 | 11,223 |
| `M_PushTrigger` | 3,876 | 4,374 |
| `M_PushTriggerOrder` | 2,791 | 4,092 |
| `M_PushTurn` | 2,929 | 3,130 |
| `M_Put` | 3,286 | 3,876 |
| `M_Quiet` | 3,156 | 3,279 |
| `M_Rollback` | 348 | 8,904 |
| `M_Round` | 498 | 498 |
| `M_SeatLeaves` | 140,443 | 143,181 |
| `M_SetDecision` | 60,693 | 60,693 |
| `M_SetPass` | 10,860 | 10,860 |
| `M_Special` | 933 | 2,052 |
| `M_StepBegin` | 6,575 | 11,223 |
| `M_StepEnd` | 11,807 | 11,807 |
| `M_TailClear` | 139,568 | 140,253 |
| `M_TailSet` | 112,302 | 116,376 |
| `M_ToActive` | 610 | 2,895 |
| `M_ToActor` | 1,427 | 1,626 |
| `M_ToHolderLeft` | 899 | 2,214 |
| `M_ToNext` | 9,780 | 10,860 |
| `M_TurnBegin` | 2,662 | 2,929 |
| `M_Unquiet` | 1 | 222 |
| `M_Withdrawn` | 81,818 | 140,313 |

</details>

## Recorded runs

Every row of a recorded run is checked by TLC against the actions above. `tools/tla/project.py` turns a
run into lines, one per action instance; `Trace.tla` reads them, picks each line's action from its family
and the protocol state, and takes it when its guard holds. A line whose guard fails is a refused row, printed
with the names of the conjuncts that failed.

There is no second copy of the next-state relation: the projector selects and never judges, and the
driver calls the same `X` and `FailedX` the model check uses. TLC never fails on a bad trace: each line has
one successor, and the last line read is counted against the file (`validate.py` fails a shard that was
not read to its end).

<!-- main-table -->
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
that the real engine does not share on the same scenario, 15 of the 17 that are seeds here among them.

### What a line is

A line has a family (`a`), a frame or cause kind (`k`), a seat (`s`), the Priority frame's word
(`p`, `l`, `d`, `q`), a count (`n`), the row's index and source line (`r`, `g`), how many rows it covers
(`c`) and whether a harness wrote it (`h`). A Replace frame's push also carries its event (`n`: the batch
id and the cursor of the batch's row) and the entries already applied (`x`); an answer on a Replace frame
carries the entry chosen. The driver selects the action by the family, the top frame and which rows the
running handler still owes (`mid`).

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
| `Unknown` | a row the decoder could not name, a kind outside `events.toml`, a control-stream kind (groups `control`, `choice`, `stack`) with no handler and no drop reason, or a line of an unknown type | refused (`UnknownRow`), and `validate.py` fails |

</details>

### Adopted, dropped, opaque

- **Checked in full**: every row inside the engine's own calls `step`, `apply`, `leave` and `start`, and
  the scenario harness's `settle` call, which runs the engine's own handlers. The soak is checked in full.
- **Adopted** (`h` 1): rows a harness wrote and that are no move of the game: a scenario's setup before
  play, an injected position, an op run directly, and anything written while no Game frame is at the bottom.
  "Setup before play" includes the engine's own `step` calls before a scenario's play note (its
  mulligan decisions). The state takes the row's effect. Three things are still checked: a pop pops the
  top frame, a kind is known, and a question left by the call asks the seat its Choose or Replace frame
  names and has options. Nothing else is: a review wrote a seat leaving twice, the game ending twice, a
  game over with no winner while two seats play, and priority to a seat that had just left into adopted
  rows of two scenarios, and each run validated with no refused row. Departures made by a scenario's op
  are in this class; the soak has no adopted row.
- **Settle** (`h` 2): after an op the scenario harness reopens the loop before priority and withdraws the
  decision the op made stale. The driver has three steps of its own for it: the rest of a departure the op
  began may be written, the reopening write must be the frame's word with both loop marks clear, and a
  withdrawal needs a decision. Every other row of the call is checked in full.
- **Dropped**: rows that are not protocol state, by one table in `project.py`, each with its reason and
  counted.
- **Opaque**: the inside of a Cast or an Activate frame (its stages, payments and the undo marks under the
  action's own), of a Declare frame, of a Choose frame, of mulligans, and how many entries a Replace frame
  offers. The frame is pushed and popped by the protocol; its body is not read, but for a Replace frame's
  decider, event and applied entries.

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
farthest the projector reads is the cursor of a Replace frame's event, word 26 at four seats and word 46 at
eight. The applied sets of a Replace frame's waiting runs lie after its staged rows and can pass the cut;
no action reads them.

### Rollbacks

The journal is cut back at a rollback ([03](../03-events-journal.md)). The projector keeps every row it
cuts: each is checked in the order it was written, with a `Save` line before the first row a rollback will
cut and an `Undo` line at the rollback, where the driver restores the protocol state it saved. A rollback to
the action's own undo mark is the spec's `Rollback` (CR 734.1). So a wrong row inside an attempt that was
later undone is still refused. Two shapes are dropped and counted instead: a `PushSpell` written and cut at
once, and the undo marks under the action's own.

### What the recorded runs added

The spec was written from the design docs. The engine's runs showed where the documented protocol is
wider than the spec was; each row below widened one guard, which kept its name, and is not explored by
the model where the last column says so (a ghost guard of `MC.tla` keeps the model's bounds). A widened
guard does not always still check the property its tag names: "What the widened guards no longer check",
below, lists the ones that do not.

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
| `NotOver`, `TwoLive`, `NoTailOwed` (`LeaveStack_Resolved`, `FramePop_Resolve`) | handlers stop when the game ends or a departure's rest is owed | a resolution that made a seat lose still ends | CR 608.2n before CR 800.4a | explored (`MC-b3.cfg`) |

</details>

`Concede` no longer needs a pending decision (`AtDecision`): a scenario may concede between two calls. The
model still concedes only at a decision.

A rest of a departure that needs a replacement choice widened four more guards ([13](../13-multiplayer.md),
"Split departure"; the engine's step loop leaves the rest alone while a Replace frame is on top):
`HandlerDone` and `NoDecisionPosed` of `FramePush_Replace` (the rest may push the frame inside the
concession, above the decision it is about to withdraw), `LeaversGone` of `SetDecision` (the choice is
posed while the bit is set and the leaver's objects are still there), and `NoTailOwed` of
`ChoiceMade_Withdrawn` (the old decision is withdrawn while the rest waits). The model explores them.

The fold's 20 rows are not every widening. The recorded runs also widened: `AfterManaAnswer` of
`FramePush_Mana` (any of six host frames), `FrameKind` of `FramePush_Cast` (it accepts a frame of any
kind the row names), `DropPoint` of `TriggerPut_Drop` (a drop inside any resolution), `PriorityDone` of
`StepEnd` (through `MayGivePriority`), the Declare branch of `RightSeat` (any seat for a blockers or a
damage frame), two branches of `Options`, `ActorLive` of `MarkOpen`, and two branches of `EventPoint`
(a later batch of an Sba pass; the reset of the passes).

#### What the widened guards no longer check

A review weakened guards by hand and looked for a seed, a mutation or a recorded run that noticed. These
did not, so on a recorded run each of the conjuncts below is a type check or always true, and the property
tag it carries says more than it checks:

<details>
<summary>Full numbers: conjuncts that are type checks or always true on a recorded run, 13 rows</summary>

| Conjunct (action) | What it still checks | Wrong behaviour it accepts |
|---|---|---|
| `RightSeat` (`SetDecision`) under a Cast, Activate, Resolve or Sba frame | nothing: the branch is `TRUE` | a choice of a cast, an activation, a resolution or a state-based action asked of any seat (`SeatLive` and `Answerer` still hold) |
| `RightSeat` under a Game frame; under a Declare frame for blockers and damage | a seat yet to keep; any seat | a seat that kept asked again is refused, but which of the seats yet to keep is asked is free; any seat may be asked at blockers |
| `NotOver`, `NoTailOwed` of `RunR` (`LeaveStack_Resolved`, `FramePop_Resolve`) | nothing: implied by the action's own "a Resolve frame is on top" | a resolution going on after the game ended or while a rest is owed |
| `TwoLive` of `RunR` | nothing any run or seed exercises | a resolution ending with one seat left, no rest owed and the game not over |
| `StepLeft` (`FramePush_Step`) | the step is a step | any step in any order, a step twice in a turn |
| `StepEnded` (`FramePop_Step`) | ended, or never begun | a step popped before its end where the run does not show a begin |
| `ActiveLive` (`FramePush_Turn`), `DeciderSeat` (`FramePush_Replace`), `ControllerSeat` (`TriggerPend`), `SeatLive` (`FrameSet_Seat`), `PayerLive` (`FramePush_Mana`) | the seat is a seat (the first: nothing the runs exercise) | a turn, a replacement choice, a trigger row, a choice or a mana ability for a seat that left |
| `EventPoint` (`Effect`), the open-loop branch | the frame is a Priority frame | a rules event after the loop of CR 117.5 is done, with no second run of the loop |
| `LeftSeat` (`TriggerPut_Drop`) | nothing the runs exercise beyond `DropPoint` | a live seat's waiting trigger dropped |
| `WinnersLive`, `ResolveOnTop` (`GameOver_Effect`) | nothing the runs exercise | an effect ending the game at any Priority frame, or naming a departed seat a winner |
| `DecisionOrOver` (`Return`) | nothing the runs exercise | the engine returning "decision" with none posed |
| `Options`, Game branch | one or two options | the count is not tied to the seat's hand |
| `NoTailOwed` (`ChoiceMade_Withdrawn`), `RefusedOrLeaving` (`Rollback`), `HandlerDone` (`FramePush_Replace`), `AfterManaAnswer` (`FramePush_Mana`) | held by no invariant at the base bounds | the model check passes with each set to `TRUE` |

</details>

The nesting guards (`HostOnTop`, `HostProposes`, `NoDecisionPosed`, `ActionBegins`) are held by `WellFormed`
in the model and by no recorded run: with all of them `TRUE` the same rows are refused in every corpus.
Tightening these (for a cast, the frame's own seat unless the row carries a chooser; for a turn, the Turn
frame's active byte against the row; a mutation row for `TwoLive`, `LeftSeat`, `DecisionOrOver` and the
withdrawal's `NoTailOwed`) is left over and is listed in the tracking issue.

What a recorded run is refused for, shown by hand-edited runs: two neighbouring rows swapped, a deleted
`FramePop`, a priority decision asked of a departed seat, a pass handed to the wrong seat, a row of an
unknown kind. What `validate.py` fails on without `--strict`: an empty corpus, a run with no header or no
end line, an unknown row or line, a shard TLC did not read to its end. A refused row alone does not fail
the command without `--strict`, and `--strict` fails today on the 15 rows of the one known finding (there
is no expected-refusals file yet).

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
43 seconds of wall time in 22 shards; the largest JVM held 748 MiB. 

`Trace.tla` reads its lines with the `Json` module, which the TLA+ tools ship from release 1.8.0 on. The
validator therefore needs the 1.8.0 build (the one the numbers here are from; `run.py` names its sha256).
That release's tag moves and its asset is rebuilt in place, so the validator never fetches it: the build is
installed by hand into `$GX_TLA_TOOLS`, and without it `validate.py` ends with one line that says what is
missing. Until a fixed build with `Json` is proven, trace validation is a step run by hand, not a CI job; the
model check needs only the fixed 1.7.4 release. `test_validate.py` runs TLC on five hand-written traces
when Java and that jar are on the machine: the engine's round of priority and an event's two replacement
choices are accepted, and three wrong ones are refused, at `AllPassed`, at `RightSeat` and at
`AppliedCarried`.

## Engine points

The engine's debug builds carry 1,906 named engine points; each makes one decision of the engine wrong. Most
are about costs, targets, combat or card text and are below this model. Those about the protocol are ready
seeds.

| Engine points | Count | Which |
|---|---|---|
| seeded here, found by TLC | 17 | the `point` rows of the seed table; the recorded runs of 15 of them are refused too |
| a mutation here, with its property | 1 | `untap-gives-priority` (`PriorityStep`) |
| expressible with the state the model has, not yet seeded | 9 | `departed-triggers-kept`, `last-seat-draws`, `all-leavers-win`, `leave-ends-game`, `mana-ability-priority-to-active`, `mana-ability-check-deferred`, `reversal-passes-priority`, `zero-life-waits-for-empty-stack`, `triggers-wait-for-next-step` |
| need a property the model does not state | 1 | `stack-resolves-bottom-first` (the model resolves the top object by construction) |
| not expressible: the model has no such state | the rest | combat (`attack-triggers-after-priority`, `block-triggers-wait-for-damage`, `begin-combat-priority-to-next`), the turn plan (`active-leave-ends-turn`, the `end-turn-` points), mulligans, and every point about a cost, a target, mana or a card's text |

The table is about the model. The recorded runs of the wrong engines are a second test of the same
guards: of the 831 engine points under the engine's control folder, 46 have a run with a refused row that
the real engine does not have on the same scenario. Among them are `untap-gives-priority`, 8 of the 9
points of the third row (not `zero-life-waits-for-empty-stack`), `stack-resolves-bottom-first`, and the
combat and end-of-turn points the last row names. Two seeds are not refused in their recorded runs.
`sba-check-needs-stack`: whether a state-based action is due is not in the rows.
`loaded-runs-lose-applied-sets`: its one recorded run is a scenario op (adopted), and the engine point
loses the applied set of a waiting run, which the rows show as another event of the batch (another
cursor). The guard `AppliedCarried` binds the next frame of the same event only, because the rows do not
name the event a new one descends from; the seed has that same-event shape.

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
- **The Sba pass** asks about its batch as a whole. Its own departures write no `TailOwed`, and their rest
  never waits on a replacement choice.
- **Replacement**: one event at a time, hosted by a resolution, by an Sba pass at its choice, or by the owed
  rest of a departure. A frame takes one entry and pops; while two entries or more are left, the event's
  next frame follows and must carry what was applied. `Control.tla` allows more than the model explores
  here, because the recorded runs show it: a frame may pop without asking (555 of 1,475 pushes in the
  scenarios, templates and soak), the option count is not the candidate count (69 pushes), a mana ability
  activated at the question poses it again on the same frame (CR 605.3a), and a new event may start with
  entries its parent event applied (3 pushes).
- **Split departure**: the bracket `TailOwed` 1, the rest's rows, `TailOwed` 0. A seat that loses inside a
  resolution owes its rest until the object has left the stack and the Resolve frame has popped. A rest
  that needs a replacement choice pushes the Replace frame and waits: the question is posed while the bit
  is set, and a concession with no question left to withdraw ends there. A withdrawal of that question by a
  second concession is allowed by `Control.tla` and is not reached at the bounds here.
- **Effect** stands for every rules event. In an Sba frame any `Effect` marks the pass as having performed.

Left out:

- The turn plan's inserted and skipped steps and extra turns; the cleanup step's own check and repeat
  (CR 514.3a); a turn or a combat phase ended by an effect (CR 725). The recorded runs check these.
- Replace frames hosted by a Step, a Declare or a Cast frame; a trigger's own target and mode choices; a
  mana ability activated inside a cast's payment; copies on the stack. The recorded runs check these.
- A seat that leaves while a row of its own is held (set off during a round's put): the branch of
  `TriggerPut_Drop` that drops a held row is not reached at any bounds here.
- Replacement of `TurnBegin`, `StepBegin` or `CastCommitted` by a Replace frame hosted by a Turn frame;
  nested undo marks (dropped from recorded runs too).
- "Can't lose" effects; a seat controlled by another (CR 724). The draw for a mandatory loop (CR 733.4) is
  an action for recorded runs only.
- Capacity stalls and the refusals of `apply` (a stale tag, an index out of range).
- A game entered mid-turn by a scenario: the model starts at the mulligans.

## Run

```sh
python3 tools/tla/run.py                          # base, deep and ordering checks, then every seed
python3 tools/tla/run.py --mutations --liveness   # also the mutation table and the temporal check
python3 tools/tla/run.py --wide --coverage        # also four seats; states by action
python3 tools/tla/run.py --only stale             # one run by name
python3 tools/tla/test_run.py                     # the runner's own tests (no Java)
python3 tools/tla/validate.py --corpus NAME=DIR   # recorded runs: see "Recorded runs"
```

The runner needs Java 11 or newer. It fetches `tla2tools.jar` (release 1.7.4, a fixed release, sha256 pinned
in the script) into `$GX_TLA_TOOLS` when missing, which is what a clean machine runs. The numbers above are
from the 1.8.0 build of 2026-12-16 that the trace validation needs; on release 1.7.4 the base, deep and
ordering checks give the same state counts and depths and the 27 seeds are caught by the same invariants
(run once, 12-21). It works in `$GX_TLA_META` so TLC's state files stay out of the repository,
and exits 1 when the base check fails or a seed is not caught.
