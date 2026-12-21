------------------------------ MODULE Turn_B ------------------------------
EXTENDS Naturals, Sequences, FiniteSets, Alphabet
CONSTANTS Snaps, Sh(_)
VARIABLE st

Kinds == { "Start", "TurnBegin", "StepBegin", "StepEnd", "Attack", "Leaves", "Over" }

\* State: on/over: game started / ended. ord: seats in turn order at Start (fixed);
\* live: seats still in the game. active: seat whose turn it is (0: none / left).
\* base: seat of the last normal turn seen in this list (0: unknown). inTurn: a turn is under way.
\* step: open step ("none" if none). last: index in StepSeq of the last step that ended this turn
\* (0: none yet). unk: the position of the turn is unknown (list began between steps).
\* decl: attackers declared this attackers step: "n" no, "y" yes, "?" unknown. atk: how many.
\* fresh: no turn has begun in the game yet. t1: the current turn is the game's first.
\* two: the game began (turn 0) with exactly two players.
Init == st = [ on |-> FALSE, over |-> FALSE, ord |-> <<>>, live |-> {}, active |-> 0, base |-> 0,
               inTurn |-> FALSE, step |-> "none", last |-> 0, unk |-> FALSE, decl |-> "n",
               atk |-> 0, fresh |-> FALSE, t1 |-> FALSE, two |-> FALSE ]

StepIdx(s) == CHOOSE i \in 1..13 : StepSeq[i] = s
Fwd(s) == StepIdx(s) > st.last \/ (s = "cleanup" /\ st.last = 13)

\* The seat that normally takes the turn after seat b: next in order that is still in the game.
OIdx(b) == CHOOSE i \in 1..Len(st.ord) : st.ord[i] = b
Seat(b, k) == st.ord[((OIdx(b) - 1 + k) % Len(st.ord)) + 1]
Cand(b) == { k \in 1..Len(st.ord) : Seat(b, k) \in st.live }
Exp(b) == IF b = 0 \/ b \notin Range(st.ord) \/ Cand(b) = {} THEN 0
          ELSE Seat(b, CHOOSE m \in Cand(b) : \A y \in Cand(b) : m <= y)

\* @rule 103.1: the game's first event is its start, and it happens once.
R_103_1(e) == IF e.k = "Start" THEN ~st.on ELSE st.on

\* @rule 104.1: once the game is over, nothing further happens in it.
R_104_1(e) == ~st.over

\* @rule 500.1: a step begins only when no step is open, inside a turn; a step ends only if it is the open
\* one; a new turn begins only with no step open and the previous turn finished (cleanup done).
\* @reading: a turn that has begun must run to its cleanup before the next TurnBegin; an unknown position (list began between steps) imposes nothing.
R_500_1(e) ==
    /\ (e.k = "StepBegin") => (st.inTurn /\ st.step = "none")
    /\ (e.k = "StepEnd")   => st.step = e.x
    /\ (e.k = "TurnBegin") => (st.step = "none" /\ (~st.inTurn \/ st.unk \/ st.last = 13))

\* @rule 501.1: untap, upkeep, draw happen in that order.
\* @reading: a step may be skipped (500.11), so the next one need only be later in order, never earlier or repeated.
R_501_1(e) == (e.k = "StepBegin" /\ e.x \in {"untap", "upkeep", "draw"}) => Fwd(e.x)

\* @rule 505.1: the first main phase comes before combat, the second after it; each at most once per turn.
R_505_1(e) == (e.k = "StepBegin" /\ e.x \in {"main1", "main2"}) => Fwd(e.x)

\* @rule 506.1: combat steps proceed in order.
R_506_1(e) == (e.k = "StepBegin" /\ e.x \in {"begin_combat", "attackers", "blockers", "first_damage", "damage", "end_combat"}) => Fwd(e.x)

\* @rule 512.1: the ending phase is end then cleanup.
\* @reading: after a cleanup step another cleanup step may begin (514.3a), the one allowed repeat; the alphabet cannot show why.
R_512_1(e) == (e.k = "StepBegin" /\ e.x \in {"end", "cleanup"}) => Fwd(e.x)

\* @rule 510.4: once a first-strike damage step has ended, the very next step is the second damage step.
R_510_4(e) == (e.k = "StepBegin" /\ st.last = StepIdx("first_damage")) => e.x = "damage"

