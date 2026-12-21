------------------------------ MODULE Alphabet ------------------------------
(* The shared event alphabet of the rules modules (ALPHABET.md is its prose). *)
(* An event is one observable fact of a game, the same record shape for      *)
(* every kind: k the kind, p a seat (0: none), o an object or a number       *)
(* (0: none), x a word ("": none). Nothing here states a rule: the rules     *)
(* are in the section modules, which say which events may follow which.      *)
EXTENDS Naturals, Sequences, FiniteSets

E(k, p, o, x) == [k |-> k, p |-> p, o |-> o, x |-> x]

StepSeq == << "untap", "upkeep", "draw", "main1", "begin_combat", "attackers",
              "blockers", "first_damage", "damage", "end_combat", "main2",
              "end", "cleanup" >>
StepSet == { StepSeq[i] : i \in 1..Len(StepSeq) }

PutHows  == { "spell", "activated", "triggered", "copy" }
GoneWhys == { "countered", "moved", "fizzled", "if", "left" }
ActWhats == { "mana", "special" }

(* The events of one kind at a model's bounds: Seats and Objs are small      *)
(* sets of positive numbers, Nums the counts a number field ranges over.     *)
Bounded(k, Seats, Objs, Nums) ==
    CASE k = "Start"     -> { E(k, 0, 1, "") }
      [] k = "TurnBegin" -> { E(k, p, 0, x) : p \in Seats, x \in {"", "extra"} }
      [] k = "StepBegin" -> { E(k, 0, 0, x) : x \in StepSet }
      [] k = "StepEnd"   -> { E(k, 0, 0, x) : x \in StepSet }
      [] k = "Grant"     -> { E(k, p, 0, "") : p \in Seats }
      [] k = "Pass"      -> { E(k, p, 0, "") : p \in Seats }
      [] k = "Put"       -> { E(k, p, o, x) : p \in Seats, o \in Objs, x \in PutHows }
      [] k = "Done"      -> { E(k, p, o, "") : p \in Seats, o \in Objs }
      [] k = "Undo"      -> { E(k, p, o, "") : p \in Seats, o \in Objs }
      [] k = "Resolved"  -> { E(k, 0, o, "") : o \in Objs }
      [] k = "Gone"      -> { E(k, 0, o, x) : o \in Objs, x \in GoneWhys }
      [] k = "Act"       -> { E(k, p, 0, x) : p \in Seats, x \in ActWhats }
      [] k = "Trig"      -> { E(k, p, o, "") : p \in Seats, o \in Objs }
      [] k = "TrigDrop"  -> { E(k, 0, o, "") : o \in Objs }
      [] k = "Check"     -> { E(k, 0, n, "") : n \in Nums \ {0} }
      [] k = "Life"      -> { E(k, p, n, "") : p \in Seats, n \in Nums }
      [] k = "DrawEmpty" -> { E(k, p, 0, "") : p \in Seats }
      [] k = "Poison"    -> { E(k, p, n, "") : p \in Seats, n \in Nums }
      [] k = "CmdDmg"    -> { E(k, p, n, "") : p \in Seats, n \in Nums }
      [] k = "Leaves"    -> { E(k, p, 0, x) : p \in Seats, x \in {"lose", "concede"} }
      [] k = "Over"      -> { E(k, p, 0, "") : p \in Seats \cup {0} }
      [] k = "Attack"    -> { E(k, p, n, "") : p \in Seats, n \in Nums }

EventsOf(Kinds, Seats, Objs, Nums) ==
    UNION { Bounded(k, Seats, Objs, Nums) : k \in Kinds }

Range(s) == { s[i] : i \in 1..Len(s) }
=============================================================================
