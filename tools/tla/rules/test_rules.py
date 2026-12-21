#!/usr/bin/env python3
"""Tests of the rule-module tools that need no TLC: the judge's packing and bookkeeping, the
cross-check's reading of a TLC error trace, the glue's helpers.

    python3 -m unittest tools/tla/rules/test_rules.py
"""
import json
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import glue  # noqa: E402
import judge  # noqa: E402
import tlc  # noqa: E402

START = {"order": [1, 2, 3], "active": 0, "step": "none", "turn": 0, "stack": [], "prio": 0, "passed": [],
         "waiting": [], "life": [40, 40, 40], "poison": [0, 0, 0], "cmdr": [0, 0, 0]}


class Position(unittest.TestCase):
    def test_bookkeeping_follows_the_events(self):
        events = [["TurnBegin", 1, 0, ""], ["StepBegin", 0, 0, "upkeep"], ["Trig", 2, 7, ""],
                  ["Put", 2, 7, "triggered"], ["Put", 1, 8, "spell"], ["Undo", 1, 8, ""],
                  ["Life", 3, 12, ""], ["Leaves", 1, 0, "concede"]]
        snap = judge.position(START, events)
        self.assertEqual(snap["order"], [2, 3])
        self.assertEqual(snap["active"], 0)          # the active player left
        self.assertEqual(snap["step"], "upkeep")
        self.assertEqual(snap["turn"], 1)
        self.assertEqual(snap["stack"], [{"o": 7, "p": 2}])
        self.assertEqual(snap["waiting"], [])
        self.assertEqual(snap["life"], [40, 12])
        self.assertEqual(START["order"], [1, 2, 3])  # the input is not changed


