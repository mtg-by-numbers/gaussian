"""Tests for tools/analytics/analytics.py: the readers, the history file and backfill.

  python3 -m unittest tools/analytics/test_analytics.py

Backfill is tested against the working tree through its `tree_of` seam (a GitTree reads
the same paths at a commit), so no test runs git or cargo.
"""
import os
import re
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import analytics as a  # noqa: E402

LEDGER = ("cr\tstatus\thome\tmechanism\tpass\tfail\tdry\tfour_seat\tcert\tscenarios\n"
          "100\tn/a\tnone\tdefinition\t0\t0\t0\t-\t-\t-\n"
          "119.3\tfollows\tgx-state\tfold\t1\t0\t0\t-\t-\tx.scn\n"
          "800.4\tnot-impl\tgx-core\tleave\t0\t0\t0\tneeded\t-\t-\n")


UNPROVEN = ("cr\tstatus\thome\tmechanism\tpass\tfail\tdry\tfour_seat\tcert\tscenarios\n"
            "112.2\tnot-impl\tgx-core\treplace\t0\t0\t2\tneeded\t-\t-\n"
            "112.3\tnot-impl\tgx-core\tfold\t0\t1\t2\t-\t-\tz.scn\n"
            "112.4\tnot-impl\tgx-core\tfold\t0\t0\t0\t-\t-\t-\n"
            "800.4\tpartial\tgx-core\tleave\t1\t0\t0\tneeded\t-\ty.scn\n"
            "800.5\tpartial\tgx-core\tleave\t1\t0\t0\t-\t-\ty.scn\n"
            "119.3\tfollows\tgx-state\tfold\t1\t0\t0\t-\t-\tx.scn\n"
            "100\tn/a\tnone\tdefinition\t0\t0\t0\t-\t-\t-\n")


class Readers(unittest.TestCase):
    def test_unproven_counts_the_not_impl_ids_with_only_dry_scenarios(self):
        led = a.ledger_from_tsv(UNPROVEN)
        self.assertEqual(led["unproven"], 1)

    def test_partial_four_seat_only_counts_the_partial_ids_that_only_lack_a_four_seat_pass(self):
        led = a.ledger_from_tsv(UNPROVEN)
        self.assertEqual(led["partial_four_seat_only"], 1)

    def test_a_tsv_without_the_dry_column_adds_no_counts(self):
        old = ("cr\tstatus\thome\tmechanism\tpass\tfail\tfour_seat\tcert\tscenarios\n"
               "800.4\tpartial\tgx-core\tleave\t1\t0\tneeded\t-\ty.scn\n")
        led = a.ledger_from_tsv(old)
        self.assertNotIn("unproven", led)
        self.assertNotIn("partial_four_seat_only", led)
        self.assertEqual(led["four_seat_needed"], 1)

    def test_ledger_counts_and_sections(self):
        led = a.ledger_from_tsv(LEDGER)
        self.assertEqual((led["ids"], led["follows"], led["n/a"], led["not-impl"]), (3, 1, 1, 1))
        self.assertEqual(led["four_seat_needed"], 1)
        self.assertEqual(led["sections"]["8"]["not-impl"], 1)
        self.assertIsNone(a.ledger_from_tsv("not a ledger\n"))

    def test_ledger_from_typed_roadmap(self):
        led = a.ledger_from_roadmap('{"measure": "103 of 3,329 rule ids"}')
        self.assertEqual((led["follows"], led["ids"], led["source"]), (103, 3329, "roadmap.json"))

    def test_census_and_run(self):
        c = a.census("cards\t10\nlowered\t4\ncompiled\t2\ntop\tAbility::Static\t5\n")
        self.assertEqual((c["cards"], c["lowered"], c["compiled"]), (10, 4, 2))
        run = a.census_run("census: sole Layout::saga\t3\ncensus: family filtered target\t2\nnoise\n")
        self.assertEqual(run["sole"], [["Layout::saga", 3]])
        self.assertEqual(run["families"], [["filtered target", 2]])
        # The floors file has no top rows: the run's printed ones fill them.
        c = a.census("cards\t10\nlowered\t4\ncompiled\t2\n",
                     a.census_run("census: top Ability::Static\t5\n"))
        self.assertEqual(c["top"], [["Ability::Static", 5]])
        # `top` is stored once, in census.top; an all-empty run is not stored
        self.assertNotIn("top", c.get("run", {}))
        self.assertNotIn("run", c)
        c = a.census("cards\t10\nlowered\t4\ncompiled\t2\n",
                     a.census_run("census: top K\t5\ncensus: sole Layout::saga\t3\n"))
        self.assertNotIn("top", c["run"])
        self.assertEqual(c["run"]["sole"], [["Layout::saga", 3]])

    def test_report_severity_with_a_note(self):
        m = a.report("| Field | Value |\n|---|---|\n| Filed | 2026-11-29 10:00 UTC |\n\n"
                      "| id | severity |\n|---|---|\n| F1 | blocker |\n| F2 | fix-soon (later on) |\n")
        self.assertEqual(m["filed"], "2026-11-29 10:00 UTC")
        self.assertEqual(m["counts"], {"blocker": 1, "fix-soon": 1})


