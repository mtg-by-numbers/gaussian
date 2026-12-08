#!/usr/bin/env python3
"""Tests for tools/analytics/proving.py: rates, empty inputs, --check, and append.

    python3 -I -m unittest tools/analytics/test_proving.py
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
FIXTURES = os.path.join(HERE, "fixtures", "proving")
SPIKE = os.path.join(ROOT, ".spike")

sys.path.insert(0, HERE)
import proving as p  # noqa: E402


def make_scratch():
    os.makedirs(SPIKE, exist_ok=True)
    return tempfile.mkdtemp(prefix="proving-test-", dir=SPIKE)


class RatesFromFixture(unittest.TestCase):
    def setUp(self):
        self.data = p.read_strength(os.path.join(FIXTURES, "strength.json"))
        self.rows = self.data["rows"]

    def test_seven_day_window_and_rates(self):
        recent = p.recent_rows(self.rows)
        # Latest date is 2026-12-01T12:00:00Z; rows from 2026-11-28..12-01 are in window (5 rows, 1 skip).
        self.assertEqual(len(recent), 5)
        rates = p.compute_rates(recent)
        self.assertEqual((rates["merges"], rates["red_merges"]), (4, 3))
        self.assertAlmostEqual(rates["red_first_rate"], 75.0, places=1)
        self.assertEqual((rates["red"], rates["absent"], rates["vacuous"], rates["total"]), (6, 4, 2, 12))
        self.assertAlmostEqual(rates["vacuous_rate"], 100.0 * 2 / 12, places=3)
        self.assertAlmostEqual(rates["happy_path_rate"], 100.0 * 4 / 12, places=3)

    def test_weekly_series_buckets_by_iso_week(self):
        labels, series = p.weekly_series(self.rows)
        self.assertEqual(labels, ["2026-W47", "2026-W48", "2026-W49"])
        self.assertEqual(series["red-first"], [50.0, 100.0, 66.7])
        self.assertEqual(series["vacuous"], [40.0, 25.0, 12.5])
        self.assertEqual(series["happy-path-only"], [40.0, 25.0, 37.5])

    def test_rendered_page_and_svg_from_fixtures(self):
        tmp = make_scratch()
        self.addCleanup(shutil.rmtree, tmp, True)
        dst_s = os.path.join(tmp, p.STRENGTH_REL)
        os.makedirs(os.path.dirname(dst_s), exist_ok=True)
        shutil.copy(os.path.join(FIXTURES, "strength.json"), dst_s)
        dst_v = os.path.join(tmp, p.SURVIVORS_REL)
        os.makedirs(os.path.dirname(dst_v), exist_ok=True)
        shutil.copy(os.path.join(FIXTURES, "mutants-survivors.tsv"), dst_v)
        mut_dir = os.path.join(tmp, p.MUTANTS_DIR_REL)
        os.makedirs(mut_dir, exist_ok=True)
        with open(os.path.join(mut_dir, "sample.rs"), "w", encoding="utf-8") as fh:
            fh.write(
                'pub const ALL: &[(M, &[&str])] = &[\n'
                '    (M::Alpha, &["100.1"]),\n'
                '    (M::Beta, &["100.2"]),\n'
                '];\n'
                'pub const SCOPED: &[(M, &[&str], &[&str])] = &[(\n'
                '    M::Gamma,\n'
                '    &["100.3"],\n'
                '    &["case-one"],\n'
                ')];\n'
            )
        scn_dir = os.path.join(tmp, p.SCENARIOS_REL, "100")
        os.makedirs(scn_dir, exist_ok=True)
        for name in ("a.scn", "b.scn", "c.scn"):
            with open(os.path.join(scn_dir, name), "w", encoding="utf-8") as fh:
                fh.write("scenario test\n")

        out = p.write_page(tmp)
        md = out[os.path.join(tmp, p.PAGE_REL)]
        svg = out[os.path.join(tmp, p.TREND_SVG_REL)]

        self.assertIn("75.0%", md)
        self.assertIn("16.7%", md)
        self.assertIn("33.3%", md)
        self.assertIn("9 / 120", md)
        self.assertIn('<span class="stat-q">Scoped mutant rows</span><span class="stat-v">1</span>', md)
        self.assertIn('<span class="stat-q">Scenarios in corpus</span><span class="stat-v">3</span>', md)
        self.assertIn("<summary>Full numbers: per-merge red-first results, 7 rows</summary>", md)
        self.assertIn("<summary>Full numbers: production mutant survivors by file, 6 rows</summary>", md)
        self.assertIn("Weekly proof strength rates", svg)
        self.assertIn("2026-W49", svg)
        self.assertNotIn(p.NO_DATA, svg)


class MeasuredRates(unittest.TestCase):
    """A rate divides by the scenarios the check measured, never by the ones it could not."""

    def setUp(self):
        self.data = p.read_strength(os.path.join(FIXTURES, "strength-unrevertable.json"))

    def test_vacuous_rate_divides_by_measured_scenarios(self):
        rates = p.compute_rates(self.data["rows"])
        self.assertEqual(rates["vacuous_rate"], 50.0)
        self.assertEqual(rates["measured"], 2)

    def test_every_scenario_share_divides_by_measured_and_unmeasured_does_not(self):
        rates = p.compute_rates(self.data["rows"])
        self.assertEqual((rates["red"], rates["absent"], rates["vacuous"], rates["unrevertable"]),
                         (1, 0, 1, 8))
        self.assertEqual(rates["happy_path_rate"], 0.0)
        self.assertEqual(rates["red_scenario_rate"], 50.0)
        self.assertEqual(rates["total"], 10)
        self.assertEqual(rates["unrevertable_rate"], 80.0)

    def test_all_unrevertable_leaves_no_measured_share(self):
        row = p.normalize_row({"commit": "a" * 40, "date": "2026-12-02T09:00:00Z",
                               "counts": {"unrevertable": 4}, "verdict": "unrevertable"})
        rates = p.compute_rates([row])
        self.assertEqual(rates["measured"], 0)
        self.assertIsNone(rates["vacuous_rate"])
        self.assertIsNone(rates["happy_path_rate"])
        self.assertIsNone(rates["red_scenario_rate"])
        self.assertEqual(rates["unrevertable_rate"], 100.0)

    def test_partial_counts_get_their_own_keys_and_no_numerator(self):
        row = p.normalize_row({
            "commit": "a" * 40,
            "date": "2026-12-02T09:00:00Z",
            "counts": {"red": 1, "absent": 0, "vacuous": 0, "unrevertable": 0,
                       "vacuous_partial": 3, "absent_partial": 2},
        })
        self.assertEqual((row["vacuous_partial"], row["absent_partial"]), (3, 2))
        rates = p.compute_rates([row])
        self.assertEqual((rates["vacuous_partial"], rates["absent_partial"]), (3, 2))
        self.assertEqual(rates["measured"], 1)
        self.assertEqual(rates["vacuous_rate"], 0.0)
        self.assertEqual(rates["happy_path_rate"], 0.0)
        self.assertEqual(rates["red_scenario_rate"], 100.0)

    def test_no_partial_keys_when_no_row_carries_them(self):
        rates = p.compute_rates(self.data["rows"])
        self.assertNotIn("vacuous_partial", rates)
        self.assertNotIn("absent_partial", rates)


class RowKinds(unittest.TestCase):
    """A row's kind comes from its skip reason; a reasonless old row is unknown, never guessed."""

    def row(self, **raw):
        base = {"commit": "a" * 40, "date": "2026-12-01T09:00:00Z", "pr": 1}
        base.update(raw)
        return p.normalize_row(base)

    def test_each_skip_reason_maps_to_its_kind(self):
        cases = [
            ("no new or changed scenario", p.NO_SCENARIO),
            ("no production change (scenario-only; its proof is the mutant)", p.SCENARIO_ONLY),
            ("some other reason", p.OTHER_SKIP),
        ]
        for reason, kind in cases:
            got = self.row(verdict="skip", skip=reason)
            self.assertEqual(got["kind"], kind, reason)
            self.assertEqual(got["verdict"], "skip")

    def test_a_row_with_counts_is_measured_and_a_reasonless_old_row_is_unknown(self):
        got = self.row(counts={"red": 1, "absent": 0, "vacuous": 0, "unrevertable": 0})
        self.assertEqual(got["kind"], p.MEASURED)
        # Both shapes of a row recorded before the reason was kept.
        self.assertEqual(self.row(verdict="skip")["kind"], p.UNKNOWN)
        self.assertEqual(self.row()["kind"], p.UNKNOWN)

    def test_kind_survives_dump_and_read(self):
        dumped = p.dump_strength({"rows": [self.row(verdict="skip", skip="no new or changed scenario")]})
        self.assertIn('"kind": "no-scenario"', dumped)
        self.assertIn('"kind": "no-scenario"', json.dumps(self.row(kind=p.NO_SCENARIO)))


