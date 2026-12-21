--------------------------------- MODULE MC ---------------------------------
(***************************************************************************)
(* The model check of Control.tla.  Control holds the protocol state, a    *)
(* function of the event rows.  This module adds what the rows do not      *)
(* carry, the rules-level state, as ghost variables: is a state-based      *)
(* action due, which seats are at a losing condition, which seat the rules *)
(* give priority to, who has passed, which entries a replacement choice    *)
(* applied.  Each action here is a Control action joined with its ghost    *)
(* update, and the properties P-PRIO, P-SBA, P-TRIG, P-REPL, P-LEAVE,      *)
(* P-OPT, P-WF and P-PROG are stated over both.  A ghost never feeds a     *)
(* Control variable: it only limits which rows the environment offers      *)
(* (the conjuncts marked "ghost guard") and records what happened.         *)
(*                                                                         *)
(* README.md beside this file has the property table, the bounds and the   *)
(* numbers.                                                                *)
(***************************************************************************)
EXTENDS Control

CONSTANTS
  Budget,    \* how many optional events one behaviour has (see Spend)
  MaxRows    \* how many trigger rows wait at once

ASSUME Budget \in Nat /\ MaxRows \in Nat

Entries == 1..3   \* the replacement entries that apply to one event

(* The turns a config walks (a config file cannot spell a sequence). *)
TurnBase  == <<"untap", "main", "attack", "cleanup">>
TurnShort == <<"main">>

VARIABLES
  due,       \* a state-based action is due (a CR 704.5 condition holds)
  batch,     \* the running Sba pass gathered it and has not performed it
  staged,    \* the seats the running Sba pass found at a losing condition
  losing,    \* the seats at a losing condition (CR 704.5a to 704.5c)
  expect,    \* the seat the rules give priority to, before departures
  passed,    \* the seats that passed in succession (CR 117.4)
  lastPut,   \* 1 + the APNAP place of the round's last put (0: none yet)
  applied,   \* the entries applied to the event a replacement choice is for
  affected,  \* the seat whose choice that event is (CR 616.1); NoSeat: no event
  winners,   \* the seats GameOver named
  bad,       \* what went wrong, by name: see the invariants
  budget,    \* optional events left
  gmark      \* the rules-level state an undo mark restores

gvars == <<due, batch, staged, losing, expect, passed, lastPut, applied, affected,
           winners, bad, budget, gmark>>
nobad == <<due, batch, staged, losing, expect, passed, lastPut, applied, affected,
           winners, budget, gmark>>
allvars == <<vars, gvars>>

Spend == budget > 0 /\ budget' = budget - 1
Keep  == budget' = budget
If(cond, name) == IF cond THEN {name} ELSE {}
Flag(cond, name) == bad' = bad \cup If(cond, name)

(* ghost guard: the event whose Replace frame has just popped is not over
   (an entry is left, or its decision was withdrawn): the handler that
   popped the frame pushes the event's next frame before any other row
   (07 "Flow").  Every other action waits for it. *)
More == affected # NoSeat /\ Top.k # "Replace"

NothingDue == ~due /\ losing \cap Live = {}
(* ghost guard: CR 117.5's loop goes past the state-based check only when
   nothing is due, or the last pass found nothing (the quiet mark). *)
SbaClear == \/ Top.q
            \/ NothingDue
            \/ Def("sba-check-needs-stack") /\ stack = <<>>
RowsTotal == LET Sum[k \in 0..N] == IF k = 0 THEN 0
                                    ELSE Sum[k - 1] + pending[k - 1] + held[k - 1]
             IN Sum[N]
InSba == mid.k = "idle" /\ Top.k = "Sba"

MCInit ==
  /\ Init
  /\ due = FALSE /\ batch = FALSE /\ staged = {} /\ losing = {}
  /\ expect = 0 /\ passed = {} /\ lastPut = 0
  /\ applied = {} /\ affected = NoSeat /\ winners = {} /\ bad = {}
  /\ budget = Budget
  /\ gmark = [due |-> FALSE, losing |-> {}]

