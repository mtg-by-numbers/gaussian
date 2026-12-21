------------------------------ MODULE Leave_B ------------------------------
EXTENDS Naturals, Sequences, FiniteSets
CONSTANTS Snaps, Sh(_)
VARIABLE st

Kinds == { "Start", "TurnBegin", "Grant", "Pass", "Put", "Trig", "Act",
           "Resolved", "Gone", "Leaves", "Over" }

\* live: seats in the game; ord: turn order at start; act: active player (0: none or left);
\* lact: an active player who left; holder/nx: who holds priority and who must get it after a leave;
\* stk: stack records [o,p]; ow: stack objects owed a Gone "left"; pend: some player left since start;
\* win: the winner recorded by Over.
Init == st = [ on |-> FALSE, over |-> FALSE, win |-> 0, live |-> {}, ord |-> << >>,
               act |-> 0, lact |-> 0, holder |-> 0, nx |-> 0, stk |-> {}, ow |-> {},
               pend |-> FALSE ]

NextLive(p, lv, ord) ==
    LET n == Len(ord)
        idx == CHOOSE i \in 1..n : ord[i] = p
        ds == { d \in 1..n : ord[((idx - 1 + d) % n) + 1] \in lv }
    IN IF ds = {} THEN 0
       ELSE ord[((idx - 1 + (CHOOSE d \in ds : \A c \in ds : d <= c)) % n) + 1]

Owing == st.ow # {}
GoneLeft(e) == e.k = "Gone" /\ e.x = "left" /\ e.o \in st.ow
EndOwed == st.pend /\ ~st.over /\ Cardinality(st.live) <= 1

\* @rule 103.1: a game is set up once, as the first thing that happens in it.
R_103_1(e) == IF e.k = "Start" THEN ~st.on ELSE st.on

\* @rule 104.1: once the game has ended nothing more happens in it, and it ends only once.
R_104_1(e) == ~st.over

\* @rule 104.2a: a lone remaining player wins at once, and a winner is only named when every opponent has left.
\* @reading: when one player remains after a leave, the next event is the win, or the last player also leaving by losing (the simultaneous case of 104.4a), apart from owed removals of stack objects; a concession by that last player is refused.
R_104_2a(e) ==
    /\ (e.k = "Over" /\ e.p > 0) => st.live = {e.p}
    /\ (EndOwed /\ Cardinality(st.live) = 1) =>
         (e.k = "Over" \/ (e.k = "Leaves" /\ e.x = "lose") \/ GoneLeft(e))

\* @rule 104.3a: a player still in the game may concede at any time (no timing condition), and leaves.
R_104_3a(e) == (e.k = "Leaves" /\ e.x = "concede") => e.p \in st.live

\* @rule 104.4a: a draw is declared only when no player remains, and once none remains the draw follows at once.
\* @reading: a draw (Over with no winner) needs every player to have left (104.5 makes a drawn player leave); other kinds of draw are not in this module's rules.
R_104_4a(e) ==
    /\ (e.k = "Over" /\ e.p = 0) => st.live = {}
    /\ (EndOwed /\ st.live = {}) => (e.k = "Over" \/ GoneLeft(e))

\* @rule 104.5: a player who loses leaves the game, so only a player still in it can leave by losing.
R_104_5(e) == (e.k = "Leaves" /\ e.x = "lose") => e.p \in st.live

\* @rule 800.4a: when a player leaves, their stack objects are removed at once; a left player holds no priority and receives none; priority of a leaver passes to the next remaining player in turn order.
\* @reading: while removals are owed only removals, further leaves and the end of the game may happen; any Put by a seat that has left is refused; a priority passing from a leaver is not an event, so the next Grant or Pass must be the successor's.
R_800_4a(e) ==
    /\ (e.k = "Gone" /\ e.x = "left") => e.o \in st.ow
    /\ Owing => (GoneLeft(e) \/ e.k = "Leaves" \/ e.k = "Over")
    /\ e.k \in {"Grant", "Pass", "Put"} => e.p \in st.live
    /\ e.k \in {"Grant", "Pass"} => (st.nx = 0 \/ e.p = st.nx)

\* @rule 800.4d: an ability controlled by a player who has left is not put on the stack.
R_800_4d(e) == (e.k = "Put" /\ e.x = "triggered") => e.p \in st.live