class KindsOnThePage(unittest.TestCase):
    """The two new tiles count the scenarios and merges the check did not measure."""

    ROWS = [
        {"commit": "a" * 40, "date": "2026-12-02T09:00:00Z", "pr": 1,
         "counts": {"red": 1, "absent": 0, "vacuous": 1, "unrevertable": 8}},
        {"commit": "b" * 40, "date": "2026-12-02T08:00:00Z", "pr": 2,
         "verdict": "skip", "skip": "no new or changed scenario"},
        {"commit": "c" * 40, "date": "2026-12-02T07:00:00Z", "pr": 3, "verdict": "skip"},
        {"commit": "d" * 40, "date": "2026-11-01T07:00:00Z", "pr": 4,
         "verdict": "skip", "skip": "no production change (scenario-only; its proof is the mutant)"},
    ]

    def page(self):
        tmp = make_scratch()
        self.addCleanup(shutil.rmtree, tmp, True)
        path = os.path.join(tmp, p.STRENGTH_REL)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w", encoding="utf-8") as fh:
            json.dump({"schema": 1, "rows": self.ROWS}, fh)
        return p.generate(tmp)[os.path.join(tmp, p.PAGE_REL)]

    def test_measured_and_unmeasured_tiles(self):
        md = self.page()
        self.assertIn('<span class="stat-q">Vacuous rate</span>'
                      '<span class="stat-v">50.0%</span>'
                      '<span class="stat-u">1 of 2 measured scenarios, last 7 days</span>', md)
        self.assertIn('<span class="stat-q">Unmeasured (unrevertable)</span>'
                      '<span class="stat-v">80.0%</span>'
                      '<span class="stat-u">8 of 10 recorded scenarios, last 7 days</span>', md)

    def test_no_scenario_tile_counts_named_skips_only(self):
        md = self.page()
        self.assertIn('<span class="stat-q">Production changes with no scenario</span>'
                      '<span class="stat-v">1</span>'
                      '<span class="stat-u">of 3 recorded merges (1 unknown), last 7 days</span>', md)

    def test_per_merge_table_has_a_kind_column(self):
        md = self.page()
        self.assertIn("| Verdict | Kind |", md)
        self.assertIn("| no-scenario |", md)
        self.assertIn("| unknown |", md)
        self.assertIn("| scenario-only |", md)


