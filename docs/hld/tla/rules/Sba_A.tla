------------------------------ MODULE Sba_A ------------------------------
EXTENDS Naturals, Sequences, FiniteSets
CONSTANTS Snaps, Sh(_)
VARIABLE st

Kinds == { "Start", "Check", "Life", "DrawEmpty", "Poison", "CmdDmg", "Grant", "Leaves", "Over" }

PoisonLim == 10
CmdrLim == 21

Init == st = [ on |-> FALSE, over |-> FALSE, live |-> {},
               low |-> {}, dr |-> {}, ps |-> {}, cm |-> {},
               owL |-> {}, owD |-> {}, owP |-> {}, owC |-> {},
               cv |-> [ x \in {} |-> 0 ] ]

Owed == st.owL \cup st.owD \cup st.owP \cup st.owC
Pending == (st.low \cup st.dr \cup st.ps \cup st.cm) \cap st.live
\* what may follow a check that made players lose: an owed loss, or a concession (104.3a: allowed at any time,
\* the conceding player leaves at once and loses, whoever owes a loss).
LeavesOwed(e) == e.k = "Leaves" /\ ((e.x = "lose" /\ e.p \in Owed) \/ e.x = "concede")

\* @rule 103.1: a game is set up once, before anything else happens in it.
R_103_1(e) == IF e.k = "Start" THEN ~st.on ELSE st.on