(***************************************************************************)
(* Decisions.  The count is the true number of options for a replacement   *)
(* choice (the entries not yet applied); for the other kinds the           *)
(* environment may offer any small count and the guard decides.            *)
(***************************************************************************)
Kinds == {"Priority", "TriggerOrder", "Mulligan", "Declare", "Choose"}
CountsAt ==
  CASE Top.k = "Replace"      -> {Cardinality(Entries \ Top.set)}   \* what the frame says is left
    [] Top.k = "TriggerOrder" -> 0..MaxRows
    [] Top.k = "Game"         -> 1..3
    [] Top.k = "Priority"     -> 0..2
    [] Top.k = "Sba"          -> 1..2
    [] OTHER                  -> 0..1
OptionalAsk == Top.k \in {"Cast", "Activate", "Declare"}

(* ghost guard: the model's frames pose one kind each, the seats keep in
   seat order, a cast asks after its object is on the stack and a
   resolution asks through a Choose frame (Control's guards are wider: see
   README "What the recorded runs added"). *)
ModelAsk(seat, kind, n) ==
  /\ kind = PoseKind
  /\ Top.k = "Game" => seat = MullSeat /\ n = 2
  /\ Top.k \in {"Cast", "Activate"} => Top.pc = "choices" /\ seat = Top.seat
  /\ Top.k # "Resolve"

M_SetDecision ==
  \E seat \in Seats, ans \in Seats, kind \in Kinds, n \in CountsAt :
    /\ ~More
    /\ SetDecision(seat, ans, kind, n)
    /\ ModelAsk(seat, kind, n)
    /\ IF OptionalAsk THEN Spend ELSE Keep
    /\ UNCHANGED <<due, batch, staged, losing, expect, passed, lastPut, applied,
                   affected, winners, bad, gmark>>

