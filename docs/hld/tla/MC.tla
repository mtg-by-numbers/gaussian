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
TurnBase == <<"untap", "main", "attack", "cleanup">>

VARIABLES
  due,       \* a state-based action is due (a CR 704.5 condition holds)
  batch,     \* the running Sba pass gathered it and has not performed it
  staged,    \* the seats the running Sba pass found at a losing condition
  losing,    \* the seats at a losing condition (CR 704.5a to 704.5c)
  expect,    \* the seat the rules give priority to, before departures
  passed,    \* the seats that passed in succession (CR 117.4)
  lastPut,   \* 1 + the APNAP place of the round's last put (0: none yet)
  applied,   \* the entries applied to the event of the open Replace frame
  affected,  \* the seat whose choice that event is (CR 616.1)
  winners,   \* the seats GameOver named
  bad,       \* what went wrong, by name: see the invariants
  budget,    \* optional events left
  gmark      \* the rules-level state an undo mark restores

gvars == <<due, batch, staged, losing, expect, passed, lastPut, applied, affected,
           winners, bad, budget, gmark>>
allvars == <<vars, gvars>>

Spend == budget > 0 /\ budget' = budget - 1
Keep  == budget' = budget
Flag(cond, name) == bad' = IF cond THEN bad \cup {name} ELSE bad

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
  CASE Top.k = "Replace"      -> {Cardinality(Entries \ applied)}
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
    /\ SetDecision(seat, ans, kind, n)
    /\ ModelAsk(seat, kind, n)
    /\ Top.k = "Sba" => batch      \* ghost guard: the pass asks about what it gathered
    /\ IF OptionalAsk THEN Spend ELSE Keep
    /\ UNCHANGED <<due, batch, staged, losing, expect, passed, lastPut, applied,
                   affected, winners, bad, gmark>>

M_Keep == ChoiceMade_Keep /\ UNCHANGED gvars

M_Pass ==
  /\ ChoiceMade_Pass
  /\ expect' = (decision.seat + 1) % N
  /\ passed' = passed \cup {decision.seat}
  /\ UNCHANGED <<due, batch, staged, losing, lastPut, applied, affected, winners, bad,
                 budget, gmark>>

M_Act ==
  \E class \in ActClasses :
    /\ ChoiceMade_Act(class)
    /\ Spend
    /\ expect' = decision.seat
    /\ UNCHANGED <<due, batch, staged, losing, passed, lastPut, applied, affected,
                   winners, bad, gmark>>

M_Order == ChoiceMade_Order /\ UNCHANGED gvars

M_Entry ==
  \E e \in Entries :
    /\ ChoiceMade_Entry(e)
    /\ applied' = applied \cup {e}
    /\ Flag(e \in applied, "applied-twice")
    /\ UNCHANGED <<due, batch, staged, losing, expect, passed, lastPut, affected,
                   winners, budget, gmark>>

M_Pick == ChoiceMade_Pick /\ UNCHANGED gvars
M_Withdrawn == ChoiceMade_Withdrawn /\ UNCHANGED gvars

