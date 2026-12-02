"""Unit tests for tools/coverage/ever.py and coverage.py ever/ratchet.

  python3 -m unittest tools/coverage/test_ever.py
"""

import contextlib
import gzip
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
import ever as cov_ever  # noqa: E402
import page as cov_page  # noqa: E402


class TargetTempDir:
    """Temporary directory under the repo's target/ directory (never /tmp)."""

    def __init__(self, tag):
        self._base = cov.ROOT / "target"
        self._path = self._base / f"test-cov-ever-{tag}-{os.getpid()}"

    def __enter__(self):
        self._base.mkdir(parents=True, exist_ok=True)
        if self._path.exists():
            shutil.rmtree(self._path)
        self._path.mkdir(parents=True, exist_ok=True)
        return self._path

    def __exit__(self, exc_type, exc, tb):
        if self._path.exists():
            shutil.rmtree(self._path)


def _write_file(root, rel_path, text):
    p = root / rel_path
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text(text, encoding="utf-8")
    return p


def _make_lcov(root, records):
    """Build LCOV text from {rel_path: [(lineno, hits), ...]}."""
    lines = []
    for rel_path in sorted(records):
        abs_path = (root / rel_path).as_posix()
        lines.append(f"SF:{abs_path}")
        for lineno, hits in records[rel_path]:
            lines.append(f"DA:{lineno},{hits}")
        lines.append("end_of_record")
    return "\n".join(lines) + "\n"


def _write_measurement(root, out_dir, commit, date, lcov_records):
    out_dir.mkdir(parents=True, exist_ok=True)
    lcov_text = _make_lcov(root, lcov_records)
    (out_dir / "all.lcov").write_text(lcov_text, encoding="utf-8")
    parsed = cov.parse_lcov(lcov_text, root=root)
    crates, files = cov.summarize_lines(parsed)
    summary = cov.build_summary(
        commit,
        date,
        {"scenarios": {"status": "ok", "crates": crates}},
        crates,
        files,
    )
    (out_dir / "summary.json").write_text(cov.dump_summary(summary), encoding="utf-8")


