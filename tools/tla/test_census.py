"""Tests for the trace census (tools/tla/census.py) on a small hand-written trace.

    python3 -m unittest tools/tla/test_census.py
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
import census  # noqa: E402


def push(i, fk, below):
    return {"t": "e", "i": i, "k": "FramePush", "fk": fk, "below": below}


def dec(i, tag, fs, n, seat=0, dk="Priority", topic="Plain"):
    return {"t": "dec", "i": i, "tag": tag, "seat": seat, "dk": dk, "topic": topic, "n": n,
            "at": fs[-1][2], "fs": fs, "ok": 1}


GAME, PRIORITY, CAST = ["Game", 2, 0, 80, ""], ["Priority", 0, 80, 16, ""], ["Cast", 3, 96, 64, ""]

# A cast is begun under a mark, its caster concedes mid-cast (the cast is rolled back, then the
# seat leaves), and the next seat is posed a priority decision with one option, which it passes.
TRACE = [
    {"t": "trace", "v": 1, "harness": "scenario", "id": "x", "seats": 3, "commit": "c", "point": ""},
    {"t": "call", "o": "step"},
    push(0, "Game", None),
    push(1, "Priority", "Game"),
    {"t": "e", "i": 2, "k": "SetDecision", "fk": "Priority", "dk": "Priority", "n": 2},
    {"t": "ret", "o": "decision"},
    dec(3, 1, [GAME, PRIORITY], 2),
    dec(3, 1, [GAME, PRIORITY], 2),
    {"t": "call", "o": "apply"},
    {"t": "e", "i": 3, "k": "ChoiceMade", "cls": 0x30},
    {"t": "e", "i": 4, "k": "MarkOpen"},
    push(5, "Cast", "Priority"),
    {"t": "e", "i": 6, "k": "SetDecision", "fk": "Cast", "dk": "Choose", "n": 3},
    {"t": "ret", "o": "decision"},
    dec(7, 2, [GAME, PRIORITY, CAST], 3, dk="Choose", topic="Target"),
    {"t": "call", "o": "leave", "mask": 1},
    {"t": "rb", "to": 4, "drop": 3},
    {"t": "e", "i": 4, "k": "SeatLeaves", "mask": 1, "why": "concede"},
    {"t": "e", "i": 5, "k": "SetDecision", "fk": "Priority", "dk": "Priority", "n": 1},
    {"t": "ret", "o": "decision"},
    dec(6, 3, [GAME, PRIORITY], 1, seat=1),
    {"t": "call", "o": "apply"},
    {"t": "e", "i": 6, "k": "ChoiceMade", "cls": 0},
    {"t": "e", "i": 7, "k": "FramePop", "fk": "Priority"},
    {"t": "ret", "o": "over"},
    {"t": "end", "rows": 8, "why": ""},
]


def write(root, name, lines, packed=False):
    path = os.path.join(root, name + (".ndjson.gz" if packed else ".ndjson"))
    os.makedirs(os.path.dirname(path), exist_ok=True)
    opener = gzip.open if packed else open
    with opener(path, "wt", encoding="utf-8") as f:
        f.write("".join(json.dumps(o) + "\n" for o in lines))
    return path


class CensusTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.path = write(self.tmp.name, "104/a", TRACE)
        self.t = census.scan(self.path)[0]

    def test_pushes_pops_and_rows_are_counted(self):
        self.assertEqual(dict(self.t["push"]), {("-", "Game"): 1, ("Game", "Priority"): 1, ("Priority", "Cast"): 1})
        self.assertEqual(dict(self.t["pop"]), {("Priority", "Game"): 1})
        self.assertEqual(self.t["rows"]["appended"], 11)
        self.assertEqual(self.t["rows"]["rolled back"], 3)
        self.assertEqual(self.t["rows"]["alive at the end"], 8)
        self.assertNotIn("checks", self.t)

    def test_a_row_is_counted_under_the_frame_on_top(self):
        self.assertEqual(self.t["inside"][("Priority", "MarkOpen")], 1)
        self.assertEqual(self.t["inside"][("Cast", "SetDecision")], 1)
        self.assertEqual(self.t["inside"][("Priority", "SeatLeaves")], 1)

    def test_a_repeated_decision_line_is_one_decision(self):
        self.assertEqual(dict(self.t["decision"]), {
            ("Priority", "Priority", "Plain", "2+"): 1,
            ("Cast", "Choose", "Target", "2+"): 1,
            ("Priority", "Priority", "Plain", "1"): 1,
        })
        self.assertEqual(dict(self.t["posing frame is on top"]), {True: 3})

    def test_a_rollback_is_filed_under_the_frame_that_opened_the_mark(self):
        self.assertEqual(dict(self.t["rollback"]), {("leave", "Priority", "MarkOpen", "Cast"): 1})

    def test_a_departure_names_the_pending_decision_and_what_follows(self):
        key = ("concede", "leave", "Priority", "its own: Cast Choose Target", "after a rollback")
        self.assertEqual(dict(self.t["leave"]), {key: 1})
        self.assertEqual(dict(self.t["after a departure"]), {("concede", "Priority", "Priority", "Plain", "1"): 1})

    def test_a_single_option_is_filed_with_the_action_that_answered(self):
        self.assertEqual(dict(self.t["single option answered by"]), {("Priority", "Priority", "Plain", "Pass"): 1})

    def test_the_end_and_the_longest_run(self):
        self.assertEqual(dict(self.t["end"]), {("scenario", "(the harness stopped)", "no GameOver"): 1})
        self.assertEqual(census.scan(self.path)[2][:2], (4, 7))

    def test_a_trace_out_of_step_is_a_check(self):
        bad = [o for o in TRACE if o.get("t") != "rb"]
        t = census.scan(write(self.tmp.name, "104/bad", bad))[0]
        self.assertIn("row index out of step", t["checks"])
        cut = census.scan(write(self.tmp.name, "104/cut", TRACE[:-1]))[0]
        self.assertEqual(cut["checks"]["no end line"], 1)

    def test_a_version_2_file_is_read_through_the_reader(self):
        # The raw lines of the same play: a push of Game and of Priority, a decision, its answer.
        fs = [[0, "Game", 0, 80, 2, 65535, ""], [80, "Priority", 0, 16, 0, 0, ""]]
        raw = [
            {"t": "trace", "v": 2, "harness": "soak", "id": "x", "seats": 4, "commit": "c", "point": ""},
            {"t": "call", "ln": 1, "o": "start"},
            {"t": "e", "i": 0, "k": "FramePush", "a": 4294967295, "b": 2, "c": 2560},
            {"t": "e", "i": 1, "k": "FramePush", "a": 4294967295, "c": 515},
            {"t": "e", "i": 2, "k": "SetDecision", "b": 80 | 2 << 16},
            {"t": "ret", "ln": 2, "o": "decision"},
            {"t": "dec", "ln": 3, "i": 3, "tag": 1, "seat": 0, "ans": 0, "dk": "Priority", "topic": "Plain", "n": 2,
             "at": 80, "pend": 1, "fs": fs},
            {"t": "end", "ln": 4, "rows": 3, "why": "cap"},
        ]
        t = census.scan(write(self.tmp.name, "soak/v2", raw))[0]
        self.assertEqual(dict(t["push"]), {("-", "Game"): 1, ("Game", "Priority"): 1})
        self.assertEqual(dict(t["decision"]), {("Priority", "Priority", "Plain", "2+"): 1})
        self.assertEqual(dict(t["set-decision rows"]), {("Priority", "Priority", "2+"): 1})
        self.assertNotIn("checks", t)
        # What the reader finds wrong is a check: here the store's stack has another stage.
        raw[6] = dict(raw[6], fs=[fs[0], [80, "Priority", 0, 16, 5, 0, ""]])
        t = census.scan(write(self.tmp.name, "soak/v2bad", raw + [raw.pop()]))[0]
        self.assertEqual(dict(t["checks"]), {"reader: rebuilt stack differs from the store's at a decision": 1,
                                             "the recorder's stack differed (ok:0)": 1})

    def test_the_report_has_a_column_per_corpus_and_reads_packed_files(self):
        other = tempfile.TemporaryDirectory()
        self.addCleanup(other.cleanup)
        write(other.name, "soak/b", TRACE, packed=True)
        corpora = census.read([("scenarios", self.tmp.name), ("soak", other.name)], 1)
        text = census.report(corpora)
        self.assertIn("| frame below | frame pushed | scenarios | soak | all | example |", text)
        self.assertIn("| Priority | Cast | 1 | 1 | 2 | `", text)
        self.assertIn("| leave | Priority | MarkOpen | Cast | 1 | 1 | 2 |", text)
        # A packed file counts its text, and is named as the plain file.
        self.assertEqual(corpora[0].bytes, corpora[1].bytes)
        self.assertGreater(corpora[1].bytes, os.path.getsize(os.path.join(other.name, "soak/b.ndjson.gz")))
        self.assertNotIn(".gz", text)
        self.assertEqual(census.main(["x=" + self.tmp.name, "--out", os.path.join(other.name, "c.md")]), 0)

    def test_a_check_that_does_not_hold_is_the_exit_code(self):
        out = os.path.join(self.tmp.name, "c.md")
        self.assertEqual(census.main(["x=" + self.tmp.name, "--out", out]), 0)
        # A trace whose run did not finish (the recorder renames a whole file) is not read, and counted.
        with open(os.path.join(self.tmp.name, "104", "b.ndjson.4242.0.tmp"), "w", encoding="utf-8") as f:
            f.write(json.dumps(TRACE[0]) + "\n")
        with contextlib.redirect_stderr(io.StringIO()) as said:
            self.assertEqual(census.main(["x=" + self.tmp.name, "--out", out]), 1)
        self.assertIn("census: 1 check(s) did not hold", said.getvalue())
        with open(out, encoding="utf-8") as f:
            self.assertIn("| unfinished trace file (*.tmp), not read | 1 |", f.read())
        os.remove(os.path.join(self.tmp.name, "104", "b.ndjson.4242.0.tmp"))
        # So is a trace the reader finds wrong.
        write(self.tmp.name, "104/cut", TRACE[:-1])
        with contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(census.main(["x=" + self.tmp.name, "--out", out]), 1)


if __name__ == "__main__":
    unittest.main()