class _Files:
    """A tree of in-memory files, as `mutants` reads one."""

    def __init__(self, files):
        self.files = files

    def read(self, rel):
        return self.files.get(rel)

    def list(self, rel):
        return sorted(f for f in self.files if f.startswith(rel + "/"))


GROUP = "crates/gx-scenario/src/run/engine/mutant"
HEAD = "//! the groups\n"
TABLE = "pub const ALL: &[(M, &[&str])] = &[\n"


class Mutants(unittest.TestCase):
    def count(self, **groups):
        files = {a.MUTANTS: HEAD}
        files.update({f"{GROUP}/{k}.rs": v for k, v in groups.items()})
        return a.mutants(_Files(files))

    def test_multi_line_single_line_and_wrapped_tables(self):
        multi = TABLE + '    (M::A, &["1.1"]),\n    (M::B, &["1.2", "1.3"]),\n];\n'
        single = 'pub const ALL: &[(M, &[&str])] = &[(M::C, &["2.1"]), (M::D, &["2.2"])];\n'
        wrapped = TABLE + '    (\n        M::E,\n        &["3.1"],\n    ),\n];\nconst X: &[u8] = &[(M::F, 1)];\n'
        self.assertEqual(self.count(multi=multi), 2)
        self.assertEqual(self.count(single=single), 2)
        self.assertEqual(self.count(wrapped=wrapped), 1)
        # code after a single-line table is never read as rows
        self.assertEqual(self.count(single=single + "fn f() { (M::G, 1); }\n"), 2)
        self.assertEqual(self.count(multi=multi, single=single, wrapped=wrapped), 5)

    def test_an_empty_directory_is_none_and_a_file_without_rows_is_an_error(self):
        self.assertIsNone(self.count())
        with self.assertRaises(SystemExit):
            self.count(bare="pub const X: u8 = 1;\n")
        with self.assertRaises(SystemExit):
            self.count(open_=TABLE + "    (M::A, &[]),\n")


