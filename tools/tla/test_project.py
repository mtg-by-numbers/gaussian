"""Tests of tools/tla/project.py: a raw trace becomes the lines Trace.tla reads.

The traces here are written by hand in the recorder's line shape (one round of
priority of a two-seat game, as a scenario's harness starts it).
"""
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import project  # noqa: E402

PRIORITY = {"fk": "Priority", "at": 120, "pc": 0}
FRAMES = [["Game", 2, 0], ["Turn", 0, 80], ["Step", 0, 104], ["Priority", 0, 120]]


class Rows:
    """Builds raw lines; `e` numbers the rows as the journal does."""

    def __init__(self, harness="scenario", seats=2):
        self.raw = [{"t": "trace", "v": 1, "harness": harness, "id": "by-hand", "seats": seats, "point": ""}]
        self.i = 0

    def e(self, kind, **fields):
        self.raw.append({"t": "e", "i": self.i, "k": kind, **fields})
        self.i += 1
        return self

    def add(self, t, **fields):
        self.raw.append({"t": t, **fields})
        return self

    def push(self, fk, at, size, st):
        return self.e("FramePush", fk=fk, at=at, pc=0, size=size, dp=0, st=st)

    def end(self, why="pass"):
        return self.add("end", rows=self.i, why=why).raw


def opening(rows):
    """The harness's start of a game: Game, Turn, Step and Priority frames in an `inject` call."""
    rows.add("note", o="play").add("call", o="inject")
    rows.e("FramePush", fk="Game", at=0, pc=2, size=80, dp=1, st=[0] * 36)
    rows.push("Turn", 80, 24, [1, 0, 512, 0, 0, 0, 0, 0])
    rows.push("Step", 104, 16, [1, 0, 65280, 0])
    rows.e("FrameSet", fk="Step", at=104, off=11, w=1, v=2)
    rows.e("FrameSet", fk="Step", at=104, off=4, w=2, v=4)
    rows.push("Priority", 120, 16, [0x300, 0, 0, 0])
    return rows.add("ret", o="ok")


def ask(rows, seat):
    rows.e("FrameSet", off=10, w=1, v=1, **PRIORITY)
    rows.e("SetDecision", seat=seat, ans=seat, dk="Priority", df=0, n=1, **PRIORITY)
    rows.add("ret", o="decision")
    return rows.add("dec", seat=seat, pri=seat, left=0, stack=0, trig=[0, 0], fs=FRAMES)


def passes(rows, count, to):
    rows.add("call", o="apply", idx=0)
    rows.e("ChoiceMade", cls=0, op=0, **PRIORITY)
    rows.e("FrameSet", off=8, w=4, v=0x300 + count, **PRIORITY)
    return rows.e("PriorityTo", s=to)


def round_trace(early_pop=False, wrong_seat=False):
    """Both seats pass and the step ends; or one of two wrong engines.

    early_pop: the Priority frame pops after the first pass (CR 117.4 wants
    every seat's). wrong_seat: after the first pass the seat that passed is
    asked again (CR 117.3d).
    """
    rows = opening(Rows())
    rows.add("call", o="step")
    ask(rows, 0)
    passes(rows, 1, 1)
    if not early_pop:
        ask(rows, 0 if wrong_seat else 1)
        passes(rows, 2, 0)
    rows.e("FramePop", **PRIORITY)
    rows.e("StepEnd", step=1)
    rows.e("FramePop", fk="Step", at=104, pc=4)
    rows.e("FrameSet", fk="Turn", at=80, off=4, w=2, v=515)
    rows.push("Step", 104, 16, [2, 0, 256, 0])
    rows.e("FrameSet", fk="Step", at=104, off=4, w=2, v=1)
    rows.e("StepBegin", c=2, s=0, step=2)
    rows.e("Draw", a=65536, s=0)
    rows.e("FrameSet", fk="Step", at=104, off=4, w=2, v=4)
    rows.push("Priority", 120, 16, [0x300, 0, 0, 0])
    ask(rows, 0)
    return rows.end()


REPLACE = {"fk": "Replace", "at": 136, "pc": 1}


