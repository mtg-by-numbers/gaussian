"""Tests for tools/debug/trace.py over the hand-written traces in tools/xengine/parity/fixtures.

    python3 -m unittest tools/debug/test_trace.py
"""
import contextlib
import importlib.util
import io
import json
import os
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
FIX = os.path.join(HERE, "..", "xengine", "parity", "fixtures")
spec = importlib.util.spec_from_file_location("trace_tool", os.path.join(HERE, "trace.py"))
trace = importlib.util.module_from_spec(spec)
spec.loader.exec_module(trace)


def load(sub, engine):
    return trace.parity.parse_trace(os.path.join(FIX, sub, engine + ".tsv"))


def run(*argv):
    out, err = io.StringIO(), io.StringIO()
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
        code = trace.main(list(argv))
    return code, out.getvalue(), err.getvalue()


class Diff(unittest.TestCase):
    def test_identical_game(self):
        res = trace.diff_traces(load("main", "gaussian"), load("main", "gorge"), 0)
        self.assertEqual(res[0]["status"], "identical")

    def test_policy_names_the_choice_before(self):
        r = trace.diff_traces(load("main", "gaussian"), load("main", "gorge"), 1)[1]
        self.assertEqual((r["class"], r["k"], r["index"]), ("policy", 1, 3))
        self.assertEqual(r["choice_before"]["left"]["k"], 0)
        self.assertEqual(r["choice_before"]["left"]["chosen"], 0)
        self.assertEqual(r["choice_before"]["left"]["n_options"], 2)

    def test_options_only_one_side_lists(self):
        r = trace.diff_traces(load("main", "gaussian"), load("main", "third-party"), 1)[1]
        self.assertEqual(r["class"], "options")
        self.assertEqual(r["only_left"], ["0000000000000031"])
        self.assertEqual(r["only_right"], ["0000000000000032"])

    def test_first_record_has_no_choice_before(self):
        r = trace.diff_traces(load("main", "gaussian"), load("main", "gorge"), 2)[2]
        self.assertEqual(r["class"], "start")
        self.assertEqual(r["choice_before"], {"left": None, "right": None})

    def test_botview_difference_carries_the_board(self):
        r = trace.diff_traces(load("botview", "gaussian"), load("botview", "gorge"), 1)[1]
        self.assertEqual(r["class"], "botview")
        b = r["board"]["left"]
        self.assertEqual((b["turn"], b["step"]), (6, 6))
        self.assertEqual(b["seats"]["seat0"]["life"], 40)
        self.assertEqual([e["ref"] for e in b["battlefield"]], ["0014", "0096", "0097"])
        self.assertEqual(b["battlefield"][1]["tapped"], 1)

    def test_games_not_in_both_traces_are_skipped(self):
        res = trace.diff_traces(load("main", "gaussian"), load("main", "third-party"))
        self.assertEqual(sorted(res), [0, 1])


HEAD = "# engine=%s commit=fixture policy=canon-fixed view=masked start=" + "0" * 63 + "1 seats=2\n"
PROJ = "0100030000010028000000000007005c00000000000000000000010010000000000000000000000000000000"


def d(g, k, chosen, opts="00000000000000aa"):
    return f"D\t{g}\t{k}\t0\t1\t0000000000000000\t2\t{opts}\t0\t{chosen}\n"


def two_seat(gx_extra=True, chosen1="3000100000000001"):
    """A pair like a lockstep run: the left writes S and P, the right only D, O and R."""
    core = [(0, 0, "3000100000000001"), (0, 1, chosen1)]
    left, right = HEAD % "left", HEAD % "right"
    for g, k, c in core:
        if gx_extra:
            left += f"S\t{g}\t{k}\t00000000000000{k:02x}\nP\t{g}\t{k}\t{PROJ}\n"
        left += d(g, k, "3000100000000001")
        right += d(g, k, c)
        left += f"O\t{g}\t{k}\t0000000000000030,0000000000000031\n"
        right += f"O\t{g}\t{k}\t0000000000000030,0000000000000031\n"
    return left, right


class OneSidedKinds(unittest.TestCase):
    def parse(self, **kw):
        a, b = two_seat(**kw)
        return trace.parity.parse_trace("l", a), trace.parity.parse_trace("r", b)

    def test_missing_kinds_are_not_a_difference(self):
        ta, tb = self.parse()
        res = trace.diff_traces(ta, tb)
        self.assertEqual(res[0]["status"], "identical")
        self.assertIn("only left carries P S", trace.header_line(ta, tb))

    def test_first_difference_is_the_first_decision_that_differs(self):
        ta, tb = self.parse(chosen1="3000100000000002")
        r = trace.diff_traces(ta, tb)[0]
        self.assertEqual((r["class"], r["k"], r["field"]), ("policy", 1, "chosen"))
        self.assertEqual(r["choice_before"]["right"]["k"], 0)
        self.assertEqual(r["board"]["left"]["turn"], 1)
        self.assertNotIn("right", r["board"])

    def test_cli_header_names_the_kinds_once(self):
        a, b = two_seat(chosen1="3000100000000002")
        texts = {"a": a, "b": b}
        real = trace.parity.parse_trace
        trace.parity.parse_trace = lambda path: real(path, text=texts[path])
        try:
            code, out, _ = run("diff", "a", "b")
        finally:
            trace.parity.parse_trace = real
        self.assertEqual(code, 0)
        self.assertEqual(out.count("left out of the comparison"), 1)
        self.assertIn("policy (chosen) at k=1", out)

    def test_same_kinds_print_no_header(self):
        ta, _ = self.parse()
        self.assertEqual(trace.header_line(ta, ta), "")


