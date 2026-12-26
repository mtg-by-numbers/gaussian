------------------------------ MODULE Stack_B ------------------------------
EXTENDS Naturals, Sequences, FiniteSets
CONSTANTS Snaps, Sh(_)
VARIABLE st

Kinds == { "Start", "TurnBegin", "StepBegin", "StepEnd", "Grant", "Pass", "Put", "Done", "Undo",
           "Resolved", "Gone", "Act", "Trig", "TrigDrop", "Leaves", "Over" }

NoCast == [ o |-> 0, p |-> 0, res |-> FALSE, pb |-> { }, ub |-> FALSE ]

(* State: on/over   the game has started / ended
          ord       the snapshot's seats in turn order (never shrinks); live: the seats still in the game
          active, step, gr   the active seat, the open step, whether a player was granted priority in it
          holder    the seat holding priority, 0 none
          stack     bottom first, records [o, p];  waiting: triggered, not yet on the stack, [o, p]
          passed    seats that passed in succession since the last action
          window    every live seat has passed: the top object resolves or the step ends (no priority)
          rs, rsP   the object that resolves in that window and its controller (0: none)
          exp       the seat that must be granted priority next, 0 = no constraint
          cast      the cast/activation begun and not finished (o = 0: none); res: begun during a resolution
          unk       the list began mid-game: earlier passes in the open step are unknown
          mid       the open resolution already began carrying out its instructions (a spell cast or an effect applied)
          ghost     objects of a player who left, already gone from the stack, whose `Gone left` may still be reported
          dead      every object removed because its controller left (never shrinks): it cannot come back as a spell or trigger
          cast.pb/ub  the pass state before the cast began, restored if it is undone *)
Init == st = [ on |-> FALSE, over |-> FALSE, ord |-> << >>, live |-> {}, active |-> 0, step |-> "none",
               gr |-> FALSE, holder |-> 0, stack |-> << >>, waiting |-> {}, passed |-> {},
               window |-> FALSE, rs |-> 0, rsP |-> 0, exp |-> 0, cast |-> NoCast, unk |-> FALSE, mid |-> FALSE, ghost |-> { }, dead |-> { } ]

\* ---------------------------------------------------------------- helpers
Rg(s) == { s[i] : i \in 1..Len(s) }
StackIds == { st.stack[i].o : i \in 1..Len(st.stack) }
WaitIds == { w.o : w \in st.waiting }
Resolving == st.window /\ st.rs # 0
Top == st.stack[Len(st.stack)]
HasCast == st.cast.o # 0

\* the next seat after s in turn order that is in L (0 if none); s need not be in L
NextIn(L, s) ==
    IF s \notin Rg(st.ord) THEN 0
    ELSE LET n == Len(st.ord)
             i == CHOOSE k \in 1..n : st.ord[k] = s
             cand == { j \in 1..n : st.ord[((i - 1 + j) % n) + 1] \in L }
         IN IF cand = {} THEN 0
            ELSE st.ord[((i - 1 + (CHOOSE j \in cand : \A k \in cand : j <= k)) % n) + 1]

\* who receives priority when a player would receive it first: the active player, else the next one
ActiveOrNext(L) == IF st.active \in L THEN st.active ELSE NextIn(L, st.active)

PrioStep == ~(st.step = "untap" \/ (st.step = "cleanup" /\ ~st.gr))

\* ---------------------------------------------------------------- rules
\* @rule 103.1: a game is set up once, before anything else happens in it.
R_103_1(e) == IF e.k = "Start" THEN ~st.on ELSE st.on

\* @rule 104.1: once the game has ended nothing more happens in it.
R_104_1(e) == ~st.over

