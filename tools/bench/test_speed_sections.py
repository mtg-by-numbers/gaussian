import json
import os
import re
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import notes  # noqa: E402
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
        self.assertIn(ss.FLOW_IMAGE, out)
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


# Two symbols share their own name (`refresh`): the short name of each keeps one parent segment.
TOP_NAMES = ["gx_view::derive::refresh", "gx_view::sba::refresh", "gx_core::control::dispatch",
             "gx_core::control::run_step", "gx_state::take_slots", "gx_core::legal::try_enumerate",
             "gx_core::frames::save", "__memcpy", "gx_state::emit", "gx_core::act::listen",
             "gx_state::restore", "gx_core::mana::pay"]
TOP_VALUES = [200.0, 150.0, 120.0, 100.0, 80.0, 70.0, 60.0, 50.0, 40.0, 30.0, 20.0, 10.0]


def top_doc():
    """A baseline with twelve listed symbols on each of the two rows (the bot lists ten): the second row
    lists the same symbols in the other order, so its largest is not the first row's."""
    return {"results": [row("transition", 1100.0), row("search_mark", 500.0)],
            "top": {"transition@4": [[s, v] for s, v in zip(TOP_NAMES, TOP_VALUES)],
                    "search_mark@4": [[s, v] for s, v in zip(reversed(TOP_NAMES), TOP_VALUES)]}}


class SymbolsSection(unittest.TestCase):
    """`symbols_section`: a bar per listed symbol, a verdict naming the top of each, the full lists folded."""

    def section(self, doc=None):
        del IMGS[:]
        return ss.symbols_section(doc if doc is not None else top_doc(), img)

    def test_the_heading_and_a_chart_for_each_row(self):
        out = self.section()
        self.assertEqual(out[0], "## Where do the instructions go?")
        self.assertEqual([t for t, _, _ in IMGS],
                         ["Where transition spends its instructions, 4 seats",
                          "Where search_mark spends its instructions, 4 seats"])
        charts = [ln for ln in out if ln.startswith("![Where")]
        self.assertEqual(len(charts), 2)
        self.assertTrue(all("](" in ln and ln.endswith(".svg)") for ln in charts), charts)

    def test_ten_segments_and_the_fold_lists_all_twelve(self):
        out = self.section()
        for _, svg, _ in IMGS:
            # one stacked bar: a coloured, titled segment for each of the ten symbols
            self.assertIn(svg.count("<title>"), (10, 11))  # ten symbols, and the rest when any
        text = "\n".join(out)
        self.assertEqual(text.count("| `transition@4` |"), 12)
        self.assertEqual(text.count("| `search_mark@4` |"), 12)

    def test_each_bar_is_the_symbols_share_of_the_row(self):
        out = self.section()
        alt = IMGS[0][2]
        self.assertIn("derive::refresh 18.2%", alt)   # 200 of 1,100 instructions
        self.assertIn("sba::refresh 13.6%", alt)
        self.assertIn("pay 40.0%", IMGS[1][2])        # 200 of 500: the second row's own total
        self.assertIn("| `gx_core::mana::pay` | 10.0 | 0.9% |", "\n".join(out))  # the fold: 10 of 1,100

    def test_short_names_keep_a_parent_segment_until_they_differ(self):
        out = "\n".join(self.section())
        self.assertIn("| `gx_view::derive::refresh` |", out)   # the fold keeps the full name
        self.assertIn("derive::refresh", IMGS[0][2])
        self.assertIn("sba::refresh", IMGS[0][2])

    def test_the_verdict_names_the_top_symbol_of_each(self):
        line = next(ln for ln in self.section() if ln.startswith("**"))
        self.assertIn("derive::refresh", line)
        self.assertIn("18.2%", line)
        self.assertIn("pay", line)
        self.assertIn("40.0%", line)               # search_mark's top: 200 of 500
        self.assertNotIn("dispatch", line)          # only the top symbol of each

    def test_the_fold_is_closed(self):
        out = "\n".join(self.section())
        self.assertIn("<details>\n<summary>Full numbers: every listed symbol</summary>", out)
        self.assertTrue(out.rstrip().endswith("</details>"))

    def test_empty_without_a_top_field(self):
        self.assertEqual(ss.symbols_section({"results": [row("transition", 1100.0)]}, img), [])
        self.assertEqual(ss.symbols_section({"top": {"transition@4": [["a::b", 1.0]]}}, img), [])


class ShortSymbols(unittest.TestCase):
    """`short_symbols`: the last `::` segment, one parent more where two symbols would share a name."""

    def test_the_last_segment_is_the_name(self):
        self.assertEqual(ss.short_symbols(["gx_core::control::dispatch", "__memcpy"]), ["dispatch", "__memcpy"])

    def test_a_name_two_symbols_share_takes_one_parent_segment_more(self):
        self.assertEqual(ss.short_symbols(["a::b::f", "c::d::f", "e::g"]), ["b::f", "d::f", "g"])

    def test_two_identical_symbols_keep_their_full_name(self):
        self.assertEqual(ss.short_symbols(["a::f", "a::f"]), ["a::f", "a::f"])


class RemakeSection(unittest.TestCase):
    """`remake_section`: the five commands of notes.METHOD's table, in one `sh` fence, and no numbers."""

    def lines(self):
        return ss.remake_section()

    def test_the_heading_and_one_shell_fence(self):
        out = self.lines()
        self.assertEqual(out[0], "## Re-make these numbers")
        self.assertEqual([ln for ln in out if ln.startswith("```")], ["```sh", "```"])

    def test_five_commands_copied_from_the_method_table(self):
        out = self.lines()
        start = out.index("```sh") + 1
        cmds = out[start:out.index("```")]
        self.assertEqual(len(cmds), 5)
        for cmd in cmds:
            self.assertIn(cmd, notes.METHOD)
        self.assertIn("python3 tools/bench/run.py", cmds)
        self.assertIn("python3 tools/bench/run.py --only transition@4", cmds)
        self.assertIn("python3 tools/bench/page.py", cmds)
        self.assertIn("python3 tools/site/build.py .spike/site", cmds)

    def test_the_prose_carries_no_number(self):
        out = self.lines()
        start, end = out.index("```sh"), out.index("```")
        for ln in out[:start] + out[end + 1:]:
            self.assertIsNone(re.search(r"\d", ln), ln)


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

    def test_the_baselines_own_gate_rows_come_first(self):
        doc = {"gate": {"rows": ["transition@4", "fork@4"]}}
        rows = ss.gated_rows(doc)
        self.assertEqual(rows[:2], ["transition@4", "fork@4"])
        self.assertEqual(rows.count("fork@4"), 1)  # a row in both lists once
        out = "\n".join(ss.history_section([hist_entry("d" * 40, 100.0, 200.0, 1000.0),
                                             hist_entry("e" * 40, 50.0, 202.0, 1000.0)], img, doc))
        self.assertIn("| Commit | Date | `transition@4` | `fork@4` | `search_mark@4` |", out)

    def test_the_verdict_counts_rows_that_fell_and_names_the_largest_fall(self):
        out = self.section([hist_entry("d" * 40, 100.0, 200.0, 1000.0), hist_entry("e" * 40, 50.0, 202.0, 1000.0)])
        self.assertIn("1 of the 3 gated rows cost fewer instructions and 1 cost more; `search_mark@4` fell most, "
                      "to 50.0% of its first count.**", out[2])


if __name__ == "__main__":
    unittest.main()
