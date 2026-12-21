------------------------------ MODULE Trigger_B ------------------------------
EXTENDS Naturals, Sequences, FiniteSets
CONSTANTS Snaps, Sh(_)
VARIABLE st

Kinds == { "Start", "TurnBegin", "Trig", "TrigDrop", "Put", "Grant", "Gone", "Resolved", "Leaves", "Over" }

\* wait: set of [o, p, r]; r = 0 is the round being put on the stack now, r = 1 a later round.
\* busy: a triggered ability has been put on the stack since the last priority grant.
\* stk: numbers of the objects on the stack. ctl: set of [o, p], controller of each object on the stack. ord: the seats in turn order at the start. live: seats still in.
\* active: the active player, 0 when unknown.
Init == st = [ on |-> FALSE, over |-> FALSE, ord |-> << >>, live |-> {}, active |-> 0,
               wait |-> {}, busy |-> FALSE, stk |-> {}, nt |-> {}, ctl |-> {} ]

Range(s) == { s[i] : i \in 1..Len(s) }
WaitO(w) == { x.o : x \in w }
IsWaiting(o) == o \in WaitO(st.wait)
OnStack(o) == o \in st.stk

Idx(p) == IF \E i \in 1..Len(st.ord) : st.ord[i] = p THEN CHOOSE i \in 1..Len(st.ord) : st.ord[i] = p ELSE 0
\* distance of seat p after the active player in turn order (0 for the active player)
Dist(p) == (Idx(p) + Len(st.ord) - Idx(st.active)) % Len(st.ord)
\* p comes strictly before q in APNAP order; unknown (so FALSE) when the active player is unknown
Earlier(p, q) == /\ st.active # 0 /\ Idx(st.active) > 0 /\ Idx(p) > 0 /\ Idx(q) > 0
                 /\ Dist(p) < Dist(q)

\* a later round becomes the current one once the current one is empty
Norm(w) == IF \E x \in w : x.r = 0 THEN w ELSE { [o |-> x.o, p |-> x.p, r |-> 0] : x \in w }

\* @rule 103.1: a game is set up once, before anything else happens in it.
R_103_1(e) == IF e.k = "Start" THEN ~st.on ELSE st.on

\* @rule 104.1: once the game has ended nothing more happens in it.
R_104_1(e) == st.over => FALSE

\* @rule 603.2: an ability that has triggered waits once; the same ability is not newly triggered while it still waits or is on the stack.
\* @reading: a number already waiting or on the stack cannot trigger again; a fresh trigger needs a fresh object number.
R_603_2(e) == (e.k = "Trig") => (~IsWaiting(e.o) /\ ~OnStack(e.o))