class History(unittest.TestCase):
    def test_put_keys_by_commit(self):
        data = {"rows": []}
        a.put(data, {"commit": "b" * 40, "date": "2026-11-29T10:00", "pr": 2}, replace=False)
        a.put(data, {"commit": "a" * 40, "date": "2026-11-29T09:00", "pr": 1}, replace=False)
        a.put(data, {"commit": "a" * 40, "date": None, "pr": None, "x": 1}, replace=False)
        self.assertEqual([r["commit"][0] for r in data["rows"]], ["a", "b"])
        self.assertNotIn("x", data["rows"][0])
        a.put(data, {"commit": "a" * 40, "date": None, "pr": None, "x": 1}, replace=True)
        self.assertEqual((data["rows"][0]["x"], data["rows"][0]["pr"]), (1, 1))

    def test_no_run_keeps_the_run_and_the_top(self):
        floors = {"cards": 10, "lowered": 4, "compiled": 2}
        old = {"commit": "a" * 40, "date": None, "pr": None,
               "census": {**floors, "top": [["K", 5]], "run": {"sole": [["S", 1]]}}}
        data = {"rows": [old]}
        a.put(data, {"commit": "a" * 40, "date": None, "pr": None,
                     "census": {**floors, "top": []}}, replace=True)
        c = data["rows"][0]["census"]
        self.assertEqual((c["top"], c["run"]), ([["K", 5]], {"sole": [["S", 1]]}))

    def test_backfill_over_the_working_tree(self):
        with tempfile.TemporaryDirectory() as tmp:
            old = a.DATA
            a.DATA = os.path.join(tmp, "analytics.json")
            out = {}
            try:
                log = lambda rev: [("c" * 40, "2026-11-29T12:00:00+00:00", 7)]  # noqa: E731
                a.backfill(["--git-log"], tree_of=lambda sha: a.WorkTree(), log=log,
                           write=lambda d: out.setdefault("data", d))
            finally:
                a.DATA = old
        r = out["data"]["rows"][0]
        self.assertEqual((r["commit"], r["pr"]), ("c" * 40, 7))
        self.assertGreater(r["census"]["cards"], 0)
        self.assertEqual(r["census"]["source"], "floors")
        self.assertGreater(r["scenarios"], 0)
        self.assertGreater(r["mutants"], 0)
        self.assertGreater(r["reviews"]["reports"], 0)
        self.assertIn("transition/4", r["bench"]["rows"])
        # the page renders from any history, and the dump round-trips
        self.assertIn("Merges per day", a.page_texts(out["data"])["bench-reviews"])
        self.assertIn('"rows": [', a.dump(out["data"]))


RUN = ("census:\ncards\t200\nlowered\t60\ncompiled\t50\n"
       "census: top K\t5\n")


class Census(unittest.TestCase):
    FLOORS = "cards\t200\nlowered\t50\ncompiled\t40\n"

    def test_a_run_stores_the_printed_counts_and_the_floors(self):
        c = a.census(self.FLOORS, a.census_run(RUN), a.census_counts(RUN))
        self.assertEqual((c["cards"], c["lowered"], c["compiled"], c["source"]), (200, 60, 50, "run"))
        self.assertEqual(c["floors"], {"cards": 200, "lowered": 50, "compiled": 40})

    def test_equal_floors_are_not_stored(self):
        out = RUN.replace("60", "50").replace("compiled\t50", "compiled\t40")
        c = a.census(self.FLOORS, None, a.census_counts(out))
        self.assertEqual((c["source"], "floors" in c), ("run", False))

    def test_no_run_reads_the_floors_and_says_so(self):
        c = a.census(self.FLOORS)
        self.assertEqual((c["lowered"], c["source"], "floors" in c), (50, "floors", False))
        self.assertIsNone(a.census_counts("census: top K\t5\ncards\t1\n"))

    def test_the_page_uses_live_counts_and_names_the_floors(self):
        c = a.census(self.FLOORS, a.census_run(RUN), a.census_counts(RUN))
        text = "\n".join(a.reach(c))
        self.assertIn("| Lowered by the front end | 60 |", text)
        self.assertIn("The pinned floors are 200, 50, 40; the next re-pin raises them.", text)


class _Done:
    def __init__(self, code, out=""):
        self.returncode, self.stdout = code, out