(***************************************************************************)
(* Game, Turn, Step.                                                       *)
(***************************************************************************)
(* ghost guard: turns go round in turn order (no extra turn, CR 500.7). *)
M_PushTurn    == (\E a \in Seats : a = NextActive /\ FramePush_Turn(a)) /\ UNCHANGED gvars
M_TurnBegin   == TurnBegin /\ UNCHANGED gvars
(* ghost guard: the turn's steps in order (no step skipped or inserted). *)
M_PushStep    == Top.k = "Turn" /\ FramePush_Step(Top.n) /\ UNCHANGED gvars
M_PopTurn     == FramePop_Turn /\ UNCHANGED gvars
M_StepBegin   == StepBegin /\ UNCHANGED gvars
M_PushDeclare == FramePush_Declare(1) /\ UNCHANGED gvars
M_PopDeclare  == FramePop_Declare /\ UNCHANGED gvars
M_StepEnd     == StepEnd /\ UNCHANGED gvars
(* ghost guard: the model skips no step (CR 614.10 is a replacement). *)
M_PopStep     == FramePop_Step /\ Top.pc = "ended" /\ UNCHANGED gvars

M_PushPriority ==
  /\ FramePush_Priority
  /\ expect' = active
  /\ passed' = {}
  /\ UNCHANGED <<due, batch, staged, losing, lastPut, applied, affected, winners, bad,
                 budget, gmark>>

(***************************************************************************)
(* PriorityTo and FrameSet.  The environment offers every seat and every   *)
(* word: the guards pick the one the protocol writes.                      *)
(***************************************************************************)
M_ToActive     == (\E s \in Seats : PriorityTo_Active(s)) /\ UNCHANGED gvars
M_ToNext       == (\E s \in Seats : PriorityTo_Pass(s)) /\ UNCHANGED gvars
M_ToActor      == (\E s \in Seats : PriorityTo_Actor(s)) /\ UNCHANGED gvars
M_ToHolderLeft == (\E s \in Seats : PriorityTo_HolderLeft(s)) /\ UNCHANGED gvars

Words == [passes : 0..(N + 2), live : {Top.live, Under.live, Live}, ld : BOOLEAN,
          q : BOOLEAN]

M_Depart  == (\E w \in Words : FrameSet_Depart(w)) /\ UNCHANGED gvars
M_SetPass == (\E w \in Words : FrameSet_Pass(w)) /\ UNCHANGED gvars
M_Flags   == (\E w \in Words : FrameSet_Flags(w)) /\ UNCHANGED gvars
M_Quiet   == (\E w \in Words : FrameSet_Quiet(w)) /\ UNCHANGED gvars
M_Unquiet == (\E w \in Words : FrameSet_Unquiet(w)) /\ UNCHANGED gvars

(* A round of passes ends: every live seat passed in succession (CR 117.4). *)
RoundEnds == Flag(~(Live \subseteq passed), "round")

M_AllPassed ==
  /\ \E w \in Words : FrameSet_AllPassed(w)
  /\ RoundEnds
  /\ UNCHANGED <<due, batch, staged, losing, expect, passed, lastPut, applied,
                 affected, winners, budget, gmark>>

M_PopPriority ==
  /\ FramePop_Priority
  /\ RoundEnds
  /\ UNCHANGED <<due, batch, staged, losing, expect, passed, lastPut, applied,
                 affected, winners, budget, gmark>>

M_Acted ==
  /\ \E w \in Words : FrameSet_Acted(w)
  /\ passed' = {}
  /\ UNCHANGED <<due, batch, staged, losing, expect, lastPut, applied, affected,
                 winners, bad, budget, gmark>>

M_Special ==
  /\ \E w \in Words : FrameSet_Special(w)
  /\ passed' = {}
  /\ UNCHANGED <<due, batch, staged, losing, expect, lastPut, applied, affected,
                 winners, bad, budget, gmark>>

M_LoopDone ==
  /\ \E w \in Words : FrameSet_LoopDone(w)
  /\ SbaClear                                                      \* ghost guard
  /\ UNCHANGED gvars

M_PushResolve ==
  /\ FramePush_Resolve
  /\ passed' = {}
  /\ UNCHANGED <<due, batch, staged, losing, expect, lastPut, applied, affected,
                 winners, bad, budget, gmark>>

(* One Sba pass.  The hook pushes it on a candidate; a candidate that turns
   out to be nothing costs budget. *)
M_PushSba ==
  /\ FramePush_Sba
  /\ batch' = due
  /\ staged' = losing \cap Live
  /\ IF NothingDue THEN Spend ELSE Keep
  /\ UNCHANGED <<due, losing, expect, passed, lastPut, applied, affected, winners, bad,
                 gmark>>

M_PopSba ==
  /\ FramePop_Sba
  /\ over \/ (~batch /\ staged = {})          \* ghost guard: the batch is written
  /\ over \/ LeaversGone                       \* ghost guard: the model's rest drops every row
  /\ UNCHANGED gvars

M_PushTriggerOrder ==
  /\ FramePush_TriggerOrder
  /\ SbaClear                                                      \* ghost guard
  /\ lastPut' = 0
  /\ UNCHANGED <<due, batch, staged, losing, expect, passed, applied, affected,
                 winners, bad, budget, gmark>>

(***************************************************************************)
(* Replace and TriggerOrder.                                               *)
(***************************************************************************)
M_PushReplace ==
  \E d \in Seats :
    /\ FramePush_Replace(d)
    /\ d \in Live
    /\ ~ReplaceHostWide                          \* ghost guard: the model's hosts
    /\ Spend
    /\ applied' = {}
    /\ affected' = d
    /\ UNCHANGED <<due, batch, staged, losing, expect, passed, lastPut, winners, bad,
                   gmark>>

M_PopReplace ==
  /\ FramePop_Replace
  /\ Cardinality(Entries \ applied) < 2     \* ghost guard: no choice is left
  /\ UNCHANGED gvars

M_Bound       == FrameSet_Bound /\ UNCHANGED gvars
M_PushTrigger == (\E s \in Seats : PushAbility_Trigger(s)) /\ UNCHANGED gvars
(* ghost guard: the model drops only a left seat's rows (its triggers have
   no targets). *)