def _build_two_tree_fixture(tmp):
    """Create tree_a (commit A) and tree_b (commit B) covering move, edit, delete, and lost."""
    sha_a = "a" * 40
    sha_b = "b" * 40
    tree_a = tmp / "tree_a"
    tree_b = tmp / "tree_b"
    out_a = tmp / "out_a"
    out_b = tmp / "out_b"

    # Tree A:
    # crates/gx-core/src/alpha.rs:
    #   1: fn alpha(x: i32) -> i32 {
    #   2:     let moved_ok = x + 1;        (covered -> moves to line 6 in B, still covered)
    #   3:     let moved_lost = x + 2;      (covered -> moves to line 7 in B, loses hits -> LOST at 7)
    #   4:     let edited = x + 3;          (covered -> text edited in B -> EXCUSED)
    #   5:     let deleted = x + 4;         (covered -> deleted in B -> EXCUSED)
    #   6:     moved_ok + moved_lost + edited + deleted
    #   7: }
    _write_file(
        tree_a,
        "crates/gx-core/src/alpha.rs",
        "\n".join(
            [
                "fn alpha(x: i32) -> i32 {",
                "    let moved_ok = x + 1;",
                "    let moved_lost = x + 2;",
                "    let edited = x + 3;",
                "    let deleted = x + 4;",
                "    moved_ok + moved_lost + edited + deleted",
                "}",
            ]
        )
        + "\n",
    )
    # crates/gx-state/src/beta.rs:
    #   1: fn beta(y: i32) -> i32 {
    #   2:     let stay_ok = y * 2;         (covered in A and B)
    #   3:     let lost_a = y * 3;          (covered in A, 0 hits in B -> LOST at 3)
    #   4:     let lost_b = y * 4;          (covered in A, 0 hits in B -> LOST at 4)
    #   5:     stay_ok + lost_a + lost_b
    #   6: }
    _write_file(
        tree_a,
        "crates/gx-state/src/beta.rs",
        "\n".join(
            [
                "fn beta(y: i32) -> i32 {",
                "    let stay_ok = y * 2;",
                "    let lost_a = y * 3;",
                "    let lost_b = y * 4;",
                "    stay_ok + lost_a + lost_b",
                "}",
            ]
        )
        + "\n",
    )
    # crates/gx-state/src/gone.rs: whole file deleted in B -> EXCUSED
    _write_file(
        tree_a,
        "crates/gx-state/src/gone.rs",
        "fn gone() -> i32 {\n    99\n}\n",
    )

    _write_measurement(
        tree_a,
        out_a,
        sha_a,
        "2026-12-01T10:00:00Z",
        {
            "crates/gx-core/src/alpha.rs": [
                (2, 5),
                (3, 5),
                (4, 5),
                (5, 5),
                (6, 5),
            ],
            "crates/gx-state/src/beta.rs": [
                (2, 3),
                (3, 3),
                (4, 3),
                (5, 3),
            ],
            "crates/gx-state/src/gone.rs": [
                (2, 1),
            ],
        },
    )

    # Tree B:
    # Insert 4 header lines into alpha.rs so lines shift by +4, edit line 4, delete line 5,
    # and re-indent moved_ok to verify whitespace trimming keeps the key.
    _write_file(
        tree_b,
        "crates/gx-core/src/alpha.rs",
        "\n".join(
            [
                "// inserted comment 1",
                "// inserted comment 2",
                "// inserted comment 3",
                "fn helper() {}",
                "fn alpha(x: i32) -> i32 {",
                "        let moved_ok = x + 1;",
                "    let moved_lost = x + 2;",
                "    let edited = x + 300;",
                "    let brand_new = x + 5;",
                "    moved_ok + moved_lost + edited + brand_new",
                "}",
            ]
        )
        + "\n",
    )
    _write_file(
        tree_b,
        "crates/gx-state/src/beta.rs",
        "\n".join(
            [
                "fn beta(y: i32) -> i32 {",
                "    let stay_ok = y * 2;",
                "    let lost_a = y * 3;",
                "    let lost_b = y * 4;",
                "    stay_ok + lost_a + lost_b",
                "}",
            ]
        )
        + "\n",
    )

    _write_measurement(
        tree_b,
        out_b,
        sha_b,
        "2026-12-02T10:00:00Z",
        {
            "crates/gx-core/src/alpha.rs": [
                (6, 4),   # moved_ok: still covered
                (7, 0),   # moved_lost: lost coverage at new line 7
                (8, 0),   # edited: new text, old key vanished -> excused
                (9, 2),   # brand_new: newly covered
                (10, 0),  # return expression changed -> old line 6 vanished -> excused
            ],
            "crates/gx-state/src/beta.rs": [
                (2, 2),   # stay_ok: still covered
                (3, 0),   # lost_a: untouched, lost hits -> LOST
                (4, 0),   # lost_b: untouched, lost hits -> LOST
                (5, 2),   # stay_ok + lost_a + lost_b: still covered
            ],
        },
    )
    return {
        "sha_a": sha_a,
        "sha_b": sha_b,
        "tree_a": tree_a,
        "tree_b": tree_b,
        "out_a": out_a,
        "out_b": out_b,
    }


