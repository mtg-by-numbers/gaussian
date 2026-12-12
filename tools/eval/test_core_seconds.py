#!/usr/bin/env python3
"""tools/eval/core_seconds.py: the time line and the pair summary are read, and the run divides.

  python3 -m unittest tools/eval/test_core_seconds.py     (or python3 -I on this file)

The end-to-end case wraps a stand-in for `pair` (a Python one-liner printing a summary line) in
/usr/bin/time, and is skipped on a box without it.
"""
import io
import json
import os
import sys
import tempfile
import unittest
from contextlib import redirect_stdout

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import core_seconds as cs  # noqa: E402

TWO_ARMS = ("pair: search-tree-25 vs hbot, seeds 1..4, 16 games (1 capped, 0 stalled, 4567 "
            "decisions), win share 0.2500 [0.1, 0.4] (null 0.25) inside -> target/x.json")
SEATS = "pair: seats a,b,c,d, seeds 1..2, 8 games (0 capped, 0 stalled, 900 decisions) -> target/y.json"


class Parse(unittest.TestCase):
    def test_the_two_arm_and_the_seats_summary_read_games_and_decisions(self):
        self.assertEqual(cs.parse_summary("noise\n" + TWO_ARMS + "\npair: tree cost: ...\n"), (16, 4567))
        self.assertEqual(cs.parse_summary(SEATS), (8, 900))
        self.assertIsNone(cs.parse_summary("pair: nothing here"))

    def test_the_time_line_is_the_last_one(self):
        self.assertEqual(cs.parse_time("12.20 0.14 12.40\n"), (12.2, 0.14, 12.4))
        self.assertEqual(cs.parse_time("Command exited with non-zero status 1\n1.00 0.50 2.00\n"),
                         (1.0, 0.5, 2.0))
        with self.assertRaises(ValueError):
            cs.parse_time("\n")

    def test_the_peak_memory_field_is_read_and_a_three_field_line_still_parses(self):
        self.assertEqual(cs.parse_time("12.20 0.14 12.40 833000\n"), (12.2, 0.14, 12.4))
        self.assertEqual(cs.parse_peak_kb("12.20 0.14 12.40 2048\n"), 2048)
        self.assertIsNone(cs.parse_peak_kb("12.20 0.14 12.40\n"))
        m = cs.measure(1.0, 0.0, 1.0, 2, 10, peak_kb=2560)
        self.assertEqual(m["peak_rss_mb"], 2.5)
        self.assertTrue(cs.render(m).endswith("; peak 2.5 MB"))
        self.assertIsNone(cs.measure(1.0, 0.0, 1.0, 2, 10)["peak_rss_mb"])

    def test_cpu_seconds_divide_by_games_and_decisions(self):
        m = cs.measure(12.0, 0.5, 13.0, 16, 5000)
        self.assertEqual(m["cpu_seconds"], 12.5)
        self.assertEqual(m["per_game"], 0.7812)
        self.assertEqual(m["per_1000_decisions"], 2.5)
        self.assertEqual(cs.render(m),
                         "core-seconds: 12.50 CPU s (user 12.00, sys 0.50; wall 13.00); 16 games, "
                         "5000 decisions; 0.781 CPU s a game, 2.500 CPU s a thousand decisions")

    def test_no_games_divides_by_nothing(self):
        m = cs.measure(1.0, 0.0, 1.0, 0, 0)
        self.assertIsNone(m["per_game"])
        self.assertIn("none CPU s a game", cs.render(m))


@unittest.skipUnless(os.access(cs.TIME, os.X_OK), "no /usr/bin/time on this box")
class EndToEnd(unittest.TestCase):
    def test_a_wrapped_run_passes_its_output_through_and_writes_the_numbers(self):
        fake = [sys.executable, "-I", "-c", "print(%r)" % TWO_ARMS]
        with tempfile.TemporaryDirectory() as tmp:
            out = os.path.join(tmp, "m.json")
            buf = io.StringIO()
            with redirect_stdout(buf):
                code = cs.main(["--json", out, "--"] + fake)
            self.assertEqual(code, 0)
            text = buf.getvalue()
            self.assertIn(TWO_ARMS, text)
            self.assertIn("core-seconds: ", text)
            self.assertIn("16 games, 4567 decisions", text)
            with open(out) as f:
                m = json.load(f)
            self.assertEqual((m["games"], m["decisions"]), (16, 4567))
            self.assertGreaterEqual(m["cpu_seconds"], 0)
            self.assertGreater(m["peak_rss_mb"], 0)

    def test_a_run_with_no_summary_fails(self):
        fake = [sys.executable, "-I", "-c", "print('hello')"]
        with redirect_stdout(io.StringIO()):
            self.assertEqual(cs.main(["--"] + fake), 2)


if __name__ == "__main__":
    unittest.main()