M_Drop        == (\E s \in left : TriggerPut_Drop(s)) /\ UNCHANGED gvars
M_PopTriggerOrder == FramePop_TriggerOrder /\ UNCHANGED gvars

M_Put ==
  \E s \in Seats :
    /\ TriggerPut_Put(s)
    /\ lastPut' = Rank(active, s) + 1
    /\ Flag(Rank(active, s) + 1 < lastPut, "apnap")
    /\ UNCHANGED <<due, batch, staged, losing, expect, passed, applied, affected,
                   winners, budget, gmark>>

M_Round ==
  /\ FrameSet_Round
  /\ lastPut' = 0
  /\ UNCHANGED <<due, batch, staged, losing, expect, passed, applied, affected,
                 winners, bad, budget, gmark>>

M_Pend ==
  \E s \in Seats :
    /\ TriggerPend(s)
    /\ s \in Live                                \* ghost guard: no row for a leaver
    /\ \/ EffectCore                             \* ghost guard: the model's events
       \/ Run /\ Top.k = "TriggerOrder"
       \/ LoopOpen
       \/ mid.k = "reset.passes"
    /\ RowsTotal < MaxRows
    /\ Spend
    /\ UNCHANGED <<due, batch, staged, losing, expect, passed, lastPut, applied,
                   affected, winners, bad, gmark>>

(***************************************************************************)
(* Cast, Activate, Resolve.                                                *)
(***************************************************************************)
M_MarkOpen ==
  /\ MarkOpen
  /\ Top.k \notin MarkInPlace \cup (MarkHosts \ {"Resolve"})   \* ghost guard: the model's marks
  /\ mid.k \notin {"mana", "special"}
  /\ gmark' = [due |-> due, losing |-> losing]
  /\ IF Top.k = "Resolve" THEN Spend ELSE Keep
  /\ UNCHANGED <<due, batch, staged, losing, expect, passed, lastPut, applied,
                 affected, winners, bad>>

M_Rollback ==
  /\ Rollback
  /\ \/ mid.k = "concede"                         \* ghost guard: the model's refusals
     \/ mid.k = "idle" /\ Top.k \in {"Cast", "Activate"} /\ Top.pc \in {"propose", "choices"}
  /\ due' = gmark.due
  /\ losing' = gmark.losing
  /\ UNCHANGED <<batch, staged, expect, passed, lastPut, applied, affected, winners,
                 bad, budget, gmark>>

M_PushCast      == (\E kind \in {"Cast", "Activate"} : FramePush_Cast(kind))
                   /\ UNCHANGED gvars
M_PushStack     == PushStack /\ UNCHANGED gvars
M_CastCommitted == CastCommitted /\ UNCHANGED gvars
M_MarkClose ==
  /\ MarkClose
  /\ Top.pc = "committed" \/ (Top.k = "Activate" /\ Top.pc = "choices")   \* ghost guard
  /\ UNCHANGED gvars