class NoInputState(unittest.TestCase):
    def test_missing_inputs_render_no_data_yet_never_zero(self):
        tmp = make_scratch()
        self.addCleanup(shutil.rmtree, tmp, True)
        out = p.generate(tmp)
        md = out[os.path.join(tmp, p.PAGE_REL)]
        svg = out[os.path.join(tmp, p.TREND_SVG_REL)]

        self.assertEqual(md.count(f'<span class="stat-v">{p.NO_DATA}</span>'), 8)
        self.assertNotIn('<span class="stat-v">0</span>', md)
        self.assertNotIn('<span class="stat-v">0.0%</span>', md)
        self.assertIn(f"Per-merge red-first history: {p.NO_DATA}.", md)
        self.assertIn(f"Latest production mutant sweep: {p.NO_DATA}.", md)
        self.assertIn(p.NO_DATA, svg)


class SurvivorsFormats(unittest.TestCase):
    def test_outcome_tsv_and_survivors_only_tsv(self):
        outcome_tsv = (
            "file\tline\toutcome\n"
            "crates/gx-core/src/act.rs\t10\tcaught\n"
            "crates/gx-core/src/act.rs\t20\tmissed\n"
            "crates/gx-core/src/exec.rs\t30\ttimeout\n"
        )
        got = p.parse_survivors(outcome_tsv)
        self.assertEqual((got["tried"], got["survived"]), (3, 1))
        self.assertEqual(got["by_file"], [("crates/gx-core/src/act.rs", 1, 2)])

        list_tsv = (
            "# tried=40\n"
            "file\tline\treplacement\n"
            "crates/gx-core/src/act.rs\t12\treplace + with -\n"
            "crates/gx-core/src/act.rs\t44\tdelete match arm\n"
        )
        got2 = p.parse_survivors(list_tsv)
        self.assertEqual((got2["tried"], got2["survived"]), (40, 2))
        self.assertEqual(got2["by_file"], [("crates/gx-core/src/act.rs", 2, None)])


