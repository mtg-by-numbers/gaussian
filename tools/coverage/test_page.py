"""Unit tests for tools/coverage/page.py and coverage.py row/page/--check.

  python3 -m unittest tools/coverage/test_page.py
"""

import contextlib
import io
import json
import os
import shutil
import sys
import unittest
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import coverage as cov  # noqa: E402
import page as cov_page  # noqa: E402


class WorkspaceTempDir:
    """Context manager creating a temporary directory under .spike/ (never /tmp)."""

    def __init__(self, tag):
        self._base = cov.ROOT / ".spike"
        self._path = self._base / f"test-cov-page-{tag}-{os.getpid()}"

    def __enter__(self):
        self._base.mkdir(parents=True, exist_ok=True)
        if self._path.exists():
            shutil.rmtree(self._path)
        self._path.mkdir(parents=True, exist_ok=True)
        return self._path

    def __exit__(self, exc_type, exc, tb):
        if self._path.exists():
            shutil.rmtree(self._path)


def _sample_summary(
    commit,
    date,
    core_cov=100,
    games_status="ok",
    n_uncovered=7,
    ever=None,
    lost=None,
):
    crates = {
        "gx-core": [core_cov, 200],
        "gx-prog": [40, 80],
        "gx-scenario": [50, 100],
        "gx-state": [60, 100],
        "gx-view": [30, 60],
    }
    games_crates = (
        {
            "gx-core": [core_cov - 10, 200],
            "gx-prog": [30, 80],
            "gx-state": [50, 100],
            "gx-view": [25, 60],
        }
        if games_status == "ok"
        else {}
    )
    top_uncovered = [
        {
            "covered": i,
            "path": f"crates/gx-core/src/mod_{i:02d}/part_{i:02d}.rs",
            "total": 40 + (n_uncovered - i) * 5,
            "uncovered": 40 + (n_uncovered - i) * 5 - i,
        }
        for i in range(n_uncovered)
    ]
    out = {
        "schema": 1,
        "commit": commit,
        "date": date,
        "inputs": {
            "games": {"crates": games_crates, "status": games_status},
            "scenarios": {"crates": crates, "status": "ok"},
        },
        "crates": crates,
        "files": {},
        "top_uncovered": top_uncovered,
    }
    if ever is not None:
        out["ever"] = ever
    if lost is not None:
        out["lost"] = lost
    return out


class RowHistoryTests(unittest.TestCase):
    def test_row_append_replace_and_sort(self):
        with WorkspaceTempDir("row-upsert") as tmp:
            data_path = tmp / "coverage.json"
            s_later = tmp / "s2.json"
            s_earlier = tmp / "s1.json"
            s_replace = tmp / "s2b.json"

            sha1 = "1" * 40
            sha2 = "2" * 40
            s_later.write_text(json.dumps(_sample_summary(sha2, "2026-12-02T10:00:00Z", core_cov=110, n_uncovered=15)), encoding="utf-8")
            s_earlier.write_text(json.dumps(_sample_summary(sha1, "2026-12-01T10:00:00Z", core_cov=100, n_uncovered=12)), encoding="utf-8")
            s_replace.write_text(json.dumps(_sample_summary(sha2, "2026-12-02T10:00:00Z", core_cov=135, n_uncovered=12)), encoding="utf-8")

            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                self.assertEqual(cov.main(["row", "--summary", str(s_later), "--data", str(data_path)]), 0)
                self.assertEqual(cov.main(["row", "--summary", str(s_earlier), "--data", str(data_path)]), 0)
                self.assertEqual(cov.main(["row", "--summary", str(s_replace), "--data", str(data_path)]), 0)

            loaded = json.loads(data_path.read_text(encoding="utf-8"))
            self.assertEqual(loaded["schema"], 1)
            self.assertEqual(loaded["doc"], cov_page.HISTORY_DOC)
            self.assertEqual([r["commit"] for r in loaded["rows"]], [sha1, sha2])
            self.assertEqual(loaded["rows"][1]["crates"]["gx-core"], [135, 200])
            self.assertIsNone(loaded["rows"][0]["ever"])
            self.assertIsNone(loaded["rows"][0]["lost"])
            self.assertEqual(len(loaded["rows"][0]["top_uncovered"]), 10)
            self.assertEqual(len(loaded["rows"][1]["top_uncovered"]), 10)
            self.assertIn("appended row", buf.getvalue())
            self.assertIn("replaced row", buf.getvalue())

    def test_row_size_stays_under_2kb(self):
        summary = _sample_summary(
            "a" * 40,
            "2026-12-02T08:00:00Z",
            core_cov=180,
            games_status="ok",
            n_uncovered=20,
        )
        # Add realistic extra workspace crates to stress-test the 2 KB cap.
        for extra in ("gx-alloc", "gx-blob", "gx-compile", "gx-front", "gx-ir", "gx-log"):
            summary["crates"][extra] = [100, 200]
            summary["inputs"]["scenarios"]["crates"][extra] = [100, 200]
            summary["inputs"]["games"]["crates"][extra] = [90, 200]
        row = cov_page.row_from_summary(summary)
        encoded = json.dumps(row, sort_keys=True, separators=(",", ":")).encode("utf-8")
        self.assertLess(len(encoded), cov_page.ROW_MAX_BYTES)
        self.assertEqual(len(row["top_uncovered"]), 10)