M_PopCast       == FramePop_Cast /\ UNCHANGED gvars
M_PushMana      == (\E s \in Seats : FramePush_Mana(s)) /\ mid.k = "mana" /\ UNCHANGED gvars
M_PopMana       == FramePop_Mana /\ UNCHANGED gvars
M_PopChoose     == FramePop_Choose /\ UNCHANGED gvars
(* ghost guard: in the model a resolution ends where every handler runs (a
   departure's rest is written at once, and nothing follows GameOver). *)
M_LeaveStack    == LeaveStack_Resolved /\ Run /\ UNCHANGED gvars

M_PushChoose ==
  /\ \E s \in Seats : FramePush_Choose(s)
  /\ Top.k \notin ChooseHosts \ {"Resolve"}      \* ghost guard: the model's host
  /\ Spend
  /\ UNCHANGED <<due, batch, staged, losing, expect, passed, lastPut, applied,
                 affected, winners, bad, gmark>>

M_PopResolve ==
  /\ FramePop_Resolve
  /\ Run
  /\ expect' = active
  /\ UNCHANGED <<due, batch, staged, losing, passed, lastPut, applied, affected,
                 winners, bad, budget, gmark>>

(***************************************************************************)
(* Effect.  In an Sba pass it performs what the pass gathered, and may     *)
(* make another state-based action due (CR 704.3: the check repeats).      *)
(* Elsewhere it makes one due, or puts a seat at a losing condition.       *)
(***************************************************************************)
M_Perform ==
  /\ Effect
  /\ EffectCore                                  \* ghost guard: the model's events
  /\ InSba /\ batch
  /\ batch' = FALSE
  /\ \/ due' = FALSE /\ Keep
     \/ due' = TRUE /\ Spend
  /\ UNCHANGED <<staged, losing, expect, passed, lastPut, applied, affected, winners,
                 bad, gmark>>

M_EffectDue ==
  /\ Effect
  /\ EffectCore
  /\ ~InSba /\ ~due
  /\ due' = TRUE
  /\ Spend
  /\ UNCHANGED <<batch, staged, losing, expect, passed, lastPut, applied, affected,
                 winners, bad, gmark>>

M_EffectLosing ==
  \E s \in Live \ losing :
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
M_Concede == (\E s \in Seats : Concede(s)) /\ Asked /\ UNCHANGED gvars

M_SeatLeaves ==
  \E s \in Seats, cause \in {"lose", "concede"} :
    LET cost == IF mid.k = "idle" /\ Top.k = "Resolve" THEN 1 ELSE 0
    IN /\ SeatLeaves(s, cause)
       /\ InSba => s \in staged                                    \* ghost guard
       /\ budget >= cost
       /\ \/ due' = due /\ batch' = batch /\ budget' = budget - cost
          \/ /\ budget > cost /\ (~due \/ batch)
             /\ due' = TRUE /\ batch' = FALSE /\ budget' = budget - cost - 1
       /\ staged' = IF cause = "concede" /\ Def("stale-seat-leaves") THEN staged
                    ELSE staged \ {s}
       /\ Flag(s \in left, "left-twice")
       /\ UNCHANGED <<losing, expect, passed, lastPut, applied, affected, winners,
                      gmark>>

M_TailSet   == TailOwed_Set /\ UNCHANGED gvars
M_TailClear == TailOwed_Clear /\ UNCHANGED gvars
M_Cease     == (\E j \in 1..Len(stack) : LeaveStack_Cease(j)) /\ UNCHANGED gvars

M_GameOver ==
  \E w \in SUBSET Seats :
    /\ GameOver(w)
    /\ InSba => staged \cap Live = {}   \* ghost guard: they lose together (CR 104.4a)
    /\ winners' = w
    /\ Flag(over, "over-twice")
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
  \/ M_PushReplace \/ M_PopReplace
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
Nests(below, above) ==
  CASE below = "Game"     -> above = "Turn"
    [] below = "Turn"     -> above = "Step"
    [] below = "Step"     -> above \in {"Priority", "Declare"}
    [] below = "Priority" -> above \in {"Cast", "Activate", "Resolve", "Sba",
                                        "TriggerOrder"}
    [] below = "Resolve"  -> above \in {"Choose", "Replace", "Cast", "Activate"}
    [] below = "Sba"      -> above = "Replace"
    [] OTHER              -> FALSE
WellFormed ==
  /\ frames[1].k = "Game"
  /\ \A j \in 2..Depth : Nests(frames[j - 1].k, frames[j].k)
  /\ Asked => decision.fr = Depth /\ Top.k \in Posers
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

(* P-SBA (CR 704.3, 117.5): no seat has priority while a state-based action
   is due. *)
SbaBeforePrio == AtPriority => NothingDue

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
LeaversCleared == Awaiting => LeaversGone
TailFirst      == Awaiting /\ tailOwed => Top.k = "Replace"
GameEnds       == Awaiting => NLive >= 2
OverOnce       == "over-twice" \notin bad
OverRight      == over => NLive <= 1 /\ winners = Live

(* P-OPT (27 "Pick lists"): a question has an option; a question the rules
   answer alone is not asked (one trigger to order, one entry to apply). *)
Options ==
  Asked =>
    /\ decision.n >= 1
    /\ decision.kind = "TriggerOrder" => decision.n >= 2
    /\ Top.k \in {"Replace", "Sba"} => decision.n >= 2
    /\ decision.kind = "Mulligan" => decision.n = 2

(* P-PROG: the engine always reaches a decision or the end of the game, and
   a handler's rows are all written.  Checked under Spec's fairness, with
   deadlock checking on (a finished game stutters by M_Done). *)
Progress       == []<>(Asked \/ over)
HandlersFinish == (mid.k # "idle") ~> (mid.k = "idle")
=============================================================================
