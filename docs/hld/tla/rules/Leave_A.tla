------------------------------ MODULE Leave_A ------------------------------
EXTENDS Naturals, Sequences, FiniteSets
CONSTANTS Snaps, Sh(_)
VARIABLE st

Kinds == { "Start", "TurnBegin", "Grant", "Pass", "Put", "Trig", "Act",
           "Resolved", "Gone", "Leaves", "Over" }

\* st.order: the seats of the start snapshot in turn order (never shrinks);
\* st.live: seats still in the game; st.stack: records [o, p] on the stack;
\* st.gone: stack objects of a seat that left, still owed a Gone "left";
\* st.holder: seat holding priority (0: none or unknown);
\* st.expect: seat that must receive priority next after the holder left (0: none).
Init == st = [ on |-> FALSE, over |-> FALSE, order |-> << >>, live |-> {},
               stack |-> {}, gone |-> {}, holder |-> 0, expect |-> 0 ]

Range(s) == { s[i] : i \in 1..Len(s) }
Min(S) == CHOOSE j \in S : \A k \in S : j <= k

\* The next seat in turn order after seat p that is in lv; 0 when there is none.
NextLive(ord, lv, p) ==
    LET n == Len(ord)
        idx == CHOOSE i \in 1..n : ord[i] = p
        cand == { j \in 1..(n - 1) : ord[((idx - 1 + j) % n) + 1] \in lv }
    IN IF cand = {} THEN 0 ELSE ord[((idx - 1 + Min(cand)) % n) + 1]

GoneOwed(e) == e.k = "Gone" /\ e.x = "left" /\ e.o \in st.gone

\* @rule 103.1: a game is set up once, before anything else happens in it.
R_103_1(e) == IF e.k = "Start" THEN ~st.on ELSE st.on

\* @rule 104.1: once the game is over nothing more happens in it.
R_104_1(e) == ~st.over

