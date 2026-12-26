---------------------------- MODULE Trigger_A ----------------------------
EXTENDS Naturals, Sequences, FiniteSets
CONSTANTS Snaps, Sh(_)
VARIABLE st

Kinds == { "Start", "TurnBegin", "Trig", "TrigDrop", "Put", "Grant", "Gone",
           "Resolved", "Leaves", "Over" }

\* st.ord: seats in the game, turn order. st.active: active seat, 0 unknown.
\* st.waiting: triggered, not yet on the stack, records [o, p].
\* st.bt: the batch being put now, a subset of waiting (empty: none begun).
\* st.stack: records [o, p, h] (h: how it was put, "?" when from a snapshot).
Init == st = [ on |-> FALSE, over |-> FALSE, ord |-> << >>, active |-> 0,
               waiting |-> {}, bt |-> {}, stack |-> {}, won |-> FALSE ]

Rng(s) == { s[i] : i \in 1..Len(s) }
Seats == Rng(st.ord)
WObjs == { w.o : w \in st.waiting }
SObjs == { s.o : s \in st.stack }
Pos(p) == CHOOSE i \in 1..Len(st.ord) : st.ord[i] = p
\* distance of a seat from the active player in turn order (APNAP position)
Rank(p) == IF st.active \in Seats
             THEN (Pos(p) + Len(st.ord) - Pos(st.active)) % Len(st.ord)
             ELSE Pos(p)
Cur == IF st.bt = {} THEN st.waiting ELSE st.bt
Entry(e) == { w \in st.waiting : w.o = e.o }

\* @rule 103.1: a game is set up once, before anything else is in it.
R_103_1(e) == IF e.k = "Start" THEN ~st.on ELSE st.on

\* @rule 104.1: when the game has ended nothing more happens in it.
R_104_1(e) == ~st.over

\* @rule 104.2a: when all opponents of a player have left, that player wins at once, so the game is
\* decided and nothing but its end may follow.
\* @reading: "the game ends" is read as: only the Over event may follow the leave that leaves one seat;
\* applies only when the game had two or more seats before that leave (a one-seat snapshot has no opponents).
\* @reading: dropping a waiting ability whose controller has left is part of that leave's bookkeeping
\* (800.4a, 800.4d: it is never put on the stack), not a new happening, so it is still allowed after the
\* win; dropping any other waiting ability stays refused.
R_104_2a(e) == st.won =>
    (e.k = "Over" \/ (e.k = "TrigDrop" /\ \E w \in st.waiting : w.o = e.o /\ w.p \notin Seats))

\* @rule 603.2: an ability that triggers waits as one new object; an object that already waits or
\* is on the stack does not trigger again under the same number.
\* @reading: no history of used numbers is kept, so a number that left the stack may be reused; the
\* alternative (never reused) is an alphabet property, not a rule.
R_603_2(e) == (e.k = "Trig") => (e.o \notin WObjs /\ e.o \notin SObjs)

\* @rule 603.3: only an ability that has triggered and waits is put on the stack as a triggered
\* ability; any other object put there neither waits nor is already there; an object on the stack
\* stays until it resolves or leaves, so only such an object resolves or leaves.
R_603_3(e) ==
    /\ (e.k = "Put") =>
          IF e.x = "triggered" THEN Entry(e) # {}
          ELSE (e.o \notin WObjs /\ e.o \notin SObjs)
    /\ (e.k \in {"Resolved", "Gone"}) => e.o \in SObjs

\* @rule 603.3a: the controller who puts the ability is the one who controlled its source when it triggered.
R_603_3a(e) == (e.k = "Put" /\ e.x = "triggered") => \A w \in Entry(e) : w.p = e.p

\* @rule 603.3b: abilities that wait together are put as one batch; abilities that trigger after the
\* batch began wait for the next batch.
\* @reading: the "not another ability triggering" first part is not visible; the batch is whatever waited
\* when the first one was put.
R_603_3b(e) == (e.k = "Put" /\ e.x = "triggered") => Entry(e) \cap Cur # {}

\* @rule 603.3d: a waiting ability can be dropped instead of put when no legal choice can be made for it.
\* @reading: a drop is allowed for any waiting ability; the alphabet does not carry the reason.
R_603_3d(e) == (e.k = "TrigDrop") => e.o \in WObjs

\* @rule 800.4d: an ability controlled by a player who left is not put on the stack.
R_800_4d(e) == (e.k = "Put" /\ e.x = "triggered") => e.p \in Seats

\* @rule 117.5: before a player receives priority every waiting ability is put on the stack (or dropped).
R_117_5(e) == (e.k = "Grant") => st.waiting = {}

\* @rule 117.2a: each ability that has triggered and is not yet on the stack goes on when a player would receive priority.
R_117_2a(e) == (e.k = "Grant") => st.waiting = {}

