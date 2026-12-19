#!/usr/bin/env python3
"""Tests for tools/analytics/evidence.py: each number's reader, one row per day, bench drift, the page.

    python3 -I -m unittest tools/analytics/test_evidence.py
"""
import contextlib
import io
import json
import os
import shutil
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
SPIKE = os.path.join(ROOT, ".spike")

sys.path.insert(0, HERE)
import evidence as e  # noqa: E402

LEDGER = "cr\tstatus\n100.1\tfollows\n100.2\tpartial\n100.3\tnot-impl\n100.4\tfollows\n"
WIDE = ("cr\tstatus\thome\tmechanism\tpass\tfail\tdry\tfour_seat\tcert\tscenarios\tcredit\n"
        "100.1\tfollows\th\tm\t1\t0\t0\t-\t-\ts\t-\n"
        "100.2\tpartial\th\tm\t0\t0\t0\t-\t-\ts\tshared mutant\n"
        "100.3\tnot-impl\th\tm\t0\t0\t0\t-\t-\ts\t-\n"
        "700.1\tfollows\th\tm\t1\t0\t0\t-\t-\ts\tswitch-off only\n"
        "700.2\tpartial\th\tm\t1\t1\t0\t-\t-\ts\t-\n"
        "700.3\tn/a\th\tm\t0\t0\t0\t-\t-\ts\t-\n"
        "700.4\tdeferred\th\tm\t0\t0\t0\t-\t-\ts\t-\n")
BASELINE = {"commit": "a" * 40, "gate": {"mode": "enforce", "tolerance_pct": 2.0, "rows": ["t@4", "l@4"]},
            "results": [{"bench": "t", "seats": 4, "instructions": 100.0},
                        {"bench": "l", "seats": 4, "instructions": 50.0},
                        {"bench": "x", "seats": 4, "instructions": 9.0}]}


def scratch():
    os.makedirs(SPIKE, exist_ok=True)
    return tempfile.mkdtemp(prefix="evidence-test-", dir=SPIKE)


def tree(root, baseline=BASELINE, gate_rows=None):
    """A fake repository root with the files the row reads."""
    def put(rel, text):
        p = os.path.join(root, rel)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, "w") as f:
            f.write(text)
    put(e.CENSUS_REL, "cards\t300\nlowered\t200\ncompiled\t150\n")
    put(e.BASELINE_REL, json.dumps(baseline))
    if gate_rows is not None:
        put(e.GATE_ROWS_REL, json.dumps({"rows": gate_rows}))
    put(e.LEDGER_REL, LEDGER)
    put(e.PAGE_REL, f"# Compliance\n\nIntro.\n\n{e.BEGIN}\n\nold\n\n{e.END}\n\nTail.\n")