class Snapshot(unittest.TestCase):
    """snapshot writes no row when the ledger run or the census failed or skipped."""

    def run_snapshot(self, ledger, census):
        calls, envs = [], []

        def cargo(*args, env=None):
            calls.append(args[0])
            envs.append(env)
            return ledger if args[0] == "run" else census

        saved = (a.cargo, a.load, a.finish)
        a.cargo = cargo
        a.load = a.finish = lambda *x: self.fail("a row was written")
        try:
            return a.snapshot(["--commit", "c" * 40]), sorted(calls), envs
        finally:
            a.cargo, a.load, a.finish = saved

    def test_a_failed_census_writes_nothing(self):
        code, calls, _ = self.run_snapshot(_Done(0), _Done(101, "census fell"))
        self.assertEqual((code, calls), (101, ["run", "test"]))

    def test_a_skipped_census_writes_nothing(self):
        code, _, _ = self.run_snapshot(_Done(0), _Done(0, "census: SKIP: absent"))
        self.assertNotEqual(code, 0)

    def test_a_failed_ledger_writes_nothing(self):
        code, _, _ = self.run_snapshot(_Done(3), _Done(0))
        self.assertEqual(code, 3)

    def test_both_runs_are_threaded_shareable_dev_builds(self):
        _, _, envs = self.run_snapshot(_Done(3), _Done(0))
        self.assertEqual(envs, [a.RUN_ENV, a.RUN_ENV])
        self.assertEqual(a.RUN_ENV, {"CARGO_INCREMENTAL": "0", "GX_RUN_THREADS": str(a.RUN_THREADS)})
        self.assertTrue(1 <= a.RUN_THREADS <= 32)


def _row(c, follows, lowered):
    return {"commit": c * 40, "date": None, "pr": None, "scenarios": 5, "mutants": 4,
            "ledger": {"ids": 100, "follows": follows, "partial": 0, "not-impl": 1, "n/a": 0, "deferred": 0,
                       "four_seat_needed": 2},
            "census": {"cards": 50, "lowered": lowered, "compiled": 3},
            "bench": {"baseline": "a" * 40, "backend": "x", "rows": {"transition/4": 1000.0}},
            "reviews": {"reports": 2, "findings": {"blocker": 1}}}


