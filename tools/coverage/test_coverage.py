"""Unit tests for tools/coverage/coverage.py (stdlib unittest, no cargo, no network).

  python3 -I -m unittest tools/coverage/test_coverage.py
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

FIXTURE_LCOV = HERE / "fixtures" / "sample.lcov"
FIXTURE_MISSED = HERE / "fixtures" / "sample.missed.txt"
SYNTH_ROOT = Path("/repo")


class WorkspaceTempDir:
    """Context manager creating a temporary directory under .spike/ (never /tmp)."""

    def __init__(self, tag):
        self._base = cov.ROOT / ".spike"
        self._path = self._base / f"test-cov-{tag}-{os.getpid()}"

    def __enter__(self):
        self._base.mkdir(parents=True, exist_ok=True)
        if self._path.exists():
            shutil.rmtree(self._path)
        self._path.mkdir(parents=True, exist_ok=True)
        return self._path

    def __exit__(self, exc_type, exc, tb):
        if self._path.exists():
            shutil.rmtree(self._path)


class InputsTests(unittest.TestCase):
    def test_load_repo_inputs_toml(self):
        inputs = cov.load_inputs()
        self.assertEqual(list(inputs.keys()), ["scenarios", "games"])
        self.assertEqual(inputs["scenarios"]["package"], "gx-scenario")
        self.assertEqual(inputs["scenarios"]["binary"], "gx-ledger")
        self.assertEqual(inputs["scenarios"]["args"], ["--files"])
        self.assertEqual(inputs["scenarios"]["files"], "scenarios/**/*.scn")
        self.assertIsNone(inputs["scenarios"]["runs"])

        self.assertEqual(inputs["games"]["package"], "gx-bench")
        self.assertEqual(inputs["games"]["binary"], "gx-bench")
        self.assertEqual(inputs["games"]["args"], ["--random-game"])
        self.assertEqual(inputs["games"]["runs"], [["1", "20"], ["7", "200"]])
        self.assertEqual(inputs["games"]["skip_marker"], "random_game: SKIP")


class LcovParseTests(unittest.TestCase):
    def test_fixture_sums_and_ignores_outside_crates_src(self):
        text = FIXTURE_LCOV.read_text(encoding="utf-8")
        parsed = cov.parse_lcov(text, root=SYNTH_ROOT)
        crates, files = cov.summarize_lines(parsed)

        # Files outside crates/*/src/** must be ignored:
        # - /repo/crates/gx-core/tests/unit.rs
        # - /repo/tools/helper/misc.rs
        # - /rustc/deadbeef/library/core/src/option.rs
        self.assertEqual(
            sorted(files.keys()),
            [
                "crates/gx-core/src/alpha.rs",
                "crates/gx-core/src/sub/beta.rs",
                "crates/gx-state/src/gamma.rs",
                "crates/gx-view/src/delta.rs",
            ],
        )

        # alpha.rs: 9 lines, 3 covered (10, 11, 200), 6 uncovered (83-85, 163, 188-189)
        self.assertEqual(files["crates/gx-core/src/alpha.rs"], [3, 9])
        # beta.rs: two records merged -> line 2 becomes 0+3=3 (covered); line 4 stays 0
        self.assertEqual(files["crates/gx-core/src/sub/beta.rs"], [3, 4])
        # gamma.rs: all 3 lines covered
        self.assertEqual(files["crates/gx-state/src/gamma.rs"], [3, 3])
        # delta.rs: 1 of 3 covered
        self.assertEqual(files["crates/gx-view/src/delta.rs"], [1, 3])

        self.assertEqual(
            crates,
            {
                "gx-core": [6, 13],
                "gx-state": [3, 3],
                "gx-view": [1, 3],
            },
        )


class RangeWriterTests(unittest.TestCase):
    def test_format_ranges(self):
        self.assertEqual(cov.format_ranges([]), "")
        self.assertEqual(cov.format_ranges([42]), "42")
        self.assertEqual(cov.format_ranges([10, 11]), "10-11")
        self.assertEqual(
            cov.format_ranges([189, 84, 83, 163, 85, 188, 84]),
            "83-85 163 188-189",
        )

    def test_format_uncovered_and_report_command(self):
        text = FIXTURE_LCOV.read_text(encoding="utf-8")
        parsed = cov.parse_lcov(text, root=SYNTH_ROOT)

        all_uncovered = cov.format_uncovered(parsed)
        self.assertEqual(
            all_uncovered,
            (
                "crates/gx-core/src/alpha.rs (6 of 9): 83-85 163 188-189\n"
                "crates/gx-core/src/sub/beta.rs (1 of 4): 4\n"
                "crates/gx-view/src/delta.rs (2 of 3): 20-21\n"
            ),
        )

        core_only = cov.format_uncovered(parsed, crate="gx-core")
        self.assertEqual(
            core_only,
            (
                "crates/gx-core/src/alpha.rs (6 of 9): 83-85 163 188-189\n"
                "crates/gx-core/src/sub/beta.rs (1 of 4): 4\n"
            ),
        )

        with WorkspaceTempDir("report") as out_dir:
            (out_dir / "all.lcov").write_text(text, encoding="utf-8")
            parser = cov.build_parser()
            args = parser.parse_args(["report", "--out", str(out_dir), "--crate", "gx-core"])
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                rc = cov.cmd_report(args, root=SYNTH_ROOT)
            self.assertEqual(rc, 0)
            written = (out_dir / "uncovered.txt").read_text(encoding="utf-8")
            self.assertEqual(written, core_only)


class SummaryTests(unittest.TestCase):
    def test_summary_key_order_compact_and_commit_date(self):
        text = FIXTURE_LCOV.read_text(encoding="utf-8")
        parsed = cov.parse_lcov(text, root=SYNTH_ROOT)
        crates, files = cov.summarize_lines(parsed)

        commit = "0123456789abcdef0123456789abcdef01234567"
        commit_date = "2026-11-30T15:42:00-07:00"
        input_results = {
            "scenarios": {"status": "ok", "crates": crates},
            "games": {"status": "skipped", "crates": {}},
        }
        summary = cov.build_summary(commit, commit_date, input_results, crates, files)
        raw = cov.dump_summary(summary)

        # Compact separators: no ": " or ", "
        self.assertNotIn(": ", raw)
        self.assertNotIn(", ", raw)
        self.assertTrue(raw.endswith("\n"))

        # Exact sorted top-level key order
        loaded = json.loads(raw)
        self.assertEqual(
            list(loaded.keys()),
            ["commit", "crates", "date", "files", "inputs", "schema", "top_uncovered"],
        )
        self.assertEqual(loaded["schema"], 1)
        self.assertEqual(loaded["commit"], commit)
        self.assertEqual(loaded["date"], commit_date)
        self.assertEqual(list(loaded["inputs"].keys()), ["games", "scenarios"])
        self.assertEqual(loaded["inputs"]["games"], {"crates": {}, "status": "skipped"})

        # top_uncovered ordered by uncovered desc, then path asc
        self.assertEqual(
            loaded["top_uncovered"],
            [
                {"covered": 3, "path": "crates/gx-core/src/alpha.rs", "total": 9, "uncovered": 6},
                {"covered": 1, "path": "crates/gx-view/src/delta.rs", "total": 3, "uncovered": 2},
                {"covered": 3, "path": "crates/gx-core/src/sub/beta.rs", "total": 4, "uncovered": 1},
            ],
        )

    def test_top_uncovered_caps_at_20_with_tiebreak(self):
        files = {f"crates/gx-core/src/f{i:02d}.rs": [0, 5] for i in range(25)}
        files["crates/gx-core/src/biggest.rs"] = [1, 10]
        top = cov.top_uncovered_files(files)
        self.assertEqual(len(top), 20)
        self.assertEqual(top[0]["path"], "crates/gx-core/src/biggest.rs")
        self.assertEqual(top[0]["uncovered"], 9)
        self.assertEqual(top[1]["path"], "crates/gx-core/src/f00.rs")
        self.assertEqual(top[-1]["path"], "crates/gx-core/src/f18.rs")

    def test_git_commit_info_reads_given_commit_date(self):
        fake = mock.Mock(
            returncode=0,
            stdout="abcdef0123456789abcdef0123456789abcdef01\n2026-10-05T08:00:00+00:00\n",
            stderr="",
        )
        with mock.patch.object(cov.subprocess, "run", return_value=fake) as run_mock:
            sha, date = cov.git_commit_info(root=SYNTH_ROOT, rev="abcdef0123")
        self.assertEqual(sha, "abcdef0123456789abcdef0123456789abcdef01")
        self.assertEqual(date, "2026-10-05T08:00:00+00:00")
        called_cmd = run_mock.call_args[0][0]
        self.assertIn("--format=%H%n%cI", called_cmd)
        self.assertEqual(called_cmd[-1], "abcdef0123")


class MissingToolsSkipTests(unittest.TestCase):
    def test_find_llvm_tools_missing_in_empty_sysroot(self):
        with WorkspaceTempDir("empty-sysroot") as empty_dir:
            self.assertIsNone(cov.find_llvm_tools(sysroot=str(empty_dir), host="x86_64-unknown-linux-gnu"))

    def test_measure_skips_with_exit_3_when_tools_missing(self):
        with WorkspaceTempDir("skip-measure") as empty_dir:
            parser = cov.build_parser()
            args = parser.parse_args(["measure", "--out", str(empty_dir / "out")])
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                rc = cov.cmd_measure(
                    args,
                    sysroot=str(empty_dir),
                    host="x86_64-unknown-linux-gnu",
                )
            self.assertEqual(rc, 3)
            self.assertEqual(buf.getvalue().strip(), cov.SKIP_LLVM_TOOLS_MSG)

    def test_run_input_records_skip_and_cleans_profraw(self):
        with WorkspaceTempDir("skip-games") as tmp:
            rel_dir = tmp / "fast"
            raw_dir = tmp / "raw"
            rel_dir.mkdir()
            raw_dir.mkdir()
            fake_bin = rel_dir / "gx-bench"
            fake_bin.write_text("", encoding="utf-8")
            stale = raw_dir / "games-123-456.profraw"
            stale.write_bytes(b"raw")

            cfg = {
                "package": "gx-bench",
                "binary": "gx-bench",
                "args": ["--random-game"],
                "runs": [["1", "20"], ["7", "200"]],
                "skip_marker": "random_game: SKIP",
            }
            fake_proc = mock.Mock(
                returncode=0,
                stdout="random_game: SKIP: card release missing\n",
                stderr="",
            )
            buf = io.StringIO()
            with mock.patch.object(cov.subprocess, "run", return_value=fake_proc) as run_mock:
                with contextlib.redirect_stdout(buf):
                    status, _ = cov.run_input("games", cfg, rel_dir, raw_dir, root=tmp)
            self.assertEqual(status, "skipped")
            self.assertEqual(run_mock.call_count, 1)
            self.assertFalse(stale.exists())
            self.assertIn("SKIP input games", buf.getvalue())
            self.assertIn("random_game: SKIP", buf.getvalue())

    def test_files_are_dealt_out_and_each_has_to_pass(self):
        with WorkspaceTempDir("shares") as tmp:
            (tmp / "scn").mkdir()
            for i in range(5):
                (tmp / "scn" / f"{i}.scn").write_text("", encoding="utf-8")
            (tmp / "bin").write_text("", encoding="utf-8")
            cfg = {"binary": "bin", "args": ["--files"], "runs": None, "files": "scn/*.scn"}
            asked = []

            def play(verdict):
                def run(cmd, **_):
                    asked.append(cmd[2:])
                    out = "".join(f"{f}\t{verdict(f)}\t-\t-\n" for f in cmd[2:])
                    return mock.Mock(returncode=0, stdout=out, stderr="")

                with (
                    mock.patch.object(cov, "job_budget", return_value="2"),
                    mock.patch.object(cov.subprocess, "run", side_effect=run),
                    contextlib.redirect_stdout(io.StringIO()),
                ):
                    return cov.run_input("scenarios", cfg, tmp, tmp, root=tmp)[0]

            self.assertEqual(play(lambda f: "pass"), "ok")
            self.assertEqual(sorted(map(len, asked)), [2, 3])
            self.assertEqual(sorted(sum(asked, [])), [f"scn/{i}.scn" for i in range(5)])
            with self.assertRaisesRegex(RuntimeError, "1 files did not pass.*3.scn"):
                play(lambda f: "fail" if "3" in f else "pass")

    def test_measure_rejects_unknown_only_input(self):
        with WorkspaceTempDir("unknown-only") as tmp:
            bin_dir = tmp / "lib" / "rustlib" / "x86_64-unknown-linux-gnu" / "bin"
            bin_dir.mkdir(parents=True)
            for name in ("llvm-profdata", "llvm-cov"):
                p = bin_dir / name
                p.write_text("#!/bin/sh\n", encoding="utf-8")
                p.chmod(0o755)
            parser = cov.build_parser()
            args = parser.parse_args(["measure", "--only", "nope"])
            err = io.StringIO()
            with contextlib.redirect_stderr(err):
                rc = cov.cmd_measure(
                    args,
                    sysroot=str(tmp),
                    host="x86_64-unknown-linux-gnu",
                )
            self.assertEqual(rc, 2)
            self.assertIn("unknown --only input 'nope'", err.getvalue())


    def test_build_drivers_redirects_build_script_profraw(self):
        with WorkspaceTempDir("build-env") as tmp:
            target_dir = tmp / "target" / "coverage" / "build"
            inputs = {
                "scenarios": {
                    "package": "gx-scenario",
                    "binary": "gx-ledger",
                    "args": ["--files"],
                    "runs": None,
                    "skip_marker": None,
                },
            }
            fake = mock.Mock(returncode=0)
            buf = io.StringIO()
            with mock.patch.object(cov.subprocess, "run", return_value=fake) as run_mock:
                with contextlib.redirect_stdout(buf):
                    cov.build_drivers(inputs, root=tmp, target_dir=target_dir)
            env = run_mock.call_args.kwargs["env"]
            self.assertEqual(env["RUSTFLAGS"], "-C instrument-coverage")
            cmd = run_mock.call_args.args[0]
            self.assertEqual(cmd[cmd.index("--profile") + 1], "fast")
            self.assertNotIn("--release", cmd)
            self.assertNotIn("CARGO_PROFILE_RELEASE_LTO", env)
            self.assertEqual(env["CARGO_TARGET_DIR"], str(target_dir))
            self.assertTrue(env["LLVM_PROFILE_FILE"].startswith(str(target_dir)))


class ForeignLcovAndMutantsTsvTests(unittest.TestCase):
    @staticmethod
    def _populate_fixture_tree(tree):
        for rel in (
            "crates/gx-core/src/alpha.rs",
            "crates/gx-core/src/sub/beta.rs",
            "crates/gx-state/src/gamma.rs",
            "crates/gx-view/src/delta.rs",
            "crates/gx-core/tests/unit.rs",
            "tools/helper/misc.rs",
        ):
            p = tree / rel
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_text("", encoding="utf-8")

    def test_mutants_joins_foreign_prefix_sample_lcov(self):
        with WorkspaceTempDir("foreign-lcov") as tmp:
            tree = tmp / "tree"
            self._populate_fixture_tree(tree)
            raw = FIXTURE_LCOV.read_text(encoding="utf-8")
            foreign = raw.replace("SF:/repo/", "SF:/foreign/ci/checkout/")
            lcov_path = tmp / "all.lcov"
            lcov_path.write_text(foreign, encoding="utf-8")

            parser = cov.build_parser()
            args = parser.parse_args(
                ["mutants", "--missed", str(FIXTURE_MISSED), "--lcov", str(lcov_path)]
            )
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                rc = cov.cmd_mutants(args, root=tree)
            self.assertEqual(rc, 0)
            doc = json.loads((tmp / "mutants-coverage.json").read_text(encoding="utf-8"))
            self.assertGreater(doc["counts"]["unreached"] + doc["counts"]["reached"], 0)
            self.assertEqual(
                doc["counts"],
                {"unreached": 2, "reached": 2, "unknown": 2, "total": 6},
            )

    def test_parse_lcov_normalizes_longest_repo_suffix_and_counts_skipped(self):
        with WorkspaceTempDir("longest-suffix") as tmp:
            tree = tmp / "tree"
            self._populate_fixture_tree(tree)
            nested_file = tree / "crates" / "gx-core" / "src" / "tools" / "mod.rs"
            nested_file.parent.mkdir(parents=True, exist_ok=True)
            nested_file.write_text("", encoding="utf-8")

            raw = FIXTURE_LCOV.read_text(encoding="utf-8")
            foreign = raw.replace("SF:/repo/", "SF:/foreign/ci/checkout/")
            stats = {}
            parsed = cov.parse_lcov(foreign, root=tree, stats=stats)
            self.assertIn("crates/gx-core/src/alpha.rs", parsed)
            # /rustc/deadbeef/library/core/src/option.rs has no top-level repo dir suffix.
            self.assertEqual(stats.get("skipped"), 1)

            # Longest suffix rule: crates/ wins over inner tools/ segment.
            nested_lcov = (
                "SF:/other/work/crates/gx-core/src/tools/mod.rs\n"
                "DA:1,2\n"
                "end_of_record\n"
            )
            nested_stats = {}
            nested_parsed = cov.parse_lcov(nested_lcov, root=tree, stats=nested_stats)
            self.assertEqual(list(nested_parsed.keys()), ["crates/gx-core/src/tools/mod.rs"])
            self.assertEqual(nested_stats.get("skipped"), 0)

    def test_mutants_joins_survivors_tsv_and_skips_header(self):
        with WorkspaceTempDir("survivors-tsv") as tmp:
            lcov_path = tmp / "all.lcov"
            lcov_path.write_text(FIXTURE_LCOV.read_text(encoding="utf-8"), encoding="utf-8")
            tsv_path = tmp / "mutants-survivors.tsv"
            tsv_path.write_text(
                "file\tline\toperator\tshard\n"
                "crates/gx-core/src/alpha.rs\t84\treplace == with != in alpha_branch\t1/4\n"
                "crates/gx-core/src/alpha.rs\t10\treplace + with - in alpha_entry\t1/4\n",
                encoding="utf-8",
            )
            parser = cov.build_parser()
            args = parser.parse_args(
                ["mutants", "--missed", str(tsv_path), "--lcov", str(lcov_path)]
            )
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                rc = cov.cmd_mutants(args, root=SYNTH_ROOT)
            self.assertEqual(rc, 0)
            doc = json.loads((tmp / "mutants-coverage.json").read_text(encoding="utf-8"))
            self.assertEqual(
                doc["counts"],
                {"unreached": 1, "reached": 1, "unknown": 0, "total": 2},
            )
            self.assertEqual(doc["unreached"][0]["line"], 84)
            self.assertEqual(doc["reached"][0]["line"], 10)


class TruncatedEverStateTests(unittest.TestCase):
    def _make_tree_and_out(self, tmp):
        tree = tmp / "tree"
        src = tree / "crates" / "gx-core" / "src" / "a.rs"
        src.parent.mkdir(parents=True, exist_ok=True)
        src.write_text("fn a() {\n    let x = 1;\n}\n", encoding="utf-8")
        out_dir = tmp / "out"
        out_dir.mkdir(parents=True, exist_ok=True)
        lcov_text = f"SF:{src.as_posix()}\nDA:2,1\nend_of_record\n"
        (out_dir / "all.lcov").write_text(lcov_text, encoding="utf-8")
        summary = cov.build_summary(
            "a" * 40,
            "2026-12-02T00:00:00Z",
            {"scenarios": {"status": "ok", "crates": {"gx-core": [1, 1]}}},
            {"gx-core": [1, 1]},
            {"crates/gx-core/src/a.rs": [1, 1]},
        )
        (out_dir / "summary.json").write_text(cov.dump_summary(summary), encoding="utf-8")
        return tree, out_dir

    def test_truncated_and_corrupt_ever_gz_warns_and_handles_missing_behavior(self):
        with WorkspaceTempDir("truncated-ever") as tmp:
            tree, out_dir = self._make_tree_and_out(tmp)
            valid_gz = gzip.compress(
                b'{"commit":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","keys":{},"schema":1}\n',
                mtime=0,
            )
            cases = [
                ("truncated.json.gz", valid_gz[: len(valid_gz) // 2]),
                ("corrupt.json.gz", valid_gz[:10] + b"\xff\xff\xff\xff" + valid_gz[14:]),
            ]
            parser = cov.build_parser()
            for fname, bad_bytes in cases:
                bad_path = tmp / fname
                bad_path.write_bytes(bad_bytes)

                # coverage.py ever: behave as for a missing state file (restart, rc=0) + warning naming file
                ever_out_cov = tmp / f"out-cov-{fname}"
                cov_out, cov_err = io.StringIO(), io.StringIO()
                args = parser.parse_args(
                    ["ever", "--out", str(out_dir), "--ever", str(bad_path), "--ever-out", str(ever_out_cov)]
                )
                with contextlib.redirect_stdout(cov_out), contextlib.redirect_stderr(cov_err):
                    rc = cov.cmd_ever(args, root=tree)
                self.assertEqual(rc, 0, fname)
                self.assertIn("(restarted)", cov_out.getvalue(), fname)
                err_lines = [ln for ln in cov_err.getvalue().splitlines() if ln.strip()]
                self.assertEqual(len(err_lines), 1, err_lines)
                self.assertIn(str(bad_path), err_lines[0])

                # ever.py main: behave as for a missing state file (restart, rc=0) + warning naming file
                ever_out_cli = tmp / f"out-cli-{fname}"
                ev_out, ev_err = io.StringIO(), io.StringIO()
                with contextlib.redirect_stdout(ev_out), contextlib.redirect_stderr(ev_err):
                    rc = cov_ever.main(
                        [
                            "--lcov",
                            str(out_dir / "all.lcov"),
                            "--commit",
                            "a" * 40,
                            "--ever",
                            str(bad_path),
                            "--ever-out",
                            str(ever_out_cli),
                            "--root",
                            str(tree),
                        ]
                    )
                self.assertEqual(rc, 0, fname)
                self.assertIn("(restarted)", ev_out.getvalue(), fname)
                ev_err_lines = [ln for ln in ev_err.getvalue().splitlines() if ln.strip()]
                self.assertEqual(len(ev_err_lines), 1, ev_err_lines)
                self.assertIn(str(bad_path), ev_err_lines[0])

                # coverage.py ratchet: behave as for a missing base ever file (rc=1) + warning naming file
                rt_out, rt_err = io.StringIO(), io.StringIO()
                rt_args = parser.parse_args(
                    ["ratchet", "--out", str(out_dir), "--base-ever", str(bad_path)]
                )
                with contextlib.redirect_stdout(rt_out), contextlib.redirect_stderr(rt_err):
                    rc = cov.cmd_ratchet(rt_args, root=tree, env={})
                self.assertEqual(rc, 1, fname)
                rt_err_lines = [ln for ln in rt_err.getvalue().splitlines() if ln.strip()]
                self.assertEqual(len(rt_err_lines), 1, rt_err_lines)
                self.assertIn(str(bad_path), rt_err_lines[0])


class NormalizeRepoPathTests(unittest.TestCase):
    def test_rejects_target_generated_and_foreign_unbacked_paths(self):
        with WorkspaceTempDir("norm-path") as tmp:
            real_file = tmp / "crates" / "gx-core" / "src" / "real.rs"
            real_file.parent.mkdir(parents=True, exist_ok=True)
            real_file.write_text("pub fn ok() {}\n", encoding="utf-8")

            # Generated file under target/ containing an interior crates/ segment must be None.
            gen_path = f"{tmp.as_posix()}/target/coverage/build/pkg-abc/out/crates/gen.rs"
            self.assertIsNone(cov.normalize_repo_path(gen_path, root=tmp))

            # Foreign cargo registry path containing an interior tools/ segment must be None.
            reg_path = "/cargo/registry/src/pkg/tools/helper.rs"
            self.assertIsNone(cov.normalize_repo_path(reg_path, root=tmp))
            dot_reg_path = "/home/ci/.cargo/registry/src/index/tools/foo.rs"
            self.assertIsNone(cov.normalize_repo_path(dot_reg_path, root=tmp))

            # Both skipped paths increment stats['skipped'] in parse_lcov.
            lcov = (
                f"SF:{gen_path}\nDA:1,1\nend_of_record\n"
                f"SF:{reg_path}\nDA:1,1\nend_of_record\n"
            )
            stats = {}
            parsed = cov.parse_lcov(lcov, root=tmp, stats=stats)
            self.assertEqual(parsed, {})
            self.assertEqual(stats.get("skipped"), 2)

            # Legitimate worktree path pointing to a real file under root maps cleanly;
            # a foreign path whose suffix does not exist under root returns None.
            self.assertEqual(
                cov.normalize_repo_path(
                    "/other/checkout/crates/gx-core/src/real.rs", root=tmp
                ),
                "crates/gx-core/src/real.rs",
            )
            self.assertIsNone(
                cov.normalize_repo_path(
                    "/other/checkout/crates/gx-core/src/missing.rs", root=tmp
                )
            )


class TopLevelOptionTests(unittest.TestCase):
    def test_options_before_the_subcommand_survive(self):
        """#1595: a subcommand's own default must not overwrite the top-level value."""
        args = cov.build_parser().parse_args(
            ["--data", "d.json", "--page", "p.md", "--img-dir", "i", "page"]
        )
        self.assertEqual((args.data, args.page, args.img_dir), ("d.json", "p.md", "i"))
        args = cov.build_parser().parse_args(["--data", "d.json", "row", "--summary", "s"])
        self.assertEqual(args.data, "d.json")
        args = cov.build_parser().parse_args(["page", "--data", "e.json"])
        self.assertEqual((args.data, args.page), ("e.json", None))


if __name__ == "__main__":
    unittest.main()