class UnknownSweeps(unittest.TestCase):
    """A sweep that failed or tested nothing leaves an empty TSV; it is no result."""

    def read(self, summary, tsv="file\tline\toperator\tshard\n"):
        tmp = make_scratch()
        self.addCleanup(shutil.rmtree, tmp, True)
        path = os.path.join(tmp, p.SURVIVORS_REL)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w", encoding="utf-8") as fh:
            fh.write(tsv)
        with open(os.path.join(os.path.dirname(path), p.SUMMARY_NAME), "w", encoding="utf-8") as fh:
            fh.write(summary)
        return tmp

    def test_baseline_failed_and_zero_tested_are_not_a_clean_sweep(self):
        for status, words in (("baseline-failed", "baseline failed"), ("none-tested", "no mutants tested")):
            tmp = self.read(f"status={status}\ntried=0\nsurvived=0\n")
            md = p.generate(tmp)[os.path.join(tmp, p.PAGE_REL)]
            self.assertNotIn("No production mutant survived", md)
            self.assertNotIn("0 / 0", md)
            self.assertIn(f"has no result: {words}", md)
            self.assertIn('<span class="stat-v">unknown</span>', md)

    def test_clean_sweep_propagates_tried(self):
        tmp = self.read("status=ok\ntried=30\nsurvived=0\n")
        got = p.read_survivors(os.path.join(tmp, p.SURVIVORS_REL))
        self.assertEqual((got["tried"], got["survived"]), (30, 0))
        md = p.generate(tmp)[os.path.join(tmp, p.PAGE_REL)]
        self.assertIn("No production mutant survived the latest sweep (30 tried).", md)


