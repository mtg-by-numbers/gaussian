------------------------------ MODULE Stack_A ------------------------------
(* Section: priority and the stack (CR 117, 405, 608.1, 608.2a, 608.2b,      *)
(* 608.2g, 608.2m, 500.2, 500.3, and the priority parts of 800.4a, 800.4j).  *)
(* Translation A. Written from the rules text only; TRANSLATE.md is the      *)
(* contract. Every check below is named for the rule it states.              *)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS Snaps,      \* the start snapshots (ALPHABET.md, "Start")
          Sh(_)       \* an object's shape from the card IR: [tg, iif]

VARIABLE st

Kinds == { "Start", "TurnBegin", "StepBegin", "StepEnd", "Grant", "Pass",
           "Put", "Done", "Undo", "Resolved", "Gone", "Act", "Trig",
           "TrigDrop", "Leaves", "Over" }

Range(s) == { s[i] : i \in 1..Len(s) }

(* mode: "off" before Start; "between" no step is open; "idle" a step is    *)
(* open and no player holds priority; "prio" seat `who` holds priority;     *)
(* "cast" seat `who` is casting or activating `obj`; "res" `robj` is        *)
(* resolving; "end" every player passed on an empty stack; "over".          *)
Init ==
    st = [ mode |-> "off", order |-> << >>, live |-> {}, active |-> 0,
           step |-> "none", stack |-> << >>, who |-> 0, obj |-> 0, robj |-> 0,
           back |-> "idle", expect |-> 0, why |-> "", passed |-> {},
           pback |-> {}, waiting |-> {}, granted |-> FALSE, gone |-> {} ]