class LineKeyTests(unittest.TestCase):
    def test_key_trims_whitespace_distinguishes_occurrence_and_path(self):
        with TargetTempDir("keys") as tmp:
            f1 = _write_file(
                tmp,
                "crates/gx-core/src/a.rs",
                "    return None;\n\treturn None;\n    let x = 1;\n",
            )
            f2 = _write_file(
                tmp,
                "crates/gx-core/src/b.rs",
                "// shifted\n// shifted 2\n  return None;  \n",
            )
            l2k_1, _ = cov_ever.index_file_lines(f1, "crates/gx-core/src/a.rs")
            l2k_2, _ = cov_ever.index_file_lines(f2, "crates/gx-core/src/b.rs")

            # 12 lowercase hex chars
            self.assertEqual(len(l2k_1[1]), 12)
            self.assertEqual(l2k_1[1], l2k_1[1].lower())
            # Duplicate trimmed lines in the same file get distinct keys (occ 0 vs 1)
            self.assertNotEqual(l2k_1[1], l2k_1[2])
            # Different paths with same trimmed text & occ get distinct keys
            self.assertNotEqual(l2k_1[1], l2k_2[3])

            # Moving a line down in the same file (and changing indentation) keeps its key
            f1_moved = _write_file(
                tmp,
                "crates/gx-core/src/a.rs",
                "// header\nfn pad() {}\n\t  return None;\n    return None;\n  let x = 1;\n",
            )
            l2k_moved, _ = cov_ever.index_file_lines(f1_moved, "crates/gx-core/src/a.rs")
            self.assertEqual(l2k_moved[3], l2k_1[1])
            self.assertEqual(l2k_moved[4], l2k_1[2])
            self.assertEqual(l2k_moved[5], l2k_1[3])