class Readers(unittest.TestCase):
    def test_ledger_counts_follows_over_all_ids(self):
        got = e.ledger(LEDGER)
        self.assertEqual((got["proven"], got["ids"]), (2, 4))

    def test_ledger_splits_follows_by_strength(self):
        got = e.ledger(WIDE.replace("700.1\tfollows\th\tm\t1\t0\t0\t-\t-\ts\tswitch-off only",
                                    "700.1\tfollows\th\tm\t1\t0\t0\t-\t-\ts\tfixture only\n"
                                    "700.5\tfollows\th\tm\t1\t0\t0\t-\t-\ts\tshared kill"))
        self.assertEqual({k: got[k] for k in ("proven", "edge", "fixture", "weak")},
                         {"proven": 3, "edge": 1, "fixture": 1, "weak": 1})

    def test_ledger_keeps_every_status_and_the_shared_partials(self):
        got = e.ledger(WIDE)
        self.assertEqual({k: got[k] for k in ("proven", "partial", "shared", "not_impl", "na", "deferred", "ids")},
                         {"proven": 2, "partial": 2, "shared": 1, "not_impl": 1, "na": 1, "deferred": 1, "ids": 7})

    def test_ledger_splits_the_five_by_cr_section(self):
        self.assertEqual(e.ledger(WIDE)["sections"], {
            "1": {"proven": 1, "partial": 1, "not_impl": 1, "na": 0, "deferred": 0},
            "7": {"proven": 1, "partial": 1, "not_impl": 0, "na": 1, "deferred": 1}})

    def test_ledger_absent_or_foreign_is_unmeasured(self):
        self.assertIsNone(e.ledger(None))
        self.assertIsNone(e.ledger("something\telse\n"))

    def test_nostall_reads_the_play_summary(self):
        doc = {"games": 400, "stalled": 3, "deccap": 1, "ended": 396}
        self.assertEqual(e.nostall(doc), {"games": 400, "stalled": 3, "deccap": 1})
        self.assertIn("397 of 400 no stall (99.2%); 1 capped", e.cell("four_seat", {"four_seat": e.nostall(doc)}))

    def test_nostall_absent_or_foreign_is_unmeasured(self):
        for bad in (None, {}, {"games": 0, "stalled": 0, "deccap": 0}, {"games": 4, "deccap": 0}):
            self.assertIsNone(e.nostall(bad))
        self.assertEqual(e.cell("four_seat", {"four_seat": None}), e.UNMEASURED)

    def test_mutants_kill_rate_from_the_sidecar(self):
        self.assertEqual(e.mutants("status=ok\ntried=40\nsurvived=6\n"), {"killed": 34, "tried": 40})

    def test_mutants_failed_or_empty_sweep_is_unmeasured(self):
        self.assertIsNone(e.mutants("status=baseline-failed\ntried=0\nsurvived=0\n"))
        self.assertIsNone(e.mutants("status=ok\ntried=0\nsurvived=0\n"))
        self.assertIsNone(e.mutants(None))

    def test_sum_mutants_adds_the_ok_summaries(self):
        got = e.sum_mutants(["status=ok\ntried=40\nsurvived=6\n", "status=ok\ntried=10\nsurvived=4\n"])
        self.assertEqual(e.mutants(got), {"killed": 40, "tried": 50})

    def test_sum_mutants_skips_a_summary_that_did_not_end_ok(self):
        got = e.sum_mutants(["status=ok\ntried=40\nsurvived=6\n", "status=deadline\ntried=9\nsurvived=9\n", None, "junk"])
        self.assertEqual(e.mutants(got), {"killed": 34, "tried": 40})

    def test_sum_mutants_with_none_left_is_unmeasured(self):
        self.assertIsNone(e.mutants(e.sum_mutants([])))
        self.assertIsNone(e.mutants(e.sum_mutants(["status=baseline-failed\ntried=0\nsurvived=0\n"])))

    def test_sum_mutants_verb_prints_the_sum_of_files(self):
        d = scratch()
        paths = []
        for i, text in enumerate(("status=ok\ntried=8\nsurvived=2\n", "status=ok\ntried=2\nsurvived=0\n")):
            paths.append(os.path.join(d, f"{i}.txt"))
            with open(paths[-1], "w") as f:
                f.write(text)
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            self.assertEqual(e.main(["sum-mutants", *paths]), 0)
        self.assertEqual(e.mutants(out.getvalue()), {"killed": 8, "tried": 10})
        shutil.rmtree(d)

    def test_the_page_says_the_mutant_row_is_the_days_changed_code(self):
        self.assertIn("day's changed code", e.SOURCES["mutants"])

    def test_parity_names_differences_and_exclusions_apart(self):
        doc = {"all": {"games_compared": 10, "identical": 7, "games_excluded": 3}}
        self.assertEqual(e.parity(doc), {"compared": 10, "first_difference": 3, "excluded": 3})
        self.assertIsNone(e.parity(None))
        self.assertIsNone(e.parity({"all": {}}))

    def test_parity_summary_states_its_date(self):
        doc = {"schema": 1, "date": "2026-12-05T09:00:00Z", "commit": "c" * 40,
               "all": {"games_compared": 10, "identical": 7, "games_excluded": 3}}
        got = e.parity(doc)
        self.assertEqual(got, {"compared": 10, "first_difference": 3, "excluded": 3, "as_of": "2026-12-05"})
        self.assertEqual(e.cell("parity", {"parity": got}), "10 compared, 3 differ; 3 excluded (run of 2026-12-05)")

    def test_parity_without_a_date_prints_no_date(self):
        got = e.parity({"all": {"games_compared": 10, "identical": 7}})
        self.assertNotIn("as_of", got)
        self.assertNotIn("run of", e.cell("parity", {"parity": got}))

    def test_census_reads_the_floors(self):
        self.assertEqual(e.census("cards\t300\ncompiled\t150\ntop\tX\t3\n"), {"cards": 300, "compiled": 150})
        self.assertIsNone(e.census(""))

    def test_census_counts_the_checked_cards_that_compile(self):
        floors = "cards\t300\ncompiled\t150\nunread\t9\n"
        got = e.census(floors, "a\nb\nz\n", "a\nb\nc\n")
        self.assertEqual(got, {"cards": 300, "compiled": 150, "checked": 2})
        self.assertEqual(e.census(floors, "", "a\n")["checked"], 0)
        self.assertNotIn("checked", e.census(floors, None, "a\n"))
        self.assertEqual(e.cell("census", {"census": got}), "150 compiled, 2 checked")
        self.assertEqual(e.cell("census", {"census": {"compiled": 22372}}), "22,372 compiled")

    def test_bench_keeps_only_gated_rows_with_extra_rows_merged(self):
        b = e.bench(BASELINE, ["x@4"])
        self.assertEqual(b["rows"], {"t@4": 100.0, "l@4": 50.0, "x@4": 9.0})
        self.assertEqual(b["baseline"], "a" * 12)
        self.assertNotIn("drift_pct", b)

    def test_bench_with_a_regress_run_takes_its_deltas(self):
        b = e.bench(BASELINE, [], {"verdicts": [{"row": "t@4", "delta_pct": 1.23456}, {"row": "l@4", "delta_pct": None}]})
        self.assertEqual(b["drift_pct"], {"t@4": 1.235})
        self.assertEqual(b["against"], "run")