def replace_frame(rows, applied, cand):
    """A Replace frame of a two-seat game over the Priority frame: batch 7, cursor 3, decider seat 0.

    07 "Data" at two seats: 12 bytes of applied entries, 12 of candidates,
    the decider, then the batch id and the cursor.
    """
    st = [0] * 28
    st[0], st[6], st[12], st[16], st[18] = applied, cand, 0, 7, 3
    return rows.push("Replace", 136, 64, st)


def choose_entry(rows, entry):
    rows.e("SetDecision", seat=0, ans=0, dk="Choose", df=0, n=2, **REPLACE)
    rows.add("ret", o="decision")
    rows.add("dec", seat=0, pri=0, left=0, stack=0, trig=[0, 0], fs=FRAMES + [["Replace", 1, 136]])
    rows.add("call", o="apply", idx=entry)
    rows.e("ChoiceMade", cls=80, op=entry, **REPLACE)
    return rows.e("FramePop", **REPLACE)


def replace_trace(lost=False):
    """One event needs two replacement choices: two frames, the second carrying the first's entry.

    lost: the second frame starts with nothing applied and offers the entry
    again (CR 614.5, 616.1f).
    """
    rows = opening(Rows())
    rows.add("call", o="step")
    replace_frame(rows, 0b000, 0b111)
    choose_entry(rows, 0)
    if lost:
        replace_frame(rows, 0b000, 0b111)
    else:
        replace_frame(rows, 0b001, 0b110)
    choose_entry(rows, 1)
    ask(rows, 0)
    return rows.end()


def families(lines):
    return [ln["a"] for ln in lines]


class Lines(unittest.TestCase):
    def test_a_round_of_priority_is_one_line_per_action(self):
        lines, stats = project.project(round_trace())
        self.assertEqual(
            families(lines)[:18],
            ["Begin", "Start", "Push", "Push", "Push", "Prio", "SetP", "Ask", "Ret"]
            + ["Ans", "SetP", "Prio", "SetP", "Ask", "Ret", "Ans", "SetP", "Prio"],
        )
        self.assertEqual(lines[0]["t"], len(lines))
        self.assertEqual(lines[-1]["a"], "End")
        word = lines[10]
        self.assertEqual((word["p"], word["l"], word["d"]), (1, 3, 0))

    def test_every_row_is_checked_adopted_or_dropped(self):
        raw = round_trace()
        lines, stats = project.project(raw)
        rows = sum(1 for d in raw if d["t"] == "e")
        self.assertEqual(stats["rows"], rows)
        self.assertEqual(stats["full"] + stats["adopted"] + sum(stats["dropped"].values()), rows)
        self.assertEqual(sum(ln["c"] for ln in lines[1:] if ln["h"] != 1), stats["full"])
        self.assertEqual(stats["diag"], {})
        self.assertEqual(stats["unknown"], 0)

    def test_a_harness_call_is_adopted_and_the_engines_calls_are_not(self):
        lines, stats = project.project(round_trace())
        start = next(ln for ln in lines if ln["a"] == "Start")
        first_ask = next(ln for ln in lines if ln["a"] == "Ask")
        self.assertEqual((start["h"], first_ask["h"]), (1, 0))
        self.assertEqual(stats["adopted"], 4)

    def test_rows_before_play_are_adopted(self):
        rows = Rows()
        rows.e("ZoneMove", ca=12, a=1, b=2)
        raw = opening(rows).end()
        lines, _ = project.project(raw)
        self.assertEqual((lines[1]["a"], lines[1]["h"]), ("Effect", 1))

    def test_a_settle_call_is_marked_and_checked_in_full(self):
        rows = opening(Rows())
        rows.add("call", o="settle")
        rows.e("FrameSet", off=10, w=1, v=0, **PRIORITY)
        raw = rows.add("ret", o="ok").end()
        lines, _ = project.project(raw)
        tail = [(ln["a"], ln["h"]) for ln in lines[-4:]]
        self.assertEqual(tail, [("Settle", 2), ("SetP", 2), ("Ret", 0), ("End", 0)])
        self.assertEqual(lines[-2]["s"], 5)

    def test_a_kind_the_reader_does_not_know_is_an_unknown_line(self):
        rows = opening(Rows())
        rows.add("call", o="step")
        raw = rows.e("K200", kn=200).end()
        lines, stats = project.project(raw)
        self.assertEqual(lines[-2]["a"], "Unknown")
        self.assertEqual(stats["unknown"], 1)

    def test_a_kind_outside_the_event_table_is_an_unknown_line(self):
        raw = round_trace()
        raw.insert(-1, {"t": "e", "i": 999, "k": "NoSuchKind"})
        lines, stats = project.project(raw)
        self.assertEqual(stats["unknown"], 1)
        self.assertEqual([ln["k"] for ln in lines if ln["a"] == "Unknown"], ["NoSuchKind"])

    def test_a_control_kind_with_no_handler_is_an_unknown_line_not_an_effect(self):
        kinds = dict(project.kinds())
        project._KINDS["FrameSwap"] = "control"
        try:
            raw = round_trace()
            raw.insert(-1, {"t": "e", "i": 999, "k": "FrameSwap"})
            lines, stats = project.project(raw)
        finally:
            project._KINDS.clear()
            project._KINDS.update(kinds)
        self.assertEqual(stats["unknown"], 1)
        self.assertEqual([ln["k"] for ln in lines if ln["a"] == "Unknown"], ["FrameSwap"])

    def test_every_control_kind_of_the_event_table_has_a_handler_or_a_reason(self):
        for name, group in project.kinds().items():
            if group in project.CONTROL_GROUPS:
                self.assertTrue(hasattr(project.Projector, "on_" + name) or name in project.DROPPED, name)

    def test_a_line_of_an_unknown_type_is_an_unknown_line(self):
        raw = round_trace()
        raw.insert(-1, {"t": "zzz"})
        lines, stats = project.project(raw)
        self.assertEqual(stats["unknown"], 1)
        self.assertEqual([ln["k"] for ln in lines if ln["a"] == "Unknown"], ["line zzz"])

    def test_a_run_with_no_end_line_or_no_header_is_counted_as_broken(self):
        whole = project.project(round_trace())[1]
        self.assertEqual(whole["broken"], {})
        cut = project.project(round_trace()[:-1])[1]
        self.assertEqual(cut["broken"], {project.BROKEN_NO_END: 1})
        headless = project.project(round_trace()[1:])[1]
        self.assertEqual(headless["broken"], {project.BROKEN_NO_HEADER: 1})
        empty = project.project([])[1]
        self.assertEqual(sorted(empty["broken"]), sorted([project.BROKEN_NO_END, project.BROKEN_NO_HEADER]))

    def test_neighbouring_rules_events_are_one_effect_line(self):
        rows = opening(Rows())
        rows.add("call", o="step")
        raw = rows.e("Draw", s=0).e("LoseLife", s=0).e("Draw", s=1).end()
        lines, _ = project.project(raw)
        self.assertEqual((lines[-2]["a"], lines[-2]["c"]), ("Effect", 3))

    def test_a_dropped_kind_is_counted_with_its_reason(self):
        rows = opening(Rows())
        raw = rows.e("StackWord", a=1).end()
        _, stats = project.project(raw)
        self.assertEqual(stats["dropped"][project.DROPPED["StackWord"]], 1)