\* @rule 800.4j: when the active player has left, the turn goes on without one and that player is never given priority.
R_800_4j(e) == (e.k = "Grant") => (st.lact = 0 \/ e.p # st.lact)

\* @rule 800.4k: a player who has left does not begin a turn.
R_800_4k(e) == (e.k = "TurnBegin") => e.p \in st.live

Rules == { "103.1", "104.1", "104.2a", "104.3a", "104.4a", "104.5",
           "800.4a", "800.4d", "800.4j", "800.4k" }
Ok(r, e) ==
    CASE r = "103.1"  -> R_103_1(e)  [] r = "104.1"  -> R_104_1(e)
      [] r = "104.2a" -> R_104_2a(e) [] r = "104.3a" -> R_104_3a(e)
      [] r = "104.4a" -> R_104_4a(e) [] r = "104.5"  -> R_104_5(e)
      [] r = "800.4a" -> R_800_4a(e) [] r = "800.4d" -> R_800_4d(e)
      [] r = "800.4j" -> R_800_4j(e) [] r = "800.4k" -> R_800_4k(e)
Broken(e) ==
    IF ~R_103_1(e) \/ e.k = "Start" THEN
        (IF ~R_103_1(e) THEN { "103.1" } ELSE {})
    ELSE { r \in Rules : ~Ok(r, e) }

Apply(e) ==
    CASE e.k = "Start" ->
           [ st EXCEPT !.on = TRUE,
                 !.live = { Snaps[e.o].order[i] : i \in 1..Len(Snaps[e.o].order) },
                 !.ord = Snaps[e.o].order,
                 !.act = Snaps[e.o].active,
                 !.holder = Snaps[e.o].prio,
                 !.stk = { [o |-> Snaps[e.o].stack[i].o, p |-> Snaps[e.o].stack[i].p] : i \in 1..Len(Snaps[e.o].stack) } ]
      [] e.k = "TurnBegin" -> [ st EXCEPT !.act = e.p, !.lact = 0 ]
      [] e.k = "Grant" -> [ st EXCEPT !.holder = e.p, !.nx = 0 ]
      [] e.k = "Pass" -> [ st EXCEPT !.holder = 0, !.nx = 0 ]
      [] e.k = "Put" -> [ st EXCEPT !.stk = st.stk \cup {[o |-> e.o, p |-> e.p]} ]
      [] e.k = "Trig" -> st
      [] e.k = "Act" -> st
      [] e.k = "Resolved" -> [ st EXCEPT !.stk = { r \in st.stk : r.o # e.o },
                                         !.ow = st.ow \ {e.o} ]
      [] e.k = "Gone" -> [ st EXCEPT !.stk = { r \in st.stk : r.o # e.o },
                                     !.ow = st.ow \ {e.o} ]
      [] e.k = "Leaves" ->
           LET lv == st.live \ {e.p}
               sc == NextLive(e.p, lv, st.ord)
           IN [ st EXCEPT !.live = lv, !.pend = TRUE,
                  !.act = IF st.act = e.p THEN 0 ELSE st.act,
                  !.lact = IF st.act = e.p THEN e.p ELSE st.lact,
                  !.holder = IF st.holder = e.p THEN sc ELSE st.holder,
                  !.nx = IF st.holder = e.p THEN sc ELSE st.nx,
                  !.ow = st.ow \cup { r.o : r \in { q \in st.stk : q.p = e.p } } ]
      [] e.k = "Over" -> [ st EXCEPT !.over = TRUE, !.win = e.p ]

\* @rule 104.2a: a recorded winner is the only player left.
I_104_2a == (st.over /\ st.win > 0) => st.live = {st.win}

\* @rule 104.4a: a game recorded as a draw has no player left in it.
I_104_4a == (st.over /\ st.win = 0) => st.live = {}

\* @rule 800.4a: after the removals are done, no stack object belongs to a player who has left, and a left player holds no priority.
I_800_4a == st.on =>
    /\ \A r \in st.stk : (st.over \/ r.p \in st.live \/ r.o \in st.ow)
    /\ (st.holder # 0 => st.holder \in st.live)
    /\ st.live \subseteq { st.ord[i] : i \in 1..Len(st.ord) }

\* @rule 800.4j: the active player, when there is one, is still in the game.
I_800_4j == st.act # 0 => st.act \in st.live

Inv == I_104_2a /\ I_104_4a /\ I_800_4a /\ I_800_4j
=============================================================================