class History(unittest.TestCase):
    def row(self, date, t=100.0):
        base = dict(BASELINE, results=[{"bench": "t", "seats": 4, "instructions": t},
                                       {"bench": "l", "seats": 4, "instructions": 50.0}])
        return {"commit": date.replace("-", "") + "0" * 32, "date": date + "T10:00:00Z", "ledger": None,
                "mutants": None, "parity": None, "census": {"compiled": 1}, "bench": e.bench(base, []),
                "four_seat": None}

    def test_one_row_per_day_the_newest_wins(self):
        doc = e.load(None)
        e.put(doc, self.row("2026-12-06"))
        e.put(doc, self.row("2026-12-06", 101.0))
        e.put(doc, self.row("2026-12-07", 103.0))
        self.assertEqual([r["date"][:10] for r in doc["rows"]], ["2026-12-06", "2026-12-07"])
        self.assertEqual(doc["rows"][0]["bench"]["rows"]["t@4"], 101.0)

    def test_drift_is_against_the_previous_day(self):
        doc = e.load(None)
        e.put(doc, self.row("2026-12-06"))
        e.put(doc, self.row("2026-12-07", 103.0))
        self.assertEqual(doc["rows"][1]["bench"]["drift_pct"], {"l@4": 0.0, "t@4": 3.0})
        self.assertIn("+3.00% worst, 1 of 2 over 2%", e.cell("bench", doc["rows"][1]))

    def test_first_row_drifts_against_the_fallback(self):
        doc = e.put(e.load(None), self.row("2026-12-06", 99.0), lambda: {"bench": {"rows": {"t@4": 100.0}, "baseline": "b" * 12}})
        self.assertEqual(doc["rows"][0]["bench"]["drift_pct"], {"t@4": -1.0})
        self.assertEqual(doc["rows"][0]["bench"]["against"], "b" * 12)


class Page(unittest.TestCase):
    def test_unmeasured_numbers_say_so_never_zero(self):
        r = {"ledger": None, "mutants": None, "parity": None, "census": None, "bench": None, "four_seat": None}
        for name in e.ORDER:
            self.assertEqual(e.cell(name, r), e.UNMEASURED)

    def test_every_number_names_its_milestone(self):
        text = e.render(e.load(None))
        for name in e.ORDER:
            self.assertIn(f"| {e.TITLES[name]} | {e.MILESTONES[name]} |", text)
        self.assertIn("No rows yet", text)

    def test_section_replaces_only_between_the_markers(self):
        page = f"head\n{e.BEGIN}\nold\n{e.END}\ntail\n"
        self.assertEqual(e.splice(page, "new\n"), f"head\n{e.BEGIN}\n\nnew\n\n{e.END}\ntail\n")
        self.assertIsNone(e.splice("no markers\n", "new\n"))
        self.assertIsNone(e.splice(f"{e.END}\n{e.BEGIN}\n", "new\n"))

    def test_committed_page_is_fresh(self):
        with contextlib.redirect_stdout(io.StringIO()) as out:
            rc = e.main(["--check"])
        self.assertEqual(rc, 0, out.getvalue())