class EmptyStatePageTests(unittest.TestCase):
    def test_empty_state_has_notice_mermaid_and_no_charts(self):
        with WorkspaceTempDir("empty-page") as tmp:
            data_path = tmp / "coverage.json"
            page_path = tmp / "coverage.md"
            img_dir = tmp / "img"
            data_path.write_text(cov_page.dump_history(cov_page.empty_history()), encoding="utf-8")

            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                rc = cov.main(["page", "--data", str(data_path), "--page", str(page_path), "--img-dir", str(img_dir)])
            self.assertEqual(rc, 0)
            text = page_path.read_text(encoding="utf-8")
            self.assertIn("No coverage row yet: the pins workflow writes the first one after this lands", text)
            self.assertNotIn("<div class=\"stats\">", text)
            self.assertNotIn("coverage-by-crate.svg", text)
            self.assertNotIn("coverage-trend.svg", text)
            self.assertIn("```mermaid", text)
            self.assertIn(":::key", text)
            self.assertNotIn("classDef", text)
            self.assertFalse((img_dir / cov_page.BY_CRATE_SVG).exists())
            self.assertFalse((img_dir / cov_page.TREND_SVG).exists())


class MultiRowPageTests(unittest.TestCase):
    def test_two_row_fixture_tiles_fold_skipped_input_and_mermaid(self):
        with WorkspaceTempDir("two-row") as tmp:
            data_path = tmp / "coverage.json"
            page_path = tmp / "coverage.md"
            img_dir = tmp / "img"

            sha1 = "a1" * 20
            sha2 = "b2" * 20
            s1 = tmp / "s1.json"
            s2 = tmp / "s2.json"
            s1.write_text(
                json.dumps(_sample_summary(sha1, "2026-12-01T08:00:00Z", core_cov=100, games_status="ok", n_uncovered=7)),
                encoding="utf-8",
            )
            s2.write_text(
                json.dumps(_sample_summary(sha2, "2026-12-02T08:00:00Z", core_cov=125, games_status="skipped", n_uncovered=7)),
                encoding="utf-8",
            )

            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                self.assertEqual(cov.main(["row", "--summary", str(s1), "--data", str(data_path)]), 0)
                self.assertEqual(cov.main(["row", "--summary", str(s2), "--data", str(data_path)]), 0)
                self.assertEqual(
                    cov.main(["page", "--data", str(data_path), "--page", str(page_path), "--img-dir", str(img_dir)]),
                    0,
                )

            text = page_path.read_text(encoding="utf-8")
            # Four stat tiles: engine sum = 125 + 40 + 60 + 30 = 255 (delta +25 from 230)
            self.assertIn('<div class="stats">', text)
            self.assertEqual(text.count('<a class="stat"'), 4)
            self.assertIn("Engine lines covered", text)
            self.assertIn('<span class="stat-v">255</span>', text)
            self.assertIn(f"+25 since <code>{sha1[:7]}</code>", text)
            self.assertIn("Ever covered", text)
            self.assertIn("Lost coverage", text)
            self.assertIn("Crates measured", text)

            # Both SVG charts written and linked
            by_crate = img_dir / cov_page.BY_CRATE_SVG
            trend = img_dir / cov_page.TREND_SVG
            self.assertTrue(by_crate.is_file())
            self.assertTrue(trend.is_file())
            self.assertIn("![Line coverage by crate and input](img/coverage-by-crate.svg)", text)
            self.assertIn("![Covered lines per engine crate](img/coverage-trend.svg)", text)
            self.assertIn("<svg", by_crate.read_text(encoding="utf-8"))
            self.assertIn("gx-core", by_crate.read_text(encoding="utf-8"))
            self.assertIn("<svg", trend.read_text(encoding="utf-8"))
            self.assertIn("gx-state", trend.read_text(encoding="utf-8"))

            # Fold over 5 rows, with <details> and <summary> on separate lines
            self.assertIn("## Biggest uncovered areas", text)
            self.assertIn("<details>\n<summary>Full numbers: biggest uncovered files, 7 rows</summary>", text)

            # Skipped input called out plainly
            self.assertIn("## Inputs", text)
            self.assertIn("Input `games` was skipped", text)

            # Pipeline Mermaid block with one :::key node and no classDef
            self.assertIn("## How it is measured", text)
            self.assertIn("```mermaid", text)
            self.assertEqual(text.count(":::key"), 1)
            self.assertNotIn("classDef", text)

            # Deterministic on second generation
            first_bytes = page_path.read_bytes()
            with contextlib.redirect_stdout(io.StringIO()):
                cov.main(["page", "--data", str(data_path), "--page", str(page_path), "--img-dir", str(img_dir)])
            self.assertEqual(page_path.read_bytes(), first_bytes)

    def test_small_uncovered_table_stays_open(self):
        with WorkspaceTempDir("small-table") as tmp:
            data_path = tmp / "coverage.json"
            page_path = tmp / "coverage.md"
            img_dir = tmp / "img"
            s1 = tmp / "s1.json"
            s1.write_text(
                json.dumps(_sample_summary("c" * 40, "2026-12-02T08:00:00Z", n_uncovered=3, ever=250, lost=4)),
                encoding="utf-8",
            )
            with contextlib.redirect_stdout(io.StringIO()):
                cov.main(["row", "--summary", str(s1), "--data", str(data_path)])
                cov.main(["page", "--data", str(data_path), "--page", str(page_path), "--img-dir", str(img_dir)])
            text = page_path.read_text(encoding="utf-8")
            self.assertNotIn("<details>", text)
            self.assertIn('<span class="stat-v">250</span>', text)
            self.assertIn('<span class="stat-v">4</span>', text)