class Rollbacks(unittest.TestCase):
    def cast(self):
        rows = opening(Rows())
        rows.add("call", o="step")
        ask(rows, 0)
        rows.add("call", o="apply", idx=1)
        rows.e("ChoiceMade", cls=48, op=1, **PRIORITY)
        return rows

    def test_a_refused_cast_is_a_save_then_a_rollback(self):
        rows = self.cast()
        mark = rows.i
        rows.e("MarkOpen").e("PushSpell", a=7, s=0)
        rows.push("Cast", 136, 64, [0] * 8)
        raw = rows.add("rb", to=mark, drop=3).end()
        lines, _ = project.project(raw)
        self.assertEqual(families(lines)[-7:], ["Ans", "Save", "MarkOpen", "PushSpell", "Push", "Rollback", "End"])

    def test_rows_cut_inside_an_action_are_checked_then_undone(self):
        rows = self.cast()
        rows.e("MarkOpen").e("PushSpell", a=7, s=0)
        cut = rows.i
        rows.e("Draw", s=0)
        raw = rows.add("rb", to=cut, drop=1).end()
        lines, stats = project.project(raw)
        self.assertEqual(families(lines)[-4:], ["Save", "Effect", "Undo", "End"])
        self.assertEqual(stats["full"] + stats["adopted"] + sum(stats["dropped"].values()), stats["rows"])

    def test_a_castability_probe_is_dropped_and_counted(self):
        rows = self.cast()
        probe = rows.i
        rows.e("PushSpell", a=7, s=0)
        raw = rows.add("rb", to=probe, drop=1).end()
        lines, stats = project.project(raw)
        self.assertNotIn("PushSpell", families(lines))
        self.assertEqual(stats["dropped"][project.DROPPED_PROBE], 1)