OnStack(o) == \E i \in 1..Len(st.stack) : st.stack[i].o = o
Top        == st.stack[Len(st.stack)]
Without(o) == SelectSeq(st.stack, LAMBDA r : r.o # o)
CtrlOf(o)  == (CHOOSE i \in 1..Len(st.stack) : st.stack[i].o = o)
Ctrl(o)    == st.stack[CtrlOf(o)].p

(* The first seat of L met going round the turn order after seat p; 0 when  *)
(* L is empty. Seats are numbered in turn order, so this works for a seat p  *)
(* that has already left (it is no longer in the order).                     *)
NextIn(p, L) ==
    IF L = {} THEN 0
    ELSE IF \E s \in L : s > p
         THEN CHOOSE s \in L : s > p /\ \A t \in L : t > p => s <= t
         ELSE CHOOSE s \in L : \A t \in L : s <= t

(* The seat the active player's priority goes to: the active player, or the *)
(* next seat in turn order when the active player has left (800.4j).        *)
ActiveOrNext(L) ==
    IF st.active \in L THEN st.active
    ELSE IF st.active = 0 THEN 0 ELSE NextIn(st.active, L)

WObjs   == { w.o : w \in st.waiting }
\* an object on the stack whose controller is still in the game
Alive(o) == OnStack(o) /\ Ctrl(o) \in st.live
\* an object is resolving and its controller is still in the game
ResAlive == st.mode = "res" /\ Alive(st.robj)

Started == st.mode \notin { "off", "over" }
NoPrioStep(x) == x \in { "untap", "cleanup" }

-----------------------------------------------------------------------------
(* The checks. R_<rule>(e) is TRUE when the rule allows event e now.        *)

\* @rule 103.1: a game is set up once, before anything else happens in it.
R_103_1(e) == IF e.k = "Start"
              THEN st.mode = "off" /\ e.o \in 1..Len(Snaps)
              ELSE st.mode # "off"

\* @rule 104.1: once the game is over nothing more happens in it.
R_104_1(e) == st.mode # "over"

\* @rule 117.1a: a spell is cast by the player who holds priority; the only
\* other time is while an object resolves and its effect lets a player cast (608.2g).
R_117_1a(e) == (e.k = "Put" /\ e.x = "spell") =>
                   \/ st.mode = "prio" /\ st.who = e.p
                   \/ ResAlive

\* @rule 117.1b: an ability is activated by the player who holds priority.
R_117_1b(e) == (e.k = "Put" /\ e.x = "activated") =>
                   (st.mode = "prio" /\ st.who = e.p)

\* @rule 117.1c: a special action is taken by the player who holds priority.
R_117_1c(e) == (e.k = "Act" /\ e.x = "special") =>
                   (st.mode = "prio" /\ st.who = e.p)

\* @rule 117.1d: a mana ability is activated by the player who holds priority,
\* or the player who is casting the spell or activating the ability (not another
\* player), or while an object resolves.
R_117_1d(e) == (e.k = "Act" /\ e.x = "mana") =>
                   \/ st.mode = "prio" /\ st.who = e.p
                   \/ st.mode = "cast" /\ st.who = e.p
                   \/ ResAlive

\* @rule 117.2e: no player receives or holds priority while an object resolves.
R_117_2e(e) == (e.k \in { "Grant", "Pass" }) => st.mode # "res"

\* @rule 117.3a: the first priority of a step goes to the active player, and
\* no player receives priority in the untap step or outside a step.
R_117_3a(e) == (e.k = "Grant") =>
                   /\ st.step \notin { "none", "untap" }
                   /\ st.mode # "between"
                   /\ (st.why = "117.3a" => e.p = st.expect)

\* @rule 117.3b: after an object resolves the active player receives priority.
R_117_3b(e) == (e.k = "Grant" /\ st.why = "117.3b") => e.p = st.expect

\* @rule 117.3c: a player who casts, activates or takes a special action while
\* holding priority receives priority afterward.
R_117_3c(e) == (e.k = "Grant" /\ st.why = "117.3c") => e.p = st.expect

\* @rule 117.3d: only the holder of priority passes, and the next player in
\* turn order then receives it.
R_117_3d(e) == /\ (e.k = "Pass") => (st.mode = "prio" /\ st.who = e.p)
               /\ (e.k = "Grant" /\ st.why = "117.3d") => e.p = st.expect

\* @rule 117.3: priority is received only when no player holds it and no
\* spell is being cast or ability activated.
R_117_3(e) == (e.k = "Grant") => st.mode \notin { "prio", "cast" }

\* @rule 117.4: when every player has passed in succession no player receives
\* priority before the top object resolves or the step ends.
R_117_4(e) == (e.k \in { "Grant", "Pass", "Put", "Act" }) => st.mode # "end"

\* @rule 117.5: every ability that has triggered is on the stack before a
\* player receives priority.
R_117_5(e) == (e.k = "Grant") => st.waiting = {}

\* @rule 405.2: an object is put on the stack once, on top of what is there.
R_405_2(e) == (e.k = "Put") => ~OnStack(e.o)

\* @rule 405.6c: a player who activates a mana ability while holding priority
\* receives priority after it.
R_405_6c(e) == (e.k = "Grant" /\ st.why = "405.6c") => e.p = st.expect

\* @rule 500.2: a step in which players receive priority ends only when the
\* stack is empty and every player has passed in succession; the next step or
\* turn begins only after that.
R_500_2(e) == /\ (e.k = "StepEnd") =>
                    /\ e.x = st.step
                    /\ \/ st.mode = "end"
                       \/ NoPrioStep(e.x) /\ ~st.granted /\ st.mode = "idle"
              /\ (e.k \in { "StepBegin", "TurnBegin" }) => st.mode = "between"

\* @rule 500.3: a step in which no player received priority (untap, and a
\* cleanup step with nothing to do) ends once its own actions are done, with an
\* empty stack. A trigger waiting in the untap step just waits (502.4).
\* @reading: a cleanup step with an ability waiting is not one of those steps
\* (514.3a gives priority), so it may not end idle; the alternative is no condition.
R_500_3(e) == (e.k = "StepEnd" /\ st.mode = "idle") =>
                  (st.stack = << >> /\ (e.x = "cleanup" => st.waiting = {}))

\* @rule 601.2i: the spell or ability a player finishes casting or activating
\* is the one that player began.
R_601_2i(e) == (e.k = "Done") =>
                   (st.mode = "cast" /\ st.who = e.p /\ st.obj = e.o)

\* @rule 603.2: an ability triggers once per event and is not yet on the stack.
R_603_2(e) == (e.k = "Trig") => (e.o \notin WObjs /\ ~OnStack(e.o))

\* @rule 603.3: an ability that is put on the stack as a triggered ability has
\* triggered and is waiting; it is put there when a player would receive
\* priority, so not while a player holds it, casts, or an object resolves;
\* and it goes on the stack in no other way. No player would receive priority in
\* the untap step (502.4), so a trigger waiting there is not put on the stack yet.
R_603_3(e) == /\ (e.k = "Put" /\ e.x = "triggered") =>
                    (e.o \in WObjs /\ st.mode = "idle" /\ st.step # "untap")
              /\ (e.k = "Put" /\ e.x # "triggered") => e.o \notin WObjs
              /\ (e.k = "TrigDrop") => e.o \in WObjs

\* @rule 603.3a: the seat a trigger fired for is its controller: the player it triggered
\* for, so it is put on the stack under that same player.
R_603_3a(e) == (e.k = "Put" /\ e.x = "triggered") =>
                   \A w \in st.waiting : w.o = e.o => w.p = e.p

\* @rule 800.4d: a triggered ability whose controller has left the game is not
\* put on the stack.
R_800_4d(e) == (e.k = "Put" /\ e.x = "triggered") =>
                   \A w \in st.waiting : w.o = e.o => w.p \in st.live

\* @rule 608.1: an object resolves only when every player has passed in
\* succession, and it is the top object then.
R_608_1(e) == (e.k = "Resolved") =>
                  (st.mode = "res" /\ st.robj = e.o /\ OnStack(e.o))

\* @rule 608.2a: only a resolving triggered ability with an intervening
\* condition is removed for that condition being false.
R_608_2a(e) == (e.k = "Gone" /\ e.x = "if") =>
                   (st.mode = "res" /\ st.robj = e.o /\ OnStack(e.o) /\ Sh(e.o).iif)

\* @rule 608.2b: only a resolving object that has targets is removed for
\* having no legal target left.
R_608_2b(e) == (e.k = "Gone" /\ e.x = "fizzled") =>
                   (st.mode = "res" /\ st.robj = e.o /\ OnStack(e.o) /\ Sh(e.o).tg)

\* @rule 608.2c: an object is countered or moved off the stack only by the
\* effect of an object that is resolving.
R_608_2c(e) == (e.k = "Gone" /\ e.x \in { "countered", "moved" }) =>
                   (st.mode = "res" /\ OnStack(e.o))

\* @rule 701.6: to counter is to cancel an object on the stack by an effect, so
\* the object that is resolving is not itself countered.
\* @reading: an object never counters itself (115.5 for a targeted effect, the
\* same for an untargeted one); the alternative lets a resolver counter itself.
R_701_6(e) == (e.k = "Gone" /\ e.x = "countered") => e.o # st.robj

\* @rule 405.6a: effects exist only as the result of an object resolving, so a
\* copy put on the stack, a counter or a move comes from a resolving object
\* whose controller is still in the game.
R_405_6a(e) == ((e.k = "Put" /\ e.x = "copy") \/
                (e.k = "Gone" /\ e.x \in { "countered", "moved" })) => ResAlive

\* @rule 707.10: a stack copy appears only through the
\* effect of an object that is resolving.
R_707_10(e) == (e.k = "Put" /\ e.x = "copy") => st.mode = "res"

\* @rule 733.1: a cast or activation that is taken back is the one in
\* progress, and its object is the top of the stack.
R_733_1(e) == (e.k = "Undo") =>
                  /\ st.mode = "cast" /\ st.who = e.p /\ st.obj = e.o
                  /\ st.stack # << >> /\ Top.o = e.o

\* @rule 800.4a: a player leaves once; an object leaves the stack for its
\* controller's departure only when that player has left; a player who has
\* left neither receives priority nor puts an object on the stack; and when
\* the holder of priority leaves, the next player in turn order receives it.
\* @reading: the departed player's stack objects are off the stack at once, as
\* the Leaves event is applied; a later Gone "left" is only the record of an
\* object that already left that way (allowed once, never required).
R_800_4a(e) == /\ (e.k = "Leaves") => e.p \in st.live
               /\ (e.k = "Resolved" \/ (e.k = "Gone" /\ e.x # "left")) =>
                      (OnStack(e.o) /\ Ctrl(e.o) \in st.live)
               /\ (e.k = "Gone" /\ e.x = "left") =>
                      (e.o \in st.gone)
               /\ (e.k \in { "Grant", "Put", "Act", "Pass" }) => e.p \in st.live
               /\ (e.k = "Grant" /\ st.why = "800.4a") => e.p = st.expect

Rules == { "103.1", "104.1", "117.1a", "117.1b", "117.1c", "117.1d", "117.2e",
           "117.3", "117.3a", "117.3b", "117.3c", "117.3d", "117.4", "117.5",
           "405.2", "405.6a", "405.6c", "500.2", "500.3", "601.2i", "603.2", "603.3",
           "603.3a", "608.1", "608.2a", "608.2b", "608.2c", "701.6", "707.10",
           "733.1", "800.4a", "800.4d" }

Ok(r, e) ==
    CASE r = "103.1"  -> R_103_1(e)
      [] r = "104.1"  -> R_104_1(e)
      [] r = "117.1a" -> R_117_1a(e)
      [] r = "117.1b" -> R_117_1b(e)
      [] r = "117.1c" -> R_117_1c(e)
      [] r = "117.1d" -> R_117_1d(e)
      [] r = "117.2e" -> R_117_2e(e)
      [] r = "117.3"  -> R_117_3(e)
      [] r = "117.3a" -> R_117_3a(e)
      [] r = "117.3b" -> R_117_3b(e)
      [] r = "117.3c" -> R_117_3c(e)
      [] r = "117.3d" -> R_117_3d(e)
      [] r = "117.4"  -> R_117_4(e)
      [] r = "117.5"  -> R_117_5(e)
      [] r = "405.2"  -> R_405_2(e)
      [] r = "405.6a" -> R_405_6a(e)
      [] r = "405.6c" -> R_405_6c(e)
      [] r = "500.2"  -> R_500_2(e)
      [] r = "500.3"  -> R_500_3(e)
      [] r = "601.2i" -> R_601_2i(e)
      [] r = "603.2"  -> R_603_2(e)
      [] r = "603.3"  -> R_603_3(e)
      [] r = "603.3a" -> R_603_3a(e)
      [] r = "608.1"  -> R_608_1(e)
      [] r = "608.2a" -> R_608_2a(e)
      [] r = "608.2b" -> R_608_2b(e)
      [] r = "608.2c" -> R_608_2c(e)
      [] r = "701.6"  -> R_701_6(e)
      [] r = "707.10" -> R_707_10(e)
      [] r = "733.1"  -> R_733_1(e)
      [] r = "800.4a" -> R_800_4a(e)
      [] r = "800.4d" -> R_800_4d(e)

(* The rules event e breaks now: the first two alone when they fail, since  *)
(* the others read a state that is not there yet or no longer.              *)
Broken(e) ==
    IF ~R_103_1(e) THEN { "103.1" }
    ELSE IF ~R_104_1(e) THEN { "104.1" }
    ELSE { r \in Rules : ~Ok(r, e) }

-----------------------------------------------------------------------------
(* The state after an allowed event.                                         *)

Expect(p, r) == [ st EXCEPT !.mode = "idle", !.who = 0, !.expect = p, !.why = r ]

(* The resolving object is finished: it is off the stack, the succession of *)
(* passes starts again and the active player is next to receive priority.   *)
Finished(o) ==
    [ st EXCEPT !.stack = Without(o), !.mode = "idle", !.who = 0, !.robj = 0,
                !.passed = {}, !.expect = ActiveOrNext(st.live), !.why = "117.3b" ]

Apply(e) ==
    CASE e.k = "Start" ->
           LET c == Snaps[e.o] IN
           [ st EXCEPT !.mode = IF c.step = "none" THEN "between"
                                ELSE IF c.prio # 0 THEN "prio" ELSE "idle",
                       !.order = c.order, !.live = Range(c.order),
                       !.active = c.active, !.step = c.step, !.stack = c.stack,
                       !.who = c.prio, !.granted = (c.prio # 0),
                       !.passed = Range(c.passed),
                       !.waiting = { [ o |-> c.waiting[i].o, p |-> c.waiting[i].p ] :
                                       i \in 1..Len(c.waiting) } ]
      [] e.k = "TurnBegin" -> [ st EXCEPT !.active = e.p ]
      [] e.k = "StepBegin" ->
           [ st EXCEPT !.step = e.x, !.mode = "idle", !.who = 0, !.passed = {},
                       !.granted = FALSE,
                       !.expect = IF e.x = "untap" THEN 0 ELSE ActiveOrNext(st.live),
                       !.why = IF e.x = "untap" THEN "" ELSE "117.3a" ]
      [] e.k = "StepEnd" -> [ st EXCEPT !.mode = "between", !.who = 0, !.expect = 0,
                                        !.why = "", !.passed = {} ]
      [] e.k = "Grant" ->
           [ st EXCEPT !.mode = "prio", !.who = e.p, !.expect = 0, !.why = "",
                       !.granted = TRUE ]
      [] e.k = "Pass" ->
           LET ps == st.passed \cup { e.p } IN
           IF st.live \subseteq ps
           THEN IF st.stack = << >>
                THEN [ st EXCEPT !.mode = "end", !.who = 0, !.passed = ps ]
                ELSE [ st EXCEPT !.mode = "res", !.who = 0, !.passed = ps,
                                 !.robj = Top.o ]
           ELSE [ st EXCEPT !.mode = "idle", !.who = 0, !.passed = ps,
                            !.expect = NextIn(e.p, st.live), !.why = "117.3d" ]
      [] e.k = "Put" ->
           LET pushed == Append(st.stack, [ o |-> e.o, p |-> e.p ]) IN
           IF e.x \in { "spell", "activated" }
           THEN [ st EXCEPT !.stack = pushed, !.back = st.mode, !.mode = "cast",
                            !.who = e.p, !.obj = e.o, !.pback = st.passed ]
           ELSE IF e.x = "triggered"
           THEN [ st EXCEPT !.stack = pushed, !.waiting = { w \in st.waiting : w.o # e.o } ]
           ELSE [ st EXCEPT !.stack = pushed ]
      [] e.k = "Done" ->
           IF st.back = "prio"
           THEN [ st EXCEPT !.mode = "idle", !.who = 0, !.obj = 0, !.passed = {},
                            !.expect = e.p, !.why = "117.3c" ]
           ELSE [ st EXCEPT !.mode = st.back, !.who = 0, !.obj = 0 ]
      [] e.k = "Undo" ->
           [ st EXCEPT !.stack = Without(e.o), !.mode = st.back, !.obj = 0,
                       !.who = IF st.back = "prio" THEN e.p ELSE 0,
                       !.passed = st.pback ]
      [] e.k = "Act" ->
           IF st.mode = "prio"
           THEN [ st EXCEPT !.mode = "idle", !.who = 0, !.passed = {},
                            !.expect = e.p,
                            !.why = IF e.x = "mana" THEN "405.6c" ELSE "117.3c" ]
           ELSE st
      [] e.k = "Resolved" -> Finished(e.o)
      [] e.k = "Gone" ->
           IF e.x = "left" THEN [ st EXCEPT !.gone = st.gone \ { e.o } ]
           ELSE IF st.mode = "res" /\ st.robj = e.o
           THEN Finished(e.o)
           ELSE [ st EXCEPT !.stack = Without(e.o) ]
      [] e.k = "Trig" -> [ st EXCEPT !.waiting = st.waiting \cup { [ o |-> e.o, p |-> e.p ] } ]
      [] e.k = "TrigDrop" -> [ st EXCEPT !.waiting = { w \in st.waiting : w.o # e.o } ]
      [] e.k = "Leaves" ->
           LET L == st.live \ { e.p }
               Mine == { st.stack[i].o : i \in { n \in 1..Len(st.stack) : st.stack[n].p = e.p } }
               base ==
                 IF st.mode = "res" /\ st.robj \in Mine
                 THEN [ st EXCEPT !.live = L, !.mode = "idle", !.who = 0, !.robj = 0,
                                  !.passed = {}, !.expect = ActiveOrNext(L), !.why = "117.3b" ]
                 ELSE IF st.mode = "prio" /\ st.who = e.p
                 THEN [ st EXCEPT !.live = L, !.mode = "idle", !.who = 0,
                                  !.expect = NextIn(e.p, L), !.why = "800.4a" ]
                 ELSE IF st.mode = "cast" /\ st.who = e.p
                 THEN [ st EXCEPT !.live = L, !.obj = 0, !.who = 0,
                                  !.mode = IF st.back = "prio" THEN "idle" ELSE st.back,
                                  !.expect = IF st.back = "prio" THEN NextIn(e.p, L) ELSE st.expect,
                                  !.why = IF st.back = "prio" THEN "800.4a" ELSE st.why ]
                 ELSE IF st.mode = "idle" /\ st.expect = e.p
                 THEN [ st EXCEPT !.live = L, !.expect = NextIn(e.p, L) ]
                 ELSE [ st EXCEPT !.live = L ]
           IN [ base EXCEPT !.stack = SelectSeq(st.stack, LAMBDA r : r.p # e.p),
                            !.gone = st.gone \cup Mine ]
      [] e.k = "Over" -> [ st EXCEPT !.mode = "over" ]

-----------------------------------------------------------------------------
(* Invariants: what the rules imply of every reachable state.               *)

\* @rule 405.2: no object is on the stack twice.
I_405_2 == \A i, j \in 1..Len(st.stack) : st.stack[i].o = st.stack[j].o => i = j

\* @rule 500.2: no step is over, and none begins, with an object on the stack.
I_500_2 == st.mode \in { "between", "end" } => st.stack = << >>

\* @rule 117.4: an object resolves only once every player still in the game
\* has passed in succession.
I_117_4 == st.mode = "res" => st.live \subseteq st.passed

\* @rule 800.4a: the holder of priority is in the game.
I_800_4a == st.mode = "prio" => st.who \in st.live

\* @rule 603.3: an ability that waits to be put on the stack is not on it.
I_603_3 == \A w \in st.waiting : ~OnStack(w.o)

Inv == I_405_2 /\ I_500_2 /\ I_117_4 /\ I_800_4a /\ I_603_3
=============================================================================