class Verbs(unittest.TestCase):
    def setUp(self):
        self.root = scratch()
        tree(self.root, gate_rows=["x@4"])

    def tearDown(self):
        shutil.rmtree(self.root, ignore_errors=True)

    def test_append_writes_history_and_page_then_check_passes(self):
        with contextlib.redirect_stdout(io.StringIO()):
            rc = e.main(["append", "--commit", "c" * 40, "--date", "2026-12-06T10:00:00Z"], root=self.root)
            self.assertEqual(rc, 0)
            self.assertEqual(e.main(["--check"], root=self.root), 0)
        with open(os.path.join(self.root, e.DATA_REL)) as f:
            doc = json.load(f)
        r = doc["rows"][0]
        self.assertEqual((r["ledger"]["proven"], r["ledger"]["ids"], r["ledger"]["partial"]), (2, 4, 1))
        self.assertEqual(r["census"], {"cards": 300, "compiled": 150})
        self.assertIsNone(r["mutants"])
        self.assertEqual(sorted(r["bench"]["rows"]), ["l@4", "t@4", "x@4"])
        with open(os.path.join(self.root, e.PAGE_REL)) as f:
            page = f.read()
        self.assertIn("2 of 4 (50.0%)", page)
        self.assertIn("150 compiled", page)
        self.assertTrue(page.startswith("# Compliance\n\nIntro.\n") and page.endswith("Tail.\n"))

    def test_live_shows_this_trees_ledger_and_leaves_the_history(self):
        page, data = os.path.join(self.root, e.PAGE_REL), os.path.join(self.root, e.DATA_REL)
        with contextlib.redirect_stdout(io.StringIO()):
            e.main(["append", "--commit", "c" * 40, "--date", "2026-12-06T10:00:00Z"], root=self.root)
            before = e.read(data)
            tsv = os.path.join(self.root, "new.tsv")
            with open(tsv, "w") as f:
                f.write(WIDE + "700.5\tfollows\th\tm\t1\t0\t0\t-\t-\ts\t-\n")
            self.assertEqual(e.main(["live", "--ledger", tsv, "--date", "2026-12-08T10:00:00Z"], root=self.root), 0)
            self.assertEqual(e.read(data), before)
            text = e.read(page)
            self.assertIn("On 2026-12-08: 3 proven (2 on an edge kill at a production site, 0 on fixture-only wrong engines, 1 on a switch-off or shared kill), 2 partial (1 on a shared wrong engine), 1 not-impl", text)
            self.assertIn("2 of 4 (50.0%)", text.split("### Trend")[1])
            self.assertNotIn("2026-12-08", text.split("### Trend")[1])
            # the same day as the newest row: the live numbers win
            e.main(["live", "--ledger", tsv, "--date", "2026-12-06T22:00:00Z"], root=self.root)
            self.assertIn("On 2026-12-06: 3 proven", e.read(page))

    def test_live_without_a_report_changes_nothing(self):
        page = os.path.join(self.root, e.PAGE_REL)
        before = e.read(page)
        with contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(e.main(["live", "--ledger", os.path.join(self.root, "none.tsv")], root=self.root), 1)
        self.assertEqual(e.read(page), before)

    def test_row_prints_one_json_line(self):
        with contextlib.redirect_stdout(io.StringIO()) as out:
            e.main(["row", "--commit", "c" * 40, "--date", "2026-12-06T10:00:00Z"], root=self.root)
        lines = out.getvalue().splitlines()
        self.assertEqual(len(lines), 1)
        self.assertEqual(json.loads(lines[0])["four_seat"], None)

    def test_nostall_file_fills_four_seat_and_a_missing_file_leaves_it_unmeasured(self):
        f = os.path.join(self.root, "nostall.json")
        with open(f, "w") as h:
            h.write('{"run":"evidence-nostall","games":400,"stalled":4,"deccap":0}\n')
        bad, empty = os.path.join(self.root, "bad.json"), os.path.join(self.root, "empty.json")
        for path, text in ((bad, '{"games": 4, "stal'), (empty, "")):
            with open(path, "w") as h:
                h.write(text)
        for path, want in ((f, {"games": 400, "stalled": 4, "deccap": 0}), (f + ".absent", None), (bad, None), (empty, None)):
            with contextlib.redirect_stdout(io.StringIO()) as out:
                e.main(["row", "--nostall", path, "--commit", "c" * 40, "--date", "2026-12-06T10:00:00Z"],
                       root=self.root)
            self.assertEqual(json.loads(out.getvalue())["four_seat"], want)

    def parity_of(self, *args):
        with contextlib.redirect_stdout(io.StringIO()) as out:
            e.main(["row", *args, "--commit", "c" * 40, "--date", "2026-12-09T10:00:00Z"], root=self.root)
        return json.loads(out.getvalue())["parity"]

    def test_parity_latest_is_read_by_default_and_an_absent_file_is_unmeasured(self):
        self.assertIsNone(self.parity_of())
        path = os.path.join(self.root, e.PARITY_REL)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w") as f:
            json.dump({"schema": 1, "date": "2026-12-01T00:00:00Z",
                       "all": {"games_compared": 8, "identical": 8, "games_excluded": 1}}, f)
        # an old run still counts: its date is stated, no number is dropped for age
        self.assertEqual(self.parity_of(), {"compared": 8, "first_difference": 0, "excluded": 1, "as_of": "2026-12-01"})

    def test_parity_flag_wins_over_the_committed_file(self):
        path = os.path.join(self.root, e.PARITY_REL)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w") as f:
            json.dump({"all": {"games_compared": 8, "identical": 8}}, f)
        mine = os.path.join(self.root, "mine.json")
        with open(mine, "w") as f:
            json.dump({"all": {"games_compared": 5, "identical": 4}}, f)
        self.assertEqual(self.parity_of("--parity", mine)["compared"], 5)

    def test_stale_page_fails_the_check(self):
        with contextlib.redirect_stdout(io.StringIO()):
            e.main(["page"], root=self.root)
            path = os.path.join(self.root, e.PAGE_REL)
            with open(path) as f:
                text = f.read()
            with open(path, "w") as f:
                f.write(text.replace("No rows yet", "edited"))
            self.assertEqual(e.main(["--check"], root=self.root), 1)

    def test_a_page_without_markers_is_refused(self):
        with contextlib.redirect_stdout(io.StringIO()):
            with open(os.path.join(self.root, e.PAGE_REL), "w") as f:
                f.write("# Compliance\n")
            self.assertEqual(e.main(["page"], root=self.root), 1)
            self.assertEqual(e.main(["append", "--commit", "c" * 40, "--date", "2026-12-06T10:00:00Z"], root=self.root), 1)
            self.assertEqual(e.main(["--check"], root=self.root), 1)


