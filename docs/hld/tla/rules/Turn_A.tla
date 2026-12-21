------------------------------ MODULE Turn_A ------------------------------
EXTENDS Naturals, Sequences, FiniteSets
CONSTANTS Snaps, Sh(_)
VARIABLE st

Kinds == { "Start", "TurnBegin", "StepBegin", "StepEnd", "Attack", "Leaves", "Over" }

StepOrd == << "untap", "upkeep", "draw", "main1", "begin_combat", "attackers",
              "blockers", "first_damage", "damage", "end_combat", "main2",
              "end", "cleanup" >>
NoN == 99
Idx(s) == CHOOSE i \in 1..13 : StepOrd[i] = s

\* lastI: index of the latest step begun this turn (0: none yet or unknown)
\* tin: "no" no turn in progress, "yes" one is, "unk" a position that does not say
\* fd: a first combat damage step has ended and the second damage step is owed
\* att: whether this declare-attackers step has had its declaration ("no", "yes", "unk")
\* nat: attackers declared in the current combat, NoN (99) when none declared yet or unknown
\* turns: 0 before the first turn, else 1 (only that matters)
\* base: seat of the latest non-extra turn, 0 unknown; first2: this is the first turn of a two-seat game
Init == st = [ on |-> FALSE, over |-> FALSE, live |-> {}, active |-> 0, base |-> 0, turns |-> 0,
               tin |-> "no", step |-> "none", lastI |-> 0, first2 |-> FALSE, two |-> FALSE, att |-> "no", nat |-> NoN, fd |-> FALSE ]

NextSeat(b) ==
    IF b = 0 THEN st.live
    ELSE LET bigger == { s \in st.live : s > b }
         IN IF bigger # {} THEN { CHOOSE s \in bigger : \A t \in bigger : s <= t }
            ELSE { CHOOSE s \in st.live : \A t \in st.live : s <= t }

OrderOk(x) ==
    \/ st.lastI = 0
    \/ Idx(x) > st.lastI
    \/ (x = "cleanup" /\ st.lastI = 13)

\* a step begins only later in the turn than the latest one (no effect that adds a phase is visible in the alphabet)
Fresh(x) ==
    \/ st.lastI = 0
    \/ Idx(x) > st.lastI

\* @rule 103.1: a game is set up once, before anything else happens in it.
R_103_1(e) == IF e.k = "Start" THEN ~st.on ELSE st.on

\* @rule 104.1: once the game has ended nothing more happens in it.
R_104_1(e) == ~st.over

