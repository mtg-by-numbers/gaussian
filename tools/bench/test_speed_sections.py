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


IMGS = []


def img(title, svg, alt):
    IMGS.append((title, svg, alt))
    return [f"![{alt}](img/y.svg)"]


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


def sim_rows(cmdr):
    rows = {}
    for d, v in ((0, 10.0), (8, 100.0), (32, 400.0)):
        for child, k in (("mark", 1.0), ("fork", 1.5)):
            rows[(f"search_sim_d{d}_{child}", 4)] = row("x", v * k)
        rows[(f"search_sim_d{d}_mark_autopay", 4)] = row("x", v * 1.1)
        if cmdr and d:
            for child, k in (("mark", 3.0), ("fork", 4.0)):
                rows[(f"search_sim_cmdr_d{d}_{child}", 4)] = row("x", v * k)
    return rows


SIM = {"rows": [{"engine": "dirac", "child": "fork", "depth": d, "counter": "callgrind", "policy": "fixed",
                 "format": "plain", "elision": "none", "instructions": v} for d, v in ((0, 5.0), (8, 50.0), (32, 200.0))]}


class SearchSection(unittest.TestCase):
    def section(self, cmdr):
        del IMGS[:]
        return ss.search_section(sim_rows(cmdr), SIM, img, words, num)

    def test_without_commander_rows(self):
        out = self.section(False)
        self.assertEqual(out[0], "## What does a search cost on four seats?")
        self.assertIn(ss.CMDR_WAIT, out)
        self.assertIn("```mermaid", out)
        self.assertNotIn("Commander", IMGS[0][1])
        self.assertNotIn("gaussian, Commander", IMGS[1][1])

    def test_with_commander_rows(self):
        out = self.section(True)
        self.assertNotIn(ss.CMDR_WAIT, out)
        self.assertIn("gaussian mark, Commander", IMGS[0][1])
        self.assertIn("gaussian, Commander", IMGS[1][1])

    def test_budget_values_are_budget_times_row(self):
        self.section(True)
        alt = IMGS[1][2]
        self.assertIn(f"100 sims gaussian {num(100 * 100.0)}, gaussian, Commander {num(100 * 300.0)}, dirac {num(100 * 50.0)}", alt)
        self.assertIn(f"1,000 sims gaussian {num(1000 * 100.0)}", alt)

    def test_payment_fold_closed(self):
        out = "\n".join(self.section(False))
        self.assertIn("<details>\n<summary>How it is measured: roots, depth, payment</summary>", out)

    def test_empty_without_plain_sim(self):
        self.assertEqual(ss.search_section({}, SIM, img, words, num), [])


if __name__ == "__main__":
    unittest.main()