\* @rule 603.3: a triggered ability goes on the stack only from waiting; a waiting ability is not put as anything else; only objects on the stack resolve or leave it.
R_603_3(e) ==
    /\ (e.k = "Put" /\ e.x = "triggered") => IsWaiting(e.o)
    /\ (e.k = "Put" /\ e.x # "triggered") => ~IsWaiting(e.o)
    /\ (e.k \in {"Resolved", "Gone"}) => OnStack(e.o)

\* @rule 603.3a: the ability goes on the stack under the player who controlled it when it triggered.
R_603_3a(e) == (e.k = "Put" /\ e.x = "triggered") => (\E x \in st.wait : x.o = e.o /\ x.p = e.p)

\* @rule 603.3b: abilities are put on in rounds; within a round the active player's go first, then each other player's in turn order; abilities that triggered during the process wait for a later round.
\* @reading: only the controller order is checked, since the alphabet does not say which abilities trigger off another ability triggering; those are treated like the rest of their round.
\* @reading: a trigger that happens after the first triggered Put since the last priority belongs to a later round; the alternative is that all waiting abilities are one round.
R_603_3b(e) == (e.k = "Put" /\ e.x = "triggered") =>
    ( /\ \E x \in st.wait : x.o = e.o /\ x.r = 0
      /\ ~(\E y \in st.wait : y.r = 0 /\ Earlier(y.p, e.p)) )

\* @rule 603.3d: only a waiting ability can be dropped from waiting.
\* @reading: any waiting ability may be dropped (no legal choice, or otherwise illegal); the alternative is only abilities with targets.
R_603_3d(e) == (e.k = "TrigDrop") => IsWaiting(e.o)

\* @rule 603.4: an ability is removed on resolving for a false intervening condition only if it has one.
R_603_4(e) == (e.k = "Gone" /\ e.x = "if") => Sh(e.o).iif

\* @rule 608.2a: only a triggered ability on the stack is removed for a false intervening condition; a spell or other object put on the stack is not.
\* @reading: an object of the start snapshot's stack has unknown kind, so it is not refused; only objects Put as something other than triggered are.
R_608_2a(e) == (e.k = "Gone" /\ e.x = "if") => (OnStack(e.o) /\ e.o \notin st.nt)

\* @rule 104.2a: when only one seat is left of several, that player wins at once, so the game is already ended: only the end itself (and the bookkeeping of the leaver's objects leaving) may follow.
\* @reading: a leaving player's objects leaving the stack (Gone "left") is part of the leave and is still allowed; every other event, triggers and drops included, is refused. The alternative lets triggers and drops through.
R_104_2a(e) == (e.k \notin {"Over"} /\ ~(e.k = "Gone" /\ e.x = "left")) => ~(Len(st.ord) > 1 /\ Cardinality(st.live) = 1)

\* @rule 800.4a: when a player leaves, the objects that player controlled on the stack leave the game; afterwards such an object cannot be countered, resolve, or leave the stack in any other way.
\* @reading: the controller recorded at Put (or in the start snapshot's stack) stands for the owner; an object whose controller has left may only go by Gone "left".
R_800_4a(e) == (e.k \in {"Gone", "Resolved"} /\ ~(e.k = "Gone" /\ e.x = "left")) =>
    ~(\E c \in st.ctl : c.o = e.o /\ c.p \notin st.live)

\* @rule 117.2a: each time a player would receive priority, the abilities of the current round have already been put on the stack.
R_117_2a(e) == (e.k = "Grant") => ~(\E x \in st.wait : x.r = 0)

\* @rule 117.5: priority comes only after the waiting abilities are all put on the stack (or dropped), none left over.
R_117_5(e) == (e.k = "Grant") => st.wait = {}

\* @rule 800.4d: a triggered ability whose controller has left the game is not put on the stack.
R_800_4d(e) == (e.k = "Put" /\ e.x = "triggered") => e.p \in st.live

Rules == { "103.1", "104.1", "603.2", "603.3", "603.3a", "603.3b", "603.3d", "603.4", "608.2a", "117.2a", "117.5", "800.4d", "104.2a", "800.4a" }
Ok(r, e) == CASE r = "103.1" -> R_103_1(e)
              [] r = "104.1" -> R_104_1(e)
              [] r = "603.2" -> R_603_2(e)
              [] r = "603.3" -> R_603_3(e)
              [] r = "603.3a" -> R_603_3a(e)
              [] r = "603.3b" -> R_603_3b(e)
              [] r = "603.3d" -> R_603_3d(e)
              [] r = "603.4" -> R_603_4(e)
              [] r = "608.2a" -> R_608_2a(e)
              [] r = "117.2a" -> R_117_2a(e)
              [] r = "117.5" -> R_117_5(e)
              [] r = "800.4d" -> R_800_4d(e)
              [] r = "104.2a" -> R_104_2a(e)
              [] r = "800.4a" -> R_800_4a(e)
Broken(e) == IF ~R_103_1(e) THEN { "103.1" }
             ELSE IF ~R_104_1(e) THEN { "104.1" }
             ELSE { r \in Rules : ~Ok(r, e) }

Apply(e) ==
    CASE e.k = "Start" ->
           [ st EXCEPT !.on = TRUE,
                       !.ord = Snaps[e.o].order,
                       !.live = Range(Snaps[e.o].order),
                       !.active = Snaps[e.o].active,
                       !.wait = { [o |-> x.o, p |-> x.p, r |-> 0] : x \in Range(Snaps[e.o].waiting) },
                       !.stk = { Snaps[e.o].stack[i].o : i \in 1..Len(Snaps[e.o].stack) },
                       !.ctl = { [o |-> Snaps[e.o].stack[i].o, p |-> Snaps[e.o].stack[i].p] : i \in 1..Len(Snaps[e.o].stack) } ]
      [] e.k = "TurnBegin" -> [ st EXCEPT !.active = e.p ]
      [] e.k = "Trig" ->
           [ st EXCEPT !.wait = Norm(st.wait \cup { [o |-> e.o, p |-> e.p, r |-> IF st.busy THEN 1 ELSE 0] }) ]
      [] e.k = "TrigDrop" -> [ st EXCEPT !.wait = Norm({ x \in st.wait : x.o # e.o }) ]
      [] e.k = "Put" ->
           IF e.x = "triggered"
           THEN [ st EXCEPT !.wait = Norm({ x \in st.wait : x.o # e.o }), !.busy = TRUE, !.stk = st.stk \cup { e.o }, !.ctl = st.ctl \cup { [o |-> e.o, p |-> e.p] } ]
           ELSE [ st EXCEPT !.stk = st.stk \cup { e.o }, !.nt = st.nt \cup { e.o }, !.ctl = st.ctl \cup { [o |-> e.o, p |-> e.p] } ]
      [] e.k = "Grant" -> [ st EXCEPT !.busy = FALSE ]
      [] e.k = "Gone" -> [ st EXCEPT !.stk = st.stk \ { e.o }, !.nt = st.nt \ { e.o }, !.ctl = { c \in st.ctl : c.o # e.o } ]
      [] e.k = "Resolved" -> [ st EXCEPT !.stk = st.stk \ { e.o }, !.nt = st.nt \ { e.o }, !.ctl = { c \in st.ctl : c.o # e.o } ]
      [] e.k = "Leaves" -> [ st EXCEPT !.live = st.live \ { e.p } ]
      [] e.k = "Over" -> [ st EXCEPT !.over = TRUE ]

\* @rule 603.3b: a later round only waits while the current round is not empty.
I_603_3b == (\E x \in st.wait : x.r = 1) => (\E x \in st.wait : x.r = 0)

\* @rule 603.3: an ability is never both waiting and on the stack.
I_603_3 == ~(\E x \in st.wait : x.o \in st.stk)

Inv == I_603_3b /\ I_603_3
=============================================================================