\* @rule 104.2a: a player wins when all that player's opponents have left, at once: so the game's end naming a winner
\* is allowed only when exactly that player is the one still in, and while one player is alone in the game the next
\* event is that end (a concession by the lone player is too late; owed removals of 800.4a may still occur).
\* @reading: no effect can make a win or a draw here (104.2b, 104.4c are not in the alphabet), so an end with a winner needs a lone seat; a lone seat leaving by "lose" is read as part of a simultaneous loss (104.4a).
R_104_2a(e) ==
    /\ (e.k = "Over" /\ e.p # 0) => st.live = {e.p}
    /\ (Cardinality(st.live) = 1) =>
         ( (e.k = "Over" /\ st.live = {e.p}) \/ (e.k = "Leaves" /\ e.x = "lose") \/ GoneOwed(e) )

\* @rule 104.3a: a player concedes at any time while still in the game, and leaves at once.
R_104_3a(e) == (e.k = "Leaves" /\ e.x = "concede") => e.p \in st.live

\* @rule 104.4a: a game is a draw only when all the remaining players have lost together, so the end with no winner needs no player left in the game, and then it is the next event.
R_104_4a(e) ==
    /\ (e.k = "Over" /\ e.p = 0) => st.live = {}
    /\ (st.live = {}) => ( (e.k = "Over" /\ e.p = 0) \/ GoneOwed(e) )

\* @rule 104.5: a player who loses leaves the game; only a player still in the game can leave.
R_104_5(e) == (e.k = "Leaves") => e.p \in st.live

\* @rule 800.4a: when a player leaves, their stack objects go at once (nothing else but further departures happens
\* until they have), a Gone "left" names only such an owed object, and priority held by the leaver goes to the next
\* player in turn order still in the game.
\* @reading: the priority passing is the next Grant event, and it must name that seat; other events may come before it.
R_800_4a(e) ==
    /\ (e.k = "Gone" /\ e.x = "left") => e.o \in st.gone
    /\ (st.gone # {}) => ( GoneOwed(e) \/ e.k \in { "Leaves", "Over" } )
    /\ (e.k = "Grant" /\ st.expect # 0) => e.p = st.expect
    /\ (e.k = "Pass" /\ st.expect # 0) => e.p = st.expect

\* @rule 800.4b: a departed seat controls no new stack object: a Put by it is refused.
R_800_4b(e) == (e.k = "Put" /\ e.x # "triggered") => e.p \in st.live

\* @rule 800.4d: a triggered ability controlled by a player who has left is not put on the stack.
R_800_4d(e) == (e.k = "Put" /\ e.x = "triggered") => e.p \in st.live

\* @rule 800.4j: when the active player has left, the first remaining player after them in seat order gets priority; a player who left never receives it or passes it.
\* @reading: a Pass by a seat that left is refused alongside the Grant, as a player no longer in the game cannot hold priority.
R_800_4j(e) == (e.k \in { "Grant", "Pass" }) => e.p \in st.live

\* @rule 800.4k: a turn of a player who has left does not begin.
R_800_4k(e) == (e.k = "TurnBegin") => e.p \in st.live

Rules == { "103.1", "104.1", "104.2a", "104.3a", "104.4a", "104.5", "800.4a",
           "800.4b", "800.4d", "800.4j", "800.4k" }

Ok(r, e) ==
    CASE r = "103.1"  -> R_103_1(e)
      [] r = "104.1"  -> R_104_1(e)
      [] r = "104.2a" -> R_104_2a(e)
      [] r = "104.3a" -> R_104_3a(e)
      [] r = "104.4a" -> R_104_4a(e)
      [] r = "104.5"  -> R_104_5(e)
      [] r = "800.4a" -> R_800_4a(e)
      [] r = "800.4b" -> R_800_4b(e)
      [] r = "800.4d" -> R_800_4d(e)
      [] r = "800.4j" -> R_800_4j(e)
      [] r = "800.4k" -> R_800_4k(e)

\* Before Start there is no game state to test the other checks on, so only 103.1 speaks.
Broken(e) == IF ~R_103_1(e) THEN { "103.1" }
             ELSE IF e.k = "Start" THEN { }
             ELSE { r \in Rules : ~Ok(r, e) }

Apply(e) ==
    CASE e.k = "Start" ->
           LET s == Snaps[e.o]
               lv == Range(s.order)
               stk == Range(s.stack)
           IN [ on |-> TRUE, over |-> FALSE, order |-> s.order, live |-> lv,
                stack |-> stk,
                gone |-> { r.o : r \in { q \in stk : q.p \notin lv } },
                holder |-> IF s.prio \in lv THEN s.prio ELSE 0,
                expect |-> 0 ]
      [] e.k = "Grant" -> [ st EXCEPT !.holder = e.p, !.expect = 0 ]
      [] e.k = "Pass" -> [ st EXCEPT !.holder = 0, !.expect = 0 ]
      [] e.k = "Put" -> [ st EXCEPT !.stack = st.stack \cup { [o |-> e.o, p |-> e.p] } ]
      [] e.k = "Resolved" ->
           [ st EXCEPT !.stack = { r \in st.stack : r.o # e.o }, !.gone = st.gone \ { e.o } ]
      [] e.k = "Gone" ->
           [ st EXCEPT !.stack = { r \in st.stack : r.o # e.o }, !.gone = st.gone \ { e.o } ]
      [] e.k = "Leaves" ->
           LET lv == st.live \ { e.p }
               nxt == NextLive(st.order, lv, e.p)
           IN [ st EXCEPT !.live = lv,
                          !.gone = st.gone \cup { r.o : r \in { q \in st.stack : q.p = e.p } },
                          !.holder = IF st.holder = e.p THEN 0 ELSE st.holder,
                          !.expect = IF st.holder = e.p \/ st.expect = e.p THEN nxt ELSE st.expect ]
      [] e.k = "Over" -> [ st EXCEPT !.over = TRUE ]
      [] e.k \in { "TurnBegin", "Trig", "Act" } -> st

\* @rule 104.1: a game that is over was one that began.
I_104_1 == st.over => st.on

\* @rule 104.5: only players of the game's start can be in it.
I_104_5 == st.live \subseteq Range(st.order)

\* @rule 800.4a: an object on the stack belongs to a player in the game, or is owed its departure at once.
I_800_4a_stack == \A r \in st.stack : r.p \in st.live \/ r.o \in st.gone

\* @rule 800.4a: priority is held, and owed, only by players in the game.
I_800_4a_holder == /\ st.holder \in st.live \cup {0}
                   /\ st.expect \in st.live \cup {0}

Inv == I_104_1 /\ I_104_5 /\ I_800_4a_stack /\ I_800_4a_holder
=============================================================================
