"""Unit tests for tools/coverage/mutants.py and `coverage.py mutants`.

  python3 -I -m unittest tools/coverage/test_mutants.py
"""

import contextlib
import io
import json
import os
import shutil
import sys
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import coverage as cov  # noqa: E402
import mutants as cov_mutants  # noqa: E402

FIXTURE_LCOV = HERE / "fixtures" / "sample.lcov"
FIXTURE_MISSED = HERE / "fixtures" / "sample.missed.txt"
SYNTH_ROOT = Path("/repo")


class WorkspaceTempDir:
    """Context manager creating a temporary directory under .spike/ (never /tmp)."""

    def __init__(self, tag):
        self._base = cov.ROOT / ".spike"
        self._path = self._base / f"test-mutants-{tag}-{os.getpid()}"

    def __enter__(self):
        self._base.mkdir(parents=True, exist_ok=True)
        if self._path.exists():
            shutil.rmtree(self._path)
        self._path.mkdir(parents=True, exist_ok=True)
        return self._path

    def __exit__(self, exc_type, exc, tb):
        if self._path.exists():
            shutil.rmtree(self._path)


class ParseMissedTests(unittest.TestCase):
    def test_parses_fixture_lines_including_real_cargo_mutants_format(self):
        text = FIXTURE_MISSED.read_text(encoding="utf-8")
        rows = cov_mutants.parse_missed(text, root=SYNTH_ROOT)
        self.assertEqual(len(rows), 6)
        # First line is a real cargo-mutants 27.1.0 missed.txt line.
        self.assertEqual(
            rows[0],
            {
                "path": "crates/gx-core/src/act.rs",
                "line": 468,
                "col": 21,
                "description": "replace && with || in commit_body",
            },
        )
        # Description containing "::" must remain intact.
        self.assertEqual(
            rows[4],
            {
                "path": "crates/gx-view/src/delta.rs",
                "line": 20,
                "col": 15,
                "description": "delete match arm Kind::Other in Delta::step",
            },
        )

    def test_normalizes_root_and_dot_slash_and_handles_edge_lines(self):
        text = (
            "\n"
            "/repo/crates/gx-core/src/alpha.rs:10:5: replace + with - in f\n"
            "./crates/gx-core/src/alpha.rs:83: replace == with != in g\n"
            "unparsed stray line\n"
        )
        rows = cov_mutants.parse_missed(text, root=SYNTH_ROOT)
        self.assertEqual(
            rows,
            [
                {
                    "path": "crates/gx-core/src/alpha.rs",
                    "line": 10,
                    "col": 5,
                    "description": "replace + with - in f",
                },
                {
                    "path": "crates/gx-core/src/alpha.rs",
                    "line": 83,
                    "col": None,
                    "description": "replace == with != in g",
                },
                {
                    "path": "",
                    "line": 0,
                    "col": None,
                    "description": "unparsed stray line",
                },
            ],
        )


class ClassifyTests(unittest.TestCase):
    def test_three_classes_on_fixture_lcov(self):
        parsed_lcov = cov.parse_lcov(
            FIXTURE_LCOV.read_text(encoding="utf-8"), root=SYNTH_ROOT
        )
        survivors = cov_mutants.parse_missed(
            FIXTURE_MISSED.read_text(encoding="utf-8"), root=SYNTH_ROOT
        )
        # Also include a line inside a file present in LCOV that has no DA record.
        survivors.append(
            {
                "path": "crates/gx-core/src/alpha.rs",
                "line": 999,
                "col": 1,
                "description": "replace + with - in const_expr",
            }
        )
        result = cov_mutants.classify_survivors(survivors, parsed_lcov)

        # sample.lcov:
        #   alpha.rs:10 -> 4 hits (reached); alpha.rs:84 -> 0 hits (unreached); alpha.rs:999 -> no DA (unknown)
        #   beta.rs:2   -> 0 + 3 = 3 hits across merged records (reached)
        #   delta.rs:20 -> 0 hits (unreached)
        #   act.rs:468  -> file not in sample.lcov (unknown)
        #   unlinked.rs -> file not in sample.lcov (unknown)
        self.assertEqual(
            result["counts"],
            {"unreached": 2, "reached": 2, "unknown": 3, "total": 7},
        )
        self.assertEqual(
            [(e["path"], e["line"]) for e in result["unreached"]],
            [
                ("crates/gx-core/src/alpha.rs", 84),
                ("crates/gx-view/src/delta.rs", 20),
            ],
        )
        self.assertEqual(
            [(e["path"], e["line"]) for e in result["reached"]],
            [
                ("crates/gx-core/src/alpha.rs", 10),
                ("crates/gx-core/src/sub/beta.rs", 2),
            ],
        )
        self.assertEqual(
            [(e["path"], e["line"]) for e in result["unknown"]],
            [
                ("crates/gx-core/src/act.rs", 468),
                ("crates/gx-core/src/alpha.rs", 999),
                ("crates/gx-other/src/unlinked.rs", 7),
            ],
        )

        report = cov_mutants.format_report(result)
        self.assertIn(
            "mutants-coverage: 2 unreached, 2 reached not asserted, 3 unknown\n",
            report,
        )
        self.assertIn(
            "mutants-coverage: unreached (2):\n"
            "  crates/gx-core/src/alpha.rs:\n"
            "    L84: replace == with != in alpha_branch\n"
            "  crates/gx-view/src/delta.rs:\n"
            "    L20: delete match arm Kind::Other in Delta::step\n",
            report,
        )
        self.assertIn(
            "mutants-coverage: reached not asserted (2):\n"
            "  crates/gx-core/src/alpha.rs:\n"
            "    L10: replace + with - in alpha_entry\n"
            "  crates/gx-core/src/sub/beta.rs:\n"
            "    L2: delete ! in beta_merged\n",
            report,
        )
        self.assertIn(
            "mutants-coverage: unknown (3):\n"
            "  crates/gx-core/src/act.rs:\n"
            "    L468: replace && with || in commit_body\n",
            report,
        )

    def test_empty_missed_file(self):
        with WorkspaceTempDir("empty") as tmp:
            lcov_path = tmp / "all.lcov"
            lcov_path.write_text(
                FIXTURE_LCOV.read_text(encoding="utf-8"), encoding="utf-8"
            )
            missed_path = tmp / "missed.txt"
            missed_path.write_text("", encoding="utf-8")

            parser = cov.build_parser()
            args = parser.parse_args(
                ["mutants", "--missed", str(missed_path), "--lcov", str(lcov_path)]
            )
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                rc = cov.cmd_mutants(args, root=SYNTH_ROOT)

            self.assertEqual(rc, 0)
            out = buf.getvalue()
            self.assertIn(
                "mutants-coverage: 0 unreached, 0 reached not asserted, 0 unknown\n",
                out,
            )
            out_json = tmp / "mutants-coverage.json"
            self.assertTrue(out_json.is_file())
            doc = json.loads(out_json.read_text(encoding="utf-8"))
            self.assertEqual(
                doc["counts"],
                {"reached": 0, "total": 0, "unknown": 0, "unreached": 0},
            )
            self.assertEqual(doc["unreached"], [])
            self.assertEqual(doc["reached"], [])
            self.assertEqual(doc["unknown"], [])