def lrow(date, proven=None, partial=None, not_impl=None, **more):
    led = {"proven": proven, "ids": 3329, "partial": partial, "not_impl": not_impl, **more}
    return {"commit": "c" * 40, "date": date + "T10:00:00Z", "ledger": {k: v for k, v in led.items() if v is not None}}


class Burndown(unittest.TestCase):
    SEEDS = [lrow("2026-11-29", partial=0, not_impl=2573), lrow("2026-12-01", 600, 90, 2055),
             lrow("2026-12-13", 1330, 400, 795)]

    def test_the_committed_seed_rows_are_the_three_of_the_issue(self):
        got = [(r["date"][:10], r["ledger"].get("partial"), r["ledger"].get("not_impl"))
               for r in e.load_seeds(os.path.join(ROOT, e.SEEDS_REL))]
        self.assertEqual(got, [("2026-11-29", 0, 2573), ("2026-12-01", 90, 2055), ("2026-12-13", 400, 795)])

    def test_series_merges_seeds_under_the_days_real_row(self):
        real = [lrow("2026-12-01", 611, 91, 2000), lrow("2026-12-12", 1299)]
        got = e.series(real, self.SEEDS)
        self.assertEqual([d for d, _ in got], ["2026-11-29", "2026-12-01", "2026-12-12", "2026-12-13"])
        self.assertEqual(got[1][1]["partial"], 91)

    def test_an_older_row_is_not_measured_not_zero(self):
        got = dict(e.series([lrow("2026-12-12", 1299)], []))
        self.assertIsNone(e.open_ids(got["2026-12-12"]))
        self.assertEqual(e.open_ids({"partial": 400, "not_impl": 795}), (400, 795))

    def test_newest_numbers_come_from_the_newest_row_that_has_them(self):
        text = e.render({"rows": [lrow("2026-12-12", 1299)]}, self.SEEDS)
        self.assertIn("1,330 proven", text)
        self.assertIn("400 partial", text)
        self.assertIn("795 not-impl", text)
        self.assertIn("On 2026-12-13:", text)

    def test_shared_partials_are_named_beside_partial(self):
        text = e.render({"rows": [lrow("2026-12-12", 1330, 400, 795, shared=60)]}, [])
        self.assertIn("400 partial (60 on a shared wrong engine)", text)

    def test_table_by_section_has_the_five_columns(self):
        sec = {"7": {"proven": 5, "partial": 2, "not_impl": 3, "na": 1, "deferred": 4}}
        text = e.render({"rows": [lrow("2026-12-12", 8, 2, 3, sections=sec)]}, [])
        self.assertIn("| Section | Proven | Partial | Not-impl | N/a | Deferred |", text)
        self.assertIn("| 7xx Additional rules | 5 | 2 | 3 | 1 | 4 |", text)

    def test_nine_sections_are_folded(self):
        # An open table of over five rows fails the docs check (docs/README.md "Folds").
        sec = {str(k): {"proven": k, "partial": 2, "not_impl": 3, "na": 1, "deferred": 4} for k in range(1, 10)}
        text = e.render({"rows": [lrow("2026-12-12", 8, 2, 3, sections=sec)]}, [])
        self.assertIn("<details>\n<summary>By CR section: 9 rows</summary>\n\n| Section |", text)

    def test_no_section_split_says_not_measured(self):
        text = e.render({"rows": [lrow("2026-12-12", 8, 2, 3)]}, [])
        self.assertIn(f"By section: {e.UNMEASURED}", text)

    def test_figure_is_colour_svg_with_light_and_dark_and_the_mark(self):
        svg = e.burndown_svg(e.series([lrow("2026-12-12", 1299)], self.SEEDS))
        self.assertTrue(svg.startswith("<svg"))
        self.assertIn("prefers-color-scheme: dark", svg)
        self.assertNotIn("monospace", svg)
        self.assertIn("2026-12-08", svg)
        self.assertIn("one kill began to count for one id", svg)
        self.assertIn("<polygon", svg)  # stacked areas
        self.assertIn("not-impl: 2,573", svg)  # a figure title carries the number it draws

    def test_figure_numbers_are_the_rows(self):
        svg = e.burndown_svg(e.series([], self.SEEDS))
        for n in ("600", "1,330", "400", "795", "2,055"):
            self.assertIn(n, svg)
        self.assertNotIn("1,299", svg)

    def test_stale_note_after_three_days(self):
        rows = [lrow("2026-12-12", 1)]
        self.assertEqual(e.stale_note(rows, "2026-12-15"), "")
        note = e.stale_note(rows, "2026-12-16")
        self.assertIn("4 days old", note)
        self.assertIn("2026-12-12", note)
        self.assertEqual(e.stale_note([], "2026-12-16"), "")

    def test_append_writes_the_figure_and_check_covers_it(self):
        root = scratch()
        try:
            tree(root, gate_rows=["x@4"])
            with contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(e.main(["append", "--commit", "c" * 40, "--date", "2026-12-06T10:00:00Z"], root=root), 0)
                self.assertEqual(e.main(["--check"], root=root), 0)
            fig = os.path.join(root, e.FIGURE_REL)
            self.assertTrue(os.path.exists(fig))
            with open(fig, "w") as f:
                f.write("stale")
            with contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(e.main(["--check"], root=root), 1)
        finally:
            shutil.rmtree(root, ignore_errors=True)


if __name__ == "__main__":
    unittest.main()
