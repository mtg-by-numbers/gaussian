------------------------------ MODULE Sba_B ------------------------------
EXTENDS Naturals, Sequences, FiniteSets
CONSTANTS Snaps, Sh(_)
VARIABLE st

Kinds == { "Start", "Check", "Life", "DrawEmpty", "Poison", "CmdDmg", "Grant", "Leaves", "Over" }

\* Thresholds taken from the rules (the model's counts never reach them).
PoisonLose == 10
CmdrLose   == 21

\* st: on, over; live = seats in the game; low = seats whose life is 0 or less;
\* drew = seats that tried to draw from an empty library since the last check;
\* pois = seats at the poison threshold; cmd = seats at the commander threshold;
\* cmax = per seat, the highest commander total seen so far (it never falls);
\* owed = seats a check has just made lose and that have not yet left.
Init == st = [ on |-> FALSE, over |-> FALSE, live |-> {}, low |-> {}, drew |-> {},
               pois |-> {}, cmd |-> {}, owed |-> {},
               cmax |-> [ q \in {} |-> 0 ] ]

Pending == (st.low \cup st.drew \cup st.pois \cup st.cmd) \cap st.live

\* @rule 103.1: a game is set up once, before anything else happens in it.
R_103_1(e) == IF e.k = "Start" THEN ~st.on ELSE st.on

\* @rule 104.1: once the game has ended nothing more happens in it.
R_104_1(e) == ~st.over

\* @rule 704.3: the check performs all applicable actions together as one event (count at least the number of losers), and the players it made lose leave right after it, before anything else.
\* @reading: a concede (104.3a, at any time) is the one event allowed between a check and the departures it owes; a conceding owed player's concede is their departure.
\* @reading: the check's count may exceed the number of losses (other kinds of action are not in the alphabet); a check with no loss pending is allowed.
R_704_3(e) == /\ (e.k = "Check") => e.o >= Cardinality(Pending)
              /\ (st.owed # {}) => (e.k = "Leaves" /\ ((e.x = "lose" /\ e.p \in st.owed) \/ e.x = "concede"))

\* @rule 117.5: before a player would get priority every applicable action has been performed, and none is left owed.
R_117_5(e) == (e.k = "Grant") => (Pending = {} /\ st.owed = {})

\* @rule 704.5a: a player at 0 or less life must have lost before anyone gets priority.
R_704_5a(e) == (e.k = "Grant") => (st.low \cap st.live = {})

\* @rule 119.6: same condition, as a state-based action.
R_119_6(e) == (e.k = "Grant") => (st.low \cap st.live = {})

\* @rule 104.3b: a player at 0 or less life loses the next time a player would receive priority.
R_104_3b(e) == (e.k = "Grant") => (st.low \cap st.live = {})

\* @rule 704.5b: a player who tried to draw from an empty library since the last check has lost before priority.
R_704_5b(e) == (e.k = "Grant") => (st.drew \cap st.live = {})

\* @rule 104.3c: a player required to draw more than the library holds loses the next time a player would receive priority.
R_104_3c(e) == (e.k = "Grant") => (st.drew \cap st.live = {})

\* @rule 121.4: a player who tried to draw from an empty library loses the next time a player would receive priority.
R_121_4(e) == (e.k = "Grant") => (st.drew \cap st.live = {})

\* @rule 704.5c: a player with ten or more poison counters has lost before anyone gets priority.
R_704_5c(e) == (e.k = "Grant") => (st.pois \cap st.live = {})

\* @rule 104.3d: ten or more poison counters: the player loses the next time a player would receive priority.
R_104_3d(e) == (e.k = "Grant") => (st.pois \cap st.live = {})

\* @rule 704.6c: a player dealt 21 or more by one commander has lost before anyone gets priority.
R_704_6c(e) == (e.k = "Grant") => (st.cmd \cap st.live = {})

\* @rule 903.10a: 21 or more combat damage from one commander makes that player lose, as a state-based action; the damage is counted over the whole game, so the highest total a seat has been dealt never goes down.
\* @reading: "over the course of the game" read as cumulative, so a later highest-total report is at least the earlier one (the text implies it, does not state it).
R_903_10a(e) == /\ (e.k = "Grant") => (st.cmd \cap st.live = {})
                /\ (e.k = "CmdDmg") => e.o >= st.cmax[e.p]

\* @rule 104.4a: a draw (the game over with no winner) is when all players remaining lose together, so no one may remain in the game.
\* @reading: only this route to a draw is in the alphabet; effects, loops and agreement (104.4b, 104.4c, 104.4i) leave no event here.
R_104_4a(e) == (e.k = "Over" /\ e.p = 0) => st.live = {}

Rules == { "103.1", "104.1", "704.3", "117.5", "704.5a", "119.6", "104.3b", "704.5b", "104.3c", "121.4",
           "704.5c", "104.3d", "704.6c", "903.10a", "104.4a" }
Ok(r, e) == CASE r = "103.1" -> R_103_1(e)
              [] r = "104.1" -> R_104_1(e)
              [] r = "704.3" -> R_704_3(e)
              [] r = "117.5" -> R_117_5(e)
              [] r = "704.5a" -> R_704_5a(e)
              [] r = "119.6" -> R_119_6(e)
              [] r = "104.3b" -> R_104_3b(e)
              [] r = "704.5b" -> R_704_5b(e)
              [] r = "104.3c" -> R_104_3c(e)
              [] r = "121.4" -> R_121_4(e)
              [] r = "704.5c" -> R_704_5c(e)
              [] r = "104.3d" -> R_104_3d(e)
              [] r = "704.6c" -> R_704_6c(e)
              [] r = "903.10a" -> R_903_10a(e)
              [] r = "104.4a" -> R_104_4a(e)
Broken(e) == IF ~R_103_1(e) THEN { "103.1" } ELSE { r \in Rules : ~Ok(r, e) }

Apply(e) ==
    CASE e.k = "Start" ->
           LET s == Snaps[e.o]
               n == Len(s.order)
           IN [ st EXCEPT !.on = TRUE,
                !.live = { s.order[i] : i \in 1..n },
                !.low  = { s.order[i] : i \in { j \in 1..n : s.life[j] <= 0 } },
                !.pois = { s.order[i] : i \in { j \in 1..n : s.poison[j] >= PoisonLose } },
                !.cmd  = { s.order[i] : i \in { j \in 1..n : s.cmdr[j] >= CmdrLose } },
                !.cmax = [ q \in { s.order[i] : i \in 1..n } |-> s.cmdr[CHOOSE j \in 1..n : s.order[j] = q] ] ]
      [] e.k = "Check" -> [ st EXCEPT !.owed = Pending, !.drew = {} ]
      [] e.k = "Life" -> [ st EXCEPT !.low = IF e.o = 0 THEN @ \cup {e.p} ELSE @ \ {e.p} ]
      [] e.k = "DrawEmpty" -> [ st EXCEPT !.drew = @ \cup {e.p} ]
      [] e.k = "Poison" -> [ st EXCEPT !.pois = IF e.o >= PoisonLose THEN @ \cup {e.p} ELSE @ \ {e.p} ]
      [] e.k = "CmdDmg" -> [ st EXCEPT !.cmd = IF e.o >= CmdrLose THEN @ \cup {e.p} ELSE @ \ {e.p},
                                      !.cmax[e.p] = e.o ]
      [] e.k = "Grant" -> st
      [] e.k = "Leaves" -> [ st EXCEPT !.live = @ \ {e.p}, !.owed = @ \ {e.p} ]
      [] e.k = "Over" -> [ st EXCEPT !.over = TRUE ]

\* @rule 704.3: players made to lose by a check are in the game until they leave.
I_704_3 == st.owed \subseteq st.live

\* @rule 104.1: an ended game has no one owed a departure.
I_104_1 == st.over => st.owed = {}

Inv == I_704_3 /\ I_104_1
=============================================================================
