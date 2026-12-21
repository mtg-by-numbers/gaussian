------------------------------- MODULE Trace -------------------------------
(***************************************************************************)
(* Trace validation: the rows of recorded runs of the engine, checked one  *)
(* by one against the actions of Control.tla, the same actions MC.tla      *)
(* model-checks.  tools/tla/project.py turns a recorded run into lines,    *)
(* one per action instance; this module reads them (ndjson) and, for each  *)
(* line, selects the action by the line's family and the protocol state,   *)
(* and takes it when its guard holds.  A line whose guard does not hold is *)
(* a REJECT: it is printed with the names of the conjuncts that fail, and  *)
(* the run is left (or, with Resync, adopted up to the next return).  TLC  *)
(* never fails on a bad trace: every line has exactly one successor.       *)
(*                                                                         *)
(* Lines with h = 1 are harness calls (a scenario's setup, an injected     *)
(* position, an op run directly): no move of the game.  They are adopted:  *)
(* the state takes the row's effect with only the frame discipline         *)
(* checked, and the seat and option count of a question the call leaves.   *)
(* Lines with h = 2 are the scenario harness's settle call: the engine's   *)
(* own handlers, checked in full, with three steps of the harness's own.   *)
(* Save and Undo are the journal's savepoints (03 "Savepoints"): every row *)
(* is checked as it is written, then the state before the first row cut    *)
(* returns.                                                                *)
(*                                                                         *)
(* Json is the tools' own module from release 1.8.0 on (tools/tla/run.py   *)
(* names the build).                                                       *)
(*                                                                         *)
(* README.md beside this file: the families, what is adopted and dropped,  *)
(* how to run (tools/tla/validate.py).                                     *)
(***************************************************************************)
EXTENDS Control, Json, TLC

CONSTANTS
  TraceFile,   \* the projected lines, ndjson
  Resync       \* TRUE: after a refusal adopt up to the next return and go on

(* The engine's step ids 0 to 11 in order (control::step::id). *)
TraceSteps == <<"untap", "upkeep", "draw", "main", "begincombat", "attack", "block",
                "damage", "endcombat", "main", "end", "cleanup">>

VARIABLES
  i,       \* the next line
  saves,   \* the states the open savepoints restore, newest last
  lax,     \* adopting until the next return (after a refusal, Resync only)
  stat     \* counts, and where the run in hand ends

tvars == <<vars, i, saves, lax, stat>>

Lines  == ndJsonDeserialize(TraceFile)
NLines == Len(Lines)

SeatOf(x)  == IF x \in Seats THEN x ELSE NoSeat
(* The entries a Replace frame's push says are applied (the line's x). *)
Applied(e) == {e.x[j] : j \in 1..Len(e.x)}
MaskSet(m) == {s \in Seats : (m \div (2 ^ s)) % 2 = 1}
WordOf(e)  == [passes |-> e.p, live |-> MaskSet(e.l), ld |-> e.d = 1, q |-> e.q = 1]

Snap == [frames |-> frames, decision |-> decision, mid |-> mid, holder |-> holder,
         active |-> active, stack |-> stack, pending |-> pending, held |-> held,
         left |-> left, tailOwed |-> tailOwed, over |-> over, mark |-> mark]
Restore(s) ==
  /\ frames' = s.frames /\ decision' = s.decision /\ mid' = s.mid
  /\ holder' = s.holder /\ active' = s.active /\ stack' = s.stack
  /\ pending' = s.pending /\ held' = s.held /\ left' = s.left
  /\ tailOwed' = s.tailOwed /\ over' = s.over /\ mark' = s.mark

(* The line's frame kind as the spec names it. *)
TopKind == IF Top.k = "Activate" /\ Top.pc = "mana" THEN "Mana" ELSE Top.k

(***************************************************************************)
(* Selection: the action a line stands for, by its family, its fields and  *)
(* the protocol state (which rows the running handler owes).               *)
(***************************************************************************)
SelPush(e) ==
  CASE e.k = "Turn"         -> "FramePush_Turn"
    [] e.k = "Step"         -> "FramePush_Step"
    [] e.k = "Priority"     -> "FramePush_Priority"
    [] e.k \in {"Cast", "Activate"} -> "FramePush_Cast"
    [] e.k = "Mana"         -> "FramePush_Mana"
    [] e.k = "Resolve"      -> "FramePush_Resolve"
    [] e.k = "Choose"       -> "FramePush_Choose"
    [] e.k = "TriggerOrder" -> IF Top.k = "Step" THEN "FramePush_TriggerOrderCleanup"
                               ELSE "FramePush_TriggerOrder"
    [] e.k = "Sba"          -> IF Top.k = "Step" THEN "FramePush_SbaCleanup"
                               ELSE "FramePush_Sba"
    [] e.k = "Replace"      -> "FramePush_Replace"
    [] e.k = "Declare"      -> "FramePush_Declare"
    [] OTHER                -> "Unknown"

SelPop(e) ==
  CASE e.k # TopKind        -> "PopNotTop"
    [] e.k = "Turn"         -> "FramePop_Turn"
    [] e.k = "Step"         -> "FramePop_Step"
    [] e.k = "Priority"     -> "FramePop_Priority"
    [] e.k \in {"Cast", "Activate"} -> "FramePop_Cast"
    [] e.k = "Mana"         -> "FramePop_Mana"
    [] e.k = "Resolve"      -> "FramePop_Resolve"
    [] e.k = "Choose"       -> "FramePop_Choose"
    [] e.k = "TriggerOrder" -> "FramePop_TriggerOrder"
    [] e.k = "Sba"          -> "FramePop_Sba"
    [] e.k = "Replace"      -> "FramePop_Replace"
    [] e.k = "Declare"      -> "FramePop_Declare"
    [] OTHER                -> "Unknown"

SelSetP(e) ==
  IF e.t >= 1 THEN "FrameSet_Unquiet"
  ELSE CASE mid.k = "idle" /\ Top.k = "Priority" /\ ~Top.ld /\ Top.live = Live
            /\ Top.passes < Round /\ WordOf(e) = [Word(Top) EXCEPT !.q = FALSE]
                                   -> "FrameSet_LoopAgain"
         [] mid.k = "pass"         -> "FrameSet_Pass"
         [] mid.k = "reset.passes" -> "FrameSet_Acted"
         [] mid.k = "reset.flags"  -> "FrameSet_Flags"
         [] mid.k = "special"      -> "FrameSet_Special"
         [] mid.k = "quiet"        -> "FrameSet_Quiet"
         [] Top.k = "Priority" /\ Top.live # Live     -> "FrameSet_Depart"
         [] Top.k = "Priority" /\ Top.passes >= Round -> "FrameSet_AllPassed"
         [] OTHER                  -> "FrameSet_LoopDone"

SelAns(e) ==
  CASE e.k = "withdrawn" -> IF e.h = 2 /\ mid.k = "idle" THEN "Settle_Withdraw"
                            ELSE "ChoiceMade_Withdrawn"
    [] e.k = "pass"      -> "ChoiceMade_Pass"
    [] e.k = "keep"      -> "ChoiceMade_Keep"
    [] e.k = "mulligan"  -> "ChoiceMade_Mulligan"
    [] e.k \in {"cast", "activate", "special"} -> "ChoiceMade_Act"
    [] e.k = "mana"      -> IF decision.kind = "Priority" THEN "ChoiceMade_Act"
                            ELSE "ChoiceMade_Mana"
    [] e.k = "order"     -> "ChoiceMade_Order"
    [] e.k = "choose"    -> IF Top.k = "Replace" THEN "ChoiceMade_Entry"
                            ELSE "ChoiceMade_Pick"
    [] e.k \in {"attack", "block", "done"} -> "ChoiceMade_Pick"
    [] OTHER             -> "Unknown"

SelPrio(e) ==
  CASE mid.k = "pass.give"   -> "PriorityTo_Pass"
    [] mid.k = "give"        -> "PriorityTo_Actor"
    [] mid.k = "give.active" -> "PriorityTo_Active"
    [] Top.k = "Step"        -> "PriorityTo_Active"
    [] OTHER                 -> "PriorityTo_HolderLeft"

SelLeaveStack(e) ==
  CASE e.n \in Resolving -> "LeaveStack_Resolved"
    [] e.n \in 1..Len(stack) /\ stack[e.n].ctl \in left -> "LeaveStack_Cease"
    [] OTHER             -> "LeaveStack_Other"

(* The scenario harness's settle call (after an op it ran): the rest of a
   departure the op began, then the loop reopens and the decision the op
   may have made stale is withdrawn (priority::after_injected). *)
Reopens(e) ==
  /\ e.h = 2 /\ e.t = 0 /\ mid.k = "idle" /\ Top.k = "Priority"
  /\ WordOf(e) = [Word(Top) EXCEPT !.ld = FALSE, !.q = FALSE]

Sel(e) ==
  CASE e.a = "Push"          -> SelPush(e)
    [] e.a = "Pop"           -> SelPop(e)
    [] e.a = "SetP"          -> IF Reopens(e) THEN "Settle_Reopen" ELSE SelSetP(e)
    [] e.a = "Settle"        -> "Settle"
    [] e.a = "Ending"        -> "SkipNext_End"
    [] e.a = "SetT"          -> IF e.k = "bound" THEN "FrameSet_Bound" ELSE "FrameSet_Round"
    [] e.a = "SetS"          -> "FrameSet_Seat"
    [] e.a = "Ask"           -> "SetDecision"
    [] e.a = "Ans"           -> SelAns(e)
    [] e.a = "Prio"          -> SelPrio(e)
    [] e.a = "TurnBegin"     -> "TurnBegin"
    [] e.a = "StepBegin"     -> "StepBegin"
    [] e.a = "StepEnd"       -> "StepEnd"
    [] e.a = "PushSpell"     -> "PushStack"
    [] e.a = "PushAbility"   -> IF e.k = "activated" THEN "PushStack"
                                ELSE "PushAbility_Trigger"
    [] e.a = "PushCopy"      -> "PushCopy"
    [] e.a = "LeaveStack"    -> SelLeaveStack(e)
    [] e.a = "CastCommitted" -> "CastCommitted"
    [] e.a = "MarkOpen"      -> "MarkOpen"
    [] e.a = "MarkClose"     -> "MarkClose"
    [] e.a = "Pend"          -> "TriggerPend"
    [] e.a = "Put"           -> "TriggerPut_Put"
    [] e.a = "Drop"          -> IF e.k = "oneshot" THEN "TriggerPut_Return"
                                ELSE "TriggerPut_Drop"
    [] e.a = "SeatLeaves"    -> "SeatLeaves"
    [] e.a = "TailOwed"      -> IF e.n = 1 THEN "TailOwed_Set" ELSE "TailOwed_Clear"
    [] e.a = "GameOver"      -> IF Top.k \in {"Resolve", "Priority"} /\ mid.k = "idle" /\ NLive > 1
                                THEN "GameOver_Effect" ELSE "GameOver"
    [] e.a = "Effect"        -> IF e.k = "note" THEN "Note" ELSE "Effect"
    [] e.a = "Concede"       -> "Concede"
    [] e.a = "Blocked"       -> "Blocked"
    [] e.a = "Ret"           -> IF e.s = 5 THEN "SettleEnd"
                                ELSE IF e.k \in {"decision", "over"} THEN "Return"
                                ELSE "Skip"
    [] e.a = "Start"         -> "Start"
    [] e.a = "Rollback"      -> "Rollback"
    [] OTHER                 -> "Unknown"

(***************************************************************************)
(* What a row carries that the action does not take as a parameter, checked *)
(* against the state the spec holds (P-WF).                                *)
(***************************************************************************)
Extra(tag, e) ==
  CASE tag = "FramePush_Priority" ->
         IF WordOf(e) = [passes |-> 0, live |-> Live, ld |-> FALSE, q |-> FALSE]
         THEN {} ELSE {"PushedWord"}
    [] tag = "TurnBegin" -> IF SeatOf(e.s) = active THEN {} ELSE {"TurnOfActive"}
    [] tag \in {"StepBegin", "StepEnd"} ->
         IF Top.k = "Step" /\ e.n + 1 = Top.n THEN {} ELSE {"StepOfFrame"}
    [] tag = "Start" ->
         IF Depth = 1 /\ Top.k = "Game" /\ Top.set = {} /\ Top.n = 0 THEN {} ELSE {"GameAtBottom"}
    [] tag = "PopNotTop" -> {"PopsTop"}
    [] tag = "Settle_Withdraw" -> IF Asked THEN {} ELSE {"DecisionPosed"}
    [] tag = "Unknown" -> {"UnknownRow"}
    [] tag = "Blocked" ->       \* a concession put off: only another seat's open action blocks it (#433)
         IF FailedConcede(SeatOf(e.s)) = {"NoBystanderMark"} THEN {} ELSE {"BlockedForNoReason"}
    [] OTHER -> {}

Fail(tag, e) ==
  Extra(tag, e) \cup
  CASE tag = "SetDecision"          -> FailedSetDecision(SeatOf(e.s), SeatOf(e.t), e.k, e.n)
    [] tag = "ChoiceMade_Keep"      -> FailedChoiceMade_Keep(decision.ans)
    [] tag = "ChoiceMade_Mulligan"  -> FailedChoiceMade_Mulligan(decision.ans)
    [] tag = "ChoiceMade_Pass"      -> FailedChoiceMade_Pass(decision.ans)
    [] tag = "ChoiceMade_Act"       -> FailedChoiceMade_Act(e.k, decision.ans)
    [] tag = "ChoiceMade_Order"     -> FailedChoiceMade_Order(decision.ans)
    [] tag = "ChoiceMade_Entry"     -> FailedChoiceMade_Entry(e.n, decision.ans)
    [] tag = "ChoiceMade_Pick"      -> FailedChoiceMade_Pick(decision.ans)
    [] tag = "ChoiceMade_Mana"      -> FailedChoiceMade_Mana(decision.ans)
    [] tag = "SkipNext_End"         -> FailedSkipNext_End(e.n = 1)
    [] tag = "GameOver_Effect"      -> FailedGameOver_Effect(MaskSet(e.l))
    [] tag = "ChoiceMade_Withdrawn" -> FailedChoiceMade_Withdrawn
    [] tag = "FramePush_Turn"       -> FailedFramePush_Turn(SeatOf(e.s))
    [] tag = "TurnBegin"            -> FailedTurnBegin
    [] tag = "FramePush_Step"       -> FailedFramePush_Step(e.n + 1)
    [] tag = "FramePop_Turn"        -> FailedFramePop_Turn
    [] tag = "StepBegin"            -> FailedStepBegin
    [] tag = "FramePush_Declare"    -> FailedFramePush_Declare(e.n)
    [] tag = "FramePush_Priority"   -> FailedFramePush_Priority
    [] tag = "StepEnd"              -> FailedStepEnd
    [] tag = "FramePop_Step"        -> FailedFramePop_Step
    [] tag = "FramePop_Declare"     -> FailedFramePop_Declare
    [] tag = "PriorityTo_Active"    -> FailedPriorityTo_Active(SeatOf(e.s))
    [] tag = "PriorityTo_Pass"      -> FailedPriorityTo_Pass(SeatOf(e.s))
    [] tag = "PriorityTo_Actor"     -> FailedPriorityTo_Actor(SeatOf(e.s))
    [] tag = "PriorityTo_HolderLeft" -> FailedPriorityTo_HolderLeft(SeatOf(e.s))
    [] tag = "FrameSet_Depart"      -> FailedFrameSet_Depart(WordOf(e))
    [] tag = "FrameSet_Pass"        -> FailedFrameSet_Pass(WordOf(e))
    [] tag = "FrameSet_AllPassed"   -> FailedFrameSet_AllPassed(WordOf(e))
    [] tag = "FrameSet_Acted"       -> FailedFrameSet_Acted(WordOf(e))
    [] tag = "FrameSet_Flags"       -> FailedFrameSet_Flags(WordOf(e))
    [] tag = "FrameSet_Special"     -> FailedFrameSet_Special(WordOf(e))
    [] tag = "FrameSet_LoopDone"    -> FailedFrameSet_LoopDone(WordOf(e))
    [] tag = "FrameSet_LoopAgain"   -> FailedFrameSet_LoopAgain(WordOf(e))
    [] tag = "FrameSet_Quiet"       -> FailedFrameSet_Quiet(WordOf(e))
    [] tag = "FrameSet_Unquiet"     -> FailedFrameSet_Unquiet(WordOf(e))
    [] tag = "FramePop_Priority"    -> FailedFramePop_Priority
    [] tag = "FramePush_Resolve"    -> FailedFramePush_Resolve
    [] tag = "FramePush_Sba"        -> FailedFramePush_Sba
    [] tag = "FramePush_SbaCleanup" -> FailedFramePush_SbaCleanup
    [] tag = "FramePush_TriggerOrder" -> FailedFramePush_TriggerOrder
    [] tag = "FramePush_TriggerOrderCleanup" -> FailedFramePush_TriggerOrderCleanup
    [] tag = "FramePop_Sba"         -> FailedFramePop_Sba
    [] tag = "FramePush_Replace"    -> FailedFramePush_Replace(SeatOf(e.s), e.n, Applied(e))
    [] tag = "FramePop_Replace"     -> FailedFramePop_Replace
    [] tag = "FrameSet_Bound"       -> FailedFrameSet_Bound
    [] tag = "FrameSet_Seat"        -> FailedFrameSet_Seat(SeatOf(e.s))
    [] tag = "PushAbility_Trigger"  -> FailedPushAbility_Trigger(SeatOf(e.s))
    [] tag = "TriggerPut_Put"       -> FailedTriggerPut_Put(SeatOf(e.s))
    [] tag = "TriggerPut_Drop"      -> FailedTriggerPut_Drop(SeatOf(e.s))
    [] tag = "TriggerPut_Return"    -> FailedTriggerPut_Return(SeatOf(e.s))
    [] tag = "FrameSet_Round"       -> FailedFrameSet_Round
    [] tag = "FramePop_TriggerOrder" -> FailedFramePop_TriggerOrder
    [] tag = "TriggerPend"          -> FailedTriggerPend(SeatOf(e.s))
    [] tag = "MarkOpen"             -> FailedMarkOpen
    [] tag = "FramePush_Cast"       -> FailedFramePush_Cast(e.k)
    [] tag = "PushStack"            -> FailedPushStack
    [] tag = "PushCopy"             -> FailedPushCopy(SeatOf(e.s))
    [] tag = "CastCommitted"        -> FailedCastCommitted
    [] tag = "MarkClose"            -> FailedMarkClose
    [] tag = "FramePop_Cast"        -> FailedFramePop_Cast
    [] tag = "Rollback"             -> FailedRollback
    [] tag = "FramePush_Mana"       -> FailedFramePush_Mana(SeatOf(e.s))
    [] tag = "FramePop_Mana"        -> FailedFramePop_Mana
    [] tag = "FramePush_Choose"     -> FailedFramePush_Choose(SeatOf(e.s))
    [] tag = "FramePop_Choose"      -> FailedFramePop_Choose
    [] tag = "LeaveStack_Resolved"  -> FailedLeaveStack_Resolved
    [] tag = "LeaveStack_Cease"     -> FailedLeaveStack_Cease(e.n)
    [] tag = "LeaveStack_Other"     -> FailedLeaveStack_Other(e.n)
    [] tag = "FramePop_Resolve"     -> FailedFramePop_Resolve
    [] tag = "Effect"               -> FailedEffect
    [] tag = "Note"                 -> FailedNote
    [] tag = "Concede"              -> FailedConcede(SeatOf(e.s))
    [] tag = "SeatLeaves"           -> FailedSeatLeaves(SeatOf(e.s), e.k)
    [] tag = "TailOwed_Set"         -> FailedTailOwed_Set
    [] tag = "TailOwed_Clear"       -> FailedTailOwed_Clear
    [] tag = "GameOver"             -> FailedGameOver(MaskSet(e.l))
    [] tag = "Return"               -> FailedReturn(e.k)
    [] OTHER                        -> {}

Do(tag, e) ==
  CASE tag = "SetDecision"          -> SetDecision(SeatOf(e.s), SeatOf(e.t), e.k, e.n)
    [] tag = "ChoiceMade_Keep"      -> ChoiceMade_Keep(decision.ans)
    [] tag = "ChoiceMade_Mulligan"  -> ChoiceMade_Mulligan(decision.ans)
    [] tag = "ChoiceMade_Pass"      -> ChoiceMade_Pass(decision.ans)
    [] tag = "ChoiceMade_Act"       -> ChoiceMade_Act(e.k, decision.ans)
    [] tag = "ChoiceMade_Order"     -> ChoiceMade_Order(decision.ans)
    [] tag = "ChoiceMade_Entry"     -> ChoiceMade_Entry(e.n, decision.ans)
    [] tag = "ChoiceMade_Pick"      -> ChoiceMade_Pick(decision.ans)
    [] tag = "ChoiceMade_Mana"      -> ChoiceMade_Mana(decision.ans)
    [] tag = "SkipNext_End"         -> SkipNext_End(e.n = 1)
    [] tag = "GameOver_Effect"      -> GameOver_Effect(MaskSet(e.l))
    [] tag = "Settle" ->
         /\ mid' = IF tailOwed THEN Mid("rest", NoSeat, "") ELSE mid
         /\ UNCHANGED <<frames, decision, holder, active, stack, pending, held, left,
                        tailOwed, over, mark>>
    [] tag = "SettleEnd" ->
         /\ mid' = IF mid.k = "rest" THEN Idle ELSE mid
         /\ UNCHANGED <<frames, decision, holder, active, stack, pending, held, left,
                        tailOwed, over, mark>>
    [] tag = "Settle_Reopen" ->
         /\ frames' = WithTop(Written(Top, WordOf(e)))
         /\ UNCHANGED <<decision, mid, holder, active, stack, pending, held, left,
                        tailOwed, over, mark>>
    [] tag = "Settle_Withdraw" ->
         /\ decision' = NoDecision
         /\ frames' = IF decision.fr \in 1..Depth /\ frames[decision.fr].k = "Replace"
                      THEN [frames EXCEPT ![decision.fr].pc = "withdrawn"] ELSE frames
         /\ UNCHANGED <<mid, holder, active, stack, pending, held, left,
                        tailOwed, over, mark>>
    [] tag = "ChoiceMade_Withdrawn" -> ChoiceMade_Withdrawn
    [] tag = "FramePush_Turn"       -> FramePush_Turn(SeatOf(e.s))
    [] tag = "TurnBegin"            -> TurnBegin
    [] tag = "FramePush_Step"       -> FramePush_Step(e.n + 1)
    [] tag = "FramePop_Turn"        -> FramePop_Turn
    [] tag = "StepBegin"            -> StepBegin
    [] tag = "FramePush_Declare"    -> FramePush_Declare(e.n)
    [] tag = "FramePush_Priority"   -> FramePush_Priority
    [] tag = "StepEnd"              -> StepEnd
    [] tag = "FramePop_Step"        -> FramePop_Step
    [] tag = "FramePop_Declare"     -> FramePop_Declare
    [] tag = "PriorityTo_Active"    -> PriorityTo_Active(SeatOf(e.s))
    [] tag = "PriorityTo_Pass"      -> PriorityTo_Pass(SeatOf(e.s))
    [] tag = "PriorityTo_Actor"     -> PriorityTo_Actor(SeatOf(e.s))
    [] tag = "PriorityTo_HolderLeft" -> PriorityTo_HolderLeft(SeatOf(e.s))
    [] tag = "FrameSet_Depart"      -> FrameSet_Depart(WordOf(e))
    [] tag = "FrameSet_Pass"        -> FrameSet_Pass(WordOf(e))
    [] tag = "FrameSet_AllPassed"   -> FrameSet_AllPassed(WordOf(e))
    [] tag = "FrameSet_Acted"       -> FrameSet_Acted(WordOf(e))
    [] tag = "FrameSet_Flags"       -> FrameSet_Flags(WordOf(e))
    [] tag = "FrameSet_Special"     -> FrameSet_Special(WordOf(e))
    [] tag = "FrameSet_LoopDone"    -> FrameSet_LoopDone(WordOf(e))
    [] tag = "FrameSet_LoopAgain"   -> FrameSet_LoopAgain(WordOf(e))
    [] tag = "FrameSet_Quiet"       -> FrameSet_Quiet(WordOf(e))
    [] tag = "FrameSet_Unquiet"     -> FrameSet_Unquiet(WordOf(e))
    [] tag = "FramePop_Priority"    -> FramePop_Priority
    [] tag = "FramePush_Resolve"    -> FramePush_Resolve
    [] tag = "FramePush_Sba"        -> FramePush_Sba
    [] tag = "FramePush_SbaCleanup" -> FramePush_SbaCleanup
    [] tag = "FramePush_TriggerOrder" -> FramePush_TriggerOrder
    [] tag = "FramePush_TriggerOrderCleanup" -> FramePush_TriggerOrderCleanup
    [] tag = "FramePop_Sba"         -> FramePop_Sba
    [] tag = "FramePush_Replace"    -> FramePush_Replace(SeatOf(e.s), e.n, Applied(e))
    [] tag = "FramePop_Replace"     -> FramePop_Replace
    [] tag = "FrameSet_Bound"       -> FrameSet_Bound
    [] tag = "FrameSet_Seat"        -> FrameSet_Seat(SeatOf(e.s))
    [] tag = "PushAbility_Trigger"  -> PushAbility_Trigger(SeatOf(e.s))
    [] tag = "TriggerPut_Put"       -> TriggerPut_Put(SeatOf(e.s))
    [] tag = "TriggerPut_Drop"      -> TriggerPut_Drop(SeatOf(e.s))
    [] tag = "TriggerPut_Return"    -> TriggerPut_Return(SeatOf(e.s))
    [] tag = "FrameSet_Round"       -> FrameSet_Round
    [] tag = "FramePop_TriggerOrder" -> FramePop_TriggerOrder
    [] tag = "TriggerPend"          -> TriggerPend(SeatOf(e.s))
    [] tag = "MarkOpen"             -> MarkOpen
    [] tag = "FramePush_Cast"       -> FramePush_Cast(e.k)
    [] tag = "PushStack"            -> PushStack
    [] tag = "PushCopy"             -> PushCopy(SeatOf(e.s))
    [] tag = "CastCommitted"        -> CastCommitted
    [] tag = "MarkClose"            -> MarkClose
    [] tag = "FramePop_Cast"        -> FramePop_Cast
    [] tag = "Rollback"             -> Rollback
    [] tag = "FramePush_Mana"       -> FramePush_Mana(SeatOf(e.s))
    [] tag = "FramePop_Mana"        -> FramePop_Mana
    [] tag = "FramePush_Choose"     -> FramePush_Choose(SeatOf(e.s))
    [] tag = "FramePop_Choose"      -> FramePop_Choose
    [] tag = "LeaveStack_Resolved"  -> LeaveStack_Resolved
    [] tag = "LeaveStack_Cease"     -> LeaveStack_Cease(e.n)
    [] tag = "LeaveStack_Other"     -> LeaveStack_Other(e.n)
    [] tag = "FramePop_Resolve"     -> FramePop_Resolve
    [] tag = "Effect"               -> Effect
    [] tag = "Note"                 -> Note
    [] tag = "Concede"              -> Concede(SeatOf(e.s))
    [] tag = "SeatLeaves"           -> SeatLeaves(SeatOf(e.s), e.k)
    [] tag = "TailOwed_Set"         -> TailOwed_Set
    [] tag = "TailOwed_Clear"       -> TailOwed_Clear
    [] tag = "GameOver"             -> GameOver(MaskSet(e.l))
    [] tag = "Return"               -> Return(e.k)
    [] OTHER                        -> UNCHANGED vars      \* Start, Skip, Blocked

(***************************************************************************)
(* Adopt: the state takes a harness row's effect.  Only the frame          *)
(* discipline is checked (a pop pops the frame on top); no guard of the    *)
(* protocol is asked.                                                      *)
(***************************************************************************)
AFrame(e) ==
  CASE e.k = "Game"     -> [Fr("Game", "mull", NoSeat) EXCEPT
                              !.set = IF e.n >= 2 THEN Seats ELSE {}]
    [] e.k = "Turn"     -> [Fr("Turn", "steps", SeatOf(e.s)) EXCEPT !.n = 1]
    [] e.k = "Step"     -> [Fr("Step", "actions", NoSeat) EXCEPT !.n = e.n + 1]
    [] e.k = "Priority" -> Written(Fr("Priority", "", NoSeat), WordOf(e))
    [] e.k \in {"Cast", "Activate"} -> [Fr(e.k, "choices", SeatOf(e.s)) EXCEPT !.n = 1]
    [] e.k = "Mana"     -> Fr("Activate", "mana", SeatOf(e.s))
    [] e.k = "Resolve"  -> Fr("Resolve", "run", SeatOf(e.s))
    [] e.k = "Choose"   -> Fr("Choose", "ask", SeatOf(e.s))
    [] e.k = "Sba"      -> Fr("Sba", "choose", NoSeat)
    [] e.k = "Replace"  -> [Fr("Replace", "choose", SeatOf(e.s)) EXCEPT
                              !.ev = e.n, !.set = Applied(e)]
    [] e.k = "Declare"  -> [Fr("Declare", "ask", active) EXCEPT !.n = e.n]
    [] OTHER            -> Fr("TriggerOrder", "", NoSeat)

(* A decision a harness call leaves is the engine's own question: the seat
   its frame names is the seat asked (P-REPL), with options to choose from
   (P-OPT).  The rest of the call is held to frame discipline alone. *)
AFail(e) ==
  IF e.a = "Pop" /\ (Depth <= 1 \/ e.k # TopKind) THEN {"PopsTop"}
  ELSE IF e.a = "Unknown" THEN {"UnknownRow"}
  ELSE IF e.a = "Ask" /\ Top.k \in {"Replace", "Choose"}
       THEN (IF Top.seat \in Seats /\ e.s # Top.seat THEN {"AskedSeat"} ELSE {})
            \cup (IF e.n < (IF Top.k = "Replace" THEN 2 ELSE 1) THEN {"AskedOptions"} ELSE {})
  ELSE {}

APend(s) == IF s \in Seats THEN [pending EXCEPT ![s] = @ + 1] ELSE pending
AUnpend(s) == IF s \in Seats /\ pending[s] > 0 THEN [pending EXCEPT ![s] = @ - 1] ELSE pending
AStack(e) ==
  CASE e.a \in {"PushSpell", "PushAbility", "PushCopy"} ->
         Append(stack, [ctl |-> IF e.s \in Seats THEN e.s
                                ELSE IF Top.seat \in Seats THEN Top.seat ELSE 0,
                        res |-> FALSE])
    [] e.a = "LeaveStack" /\ e.n \in 1..Len(stack) -> Without(e.n)
    [] e.a = "Push" /\ e.k = "Resolve" /\ stack # <<>> ->
         [stack EXCEPT ![Len(stack)].res = TRUE]
    [] OTHER -> stack
AFrames(e) ==
  CASE e.a = "Start" -> <<AFrame([e EXCEPT !.k = "Game"])>>
    [] e.a = "Push" /\ e.k = "Game" -> <<AFrame(e)>>
    [] e.a = "Push" /\ e.k = "Priority" /\ Top.k = "Step" ->
         Append(WithTop([Top EXCEPT !.pc = "end"]), AFrame(e))
    [] e.a = "Push" /\ e.k = "Turn" /\ Top.k = "Game" ->
         Append(WithTop([Top EXCEPT !.n = 1, !.set = Seats]), AFrame(e))
    [] e.a = "Push" -> Append(frames, AFrame(e))
    [] e.a = "Pop" /\ Top.k = "Replace" /\ Depth >= 2 ->
         [Popped EXCEPT ![Depth - 1].ev = Top.ev, ![Depth - 1].ap = Top.set]
    [] e.a = "Pop" -> Popped
    [] e.a = "Ans" /\ Top.k = "Replace" /\ e.k \in {"choose", "withdrawn"} ->
         WithTop([Top EXCEPT !.pc = IF e.k = "choose" THEN "answered" ELSE "withdrawn",
                             !.set = IF e.k = "choose" /\ e.n >= 1 THEN @ \cup {e.n} ELSE @])
    [] e.a = "SetP" /\ e.t < Depth /\ frames[Depth - e.t].k = "Priority" ->
         [frames EXCEPT ![Depth - e.t] = Written(@, WordOf(e))]
    [] e.a = "SetT" /\ Top.k = "TriggerOrder" ->
         WithTop([Top EXCEPT !.n = IF e.k = "bound" THEN 1 ELSE 0])
    [] e.a = "SetS" /\ Top.k \in {"Choose", "Replace"} ->
         WithTop([Top EXCEPT !.seat = SeatOf(e.s)])
    [] e.a = "Ending" /\ Depth >= 2 /\ frames[2].k = "Turn" ->
         [frames EXCEPT ![2].q = (e.n = 1)]
    [] OTHER -> frames

Adopt(e) ==
  /\ frames' = AFrames(e)
  /\ stack' = AStack(e)
  /\ decision' = CASE e.a = "Ask" -> [seat |-> SeatOf(e.s), ans |-> SeatOf(e.t), kind |-> e.k,
                                      fr |-> Depth, n |-> e.n]
                   [] e.a = "Ans" -> NoDecision
                   [] OTHER -> decision
  /\ mid' = Idle
  /\ holder' = IF e.a \in {"Prio", "TurnBegin"} /\ e.s \in Seats THEN e.s ELSE holder
  /\ active' = IF e.a \in {"TurnBegin", "Push"} /\ e.k \in {"", "Turn"} /\ e.s \in Seats
               /\ (e.a = "TurnBegin" \/ e.k = "Turn") THEN e.s ELSE active
  /\ pending' = CASE e.a = "Pend" -> APend(e.s)
                  [] e.a \in {"Put", "Drop"} -> AUnpend(e.s)
                  [] e.a = "SetT" /\ e.k = "round" -> held
                  [] OTHER -> pending
  /\ held' = IF e.a = "SetT" /\ e.k = "round" THEN NoRows ELSE held
  /\ left' = IF e.a = "SeatLeaves" /\ e.s \in Seats THEN left \cup {e.s} ELSE left
  /\ tailOwed' = IF e.a = "TailOwed" THEN e.n = 1 ELSE tailOwed
  /\ over' = (over \/ e.a = "GameOver")
  /\ mark' = IF e.a \in {"MarkClose", "Rollback"} THEN NoMark ELSE mark

(***************************************************************************)
(* The driver.                                                             *)
(***************************************************************************)
TInit ==
  /\ Init
  /\ i = 1 /\ saves = <<>> /\ lax = FALSE
  /\ stat = [runs |-> 0, rej |-> 0, run |-> 0, endAt |-> 0, full |-> 0, adopted |-> 0]

Begin(e) ==
  /\ frames' = <<Fr("Game", "mull", NoSeat)>>
  /\ decision' = NoDecision /\ mid' = Idle
  /\ holder' = 0 /\ active' = 0
  /\ stack' = <<>> /\ pending' = NoRows /\ held' = NoRows
  /\ left' = {} /\ tailOwed' = FALSE /\ over' = FALSE /\ mark' = NoMark
  /\ saves' = <<>> /\ lax' = FALSE
  /\ stat' = [stat EXCEPT !.runs = @ + 1, !.run = e.s, !.endAt = i + e.t - 1]
  /\ i' = i + 1

Summary == <<Top.k, Top.pc, mid.k, decision.kind, Depth>>

Reject(e, tag, fail) ==
  /\ PrintT(ToString(<<"REJECT", stat.run, e.g, e.r, e.a, tag, fail, Summary>>))
  /\ IF Resync
     THEN /\ IF AFail(e) = {} THEN Adopt(e) ELSE UNCHANGED vars
          /\ lax' = TRUE /\ i' = i + 1 /\ saves' = saves
     ELSE /\ UNCHANGED <<vars, saves, lax>>
          /\ i' = stat.endAt
  /\ stat' = [stat EXCEPT !.rej = @ + 1]

Line(e) ==
  CASE e.a = "Begin" -> Begin(e)
    [] e.a = "End" ->
         /\ i' = i + 1 /\ lax' = FALSE /\ saves' = <<>>
         /\ UNCHANGED <<vars, stat>>
    [] e.a = "Save" ->
         /\ saves' = Append(saves, Snap)
         /\ i' = i + 1
         /\ UNCHANGED <<vars, lax, stat>>
    [] e.a = "Undo" ->
         IF saves = <<>>
         THEN /\ PrintT(ToString(<<"REJECT", stat.run, e.g, e.r, e.a, "Undo", {"NoSavepoint"}, Summary>>))
              /\ i' = stat.endAt /\ stat' = [stat EXCEPT !.rej = @ + 1]
              /\ UNCHANGED <<vars, saves, lax>>
         ELSE /\ Restore(saves[Len(saves)])
              /\ saves' = SubSeq(saves, 1, Len(saves) - 1)
              /\ i' = i + 1
              /\ UNCHANGED <<lax, stat>>
    [] e.h = 1 \/ lax ->
         IF AFail(e) = {}
         THEN /\ Adopt(e)
              /\ saves' = IF e.a = "Rollback" /\ saves # <<>>
                          THEN SubSeq(saves, 1, Len(saves) - 1) ELSE saves
              /\ lax' = (lax /\ e.a # "Ret")
              /\ i' = i + 1
              /\ stat' = [stat EXCEPT !.adopted = @ + e.c]
         ELSE Reject(e, "Adopt", AFail(e))
    [] OTHER ->
         LET tag  == Sel(e)
             fail == Fail(tag, e)
         IN IF fail = {}
            THEN /\ Do(tag, e)
                 /\ saves' = IF e.a = "Rollback" /\ saves # <<>>
                             THEN SubSeq(saves, 1, Len(saves) - 1) ELSE saves
                 /\ i' = i + 1
                 /\ stat' = [stat EXCEPT !.full = @ + e.c]
                 /\ UNCHANGED lax
            ELSE Reject(e, tag, fail)

TNext ==
  \/ /\ i <= NLines
     /\ Line(Lines[i])
  \/ /\ i = NLines + 1
     /\ PrintT(ToString(<<"DONE", NLines, stat.runs, stat.rej, stat.full, stat.adopted>>))
     /\ i' = i + 1
     /\ UNCHANGED <<vars, saves, lax, stat>>

TSpec == TInit /\ [][TNext]_tvars
=============================================================================
