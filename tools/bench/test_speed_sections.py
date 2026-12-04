import json
import os
import sys
import tempfile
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


REL = "release profile (fat link-time optimisation, 1 codegen unit)"
DOC = {"commit": "b" * 40, "date": "2026-12-01 20:20 UTC", "build": REL,
       "results": [row("search_mark", 50.0), row("fork", 100.0), row("blob", 1000.0)]}
HIST_REF = {"history": {"baselines": [
    {"commit": "a" * 40, "date": "2026-11-29", "build": "cargo's default release settings, before #283",
     "transition": 58509.2},
    {"commit": "c" * 40, "date": "2026-11-29", "build": REL, "transition": 14756.1},
    {"commit": "d" * 40, "date": "2026-11-29", "build": REL,
     "rows": {"search_mark@4": 100.0, "fork@4": 200.0, "blob@4": 1000.0}},
]}}


class History(unittest.TestCase):
    """`history`: seeded from bench-reference.json while the file is missing, then appended with the
    baseline being published; never twice for one commit."""

    def path(self):
        d = tempfile.mkdtemp(prefix="gx-history-")
        return os.path.join(d, "history.json")

    def test_seeds_only_release_profile_baselines_that_keep_their_rows(self):
        hist = ss.history(DOC, HIST_REF, self.path())
        self.assertEqual([h["commit"] for h in hist], ["d" * 40, "b" * 40])
        self.assertEqual(hist[0]["rows"], {"search_mark@4": 100.0, "fork@4": 200.0, "blob@4": 1000.0})

    def test_appends_every_result_row_of_the_baseline(self):
        hist = ss.history(DOC, HIST_REF, self.path())
        self.assertEqual(hist[-1]["date"], DOC["date"])
        self.assertEqual(hist[-1]["build"], REL)
        self.assertEqual(hist[-1]["rows"], {"search_mark@4": 50.0, "fork@4": 100.0, "blob@4": 1000.0})

    def test_the_same_commit_is_appended_once(self):
        path = self.path()
        first = ss.history(DOC, HIST_REF, path)
        with open(path, "w", encoding="utf-8") as f:
            json.dump({"baselines": first}, f)
        self.assertEqual(ss.history(DOC, HIST_REF, path), first)

    def test_a_new_baseline_appends_behind_the_ones_on_file(self):
        path = self.path()
        with open(path, "w", encoding="utf-8") as f:
            json.dump({"baselines": [{"commit": "d" * 40, "date": "2026-11-29", "build": REL,
                                      "rows": {"search_mark@4": 100.0}}]}, f)
        hist = ss.history(DOC, HIST_REF, path)
        self.assertEqual([h["commit"] for h in hist], ["d" * 40, "b" * 40])


def hist_entry(commit, search_mark, fork, blob):
    return {"commit": commit, "date": "2026-11-29", "build": REL,
            "rows": {"search_mark@4": search_mark, "fork@4": fork, "blob@4": blob}}


class HistorySection(unittest.TestCase):
    """`history_section`: the gated rows as a share of the first, what moved past the threshold, the fold."""

    def section(self, hist):
        del IMGS[:]
        return ss.history_section(hist, img)

    def test_needs_two_baselines(self):
        self.assertEqual(self.section([hist_entry("d" * 40, 100.0, 200.0, 1000.0)]), [])

    def test_shares_are_of_the_first_baseline(self):
        out = self.section([hist_entry("d" * 40, 100.0, 200.0, 1000.0),
                            hist_entry("e" * 40, 50.0, 202.0, 1000.0)])
        self.assertEqual(out[0], "## How has it moved?")
        self.assertEqual(IMGS[0][0], "Gated rows over the bot's baselines, first release baseline = 100")
        self.assertIn("search_mark@4 100 to 50.0", IMGS[0][2])
        self.assertIn("fork@4 100 to 101.0", IMGS[0][2])

    def test_only_rows_past_the_threshold_are_drawn(self):
        self.section([hist_entry("d" * 40, 100.0, 200.0, 1000.0),
                      hist_entry("e" * 40, 50.0, 202.0, 1000.0)])
        title, _, alt = IMGS[1]
        self.assertEqual(title, "Moved since the previous baseline")
        self.assertIn("search_mark@4 -50.0%", alt)   # 50% down: drawn
        self.assertNotIn("fork@4", alt)              # 1% up: under the threshold
        self.assertNotIn("blob@4", alt)              # unmoved

    def test_the_line_when_nothing_moved(self):
        out = self.section([hist_entry("d" * 40, 100.0, 200.0, 1000.0),
                            hist_entry("e" * 40, 100.0, 201.0, 1000.0)])
        self.assertEqual(len(IMGS), 1)  # the trend only
        self.assertIn(f"No row moved more than 2% since `{'d' * 7}`.", out)

    def test_the_fold_is_closed_and_names_every_gated_row(self):
        out = "\n".join(self.section([hist_entry("d" * 40, 100.0, 200.0, 1000.0),
                                      hist_entry("e" * 40, 50.0, 202.0, 1000.0)]))
        self.assertIn("<details>\n<summary>Full numbers: every baseline</summary>", out)
        self.assertTrue(out.rstrip().endswith("</details>"))
        self.assertIn("| Commit | Date |", out)
        with open(ss.GATE_ROWS, encoding="utf-8") as f:
            for key in json.load(f)["rows"]:
                self.assertIn(f"`{key}`", out)
        self.assertIn(f"| `{'d' * 10}` | 2026-11-29 | 100.0 |", out)
        self.assertIn("| \u2013 |", out)  # a gated row these baselines do not carry


if __name__ == "__main__":
    unittest.main()