\* @rule 405.3: objects put on together go on with the active player's lowest, then the others in turn order.
\* @reading: the same order as 101.4 is applied to a batch of triggered abilities; abilities of seats that
\* left are not counted (they cannot be put).
R_405_3(e) == (e.k = "Put" /\ e.x = "triggered") =>
    \A w \in Cur : (w.p \in Seats /\ e.p \in Seats) => Rank(e.p) <= Rank(w.p)

\* @rule 603.4: the intervening-condition check removes only an ability that has such a clause.
R_603_4(e) == (e.k = "Gone" /\ e.x = "if") => Sh(e.o).iif

\* @rule 608.2a: removal for the intervening condition happens to a triggered ability on the stack.
R_608_2a(e) == (e.k = "Gone" /\ e.x = "if") =>
    \E s \in st.stack : s.o = e.o /\ s.h \in { "triggered", "?" }

\* @rule 101.4: players choose in turn order starting at the active player, so the one who puts a
\* triggered ability of a batch is the earliest seat of that order who still has one waiting in it.
R_101_4(e) == (e.k = "Put" /\ e.x = "triggered") =>
    \A w \in Cur : (w.p \in Seats /\ e.p \in Seats) => Rank(e.p) <= Rank(w.p)

Rules == { "103.1", "104.1", "104.2a", "603.2", "603.3", "603.3a", "603.3b", "603.3d", "800.4d",
           "117.5", "117.2a", "405.3", "603.4", "608.2a", "101.4" }
Ok(r, e) ==
    CASE r = "103.1"   -> R_103_1(e)
      [] r = "104.1"   -> R_104_1(e)
      [] r = "104.2a"  -> R_104_2a(e)
      [] r = "603.2"   -> R_603_2(e)
      [] r = "603.3"   -> R_603_3(e)
      [] r = "603.3a"  -> R_603_3a(e)
      [] r = "603.3b"  -> R_603_3b(e)
      [] r = "603.3d"  -> R_603_3d(e)
      [] r = "800.4d"  -> R_800_4d(e)
      [] r = "117.5"   -> R_117_5(e)
      [] r = "117.2a"  -> R_117_2a(e)
      [] r = "405.3"   -> R_405_3(e)
      [] r = "603.4"   -> R_603_4(e)
      [] r = "608.2a"  -> R_608_2a(e)
      [] r = "101.4"   -> R_101_4(e)
Broken(e) == IF ~R_103_1(e) THEN { "103.1" } ELSE { r \in Rules : ~Ok(r, e) }

Apply(e) ==
    CASE e.k = "Start" ->
           [ st EXCEPT !.on = TRUE,
                       !.ord = Snaps[e.o].order,
                       !.active = Snaps[e.o].active,
                       !.waiting = Rng(Snaps[e.o].waiting),
                       !.bt = {}, !.won = FALSE,
                       !.stack = { [o |-> s.o, p |-> s.p, h |-> "?"] : s \in Rng(Snaps[e.o].stack) } ]
      [] e.k = "TurnBegin" -> [ st EXCEPT !.active = e.p ]
      [] e.k = "Trig" -> [ st EXCEPT !.waiting = st.waiting \cup { [o |-> e.o, p |-> e.p] } ]
      [] e.k = "TrigDrop" -> [ st EXCEPT !.waiting = { w \in st.waiting : w.o # e.o },
                                         !.bt = { w \in st.bt : w.o # e.o } ]
      [] e.k = "Put" ->
           IF e.x = "triggered"
           THEN [ st EXCEPT !.waiting = { w \in st.waiting : w.o # e.o },
                            !.bt = { w \in Cur : w.o # e.o },
                            !.stack = st.stack \cup { [o |-> e.o, p |-> e.p, h |-> e.x] } ]
           ELSE [ st EXCEPT !.stack = st.stack \cup { [o |-> e.o, p |-> e.p, h |-> e.x] } ]
      [] e.k = "Grant" -> st
      [] e.k = "Gone" -> [ st EXCEPT !.stack = { s \in st.stack : s.o # e.o } ]
      [] e.k = "Resolved" -> [ st EXCEPT !.stack = { s \in st.stack : s.o # e.o } ]
      [] e.k = "Leaves" -> [ st EXCEPT !.ord = SelectSeq(st.ord, LAMBDA s : s # e.p),
                                       !.won = (Len(st.ord) >= 2 /\ Len(SelectSeq(st.ord, LAMBDA s : s # e.p)) = 1) ]
      [] e.k = "Over" -> [ st EXCEPT !.over = TRUE ]

\* @rule 603.3: a waiting ability is not yet on the stack, and each waits once.
I_603_3 == WObjs \cap SObjs = {} /\ Cardinality(st.waiting) = Cardinality(WObjs)

\* @rule 603.3b: the batch being put is made of abilities that still wait.
I_603_3b == st.bt \subseteq st.waiting

Inv == I_603_3 /\ I_603_3b
=============================================================================