class EverAndRatchetTests(unittest.TestCase):
    def test_moved_edited_deleted_and_lost_across_two_trees(self):
        with TargetTempDir("two-trees") as tmp:
            fx = _build_two_tree_fixture(tmp)
            ever_a = tmp / "ever-a.json.gz"
            ever_b = tmp / "ever-b.json.gz"
            parser = cov.build_parser()

            # Step 1: commit A with no --ever (restart path)
            args_a = parser.parse_args(["ever", "--out", str(fx["out_a"]), "--ever-out", str(ever_a)])
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                rc = cov.cmd_ever(args_a, root=fx["tree_a"])
            self.assertEqual(rc, 0)
            self.assertIn("(restarted)", out.getvalue())

            sum_a = json.loads((fx["out_a"] / "summary.json").read_text(encoding="utf-8"))
            self.assertEqual(sum_a["ever"], 10)
            self.assertEqual(sum_a["lost"], 0)
            self.assertTrue(sum_a["ever_restarted"])
            self.assertEqual((fx["out_a"] / "lost.txt").read_text(encoding="utf-8"), "")

            # Deterministic gzip bytes (mtime=0): re-running produces identical bytes
            first_gz = ever_a.read_bytes()
            with contextlib.redirect_stdout(io.StringIO()):
                cov.cmd_ever(args_a, root=fx["tree_a"])
            self.assertEqual(ever_a.read_bytes(), first_gz)

            # Verify gzip JSON schema
            doc_a = json.loads(gzip.decompress(first_gz).decode("utf-8"))
            self.assertEqual(doc_a["schema"], 1)
            self.assertEqual(doc_a["commit"], fx["sha_a"])
            self.assertEqual(
                sorted(doc_a["keys"].keys()),
                [
                    "crates/gx-core/src/alpha.rs",
                    "crates/gx-state/src/beta.rs",
                    "crates/gx-state/src/gone.rs",
                ],
            )

            # Step 2: commit B with --ever ever_a
            args_b = parser.parse_args(
                ["ever", "--out", str(fx["out_b"]), "--ever", str(ever_a), "--ever-out", str(ever_b)]
            )
            out_b = io.StringIO()
            with contextlib.redirect_stdout(out_b):
                rc = cov.cmd_ever(args_b, root=fx["tree_b"])
            self.assertEqual(rc, 0)
            self.assertNotIn("(restarted)", out_b.getvalue())

            # Tree B breakdown:
            # - alpha.rs: moved_ok (line 6, covered), moved_lost (line 7, LOST),
            #   brand_new (line 9, covered); edited/deleted/old-return (3 keys) dropped/excused
            # - beta.rs: stay_ok (line 2, covered), lost_a (line 3, LOST),
            #   lost_b (line 4, LOST), return (line 5, covered)
            # - gone.rs: deleted file (1 key) dropped/excused
            # Totals: covered_now = 4, lost = 3, ever = 7, excused = 4
            sum_b = json.loads((fx["out_b"] / "summary.json").read_text(encoding="utf-8"))
            self.assertEqual(sum_b["ever"], 7)
            self.assertEqual(sum_b["lost"], 3)
            self.assertNotIn("ever_restarted", sum_b)

            lost_txt = (fx["out_b"] / "lost.txt").read_text(encoding="utf-8")
            self.assertEqual(
                lost_txt,
                (
                    "crates/gx-core/src/alpha.rs (1 lost): 7\n"
                    "crates/gx-state/src/beta.rs (2 lost): 3-4\n"
                ),
            )

            # Verify dropped keys are absent from ever_b and last_covered_commit is preserved/updated
            doc_b = cov_ever.load_ever(ever_b)
            self.assertEqual(doc_b["commit"], fx["sha_b"])
            self.assertNotIn("crates/gx-state/src/gone.rs", doc_b["keys"])
            self.assertEqual(len(doc_b["keys"]["crates/gx-core/src/alpha.rs"]), 3)
            self.assertEqual(len(doc_b["keys"]["crates/gx-state/src/beta.rs"]), 4)
            moved_ok_key = cov_ever.line_key("crates/gx-core/src/alpha.rs", "let moved_ok = x + 1;", 0)
            moved_lost_key = cov_ever.line_key("crates/gx-core/src/alpha.rs", "let moved_lost = x + 2;", 0)
            self.assertEqual(doc_b["keys"]["crates/gx-core/src/alpha.rs"][moved_ok_key], fx["sha_b"])
            self.assertEqual(doc_b["keys"]["crates/gx-core/src/alpha.rs"][moved_lost_key], fx["sha_a"])

            # Verify `row` carries ever and lost from summary.json into coverage.json
            data_path = tmp / "coverage.json"
            with contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(
                    cov.main(["row", "--summary", str(fx["out_b"] / "summary.json"), "--data", str(data_path)]),
                    0,
                )
            history = cov_page.load_history(data_path)
            self.assertEqual(history["rows"][0]["ever"], 7)
            self.assertEqual(history["rows"][0]["lost"], 3)
            self.assertNotIn("ever_restarted", history["rows"][0])

    def test_ratchet_report_and_fail_modes_on_same_input(self):
        with TargetTempDir("ratchet-modes") as tmp:
            fx = _build_two_tree_fixture(tmp)
            ever_a = tmp / "ever-a.json.gz"
            parser = cov.build_parser()

            with contextlib.redirect_stdout(io.StringIO()):
                rc = cov.cmd_ever(
                    parser.parse_args(["ever", "--out", str(fx["out_a"]), "--ever-out", str(ever_a)]),
                    root=fx["tree_a"],
                )
            self.assertEqual(rc, 0)

            rt_args = parser.parse_args(["ratchet", "--out", str(fx["out_b"]), "--base-ever", str(ever_a)])

            # Unset GX_COVERAGE_RATCHET -> report mode, exits 0
            out_unset = io.StringIO()
            with contextlib.redirect_stdout(out_unset):
                rc_unset = cov.cmd_ratchet(rt_args, root=fx["tree_b"], env={})
            self.assertEqual(rc_unset, 0)
            lines_unset = out_unset.getvalue().splitlines()
            self.assertTrue(lines_unset[0].startswith("coverage-ratchet: 2 files lost coverage"))
            self.assertIn("report", lines_unset[0])
            self.assertIn("4 excused", lines_unset[0])
            self.assertEqual(
                lines_unset[1:],
                [
                    "crates/gx-core/src/alpha.rs (1 lost): 7",
                    "crates/gx-state/src/beta.rs (2 lost): 3-4",
                ],
            )

            # Explicit report mode -> exits 0
            out_rep = io.StringIO()
            with contextlib.redirect_stdout(out_rep):
                rc_rep = cov.cmd_ratchet(rt_args, root=fx["tree_b"], env={"GX_COVERAGE_RATCHET": "report"})
            self.assertEqual(rc_rep, 0)
            self.assertEqual(out_rep.getvalue(), out_unset.getvalue())

            # Explicit fail mode on exact same input -> exits 1
            out_fail = io.StringIO()
            with contextlib.redirect_stdout(out_fail):
                rc_fail = cov.cmd_ratchet(rt_args, root=fx["tree_b"], env={"GX_COVERAGE_RATCHET": "fail"})
            self.assertEqual(rc_fail, 1)
            lines_fail = out_fail.getvalue().splitlines()
            self.assertTrue(lines_fail[0].startswith("coverage-ratchet: 2 files lost coverage"))
            self.assertIn("fail", lines_fail[0])
            self.assertEqual(lines_fail[1:], lines_unset[1:])

            # Unknown mode -> exits 2
            err = io.StringIO()
            with contextlib.redirect_stderr(err):
                rc_bad = cov.cmd_ratchet(rt_args, root=fx["tree_b"], env={"GX_COVERAGE_RATCHET": "strict"})
            self.assertEqual(rc_bad, 2)
            self.assertIn("unknown GX_COVERAGE_RATCHET mode", err.getvalue())

    def test_ratchet_fail_exits_zero_when_only_edited_or_deleted_lines(self):
        with TargetTempDir("ratchet-excused-only") as tmp:
            sha_a = "1" * 40
            sha_b = "2" * 40
            tree_a = tmp / "tree_a"
            tree_b = tmp / "tree_b"
            out_a = tmp / "out_a"
            out_b = tmp / "out_b"

            _write_file(tree_a, "crates/gx-core/src/f.rs", "fn f() {\n    let a = 1;\n    let b = 2;\n}\n")
            _write_measurement(tree_a, out_a, sha_a, "2026-12-01T00:00:00Z", {"crates/gx-core/src/f.rs": [(2, 1), (3, 1)]})

            # Edit line 2, delete line 3 -> both excused, 0 files lost coverage
            _write_file(tree_b, "crates/gx-core/src/f.rs", "fn f() {\n    let a = 10;\n}\n")
            _write_measurement(tree_b, out_b, sha_b, "2026-12-02T00:00:00Z", {"crates/gx-core/src/f.rs": [(2, 0)]})

            parser = cov.build_parser()
            ever_a = tmp / "ever-a.json.gz"
            with contextlib.redirect_stdout(io.StringIO()):
                cov.cmd_ever(parser.parse_args(["ever", "--out", str(out_a), "--ever-out", str(ever_a)]), root=tree_a)

            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                rc = cov.cmd_ratchet(
                    parser.parse_args(["ratchet", "--out", str(out_b), "--base-ever", str(ever_a)]),
                    root=tree_b,
                    env={"GX_COVERAGE_RATCHET": "fail"},
                )
            self.assertEqual(rc, 0)
            self.assertEqual(out.getvalue().strip(), "coverage-ratchet: 0 files lost coverage (mode: fail; 0 lost, 2 excused)")

    def test_ratchet_checks_lines_covered_at_base_not_stale_prior_losses(self):
        with TargetTempDir("ratchet-adjacent") as tmp:
            sha_a = "1" * 40
            sha_b = "2" * 40
            sha_c = "3" * 40
            tree = tmp / "tree"
            _write_file(
                tree,
                "crates/gx-core/src/f.rs",
                "fn f() {\n    let x = 1;\n    let y = 2;\n}\n",
            )
            out_a = tmp / "out_a"
            out_b = tmp / "out_b"
            out_c = tmp / "out_c"
            # A covers x and y; B covers only x (y already lost at B); C covers only x (no new loss vs B)
            _write_measurement(tree, out_a, sha_a, "2026-12-01T00:00:00Z", {"crates/gx-core/src/f.rs": [(2, 1), (3, 1)]})
            _write_measurement(tree, out_b, sha_b, "2026-12-02T00:00:00Z", {"crates/gx-core/src/f.rs": [(2, 1), (3, 0)]})
            _write_measurement(tree, out_c, sha_c, "2026-12-03T00:00:00Z", {"crates/gx-core/src/f.rs": [(2, 1), (3, 0)]})

            parser = cov.build_parser()
            ever_a = tmp / "ever-a.json.gz"
            ever_b = tmp / "ever-b.json.gz"
            ever_c = tmp / "ever-c.json.gz"
            with contextlib.redirect_stdout(io.StringIO()):
                cov.cmd_ever(parser.parse_args(["ever", "--out", str(out_a), "--ever-out", str(ever_a)]), root=tree)
                cov.cmd_ever(parser.parse_args(["ever", "--out", str(out_b), "--ever", str(ever_a), "--ever-out", str(ever_b)]), root=tree)
                cov.cmd_ever(parser.parse_args(["ever", "--out", str(out_c), "--ever", str(ever_b), "--ever-out", str(ever_c)]), root=tree)

            # `ever` at C still reports y as lost against the ever set
            sum_c = json.loads((out_c / "summary.json").read_text(encoding="utf-8"))
            self.assertEqual(sum_c["ever"], 2)
            self.assertEqual(sum_c["lost"], 1)

            # `ratchet --base-ever ever_b` at C checks only lines covered at B -> 0 lost
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                rc = cov.cmd_ratchet(
                    parser.parse_args(["ratchet", "--out", str(out_c), "--base-ever", str(ever_b)]),
                    root=tree,
                    env={"GX_COVERAGE_RATCHET": "fail"},
                )
            self.assertEqual(rc, 0)
            self.assertIn("coverage-ratchet: 0 files lost coverage", out.getvalue())

    def test_restart_path_sets_flag_and_page_states_it(self):
        with TargetTempDir("restart-page") as tmp:
            sha = "e" * 40
            tree = tmp / "tree"
            out_dir = tmp / "out"
            _write_file(tree, "crates/gx-core/src/r.rs", "fn r() {\n    let ok = 1;\n}\n")
            _write_measurement(tree, out_dir, sha, "2026-12-02T12:00:00Z", {"crates/gx-core/src/r.rs": [(2, 1)]})

            parser = cov.build_parser()
            ever_out = tmp / "ever.json.gz"
            missing_in = tmp / "expired-ever.json.gz"
            with contextlib.redirect_stdout(io.StringIO()):
                rc = cov.cmd_ever(
                    parser.parse_args(
                        ["ever", "--out", str(out_dir), "--ever", str(missing_in), "--ever-out", str(ever_out)]
                    ),
                    root=tree,
                )
            self.assertEqual(rc, 0)

            summary = json.loads((out_dir / "summary.json").read_text(encoding="utf-8"))
            self.assertEqual(summary["ever"], 1)
            self.assertEqual(summary["lost"], 0)
            self.assertTrue(summary["ever_restarted"])

            data_path = tmp / "coverage.json"
            page_path = tmp / "coverage.md"
            img_dir = tmp / "img"
            with mock.patch.dict(os.environ, {"GX_COVERAGE_DATA": str(data_path)}):
                with contextlib.redirect_stdout(io.StringIO()):
                    self.assertEqual(cov.main(["row", "--summary", str(out_dir / "summary.json")]), 0)
                    self.assertEqual(cov.main(["page", "--page", str(page_path), "--img-dir", str(img_dir)]), 0)
                    self.assertEqual(cov.main(["--check", "--page", str(page_path), "--img-dir", str(img_dir)]), 0)

            loaded = cov_page.load_history(data_path)
            self.assertTrue(loaded["rows"][0]["ever_restarted"])
            page_text = page_path.read_text(encoding="utf-8")
            self.assertIn("ever-covered set was restarted", page_text)
            self.assertIn("restarted on this commit", page_text)


if __name__ == "__main__":
    unittest.main()