class CheckCommandTests(unittest.TestCase):
    def test_check_passes_then_fails_after_hand_edit_on_page_or_chart(self):
        with WorkspaceTempDir("check-cmd") as tmp:
            data_path = tmp / "coverage.json"
            page_path = tmp / "coverage.md"
            img_dir = tmp / "img"
            s1 = tmp / "s1.json"
            s1.write_text(
                json.dumps(_sample_summary("d" * 40, "2026-12-02T08:00:00Z", n_uncovered=6)),
                encoding="utf-8",
            )

            with mock.patch.dict(os.environ, {"GX_COVERAGE_DATA": str(data_path)}):
                with contextlib.redirect_stdout(io.StringIO()):
                    self.assertEqual(cov.main(["row", "--summary", str(s1)]), 0)
                    self.assertEqual(cov.main(["page", "--page", str(page_path), "--img-dir", str(img_dir)]), 0)
                    self.assertEqual(cov.main(["--check", "--page", str(page_path), "--img-dir", str(img_dir)]), 0)

                # Hand edit docs/coverage.md -> --check fails
                orig_page = page_path.read_text(encoding="utf-8")
                page_path.write_text(orig_page + "\nhand edit\n", encoding="utf-8")
                out = io.StringIO()
                with contextlib.redirect_stdout(out):
                    rc = cov.main(["--check", "--page", str(page_path), "--img-dir", str(img_dir)])
                self.assertEqual(rc, 1)
                self.assertIn("is stale", out.getvalue())

                # Restore page, hand edit a chart -> --check fails
                page_path.write_text(orig_page, encoding="utf-8")
                chart = img_dir / cov_page.BY_CRATE_SVG
                chart.write_text(chart.read_text(encoding="utf-8") + "<!-- edit -->", encoding="utf-8")
                out = io.StringIO()
                with contextlib.redirect_stdout(out):
                    rc = cov.main(["--check", "--page", str(page_path), "--img-dir", str(img_dir)])
                self.assertEqual(rc, 1)
                self.assertIn(cov_page.BY_CRATE_SVG, out.getvalue())


if __name__ == "__main__":
    unittest.main()