\* @rule 508.1: attackers are declared once, by the active player, in the attackers step; the step does not end before it (unless nobody is active).
R_508_1(e) ==
    /\ (e.k = "Attack") => (st.step = "attackers" /\ st.active # 0 /\ e.p = st.active /\ st.decl # "y")
    /\ (e.k = "StepEnd" /\ e.x = "attackers") => (st.decl # "n" \/ st.active = 0)

\* @rule 508.8: with no attackers declared, blockers and combat damage steps do not happen.
\* @reading: Attack's count covers every attacking creature, also ones put onto the battlefield attacking; 0 means none.
R_508_8(e) == (e.k = "StepBegin" /\ e.x \in {"blockers", "first_damage", "damage"}) => (st.atk > 0 \/ st.decl = "?")

\* @rule 101.4: normal turns pass in turn order.
\* @reading: a normal turn goes to the next seat in the Start order that is still in the game; the first turn seen after an unknown position is free.
R_101_4(e) == (e.k = "TurnBegin" /\ e.x = "" /\ st.base # 0) => e.p = Exp(st.base)

\* @rule 500.7: an extra turn is added after a turn, so one cannot be the game's first turn.
R_500_7(e) == (e.k = "TurnBegin" /\ e.x = "extra") => ~st.fresh

\* @rule 800.4k: a seat that has left the game does not begin a turn.
R_800_4k(e) == (e.k = "TurnBegin") => e.p \in st.live

\* @rule 800.4j: when the active player has left, the turn still runs to its completion before another begins.
R_800_4j(e) == (e.k = "TurnBegin" /\ st.active = 0 /\ st.inTurn /\ ~st.unk) => (st.last = 13 /\ st.step = "none")

\* @rule 103.8a: in a two-player game the starting player's first turn has no draw step.
R_103_8a(e) == (e.k = "StepBegin" /\ e.x = "draw") => ~(st.t1 /\ st.two)

\* @rule 800.4a: leaving the game is something a player in the game does; a seat that has already left cannot leave again, whatever the label.
\* @reading: the rule speaks of the moment a player leaves; a seat no longer in the game is not a player who can leave, so a second Leaves for it is refused.
R_800_4a(e) == (e.k = "Leaves") => e.p \in st.live

Rules == { "103.1", "104.1", "500.1", "501.1", "505.1", "506.1", "512.1", "510.4", "508.1", "508.8",
           "101.4", "500.7", "800.4k", "800.4j", "103.8a", "800.4a" }

Ok(r, e) ==
    CASE r = "103.1" -> R_103_1(e) [] r = "104.1" -> R_104_1(e) [] r = "500.1" -> R_500_1(e)
      [] r = "501.1" -> R_501_1(e) [] r = "505.1" -> R_505_1(e) [] r = "506.1" -> R_506_1(e)
      [] r = "512.1" -> R_512_1(e) [] r = "510.4" -> R_510_4(e) [] r = "508.1" -> R_508_1(e)
      [] r = "508.8" -> R_508_8(e) [] r = "101.4" -> R_101_4(e) [] r = "500.7" -> R_500_7(e)
      [] r = "800.4k" -> R_800_4k(e) [] r = "800.4j" -> R_800_4j(e) [] r = "103.8a" -> R_103_8a(e)
      [] r = "800.4a" -> R_800_4a(e)

Broken(e) == IF ~R_103_1(e) THEN { "103.1" } ELSE { r \in Rules : ~Ok(r, e) }

Apply(e) ==
    CASE e.k = "Start" ->
          LET sn == Snaps[e.o] IN
          [ st EXCEPT !.on = TRUE, !.ord = sn.order,
            !.live = Range(sn.order), !.active = sn.active, !.base = 0,
            !.inTurn = sn.turn > 0 \/ sn.step # "none",
            !.step = sn.step,
            !.last = IF sn.step = "none" THEN 0 ELSE StepIdx(sn.step) - 1,
            !.unk = sn.turn > 0 /\ sn.step = "none",
            !.decl = IF sn.turn > 0 /\ sn.step \in {"none", "attackers", "blockers", "first_damage", "damage", "end_combat"}
                     THEN "?" ELSE "n",
            !.atk = 0, !.fresh = sn.turn = 0,
            !.t1 = FALSE, !.two = sn.turn = 0 /\ Cardinality(Range(sn.order)) = 2 ]
      [] e.k = "TurnBegin" ->
          [ st EXCEPT !.active = e.p, !.base = IF e.x = "" THEN e.p ELSE st.base,
            !.inTurn = TRUE, !.step = "none", !.last = 0, !.unk = FALSE, !.decl = "n", !.atk = 0,
            !.t1 = st.fresh, !.fresh = FALSE ]
      [] e.k = "StepBegin" ->
          [ st EXCEPT !.step = e.x, !.decl = IF e.x = "attackers" THEN "n" ELSE st.decl,
                      !.atk = IF e.x = "attackers" THEN 0 ELSE st.atk ]
      [] e.k = "StepEnd" -> [ st EXCEPT !.step = "none", !.last = StepIdx(e.x) ]
      [] e.k = "Attack" -> [ st EXCEPT !.decl = "y", !.atk = e.o ]
      [] e.k = "Leaves" ->
          [ st EXCEPT !.live = st.live \ {e.p}, !.active = IF st.active = e.p THEN 0 ELSE st.active ]
      [] e.k = "Over" -> [ st EXCEPT !.over = TRUE ]

\* @rule 800.4j: a seat that is the active player is still in the game, or else there is no active player.
I_800_4j == st.active = 0 \/ st.active \in st.live

\* @rule 500.1: a step is open only inside a turn.
I_500_1 == st.step # "none" => st.inTurn

\* @rule 508.8: blockers and damage steps are open only if attackers were declared (or it is unknown).
I_508_8 == st.step \in {"blockers", "first_damage", "damage"} => (st.atk > 0 \/ st.decl = "?")

\* @rule 508.1: a positive attacker count means the declaration happened.
I_508_1 == st.atk > 0 => st.decl = "y"

\* @rule 103.8a: no draw step is open in a first turn of a two-player game.
I_103_8a == st.step = "draw" => ~(st.t1 /\ st.two)

\* @rule 800.4k: seats in the game are seats of the game's order.
I_800_4k == st.live \subseteq Range(st.ord)

Inv == I_800_4j /\ I_500_1 /\ I_508_8 /\ I_508_1 /\ I_103_8a /\ I_800_4k
=============================================================================
