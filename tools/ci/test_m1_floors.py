"""tools/ci/m1_floors.py: a lowered deck count or a raised blocked count fails; the pins path only raises."""
import os
import sys
import tempfile
import unittest
from unittest import mock
import io

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import m1_floors as m  # noqa: E402

FLOORS = {"001": (96, 4), "plus-001": (90, 10)}
OUT = "\n".join([
    "m1_progress: 001 cards=100 compiled=96 blocked=4",
    "m1_progress: plus-001 cards=100 compiled=91 blocked=9",
    "m1_progress: link refused: 5 cards blocked",
])


class Check(unittest.TestCase):
    def test_equal_or_better_passes(self):
        bad, _ = m.violations(FLOORS, m.parse_counts(OUT))
        self.assertEqual(bad, [])

    def test_a_lowered_compiled_count_fails(self):
        bad, _ = m.violations(FLOORS, {"001": (95, 4), "plus-001": (91, 9)})
        self.assertEqual(len(bad), 1)
        self.assertIn("001 compiles 95, below its floor 96", bad[0])

    def test_a_raised_blocked_count_fails(self):
        bad, _ = m.violations(FLOORS, {"001": (96, 5), "plus-001": (91, 9)})
        self.assertIn("blocks 5 cards, above its ceiling 4", bad[0])

    def test_no_floor_is_report_only(self):
        bad, notes = m.violations({}, m.parse_counts(OUT))
        self.assertEqual(bad, [])
        self.assertEqual(len(notes), 2)

    def test_unmeasured_is_report_only_unless_required(self):
        self.assertEqual(m.violations(FLOORS, {})[0], [])
        self.assertEqual(len(m.violations(FLOORS, {}, require=True)[0]), 2)


class Repin(unittest.TestCase):
    def test_raises_and_adds(self):
        new = m.repin(FLOORS, {"001": (98, 2), "plus-001": (90, 10), "plus-002": (80, 20)})
        self.assertEqual(new, {"001": (98, 2), "plus-001": (90, 10), "plus-002": (80, 20)})

    def test_refuses_below_a_floor(self):
        with self.assertRaises(ValueError):
            m.repin(FLOORS, {"001": (95, 4)})

    def test_roundtrip(self):
        self.assertEqual(m.parse_floors(m.render(FLOORS)), FLOORS)

    def test_malformed_floor_names_its_line(self):
        with self.assertRaises(ValueError):
            m.parse_floors("001\tx\t4\n")


class Cli(unittest.TestCase):
    def run_cli(self, mode, floors_text, out, *extra):
        with tempfile.TemporaryDirectory() as d:
            p = os.path.join(d, "m1.floors")
            if floors_text is not None:
                open(p, "w").write(floors_text)
            with mock.patch("sys.stdin", io.StringIO(out)), mock.patch("sys.stdout", io.StringIO()):
                rc = m.main([mode, "--floors", p, *extra])
            return rc, (open(p).read() if os.path.exists(p) else None)

    def test_missing_file_checks_clean(self):
        self.assertEqual(self.run_cli("check", None, OUT)[0], 0)

    def test_lowered_count_exits_1(self):
        rc, _ = self.run_cli("check", m.render(FLOORS), "m1_progress: 001 cards=100 compiled=90 blocked=10")
        self.assertEqual(rc, 1)

    def test_repin_seeds_a_missing_file(self):
        rc, text = self.run_cli("repin", None, OUT)
        self.assertEqual((rc, text), (0, "001\t96\t4\nplus-001\t91\t9\n"))


if __name__ == "__main__":
    unittest.main()