class Pack(unittest.TestCase):
    def test_sides_are_blind_and_carry_their_own_words(self):
        with tempfile.TemporaryDirectory() as tmp:
            a = os.path.join(tmp, "M_A.tla")
            with open(a, "w", encoding="utf-8") as f:
                f.write("\\* @rule 117.3: a player receives priority\n\\* only when none holds it.\nR_117_3(e) == TRUE\n")
            disputes = os.path.join(tmp, "cross.jsonl")
            with open(disputes, "w", encoding="utf-8") as f:
                f.write(json.dumps({"after": [["Start", 0, 1, ""]], "event": ["Grant", 1, 0, ""],
                                    "a_rules": ["117.3"], "b_rules": []}) + "\n")
            out = os.path.join(tmp, "j")
            args = type("A", (), {"outdir": out, "disputes": [disputes], "a": a, "b": "engine", "swap": True})
            judge.cmd_pack(args)
            with open(os.path.join(out, "disputes.jsonl"), encoding="utf-8") as f:
                row = json.loads(f.readline())
            self.assertEqual(row["x"], {"position": "allows"})
            self.assertEqual(row["y"]["rules"], ["117.3"])
            self.assertIn("only when none holds it", row["y"]["says"]["117.3"])
            self.assertIn("117.3", row["see"])       # the alphabet's defining rule of Grant
            self.assertNotIn("M_A", json.dumps(row))
            with open(out + ".key.json", encoding="utf-8") as f:
                key = json.load(f)
            self.assertEqual((key["x"], key["y"]), ("b", "a"))

    def test_tally_counts_against_the_wrong_side(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = os.path.join(tmp, "j")
            os.mkdir(out)
            with open(out + ".key.json", "w", encoding="utf-8") as f:
                json.dump({"x": "b", "y": "a", "a": "M_A.tla", "b": "M_B.tla", "disputes": []}, f)
            with open(os.path.join(out, "disputes.jsonl"), "w", encoding="utf-8") as f:
                for n in (1, 2):
                    f.write(json.dumps({"n": n, "after": [], "event": ["Pass", 1, 0, ""],
                                        "x": {"position": "refuses", "rules": ["117.3d"], "says": {}},
                                        "y": {"position": "allows"}}) + "\n")
            with open(os.path.join(out, "verdicts.jsonl"), "w", encoding="utf-8") as f:
                f.write(json.dumps({"n": 1, "verdict": "X", "rule": "117.3d", "why": "w"}) + "\n")
                f.write(json.dumps({"n": 2, "verdict": "both", "rule": "117.3d", "why": "w"}) + "\n")
            lines = []
            real = sys.stdout
            sys.stdout = type("W", (), {"write": lambda self, s: lines.append(s), "flush": lambda self: None})()
            try:
                judge.cmd_against(type("A", (), {"outdir": out, "side": "a"}))
            finally:
                sys.stdout = real
            rows = [json.loads(x) for x in "".join(lines).splitlines()]
            self.assertEqual([r["n"] for r in rows], [1])     # X is B, so the verdict is against A
            self.assertEqual(rows[0]["verdict"], "the rules refuse this event here")


TRACE = '''Error: Invariant Agree is violated.
Error: The behavior up to this point is:
State 1: <Initial predicate>
/\\ sa = [mode |-> "off"]
/\\ last = [k |-> "", p |-> 0, o |-> 0, x |-> ""]
/\\ bad = {}

State 2: <Next line 1>
/\\ sa = [mode |-> "between"]
/\\ last = [o |-> 1, x |-> "", p |-> 0, k |-> "Start"]
/\\ bad = {}

State 3: <Next line 1>
/\\ sa = [mode |-> "between"]
/\\ last = [o |-> 1, x |-> "", p |-> 0, k |-> "Start"]
/\\ bad = { <<"DISAGREE", "TurnBegin", 1, 0, "extra", {}, {"500.7"}>>,
  <<"DISAGREE", "Over", 0, 0, "", {"104.1", "104.2a"}, {}>> }
'''


class Cross(unittest.TestCase):
    def test_disputed_events_come_from_the_last_state_only(self):
        found = tlc.disagreement(TRACE)
        self.assertEqual(len(found), 2)
        self.assertEqual(found[0]["after"], [["Start", 0, 1, ""]])
        self.assertEqual(found[0]["event"], ["TurnBegin", 1, 0, "extra"])
        self.assertEqual((found[0]["a_rules"], found[0]["b_rules"]), ([], ["500.7"]))
        self.assertEqual(found[1]["a_rules"], ["104.1", "104.2a"])

    def test_no_trace_is_no_disagreement(self):
        self.assertEqual(tlc.disagreement("Model checking completed. No error has been found."), [])


class Glue(unittest.TestCase):
    def test_slot_is_the_low_sixteen_bits(self):
        self.assertEqual(glue.slot(327713), 33)

    def test_first_strike_damage_step_is_renamed(self):
        events = [["StepBegin", 0, 0, "damage", 1], ["StepEnd", 0, 0, "damage", 2],
                  ["StepBegin", 0, 0, "damage", 3], ["StepEnd", 0, 0, "damage", 4],
                  ["StepBegin", 0, 0, "end_combat", 5]]
        glue.first_damage(events)
        self.assertEqual([e[3] for e in events], ["first_damage", "first_damage", "damage", "damage", "end_combat"])

    def test_one_damage_step_keeps_its_name(self):
        events = [["StepBegin", 0, 0, "damage", 1], ["StepEnd", 0, 0, "damage", 2], ["StepBegin", 0, 0, "end_combat", 3]]
        glue.first_damage(events)
        self.assertEqual([e[3] for e in events], ["damage", "damage", "end_combat"])

    def soak(self):
        return glue.Glue({"id": "t", "harness": "soak", "seats": 4})

    def test_an_ability_ended_by_an_effect_is_not_left(self):
        # Cause Cease with every controller still in: the resolving object resolved, another one moved.
        g = self.soak()
        g.put({}, 5, 1, "activated")
        g.put({}, 6, 2, "activated")
        g.resolving = [(1, 6)]
        g.leave_stack(6, glue.CEASE, False)
        g.leave_stack(5, glue.CEASE, False)
        self.assertEqual([e[:4] for e in g.events[-2:]], [["Resolved", 0, 2, ""], ["Gone", 0, 1, "moved"]])

    def test_an_ability_of_a_player_who_left_is_left(self):
        g = self.soak()
        g.put({}, 5, 2, "activated")
        g.left = 0b10
        g.leave_stack(5, glue.CEASE, False)
        self.assertEqual(g.events[-1][:4], ["Gone", 0, 1, "left"])

    def test_a_put_nobody_chose_and_rolled_back_is_no_event(self):
        g = self.soak()
        g.row = 10
        g.put({}, 5, 1, "spell")
        g.rollback(10)
        self.assertEqual([e[0] for e in g.events], ["Start"])

    def test_a_chosen_put_rolled_back_is_put_then_undo(self):
        g = self.soak()
        g.row, g.chosen = 10, True
        g.put({}, 5, 1, "spell")
        g.rollback(10)
        self.assertEqual([e[0] for e in g.events], ["Start", "Put", "Undo"])

    def test_a_rolled_back_put_does_not_end_an_asked_again(self):
        g = self.soak()
        g.row, g.reask = 10, 1
        g.put({}, 5, 1, "spell")
        self.assertIsNone(g.reask)
        g.rollback(10)
        self.assertEqual(g.reask, 1)

    def test_a_second_leaving_keeps_the_question_open(self):
        g = self.soak()
        g.reask = 1
        g.emit("Leaves", 4, 0, "concede")
        self.assertEqual(g.reask, 1)
        g.emit("Life", 1, 39)
        self.assertIsNone(g.reask)


if __name__ == "__main__":
    unittest.main()