class Excluded(unittest.TestCase):
    """A trace that stopped on purpose ends in an `X` record the other side does not have."""

    def parse(self, x_k=1, **kw):
        a, b = two_seat(**kw)
        a = a.replace(d(0, 1, "3000100000000001"), f"X\t0\t{x_k}\tchance\tcoin flip\n")
        return trace.parity.parse_trace("l", a), trace.parity.parse_trace("r", b)

    def test_a_stopped_game_is_excluded_not_identical(self):
        ta, tb = self.parse()
        r = trace.diff_traces(ta, tb)[0]
        self.assertEqual(r, {"status": "excluded", "reason": "chance", "side": "left", "k": 1,
                             "detail": "coin flip"})
        self.assertIn("game 0: excluded (chance) at k=1, left: coin flip", trace.format_diff({0: r}))
        self.assertNotIn("X", trace.header_line(ta, tb).split("carries")[1])

    def test_a_difference_before_the_stop_is_still_a_difference(self):
        a, b = two_seat(chosen1="3000100000000002")
        a += "X\t0\t2\tchance\tcoin flip\n"
        ta, tb = trace.parity.parse_trace("l", a), trace.parity.parse_trace("r", b)
        self.assertEqual(trace.diff_traces(ta, tb)[0]["status"], "diverged")


class Choices(unittest.TestCase):
    def test_codes_have_names(self):
        self.assertEqual(trace.code_text("3000100000000011"), "CAST a=0010 flags=11")
        self.assertEqual(trace.code_text("9000000000000000"), "TARGET b=0000")
        self.assertEqual(trace.code_text("9100000000000200"), "MODE x=2")
        self.assertEqual(trace.code_text("ff00000000000000"), "ff")

    def test_after_adds_the_next_decisions_of_both_sides(self):
        a, b = two_seat(chosen1="3000100000000002")
        ta, tb = trace.parity.parse_trace("l", a), trace.parity.parse_trace("r", b)
        r = trace.diff_traces(ta, tb, after=3)[0]
        self.assertEqual([c["k"] for c in r["after"]["left"]], [1])
        self.assertIn("from there on (right):", trace.format_diff({0: r}))
        self.assertNotIn("after", trace.diff_traces(ta, tb)[0])

    def test_choices_command(self):
        path = os.path.join(FIX, "main", "gaussian.tsv")
        code, out, _ = run("choices", path, "--game", "1", "--first", "1", "--last", "1")
        self.assertEqual((code, out.count("k=1 ")), (0, 1))
        self.assertEqual(run("choices", path, "--game", "99")[0], 2)


class Board(unittest.TestCase):
    def test_board_at_decision(self):
        b = trace.board_at(load("main", "gaussian"), 2)
        self.assertEqual(b["turn"], 1)
        self.assertEqual([e["ref"] for e in b["battlefield"]], ["0010"])

    def test_no_state_before_a_projection(self):
        self.assertIsNone(trace.board_at(load("main", "gaussian"), 0))
        self.assertIsNone(trace.board_at(load("main", "gaussian"), 2, 1))

    def test_unknown_game_or_k(self):
        self.assertIsNone(trace.board_at(load("main", "gaussian"), 9))
        self.assertIsNone(trace.board_at(load("main", "gaussian"), 2, 99))


class Cli(unittest.TestCase):
    def path(self, sub, engine):
        return os.path.join(FIX, sub, engine + ".tsv")

    def test_diff_text(self):
        code, out, _ = run("diff", self.path("main", "gaussian"), self.path("main", "gorge"), "--game", "1")
        self.assertEqual(code, 0)
        self.assertIn("game 1: policy (chosen) at k=1", out)
        self.assertIn("choice before, left : k=0", out)

    def test_diff_json(self):
        code, out, _ = run("diff", self.path("main", "gaussian"), self.path("main", "gorge"), "--json")
        self.assertEqual(code, 0)
        self.assertEqual(json.loads(out)["games"]["0"]["status"], "identical")

    def test_missing_game_is_exit_2(self):
        code, _, err = run("diff", self.path("main", "gaussian"), self.path("main", "gorge"), "--game", "9")
        self.assertEqual(code, 2)
        self.assertIn("no game in common", err)

    def test_board_cli_and_unreadable_file(self):
        code, out, _ = run("board", self.path("main", "gaussian"), "--game", "2")
        self.assertEqual((code, "bf 0010" in out), (0, True))
        code, _, err = run("board", os.path.join(FIX, "nope.tsv"), "--game", "0")
        self.assertEqual(code, 2)
        self.assertTrue(err)


if __name__ == "__main__":
    unittest.main()
