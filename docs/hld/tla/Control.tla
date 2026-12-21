------------------------------ MODULE Control ------------------------------
(***************************************************************************)
(* The control protocol of the engine, one action per row of the control   *)
(* stream (docs/hld/spec/events.toml): FramePush, FramePop, FrameSet,      *)
(* SetDecision, ChoiceMade, PriorityTo, TurnBegin, StepBegin, StepEnd,     *)
(* PushSpell, PushAbility, PopStack, CastCommitted, TriggerPend,           *)
(* TriggerPut, SeatLeaves, TailOwed, GameOver, MarkOpen, MarkClose, the    *)
(* rollback to an undo mark, and one action, Effect, for every other rules *)
(* event.  A concession is a session command given between two engine      *)
(* calls, so it is an action of its own (Concede).                         *)
(*                                                                         *)
(* Design: docs/hld/04-control-stack.md (frames, the Priority handler, the *)
(* quiet mark, rollback), 05 (cast, resolve), 07 (the Replace frame), 08   *)
(* (trigger placement), 09 (the Sba pass), 13 (Leave, split departure).    *)
(* README.md beside this file maps each event kind to its actions and each *)
(* property to its guards.                                                 *)
(*                                                                         *)
(* Every action is Guard /\ Effect.  A guard is an operator G_X(.., i)     *)
(* giving conjunct i as a pair <<name, truth>>; Holds asks for all of them *)
(* and FailedX returns the names of those that fail, so a driver can say   *)
(* why a row is refused.  A conjunct's comment names the property it       *)
(* serves: P-PRIO, P-SBA, P-TRIG, P-REPL, P-LEAVE, P-PROG, P-OPT, P-WF.    *)
(*                                                                         *)
(* The protocol state is a function of the rows: no variable here needs a  *)
(* guess when the actions are driven from a trace.  Rules-level state (a   *)
(* state-based condition holds, which entries apply, who has passed) is in *)
(* MC.tla.  Defects is the set of seeded defects, empty in the protocol.   *)
(***************************************************************************)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS
  N,        \* seats; turn order is seat order (CR 101.4, 13 "APNAP")
  Steps,    \* the turn's steps in order, each one of StepIds
  Defects   \* names of the seeded defects that are on ({} is the protocol)

StepIds == {"untap", "upkeep", "draw", "main", "begincombat", "attack", "block",
            "damage", "endcombat", "end", "cleanup"}

ASSUME N \in Nat /\ N >= 2
ASSUME Steps \in Seq(StepIds) /\ Len(Steps) >= 1

VARIABLES
  frames,    \* the control stack, bottom first
  decision,  \* the decision record (NoDecision when none is posed)
  mid,       \* the rows the running handler still owes (Idle between handlers)
  holder,    \* the priority holder (written by PriorityTo)
  active,    \* the active seat
  stack,     \* the stack, bottom first: [ctl, res] (res: it is resolving)
  pending,   \* pending trigger rows of this round, by controller
  held,      \* rows that triggered while a round was being put (CR 603.3b)
  left,      \* seats that left the game
  tailOwed,  \* the tail-owed bit (13 "Split departure")
  over,      \* GameOver was written
  mark       \* the open undo mark and what a rollback restores

vars == <<frames, decision, mid, holder, active, stack, pending, held, left,
          tailOwed, over, mark>>

Seats  == 0..(N - 1)
NoSeat == N
Def(d) == d \in Defects

(***************************************************************************)
(* Records.  Every frame has every field, so a guard reads any of them on  *)
(* any kind: k kind, pc stage, seat (whose frame it is), the Priority      *)
(* frame's pass counter, live seats, loop-done flag ld and quiet mark q, a *)
(* small number n and a set.  A Replace frame's ev is the event its choice *)
(* is for and its set the entries already applied to that event; the frame *)
(* under it keeps both (ev, ap) as the Replace frame pops, for the event's *)
(* next frame (07 "Flow").                                                 *)
(***************************************************************************)
FrameKinds == {"Game", "Turn", "Step", "Priority", "Cast", "Activate", "Resolve",
               "Choose", "TriggerOrder", "Sba", "Replace", "Declare"}

Fr(k, pc, seat) ==
  [k |-> k, pc |-> pc, seat |-> seat, passes |-> 0, live |-> {}, ld |-> FALSE,
   q |-> FALSE, n |-> 0, set |-> {}, ev |-> 0, ap |-> {}]

NoFrame    == Fr("None", "", NoSeat)
NoDecision == [seat |-> NoSeat, ans |-> NoSeat, kind |-> "none", fr |-> 0, n |-> 0]
Mid(k, seat, nx) == [k |-> k, seat |-> seat, nx |-> nx]
Idle       == Mid("idle", NoSeat, "")
NoRows     == [s \in Seats |-> 0]
NoMark     == [open |-> FALSE, seat |-> NoSeat, frames |-> <<>>, stack |-> <<>>,
               pending |-> NoRows, held |-> NoRows]

Depth     == Len(frames)
Top       == frames[Depth]
Under     == IF Depth > 1 THEN frames[Depth - 1] ELSE NoFrame
WithTop(f)   == [frames EXCEPT ![Depth] = f]
WithUnder(f) == [frames EXCEPT ![Depth - 1] = f]
Popped    == SubSeq(frames, 1, Depth - 1)

Live   == Seats \ left
NLive  == Cardinality(Live)
Asked  == decision.kind # "none"
StepOf(f) == IF f.n \in 1..Len(Steps) THEN Steps[f.n] ELSE "none"
GivesPriority(id) == id \notin {"untap", "cleanup"}      \* CR 502.4, 514.3
Declares(id)      == id \in {"attack", "block", "damage"}
(* The combat frame of a step: 1 attackers, 2 blockers, 3 combat damage
   (CR 508, 509, 510). *)
DeclStep(c)       == CASE c = 1 -> "attack" [] c = 2 -> "block" [] OTHER -> "damage"

(* Turn order (CR 101.4): the first live seat at or after s, the next after s. *)
FirstLive(s) ==
  IF Live = {} THEN s % N
  ELSE LET k == CHOOSE k \in 0..(N - 1) :
                  /\ ((s + k) % N) \in Live
                  /\ \A j \in 0..(k - 1) : ((s + j) % N) \notin Live
       IN (s + k) % N
NextLive(s) == FirstLive(s + 1)
Rank(a, s)  == (s + N - a) % N           \* place of s in APNAP order from a

(* The seat putting its triggers now: first in APNAP order from the active
   seat among live seats with a row of this round (CR 603.3b). *)
Placers == {s \in Live : pending[s] > 0}
Placing == IF Placers = {} THEN NoSeat
           ELSE CHOOSE s \in Placers :
                  \A t \in Placers : Rank(active, s) <= Rank(active, t)
LeftRows == \E s \in left : pending[s] > 0
NoRowsLeft == \A s \in Seats : pending[s] = 0 /\ held[s] = 0

(* A departure is done at the protocol's level once nothing a left seat
   controls is on the stack or pending (CR 800.4a, 800.4d). *)
LeaversGone == /\ \A i \in 1..Len(stack) : stack[i].ctl \notin left
               /\ \A s \in left : pending[s] = 0 /\ held[s] = 0

(* The pass counter after seats left: each departed seat among the `p`
   seats before the holder in turn order, over the round's live seats, had
   passed and no longer counts (CR 117.4, 800.4; 04 "Priority handler"). *)
Back(h, t) == ((h + N - t - 1) % N) + 1
PassedOf(p, was, h) ==
  {s \in was : Cardinality({t \in was : Back(h, t) <= Back(h, s)}) <= p}
PassesAfter(p, was, h) == p - Cardinality(PassedOf(p, was, h) \ Live)

(* What an Sba pass's departure must leave as the pass pops: a row the
   rest's own cease events pended for a leaver is dropped by the trigger
   hook, before the next decision (LeaversGone at SetDecision). *)
LeaversCeased == \A i \in 1..Len(stack) : stack[i].ctl \notin left

(* The turn or the combat phase is being ended by an effect (CR 725.1,
   725.2; control::turn_end): the Turn frame's q, set and cleared by a
   SkipNext row.  While it is set a resolution pops with no priority given,
   the Priority frame pops with no round of passes, and a cleanup step in
   which the turn was ended begins again. *)
Ending == Depth >= 2 /\ frames[2].k = "Turn" /\ frames[2].q

(* A round of passes is complete at this count (CR 117.4). *)
Round == NLive + (IF Def("round-needs-an-extra-pass") THEN 1 ELSE 0)

Holds(G(_), n)  == \A i \in 1..n : G(i)[2]
Failed(G(_), n) == {G(i)[1] : i \in {j \in 1..n : ~G(j)[2]}}

(***************************************************************************)
(* The engine runs a handler: no handler is half done, no decision is      *)
(* posed, the game is not over and two seats are left (the step loop's     *)
(* checks, 04 "Algorithms"), and no departure's rest is owed unless a      *)
(* Replace frame waits on its choice (13 "Split departure").               *)
(***************************************************************************)
TwoLive == NLive >= (IF Def("game-goes-on") THEN 1 ELSE 2)
RunG(i) ==
  CASE i = 1 -> <<"HandlerDone", mid.k = "idle">>                    \* P-WF
    [] i = 2 -> <<"NoDecisionPosed", ~Asked>>                        \* P-WF
    [] i = 3 -> <<"NotOver", ~over>>                                 \* P-WF
    [] i = 4 -> <<"TwoLive", TwoLive>>                               \* P-LEAVE
    [] i = 5 -> <<"NoTailOwed", ~tailOwed \/ Top.k = "Replace">>     \* P-LEAVE
Run == Holds(RunG, 5)

(* Where the rows of a departure's rest may be written: after a concession's
   SeatLeaves, by the step loop while the bit is set, or by the Sba pass
   whose batch made a seat leave (13 "Leave"). *)
(* A Replace frame on top that has not posed its decision: the batch that
   pushed it waits on its choice.  When that batch is a departure's rest,
   the rest goes on once the frame has popped (13 "Split departure"). *)
ChoiceWaits == Top.k = "Replace" /\ ~(Asked /\ decision.fr = Depth)
TailCtx ==
  /\ ~over
  /\ \/ mid.k = "rest" /\ ~ChoiceWaits
     \/ mid.k = "idle" /\ ~Asked /\ tailOwed /\ Top.k # "Replace"
     \/ mid.k = "idle" /\ ~Asked /\ Top.k = "Sba" /\ Top.pc = "act" /\ left # {}

(* Where a rules event may be written (the generic Effect, TriggerPend).
   EffectCore is what the model check generates.  EffectWide is what the
   recorded runs add (README "What the recorded runs added"): the deal and a
   mulligan's redraw under the Game frame, a turn's bookkeeping between
   steps, the events of an opaque frame, and the events of a special action
   or of a replaced event while the Priority frame's loop is open: the loop
   of CR 117.5 runs after them, before the next priority. *)
SbaBatchGoesOn ==      \* the batch whose SeatLeaves left one seat is written to its end
  mid.k = "idle" /\ ~Asked /\ ~over /\ Top.k = "Sba" /\ Top.pc = "act" /\ ~TwoLive
EffectCore ==
  \/ Run /\ Top.k = "Step" /\ Top.pc \in {"actions", "end"}
  \/ Run /\ Top.k \in {"Resolve", "Sba"}
  \/ Run /\ Top.k \in {"Cast", "Activate"} /\ Top.pc \in {"choices", "mana"}
  \/ mid.k = "special"
  \/ TailCtx /\ TwoLive
EffectWide ==
  \/ Run /\ Top.k = "Game"
  \/ Run /\ Top.k = "Turn" /\ Top.pc = "steps"
  \/ Run /\ Top.k = "Step" /\ Top.pc = "begin"
  \/ Run /\ Top.k \in {"Declare", "Choose", "Replace", "TriggerOrder", "Cast", "Activate"}
  \/ Run /\ Top.k = "Priority" /\ ~Top.ld
  \/ SbaBatchGoesOn
  \/ mid.k = "reset.passes"             \* a commit's own tallies
EffectCtx == EffectCore \/ EffectWide

TypeOK ==
  /\ frames \in Seq([k : FrameKinds, pc : STRING, seat : 0..N, passes : 0..(N + 2),
                     live : SUBSET Seats, ld : BOOLEAN, q : BOOLEAN, n : Nat,
                     set : SUBSET Nat, ev : Nat, ap : SUBSET Nat])
  /\ Depth >= 1
  /\ decision \in [seat : 0..N, ans : 0..N, kind : STRING, fr : Nat, n : Nat]
  /\ mid \in [k : STRING, seat : 0..N, nx : STRING]
  /\ holder \in Seats /\ active \in Seats
  /\ stack \in Seq([ctl : Seats, res : BOOLEAN])
  /\ pending \in [Seats -> Nat] /\ held \in [Seats -> Nat]
  /\ left \subseteq Seats
  /\ tailOwed \in BOOLEAN /\ over \in BOOLEAN
  /\ mark.open \in BOOLEAN

Init ==
  /\ frames = <<Fr("Game", "mull", NoSeat)>>
  /\ decision = NoDecision /\ mid = Idle
  /\ holder = 0 /\ active = 0
  /\ stack = <<>> /\ pending = NoRows /\ held = NoRows
  /\ left = {} /\ tailOwed = FALSE /\ over = FALSE /\ mark = NoMark

(***************************************************************************)
(* SetDecision(seat, ans, kind, n): the top frame poses a decision of n    *)
(* options to `seat`, answered by `ans` (04 "Algorithms", 27).             *)
(***************************************************************************)
Posers == {"Game", "Priority", "TriggerOrder", "Sba", "Replace", "Cast", "Activate",
           "Choose", "Declare", "Resolve"}
PoseKind == CASE Top.k = "Priority"     -> "Priority"
              [] Top.k = "TriggerOrder" -> "TriggerOrder"
              [] Top.k = "Game"         -> "Mulligan"
              [] Top.k = "Declare"      -> "Declare"
              [] OTHER                  -> "Choose"
(* The kinds a frame may pose.  A TriggerOrder frame also asks the targets
   and modes of the trigger it has just put (CR 603.3c, 603.3d), a combat
   frame the choices of its costs (CR 508.1, 509.1), and a resolution its
   own choices and the order of what it puts on the stack. *)
(* A Cast frame a resolution pushes for a copy it has put on the stack: the
   copy's new targets are chosen in it and nothing is cast (CR 707.10c). *)
CopyFrame == Top.k = "Cast" /\ Depth > 1 /\ Under.k = "Resolve"
PoseKinds == CASE Top.k = "TriggerOrder" -> {"TriggerOrder", "Choose"}
               [] Top.k = "Declare"      -> {"Declare", "Choose"}
               [] Top.k = "Resolve"      -> {"Choose", "TriggerOrder"}
               [] OTHER                  -> {PoseKind}
Unkept   == Live \ Top.set
MullSeat == IF Unkept = {} THEN NoSeat
            ELSE CHOOSE s \in Unkept : \A t \in Unkept : s <= t
PoseSeat(seat, kind) ==
  CASE Top.k = "Priority"     -> seat = holder                       \* CR 117.3
    [] Top.k = "TriggerOrder" ->                              \* CR 603.3b, 603.3d
         seat = (IF kind = "TriggerOrder" THEN Placing ELSE Top.seat)
    [] Top.k = "Game"         -> seat \in Unkept                     \* CR 103.5
    [] Top.k = "Sba"          -> TRUE                                \* CR 704.5j
    [] Top.k = "Replace"      ->                                     \* CR 616.1
         seat = (IF Def("replace-decider-active") THEN active ELSE Top.seat)
    [] Top.k = "Resolve"      -> TRUE                                \* CR 608.2
    [] Top.k = "Declare"      -> Top.n = 1 => seat = Top.seat        \* CR 508.1
    [] Top.k \in {"Cast", "Activate"} -> TRUE   \* CR 700.2: another player may choose a mode
    [] OTHER                  -> seat = Top.seat
PoseReady ==
  CASE Top.k = "Priority"     -> /\ Top.ld                \* CR 117.5 ran
                                 /\ Top.live = Live       \* departures seen
                                 /\ holder \in Live
    [] Top.k = "TriggerOrder" -> ~LeftRows                \* CR 800.4d first
    [] Top.k = "Sba"          -> Top.pc = "choose"
    [] Top.k = "Replace"      -> Top.pc = "choose"        \* one answer a frame (07)
    [] Top.k = "Cast"         -> Top.pc = "choices" \/ (Top.pc = "propose" /\ CopyFrame)
    [] Top.k = "Activate"     -> Top.pc \in {"propose", "choices", "mana"}
    [] OTHER                  -> TRUE
(* How many options a question may have.  The protocol itself fixes the
   count of three kinds: a seat orders two or more of its own triggers (one
   is put unasked, CR 603.3b), a replacement choice is among two or more
   entries (one applies unasked, CR 616.1), a state-based choice keeps one
   of two or more.  A priority decision may be pass alone.  For the other
   kinds the count comes from the cards; it is at least one. *)
PoseCount(seat, kind, n) ==
  CASE Top.k = "TriggerOrder" /\ kind = "TriggerOrder" ->
         /\ seat \in Seats /\ n = pending[seat]
         /\ n >= (IF Def("one-option-order") THEN 1 ELSE 2)
    [] kind = "TriggerOrder" -> n >= 2
    [] Top.k = "TriggerOrder" -> n >= 1
    [] Top.k = "Replace" -> n >= (IF Def("one-candidate-replacement-asks") THEN 1 ELSE 2)
    [] Top.k = "Sba"     -> n >= 2
    [] Top.k = "Game"    -> n \in 1..2
    [] Top.k = "Choose"  -> n >= (IF Def("empty-pick-list") THEN 0 ELSE 1)
    [] OTHER             -> n >= 1
G_SetDecision(seat, ans, kind, n, i) ==
  IF i <= 5 THEN RunG(i) ELSE
  CASE i = 6  -> <<"PosingFrame", Top.k \in Posers /\ kind \in PoseKinds>>    \* P-WF
    [] i = 7  -> <<"SeatIsSeat", seat \in Seats /\ ans \in Seats>>            \* P-WF
    [] i = 8  -> <<"FrameReady", PoseReady>>                    \* P-SBA, P-TRIG, P-PRIO
    [] i = 9  -> <<"RightSeat", PoseSeat(seat, kind)>>          \* P-PRIO, P-TRIG, P-REPL
    [] i = 10 -> <<"SeatLive", seat \in Live \/ Top.k = "Replace">>           \* P-LEAVE
    [] i = 11 -> <<"Answerer",                                   \* P-LEAVE, CR 800.4h
                   ans = (IF seat \in Live \/ Def("choice-stays-with-leaver")
                          THEN seat ELSE NextLive(seat))>>
    [] i = 12 -> <<"Options", PoseCount(seat, kind, n)>>                      \* P-OPT
    [] i = 13 -> <<"LeaversGone",                             \* P-LEAVE; 13: or the rest waits
                   \/ LeaversGone
                   \/ tailOwed /\ Top.k = "Replace"
                   \/ Def("leaver-keeps-objects")>>
SetDecision(seat, ans, kind, n) ==
  /\ Holds(LAMBDA i : G_SetDecision(seat, ans, kind, n, i), 13)
  /\ decision' = [seat |-> seat, ans |-> ans, kind |-> kind, fr |-> Depth, n |-> n]
  /\ UNCHANGED <<frames, mid, holder, active, stack, pending, held, left, tailOwed,
                 over, mark>>
FailedSetDecision(seat, ans, kind, n) ==
  Failed(LAMBDA i : G_SetDecision(seat, ans, kind, n, i), 13)

(***************************************************************************)
(* ChoiceMade: an answer.  The row is written before the posing frame's    *)
(* resume, so the answer's rows follow it (mid says which).                *)
(***************************************************************************)
(* `by` is the seat that answers: the decision's answerer and no other (04
   "Algorithms": a decision names its answerer; 13: the next live seat when
   the seat asked has left, CR 800.4h). *)
AwaitG(kinds, by, i) ==
  CASE i = 1 -> <<"DecisionPosed", Asked /\ decision.kind \in kinds>>         \* P-WF
    [] i = 2 -> <<"HandlerDone", mid.k = "idle">>                             \* P-WF
    [] i = 3 -> <<"NotOver", ~over>>                                          \* P-WF
    [] i = 4 -> <<"PosedByTop", decision.fr = Depth>>                         \* P-WF
    [] i = 5 -> <<"ByAnswerer", by = decision.ans \/ Def("any-seat-answers")>> \* P-LEAVE

(* Keep (CR 103.5).  A mulligan itself is not modelled. *)
G_ChoiceMade_Keep(by, i) == AwaitG({"Mulligan"}, by, i)
ChoiceMade_Keep(by) ==
  /\ Holds(LAMBDA i : G_ChoiceMade_Keep(by, i), 5)
  /\ frames' = WithTop([Top EXCEPT !.set = @ \cup {decision.seat}])
  /\ decision' = NoDecision
  /\ UNCHANGED <<mid, holder, active, stack, pending, held, left, tailOwed, over, mark>>
FailedChoiceMade_Keep(by) == Failed(LAMBDA i : G_ChoiceMade_Keep(by, i), 5)

(* Mulligan (CR 103.5): the seat's hand is shuffled back and redrawn; it is
   asked again in a later round. *)
G_ChoiceMade_Mulligan(by, i) == AwaitG({"Mulligan"}, by, i)
ChoiceMade_Mulligan(by) ==
  /\ Holds(LAMBDA i : G_ChoiceMade_Mulligan(by, i), 5)
  /\ decision' = NoDecision
  /\ UNCHANGED <<frames, mid, holder, active, stack, pending, held, left, tailOwed,
                 over, mark>>
FailedChoiceMade_Mulligan(by) == Failed(LAMBDA i : G_ChoiceMade_Mulligan(by, i), 5)

(* Pass (CR 117.3d): the counter and the next seat follow. *)
G_ChoiceMade_Pass(by, i) == AwaitG({"Priority"}, by, i)
ChoiceMade_Pass(by) ==
  /\ Holds(LAMBDA i : G_ChoiceMade_Pass(by, i), 5)
  /\ mid' = Mid("pass", decision.seat, "")
  /\ decision' = NoDecision
  /\ UNCHANGED <<frames, holder, active, stack, pending, held, left, tailOwed, over, mark>>
FailedChoiceMade_Pass(by) == Failed(LAMBDA i : G_ChoiceMade_Pass(by, i), 5)

(* Any other priority action: a cast, an activation, a mana ability or a
   special action (CR 601.2a, 602.2a, 605.3a, 116).  It is offered only
   when the list holds more than pass. *)
ActClasses == {"cast", "activate", "mana", "special"}
G_ChoiceMade_Act(class, by, i) ==
  IF i <= 5 THEN AwaitG({"Priority"}, by, i) ELSE
  CASE i = 6 -> <<"ActionClass", class \in ActClasses>>                       \* P-WF
    [] i = 7 -> <<"Offered", decision.n >= 2>>                                \* P-OPT
ChoiceMade_Act(class, by) ==
  /\ Holds(LAMBDA i : G_ChoiceMade_Act(class, by, i), 7)
  /\ mid' = Mid(class, decision.seat, "")
  /\ decision' = NoDecision
  /\ UNCHANGED <<frames, holder, active, stack, pending, held, left, tailOwed, over, mark>>
FailedChoiceMade_Act(class, by) == Failed(LAMBDA i : G_ChoiceMade_Act(class, by, i), 7)

(* Order (CR 603.3b): the seat names which of its rows goes next. *)
G_ChoiceMade_Order(by, i) == AwaitG({"TriggerOrder"}, by, i)
ChoiceMade_Order(by) ==
  /\ Holds(LAMBDA i : G_ChoiceMade_Order(by, i), 5)
  /\ mid' = IF Top.k = "TriggerOrder" THEN Mid("order", decision.seat, "") ELSE Idle
  /\ decision' = NoDecision
  /\ UNCHANGED <<frames, holder, active, stack, pending, held, left, tailOwed, over, mark>>
FailedChoiceMade_Order(by) == Failed(LAMBDA i : G_ChoiceMade_Order(by, i), 5)

(* A replacement choice (CR 616.1): entry e applies, and the frame has its
   one answer (07 "Flow": it pops; the event's next choice is a new frame).
   An entry already applied to the event is not chosen again (CR 614.5,
   616.1f).  NoEntry: an optional replacement is declined, nothing applies. *)
NoEntry == 0
G_ChoiceMade_Entry(e, by, i) ==
  IF i <= 5 THEN AwaitG({"Choose"}, by, i) ELSE
  CASE i = 6 -> <<"ReplaceChoice", Top.k = "Replace">>                        \* P-REPL
    [] i = 7 -> <<"AppliedOnce", e \notin Top.set>>          \* CR 614.5, 616.1f, P-REPL
ChoiceMade_Entry(e, by) ==
  /\ Holds(LAMBDA i : G_ChoiceMade_Entry(e, by, i), 7)
  /\ frames' = WithTop([Top EXCEPT !.pc = "answered",
                                    !.set = IF e = NoEntry THEN @ ELSE @ \cup {e}])
  /\ decision' = NoDecision
  /\ UNCHANGED <<mid, holder, active, stack, pending, held, left, tailOwed, over, mark>>
FailedChoiceMade_Entry(e, by) == Failed(LAMBDA i : G_ChoiceMade_Entry(e, by, i), 7)

(* A mana ability is activated at a choice or a payment (CR 605.3a): the
   question is posed again once its frame pops. *)
G_ChoiceMade_Mana(by, i) ==
  IF i <= 5 THEN AwaitG({"Choose", "Declare"}, by, i) ELSE
  CASE i = 6 -> <<"Offered", decision.n >= 1>>                                \* P-OPT
ChoiceMade_Mana(by) ==
  /\ Holds(LAMBDA i : G_ChoiceMade_Mana(by, i), 6)
  /\ decision' = NoDecision
  /\ UNCHANGED <<frames, mid, holder, active, stack, pending, held, left, tailOwed,
                 over, mark>>
FailedChoiceMade_Mana(by) == Failed(LAMBDA i : G_ChoiceMade_Mana(by, i), 6)

(* Any other choice: a cast's announcement, target or payment, a pick of a
   Choose frame, a state-based choice, a declaration. *)
G_ChoiceMade_Pick(by, i) ==
  IF i <= 5 THEN AwaitG({"Choose", "Declare"}, by, i) ELSE
  CASE i = 6 -> <<"NotReplaceChoice", Top.k # "Replace">>                     \* P-REPL
    [] i = 7 -> <<"Offered", decision.n >= 1>>                                \* P-OPT
ChoiceMade_Pick(by) ==
  /\ Holds(LAMBDA i : G_ChoiceMade_Pick(by, i), 7)
  /\ decision' = NoDecision
  /\ UNCHANGED <<frames, mid, holder, active, stack, pending, held, left, tailOwed,
                 over, mark>>
FailedChoiceMade_Pick(by) == Failed(LAMBDA i : G_ChoiceMade_Pick(by, i), 7)

(***************************************************************************)
(* Game, Turn and Step frames (CR 103, 500 to 514).                        *)
(***************************************************************************)
NextActive == IF Top.n = 0 THEN FirstLive(0) ELSE NextLive(active)
G_FramePush_Turn(a, i) ==
  IF i <= 5 THEN RunG(i) ELSE
  CASE i = 6 -> <<"GameOnTop", Top.k = "Game">>                               \* P-WF
    [] i = 7 -> <<"AllKept", Live \subseteq Top.set>>                 \* CR 103.5, P-WF
    [] i = 8 -> <<"ActiveLive", a \in Live>>                  \* CR 500.1, 800.4j, P-LEAVE
FramePush_Turn(a) ==
  /\ Holds(LAMBDA i : G_FramePush_Turn(a, i), 8)
  /\ frames' = Append(WithTop([Top EXCEPT !.n = 1]), Fr("Turn", "begin", a))
  /\ active' = a
  /\ UNCHANGED <<decision, mid, holder, stack, pending, held, left, tailOwed, over, mark>>
FailedFramePush_Turn(a) == Failed(LAMBDA i : G_FramePush_Turn(a, i), 8)

G_TurnBegin(i) ==
  IF i <= 5 THEN RunG(i) ELSE
  CASE i = 6 -> <<"TurnAtBegin", Top.k = "Turn" /\ Top.pc = "begin">>         \* P-WF
(* The row moves the priority holder to the active seat with the turn (the
   row's fold writes both), so the turn's first priority has no PriorityTo. *)
TurnBegin ==
  /\ Holds(G_TurnBegin, 6)
  /\ frames' = WithTop([Top EXCEPT !.pc = "steps", !.n = 1])
  /\ holder' = active
  /\ UNCHANGED <<decision, mid, active, stack, pending, held, left, tailOwed,
                 over, mark>>
FailedTurnBegin == Failed(G_TurnBegin, 6)

(* Step n of Steps begins.  Which step is next is the turn plan's matter
   (skipped and inserted steps, CR 500.8 to 500.11, 614.10): the model check
   walks Steps in order (MC.tla). *)
G_FramePush_Step(n, i) ==
  IF i <= 5 THEN RunG(i) ELSE
  CASE i = 6 -> <<"TurnWalks", Top.k = "Turn" /\ Top.pc = "steps">>           \* P-WF
    [] i = 7 -> <<"StepLeft", n \in 1..Len(Steps)>>                           \* P-PROG
FramePush_Step(n) ==
  /\ Holds(LAMBDA i : G_FramePush_Step(n, i), 7)
  /\ frames' = Append(WithTop([Top EXCEPT !.n = n + 1]),
                      [Fr("Step", "begin", NoSeat) EXCEPT !.n = n])
  /\ UNCHANGED <<decision, mid, holder, active, stack, pending, held, left, tailOwed,
                 over, mark>>
FailedFramePush_Step(n) == Failed(LAMBDA i : G_FramePush_Step(n, i), 7)

G_FramePop_Turn(i) ==
  IF i <= 5 THEN RunG(i) ELSE
  CASE i = 6 -> <<"TurnWalks", Top.k = "Turn" /\ Top.pc = "steps">>           \* P-WF
    [] i = 7 -> <<"NoStepLeft", Top.n > Len(Steps)>>                          \* P-PROG
FramePop_Turn ==
  /\ Holds(G_FramePop_Turn, 7)
  /\ frames' = Popped
  /\ UNCHANGED <<decision, mid, holder, active, stack, pending, held, left, tailOwed,
                 over, mark>>
FailedFramePop_Turn == Failed(G_FramePop_Turn, 7)

(* A cleanup step that gave priority is followed by another cleanup step
   (CR 514.3a): the same frame begins again. *)
CleanupAgain ==
  Top.k = "Step" /\ Top.pc = "ended" /\ StepOf(Top) = "cleanup" /\ (Top.q \/ Ending)
G_StepBegin(i) ==
  IF i <= 5 THEN RunG(i) ELSE
  CASE i = 6 -> <<"StepAtBegin",                                     \* CR 514.3a, P-WF
                  (Top.k = "Step" /\ Top.pc = "begin") \/ CleanupAgain>>
StepBegin ==
  /\ Holds(G_StepBegin, 6)
  /\ frames' = WithTop([Top EXCEPT !.pc = "actions", !.q = FALSE])
  /\ UNCHANGED <<decision, mid, holder, active, stack, pending, held, left, tailOwed,
                 over, mark>>
FailedStepBegin == Failed(G_StepBegin, 6)

(* The seat a step, or a resolution, gives priority to: the active seat, or
   the next live seat once it has left (CR 117.3a, 117.3b, 800.4j). *)
ToActive ==
  IF Def("step-passes-priority") /\ Top.k = "Step" THEN NextLive(FirstLive(active))
  ELSE FirstLive(active)
DeclareDone == StepOf(Top) # "attack" \/ Top.set # {} \/ active \notin Live
(* A step gives priority, the untap step and the cleanup step aside; the
   cleanup step does once a state-based action was performed or a trigger
   was put in it (CR 514.3a): the frame's q says so. *)
MayGivePriority == GivesPriority(StepOf(Top)) \/ (StepOf(Top) = "cleanup" /\ Top.q)

(* The combat frame c of this step, once (CR 508.1, 509.1, 510.1). *)
G_FramePush_Declare(c, i) ==
  IF i <= 5 THEN RunG(i) ELSE
  CASE i = 6 -> <<"StepActions", Top.k = "Step" /\ Top.pc = "actions">>       \* P-WF
    [] i = 7 -> <<"DeclareOwed",                                      \* CR 508.1, P-PROG
                  c \in 1..3 /\ StepOf(Top) = DeclStep(c) /\ c \notin Top.set>>
FramePush_Declare(c) ==
  /\ Holds(LAMBDA i : G_FramePush_Declare(c, i), 7)
  /\ frames' = Append(WithTop([Top EXCEPT !.set = @ \cup {c}]),
                      [Fr("Declare", "ask", active) EXCEPT !.n = c])
  /\ UNCHANGED <<decision, mid, holder, active, stack, pending, held, left, tailOwed,
                 over, mark>>
FailedFramePush_Declare(c) == Failed(LAMBDA i : G_FramePush_Declare(c, i), 7)

G_FramePush_Priority(i) ==
  IF i <= 5 THEN RunG(i) ELSE
  CASE i = 6 -> <<"StepActions", Top.k = "Step" /\ Top.pc = "actions">>       \* P-WF
    [] i = 7 -> <<"StepGivesPriority", MayGivePriority>>      \* CR 500.3, 514.3a, P-PRIO
    [] i = 8 -> <<"DeclareDone", DeclareDone>>                                \* P-WF
    [] i = 9 -> <<"HolderIsActive", holder = ToActive>>               \* CR 117.3a, P-PRIO
FramePush_Priority ==
  /\ Holds(G_FramePush_Priority, 9)
  /\ frames' = Append(WithTop([Top EXCEPT !.pc = "end"]),
                      [Fr("Priority", "", NoSeat) EXCEPT !.live = Live])
  /\ UNCHANGED <<decision, mid, holder, active, stack, pending, held, left, tailOwed,
                 over, mark>>
FailedFramePush_Priority == Failed(G_FramePush_Priority, 9)

G_StepEnd(i) ==
  IF i <= 5 THEN RunG(i) ELSE
  CASE i = 6 -> <<"StepOnTop", Top.k = "Step">>                               \* P-WF
    [] i = 7 -> <<"PriorityDone",                                     \* CR 500.2, P-PRIO
                  \/ Top.pc = "end"
                  \/ Top.pc = "actions" /\ ~MayGivePriority>>
    [] i = 8 -> <<"StackEmpty", stack = <<>> >>                       \* CR 500.2, P-PRIO
StepEnd ==
  /\ Holds(G_StepEnd, 8)
  /\ frames' = WithTop([Top EXCEPT !.pc = "ended"])
  /\ UNCHANGED <<decision, mid, holder, active, stack, pending, held, left, tailOwed,
                 over, mark>>
FailedStepEnd == Failed(G_StepEnd, 8)

G_FramePop_Step(i) ==
  IF i <= 5 THEN RunG(i) ELSE
  CASE i = 6 -> <<"StepEnded",              \* CR 614.10: a skipped step has no row, P-WF
                  Top.k = "Step" /\ Top.pc \in {"ended", "begin"}>>
FramePop_Step ==
  /\ Holds(G_FramePop_Step, 6)
  /\ frames' = Popped
  /\ UNCHANGED <<decision, mid, holder, active, stack, pending, held, left, tailOwed,
                 over, mark>>
FailedFramePop_Step == Failed(G_FramePop_Step, 6)

(* The opaque combat frame: it asks its seat and pops. *)
G_FramePop_Declare(i) ==
  IF i <= 5 THEN RunG(i) ELSE
  CASE i = 6 -> <<"DeclareOnTop", Top.k = "Declare">>                         \* P-WF
FramePop_Declare ==
  /\ Holds(G_FramePop_Declare, 6)
  /\ frames' = Popped
  /\ UNCHANGED <<decision, mid, holder, active, stack, pending, held, left, tailOwed,
                 over, mark>>
FailedFramePop_Declare == Failed(G_FramePop_Declare, 6)

(***************************************************************************)
(* PriorityTo(s) (CR 117.3).  Four places write it: a step or a resolution *)
(* gives priority to the active seat, a pass to the next seat, a committed *)
(* cast or activation to its seat, and a holder that left hands it on.     *)
(***************************************************************************)
G_PriorityTo_Active(s, i) ==
  CASE i = 1 -> <<"FromStepOrResolution",                                     \* P-WF
                  \/ Run /\ Top.k = "Step" /\ Top.pc = "actions"
                         /\ MayGivePriority /\ DeclareDone
                  \/ mid.k = "give.active">>
    [] i = 2 -> <<"NotOver", ~over>>                                          \* P-WF
    [] i = 3 -> <<"ActiveSeat", s = (IF mid.k = "give.active" THEN mid.seat   \* P-PRIO
                                     ELSE ToActive)>>
    [] i = 4 -> <<"HolderChanges", s # holder>>                               \* P-WF
PriorityTo_Active(s) ==
  /\ Holds(LAMBDA i : G_PriorityTo_Active(s, i), 4)
  /\ holder' = s
  /\ mid' = Idle
  /\ UNCHANGED <<frames, decision, active, stack, pending, held, left, tailOwed, over,
                 mark>>
FailedPriorityTo_Active(s) == Failed(LAMBDA i : G_PriorityTo_Active(s, i), 4)

PassTo(from) == IF Def("pass-skips-seat") THEN NextLive(NextLive(from)) ELSE NextLive(from)
G_PriorityTo_Pass(s, i) ==
  CASE i = 1 -> <<"AfterPass", mid.k = "pass.give">>                          \* P-WF
    [] i = 2 -> <<"NextLiveSeat", s = PassTo(mid.seat)>>             \* CR 117.3d, P-PRIO
PriorityTo_Pass(s) ==
  /\ Holds(LAMBDA i : G_PriorityTo_Pass(s, i), 2)
  /\ holder' = s
  /\ mid' = Idle
  /\ UNCHANGED <<frames, decision, active, stack, pending, held, left, tailOwed, over,
                 mark>>
FailedPriorityTo_Pass(s) == Failed(LAMBDA i : G_PriorityTo_Pass(s, i), 2)

G_PriorityTo_Actor(s, i) ==
  CASE i = 1 -> <<"AfterCommit", mid.k = "give">>                             \* P-WF
    [] i = 2 -> <<"TheActor",                                        \* CR 117.3c, P-PRIO
                  s = (IF Def("cast-passes-priority") THEN NextLive(mid.seat)
                       ELSE mid.seat)>>
PriorityTo_Actor(s) ==
  /\ Holds(LAMBDA i : G_PriorityTo_Actor(s, i), 2)
  /\ holder' = s
  /\ mid' = Idle
  /\ UNCHANGED <<frames, decision, active, stack, pending, held, left, tailOwed, over,
                 mark>>
FailedPriorityTo_Actor(s) == Failed(LAMBDA i : G_PriorityTo_Actor(s, i), 2)

(* What the Priority handler does once its live seats are current and the
   round is not complete (04 "Priority handler", steps 3 to 5).  A complete
   round resolves or ends the step first (CR 117.4), so the loop, and with
   it the next priority decision, waits for that. *)
PrioRuns == Run /\ Top.k = "Priority" /\ Top.live = Live /\ Top.passes < Round
G_PriorityTo_HolderLeft(s, i) ==
  CASE i = 1 -> <<"PriorityRuns", PrioRuns>>                                  \* P-WF
    [] i = 2 -> <<"HolderLeft", holder \notin Live>>                 \* CR 800.4, P-LEAVE
    [] i = 3 -> <<"NextLiveSeat", s = NextLive(holder)>>                      \* P-PRIO
PriorityTo_HolderLeft(s) ==
  /\ Holds(LAMBDA i : G_PriorityTo_HolderLeft(s, i), 3)
  /\ holder' = s
  /\ UNCHANGED <<frames, decision, mid, active, stack, pending, held, left, tailOwed,
                 over, mark>>
FailedPriorityTo_HolderLeft(s) == Failed(LAMBDA i : G_PriorityTo_HolderLeft(s, i), 3)

(***************************************************************************)
(* FrameSet on the Priority frame.  w is the word the row writes: the pass *)
(* counter, the live seats, the loop-done flag and the quiet mark.         *)
(***************************************************************************)
Word(f)       == [passes |-> f.passes, live |-> f.live, ld |-> f.ld, q |-> f.q]
Written(f, w) == [f EXCEPT !.passes = w.passes, !.live = w.live, !.ld = w.ld, !.q = w.q]

(* Step 1, departures: the frame's live seats and counter follow the seats
   that left, and both loop marks clear, so CR 117.5's loop runs before
   anyone gets priority (CR 117.4, 704.3, 800.4a). *)
DepartWord ==
  [passes |-> IF Def("passes-not-corrected") THEN Top.passes
              ELSE PassesAfter(Top.passes, Top.live, holder),
   live   |-> Live,
   ld     |-> Top.ld /\ Def("leave-keeps-loop-done"),
   q      |-> Top.q /\ Def("leave-keeps-quiet")]
G_FrameSet_Depart(w, i) ==
  IF i <= 5 THEN RunG(i) ELSE
  CASE i = 6 -> <<"PriorityOnTop", Top.k = "Priority">>                       \* P-WF
    [] i = 7 -> <<"SeatLeft", Top.live # Live>>                               \* P-LEAVE
    [] i = 8 -> <<"Word", w = DepartWord>>                    \* P-LEAVE, P-SBA, P-TRIG
FrameSet_Depart(w) ==
  /\ Holds(LAMBDA i : G_FrameSet_Depart(w, i), 8)
  /\ frames' = WithTop(Written(Top, w))
  /\ UNCHANGED <<decision, mid, holder, active, stack, pending, held, left, tailOwed,
                 over, mark>>
FailedFrameSet_Depart(w) == Failed(LAMBDA i : G_FrameSet_Depart(w, i), 8)

(* A pass (CR 117.3d): the counter rises and the loop-done flag clears. *)
PassWord == [Word(Top) EXCEPT
               !.passes = @ + (IF Def("pass-skips-seat") THEN 2
                               ELSE IF Def("pass-not-counted") THEN 0 ELSE 1),
               !.ld = FALSE]
G_FrameSet_Pass(w, i) ==
  CASE i = 1 -> <<"AfterPass", mid.k = "pass">>                               \* P-WF
    [] i = 2 -> <<"Word", w = PassWord>>                             \* CR 117.4, P-PRIO
FrameSet_Pass(w) ==
  /\ Holds(LAMBDA i : G_FrameSet_Pass(w, i), 2)
  /\ frames' = WithTop(Written(Top, w))
  /\ mid' = Mid("pass.give", mid.seat, "")
  /\ UNCHANGED <<decision, holder, active, stack, pending, held, left, tailOwed, over,
                 mark>>
FailedFrameSet_Pass(w) == Failed(LAMBDA i : G_FrameSet_Pass(w, i), 2)

(* All live seats passed in succession with an object on the stack (CR
   117.4): the counter resets, then the flags, then Resolve is pushed. *)
G_FrameSet_AllPassed(w, i) ==
  IF i <= 5 THEN RunG(i) ELSE
  CASE i = 6 -> <<"PriorityOnTop", Top.k = "Priority" /\ Top.live = Live>>    \* P-WF
    [] i = 7 -> <<"AllPassed", Top.passes >= Round>>                 \* CR 117.4, P-PRIO
    [] i = 8 -> <<"StackHolds", stack # <<>> >>                               \* P-PRIO
    [] i = 9 -> <<"Word", w = [Word(Top) EXCEPT !.passes = 0]>>               \* P-PRIO
FrameSet_AllPassed(w) ==
  /\ Holds(LAMBDA i : G_FrameSet_AllPassed(w, i), 9)
  /\ frames' = WithTop(Written(Top, w))
  /\ mid' = Mid("reset.flags", NoSeat, "push")
  /\ UNCHANGED <<decision, holder, active, stack, pending, held, left, tailOwed, over,
                 mark>>
FailedFrameSet_AllPassed(w) == Failed(LAMBDA i : G_FrameSet_AllPassed(w, i), 9)

(* An action completed (a cast or activation committed, a mana ability
   ended): the counter resets (CR 117.4, D17). *)
G_FrameSet_Acted(w, i) ==
  CASE i = 1 -> <<"AfterAction", mid.k = "reset.passes" /\ Top.k = "Priority">>  \* P-WF
    [] i = 2 -> <<"Word", w = [Word(Top) EXCEPT !.passes = 0]>>               \* P-PRIO
FrameSet_Acted(w) ==
  /\ Holds(LAMBDA i : G_FrameSet_Acted(w, i), 2)
  /\ frames' = WithTop(Written(Top, w))
  /\ mid' = Mid("reset.flags", mid.seat, mid.nx)
  /\ UNCHANGED <<decision, holder, active, stack, pending, held, left, tailOwed, over,
                 mark>>
FailedFrameSet_Acted(w) == Failed(LAMBDA i : G_FrameSet_Acted(w, i), 2)

(* ... and both loop marks clear: CR 117.5 runs before the next priority. *)
G_FrameSet_Flags(w, i) ==
  CASE i = 1 -> <<"AfterCounterReset", mid.k = "reset.flags">>                \* P-WF
    [] i = 2 -> <<"Word", w = [Word(Top) EXCEPT !.ld = FALSE, !.q = FALSE]>>  \* P-SBA
FrameSet_Flags(w) ==
  /\ Holds(LAMBDA i : G_FrameSet_Flags(w, i), 2)
  /\ frames' = WithTop(Written(Top, w))
  /\ mid' = CASE mid.nx = "push" -> Mid("resolve.push", NoSeat, "")
              [] mid.nx = "give" -> Mid("give", mid.seat, "")
              [] OTHER           -> Idle
  /\ UNCHANGED <<decision, holder, active, stack, pending, held, left, tailOwed, over,
                 mark>>
FailedFrameSet_Flags(w) == Failed(LAMBDA i : G_FrameSet_Flags(w, i), 2)

(* A special action (CR 116): its rules events follow the answer, then the
   counter and the loop-done flag reset in one write (CR 116.3). *)
G_FrameSet_Special(w, i) ==
  CASE i = 1 -> <<"AfterSpecial", mid.k = "special" /\ Top.k = "Priority">>   \* P-WF
    [] i = 2 -> <<"Word", w = [Word(Top) EXCEPT !.passes = 0, !.ld = FALSE]>> \* P-SBA
FrameSet_Special(w) ==
  /\ Holds(LAMBDA i : G_FrameSet_Special(w, i), 2)
  /\ frames' = WithTop(Written(Top, w))
  /\ mid' = Idle
  /\ UNCHANGED <<decision, holder, active, stack, pending, held, left, tailOwed, over,
                 mark>>
FailedFrameSet_Special(w) == Failed(LAMBDA i : G_FrameSet_Special(w, i), 2)

(* CR 117.5's loop is done: no state-based pass is due and no trigger waits.
   The quiet mark clears in the same write (04 "The quiet mark").  Whether a
   state-based condition holds is not protocol state: MC.tla adds it. *)
LoopOpen == PrioRuns /\ holder \in Live /\ ~Top.ld

(* A hook of the loop acted with no frame (day and night, a duration that
   ended, a city's blessing: CR 730.2, 611.2b, 702.131): it writes the
   marks clear, so the loop runs again (04 "Priority handler"). *)
G_FrameSet_LoopAgain(w, i) ==
  CASE i = 1 -> <<"LoopOpen", LoopOpen>>                                      \* P-WF
    [] i = 2 -> <<"Word", w = [Word(Top) EXCEPT !.q = FALSE]>>                \* P-SBA
FrameSet_LoopAgain(w) ==
  /\ Holds(LAMBDA i : G_FrameSet_LoopAgain(w, i), 2)
  /\ frames' = WithTop(Written(Top, w))
  /\ UNCHANGED <<decision, mid, holder, active, stack, pending, held, left, tailOwed,
                 over, mark>>
FailedFrameSet_LoopAgain(w) == Failed(LAMBDA i : G_FrameSet_LoopAgain(w, i), 2)
G_FrameSet_LoopDone(w, i) ==
  CASE i = 1 -> <<"LoopOpen", LoopOpen>>                                      \* P-WF
    [] i = 2 -> <<"NothingPending",                                  \* CR 603.3, P-TRIG
                  \/ NoRowsLeft
                  \/ Def("triggers-wait-for-a-pass") /\ Top.passes = 0>>
    [] i = 3 -> <<"Word", w = [Word(Top) EXCEPT !.ld = TRUE, !.q = FALSE]>>   \* P-SBA
FrameSet_LoopDone(w) ==
  /\ Holds(LAMBDA i : G_FrameSet_LoopDone(w, i), 3)
  /\ frames' = WithTop(Written(Top, w))
  /\ UNCHANGED <<decision, mid, holder, active, stack, pending, held, left, tailOwed,
                 over, mark>>
FailedFrameSet_LoopDone(w) == Failed(LAMBDA i : G_FrameSet_LoopDone(w, i), 3)

(* An Sba pass that performed nothing marks the Priority frame below quiet
   as it pops (CR 704.3; 04 "The quiet mark"). *)
G_FrameSet_Quiet(w, i) ==
  CASE i = 1 -> <<"AfterQuietPass", mid.k = "quiet" /\ Top.k = "Priority">>   \* P-WF
    [] i = 2 -> <<"Word", w = [Word(Top) EXCEPT !.q = TRUE]>>                 \* P-SBA
FrameSet_Quiet(w) ==
  /\ Holds(LAMBDA i : G_FrameSet_Quiet(w, i), 2)
  /\ frames' = WithTop(Written(Top, w))
  /\ mid' = Idle
  /\ UNCHANGED <<decision, holder, active, stack, pending, held, left, tailOwed, over,
                 mark>>
FailedFrameSet_Quiet(w) == Failed(LAMBDA i : G_FrameSet_Quiet(w, i), 2)

(* The trigger hook pushed its frame over a quiet Priority frame: the mark
   clears, so state-based actions are checked again after the triggers are
   put (CR 117.5, 704.3). *)
G_FrameSet_Unquiet(w, i) ==
  CASE i = 1 -> <<"AfterTriggerPush", mid.k = "unquiet" /\ Under.k = "Priority">>  \* P-WF
    [] i = 2 -> <<"Word", w = [Word(Under) EXCEPT !.q = FALSE]>>              \* P-SBA
FrameSet_Unquiet(w) ==
  /\ Holds(LAMBDA i : G_FrameSet_Unquiet(w, i), 2)
  /\ frames' = WithUnder(Written(Under, w))
  /\ mid' = Idle
  /\ UNCHANGED <<decision, holder, active, stack, pending, held, left, tailOwed, over,
                 mark>>
FailedFrameSet_Unquiet(w) == Failed(LAMBDA i : G_FrameSet_Unquiet(w, i), 2)

(***************************************************************************)
(* The rest of the Priority frame: the step ends, an object resolves, the  *)
(* hooks of CR 117.5's loop push their frames.                             *)
(***************************************************************************)
EndsEarly == /\ Def("empty-stack-ends-before-last-pass")
             /\ Top.passes > 0 /\ Top.passes + 1 = NLive
G_FramePop_Priority(i) ==
  IF i <= 5 THEN RunG(i) ELSE
  CASE i = 6 -> <<"PriorityOnTop", Top.k = "Priority" /\ Top.live = Live>>    \* P-WF
    [] i = 7 -> <<"AllPassed", Top.passes >= Round \/ EndsEarly \/ Ending>> \* CR 117.4, 725.1c, P-PRIO
    [] i = 8 -> <<"StackEmpty", stack = <<>> >>                      \* CR 500.2, P-PRIO
FramePop_Priority ==
  /\ Holds(G_FramePop_Priority, 8)
  /\ frames' = Popped
  /\ UNCHANGED <<decision, mid, holder, active, stack, pending, held, left, tailOwed,
                 over, mark>>
FailedFramePop_Priority == Failed(G_FramePop_Priority, 8)

(* The top object of the stack resolves (CR 117.4, 405.5, 608). *)
G_FramePush_Resolve(i) ==
  CASE i = 1 -> <<"AfterAllPassed", mid.k = "resolve.push">>                  \* P-WF
    [] i = 2 -> <<"StackHolds", stack # <<>> >>                               \* P-PRIO
FramePush_Resolve ==
  /\ Holds(G_FramePush_Resolve, 2)
  /\ frames' = Append(frames, Fr("Resolve", "run", stack[Len(stack)].ctl))
  /\ stack' = [stack EXCEPT ![Len(stack)].res = TRUE]
  /\ mid' = Idle
  /\ UNCHANGED <<decision, holder, active, pending, held, left, tailOwed, over, mark>>
FailedFramePush_Resolve == Failed(G_FramePush_Resolve, 2)

(* The SBA hook found a candidate: one Sba frame is one pass (CR 704.3, 09).
   Which conditions hold, and which seats the pass found at a losing
   condition, is rules-level state (MC.tla). *)
G_FramePush_Sba(i) ==
  CASE i = 1 -> <<"LoopOpen", LoopOpen>>                                      \* P-WF
    [] i = 2 -> <<"NotQuiet", ~Top.q>>                               \* CR 704.3, P-SBA
FramePush_Sba ==
  /\ Holds(G_FramePush_Sba, 2)
  /\ frames' = Append(frames, Fr("Sba", "choose", NoSeat))
  /\ UNCHANGED <<decision, mid, holder, active, stack, pending, held, left, tailOwed,
                 over, mark>>
FailedFramePush_Sba == Failed(G_FramePush_Sba, 2)

(* The cleanup step's own check (CR 514.3a): with no Priority frame, the
   step runs the state-based pass and the trigger put itself; when either
   does something the step gives priority (the Step frame's q). *)
InCleanup == Run /\ Top.k = "Step" /\ Top.pc = "actions" /\ StepOf(Top) = "cleanup"
G_FramePush_SbaCleanup(i) ==
  CASE i = 1 -> <<"InCleanup", InCleanup>>                           \* CR 514.3a, P-WF
FramePush_SbaCleanup ==
  /\ Holds(G_FramePush_SbaCleanup, 1)
  /\ frames' = Append(frames, Fr("Sba", "choose", NoSeat))
  /\ UNCHANGED <<decision, mid, holder, active, stack, pending, held, left, tailOwed,
                 over, mark>>
FailedFramePush_SbaCleanup == Failed(G_FramePush_SbaCleanup, 1)

G_FramePush_TriggerOrderCleanup(i) ==
  CASE i = 1 -> <<"InCleanup", InCleanup>>                           \* CR 514.3a, P-WF
    [] i = 2 -> <<"RowPending", ~NoRowsLeft>>                                 \* P-TRIG
FramePush_TriggerOrderCleanup ==
  /\ Holds(G_FramePush_TriggerOrderCleanup, 2)
  /\ frames' = Append(WithTop([Top EXCEPT !.q = TRUE]), Fr("TriggerOrder", "", NoSeat))
  /\ UNCHANGED <<decision, mid, holder, active, stack, pending, held, left, tailOwed,
                 over, mark>>
FailedFramePush_TriggerOrderCleanup == Failed(G_FramePush_TriggerOrderCleanup, 2)

(* The trigger hook: a row is pending, so the triggers are put (CR 603.3). *)
G_FramePush_TriggerOrder(i) ==
  CASE i = 1 -> <<"LoopOpen", LoopOpen>>                                      \* P-WF
    [] i = 2 -> <<"RowPending", ~NoRowsLeft>>                                 \* P-TRIG
FramePush_TriggerOrder ==
  /\ Holds(G_FramePush_TriggerOrder, 2)
  /\ frames' = Append(frames, Fr("TriggerOrder", "", NoSeat))
  /\ mid' = IF Top.q THEN Mid("unquiet", NoSeat, "") ELSE Idle
  /\ UNCHANGED <<decision, holder, active, stack, pending, held, left, tailOwed, over,
                 mark>>
FailedFramePush_TriggerOrder == Failed(G_FramePush_TriggerOrder, 2)

(***************************************************************************)
(* The Sba frame (CR 704; 09).  It may ask (which of two objects stays),   *)
(* then its batch is written: rules events, and one SeatLeaves for each    *)
(* seat that loses.  n says the pass performed something.                  *)
(***************************************************************************)
G_FramePop_Sba(i) ==
  CASE i = 1 -> <<"HandlerDone", mid.k = "idle" /\ ~Asked>>                   \* P-WF
    [] i = 2 -> <<"SbaOnTop", Top.k = "Sba">>                                 \* P-WF
    [] i = 3 -> <<"DepartureDone",                                   \* CR 800.4a, P-LEAVE
                  ~tailOwed /\ (over \/ (TwoLive /\ LeaversCeased))>>
FramePop_Sba ==
  /\ Holds(G_FramePop_Sba, 3)
  /\ frames' = IF Under.k = "Step" /\ Top.n = 1
               THEN [Popped EXCEPT ![Depth - 1].q = TRUE] ELSE Popped
  /\ mid' = IF (Top.n = 0 \/ Def("sba-pass-not-repeated")) /\ Under.k = "Priority" /\ ~over
            THEN Mid("quiet", NoSeat, "") ELSE Idle
  /\ UNCHANGED <<decision, holder, active, stack, pending, held, left, tailOwed, over,
                 mark>>
FailedFramePop_Sba == Failed(G_FramePop_Sba, 3)

(***************************************************************************)
(* The Replace frame (CR 616.1; 07): a staged batch waits on the decider's *)
(* choice among two or more entries.  One frame takes one answer and pops; *)
(* the event's next choice is a new frame that carries the entries already *)
(* applied (CR 614.5, 616.1f).  The batch may be the rest of a departure,  *)
(* which then stays owed while the frame asks (13 "Split departure").      *)
(***************************************************************************)
(* The hosts the recorded runs add: any frame that proposes an event batch
   (04 "The frame state machine": pushed above whichever frame needs it);
   under a Priority frame only while its loop is open; the Sba pass again
   for a later batch of the same pass. *)
ReplaceHostWide ==
  \/ Top.k \in {"Step", "Declare", "Cast", "Activate"}
  \/ Top.k = "Sba" /\ Top.pc = "act"
  \/ Top.k = "Priority" /\ ~Top.ld
(* A concession's rest proposes a batch that needs a choice: the frame is
   pushed inside the departure, the pending decision is then withdrawn, and
   the rest goes on after the answer (13 "Split departure"; #374, #682). *)
RestProposes == mid.k = "rest" /\ tailOwed /\ ~ChoiceWaits
(* ev names the event, ap the entries already applied to it.  The frame of
   an event that had a frame over this host carries what that frame left
   (CR 614.5, 616.1f); which entries a new event inherits is the cards'. *)
Carried == IF Def("loaded-runs-lose-applied-sets") THEN {} ELSE Top.ap
G_FramePush_Replace(d, ev, ap, i) ==
  CASE i = 1 -> <<"HandlerDone", mid.k = "idle" \/ RestProposes>>             \* P-WF
    [] i = 2 -> <<"NoDecisionPosed", ~Asked \/ RestProposes>>                 \* P-WF
    [] i = 3 -> RunG(3)
    [] i = 4 -> RunG(4)
    [] i = 5 -> <<"HostProposes",                                             \* P-WF
                  \/ Top.k = "Resolve"
                  \/ Top.k = "Sba" /\ Top.pc = "choose" /\ ~tailOwed
                  \/ ReplaceHostWide
                  \/ TailCtx>>
    [] i = 6 -> <<"DeciderSeat", d \in Seats>>                       \* CR 616.1, P-REPL
    [] i = 7 -> <<"AppliedCarried",                           \* CR 614.5, 616.1f, P-REPL
                  ev >= 1 /\ (ev = Top.ev => ap = Carried)>>
FramePush_Replace(d, ev, ap) ==
  /\ Holds(LAMBDA i : G_FramePush_Replace(d, ev, ap, i), 7)
  /\ frames' = Append(IF Top.k = "Sba" THEN WithTop([Top EXCEPT !.pc = "act"]) ELSE frames,
                      [Fr("Replace", "choose", d) EXCEPT !.ev = ev, !.set = ap])
  \* a concession with no decision left to withdraw ends here: its rest waits
  /\ mid' = IF mid.k = "rest" /\ ~Asked THEN Idle ELSE mid
  /\ UNCHANGED <<decision, holder, active, stack, pending, held, left, tailOwed,
                 over, mark>>
FailedFramePush_Replace(d, ev, ap) ==
  Failed(LAMBDA i : G_FramePush_Replace(d, ev, ap, i), 7)

(* A Choose or Replace frame turns to the next seat that chooses (each
   player in APNAP order, CR 101.4; the next decider of a batch's
   sub-events, CR 616.1). *)
G_FrameSet_Seat(s, i) ==
  IF i <= 5 THEN RunG(i) ELSE
  CASE i = 6 -> <<"SeatFrameOnTop", Top.k \in {"Choose", "Replace"}>>         \* P-WF
    [] i = 7 -> <<"SeatLive", s \in Live \/ (Top.k = "Replace" /\ s \in Seats)>> \* CR 800.4g, P-LEAVE
FrameSet_Seat(s) ==
  /\ Holds(LAMBDA i : G_FrameSet_Seat(s, i), 7)
  /\ frames' = WithTop([Top EXCEPT !.seat = s])
  /\ UNCHANGED <<decision, mid, holder, active, stack, pending, held, left, tailOwed,
                 over, mark>>
FailedFrameSet_Seat(s) == Failed(LAMBDA i : G_FrameSet_Seat(s, i), 7)

G_FramePop_Replace(i) ==
  IF i <= 5 THEN RunG(i) ELSE
  CASE i = 6 -> <<"ReplaceOnTop", Top.k = "Replace">>                         \* P-WF
FramePop_Replace ==
  /\ Holds(G_FramePop_Replace, 6)
  /\ frames' = [Popped EXCEPT ![Depth - 1].ev = Top.ev, ![Depth - 1].ap = Top.set]
  /\ UNCHANGED <<decision, mid, holder, active, stack, pending, held, left, tailOwed,
                 over, mark>>
FailedFramePop_Replace == Failed(G_FramePop_Replace, 6)

(***************************************************************************)
(* The TriggerOrder frame (CR 603.3b; 08 "Placement").  n is the round's   *)
(* bound: set at the round's first put; a row that triggers after it waits *)
(* for the next round.                                                     *)
(***************************************************************************)
PutOwed == \/ Run /\ ~LeftRows /\ Placing # NoSeat /\ pending[Placing] = 1
           \/ mid.k = "order"
G_FrameSet_Bound(i) ==
  CASE i = 1 -> <<"TriggerOrderOnTop", Top.k = "TriggerOrder">>               \* P-WF
    [] i = 2 -> <<"RoundNotBegun", Top.n = 0>>                                \* P-TRIG
    [] i = 3 -> <<"PutOwed", PutOwed>>                                        \* P-TRIG
FrameSet_Bound ==
  /\ Holds(G_FrameSet_Bound, 3)
  /\ frames' = WithTop([Top EXCEPT !.n = 1])
  /\ UNCHANGED <<decision, mid, holder, active, stack, pending, held, left, tailOwed,
                 over, mark>>
FailedFrameSet_Bound == Failed(G_FrameSet_Bound, 3)

(* PushAbility of a trigger: the seat's one row, or the row it ordered. *)
G_PushAbility_Trigger(s, i) ==
  CASE i = 1 -> <<"RoundBegun", Top.k = "TriggerOrder" /\ Top.n = 1>>         \* P-TRIG
    [] i = 2 -> <<"PutOwed", PutOwed>>                                        \* P-TRIG
    [] i = 3 -> <<"ApnapSeat",                                       \* CR 603.3b, P-TRIG
                  s = (IF mid.k = "order" THEN mid.seat ELSE Placing)>>
PushAbility_Trigger(s) ==
  /\ Holds(LAMBDA i : G_PushAbility_Trigger(s, i), 3)
  /\ stack' = Append(stack, [ctl |-> s, res |-> FALSE])
  /\ mid' = Mid("put", s, "")
  /\ frames' = WithTop([Top EXCEPT !.seat = s])
  /\ UNCHANGED <<decision, holder, active, pending, held, left, tailOwed, over, mark>>
FailedPushAbility_Trigger(s) == Failed(LAMBDA i : G_PushAbility_Trigger(s, i), 3)

G_TriggerPut_Put(s, i) ==
  CASE i = 1 -> <<"AfterPushAbility", mid.k = "put" /\ s = mid.seat>>         \* P-TRIG
    [] i = 2 -> <<"RowPending", s \in Seats /\ pending[s] > 0>>               \* P-TRIG
TriggerPut_Put(s) ==
  /\ Holds(LAMBDA i : G_TriggerPut_Put(s, i), 2)
  /\ pending' = [pending EXCEPT ![s] = @ - 1]
  /\ mid' = Idle
  /\ UNCHANGED <<frames, decision, holder, active, stack, held, left, tailOwed, over,
                 mark>>
FailedTriggerPut_Put(s) == Failed(LAMBDA i : G_TriggerPut_Put(s, i), 2)

(* A left seat's row is dropped unplaced (CR 800.4d): by the departure's
   rest, or by the frame when it finds one.  The row a put is owed for is
   dropped in place of the put when its trigger has a target and no legal
   choice for it (CR 603.3d; 08 "Targets of compiled triggers"). *)
NoTargetDrop(s) ==
  /\ Top.k = "TriggerOrder" /\ PutOwed
  /\ s = (IF mid.k = "order" THEN mid.seat ELSE Placing)
(* An effect removes waiting triggers as it resolves: the turn or the combat
   is ended (CR 725.1a, 725.2a), or the trigger's object arrives with no
   abilities. *)
EffectDrop == Run /\ Top.k = "Resolve"
G_TriggerPut_Drop(s, i) ==
  CASE i = 1 -> <<"LeftSeat",                         \* CR 603.3d, P-LEAVE, P-TRIG
                  s \in left \/ NoTargetDrop(s) \/ EffectDrop>>
    [] i = 2 -> <<"RowOfIts", s \in Seats /\ pending[s] + held[s] > 0>>       \* P-LEAVE
    [] i = 3 -> <<"DropPoint",                                                \* P-WF
                  \/ TailCtx /\ TwoLive
                  \/ Run /\ Top.k = "TriggerOrder" /\ s \in Seats /\ pending[s] > 0
                  \/ NoTargetDrop(s) /\ s \in Seats /\ pending[s] > 0
                  \/ EffectDrop>>
TriggerPut_Drop(s) ==
  /\ Holds(LAMBDA i : G_TriggerPut_Drop(s, i), 3)
  /\ IF pending[s] > 0
     THEN pending' = [pending EXCEPT ![s] = @ - 1] /\ held' = held
     ELSE held' = [held EXCEPT ![s] = @ - 1] /\ pending' = pending
  /\ mid' = IF mid.k = "order" /\ Top.k = "TriggerOrder" THEN Idle ELSE mid
  /\ UNCHANGED <<frames, decision, holder, active, stack, left, tailOwed, over, mark>>
FailedTriggerPut_Drop(s) == Failed(LAMBDA i : G_TriggerPut_Drop(s, i), 3)

(* An "until" return (CR 610.3; 08): a one-shot row is done at once in the
   frame, before any trigger is placed, and goes unplaced. *)
G_TriggerPut_Return(s, i) ==
  IF i <= 5 THEN RunG(i) ELSE
  CASE i = 6 -> <<"TriggerOrderOnTop",       \* CR 605.4a: or a mana ability's frame, P-WF
                  Top.k = "TriggerOrder" \/ (Top.k = "Activate" /\ Top.pc = "mana")>>
    [] i = 7 -> <<"RowOfIts", s \in Seats /\ pending[s] + held[s] > 0>>       \* P-TRIG
TriggerPut_Return(s) ==
  /\ Holds(LAMBDA i : G_TriggerPut_Return(s, i), 7)
  /\ IF pending[s] > 0
     THEN pending' = [pending EXCEPT ![s] = @ - 1] /\ held' = held
     ELSE held' = [held EXCEPT ![s] = @ - 1] /\ pending' = pending
  /\ UNCHANGED <<frames, decision, mid, holder, active, stack, left, tailOwed, over,
                 mark>>
FailedTriggerPut_Return(s) == Failed(LAMBDA i : G_TriggerPut_Return(s, i), 7)

(* The round is done and rows waited: they are the next round. *)
RoundDone == Run /\ Top.k = "TriggerOrder" /\ ~LeftRows /\ Placing = NoSeat
G_FrameSet_Round(i) ==
  CASE i = 1 -> <<"RoundDone", RoundDone>>                                    \* P-TRIG
    [] i = 2 -> <<"RowsWaited", held # NoRows>>                               \* P-TRIG
FrameSet_Round ==
  /\ Holds(G_FrameSet_Round, 2)
  /\ frames' = WithTop([Top EXCEPT !.n = 0])
  /\ pending' = held
  /\ held' = NoRows
  /\ UNCHANGED <<decision, mid, holder, active, stack, left, tailOwed, over, mark>>
FailedFrameSet_Round == Failed(G_FrameSet_Round, 2)

G_FramePop_TriggerOrder(i) ==
  CASE i = 1 -> <<"RoundDone", RoundDone>>                                    \* P-TRIG
    [] i = 2 -> <<"NothingPending", NoRowsLeft>>                              \* P-TRIG
FramePop_TriggerOrder ==
  /\ Holds(G_FramePop_TriggerOrder, 2)
  /\ frames' = Popped
  /\ UNCHANGED <<decision, mid, holder, active, stack, pending, held, left, tailOwed,
                 over, mark>>
FailedFramePop_TriggerOrder == Failed(G_FramePop_TriggerOrder, 2)

(* TriggerPend(s): a trigger controlled by s waits to be put (CR 603.2).  It
   joins the round unless the round's first put is made (CR 603.3b). *)
RoundBegun == \E j \in 1..Depth : frames[j].k = "TriggerOrder" /\ frames[j].n = 1
PendCtx ==
  \/ EffectCtx
  \/ Run /\ Top.k = "TriggerOrder"
  \/ LoopOpen                           \* state triggers, in the trigger hook
  \/ mid.k = "reset.passes"             \* a commit's own triggers
G_TriggerPend(s, i) ==
  CASE i = 1 -> <<"EventPoint", PendCtx>>                                     \* P-WF
    [] i = 2 -> <<"ControllerSeat", s \in Seats>>   \* a leaver's row is dropped: LeaversGone
TriggerPend(s) ==
  /\ Holds(LAMBDA i : G_TriggerPend(s, i), 2)
  /\ IF RoundBegun /\ ~Def("trigger-during-put-joins-order")
     THEN held' = [held EXCEPT ![s] = @ + 1] /\ pending' = pending
     ELSE pending' = [pending EXCEPT ![s] = @ + 1] /\ held' = held
  /\ UNCHANGED <<frames, decision, mid, holder, active, stack, left, tailOwed, over,
                 mark>>
FailedTriggerPend(s) == Failed(LAMBDA i : G_TriggerPend(s, i), 2)

(***************************************************************************)
(* Cast and Activate (CR 601.2, 602.2; 05).  The undo mark opens first,    *)
(* then the frame; the choices are posed by the frame; a refused action    *)
(* rolls back to the mark and the seat keeps priority with the pass        *)
(* counter as it was (CR 734.1, 734.2).                                    *)
(***************************************************************************)
(* The frames that open an undo mark of their own with no frame for it: a
   combat frame's payment (CR 508.1h, 509.1e). *)
MarkInPlace == {"Declare"}
(* The frames that open a mark and then push the frame of the action: a
   resolution (CR 608.2g), and a choice or a replacement whose payment
   activates a mana ability with a cost of its own (CR 605.3a). *)
MarkHosts == {"Resolve", "Choose", "Replace"}
G_MarkOpen(i) ==
  CASE i = 1 -> <<"ActionBegins",                                             \* P-WF
                  \/ mid.k \in {"cast", "activate", "mana", "special"} /\ Top.k = "Priority"
                  \/ Run /\ Top.k \in MarkHosts \cup MarkInPlace>>     \* CR 608.2g
    [] i = 2 -> <<"NoMarkOpen", ~mark.open>>                                  \* P-WF
    [] i = 3 -> <<"ActorLive",                                       \* CR 800.4a, P-LEAVE
                  (IF Top.k = "Priority" THEN mid.seat ELSE Top.seat) \in Live>>
MarkOpen ==
  /\ Holds(G_MarkOpen, 3)
  /\ LET seat == IF Top.k = "Priority" THEN mid.seat ELSE Top.seat
         kind == CASE mid.k = "activate" -> "Activate"
                   [] mid.k \in {"mana", "special"} -> "Mana"
                   [] mid.k = "cast"     -> "Cast"
                   [] OTHER              -> "Any"
     IN /\ mark' = [open |-> TRUE, seat |-> seat, frames |-> frames, stack |-> stack,
                    pending |-> pending, held |-> held]
        /\ mid' = IF Top.k \in MarkInPlace THEN Idle ELSE Mid("frame.push", seat, kind)
  /\ UNCHANGED <<frames, decision, holder, active, stack, pending, held, left, tailOwed,
                 over>>
FailedMarkOpen == Failed(G_MarkOpen, 3)

G_FramePush_Cast(kind, i) ==
  CASE i = 1 -> <<"AfterMarkOpen", mid.k = "frame.push">>                     \* P-WF
    [] i = 2 -> <<"FrameKind", mid.nx \in {kind, "Any"}>>                     \* P-WF
FramePush_Cast(kind) ==
  /\ Holds(LAMBDA i : G_FramePush_Cast(kind, i), 2)
  /\ frames' = Append(frames, [Fr(kind, "propose", mid.seat) EXCEPT !.n = 1])
  /\ mid' = Idle
  /\ UNCHANGED <<decision, holder, active, stack, pending, held, left, tailOwed, over,
                 mark>>
FailedFramePush_Cast(kind) == Failed(LAMBDA i : G_FramePush_Cast(kind, i), 2)

(* PushSpell (601.2a) or PushAbility (602.2a): the object goes on the stack. *)
G_PushStack(i) ==
  IF i <= 5 THEN RunG(i) ELSE
  CASE i = 6 -> <<"FrameProposes",                                            \* P-WF
                  Top.k \in {"Cast", "Activate"} /\ Top.pc = "propose">>
PushStack ==
  /\ Holds(G_PushStack, 6)
  /\ stack' = Append(stack, [ctl |-> Top.seat, res |-> FALSE])
  /\ frames' = WithTop([Top EXCEPT !.pc = "choices"])
  /\ UNCHANGED <<decision, mid, holder, active, pending, held, left, tailOwed, over, mark>>
FailedPushStack == Failed(G_PushStack, 6)

G_CastCommitted(i) ==
  IF i <= 5 THEN RunG(i) ELSE
  CASE i = 6 -> <<"ChoicesDone",                                     \* CR 601.2i, P-WF
                  Top.k \in {"Cast", "Activate"} /\ Top.pc = "choices">>
CastCommitted ==
  /\ Holds(G_CastCommitted, 6)
  /\ frames' = WithTop([Top EXCEPT !.pc = "committed"])
  /\ UNCHANGED <<decision, mid, holder, active, stack, pending, held, left, tailOwed,
                 over, mark>>
FailedCastCommitted == Failed(G_CastCommitted, 6)

(* The mark closes: the action stands.  An activation writes no
   CastCommitted on main (SPEC-NOTES), so its mark may close from "choices". *)
G_MarkClose(i) ==
  IF i <= 5 THEN RunG(i) ELSE
  CASE i = 6 -> <<"Committed",                                                \* P-WF
                  \/ Top.k \in {"Cast", "Activate"} /\ Top.pc = "committed"
                  \/ Top.k = "Activate" /\ Top.pc \in {"choices", "propose", "mana"}
                  \/ CopyFrame /\ Top.pc \in {"choices", "propose"}
                  \/ Top.k \in MarkInPlace>>
    [] i = 7 -> <<"MarkIsOpen", mark.open>>                                   \* P-WF
MarkClose ==
  /\ Holds(G_MarkClose, 7)
  /\ mark' = NoMark
  /\ frames' = IF Top.k \in MarkInPlace \/ Top.pc = "mana" THEN frames
               ELSE WithTop([Top EXCEPT !.pc = "closed"])
  /\ UNCHANGED <<decision, mid, holder, active, stack, pending, held, left, tailOwed, over>>
FailedMarkClose == Failed(G_MarkClose, 7)

(* The frame pops.  Over a Priority frame the counter and the loop marks
   reset and the seat receives priority (CR 117.3c); inside a resolution
   the routine goes on with no priority (CR 608.2g). *)
G_FramePop_Cast(i) ==
  IF i <= 5 THEN RunG(i) ELSE
  CASE i = 6 -> <<"MarkClosed",                                               \* P-WF
                  Top.k \in {"Cast", "Activate"} /\ Top.pc = "closed">>
FramePop_Cast ==
  /\ Holds(G_FramePop_Cast, 6)
  /\ frames' = Popped
  /\ mid' = IF Under.k = "Priority" THEN Mid("reset.passes", Top.seat, "give") ELSE Idle
  /\ UNCHANGED <<decision, holder, active, stack, pending, held, left, tailOwed, over,
                 mark>>
FailedFramePop_Cast == Failed(G_FramePop_Cast, 6)

(* Rollback to the mark (CR 734.1; D6): the frame and everything above it,
   the object on the stack and the rows pended since are gone; nothing
   below the mark changed.  A leaver's own open action rolls back before
   its departure (13 "Leave"). *)
(* What the recorded runs add: the action is refused inside a frame it
   pushed (a payment's mana ability, a Choose frame), or before its frame
   is pushed, or a combat frame's payment is refused in place. *)
RefusedWide ==
  /\ ~Asked
  /\ \/ mid.k = "idle" /\ Depth > Len(mark.frames)
     \/ mid.k = "idle" /\ Top.k \in MarkInPlace
     \/ mid.k = "frame.push"
G_Rollback(i) ==
  CASE i = 1 -> <<"MarkIsOpen", mark.open>>                                   \* P-WF
    [] i = 2 -> <<"NotOver", ~over>>                                          \* P-WF
    [] i = 3 -> <<"RefusedOrLeaving",                                         \* P-WF
                  \/ mid.k = "idle" /\ ~Asked /\ Top.k \in {"Cast", "Activate"}
                       /\ Top.pc \in {"propose", "choices"}
                  \/ mid.k = "concede"
                  \/ RefusedWide>>
Rollback ==
  /\ Holds(G_Rollback, 3)
  /\ frames' = mark.frames /\ stack' = mark.stack
  /\ pending' = mark.pending /\ held' = mark.held
  /\ mark' = NoMark
  /\ decision' = NoDecision
  /\ mid' = IF mid.k = "concede" THEN mid ELSE Idle
  /\ UNCHANGED <<holder, active, left, tailOwed, over>>
FailedRollback == Failed(G_Rollback, 3)

(* A mana ability activated with priority (CR 605.3a, D17) runs in an
   Activate frame with no stack object, then the counter and marks reset. *)
ManaHosts == {"Cast", "Activate", "Resolve", "Choose", "Declare", "Replace"}
G_FramePush_Mana(s, i) ==
  CASE i = 1 -> <<"AfterManaAnswer",                                          \* P-WF
                  \/ mid.k = "mana" /\ Top.k = "Priority"
                  \/ mid.k = "frame.push" /\ mid.nx \in {"Mana", "Any"}
                  \/ Run /\ Top.k \in ManaHosts>>      \* CR 605.3a: while paying
    [] i = 2 -> <<"PayerLive",                                       \* CR 800.4a, P-LEAVE
                  s \in Live /\ (Top.k = "Priority" => s = mid.seat)>>
FramePush_Mana(s) ==
  /\ Holds(LAMBDA i : G_FramePush_Mana(s, i), 2)
  /\ frames' = Append(frames, Fr("Activate", "mana", s))
  /\ mid' = Idle
  /\ UNCHANGED <<decision, holder, active, stack, pending, held, left, tailOwed, over,
                 mark>>
FailedFramePush_Mana(s) == Failed(LAMBDA i : G_FramePush_Mana(s, i), 2)

G_FramePop_Mana(i) ==
  IF i <= 5 THEN RunG(i) ELSE
  CASE i = 6 -> <<"ManaAbilityOnTop", Top.k = "Activate" /\ Top.pc = "mana">> \* P-WF
FramePop_Mana ==
  /\ Holds(G_FramePop_Mana, 6)
  /\ frames' = Popped
  /\ mid' = IF Under.k = "Priority" THEN Mid("reset.passes", NoSeat, "") ELSE Idle
  /\ UNCHANGED <<decision, holder, active, stack, pending, held, left, tailOwed, over,
                 mark>>
FailedFramePop_Mana == Failed(G_FramePop_Mana, 6)

(***************************************************************************)
(* Resolve (CR 608; 05).  The routine writes rules events, may push a      *)
(* Choose frame, a Replace frame or a cast (608.2g); the object leaves the *)
(* stack, the frame pops and the active seat receives priority (117.3b).   *)
(***************************************************************************)
(* The frames that push a Choose frame for one choice of a player: a
   resolution, and (recorded runs) every frame that pays a cost, makes a
   turn-based choice or applies a replacement. *)
ChooseHosts == {"Resolve", "Cast", "Activate", "Step", "Game", "Replace", "Declare",
                "Choose", "Priority"}
G_FramePush_Choose(s, i) ==
  IF i <= 5 THEN RunG(i) ELSE
  CASE i = 6 -> <<"HostOnTop", Top.k \in ChooseHosts>>                        \* P-WF
    [] i = 7 -> <<"ChooserLive", s \in Live>>                        \* CR 800.4g, P-LEAVE
FramePush_Choose(s) ==
  /\ Holds(LAMBDA i : G_FramePush_Choose(s, i), 7)
  /\ frames' = Append(frames, Fr("Choose", "ask", s))
  /\ UNCHANGED <<decision, mid, holder, active, stack, pending, held, left, tailOwed,
                 over, mark>>
FailedFramePush_Choose(s) == Failed(LAMBDA i : G_FramePush_Choose(s, i), 7)

(* The Choose frame pops when its picks are made, or its seat has left (it
   delivers nothing, CR 800.4a). *)
G_FramePop_Choose(i) ==
  IF i <= 5 THEN RunG(i) ELSE
  CASE i = 6 -> <<"ChooseOnTop", Top.k = "Choose">>                           \* P-WF
FramePop_Choose ==
  /\ Holds(G_FramePop_Choose, 6)
  /\ frames' = Popped
  /\ UNCHANGED <<decision, mid, holder, active, stack, pending, held, left, tailOwed,
                 over, mark>>
FailedFramePop_Choose == Failed(G_FramePop_Choose, 6)

Resolving == {j \in 1..Len(stack) : stack[j].res}
Without(j) == [x \in 1..(Len(stack) - 1) |-> IF x < j THEN stack[x] ELSE stack[x + 1]]

(* The end of a resolution in which a seat lost the game by an effect (CR
   104.3): the object leaves the stack and the frame pops in the handler
   call that wrote SeatLeaves, and the departure's rest follows from the
   step loop (13 "Split departure"). *)
RunR(i) ==
  CASE i = 3 -> <<"NotOver", ~over \/ Top.k = "Resolve">>   \* the call that ended the game
    [] i = 4 -> <<"TwoLive", TwoLive \/ tailOwed \/ over>>          \* P-LEAVE
    [] i = 5 -> <<"NoTailOwed", ~tailOwed \/ Top.k \in {"Replace", "Resolve"}>> \* P-LEAVE
    [] OTHER -> RunG(i)

(* PopStack, or a spell's move off the stack: the resolving object leaves. *)
G_LeaveStack_Resolved(i) ==
  IF i <= 5 THEN RunR(i) ELSE
  CASE i = 6 -> <<"ResolveOnTop", Top.k = "Resolve">>                         \* P-WF
    [] i = 7 -> <<"ObjectOnStack", Resolving # {}>>                           \* P-WF
LeaveStack_Resolved ==
  /\ Holds(G_LeaveStack_Resolved, 7)
  /\ stack' = Without(CHOOSE j \in Resolving : TRUE)
  /\ UNCHANGED <<frames, decision, mid, holder, active, pending, held, left, tailOwed,
                 over, mark>>
FailedLeaveStack_Resolved == Failed(G_LeaveStack_Resolved, 7)

(* An object leaves the stack that is not the one resolving and not a
   leaver's: it is countered, or an effect moves it (CR 701.6, 608.2). *)
G_LeaveStack_Other(j, i) ==
  CASE i = 1 -> <<"EventPoint", EffectCtx>>                                   \* P-WF
    [] i = 2 -> <<"OnStack", j \in 1..Len(stack)>>                            \* P-WF
    [] i = 3 -> <<"NotResolving", j \in 1..Len(stack) /\ ~stack[j].res>>      \* P-WF
LeaveStack_Other(j) ==
  /\ Holds(LAMBDA i : G_LeaveStack_Other(j, i), 3)
  /\ stack' = Without(j)
  /\ UNCHANGED <<frames, decision, mid, holder, active, pending, held, left, tailOwed,
                 over, mark>>
FailedLeaveStack_Other(j) == Failed(LAMBDA i : G_LeaveStack_Other(j, i), 3)

(* A copy of a spell or an ability is put on the stack by an effect (CR
   707.10): its controller is in the game. *)
G_PushCopy(s, i) ==
  CASE i = 1 -> <<"EventPoint", EffectCtx>>                                   \* P-WF
    [] i = 2 -> <<"ControllerLive", s \in Live>>                     \* CR 800.4a, P-LEAVE
PushCopy(s) ==
  /\ Holds(LAMBDA i : G_PushCopy(s, i), 2)
  /\ stack' = Append(stack, [ctl |-> s, res |-> FALSE])
  /\ UNCHANGED <<frames, decision, mid, holder, active, pending, held, left, tailOwed,
                 over, mark>>
FailedPushCopy(s) == Failed(LAMBDA i : G_PushCopy(s, i), 2)

AfterResolve ==
  IF Def("resolve-passes-priority") THEN NextLive(FirstLive(active)) ELSE FirstLive(active)
G_FramePop_Resolve(i) ==
  IF i <= 5 THEN RunR(i) ELSE
  CASE i = 6 -> <<"ResolveOnTop", Top.k = "Resolve">>                         \* P-WF
    [] i = 7 -> <<"ObjectLeftStack", Resolving = {}>>                \* CR 608.2n, P-WF
    [] i = 8 -> <<"NoMarkOpen", ~mark.open>>                                  \* P-WF
FramePop_Resolve ==
  /\ Holds(G_FramePop_Resolve, 8)
  /\ frames' = Popped
  /\ mid' = IF holder = AfterResolve \/ Ending \/ over THEN Idle
            ELSE Mid("give.active", AfterResolve, "")
  /\ UNCHANGED <<decision, holder, active, stack, pending, held, left, tailOwed, over,
                 mark>>
FailedFramePop_Resolve == Failed(G_FramePop_Resolve, 8)

(***************************************************************************)
(* Effect: any other rules event (a zone move, damage, life, mana).  Its   *)
(* only protocol meaning: the game state changed.  In an Sba pass it says  *)
(* the pass performed something (09 "Pass").                               *)
(***************************************************************************)
G_Effect(i) ==
  CASE i = 1 -> <<"EventPoint", EffectCtx>>                                   \* P-WF
Effect ==
  /\ Holds(G_Effect, 1)
  /\ frames' = IF mid.k = "idle" /\ Top.k = "Sba"
               THEN WithTop([Top EXCEPT !.pc = "act", !.n = 1]) ELSE frames
  /\ UNCHANGED <<decision, mid, holder, active, stack, pending, held, left, tailOwed,
                 over, mark>>
FailedEffect == Failed(G_Effect, 1)

(* SkipNext with the end-turn or end-combat operand: the pending-end mark
   is set by the effect, and cleared by the Turn frame as it moves on. *)
StepRepeats == Run /\ Top.k = "Step" /\ Top.pc = "ended" /\ StepOf(Top) = "cleanup"
G_SkipNext_End(on, i) ==
  CASE i = 1 -> <<"EventPoint", EffectCtx \/ (StepRepeats /\ ~on)>>           \* P-WF
    [] i = 2 -> <<"TurnOpen", Depth >= 2 /\ frames[2].k = "Turn">>            \* P-WF
SkipNext_End(on) ==
  /\ Holds(LAMBDA i : G_SkipNext_End(on, i), 2)
  /\ frames' = IF StepRepeats    \* the turn was ended in its cleanup step: one more (CR 725.1d)
               THEN [frames EXCEPT ![2].q = on, ![Depth].q = TRUE]
               ELSE [frames EXCEPT ![2].q = on]
  /\ UNCHANGED <<decision, mid, holder, active, stack, pending, held, left, tailOwed,
                 over, mark>>
FailedSkipNext_End(on) == Failed(LAMBDA i : G_SkipNext_End(on, i), 2)

(* A bookkeeping row of a batch (09 "Pass": a commander return's offer is
   cleared, a deathtouch mark is read): written where an event is, and no
   action of CR 704.3, so a pass with only such rows performed nothing. *)
G_Note(i) ==
  CASE i = 1 -> <<"EventPoint", EffectCtx>>                                   \* P-WF
Note ==
  /\ Holds(G_Note, 1)
  /\ UNCHANGED vars
FailedNote == Failed(G_Note, 1)

(***************************************************************************)
(* Leaving the game (CR 104.3a, 800.4a; 13 "Leave", "Split departure").    *)
(* Every departure is SeatLeaves first, then the rest: what the leaver     *)
(* controls leaves the stack, its pending rows are dropped, and GameOver   *)
(* follows when one seat or none is left.                                  *)
(***************************************************************************)

(* The session's concession: accepted only at a decision, and not while
   another seat's cast or activation is open (#433): it then waits. *)
G_Concede(s, i) ==
  CASE i = 1 -> <<"AtDecision", mid.k = "idle">>        \* between calls of the engine, P-WF
    [] i = 2 -> <<"NotOver", ~over>>                                          \* P-LEAVE
    [] i = 3 -> <<"SeatLive", s \in Live>>                                    \* P-LEAVE
    [] i = 4 -> <<"NoBystanderMark",                                 \* CR 734.1, P-LEAVE
                  \/ ~mark.open \/ mark.seat = s \/ decision.seat = s
                  \/ Def("concession-undoes-another-seats-action")>>
Concede(s) ==
  /\ Holds(LAMBDA i : G_Concede(s, i), 4)
  /\ mid' = Mid("concede", s, "")
  /\ UNCHANGED <<frames, decision, holder, active, stack, pending, held, left, tailOwed,
                 over, mark>>
FailedConcede(s) == Failed(LAMBDA i : G_Concede(s, i), 4)

(* SeatLeaves(s, cause).  A seat leaves once: a row for a seat that has left
   is refused (#424). *)
Conceder == IF Def("concession-next-seat-leaves") THEN NextLive(mid.seat) ELSE mid.seat
LeavesBy(s, cause) ==
  \/ mid.k = "concede" /\ s = Conceder /\ cause = "concede" /\ ~mark.open
  \/ mid.k = "idle" /\ ~Asked /\ Top.k = "Sba" /\ cause = "lose"  \* CR 704.5a to 704.5c
  \/ Run /\ Top.k = "Resolve" /\ cause = "lose" /\ ~mark.open      \* CR 104.3, an effect
G_SeatLeaves(s, cause, i) ==
  CASE i = 1 -> <<"SeatIsSeat", s \in Seats>>                                 \* P-WF
    [] i = 2 -> <<"NotLeftYet",                                      \* CR 800.4a, P-LEAVE
                  s \in Live \/ (Def("stale-seat-leaves") /\ Top.k = "Sba")>>
    [] i = 3 -> <<"DeparturePoint", LeavesBy(s, cause)>>                      \* P-LEAVE
    [] i = 4 -> <<"NotOver", ~over>>                                          \* P-WF
SeatLeaves(s, cause) ==
  /\ Holds(LAMBDA i : G_SeatLeaves(s, cause, i), 4)
  /\ left' = left \cup {s}
  /\ IF mid.k = "concede"
     THEN /\ mid' = IF Def("leaver-keeps-objects") /\ ~Asked THEN Idle
                    ELSE IF Def("leaver-keeps-objects") \/ tailOwed THEN Mid("rest", s, "")
                    ELSE Mid("leave", s, "concede")
          /\ frames' = frames
     ELSE IF Top.k = "Sba"
     THEN /\ mid' = mid
          /\ frames' = WithTop([Top EXCEPT !.pc = "act", !.n = 1])
     ELSE /\ mid' = Mid("leave", s, "op")
          /\ frames' = frames
  /\ UNCHANGED <<decision, holder, active, stack, pending, held, tailOwed, over, mark>>
FailedSeatLeaves(s, cause) == Failed(LAMBDA i : G_SeatLeaves(s, cause, i), 4)

(* TailOwed 1: the rest of the departure is owed (a concession and the
   lose-the-game op write it in the SeatLeaves batch). *)
G_TailOwed_Set(i) ==
  CASE i = 1 -> <<"AfterSeatLeaves", mid.k = "leave">>                        \* P-LEAVE
    [] i = 2 -> <<"BitClear", ~tailOwed>>                                     \* P-LEAVE
TailOwed_Set ==
  /\ Holds(G_TailOwed_Set, 2)
  /\ tailOwed' = TRUE
  /\ mid' = IF mid.nx = "concede" THEN Mid("rest", mid.seat, "") ELSE Idle
  /\ UNCHANGED <<frames, decision, holder, active, stack, pending, held, left, over, mark>>
FailedTailOwed_Set == Failed(G_TailOwed_Set, 2)

(* PopStack with cause cease, or a spell's cease or exile: an object a left
   seat controls leaves the stack (CR 800.4a). *)
G_LeaveStack_Cease(j, i) ==
  CASE i = 1 -> <<"RestPoint", TailCtx /\ TwoLive>>                           \* P-LEAVE
    [] i = 2 -> <<"OnStack", j \in 1..Len(stack)>>                            \* P-WF
    [] i = 3 -> <<"LeaversObject",                                            \* P-LEAVE
                  j \in 1..Len(stack) /\ stack[j].ctl \in left>>
LeaveStack_Cease(j) ==
  /\ Holds(LAMBDA i : G_LeaveStack_Cease(j, i), 3)
  /\ stack' = Without(j)
  /\ UNCHANGED <<frames, decision, mid, holder, active, pending, held, left, tailOwed,
                 over, mark>>
FailedLeaveStack_Cease(j) == Failed(LAMBDA i : G_LeaveStack_Cease(j, i), 3)

(* TailOwed 0: the departure's last batch.  When the game ends nothing
   ceases and GameOver follows alone (#468). *)
ConcedeEnds == mid.k = "rest" /\ ~Asked
G_TailOwed_Clear(i) ==
  CASE i = 1 -> <<"RestPoint", TailCtx>>                                      \* P-LEAVE
    [] i = 2 -> <<"BitSet", tailOwed>>                                        \* P-LEAVE
    [] i = 3 -> <<"DepartureDone", ~TwoLive \/ LeaversGone>>         \* CR 800.4a, P-LEAVE
TailOwed_Clear ==
  /\ Holds(G_TailOwed_Clear, 3)
  /\ tailOwed' = FALSE
  /\ mid' = IF ConcedeEnds /\ TwoLive THEN Idle ELSE mid
  /\ UNCHANGED <<frames, decision, holder, active, stack, pending, held, left, over, mark>>
FailedTailOwed_Clear == Failed(G_TailOwed_Clear, 3)

(* GameOver(w): one seat or none is left (CR 104.2a, 104.4a); once. *)
EndsAt == IF Def("two-left-ends-game") THEN 2 ELSE 1
G_GameOver(w, i) ==
  CASE i = 1 -> <<"NotOver", ~over>>                                 \* once, P-LEAVE
    [] i = 2 -> <<"OneSeatLeft", NLive <= EndsAt /\ ~Def("game-goes-on")>>    \* P-LEAVE
    [] i = 3 -> <<"NoTailOwed", ~tailOwed>>                                   \* P-LEAVE
    [] i = 4 -> <<"Winners", w = Live>>                              \* CR 104.2a, P-LEAVE
    [] i = 5 -> <<"EndPoint", mid.k = "rest" \/ (mid.k = "idle" /\ ~Asked)>>  \* P-WF
GameOver(w) ==
  /\ Holds(LAMBDA i : G_GameOver(w, i), 5)
  /\ over' = TRUE
  /\ mid' = IF ConcedeEnds THEN Idle ELSE mid
  /\ UNCHANGED <<frames, decision, holder, active, stack, pending, held, left, tailOwed,
                 mark>>
FailedGameOver(w) == Failed(LAMBDA i : G_GameOver(w, i), 5)

(* An effect ends the game as it resolves (CR 104.2b, 104.3e, 104.4):
   the seats it names win, with no seat leaving. *)
G_GameOver_Effect(w, i) ==
  IF i <= 5 THEN RunG(i) ELSE
  CASE i = 6 -> <<"ResolveOnTop",             \* or a loop no player can stop: a draw, P-WF
                  \/ Top.k = "Resolve"
                  \/ Top.k = "Priority" /\ Top.ld /\ Top.passes = 0 /\ w = {}>> \* CR 104.4b, 733.4
    [] i = 7 -> <<"WinnersLive", w \subseteq Live>>                  \* CR 104.2b, P-LEAVE
GameOver_Effect(w) ==
  /\ Holds(LAMBDA i : G_GameOver_Effect(w, i), 7)
  /\ over' = TRUE
  /\ UNCHANGED <<frames, decision, mid, holder, active, stack, pending, held, left,
                 tailOwed, mark>>
FailedGameOver_Effect(w) == Failed(LAMBDA i : G_GameOver_Effect(w, i), 7)

(* After a departure the pending decision is withdrawn, whoever answers it
   (ChoiceMade with the withdrawn code): its frame runs again and reads who
   is left.  The event of a Replace frame keeps its applied entries (13
   "Leave"). *)
G_ChoiceMade_Withdrawn(i) ==
  CASE i = 1 -> <<"AfterDeparture", mid.k = "rest">>                          \* P-LEAVE
    [] i = 2 -> <<"DecisionPosed", Asked>>                                    \* P-WF
    [] i = 3 -> <<"NoTailOwed", ~tailOwed \/ ChoiceWaits>>     \* 13: or the rest waits, P-LEAVE
    [] i = 4 -> <<"GameDecided", over \/ TwoLive>>                            \* P-LEAVE
(* A Replace frame whose decision is withdrawn does not ask again: it pops
   and the event's frame is pushed anew (07 "Flow"). *)
ChoiceMade_Withdrawn ==
  /\ Holds(G_ChoiceMade_Withdrawn, 4)
  /\ decision' = NoDecision
  /\ mid' = Idle
  /\ frames' = IF decision.fr \in 1..Depth /\ frames[decision.fr].k = "Replace"
               THEN [frames EXCEPT ![decision.fr].pc = "withdrawn"] ELSE frames
  /\ UNCHANGED <<holder, active, stack, pending, held, left, tailOwed, over,
                 mark>>
FailedChoiceMade_Withdrawn == Failed(G_ChoiceMade_Withdrawn, 4)

(***************************************************************************)
(* The engine returns to the session (04 "Algorithms": step and apply run  *)
(* until a decision or the end).  No row: a guard only.  what is           *)
(* "decision" (a decision waits and no handler is half done) or "over".    *)
(***************************************************************************)
G_Return(what, i) ==
  CASE i = 1 -> <<"HandlerDone", mid.k = "idle">>                             \* P-PROG
    [] i = 2 -> <<"DecisionOrOver",                                           \* P-PROG
                  \/ what = "decision" /\ Asked /\ ~over
                  \/ what = "over" /\ over>>
Return(what) ==
  /\ Holds(LAMBDA i : G_Return(what, i), 2)
  /\ UNCHANGED vars
FailedReturn(what) == Failed(LAMBDA i : G_Return(what, i), 2)

(***************************************************************************)
(* A finished game takes no step: the one terminal state stutters.         *)
(***************************************************************************)
Finished == over /\ mid.k = "idle" /\ ~Asked
Done == Finished /\ UNCHANGED vars
=============================================================================
