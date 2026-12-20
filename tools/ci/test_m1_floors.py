"""tools/ci/m1_floors.py: the pins re-pin writes each list's counts and the union of its id lines."""
import io
import os
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import m1_floors as m  # noqa: E402

OUT = "\n".join([
    "m1_progress: 001 cards=100 compiled=96 blocked=1",
    "m1_ids: 001 compiled a b",
    "m1_ids: 001 blocked x",
    "m1_progress: plus-093 cards=100 compiled=100 blocked=0",
    "m1_ids: plus-093 compiled a c",
    "m1_ids: plus-093 blocked ",
    "m1_progress: link ok cards=259",
])
FILE = (
    "001\t96\t1\nplus-093\t100\t0\n"
    "compiled-id\t001\ta\ncompiled-id\t001\tb\ncompiled-id\tplus-093\ta\ncompiled-id\tplus-093\tc\n"
    "blocked-id\t001\tx\n"
)


class Parse(unittest.TestCase):
    def test_a_run_reads_counts_and_ids(self):
        counts, ids = m.parse_run(OUT)
        self.assertEqual(counts, {"001": (96, 1), "plus-093": (100, 0)})
        self.assertEqual(ids[("compiled", "001")], {"a", "b"})
        self.assertEqual(ids[("blocked", "plus-093")], set())

    def test_roundtrip(self):
        self.assertEqual(m.render(*m.parse_floors(FILE)), FILE)

    def test_the_first_repin_from_counts_only(self):
        self.assertEqual(m.render(*m.repin(m.parse_floors("001\t100\t0\n"), m.parse_run(OUT))), FILE)

    def test_malformed_lines_name_themselves(self):
        for text in ("001\tx\t4\n", "001\t1\n", "compiled-id\t001\t\n", "other-id\t001\ta\n"):
            with self.assertRaises(ValueError, msg=text):
                m.parse_floors(text)


class Repin(unittest.TestCase):
    def test_ids_are_a_union_and_counts_restate_the_run(self):
        later = "\n".join([
            "m1_progress: 001 cards=100 compiled=97 blocked=0",
            "m1_ids: 001 compiled a b x",
            "m1_ids: 001 blocked ",
        ])
        counts, ids = m.repin(m.parse_floors(FILE), m.parse_run(later))
        self.assertEqual(counts["001"], (97, 0))
        self.assertEqual(counts["plus-093"], (100, 0), "an unmeasured list keeps its line")
        self.assertEqual(ids[("compiled", "001")], {"a", "b", "x"})
        self.assertEqual(ids[("blocked", "001")], {"x"}, "a fixed card stays listed")

    def test_crossed_changes_leave_no_room(self):
        # The case a count floor loses: A fixes x and the bot re-pins; B, checked before, broke b.
        # The ids only grow, so every card B's base named is still named after A's re-pin.
        base = m.parse_floors(FILE)
        after_a = m.repin(base, m.parse_run("m1_progress: 001 cards=100 compiled=97 blocked=0\nm1_ids: 001 compiled a b x"))
        for key, s in base[1].items():
            self.assertLessEqual(s, after_a[1][key])
        self.assertIn("b", after_a[1][("compiled", "001")])


class Cli(unittest.TestCase):
    def run_cli(self, floors_text, out):
        with tempfile.TemporaryDirectory() as d:
            p = os.path.join(d, "m1.floors")
            if floors_text is not None:
                open(p, "w").write(floors_text)
            with mock.patch("sys.stdin", io.StringIO(out)), mock.patch("sys.stdout", io.StringIO()):
                rc = m.main(["repin", "--floors", p])
            return rc, (open(p).read() if os.path.exists(p) else None)

    def test_repin_seeds_a_missing_file(self):
        self.assertEqual(self.run_cli(None, OUT), (0, FILE))

    def test_a_run_that_measured_nothing_writes_nothing(self):
        self.assertEqual(self.run_cli("001\t100\t0\n", "m1_progress: SKIP: absent\n"), (0, "001\t100\t0\n"))

    def test_a_malformed_file_exits_1(self):
        self.assertEqual(self.run_cli("001\tx\t0\n", OUT), (1, "001\tx\t0\n"))


if __name__ == "__main__":
    unittest.main()