class CheckAndAppend(unittest.TestCase):
    def test_check_missing_fresh_and_stale(self):
        tmp = make_scratch()
        self.addCleanup(shutil.rmtree, tmp, True)

        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            rc = p.main(["--root", tmp, "--check"])
        self.assertEqual(rc, 1)
        self.assertIn("missing", buf.getvalue())

        with contextlib.redirect_stdout(io.StringIO()):
            rc = p.main(["--root", tmp, "page"])
        self.assertEqual(rc, 0)

        with contextlib.redirect_stdout(io.StringIO()):
            rc = p.main(["--root", tmp, "--check"])
        self.assertEqual(rc, 0)

        # Mutate the markdown page -> stale
        page_path = os.path.join(tmp, p.PAGE_REL)
        with open(page_path, "a", encoding="utf-8") as fh:
            fh.write("\nhand edit\n")
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            rc = p.main(["--root", tmp, "--check"])
        self.assertEqual(rc, 1)
        self.assertIn("proving.md is stale", buf.getvalue())

        # Restore page, mutate SVG -> stale
        with contextlib.redirect_stdout(io.StringIO()):
            p.main(["--root", tmp, "page"])
        svg_path = os.path.join(tmp, p.TREND_SVG_REL)
        with open(svg_path, "a", encoding="utf-8") as fh:
            fh.write("<!-- stale -->\n")
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            rc = p.main(["--root", tmp, "--check"])
        self.assertEqual(rc, 0, "a chart is drawn by the pages workflow and never checked in (owner 12-08, B6)")

    def test_append_adds_sorted_and_keeps_existing_commit(self):
        tmp = make_scratch()
        self.addCleanup(shutil.rmtree, tmp, True)
        dst = os.path.join(tmp, p.STRENGTH_REL)
        os.makedirs(os.path.dirname(dst), exist_ok=True)
        shutil.copy(os.path.join(FIXTURES, "strength.json"), dst)

        # Append a new row dated 2026-11-25 (sorts between 2026-11-21 and 2026-11-28)
        with contextlib.redirect_stdout(io.StringIO()):
            rc = p.main(["--root", tmp, "append", "--row", os.path.join(FIXTURES, "row-new.json")])
        self.assertEqual(rc, 0)
        after_new = p.read_strength(dst)["rows"]
        self.assertEqual(len(after_new), 8)
        self.assertEqual(after_new[2]["commit"], "8" * 40)
        self.assertEqual((after_new[2]["red"], after_new[2]["pr"]), (2, 1015))

        # Append an existing commit (3333...) with different counts: existing row MUST stay unchanged
        with contextlib.redirect_stdout(io.StringIO()):
            rc = p.main(["--root", tmp, "append", "--row", os.path.join(FIXTURES, "row-existing.json")])
        self.assertEqual(rc, 0)
        after_dup = p.read_strength(dst)["rows"]
        self.assertEqual(len(after_dup), 8)
        kept = next(r for r in after_dup if r["commit"] == "3" * 40)
        self.assertEqual((kept["red"], kept["absent"], kept["vacuous"], kept["pr"]), (2, 1, 1, 1010))
        self.assertEqual(kept["date"], "2026-11-28T09:00:00+00:00")

        # Tie-breaking by commit when two rows share a merge date
        tie_row = os.path.join(tmp, "tie.json")
        with open(tie_row, "w", encoding="utf-8") as fh:
            json.dump({
                "head": "0" * 40,
                "date": "2026-12-01T12:00:00+00:00",
                "pr": 1016,
                "counts": {"red": 1, "absent": 0, "vacuous": 0, "unrevertable": 0, "total": 1},
                "verdict": "ok",
            }, fh)
        with contextlib.redirect_stdout(io.StringIO()):
            rc = p.main(["--root", tmp, "append", "--row", tie_row])
        self.assertEqual(rc, 0)
        rows_tie = p.read_strength(dst)["rows"]
        same_date = [r["commit"] for r in rows_tie if r["date"] == "2026-12-01T12:00:00+00:00"]
        self.assertEqual(same_date, ["0" * 40, "7" * 40])


class OrderRowsByInstant(unittest.TestCase):
    def test_offsets_sort_by_utc_instant(self):
        # 10:00+02:00 is 08:00Z, earlier than 09:00Z although it sorts later as text.
        rows = [
            {"commit": "a", "date": "2026-12-01T09:00:00Z"},
            {"commit": "b", "date": "2026-12-01T10:00:00+02:00"},
            {"commit": "c", "date": None},
            {"commit": "d", "date": "not a date"},
        ]
        got = [r["commit"] for r in p.order_rows(rows)]
        self.assertEqual(got, ["b", "a", "c", "d"])


if __name__ == "__main__":
    unittest.main()