class Selection(unittest.TestCase):
    def test_pending_rows_take_the_lowest_free_row(self):
        rows = opening(Rows())
        rows.add("call", o="step")
        record = [0] * 9
        rows.e("TriggerPend", st=record + [0]).e("TriggerPend", st=record + [1])
        rows.e("PushAbility", a=9, s=0, f=2).e("TriggerPut", c=0)
        rows.e("TriggerPend", st=record + [1]).e("PushAbility", a=10, s=1, f=2).e("TriggerPut", c=0)
        lines, stats = project.project(rows.end())
        puts = [ln["s"] for ln in lines if ln["a"] == "Put"]
        self.assertEqual(puts, [0, 1])
        self.assertEqual(stats["diag"], {})

    def test_a_one_shot_row_dropped_is_told_apart(self):
        rows = opening(Rows())
        rows.add("call", o="step")
        rows.e("TriggerPend", st=[0] * 9 + [project.ONE_SHOT << 8]).e("TriggerPut", c=0, ca=1)
        lines, _ = project.project(rows.end())
        self.assertEqual([(ln["a"], ln["k"]) for ln in lines[-3:-1]], [("Pend", "oneshot"), ("Drop", "oneshot")])

    def test_a_replace_frames_decider_follows_the_layouts_sets(self):
        at = {seats: project.Projector(Rows(seats=seats).end(), 0).seat_at["Replace"] for seats in (2, 3, 4, 8)}
        self.assertEqual(at, {2: 32, 3: 48, 4: 48, 8: 88})

    def test_a_replace_frame_carries_its_event_and_its_applied_entries(self):
        lines, _stats = project.project(replace_trace())
        first, second = [ln for ln in lines if ln["a"] == "Push" and ln["k"] == "Replace"]
        self.assertEqual((first["s"], first["x"], second["x"]), (0, [], [1]))
        self.assertEqual(first["n"], second["n"])
        self.assertEqual(first["n"], 1 + (7 << 16 | 3))
        self.assertEqual([ln["n"] for ln in lines if ln["a"] == "Ans"], [1, 2])

    def test_an_answer_that_names_no_candidate_applies_no_entry(self):
        rows = opening(Rows())
        rows.add("call", o="step")
        replace_frame(rows, 0, 0b011)
        choose_entry(rows, 320)
        lines, _stats = project.project(rows.end())
        self.assertEqual([ln["n"] for ln in lines if ln["a"] == "Ans"], [0])

    def test_a_concession_that_writes_nothing_is_a_blocked_line(self):
        rows = opening(Rows())
        rows.add("call", o="step")
        ask(rows, 0)
        raw = rows.add("call", o="leave", mask=2).add("ret", o="blocked").end()
        lines, _ = project.project(raw)
        self.assertEqual([(ln["a"], ln["s"]) for ln in lines[-3:-1]], [("Blocked", 1), ("Ret", 3)])

    def test_ending_the_turn_is_its_own_line(self):
        rows = opening(Rows())
        rows.add("call", o="step")
        raw = rows.e("SkipNext", c=5, s=0).e("SkipNext", c=5, s=0, f=1).e("SkipNext", c=1, s=0).end()
        lines, _ = project.project(raw)
        self.assertEqual([(ln["a"], ln["n"]) for ln in lines[-4:-1]], [("Ending", 1), ("Ending", 0), ("Effect", 0)])

    def test_a_stack_object_the_setup_placed_is_adopted_at_the_decision(self):
        rows = opening(Rows())
        rows.add("call", o="step")
        ask(rows, 0)
        rows.raw[-1]["stack"] = 1  # the snapshot of the decision just asked
        raw = rows.end()
        lines, stats = project.project(raw)
        self.assertEqual((lines[-2]["a"], lines[-2]["h"], lines[-2]["c"]), ("PushSpell", 1, 0))
        self.assertNotIn("stack size differs from the decision line", stats["diag"])


if __name__ == "__main__":
    unittest.main()