(* The session offers an answer from any seat: the guard takes the
   answerer's. *)
ByFlag(by) == Flag(by # decision.ans, "answered-by-other")

M_Keep == ~More /\ (\E by \in Seats : ChoiceMade_Keep(by) /\ ByFlag(by)) /\ UNCHANGED nobad

M_Pass ==
  \E by \in Seats :
    /\ ~More
    /\ ChoiceMade_Pass(by)
    /\ ByFlag(by)
    /\ expect' = (decision.seat + 1) % N
    /\ passed' = passed \cup {decision.seat}
    /\ UNCHANGED <<due, batch, staged, losing, lastPut, applied, affected, winners,
                   budget, gmark>>

M_Act ==
  \E class \in ActClasses, by \in Seats :
    /\ ~More
    /\ ChoiceMade_Act(class, by)
    /\ ByFlag(by)
    /\ Spend
    /\ expect' = decision.seat
    /\ UNCHANGED <<due, batch, staged, losing, passed, lastPut, applied, affected,
                   winners, gmark>>

M_Order == ~More /\ (\E by \in Seats : ChoiceMade_Order(by) /\ ByFlag(by)) /\ UNCHANGED nobad

M_Entry ==
  \E e \in Entries, by \in Seats :
    /\ ~More
    /\ ChoiceMade_Entry(e, by)
    /\ applied' = applied \cup {e}
    /\ bad' = bad \cup If(e \in applied, "applied-twice")
                  \cup If(by # decision.ans, "answered-by-other")
    /\ UNCHANGED <<due, batch, staged, losing, expect, passed, lastPut, affected,
                   winners, budget, gmark>>

M_Pick == ~More /\ (\E by \in Seats : ChoiceMade_Pick(by) /\ ByFlag(by)) /\ UNCHANGED nobad
M_Withdrawn == ~More /\ ChoiceMade_Withdrawn /\ UNCHANGED gvars

(***************************************************************************)
(* Game, Turn, Step.                                                       *)
(***************************************************************************)
(* ghost guard: turns go round in turn order (no extra turn, CR 500.7). *)
M_PushTurn    == ~More /\ (\E a \in Seats : a = NextActive /\ FramePush_Turn(a)) /\ UNCHANGED gvars
M_TurnBegin   == ~More /\ TurnBegin /\ UNCHANGED gvars
(* ghost guard: the turn's steps in order (no step skipped or inserted). *)
M_PushStep    == ~More /\ Top.k = "Turn" /\ FramePush_Step(Top.n) /\ UNCHANGED gvars
M_PopTurn     == ~More /\ FramePop_Turn /\ UNCHANGED gvars
M_StepBegin   == ~More /\ StepBegin /\ UNCHANGED gvars
M_PushDeclare == ~More /\ FramePush_Declare(1) /\ UNCHANGED gvars
M_PopDeclare  == ~More /\ FramePop_Declare /\ UNCHANGED gvars
M_StepEnd     == ~More /\ StepEnd /\ UNCHANGED gvars
(* ghost guard: the model skips no step (CR 614.10 is a replacement). *)
M_PopStep     == ~More /\ FramePop_Step /\ Top.pc = "ended" /\ UNCHANGED gvars

M_PushPriority ==
  /\ ~More
  /\ FramePush_Priority
  /\ expect' = active
  /\ passed' = {}
  /\ UNCHANGED <<due, batch, staged, losing, lastPut, applied, affected, winners, bad,
                 budget, gmark>>

(***************************************************************************)
(* PriorityTo and FrameSet.  The environment offers every seat and every   *)
(* word: the guards pick the one the protocol writes.                      *)
(***************************************************************************)
M_ToActive     == ~More /\ (\E s \in Seats : PriorityTo_Active(s)) /\ UNCHANGED gvars
M_ToNext       == ~More /\ (\E s \in Seats : PriorityTo_Pass(s)) /\ UNCHANGED gvars
M_ToActor      == ~More /\ (\E s \in Seats : PriorityTo_Actor(s)) /\ UNCHANGED gvars
M_ToHolderLeft == ~More /\ (\E s \in Seats : PriorityTo_HolderLeft(s)) /\ UNCHANGED gvars

Words == [passes : 0..(N + 2), live : {Top.live, Under.live, Live}, ld : BOOLEAN,
          q : BOOLEAN]

M_Depart  == ~More /\ (\E w \in Words : FrameSet_Depart(w)) /\ UNCHANGED gvars
M_SetPass == ~More /\ (\E w \in Words : FrameSet_Pass(w)) /\ UNCHANGED gvars
M_Flags   == ~More /\ (\E w \in Words : FrameSet_Flags(w)) /\ UNCHANGED gvars
M_Quiet   == ~More /\ (\E w \in Words : FrameSet_Quiet(w)) /\ UNCHANGED gvars
M_Unquiet == ~More /\ (\E w \in Words : FrameSet_Unquiet(w)) /\ UNCHANGED gvars

(* A round of passes ends: every live seat passed in succession (CR 117.4). *)
RoundEnds == Flag(~(Live \subseteq passed), "round")

M_AllPassed ==
  /\ ~More
  /\ \E w \in Words : FrameSet_AllPassed(w)
  /\ RoundEnds
  /\ UNCHANGED <<due, batch, staged, losing, expect, passed, lastPut, applied,
                 affected, winners, budget, gmark>>

M_PopPriority ==
  /\ ~More
  /\ FramePop_Priority
  /\ RoundEnds
  /\ UNCHANGED <<due, batch, staged, losing, expect, passed, lastPut, applied,
                 affected, winners, budget, gmark>>

M_Acted ==
  /\ ~More
  /\ \E w \in Words : FrameSet_Acted(w)
  /\ passed' = {}
  /\ UNCHANGED <<due, batch, staged, losing, expect, lastPut, applied, affected,
                 winners, bad, budget, gmark>>

M_Special ==
  /\ ~More
  /\ \E w \in Words : FrameSet_Special(w)
  /\ passed' = {}
  /\ UNCHANGED <<due, batch, staged, losing, expect, lastPut, applied, affected,
                 winners, bad, budget, gmark>>

M_LoopDone ==
  /\ ~More
  /\ \E w \in Words : FrameSet_LoopDone(w)
  /\ SbaClear                                                      \* ghost guard
  /\ UNCHANGED gvars

M_PushResolve ==
  /\ ~More
  /\ FramePush_Resolve
  /\ passed' = {}
  /\ UNCHANGED <<due, batch, staged, losing, expect, lastPut, applied, affected,
                 winners, bad, budget, gmark>>

(* One Sba pass.  The hook pushes it on a candidate; a candidate that turns
   out to be nothing costs budget. *)
M_PushSba ==
  /\ ~More
  /\ FramePush_Sba
  /\ batch' = due
  /\ staged' = losing \cap Live
  /\ IF NothingDue THEN Spend ELSE Keep
  /\ UNCHANGED <<due, losing, expect, passed, lastPut, applied, affected, winners, bad,
                 gmark>>

M_PopSba ==
  /\ ~More
  /\ FramePop_Sba
  /\ over \/ (~batch /\ staged = {})          \* ghost guard: the batch is written
  /\ over \/ LeaversGone                       \* ghost guard: the model's rest drops every row
  /\ UNCHANGED gvars

(* The trigger hook runs after the state-based check (CR 117.5). *)
M_PushTriggerOrder ==
  /\ ~More
  /\ FramePush_TriggerOrder
  /\ SbaClear                                                      \* ghost guard
  /\ lastPut' = 0
  /\ Flag(~SbaClear, "put-before-check")
  /\ UNCHANGED <<due, batch, staged, losing, expect, passed, applied, affected,
                 winners, budget, gmark>>

(***************************************************************************)
(* Replace and TriggerOrder.                                               *)
(***************************************************************************)
(* A new event needs a choice: a frame with nothing applied.  One event at a
   time; its host is a resolution, the Sba pass at its choice, or the rest
   of a concession or of a lose-the-game effect (the bit is then owed; an
   Sba pass's own rest that waits on a choice is not explored). *)
M_PushReplace ==
  \E d \in Seats :
    /\ ~More
    /\ FramePush_Replace(d, Top.ev + 1, {})
    /\ d \in Live
    /\ affected = NoSeat                          \* ghost guard: one event at a time
    /\ ~ReplaceHostWide \/ (TailCtx /\ tailOwed)  \* ghost guard: the model's hosts
    /\ Spend
    /\ applied' = {}
    /\ affected' = d
    /\ UNCHANGED <<due, batch, staged, losing, expect, passed, lastPut, winners, bad,
                   gmark>>

(* The event's next frame (More): what it carries is the guard's matter. *)
NextFrame == \E ap \in SUBSET Entries : FramePush_Replace(affected, Top.ev, ap)
M_PushReplaceNext == More /\ NextFrame /\ UNCHANGED gvars
(* ghost: an event whose host can propose no more (its batch ended with a
   departure) is over; it is not posed again. *)
M_EventOver ==
  /\ More
  /\ ~ENABLED NextFrame
  /\ affected' = NoSeat
  /\ UNCHANGED <<vars, due, batch, staged, losing, expect, passed, lastPut, applied,
                 winners, bad, budget, gmark>>

(* The frame pops with its answer, with its decision withdrawn, or unasked
   when fewer than two entries are left: the last one applies unasked
   (CR 616.1), and the event is over.  Else the event goes on. *)
M_PopReplace ==
  /\ ~More
  /\ FramePop_Replace
  /\ Top.pc # "choose" \/ Cardinality(Entries \ Top.set) < 2   \* ghost guard: the model's frame asks when it may
  /\ affected' = IF Top.pc = "choose" \/ (Top.pc = "answered" /\ applied = Entries)
                 THEN NoSeat ELSE affected
  /\ UNCHANGED <<due, batch, staged, losing, expect, passed, lastPut, applied, winners,
                 bad, budget, gmark>>

M_Bound       == ~More /\ FrameSet_Bound /\ UNCHANGED gvars
M_PushTrigger == ~More /\ (\E s \in Seats : PushAbility_Trigger(s)) /\ UNCHANGED gvars
(* ghost guard: the model drops only a left seat's rows (its triggers have
   no targets). *)
M_Drop        == ~More /\ (\E s \in left : TriggerPut_Drop(s)) /\ UNCHANGED gvars
M_PopTriggerOrder == ~More /\ FramePop_TriggerOrder /\ UNCHANGED gvars

M_Put ==
  \E s \in Seats :
    /\ ~More
    /\ TriggerPut_Put(s)
    /\ lastPut' = Rank(active, s) + 1
    /\ Flag(Rank(active, s) + 1 < lastPut, "apnap")
    /\ UNCHANGED <<due, batch, staged, losing, expect, passed, applied, affected,
                   winners, budget, gmark>>

M_Round ==
  /\ ~More
  /\ FrameSet_Round
  /\ lastPut' = 0
  /\ UNCHANGED <<due, batch, staged, losing, expect, passed, applied, affected,
                 winners, bad, budget, gmark>>

M_Pend ==
  \E s \in Seats :
    /\ ~More
    /\ TriggerPend(s)
    /\ s \in Live                                \* ghost guard: no row for a leaver
    /\ \/ EffectCore                             \* ghost guard: the model's events
       \/ Run /\ Top.k = "TriggerOrder"
       \/ LoopOpen
       \/ mid.k = "reset.passes"
       \/ Run /\ Top.k \in {"Cast", "Activate"} /\ Top.pc = "committed"  \* the commit's own
    /\ RowsTotal < MaxRows
    /\ Spend
    /\ UNCHANGED <<due, batch, staged, losing, expect, passed, lastPut, applied,
                   affected, winners, bad, gmark>>

(***************************************************************************)
(* Cast, Activate, Resolve.                                                *)
(***************************************************************************)
M_MarkOpen ==
  /\ ~More
  /\ MarkOpen
  /\ Top.k \notin MarkInPlace \cup (MarkHosts \ {"Resolve"})   \* ghost guard: the model's marks
  /\ mid.k \notin {"mana", "special"}
  /\ gmark' = [due |-> due, losing |-> losing]
  /\ IF Top.k = "Resolve" THEN Spend ELSE Keep
  /\ UNCHANGED <<due, batch, staged, losing, expect, passed, lastPut, applied,
                 affected, winners, bad>>

M_Rollback ==
  /\ ~More
  /\ Rollback
  /\ \/ mid.k = "concede"                         \* ghost guard: the model's refusals
     \/ mid.k = "idle" /\ Top.k \in {"Cast", "Activate"} /\ Top.pc \in {"propose", "choices"}
  /\ due' = gmark.due
  /\ losing' = gmark.losing
  /\ UNCHANGED <<batch, staged, expect, passed, lastPut, applied, affected, winners,
                 bad, budget, gmark>>

M_PushCast      == ~More /\ (\E kind \in {"Cast", "Activate"} : FramePush_Cast(kind))
                   /\ UNCHANGED gvars
M_PushStack     == ~More /\ PushStack /\ UNCHANGED gvars
M_CastCommitted == ~More /\ CastCommitted /\ UNCHANGED gvars
M_MarkClose ==
  /\ ~More
  /\ MarkClose
  /\ Top.pc = "committed" \/ (Top.k = "Activate" /\ Top.pc = "choices")   \* ghost guard
  /\ UNCHANGED gvars
M_PopCast       == ~More /\ FramePop_Cast /\ UNCHANGED gvars
M_PushMana      == ~More /\ (\E s \in Seats : FramePush_Mana(s)) /\ mid.k = "mana" /\ UNCHANGED gvars
M_PopMana       == ~More /\ FramePop_Mana /\ UNCHANGED gvars
M_PopChoose     == ~More /\ FramePop_Choose /\ UNCHANGED gvars
(* A resolution in which a seat lost ends before the departure's rest (13
   "Split departure"): the guards are Control's RunR. *)
M_LeaveStack    == ~More /\ LeaveStack_Resolved /\ UNCHANGED gvars

M_PushChoose ==
  /\ ~More
  /\ \E s \in Seats : FramePush_Choose(s)
  /\ Top.k \notin ChooseHosts \ {"Resolve"}      \* ghost guard: the model's host
  /\ Spend
  /\ UNCHANGED <<due, batch, staged, losing, expect, passed, lastPut, applied,
                 affected, winners, bad, gmark>>

M_PopResolve ==
  /\ ~More
  /\ FramePop_Resolve
  /\ expect' = active
  /\ UNCHANGED <<due, batch, staged, losing, passed, lastPut, applied, affected,
                 winners, bad, budget, gmark>>

(***************************************************************************)
(* Effect.  In an Sba pass it performs what the pass gathered, and may     *)
(* make another state-based action due (CR 704.3: the check repeats).      *)
(* Elsewhere it makes one due, or puts a seat at a losing condition.       *)
(***************************************************************************)
M_Perform ==
  /\ ~More
  /\ Effect
  /\ EffectCore                                  \* ghost guard: the model's events
  /\ InSba /\ batch
  /\ batch' = FALSE
  /\ \/ due' = FALSE /\ Keep
     \/ due' = TRUE /\ Spend
  /\ UNCHANGED <<staged, losing, expect, passed, lastPut, applied, affected, winners,
                 bad, gmark>>

M_EffectDue ==
  /\ ~More
  /\ Effect
  /\ EffectCore
  /\ ~InSba /\ ~due
  /\ due' = TRUE
  /\ Spend
  /\ UNCHANGED <<batch, staged, losing, expect, passed, lastPut, applied, affected,
                 winners, bad, gmark>>

M_EffectLosing ==
  \E s \in Live \ losing :
    /\ ~More
    /\ Effect
    /\ EffectCore
    /\ ~InSba
    /\ losing' = losing \cup {s}
    /\ Spend
    /\ UNCHANGED <<due, batch, staged, expect, passed, lastPut, applied, affected,
                   winners, bad, gmark>>

(***************************************************************************)
(* Leaving.  A departure may void what the running pass gathered and make  *)
(* another state-based action due (an object of the leaver was its         *)
(* subject).  The Sba pass writes SeatLeaves for the seats it staged; a    *)
(* seat that conceded meanwhile is forgotten (#424).                       *)
(***************************************************************************)
(* ghost guard: the session concedes at a decision. *)
M_Concede == ~More /\ (\E s \in Seats : Concede(s)) /\ Asked /\ UNCHANGED gvars

M_SeatLeaves ==
  \E s \in Seats, cause \in {"lose", "concede"} :
    LET cost == IF mid.k = "idle" /\ Top.k = "Resolve" THEN 1 ELSE 0
    IN /\ ~More
       /\ SeatLeaves(s, cause)
       /\ InSba => s \in staged                                    \* ghost guard
       /\ budget >= cost
       /\ \/ due' = due /\ batch' = batch /\ budget' = budget - cost
          \/ /\ budget > cost /\ (~due \/ batch)
             /\ due' = TRUE /\ batch' = FALSE /\ budget' = budget - cost - 1
       /\ staged' = IF cause = "concede" /\ Def("stale-seat-leaves") THEN staged
                    ELSE staged \ {s}
       /\ bad' = bad \cup If(s \in left, "left-twice")
                     \cup If(InSba /\ s \notin staged, "unstaged-leaver")
                     \cup If(mid.k = "concede" /\ s # mid.seat, "wrong-leaver")
       /\ UNCHANGED <<losing, expect, passed, lastPut, applied, affected, winners,
                      gmark>>

M_TailSet   == ~More /\ TailOwed_Set /\ UNCHANGED gvars
M_TailClear == ~More /\ TailOwed_Clear /\ UNCHANGED gvars
M_Cease     == ~More /\ (\E j \in 1..Len(stack) : LeaveStack_Cease(j)) /\ UNCHANGED gvars

M_GameOver ==
  \E w \in SUBSET Seats :
    /\ ~More
    /\ GameOver(w)
    /\ InSba => staged \cap Live = {}   \* ghost guard: they lose together (CR 104.4a)
    /\ winners' = w
    /\ bad' = bad \cup If(over, "over-twice")
                  \cup If(InSba /\ staged \cap Live # {}, "losers-apart")
    /\ UNCHANGED <<due, batch, staged, losing, expect, passed, lastPut, applied,
                   affected, budget, gmark>>

M_Done == Done /\ UNCHANGED gvars

(***************************************************************************)
(* Next.  Answers and concessions are the players' steps; everything else  *)
(* is the engine's.                                                        *)
(***************************************************************************)
Players ==
  \/ M_Keep \/ M_Pass \/ M_Act \/ M_Order \/ M_Entry \/ M_Pick \/ M_Concede

Engine ==
  \/ M_SetDecision \/ M_Withdrawn
  \/ M_PushTurn \/ M_TurnBegin \/ M_PushStep \/ M_PopTurn \/ M_StepBegin
  \/ M_PushDeclare \/ M_PopDeclare \/ M_PushPriority \/ M_StepEnd \/ M_PopStep
  \/ M_ToActive \/ M_ToNext \/ M_ToActor \/ M_ToHolderLeft
  \/ M_Depart \/ M_SetPass \/ M_AllPassed \/ M_Acted \/ M_Flags \/ M_Special
  \/ M_LoopDone \/ M_Quiet \/ M_Unquiet
  \/ M_PopPriority \/ M_PushResolve \/ M_PushSba \/ M_PopSba \/ M_PushTriggerOrder
  \/ M_PushReplace \/ M_PushReplaceNext \/ M_EventOver \/ M_PopReplace
  \/ M_Bound \/ M_PushTrigger \/ M_Put \/ M_Drop \/ M_Round \/ M_PopTriggerOrder
  \/ M_Pend
  \/ M_MarkOpen \/ M_PushCast \/ M_PushStack \/ M_CastCommitted \/ M_MarkClose
  \/ M_PopCast \/ M_Rollback \/ M_PushMana \/ M_PopMana
  \/ M_PushChoose \/ M_PopChoose \/ M_LeaveStack \/ M_PopResolve
  \/ M_Perform \/ M_EffectDue \/ M_EffectLosing
  \/ M_SeatLeaves \/ M_TailSet \/ M_Cease \/ M_TailClear \/ M_GameOver

Next == Players \/ Engine \/ M_Done

(* Fairness: the engine does not stop while it has a row to write.  The
   players are not fair: a decision may wait forever. *)
Spec == MCInit /\ [][Next]_allvars /\ WF_allvars(Engine)

(***************************************************************************)
(* Properties.  Awaiting: a decision waits for its answer.                 *)
(***************************************************************************)
Awaiting == Asked /\ mid.k = "idle"
AtPriority == Awaiting /\ decision.kind = "Priority"

GhostOK ==
  /\ due \in BOOLEAN /\ batch \in BOOLEAN
  /\ staged \subseteq Seats /\ losing \subseteq Seats /\ passed \subseteq Seats
  /\ expect \in Seats /\ lastPut \in 0..N
  /\ applied \subseteq Entries /\ affected \in 0..N /\ winners \subseteq Seats
  /\ budget \in 0..Budget

(* P-WF: the frame stack is well formed and the decision belongs to its top. *)
(* 04 "The frame state machine": the frames of the turn nest in one way;
   Choose, Replace and a mana ability's Activate frame are pushed above
   whichever frame needs them (Control's host sets; a Replace frame also
   above any frame, for a batch of a departure's rest). *)
Spine(below, above) ==
  CASE below = "Game"     -> above = "Turn"
    [] below = "Turn"     -> above = "Step"
    [] below = "Step"     -> above \in {"Priority", "Declare", "Sba", "TriggerOrder"}
    [] below = "Priority" -> above \in {"Cast", "Activate", "Resolve", "Sba",
                                        "TriggerOrder"}
    [] below = "Resolve"  -> above \in {"Cast", "Activate"}
    [] OTHER              -> FALSE
Nests(below, above) ==
  \/ Spine(below, above)
  \/ above = "Choose" /\ below \in ChooseHosts
  \/ above = "Activate" /\ below \in ManaHosts
  \/ above = "Replace"
WellFormed ==
  /\ frames[1].k = "Game"
  /\ \A j \in 2..Depth : Nests(frames[j - 1].k, frames[j].k)
  /\ Awaiting => decision.fr = Depth /\ Top.k \in Posers
  /\ mark.open => \/ mid.k = "frame.push"
                  \/ \E j \in 2..Depth : frames[j].k \in {"Cast", "Activate"}
  /\ Cardinality(Resolving) <= 1
  /\ Resolving # {} => \E j \in 2..Depth : frames[j].k = "Resolve"

(* P-PRIO (CR 117.3, 117.4): the seat asked is the one the rules name, no
   seat is asked once all have passed in succession, and a round of passes
   ends only when all have. *)
PrioRight        == AtPriority => decision.seat = FirstLive(expect)
PrioNotAllPassed == AtPriority => ~(Live \subseteq passed)
RoundSound       == "round" \notin bad
(* The frame's counter is the count of live seats that passed (CR 117.4). *)
CounterIsPassed  == (Top.k = "Priority" /\ mid.k = "idle" /\ Top.live = Live)
                      => Top.passes = Cardinality(passed \cap Live)
(* No seat has priority in the untap step (CR 502.4), nor in a cleanup step
   in which nothing happened (CR 514.3). *)
PriorityStep     == AtPriority =>
                      /\ StepOf(Under) # "untap"
                      /\ StepOf(Under) = "cleanup" => Under.q

(* P-SBA (CR 704.3, 117.5): no seat has priority while a state-based action
   is due. *)
SbaBeforePrio  == AtPriority => NothingDue
(* CR 117.5: the triggers are put after the check, not before it. *)
CheckBeforePut == "put-before-check" \notin bad

(* P-TRIG (CR 603.3b): no seat has priority while a trigger waits, and the
   puts of one round are in APNAP order. *)
TrigBeforePrio == AtPriority => NoRowsLeft
ApnapOrder     == "apnap" \notin bad

(* P-REPL (CR 616.1, 614.5): the affected seat chooses, and an entry
   applies once to an event. *)
ReplDecider == Awaiting /\ Top.k = "Replace" => decision.seat = affected
ReplOnce    == "applied-twice" \notin bad

(* P-LEAVE (CR 800.4a, 104.2a, 104.4a): a seat leaves once; no decision
   waits on a seat that left, or while something a leaver controls is on
   the stack or pending, or while the rest of a departure is owed, or when
   one seat is left; the game ends once and names who is left. *)
LeaveOnce      == "left-twice" \notin bad
AnswererLive   == Awaiting => decision.ans \in Live
DeciderLive    == Awaiting /\ Top.k # "Replace" => decision.seat \in Live
LeaversCleared == Awaiting => LeaversGone \/ (tailOwed /\ Top.k = "Replace")
TailFirst      == Awaiting /\ tailOwed => Top.k = "Replace"
GameEnds       == Awaiting => NLive >= 2
OverOnce       == "over-twice" \notin bad
OverRight      == over => NLive <= 1 /\ winners = Live
(* The seat that answers is the decision's answerer; the seat a concession
   removes is the one that conceded; a concession never undoes another
   seat's open action (CR 734.1, #433). *)
AnswerByAnswerer  == "answered-by-other" \notin bad
LeaverConcedes    == "wrong-leaver" \notin bad
BystanderMarkKept == mid.k = "concede" /\ mark.open
                       => mark.seat = mid.seat \/ decision.seat = mid.seat
(* The Sba pass removes the seats it found at a losing condition and no
   other (CR 704.5a to 704.5c), and they lose together (CR 104.4a). *)
LosersGathered == "unstaged-leaver" \notin bad
LosersTogether == "losers-apart" \notin bad

(* P-OPT (27 "Pick lists"): a question has an option; a question the rules
   answer alone is not asked (one trigger to order, one entry to apply). *)
Poser == IF decision.fr \in 1..Depth THEN frames[decision.fr] ELSE NoFrame
Options ==
  Asked =>
    /\ decision.n >= 1
    /\ decision.kind = "TriggerOrder" => decision.n >= 2
    /\ Poser.k \in {"Replace", "Sba"} => decision.n >= 2
    /\ decision.kind = "Mulligan" => decision.n = 2

(* P-PROG: the engine always reaches a decision or the end of the game, and
   a handler's rows are all written.  Checked under Spec's fairness, with
   deadlock checking on (a finished game stutters by M_Done). *)
(* A decision that waits has an answer its answerer can give (the deadlock
   check cannot see this: a concession is always enabled). *)
Answerable == Awaiting => ENABLED (M_Keep \/ M_Pass \/ M_Act \/ M_Order \/ M_Entry \/ M_Pick)

Progress       == []<>(Asked \/ over)
HandlersFinish == (mid.k # "idle") ~> (mid.k = "idle")
=============================================================================