\* @rule 500.1: a turn's steps and phases come one at a time, in order, inside a turn; a turn begins only when no step is open.
\* @reading: skipped steps and phases (500.11) are allowed, so only forward progress is required; a step at or before the latest one may not begin again, except a repeated cleanup (514.3a): the alphabet carries no effect that adds a phase (500.8), so none is assumed. A turn that has begun runs to its cleanup step before another turn begins; a position that does not say how far its turn got constrains nothing.
R_500_1(e) ==
    /\ (e.k = "StepBegin") => (st.tin # "no" /\ st.step = "none" /\ OrderOk(e.x))
    /\ (e.k = "TurnBegin") => (st.step = "none" /\ (st.tin # "yes" \/ st.lastI = 13))

\* @rule 500.3: a step ends only if it is the one that is open.
R_500_3(e) == (e.k = "StepEnd") => st.step = e.x

\* @rule 500.7: an extra turn is added without disturbing the normal order; the next normal turn is the one that follows the latest normal turn.
\* @reading: the normal turn goes to the next seat in turn order after the latest normal turn (the alphabet has no way to say a turn was skipped); an extra turn may go to any seat still in the game; a position that does not say whose normal turn came last constrains nothing.
R_500_7(e) ==
    (e.k = "TurnBegin") =>
        /\ e.p \in st.live
        /\ (e.x = "extra" \/ e.p \in NextSeat(st.base))
        /\ (e.x = "extra" => st.turns # 0)

\* @rule 501.1: the beginning phase has its untap and upkeep steps once, in order; a step does not run again after its place in the turn has passed.
R_501_1(e) == (e.k = "StepBegin" /\ e.x \in { "untap", "upkeep" }) => Fresh(e.x)

\* @rule 505.1: a main phase does not begin again right after the one that just ran; it does not repeat after its place in the turn has passed.
R_505_1(e) == (e.k = "StepBegin" /\ e.x = "main2") => Fresh(e.x)

\* @rule 506.1: the beginning-of-combat step does not run again right after itself; only a combat phase added after a finished phase repeats it.
R_506_1(e) == (e.k = "StepBegin" /\ e.x = "begin_combat") => Fresh(e.x)

\* @rule 510.4: after a first combat damage step the phase gets a second combat damage step next, before anything else begins.
R_510_4(e) == (e.k = "StepBegin" /\ st.fd) => e.x = "damage"

\* @rule 103.8a: when a game starts with exactly two seats, the first turn of the game has no draw step.
\* @reading: a game that began with more than two seats stays a multiplayer game when seats leave (800.7, 103.8c), so the skip depends on the seat count at the start, not the seats left.
R_103_8a(e) == (e.k = "StepBegin" /\ e.x = "draw") => ~st.first2

\* @rule 508.1: attackers are declared once per declare-attackers step, by the active player, and the step does not end before the declaration.
\* @reading: a step with an active player needs the declaration (zero attackers is still one) before it ends; a position opened inside that step leaves it unknown.
R_508_1(e) ==
    /\ (e.k = "Attack") => (st.step = "attackers" /\ e.p = st.active /\ st.att # "yes")
    /\ (e.k = "StepEnd" /\ e.x = "attackers") => (st.att # "no" \/ st.active = 0)

\* @rule 508.8: with no attackers declared, the declare-blockers and combat-damage steps are skipped.
\* @reading: these steps need a declaration with at least one attacker made in this combat; a position taken inside a turn does not say, so it constrains nothing. Zero declared attackers means no creature is attacking (the case of a creature put onto the battlefield attacking afterwards is not carried by the alphabet).
R_508_8(e) ==
    (e.k = "StepBegin" /\ e.x \in { "blockers", "first_damage", "damage" }) => (st.att = "unk" \/ (st.att = "yes" /\ st.nat > 0))

\* @rule 800.4j: a turn whose active player left continues with no active player, so no one declares attackers then.
R_800_4j(e) == (e.k = "Attack") => st.active # 0

\* @rule 800.4k: a player who has left the game does not begin a turn.
R_800_4k(e) == (e.k = "TurnBegin") => e.p \in st.live

\* @rule 800.4a: a player who leaves is out of the game at once, so only a player still in the game can leave; a second departure of the same seat has no meaning.
R_800_4a(e) == (e.k = "Leaves") => e.p \in st.live

Rules == { "103.1", "104.1", "500.1", "500.3", "500.7", "103.8a", "501.1", "505.1", "506.1", "510.4", "508.1", "508.8", "800.4j", "800.4k", "800.4a" }
Ok(r, e) ==
    CASE r = "103.1" -> R_103_1(e)
      [] r = "104.1" -> R_104_1(e)
      [] r = "500.1" -> R_500_1(e)
      [] r = "500.3" -> R_500_3(e)
      [] r = "500.7" -> R_500_7(e)
      [] r = "103.8a" -> R_103_8a(e)
      [] r = "501.1" -> R_501_1(e)
      [] r = "505.1" -> R_505_1(e)
      [] r = "506.1" -> R_506_1(e)
      [] r = "510.4" -> R_510_4(e)
      [] r = "508.1" -> R_508_1(e)
      [] r = "508.8" -> R_508_8(e)
      [] r = "800.4j" -> R_800_4j(e)
      [] r = "800.4k" -> R_800_4k(e)
      [] r = "800.4a" -> R_800_4a(e)
Broken(e) == IF ~R_103_1(e) THEN { "103.1" } ELSE IF ~R_104_1(e) THEN { "104.1" }
             ELSE { r \in Rules : ~Ok(r, e) }

Apply(e) ==
    CASE e.k = "Start" ->
           LET sn == Snaps[e.o]
           IN [ st EXCEPT !.on = TRUE,
                !.live = { sn.order[i] : i \in 1..Len(sn.order) },
                !.active = sn.active, !.turns = IF sn.turn = 0 THEN 0 ELSE 1, !.step = sn.step,
                !.tin = IF sn.step # "none" THEN "yes" ELSE IF sn.turn = 0 THEN "no" ELSE "unk",
                !.lastI = IF sn.step # "none" THEN Idx(sn.step) ELSE 0,
                !.att = IF sn.turn = 0 THEN "no" ELSE "unk", !.fd = FALSE,
                !.two = (sn.turn = 0 /\ Len(sn.order) = 2) ]
      [] e.k = "TurnBegin" ->
           [ st EXCEPT !.turns = 1, !.active = e.p,
             !.base = IF e.x = "extra" THEN st.base ELSE e.p,
             !.tin = "yes", !.step = "none", !.lastI = 0, !.att = "no", !.nat = NoN, !.fd = FALSE,
             !.first2 = (st.turns = 0 /\ st.two) ]
      [] e.k = "StepBegin" ->
           [ st EXCEPT !.step = e.x, !.lastI = Idx(e.x), !.tin = "yes", !.fd = FALSE,
             !.att = IF e.x \in { "attackers", "begin_combat" } THEN "no" ELSE st.att,
             !.nat = IF e.x \in { "attackers", "begin_combat" } THEN NoN ELSE st.nat ]
      [] e.k = "StepEnd" -> [ st EXCEPT !.step = "none", !.fd = (e.x = "first_damage") ]
      [] e.k = "Attack" -> [ st EXCEPT !.att = "yes", !.nat = e.o ]
      [] e.k = "Leaves" ->
           [ st EXCEPT !.live = st.live \ { e.p },
             !.active = IF st.active = e.p THEN 0 ELSE st.active ]
      [] e.k = "Over" -> [ st EXCEPT !.over = TRUE ]

\* @rule 104.1: a game that is on can have ended, never the reverse.
I_104_1 == st.over => st.on

\* @rule 500.1: a step is open only inside a turn.
I_500_1 == st.step # "none" => st.tin # "no"

\* @rule 800.4j: the active player, when there is one, is still in the game.
I_800_4j == st.active # 0 => st.active \in st.live

\* @rule 508.8: no blockers or damage step is open when no attackers were declared.
I_508_8 == st.nat = 0 => st.step \notin { "blockers", "first_damage", "damage" }

\* @rule 103.8a: no draw step is open in a first turn that skips it.
I_103_8a == st.first2 => st.step # "draw"

Inv == I_104_1 /\ I_500_1 /\ I_800_4j /\ I_508_8 /\ I_103_8a
=============================================================================
