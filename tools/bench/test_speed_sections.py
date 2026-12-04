import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import speed_sections as ss  # noqa: E402


def row(bench, v):
    return {"bench": bench, "seats": 4, "instructions": v}


def fake_rows(whole):
    rows = {("real_cmdr_game", 4): row("real_cmdr_game", 25000.0)}
    if whole:
        rows[("real_cmdr_whole", 4)] = row("real_cmdr_whole", 9.0e8)
    return rows


REF = {"rows": [{"id": "gate_edh4", "engine": "dirac", "callgrind": None, "perf": 584002}]}
CALLS = []


def image(title, svg, alt):
    return [f"![{alt}](img/x.svg)"]


def chart(title, labels, values):
    CALLS.append(title)
    return [f"![{title}](img/{len(CALLS)}.svg)"]


def words(g, others):
    return "ratio"


def num(v):
    return "waiting" if v is None else f"{v:,.0f}"


def short(v):
    return f"{v:.0f}"


GLANCE = {"Try one move, take it back": {"gaussian": 1.0}, "One real game, same decks": {"gaussian": 2.0}}


class SpeedSections(unittest.TestCase):
    def section(self, whole):
        del CALLS[:]
        return ss.commander_section(fake_rows(whole), REF, image, chart, words, "A game.", num)

    def test_waiting_line_when_whole_absent(self):
        out = self.section(False)
        self.assertEqual(out[0], "## What does a four-seat Commander game cost?")
        self.assertIn(ss.WAIT_LINE, out)
        self.assertEqual(CALLS, ["One Commander decision, four seats"])

    def test_chart_when_whole_present(self):
        out = self.section(True)
        self.assertNotIn(ss.WAIT_LINE, out)
        self.assertEqual(CALLS, ["One Commander decision, four seats", "One whole Commander game"])
        self.assertTrue(any(ln.startswith("![One whole Commander game") for ln in out))

    def test_fold_is_closed(self):
        out = "\n".join(self.section(True))
        self.assertIn("<details>\n<summary>How it is measured: the Commander game, four seats</summary>", out)

    def test_five_tiles_short_units(self):
        for whole in (False, True):
            items = ss.tiles_items(fake_rows(whole), GLANCE, lambda v: "r", 1, REF, words, short, num)
            self.assertEqual(len(items), 5)
            for q, val, unit, cmp_, href in items:
                self.assertLessEqual(len(unit.split()), 6)
            self.assertEqual(items[4][1] == ss.WAITING, not whole)
            self.assertEqual(items[1][1], ss.WAITING)


if __name__ == "__main__":
    unittest.main()