\* @rule 117.3d: only the player who holds priority passes, and not in the middle of a cast.
R_117_3d(e) == (e.k = "Pass") => (st.holder # 0 /\ st.holder = e.p /\ ~HasCast)

\* @rule 117.3: priority is received by a player in the game, only while nobody holds it, and by the seat the rules name next.
\* @reading: the expected seat (active player after a step begins or a resolution, the next player after a pass, the same player after an action, 117.3a-d) is one check here; no constraint when the list began mid-game and it is unknown.
R_117_3(e) == (e.k = "Grant") =>
    (e.p \in st.live /\ st.holder = 0 /\ ~HasCast /\ (st.exp = 0 \/ e.p = st.exp))

\* @rule 117.3a: a Grant needs an open step that is not the untap step.
\* @reading: the cleanup step may grant priority (it usually does not), so a grant there is allowed.
\* @reading: with no active player at all (no turn has begun) nobody is entitled to the first grant of a step; later grants in the step are not affected.
R_117_3a(e) == (e.k = "Grant") => (~(st.step \in { "none", "untap" }) /\ (st.active # 0 \/ st.gr))

\* @rule 117.4: once every player passed in succession nobody receives priority until the top object resolves or the step ends.
R_117_4(e) ==
    /\ (e.k = "Grant") => (~st.window \/ st.unk)
    /\ (e.k = "Resolved") => st.window

\* @rule 117.5: abilities that have triggered and wait are put on the stack before a player receives priority.
R_117_5(e) == (e.k = "Grant") => st.waiting = {}

\* @rule 117.1a: a spell is cast by a player in the game who holds priority (or, 608.2g, during a resolution), one cast at a time.
R_117_1a(e) == (e.k = "Put" /\ e.x = "spell") =>
    (e.p \in st.live /\ ~HasCast /\ (st.holder = e.p \/ Resolving))

\* @rule 117.1b: an activated ability is activated by a player in the game who holds priority, one at a time.
R_117_1b(e) == (e.k = "Put" /\ e.x = "activated") =>
    (e.p \in st.live /\ ~HasCast /\ st.holder = e.p /\ e.p # 0)

\* @rule 117.1c: a special action is taken by a player who holds priority (not in the middle of a cast).
R_117_1c(e) == (e.k = "Act" /\ e.x = "special") =>
    (e.p \in st.live /\ ~HasCast /\ st.holder = e.p /\ e.p # 0)

\* @rule 117.1d: a mana ability is activated by a player in the game.
\* @reading: besides holding priority, a payment is asked for while the player is casting (the caster) or while an object resolves (any player); an empty-stack window where the step is about to end is neither.
R_117_1d(e) == (e.k = "Act" /\ e.x = "mana") =>
    (e.p \in st.live /\ (st.holder = e.p \/ (HasCast /\ st.cast.p = e.p) \/ Resolving))

\* @rule 608.2g: a spell cast during a resolution is cast by the controller of the resolving object.
\* @reading: when the controller is unknown (0) any player may.
R_608_2g(e) ==
    /\ (e.k = "Put" /\ e.x = "spell" /\ Resolving) => (st.rsP = 0 \/ e.p = st.rsP)
    /\ (e.k = "Resolved") => ~HasCast

\* @rule 707.10: a copy is put on the stack by an effect, that is during a resolution, under a player in the game.
R_707_10(e) == (e.k = "Put" /\ e.x = "copy") => (Resolving /\ e.p \in st.live /\ ~HasCast)

\* @rule 603.3: a waiting trigger is put on the stack, under its controller, before the next Grant.
R_603_3(e) == (e.k = "Put" /\ e.x = "triggered") =>
    ( [o |-> e.o, p |-> e.p] \in st.waiting /\ e.p \in st.live /\ st.holder = 0 /\ ~st.window /\ ~HasCast
      /\ ~(st.step \in { "none", "untap" }) )

\* @rule 405.2: each object is on the stack once, goes on top, and only an object on the stack can leave it.
\* @reading: a spell or ability whose cast is unfinished cannot be countered or moved; only its controller leaving removes it.
R_405_2(e) ==
    /\ (e.k = "Put") => (e.o \notin StackIds /\ (e.x # "triggered" => e.o \notin WaitIds))
    /\ (e.k = "Gone") => ((e.o \in StackIds \/ (e.x = "left" /\ e.o \in st.ghost))
                         /\ (e.o = st.cast.o => e.x = "left"))

\* @rule 601.2i: only the player who is casting finishes that cast.
R_601_2i(e) == (e.k = "Done") => (HasCast /\ st.cast.o = e.o /\ st.cast.p = e.p /\ e.p \in st.live)

\* @rule 733.1: only an unfinished cast or activation is taken back, by the player making it.
\* @reading: a cast that was finished (Done) is not undone here; the alphabet's Undo is for unfinished ones.
R_733_1(e) == (e.k = "Undo") => (HasCast /\ st.cast.o = e.o /\ st.cast.p = e.p /\ e.p \in st.live)

\* @rule 608.1: the object that resolves is the one on top when all passed (the one the window opened on).
R_608_1(e) == (e.k = "Resolved") => (st.rs # 0 /\ e.o = st.rs)

\* @rule 405.6a: only effects of resolving spells and abilities counter objects or move them off the stack.
R_405_6a(e) == (e.k = "Gone" /\ e.x \in { "countered", "moved" }) => st.window

\* @rule 608.2a: an ability is removed for its intervening condition only as it begins to resolve (before any of its instructions), and only if it has one.
R_608_2a(e) == (e.k = "Gone" /\ e.x = "if") =>
    (st.window /\ ~st.mid /\ e.o = st.rs /\ e.o \in StackIds /\ Sh(e.o).iif)

\* @rule 608.2b: an object is removed for having no legal target only as it begins to resolve (before any of its instructions), and only if it has targets.
R_608_2b(e) == (e.k = "Gone" /\ e.x = "fizzled") =>
    (st.window /\ ~st.mid /\ e.o = st.rs /\ e.o \in StackIds /\ Sh(e.o).tg)

\* @rule 800.4a: a player leaves only once; their objects on the stack cease to exist as soon as they leave (Apply), so the later `Gone left` only reports one of those.
\* @reading: the leaver's stack objects are removed by `Leaves` itself and play goes on at once; a `Gone left` is optional, only for such an object, once.
\* @reading: object numbers are never reused, so an object that ceased to exist with its leaving controller cannot later be put on the stack or trigger again.
R_800_4a(e) ==
    /\ (e.k = "Leaves") => e.p \in st.live
    /\ (e.k = "Gone" /\ e.x = "left") => e.o \in st.ghost
    /\ (e.k \in { "Put", "Trig" }) => e.o \notin st.dead

\* @rule 500.2: a step with priority ends only on the open step, when the stack is empty and all passed in succession with it empty (an emptied stack alone does not end it); a new one begins only between steps.
R_500_2(e) ==
    /\ (e.k \in { "StepBegin", "TurnBegin" }) => st.step = "none"
    /\ (e.k = "StepEnd") => (e.x = st.step /\ ~HasCast /\ (PrioStep => (st.window /\ st.rs = 0 /\ st.stack = << >>)))

\* @rule 514.3a: a cleanup step in which an ability waits to be put on the stack does not end: the ability goes on the stack and the active player gets priority.
R_514_3a(e) == (e.k = "StepEnd" /\ e.x = "cleanup") => st.waiting = {}

\* @rule 701.6a: countering removes another object from the stack; the countering effect comes from the resolving object, which is never its own target (115.5).
R_701_6a(e) == (e.k = "Gone" /\ e.x = "countered") => e.o # st.rs

\* @rule 500.3: a step in which no player receives priority ends with nobody holding priority.
R_500_3(e) == (e.k = "StepEnd" /\ ~PrioStep) => st.holder = 0

\* @rule 603.2: an ability triggers as a new object that waits, not on the stack and not already waiting.
R_603_2(e) == (e.k = "Trig") => (e.o \notin WaitIds /\ e.o \notin StackIds)

\* @rule 603.3d: only a waiting ability is dropped.
R_603_3d(e) == (e.k = "TrigDrop") => e.o \in WaitIds

Rules == { "103.1", "104.1", "117.3d", "117.3", "117.3a", "117.4", "117.5", "117.1a", "117.1b", "117.1c",
           "117.1d", "608.2g", "707.10", "603.3", "405.2", "601.2i", "733.1", "608.1", "405.6a", "608.2a",
           "608.2b", "800.4a", "500.2", "500.3", "603.2", "603.3d", "514.3a", "701.6a" }

Ok(r, e) ==
    CASE r = "103.1" -> R_103_1(e) [] r = "104.1" -> R_104_1(e) [] r = "117.3d" -> R_117_3d(e)
      [] r = "117.3" -> R_117_3(e) [] r = "117.3a" -> R_117_3a(e) [] r = "117.4" -> R_117_4(e)
      [] r = "117.5" -> R_117_5(e) [] r = "117.1a" -> R_117_1a(e) [] r = "117.1b" -> R_117_1b(e)
      [] r = "117.1c" -> R_117_1c(e) [] r = "117.1d" -> R_117_1d(e) [] r = "608.2g" -> R_608_2g(e)
      [] r = "707.10" -> R_707_10(e) [] r = "603.3" -> R_603_3(e) [] r = "405.2" -> R_405_2(e)
      [] r = "601.2i" -> R_601_2i(e) [] r = "733.1" -> R_733_1(e) [] r = "608.1" -> R_608_1(e)
      [] r = "405.6a" -> R_405_6a(e) [] r = "608.2a" -> R_608_2a(e) [] r = "608.2b" -> R_608_2b(e)
      [] r = "800.4a" -> R_800_4a(e) [] r = "500.2" -> R_500_2(e) [] r = "500.3" -> R_500_3(e)
      [] r = "603.2" -> R_603_2(e) [] r = "603.3d" -> R_603_3d(e)
      [] r = "514.3a" -> R_514_3a(e) [] r = "701.6a" -> R_701_6a(e)

Broken(e) ==
    IF ~R_103_1(e) THEN { "103.1" }
    ELSE IF ~R_104_1(e) THEN { "104.1" }
    ELSE { r \in Rules : ~Ok(r, e) }

\* ---------------------------------------------------------------- next state
Window(passedNew, L) == (L \subseteq passedNew) \/ st.unk

Apply(e) ==
    LET s0 == [ st EXCEPT !.passed = { }, !.unk = FALSE ]
        live1 == st.live \ { e.p }
        sn == Snaps[e.o]
        unk0 == (sn.turn > 0 \/ Len(sn.stack) > 0 \/ sn.prio # 0 \/ Len(sn.waiting) > 0)
        win0 == unk0 /\ sn.prio = 0 /\ ~(sn.step \in { "none", "untap" })
        stk0 == [ i \in 1..Len(sn.stack) |-> [ o |-> sn.stack[i].o, p |-> sn.stack[i].p ] ]
        passed1 == st.passed \cup { e.p }
        win1 == Window(passed1, st.live)
        leftHolder == (st.holder = e.p /\ e.p # 0)
        stkL == SelectSeq(st.stack, LAMBDA x : x.p # e.p)
        rsDead == st.window /\ st.rs # 0 /\ \E i \in 1..Len(st.stack) : st.stack[i].o = st.rs /\ st.stack[i].p = e.p
        ended == st.window /\ e.o = st.rs /\ e.x \in { "fizzled", "if", "left" }
    IN
    CASE e.k = "Start" ->
           [ st EXCEPT !.on = TRUE, !.ord = sn.order, !.live = Rg(sn.order), !.active = sn.active,
                       !.step = sn.step, !.gr = (sn.prio # 0), !.holder = sn.prio, !.stack = stk0,
                       !.waiting = { [ o |-> sn.waiting[i].o, p |-> sn.waiting[i].p ] : i \in 1..Len(sn.waiting) },
                       !.window = win0, !.unk = unk0, !.mid = FALSE, !.ghost = { }, !.dead = { },
                       !.rs = IF win0 /\ Len(stk0) > 0 THEN stk0[Len(stk0)].o ELSE 0,
                       !.rsP = IF win0 /\ Len(stk0) > 0 THEN stk0[Len(stk0)].p ELSE 0 ]
      [] e.k = "TurnBegin" ->
           [ s0 EXCEPT !.active = e.p, !.window = FALSE, !.mid = FALSE, !.rs = 0, !.rsP = 0, !.exp = 0, !.gr = FALSE ]
      [] e.k = "StepBegin" ->
           [ s0 EXCEPT !.step = e.x, !.gr = FALSE, !.window = FALSE, !.mid = FALSE, !.rs = 0, !.rsP = 0,
                       !.exp = ActiveOrNext(st.live) ]
      [] e.k = "StepEnd" ->
           [ s0 EXCEPT !.step = "none", !.gr = FALSE, !.window = FALSE, !.mid = FALSE, !.rs = 0, !.rsP = 0, !.exp = 0,
                       !.holder = 0 ]
      [] e.k = "Grant" ->
           [ st EXCEPT !.holder = e.p, !.gr = TRUE, !.window = FALSE, !.mid = FALSE, !.rs = 0, !.rsP = 0, !.exp = 0 ]
      [] e.k = "Pass" ->
           [ st EXCEPT !.passed = passed1, !.holder = 0, !.window = win1, !.mid = FALSE,
                       !.rs = IF win1 /\ Len(st.stack) > 0 THEN Top.o ELSE 0,
                       !.rsP = IF win1 /\ Len(st.stack) > 0 THEN Top.p ELSE 0,
                       !.exp = IF (st.live \subseteq passed1) THEN 0 ELSE NextIn(st.live, e.p) ]
      [] e.k = "Put" ->
           IF e.x = "copy" \/ (e.x = "spell" /\ st.window)
           THEN [ st EXCEPT !.stack = Append(st.stack, [ o |-> e.o, p |-> e.p ]), !.mid = TRUE,
                            !.ghost = st.ghost \ { e.o },
                            !.cast = IF e.x = "spell"
                                     THEN [ o |-> e.o, p |-> e.p, res |-> TRUE, pb |-> st.passed, ub |-> st.unk ]
                                     ELSE st.cast ]
           ELSE IF e.x = "triggered"
           THEN [ st EXCEPT !.stack = Append(st.stack, [ o |-> e.o, p |-> e.p ]),
                            !.ghost = st.ghost \ { e.o },
                            !.waiting = { w \in st.waiting : w.o # e.o } ]
           ELSE [ s0 EXCEPT !.stack = Append(st.stack, [ o |-> e.o, p |-> e.p ]),
                            !.ghost = st.ghost \ { e.o },
                            !.waiting = { w \in st.waiting : w.o # e.o },
                            !.cast = IF e.x \in { "spell", "activated" }
                                     THEN [ o |-> e.o, p |-> e.p, res |-> FALSE, pb |-> st.passed, ub |-> st.unk ]
                                     ELSE st.cast ]
      [] e.k = "Done" ->
           IF st.cast.res THEN [ st EXCEPT !.cast = NoCast ]
           ELSE [ s0 EXCEPT !.cast = NoCast, !.holder = 0, !.exp = e.p ]
      [] e.k = "Undo" ->
           [ st EXCEPT !.cast = NoCast, !.stack = SelectSeq(st.stack, LAMBDA x : x.o # e.o),
                       !.passed = IF st.cast.res THEN st.passed ELSE st.cast.pb,
                       !.unk = IF st.cast.res THEN st.unk ELSE st.cast.ub ]
      [] e.k = "Resolved" ->
           [ s0 EXCEPT !.stack = SelectSeq(st.stack, LAMBDA x : x.o # e.o), !.window = FALSE, !.mid = FALSE, !.rs = 0,
                       !.rsP = 0, !.holder = 0, !.exp = ActiveOrNext(st.live) ]
      [] e.k = "Gone" ->
           IF e.x = "left" THEN [ st EXCEPT !.ghost = st.ghost \ { e.o } ]
           ELSE IF ended
           THEN [ s0 EXCEPT !.stack = SelectSeq(st.stack, LAMBDA x : x.o # e.o),
                            !.cast = IF st.cast.o = e.o THEN NoCast ELSE st.cast,
                            !.window = FALSE, !.rs = 0, !.rsP = 0, !.holder = 0, !.exp = ActiveOrNext(st.live),
                            !.mid = FALSE ]
           ELSE [ st EXCEPT !.stack = SelectSeq(st.stack, LAMBDA x : x.o # e.o), !.mid = st.mid \/ st.window,
                            !.cast = IF st.cast.o = e.o THEN NoCast ELSE st.cast ]
      [] e.k = "Act" ->
           IF e.x = "special" \/ (~HasCast /\ st.holder = e.p /\ e.p # 0)
           THEN [ s0 EXCEPT !.holder = 0, !.exp = e.p ]
           ELSE st
      [] e.k = "Trig" -> [ st EXCEPT !.waiting = st.waiting \cup { [ o |-> e.o, p |-> e.p ] } ]
      [] e.k = "TrigDrop" -> [ st EXCEPT !.waiting = { w \in st.waiting : w.o # e.o } ]
      [] e.k = "Leaves" ->
           [ st EXCEPT !.live = live1, !.stack = stkL,
                       !.ghost = st.ghost \cup { st.stack[i].o : i \in { j \in 1..Len(st.stack) : st.stack[j].p = e.p } },
                       !.dead = st.dead \cup { st.stack[i].o : i \in { j \in 1..Len(st.stack) : st.stack[j].p = e.p } },
                       !.cast = IF st.cast.p = e.p THEN NoCast ELSE st.cast,
                       !.rs = IF rsDead THEN (IF Len(stkL) > 0 THEN stkL[Len(stkL)].o ELSE 0) ELSE st.rs,
                       !.rsP = IF rsDead THEN (IF Len(stkL) > 0 THEN stkL[Len(stkL)].p ELSE 0) ELSE st.rsP,
                       !.mid = IF rsDead THEN FALSE ELSE st.mid,
                       !.holder = IF leftHolder THEN 0 ELSE st.holder,
                       !.exp = IF leftHolder \/ st.exp = e.p THEN NextIn(live1, e.p) ELSE st.exp ]
      [] e.k = "Over" -> [ st EXCEPT !.over = TRUE ]

\* ---------------------------------------------------------------- invariants
\* @rule 117.3: whoever holds priority is a player still in the game.
I_117_3 == st.holder # 0 => st.holder \in st.live

\* @rule 405.2: an object is on the stack at most once.
I_405_2 == Len(st.stack) = Cardinality(StackIds)

\* @rule 117.2e: nobody has priority while an object resolves.
I_117_2e == st.window => st.holder = 0

\* @rule 603.3: a waiting ability is not also on the stack.
I_603_3 == (StackIds \cap WaitIds) = {}

\* @rule 500.2: no player holds priority when no step is open or in the untap step.
I_500_2 == (st.step \in { "none", "untap" }) => st.holder = 0

\* @rule 601.2i: an unfinished cast is an object on the stack.
I_601_2i == HasCast => st.cast.o \in StackIds

\* @rule 405.4: every object on the stack has a controller who is a player of the game.
I_405_4 == \A i \in 1..Len(st.stack) : st.stack[i].p \in Rg(st.ord)

\* @rule 800.4a: no object on the stack is controlled by a player who left the game.
I_800_4a == (\A i \in 1..Len(st.stack) : st.stack[i].p \in st.live) /\ (st.ghost \cap StackIds = { })

Inv == I_800_4a /\ I_117_3 /\ I_405_2 /\ I_117_2e /\ I_603_3 /\ I_500_2 /\ I_601_2i /\ I_405_4
=============================================================================