class Page(unittest.TestCase):
    def test_page_leads_with_tiles_then_a_closed_fold(self):
        page = a.text({"rows": [_row("a", 10, 20), _row("b", 14, 20)]})
        self.assertLess(page.index('<div class="stats'), page.index("Full numbers: every measure"))
        self.assertEqual(page.count('class="stat"'), 6)
        self.assertIn("+4 since <code>aaaaaaa</code>", page)
        self.assertIn("unchanged since <code>aaaaaaa</code>", page)
        self.assertIn("<details>\n<summary>Full numbers: every measure: 9 rows", page)
        self.assertNotIn("<!-- main-table -->", page)

    def test_a_tile_compares_with_the_newest_row_that_has_its_measure(self):
        mid = dict(_row("b", 0, 25), ledger=None)
        page = a.text({"rows": [_row("a", 10, 20), mid, _row("c", 14, 30)]})
        tile = lambda q: next(t for t in page.split("</a>") if q in t)  # noqa: E731
        self.assertIn("+4 since <code>aaaaaaa</code>", tile("Rule ids that follow"))
        self.assertIn("+5 since <code>bbbbbbb</code>", tile("Pool cards that lower"))
        self.assertNotIn("previous row", page)
        # no earlier row carries the measure
        none = dict(_row("a", 10, 20), ledger=None)
        page = a.text({"rows": [none, _row("c", 14, 30)]})
        self.assertIn("no earlier row", tile("Rule ids that follow"))

    def test_the_unproven_rows_appear_only_when_the_newest_row_carries_them(self):
        never = a.text({"rows": [_row("a", 10, 20)]})
        self.assertNotIn("Rule ids tested but unproven", never)
        self.assertNotIn("Partial ids that only lack a four-seat pass", never)
        self.assertIn("Full numbers: every measure: 9 rows", never)
        row = _row("a", 10, 20)
        row["ledger"].update(unproven=12, partial_four_seat_only=104)
        page = a.text({"rows": [row]})
        self.assertIn("| Rule ids tested but unproven (dry scenarios only) | 12 | 12 | `gx-ledger` |", page)
        self.assertIn("| Partial ids that only lack a four-seat pass | 104 | 104 | `gx-ledger` |", page)
        self.assertIn("Full numbers: every measure: 11 rows", page)

    def test_the_summary_is_short_and_links_every_detail_page(self):
        texts = a.page_texts({"rows": [_row("a", 10, 20)]})
        self.assertEqual(list(texts), ["summary"] + [stem for stem, _, _ in a.DETAIL])
        for stem, title, _ in a.DETAIL:
            self.assertIn(f"](analytics/{stem}.md)", texts["summary"])
            self.assertTrue(texts[stem].startswith(f"# {title}\n"), stem)
            self.assertIn("(../analytics.md", texts[stem])
        self.assertNotIn("## Card reach", texts["summary"])
        self.assertIn("## Card reach", texts["card-reach"])
        self.assertIn("## Rule ledger", texts["rule-ledger"])

    def test_the_rule_ledger_page_is_a_link_to_the_one_source_with_no_numbers_of_its_own(self):
        text = a.page_texts({"rows": [_row("a", 10, 20)]})["rule-ledger"]
        self.assertIn("(../compliance.md#where-the-ledger-stands)", text)
        self.assertFalse(re.search(r"\d[\d,]{2,}", re.sub(r"\]\([^)]*\)", "]", text.replace("[16]", ""))), text)

    def test_every_tile_links_a_section_that_exists(self):
        texts = a.page_texts({"rows": [_row("a", 10, 20)]})
        for href, frag in re.findall(r'class="stat" href="([^#"]+)\.html#([^"]+)"', texts["summary"]):
            stem = os.path.basename(href)
            heading = {"rule-ledger": "Rule ledger", "card-reach": "Card reach", "bench": "Bench",
                       "reviews": "Reviews"}[frag]
            self.assertIn(f"## {heading}\n", texts[stem])

    def test_generate_writes_the_summary_the_detail_pages_and_the_charts(self):
        data = {"rows": [_row("a", 10, 20)]}
        out, entries = a.generate(data)
        want = {a.PAGE, a.IMG["ledger"], a.IMG["census"]} | {a.detail_path(s) for s, _, _ in a.DETAIL}
        self.assertEqual(set(out), want)
        self.assertEqual(set(entries), {"docs/analytics.md"} | {f"docs/analytics/{s}.md" for s, _, _ in a.DETAIL})
        self.assertIn("(../hld/spec/bench-manifest.json)", out[a.detail_path("card-reach")])

    def test_reviews_table_is_one_column_of_values(self):
        page = a.page_texts({"rows": [_row("a", 10, 20)]})["bench-reviews"]
        self.assertIn("| Severity | Findings filed |\n|---|---:|\n| blocker | 1 |\n| fix-soon | 0 |", page)

    def test_first_row_has_no_comparison(self):
        self.assertIn("no earlier row", a.text({"rows": [_row("a", 10, 20)]}))

    def test_no_open_table_over_five_rows(self):
        page = a.text({"rows": [_row("a", 10, 20)] + [dict(_row(chr(98 + i), 11, 20), date=f"2026-11-{10 + i}T00:00",
                                                           pr=i) for i in range(8)]})
        in_fold, run = False, 0
        for line in page.split("\n"):
            in_fold = {"<details>": True, "</details>": False}.get(line, in_fold)
            run = run + 1 if line.startswith("|") and not in_fold else 0
            self.assertLessEqual(run, 7, "an open table longer than five rows (plus header and rule)")

    def test_card_reach_states_the_gap_from_the_row(self):
        text = "\n".join(a.reach({"cards": 200, "lowered": 50, "compiled": 40}))
        self.assertIn("**The gap is 160 cards (80.0% of the release).**", text)
        self.assertIn("| Lowered by the front end | 50 | 25.0% |", text)
        self.assertIn("150 of them stop at the first step", text)
        self.assertNotIn("The gap is", "\n".join(a.reach({})))

    def test_every_reason_is_kept_and_split_by_step(self):
        out = "".join(f"census: kind K{i}::X\t{i + 1}\n" for i in range(30))
        out += "census: kind engine:mechanic CumulativeUpkeep\t4\ncensus: alone K29::X\t2\n"
        run = a.census_run(out)
        self.assertEqual(len(run["kinds"]), 31)
        text = "\n".join(a.every_reason(run))
        self.assertIn("Front end: kinds it does not lower yet: 30 rows", text)
        self.assertIn("| <code>K29::<wbr>X</code> |  | 30 | 2 |", text)
        self.assertIn("| <code>engine:mechanic Cumulative<wbr>Upkeep</code> | the keyword cumulative upkeep | 4 |  |", text)

    def test_thin_never_crowds_the_last_label(self):
        for n in range(9, 200):
            labs = [str(i) for i in range(n)]
            kept = [i for i, l in enumerate(a.thin(labs)) if l]
            self.assertEqual(kept[-1], n - 1)
            self.assertGreaterEqual(kept[-1] - kept[-2], -(-n // 8))


class RowCheck(unittest.TestCase):
    def test_a_stored_run_top_is_refused(self):
        row = {"commit": "a" * 40, "census": {"compiled": 5, "run": {"top": [["K", 1]]}}}
        self.assertTrue(any("census.run.top" in p for p in a.row_problems(row)))
        del row["census"]["run"]["top"]
        self.assertEqual(a.row_problems(row), [])

    def test_families_may_not_outnumber_the_compiled_cards(self):
        row = {"commit": "a" * 40, "census": {"compiled": 5, "run": {"families": [["x", 3], ["y", 3]]}}}
        self.assertTrue(any("families" in p for p in a.row_problems(row)))
        row["census"]["run"]["families"] = [["x", 3], ["y", 2]]
        self.assertEqual(a.row_problems(row), [])

    def test_a_commit_must_be_forty_lowercase_hex_characters(self):
        for bad in ("b4a9d3a", "A" * 40, "a" * 39, "a" * 41, "g" * 40, ""):
            self.assertTrue(any("full commit sha" in p for p in a.row_problems({"commit": bad})), bad)
        self.assertEqual(a.row_problems({"commit": "0123456789abcdef" * 2 + "01234567"}), [])

    def test_one_compile_refusal_may_not_outnumber_the_lowered_cards_that_do_not_compile(self):
        row = {"commit": "a" * 40, "census": {"lowered": 10, "compiled": 6, "run": {"compile": [["x", 4]]}}}
        self.assertEqual(a.row_problems(row), [])
        # one card can sit under several reasons, so the reasons may sum past the gap
        row["census"]["run"]["compile"] = [["x", 4], ["y", 4]]
        self.assertEqual(a.row_problems(row), [])
        row["census"]["run"]["compile"] = [["x", 5]]
        self.assertTrue(any("compile refusal" in p for p in a.row_problems(row)))


class AsTheWorkflowsRunIt(unittest.TestCase):
    """`python3 -I` from another directory: the pages build failed on a sibling import for an hour (2026-12-13)."""

    def test_the_evidence_module_loads_in_isolated_mode(self):
        code = (f"import runpy; ns = runpy.run_path({a.__file__!r}, run_name='x'); "
                "print(callable(ns['evidence_module']().live))")
        with tempfile.TemporaryDirectory() as d:
            p = subprocess.run([sys.executable, "-I", "-c", code], capture_output=True, text=True, cwd=d)
        self.assertEqual((p.returncode, p.stdout.strip()), (0, "True"), p.stderr)


if __name__ == "__main__":
    unittest.main()