class DiscoveryAndCliTests(unittest.TestCase):
    def test_default_lcov_picks_newest_and_writes_json_beside_it(self):
        with WorkspaceTempDir("newest") as tmp:
            old_dir = tmp / "target" / "coverage" / "aaaaaaaaaa"
            new_dir = tmp / "target" / "coverage" / "bbbbbbbbbb"
            old_dir.mkdir(parents=True)
            new_dir.mkdir(parents=True)

            # Older LCOV has alpha.rs:84 covered; newer LCOV has alpha.rs:84 uncovered.
            old_lcov = old_dir / "all.lcov"
            old_lcov.write_text(
                f"SF:{tmp.as_posix()}/crates/gx-core/src/alpha.rs\n"
                "DA:84,5\n"
                "end_of_record\n",
                encoding="utf-8",
            )
            new_lcov = new_dir / "all.lcov"
            new_lcov.write_text(
                f"SF:{tmp.as_posix()}/crates/gx-core/src/alpha.rs\n"
                "DA:84,0\n"
                "end_of_record\n",
                encoding="utf-8",
            )
            os.utime(old_lcov, (1_700_000_000, 1_700_000_000))
            os.utime(new_lcov, (1_700_000_100, 1_700_000_100))

            missed_path = tmp / "missed.txt"
            missed_path.write_text(
                "crates/gx-core/src/alpha.rs:84:12: replace == with != in alpha_branch\n",
                encoding="utf-8",
            )

            parser = cov.build_parser()
            args = parser.parse_args(["mutants", "--missed", str(missed_path)])
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                rc = cov.cmd_mutants(args, root=tmp)

            self.assertEqual(rc, 0)
            self.assertIn(
                "mutants-coverage: 1 unreached, 0 reached not asserted, 0 unknown\n",
                buf.getvalue(),
            )
            self.assertFalse((old_dir / "mutants-coverage.json").exists())
            out_json = new_dir / "mutants-coverage.json"
            self.assertTrue(out_json.is_file())
            doc = json.loads(out_json.read_text(encoding="utf-8"))
            self.assertEqual(doc["lcov"], "target/coverage/bbbbbbbbbb/all.lcov")
            self.assertEqual(doc["counts"]["unreached"], 1)
            self.assertEqual(doc["unreached"][0]["line"], 84)

    def test_missing_lcov_returns_nonzero(self):
        with WorkspaceTempDir("missing-lcov") as tmp:
            missed_path = tmp / "missed.txt"
            missed_path.write_text("", encoding="utf-8")
            parser = cov.build_parser()
            args = parser.parse_args(["mutants", "--missed", str(missed_path)])
            err = io.StringIO()
            with contextlib.redirect_stderr(err):
                rc = cov.cmd_mutants(args, root=tmp)
            self.assertEqual(rc, 1)
            self.assertIn("no all.lcov found", err.getvalue())


if __name__ == "__main__":
    unittest.main()