\* @rule 104.1: once the game is over, nothing further happens in it.
R_104_1(e) == (e.k # "Start") => ~st.over

\* @rule 704.3: a check is made when a player would get priority; it is an event only if it performs at
\* least one action, and all applicable actions happen together; so a check is not made while earlier
\* losses are still owed, and after a check nothing happens in the game until each player it made lose has left (no life change, draw, counter or damage between, and no one else leaves), and its count covers at least one action per player who meets a condition.
\* @reading: one action per losing player at least (a player meeting two conditions counts as one or more); other kinds of action may add to the count, so the count is a lower bound only.
R_704_3(e) == /\ (e.k = "Check") => (Owed = {} /\ e.o >= Cardinality(Pending))
              /\ (Owed # {}) => LeavesOwed(e)

\* @rule 117.5: before a player is given priority every applicable action has been performed.
R_117_5(e) == (e.k = "Grant") => (Pending = {} /\ Owed = {})

\* @rule 704.5a: a player at 0 or less life loses; no one gets priority while that stands unchecked.
R_704_5a(e) == (e.k = "Grant") => (st.low \cap st.live = {})

\* @rule 704.5b: a player who tried to draw from an empty library since the last check loses.
R_704_5b(e) == (e.k = "Grant") => (st.dr \cap st.live = {})

\* @rule 704.5c: a player with ten or more poison counters loses.
R_704_5c(e) == (e.k = "Grant") => (st.ps \cap st.live = {})

\* @rule 704.6c: a player dealt 21 or more by one commander loses (commander game).
R_704_6c(e) == (e.k = "Grant") => (st.cm \cap st.live = {})

\* @rule 903.10a: same threshold, same consequence: a state-based action; the damage is counted over the whole game, so
\* the highest total dealt to a player never goes down.
R_903_10a(e) == /\ (e.k = "Grant") => (st.cm \cap st.live = {})
                /\ (e.k = "CmdDmg" /\ e.p \in DOMAIN st.cv) => e.o >= st.cv[e.p]

\* @rule 104.4a: a draw is when all the players remaining lose together, so the end with no winner needs no player left in the game.
R_104_4a(e) == (e.k = "Over" /\ e.p = 0) => st.live = {}

\* @rule 104.3b: the player who is at 0 or less life leaves, as the next thing, by losing.
R_104_3b(e) == (st.owL # {}) => LeavesOwed(e)

\* @rule 104.3c: the player who tried to draw from an empty library leaves, as the next thing, by losing.
R_104_3c(e) == (st.owD # {}) => LeavesOwed(e)

\* @rule 104.3d: the player with ten or more poison counters leaves, as the next thing, by losing.
R_104_3d(e) == (st.owP # {}) => LeavesOwed(e)

\* @rule 121.4: drawing from an empty library loses at the next check; the loss is the next event.
R_121_4(e) == (st.owD # {}) => LeavesOwed(e)

Rules == { "103.1", "104.1", "704.3", "117.5", "704.5a", "704.5b", "704.5c", "704.6c", "903.10a", "104.4a",
           "104.3b", "104.3c", "104.3d", "121.4" }
Ok(r, e) == CASE r = "103.1"   -> R_103_1(e)
              [] r = "104.1"   -> R_104_1(e)
              [] r = "704.3"   -> R_704_3(e)
              [] r = "117.5"   -> R_117_5(e)
              [] r = "704.5a"  -> R_704_5a(e)
              [] r = "704.5b"  -> R_704_5b(e)
              [] r = "704.5c"  -> R_704_5c(e)
              [] r = "704.6c"  -> R_704_6c(e)
              [] r = "903.10a" -> R_903_10a(e)
              [] r = "104.4a"  -> R_104_4a(e)
              [] r = "104.3b"  -> R_104_3b(e)
              [] r = "104.3c"  -> R_104_3c(e)
              [] r = "104.3d"  -> R_104_3d(e)
              [] r = "121.4"   -> R_121_4(e)
Broken(e) == IF ~R_103_1(e) THEN { "103.1" } ELSE { r \in Rules : ~Ok(r, e) }

Apply(e) ==
    CASE e.k = "Start" ->
          LET S == Snaps[e.o]
              n == Len(S.order)
          IN [ st EXCEPT !.on = TRUE,
               !.live = { S.order[i] : i \in 1..n },
               !.low = { S.order[i] : i \in { j \in 1..n : S.life[j] <= 0 } },
               !.ps  = { S.order[i] : i \in { j \in 1..n : S.poison[j] >= PoisonLim } },
               !.cm  = { S.order[i] : i \in { j \in 1..n : S.cmdr[j] >= CmdrLim } },
               !.cv  = [ x \in { S.order[i] : i \in 1..n } |-> S.cmdr[CHOOSE i \in 1..n : S.order[i] = x] ] ]
      [] e.k = "Check" ->
          [ st EXCEPT !.owL = st.low \cap st.live, !.owD = st.dr \cap st.live,
                      !.owP = st.ps \cap st.live,  !.owC = st.cm \cap st.live,
                      !.dr = {} ]
      [] e.k = "Life" ->
          [ st EXCEPT !.low = IF e.o = 0 THEN st.low \cup {e.p} ELSE st.low \ {e.p} ]
      [] e.k = "DrawEmpty" -> [ st EXCEPT !.dr = st.dr \cup {e.p} ]
      [] e.k = "Poison" ->
          [ st EXCEPT !.ps = IF e.o >= PoisonLim THEN st.ps \cup {e.p} ELSE st.ps \ {e.p} ]
      [] e.k = "CmdDmg" ->
          [ st EXCEPT !.cm = IF e.o >= CmdrLim THEN st.cm \cup {e.p} ELSE st.cm \ {e.p},
                      !.cv = IF e.p \in DOMAIN st.cv THEN [ st.cv EXCEPT ![e.p] = e.o ] ELSE st.cv ]
      [] e.k = "Grant" -> st
      [] e.k = "Leaves" ->
          [ st EXCEPT !.live = st.live \ {e.p}, !.owL = st.owL \ {e.p}, !.owD = st.owD \ {e.p},
                      !.owP = st.owP \ {e.p}, !.owC = st.owC \ {e.p} ]
      [] e.k = "Over" -> [ st EXCEPT !.over = TRUE ]

\* @rule 119.6: a player owed a loss for life is one whose life total is 0 or less.
I_119_6 == st.owL \subseteq st.low

\* @rule 704.3: only players still in the game are owed a loss.
I_704_3 == Owed \subseteq st.live

\* @rule 104.3d: a player owed a loss for poison has the counters for it.
I_104_3d == st.owP \subseteq st.ps

Inv == I_119_6 /\ I_704_3 /\ I_104_3d
=============================================================================
