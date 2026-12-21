"""Tests for the event trace reader (tools/tla/rows.py) on hand-written version 2 lines.

    python3 -m unittest tools/tla/test_rows.py
"""
import contextlib
import gzip
import io
import json
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import rows  # noqa: E402

GAME, STEP, PRIORITY, CAST, CHOOSE = 0, 2, 3, 4, 7
NO_BODY = 0xFFFFFFFF


def e(i, k, **raw):
    """An `e` line as the recorder writes it: a field at its usual value is left out."""
    line = {"t": "e", "i": i, "k": k}
    for key in ("ca", "bt", "a", "b", "c", "s", "f"):
        if raw.get(key, 15 if key == "s" else 0) != (15 if key == "s" else 0):
            line[key] = raw[key]
    return line


def push(i, kind, size, pc=0, flags=0):
    return e(i, "FramePush", a=NO_BODY, b=pc, c=kind | size // 8 << 8 | flags << 20)


def pop(i):
    return e(i, "FramePop")


def fset(i, off, w, v):
    return e(i, "FrameSet", a=v >> 32, b=v & 0xFFFFFFFF, c=off | {1: 0, 2: 1, 4: 2, 8: 3}[w] << 16)


def choice(i, off, pc, below, cls=0x50, op=5):
    return e(i, "ChoiceMade", a=cls << 24 | op, b=pc | below << 16, c=off)


def posed(i, seat, ans, dk, frame, n, df=0):
    return e(i, "SetDecision", a=seat | ans << 8 | dk << 16 | df << 24, b=frame | n << 16)


def fed(lines, path="t.ndjson"):
    """The reader after `lines`, and the decoded lines."""
    r = rows.Reader(path)
    return r, [r.feed(o) for o in lines]


def stack(r):
    """The rebuilt stack as (kind, offset, stage) triples."""
    return [(f[1], f[0], f[4]) for f in r.frames()]


BASE = [push(0, GAME, 80, pc=2), push(1, PRIORITY, 16), push(2, CAST, 64, pc=1)]
THREE = [("Game", 0, 2), ("Priority", 80, 0), ("Cast", 96, 1)]


class FrameRows(unittest.TestCase):
    def test_a_push_names_its_frame_the_one_below_and_the_depth(self):
        r, out = fed(BASE)
        self.assertEqual(out[0], {"t": "e", "i": 0, "k": "FramePush", "a": NO_BODY, "b": 2, "c": 2560, "fk": "Game",
                                  "at": 0, "pc": 2, "size": 80, "hf": 0, "below": None, "dp": 1})
        self.assertEqual({k: out[2][k] for k in ("fk", "at", "pc", "size", "below", "dp")},
                         {"fk": "Cast", "at": 96, "pc": 1, "size": 64, "below": "Priority", "dp": 3})
        # The header of each frame: kind, flags, size, stage, the offset of the frame below.
        self.assertEqual(r.frames(), [[0, "Game", 0, 80, 2, 0xFFFF], [80, "Priority", 0, 16, 0, 0],
                                      [96, "Cast", 0, 64, 1, 80]])
        self.assertEqual(fed([push(0, 99, 16, flags=5)])[1][0]["fk"], "?")
        self.assertEqual(fed([push(0, GAME, 16, flags=5)])[1][0]["hf"], 5)

    def test_a_pop_names_the_frame_popped_and_a_pop_to_empty_leaves_nothing(self):
        r, out = fed(BASE + [pop(3), pop(4), pop(5), push(6, 10, 24)])
        self.assertEqual(out[3], {"t": "e", "i": 3, "k": "FramePop", "fk": "Cast", "at": 96, "pc": 1, "dp": 2})
        self.assertEqual((out[5]["fk"], out[5]["dp"]), ("Game", 0))
        # A frame pushed onto the empty stack sits at 0 with no frame below.
        self.assertEqual({k: out[6][k] for k in ("fk", "at", "below", "dp")},
                         {"fk": "Replace", "at": 0, "below": None, "dp": 1})
        self.assertEqual(r.errors, [])
        r, out = fed([push(0, GAME, 80), pop(1), pop(2)])
        self.assertEqual(out[2], {"t": "e", "i": 2, "k": "FramePop", "dp": 0})
        self.assertEqual(r.errors, [(3, "pop of an empty stack", "")])

    def test_a_rollback_past_a_push_takes_the_frame_away(self):
        r, out = fed(BASE + [{"t": "rb", "ln": 1, "to": 2, "drop": 1}, push(2, CHOOSE, 24)])
        self.assertEqual(stack(r), THREE[:2] + [("Choose", 96, 0)])
        self.assertEqual((out[4]["below"], out[4]["dp"]), ("Priority", 3))
        self.assertEqual(r.errors, [])

    def test_a_rollback_out_of_step_is_an_error_and_cuts_no_further_than_the_rows(self):
        # Past the start: every row goes and the stack is empty, whatever the line says.
        r, _ = fed(BASE + [{"t": "rb", "ln": 1, "to": -1, "drop": 1}, push(0, GAME, 16)])
        self.assertEqual(r.errors, [(3, "rollback out of step", "to -1, drop 1")])
        self.assertEqual((stack(r), len(r.before)), ([("Game", 0, 0)], 1))
        # Past the end: nothing goes.
        r, _ = fed(BASE + [{"t": "rb", "ln": 1, "to": 5, "drop": 0}])
        self.assertEqual(r.errors, [(3, "rollback out of step", "to 5, drop 0")])
        self.assertEqual((stack(r), len(r.before)), (THREE, 3))
        # A drop that is not the rows after `to`.
        r, _ = fed(BASE + [{"t": "rb", "ln": 1, "to": 2, "drop": 2}])
        self.assertEqual(([what for _, what, _ in r.errors], stack(r)), (["rollback out of step"], THREE[:2]))

    def test_a_rollback_past_a_pop_of_an_older_frame_puts_it_back_as_it_was(self):
        # The Priority frame is older than the mark at row 3; rows 3 to 5 write its stage, pop the
        # Cast frame and pop it.
        lines = BASE + [fset(3, 80 + 4, 2, 9), pop(4), pop(5)]
        r, _ = fed(lines)
        self.assertEqual(stack(r), [("Game", 0, 2)])
        r, out = fed(lines + [{"t": "rb", "ln": 1, "to": 3, "drop": 3}, pop(3)])
        self.assertEqual(out[7], {"t": "e", "i": 3, "k": "FramePop", "fk": "Cast", "at": 96, "pc": 1, "dp": 2})
        self.assertEqual(stack(r), THREE[:2])
        self.assertEqual(r.frames()[1], [80, "Priority", 0, 16, 0, 0])

    def test_a_rollback_past_a_header_write_of_an_older_frame_puts_the_header_back(self):
        lines = BASE + [fset(3, 80 + 4, 2, 9), fset(4, 80 + 1, 1, 3)]
        r, out = fed(lines)
        self.assertEqual({k: out[3][k] for k in ("fk", "at", "pc", "off", "w", "v")},
                         {"fk": "Priority", "at": 80, "pc": 9, "off": 4, "w": 2, "v": 9})
        self.assertEqual(r.frames()[1], [80, "Priority", 3, 16, 9, 0])
        # Back to row 4: the flags write is gone, the stage write stays. Back to row 3: both gone.
        r, _ = fed(lines + [{"t": "rb", "ln": 1, "to": 4, "drop": 1}])
        self.assertEqual(r.frames()[1], [80, "Priority", 0, 16, 9, 0])
        r, out = fed(lines + [{"t": "rb", "ln": 1, "to": 3, "drop": 2}, fset(3, 80 + 8, 1, 7)])
        self.assertEqual(r.frames()[1], [80, "Priority", 0, 16, 0, 0])
        self.assertEqual({k: out[6][k] for k in ("fk", "at", "pc", "off")},
                         {"fk": "Priority", "at": 80, "pc": 0, "off": 8})

    def test_a_frame_set_on_header_bytes_changes_the_frame(self):
        # One byte of flags, two of size, four of stage and frame below, eight of the whole header.
        r, out = fed(BASE + [fset(3, 96 + 1, 1, 0xA), fset(4, 96 + 4, 4, 7 | 80 << 16)])
        self.assertEqual(r.frames()[2], [96, "Cast", 10, 64, 7, 80])
        self.assertEqual((out[4]["pc"], out[4]["off"], out[4]["w"], out[4]["v"]), (7, 4, 4, 7 | 80 << 16))
        # A new size moves where the next frame goes and which bytes the frame holds.
        r, out = fed(BASE + [fset(3, 96 + 2, 2, 24), fset(4, 96 + 24, 1, 1), push(5, CHOOSE, 16)])
        self.assertEqual((out[3]["fk"], out[3]["off"]), ("Cast", 2))
        self.assertEqual(out[4], {"t": "e", "i": 4, "k": "FrameSet", "b": 1, "c": 120, "abs": 120, "w": 1, "v": 1})
        self.assertEqual((out[5]["at"], out[5]["below"]), (120, "Cast"))
        whole = CHOOSE | 2 << 8 | 24 << 16 | 5 << 32 | 80 << 48
        r, out = fed(BASE + [fset(3, 96, 8, whole)])
        self.assertEqual(r.frames()[2], [96, "Choose", 2, 24, 5, 80])
        self.assertEqual((out[3]["fk"], out[3]["a"], out[3]["v"]), ("Choose", whole >> 32, whole))
        # The offset of the frame below is two bytes: a frame over one at 336 says so in both.
        r, _ = fed(BASE + [fset(3, 96 + 6, 2, 336)])
        self.assertEqual(r.frames()[2], [96, "Cast", 0, 64, 1, 336])
        r, _ = fed(BASE + [fset(3, 96, 8, CHOOSE | 24 << 16 | 5 << 32 | 336 << 48)])
        self.assertEqual(r.frames()[2], [96, "Choose", 0, 24, 5, 336])
        r, _ = fed(BASE + [fset(3, 96 + 7, 1, 1)])
        self.assertEqual(r.frames()[2], [96, "Cast", 0, 64, 1, 80 + 256])
        # A value wider than its width is cut to the width, and a body write changes no header.
        r, out = fed(BASE + [fset(3, 96 + 4, 2, 0x10003), fset(4, 96 + 8, 8, 2**64 - 1)])
        self.assertEqual((out[3]["v"], out[4]["off"], out[4]["v"]), (3, 8, 2**64 - 1))
        self.assertEqual(r.frames()[2], [96, "Cast", 0, 64, 3, 80])

    def test_a_choice_made_rewrites_the_stage_and_the_frame_below(self):
        r, out = fed(BASE + [posed(3, 1, 2, 1, 96, 3), choice(4, 96 + 4, pc=6, below=80, cls=0x30, op=0x123456)])
        self.assertEqual(out[4], {"t": "e", "i": 4, "k": "ChoiceMade", "a": 0x30123456, "b": 6 | 80 << 16, "c": 100,
                                  "fk": "Cast", "at": 96, "pc": 6, "off": 4, "cls": 0x30, "op": 0x123456})
        self.assertEqual(r.frames()[2], [96, "Cast", 0, 64, 6, 80])
        self.assertIsNone(r.posed)
        r, _ = fed(BASE + [choice(3, 96 + 4, pc=0x102, below=336)])
        self.assertEqual(r.frames()[2], [96, "Cast", 0, 64, 0x102, 336])
        # No frame holds the byte: the row still names the action.
        _, out = fed([choice(0, 4, pc=1, below=0, cls=0xFF, op=0xFFFFFF)])
        self.assertEqual({k: out[0][k] for k in ("abs", "cls", "op")}, {"abs": 4, "cls": 255, "op": 0xFFFFFF})

    def test_a_set_decision_names_whose_it_is_who_answers_and_the_posing_frame(self):
        r, out = fed(BASE + [posed(3, 1, 2, 5, 96, 3, df=4), posed(4, 0, 0, 9, 400, 0)])
        self.assertEqual({k: v for k, v in out[3].items() if k not in ("t", "i", "k", "a", "b")},
                         {"seat": 1, "ans": 2, "dk": "Mulligan", "df": 4, "n": 3, "fk": "Cast", "at": 96, "pc": 1})
        self.assertEqual({k: v for k, v in out[4].items() if k not in ("t", "i", "k", "a", "b")},
                         {"seat": 0, "ans": 0, "dk": "?", "df": 0, "n": 0, "at": 400})

    def test_the_other_decoded_rows_and_the_staged_words_last(self):
        _, out = fed([e(0, "SeatLeaves", ca=1, b=5), e(1, "SeatLeaves", b=2), e(2, "GameOver", bt=3, b=4),
                      e(3, "StepBegin", s=1, c=7), e(4, "StepEnd", c=7), e(5, "PriorityTo", s=0),
                      dict(push(6, GAME, 16), a=0, stn=4, st=[1, 2, 3, 4])])
        self.assertEqual(out[0], {"t": "e", "i": 0, "k": "SeatLeaves", "ca": 1, "b": 5, "mask": 5, "why": "concede"})
        self.assertEqual((out[1]["mask"], out[1]["why"], out[2]["winners"]), (2, "lose", 4))
        self.assertEqual((out[3]["step"], out[4]["step"]), (7, 7))
        self.assertEqual(out[5], {"t": "e", "i": 5, "k": "PriorityTo", "s": 0})
        self.assertEqual(list(out[6])[-3:], ["dp", "stn", "st"])


def dec(ln, i, fs, **more):
    line = {"t": "dec", "ln": ln, "i": i, "seat": 1, "ans": 2, "dk": "Choose", "topic": "Target", "at": 96, "n": 3,
            "tag": 7, "seats": 4, "start": 0, "act": 0, "pri": 0, "left": 0, "win": 0, "hfl": 0, "turn": 1, "cur": 3,
            "pend": 1, "stack": 0, "trig": [0, 0, 0, 0], "fs": fs}
    line.update(more)
    return line


STORE = [[0, "Game", 0, 80, 2, 65535, "00" * 8], [80, "Step", 0, 16, 0, 0, "0301000200ff0000"],
         [96, "Cast", 0, 64, 1, 80, "00" * 8]]
STEPS = [push(0, GAME, 80, pc=2), push(1, STEP, 16), push(2, CAST, 64, pc=1), posed(3, 1, 2, 1, 96, 3)]


class OtherLines(unittest.TestCase):
    def test_a_decision_line_is_checked_against_the_rebuilt_stack(self):
        r, out = fed(STEPS + [dec(1, 4, STORE)])
        self.assertEqual(r.errors, [])
        self.assertEqual(out[4]["fs"], [["Game", 2, 0, 80, "00" * 8], ["Step", 0, 80, 16, "0301000200ff0000"],
                                        ["Cast", 1, 96, 64, "00" * 8]])
        self.assertEqual((out[4]["step"], out[4]["ok"]), (3, 1))
        self.assertEqual(list(out[4])[:3] + list(out[4])[-4:], ["t", "i", "seat", "trig", "fs", "step", "ok"])

    def test_a_stack_that_is_not_the_stores_is_an_error_with_file_and_row(self):
        for at, wrong in ((1, "Turn"), (2, 1), (3, 24), (4, 5), (5, 0)):
            store = [list(f) for f in STORE]
            store[2][at] = wrong
            r, out = fed(STEPS + [dec(1, 4, store, at=96), dec(2, 4, store)], "corpus/104/x.ndjson")
            self.assertEqual([(row, what) for row, what, _ in r.errors],
                             [(4, "rebuilt stack differs from the store's at a decision")], (at, wrong))
            self.assertTrue(r.report()[0].startswith("corpus/104/x.ndjson: row 4: rebuilt stack differs"))
            # The store's stack is taken from there on, so the next line is whole again.
            self.assertEqual((out[4]["ok"], out[5]["ok"]), (0, 1))

    def test_a_decision_that_is_not_its_set_decision_row_is_an_error(self):
        for key, wrong in (("seat", 2), ("ans", 1), ("dk", "Priority"), ("at", 80), ("n", 2)):
            r, _ = fed(STEPS + [dec(1, 4, STORE, **{key: wrong})])
            self.assertEqual([what for _, what, _ in r.errors], ["decision differs from its SetDecision row"], key)
        # The store's pending flag is set exactly when a kept row poses a decision: after the
        # answer none does, and a line that still says so is an error, as is the reverse.
        r, _ = fed(STEPS + [choice(4, 100, pc=1, below=80), dec(1, 5, STORE, seat=3)])
        self.assertEqual(r.errors, [(5, "decision-pending flag differs from the rows", "pend is 1, no kept row poses one")])
        r, _ = fed(STEPS + [choice(4, 100, pc=1, below=80), dec(1, 5, STORE, seat=3, pend=0)])
        self.assertEqual(r.errors, [])
        r, _ = fed(STEPS + [dec(1, 4, STORE, pend=0)])
        self.assertEqual(r.errors, [(4, "decision-pending flag differs from the rows", "pend is 0, a row poses one")])
        r, _ = fed(STEPS + [dec(1, 4, STORE, pend=None)])
        self.assertEqual([what for _, what, _ in r.errors], ["decision-pending flag differs from the rows"])
        # A decision line states the rows kept when it was posed.
        r, _ = fed(STEPS + [dec(1, 3, STORE)])
        self.assertEqual(r.errors, [(4, "decision row index out of step", "i is 3")])
        # The option count is 16 bits of the row.
        r, out = fed(STEPS[:3] + [posed(3, 1, 2, 1, 96, 300), dec(1, 4, STORE, n=300)])
        self.assertEqual((r.errors, out[3]["n"]), ([], 300))
        # A rollback past the answer brings the posed decision back.
        r, _ = fed(STEPS + [choice(4, 100, pc=1, below=80), {"t": "rb", "ln": 1, "to": 4, "drop": 1},
                            dec(2, 4, STORE, seat=3)])
        self.assertEqual([what for _, what, _ in r.errors], ["decision differs from its SetDecision row"])

    def test_lines_out_of_step_are_errors(self):
        head = {"t": "trace", "v": 2, "harness": "soak", "id": "x", "seats": 4, "commit": "c", "point": ""}
        good = [head, {"t": "call", "ln": 1, "o": "step"}] + BASE + [
            {"t": "rb", "ln": 2, "to": 1, "drop": 2}, {"t": "ret", "ln": 3, "o": "over"},
            {"t": "end", "ln": 4, "rows": 1, "why": "over"}]
        r, out = fed(good)
        self.assertEqual((r.errors, r.ended), ([], True))
        self.assertEqual(out[0], dict(head, v=1))
        self.assertEqual(out[-3:], [{"t": "rb", "to": 1, "drop": 2}, {"t": "ret", "o": "over"},
                                    {"t": "end", "rows": 1, "why": "over"}])

        def errors(lines):
            return [what for _, what, _ in fed(lines)[0].errors]

        # The rb line is lost: the next line's number says so, and the rows were never cut.
        self.assertEqual(errors(good[:5] + good[6:]), ["line number out of step: a line is missing",
                                                       "end row count out of step"])
        # A row is lost: the next row's index says so, and the rollback drops more than is kept.
        self.assertEqual(errors(good[:3] + good[4:]), ["row index out of step", "rollback out of step"])
        self.assertEqual(errors(good[:5] + [{"t": "rb", "ln": 2, "to": 2, "drop": 2}] + good[6:]),
                         ["rollback out of step", "end row count out of step"])
        self.assertEqual(errors(good + [{"t": "note", "ln": 5, "o": "late"}]), ["line after the end line"])
        self.assertEqual(errors(good[:2] + [{"t": "odd", "ln": 2}]), ["unknown line type"])


def lines_of(text):
    return [json.loads(line) for line in text.strip().split("\n")]


# A soak game and a scenario run as the harnesses bracket them (rows, calls and their results).
SOAK = lines_of("""
{"t":"trace","v":2,"harness":"soak","id":"x","seats":4,"commit":"c","point":""}
{"t":"call","ln":1,"o":"start"}
{"t":"e","i":0,"k":"FramePush","a":4294967295,"b":2,"c":2560}
{"t":"e","i":1,"k":"FramePush","a":4294967295,"c":515}
{"t":"e","i":2,"k":"SetDecision","b":131152}
{"t":"ret","ln":2,"o":"decision"}
{"t":"dec","ln":3,"i":3,"seat":0,"ans":0,"dk":"Priority","at":80,"n":2,"pend":1,"fs":[[0,"Game",0,80,2,65535,""],[80,"Priority",0,16,0,0,""]]}
{"t":"call","ln":4,"o":"leave","mask":1}
{"t":"e","i":3,"k":"ChoiceMade","a":4294967295,"b":0,"c":84}
{"t":"e","i":4,"k":"MarkOpen"}
{"t":"rb","ln":5,"to":4,"drop":1}
{"t":"ret","ln":6,"o":"ok"}
{"t":"call","ln":7,"o":"step"}
{"t":"e","i":4,"k":"GameOver"}
{"t":"ret","ln":8,"o":"over"}
{"t":"end","ln":9,"rows":5,"why":"over"}
""")
SCENARIO = lines_of("""
{"t":"trace","v":2,"harness":"scenario","id":"x","seats":2,"commit":"c","point":""}
{"t":"e","i":0,"k":"ZoneMove","a":1}
{"t":"e","i":1,"k":"MarkOpen"}
{"t":"rb","ln":1,"to":1,"drop":1}
{"t":"note","ln":2,"o":"play"}
{"t":"note","ln":3,"o":"action","d":"1 p1 Pass"}
{"t":"call","ln":4,"o":"inject"}
{"t":"e","i":1,"k":"ZoneMove","a":2}
{"t":"ret","ln":5,"o":"ok"}
{"t":"end","ln":6,"rows":2,"why":"pass"}
""")


def renumbered(lines):
    """`lines` with `ln` counted again (after a line is taken out or put in)."""
    out, ln = [], 0
    for o in lines:
        if "ln" in o:
            ln += 1
            o = dict(o, ln=ln)
        out.append(o)
    return out


class Brackets(unittest.TestCase):
    def errors(self, lines):
        return [(what, detail) for _, what, detail in fed(renumbered(lines))[0].errors]

    def test_the_brackets_of_a_soak_game_and_of_a_scenario_run_hold(self):
        self.assertEqual(self.errors(SOAK), [])
        self.assertEqual(self.errors(SCENARIO), [])
        # Only the play note ends a setup: another note before it leaves the setup's rows alone.
        other = {"t": "note", "ln": 0, "o": "action", "d": "0 p1 Pass"}
        self.assertEqual(self.errors(SCENARIO[:1] + [other] + SCENARIO[1:]), [])

    def test_a_call_inside_a_call_and_a_ret_without_one(self):
        call, ret = {"t": "call", "ln": 0, "o": "apply"}, {"t": "ret", "ln": 0, "o": "ok"}
        self.assertEqual(self.errors(SOAK[:8] + [call] + SOAK[8:]), [("call inside a call", "apply inside leave")])
        self.assertEqual(self.errors(SOAK[:12] + [ret] + SOAK[12:]), [("ret without a call", "ok")])
        # A lost `ret` line is the next call inside this one; a lost `call` line leaves its rows
        # outside a call and its `ret` without one.
        self.assertEqual(self.errors(SOAK[:11] + SOAK[12:]), [("call inside a call", "step inside leave")])
        self.assertEqual(self.errors(SOAK[:12] + SOAK[13:]), [("row outside a call", "GameOver"),
                                                               ("ret without a call", "over")])

    def test_a_row_or_a_rollback_outside_a_call_once_the_game_is_played(self):
        row, cut = {"t": "e", "i": 5, "k": "PriorityTo"}, {"t": "rb", "ln": 0, "to": 6, "drop": 0}
        self.assertEqual(self.errors(SOAK[:15] + [row, cut, dict(SOAK[15], rows=6)]),
                         [("row outside a call", "PriorityTo"), ("rollback outside a call", "")])
        # A soak game has no setup: its first row is inside the start call.
        self.assertEqual(self.errors(SOAK[:1] + [SOAK[2], SOAK[1]] + SOAK[3:]), [("row outside a call", "FramePush")])
        # A scenario's setup rows and rollbacks come before the play note, outside any call.
        late = {"t": "e", "i": 2, "k": "ZoneMove"}
        self.assertEqual(self.errors(SCENARIO[:9] + [late, dict(SCENARIO[9], rows=3)]),
                         [("row outside a call", "ZoneMove")])
        self.assertEqual(self.errors(SCENARIO[:6] + [SCENARIO[7], SCENARIO[9]]), [("row outside a call", "ZoneMove")])

    def test_a_decision_line_or_the_end_inside_a_call(self):
        self.assertEqual(self.errors(SOAK[:5] + [SOAK[6], SOAK[5]] + SOAK[7:]),
                         [("decision line inside a call", "start")])
        # A run that stopped inside a call (the recorder dropped while the thread panicked).
        cut = SOAK[:14] + [{"t": "end", "ln": 0, "rows": 5, "why": "panic"}]
        self.assertEqual(self.errors(cut), [("end inside a call", "step, why panic")])


# The file `a_rolled_back_mark_leaves_whole_lines` of crates/gx-log/tests/trace.rs asserts, line for
# line: what the recorder writes, the reader reads without an error.
RECORDED = """\
{"t":"trace","v":2,"harness":"test","id":"a _quoted_ id","seats":4,"commit":"unknown","point":""}
{"t":"e","i":0,"k":"FramePush","a":4294967295,"b":2,"c":2560}
{"t":"e","i":1,"k":"FramePush","c":515,"stn":4,"st":[1792,0,0,0]}
{"t":"e","i":2,"k":"PriorityTo","s":0}
{"t":"e","i":3,"k":"MarkOpen","a":1}
{"t":"e","i":4,"k":"FramePush","a":4294967295,"c":2052}
{"t":"e","i":5,"k":"FrameSet","b":7,"c":65636}
{"t":"e","i":6,"k":"SetDecision","a":66049,"b":196704}
{"t":"e","i":7,"k":"ChoiceMade","a":1342177285,"b":5242889,"c":100}
{"t":"e","i":8,"k":"FramePush","c":775,"stn":8,"st":[1,2,3,4,5,6,7,8]}
{"t":"e","i":9,"k":"FramePop"}
{"t":"e","i":10,"k":"FramePop"}
{"t":"rb","ln":1,"to":3,"drop":8}
{"t":"e","i":3,"k":"FramePush","a":4294967295,"b":1,"c":776}
{"t":"dec","ln":2,"i":4,"seat":1,"ans":2,"dk":"TriggerOrder","topic":"Replacement","at":96,"n":4,"tag":77,\
"seats":4,"start":1,"act":2,"pri":3,"left":5,"win":8,"hfl":64,"turn":0,"cur":0,"pend":0,"stack":0,\
"trig":[0,0,0,0],"fs":[[0,"Game",0,80,2,65535,"0000000000000000"],\
[80,"Priority",0,16,0,0,"0007000000000000"],[96,"TriggerOrder",0,24,1,80,"0000000000000000"]]}
{"t":"note","ln":3,"o":"play","x":6,"d":"a _ b"}
{"t":"end","ln":4,"rows":4,"why":"over"}
"""

# The same run as format version 1 wrote it (the decoded lines).
DECODED = """\
{"t":"trace","v":1,"harness":"test","id":"a _quoted_ id","seats":4,"commit":"unknown","point":""}
{"t":"e","i":0,"k":"FramePush","a":4294967295,"b":2,"c":2560,"fk":"Game","at":0,"pc":2,"size":80,"hf":0,"below":null,"dp":1}
{"t":"e","i":1,"k":"FramePush","c":515,"fk":"Priority","at":80,"pc":0,"size":16,"hf":0,"below":"Game","dp":2,"stn":4,"st":[1792,0,0,0]}
{"t":"e","i":2,"k":"PriorityTo","s":0}
{"t":"e","i":3,"k":"MarkOpen","a":1}
{"t":"e","i":4,"k":"FramePush","a":4294967295,"c":2052,"fk":"Cast","at":96,"pc":0,"size":64,"hf":0,"below":"Priority","dp":3}
{"t":"e","i":5,"k":"FrameSet","b":7,"c":65636,"fk":"Cast","at":96,"pc":7,"off":4,"w":2,"v":7}
{"t":"e","i":6,"k":"SetDecision","a":66049,"b":196704,"seat":1,"ans":2,"dk":"Choose","df":0,"n":3,"fk":"Cast","at":96,"pc":7}
{"t":"e","i":7,"k":"ChoiceMade","a":1342177285,"b":5242889,"c":100,"fk":"Cast","at":96,"pc":9,"off":4,"cls":80,"op":5}
{"t":"e","i":8,"k":"FramePush","c":775,"fk":"Choose","at":160,"pc":0,"size":24,"hf":0,"below":"Cast","dp":4,"stn":8,"st":[1,2,3,4,5,6,7,8]}
{"t":"e","i":9,"k":"FramePop","fk":"Choose","at":160,"pc":0,"dp":3}
{"t":"e","i":10,"k":"FramePop","fk":"Cast","at":96,"pc":9,"dp":2}
{"t":"rb","to":3,"drop":8}
{"t":"e","i":3,"k":"FramePush","a":4294967295,"b":1,"c":776,"fk":"TriggerOrder","at":96,"pc":1,"size":24,"hf":0,"below":"Priority","dp":3}
{"t":"dec","i":4,"seat":1,"ans":2,"dk":"TriggerOrder","topic":"Replacement","at":96,"n":4,"tag":77,\
"seats":4,"start":1,"act":2,"pri":3,"left":5,"win":8,"hfl":64,"turn":0,"cur":0,"pend":0,"stack":0,\
"trig":[0,0,0,0],"fs":[["Game",2,0,80,"0000000000000000"],["Priority",0,80,16,"0007000000000000"],\
["TriggerOrder",1,96,24,"0000000000000000"]],"ok":1}
{"t":"note","o":"play","x":6,"d":"a _ b"}
{"t":"end","rows":4,"why":"over"}
"""


class Decode(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)

    def path(self, name, text=None, packed=False):
        path = os.path.join(self.tmp.name, name)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        if text is not None:
            with (gzip.open if packed else open)(path, "wt", encoding="utf-8") as f:
                f.write(text)
        return path

    def main(self, argv):
        """`rows.main`, with what it printed kept in `self.said`."""
        said = io.StringIO()
        with contextlib.redirect_stdout(said), contextlib.redirect_stderr(said):
            code = rows.main(argv)
        self.said = said.getvalue()
        return code

    def test_what_the_recorder_writes_decodes_to_the_version_1_lines(self):
        src, dst = self.path("in/a.ndjson", RECORDED), self.path("out/a.ndjson")
        self.assertEqual(rows.decode(src, dst), [])
        with open(dst, encoding="utf-8") as f:
            self.assertEqual(f.read().split("\n"), DECODED.split("\n"))
        # A decoded file is version 1 and passes through as it is.
        r = rows.Reader(dst)
        self.assertEqual([rows.dumps(o) for o in rows.read(dst, r)], DECODED.strip().split("\n"))
        self.assertEqual((r.errors, r.size), ([], len(DECODED.encode("utf-8"))))

    def test_decode_reads_and_writes_packed_files_and_whole_folders(self):
        self.path("in/104/a.ndjson", RECORDED)
        self.path("in/soak/b.ndjson.gz", RECORDED, packed=True)
        self.path("in/soak/notes.txt", "no trace")
        out = os.path.join(self.tmp.name, "out")
        self.assertEqual(self.main(["decode", os.path.join(self.tmp.name, "in"), out, "--jobs", "1"]), 0)
        for name in ("104/a.ndjson.gz", "soak/b.ndjson.gz"):
            with gzip.open(os.path.join(out, name), "rt", encoding="utf-8") as f:
                self.assertEqual(f.read(), DECODED, name)
        self.assertEqual(sorted(os.listdir(os.path.join(out, "soak"))), ["b.ndjson.gz"])
        one = self.path("one.ndjson.gz")
        self.assertEqual(self.main(["decode", self.path("in/soak/b.ndjson.gz"), one]), 0)
        with gzip.open(one, "rt", encoding="utf-8") as f:
            self.assertEqual(f.read(), DECODED)

    def test_a_file_that_does_not_hold_is_named_and_the_exit_says_so(self):
        cut = RECORDED.split("\n")
        lost = self.path("in/lost.ndjson", "\n".join(cut[:12] + cut[13:]))   # the rb line is gone
        half = self.path("in/half.ndjson", "\n".join(cut[:9]) + "\n")        # no end line
        junk = self.path("in/junk.ndjson", cut[0] + "\n{not json\n")
        old = self.path("in/old.ndjson", json.dumps({"t": "trace", "v": 3}) + "\n")
        self.assertEqual(rows.decode(lost, self.path("out/lost.ndjson"))[0],
                         lost + ": row 11: row index out of step: i is 3")
        self.assertEqual(rows.decode(half, self.path("out/half.ndjson")), [half + ": row 8: no end line"])
        self.assertEqual(rows.decode(junk, self.path("out/junk.ndjson")),
                         [junk + ": row 0: unreadable: JSONDecodeError", junk + ": row 0: no end line"])
        self.assertIn("first line is no header of version 1 or 2", rows.decode(old, self.path("out/old.ndjson"))[0])
        # No output under the final name: what was decoded keeps a `.tmp` name.
        self.assertEqual(sorted(os.listdir(self.path("out"))),
                         ["half.ndjson.tmp", "junk.ndjson.tmp", "lost.ndjson.tmp", "old.ndjson.tmp"])
        self.path("in/good.ndjson", RECORDED)
        out = self.path("out2")
        self.assertEqual(self.main(["decode", os.path.join(self.tmp.name, "in"), out, "--jobs", "1"]), 1)
        self.assertIn("lost.ndjson: row 11: row index out of step", self.said)
        self.assertIn("rows: 1 file(s) decoded, 4 not (left as .tmp), 0 unfinished, 9 error(s)", self.said)
        self.assertEqual(sorted(os.listdir(out)), ["good.ndjson.gz", "half.ndjson.gz.tmp", "junk.ndjson.gz.tmp",
                                                   "lost.ndjson.gz.tmp", "old.ndjson.gz.tmp"])
        # Reading that folder again counts what was left, so a broken trace is not lost on the way.
        self.assertEqual(self.main(["decode", out, self.path("out3"), "--jobs", "1"]), 1)
        self.assertIn("rows: 1 file(s) decoded, 0 not (left as .tmp), 4 unfinished, 4 error(s)", self.said)

    def test_an_output_of_an_earlier_run_does_not_outlive_a_broken_input(self):
        src, dst = self.path("in/a.ndjson", RECORDED), self.path("out/a.ndjson")
        self.assertEqual(rows.decode(src, dst), [])
        self.path("in/a.ndjson", RECORDED.replace('{"t":"rb","ln":1,"to":3,"drop":8}\n', ""))
        self.assertNotEqual(rows.decode(src, dst), [])
        self.assertEqual(sorted(os.listdir(self.path("out"))), ["a.ndjson.tmp"])

    def test_a_trace_whose_run_did_not_finish_is_an_error(self):
        self.path("in/104/a.ndjson", RECORDED)
        left = self.path("in/104/b.ndjson.4242.0.tmp", RECORDED[:400])
        out = self.path("out")
        self.assertEqual(rows.unfinished(self.path("in")), [left])
        self.assertEqual(self.main(["decode", self.path("in"), out, "--jobs", "1"]), 1)
        self.assertIn("b.ndjson.4242.0.tmp: an unfinished trace", self.said)
        self.assertIn("rows: 1 file(s) decoded, 0 not (left as .tmp), 1 unfinished, 1 error(s)", self.said)
        self.assertEqual(os.listdir(os.path.join(out, "104")), ["a.ndjson.gz"])


if __name__ == "__main__":
    unittest.main()
