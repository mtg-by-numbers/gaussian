"""Tests for tools/static/report.sh's mutants and mutants-sweep sections:
disk scratch, sweeping, SIGTERM cleanup, baseline failure handling (never
reporting "no survivors"), corpus flags, outcomes/TSV output, inner deadline,
and deterministic HEAD-date sharding. A stub `cargo` (and optional stub `git`)
stands in for cargo-mutants.

    python3 -I -m unittest tools/static/test_report.py
"""
import json
import os
import shutil
import signal
import subprocess
import tempfile
import time
import unittest

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
REPORT = os.path.join(ROOT, "tools", "static", "report.sh")
DIFF = "--- a/crates/gx-core/src/lib.rs\n+++ b/crates/gx-core/src/lib.rs\n@@ -1 +1 @@\n-a\n+b\n"

# Stub `cargo`:
# - `cargo test ...`: succeeds unless STUB_CARGO_TEST_FAIL=1 (then prints a failing test and exits 101).
# - `cargo mutants ... --list`: prints STUB_LIST_COUNT lines (default 1).
# - `cargo mutants ...`: records TMPDIR and argv, creates a scratch copy, optionally writes
#   outcomes.json / missed.txt / stdout log, and optionally hangs until SIGTERM.
STUB_CARGO = """#!/usr/bin/env bash
if [ "${1:-}" = "test" ]; then
    [ -n "${STUB_TEST_ARGS:-}" ] && printf '%s\\n' "$@" >"$STUB_TEST_ARGS"
    if [ -n "${STUB_CARGO_TEST_FAIL:-}" ]; then
        echo "running 1 test"
        echo "test every_scenario_runs_on_the_core_engine ... FAILED"
        exit 101
    fi
    exit 0
fi
case " $* " in
*" --list "*)
    n=${STUB_LIST_COUNT:-1}
    i=1
    while [ "$i" -le "$n" ]; do
        echo "m$i"
        i=$((i + 1))
    done
    exit 0
    ;;
esac
[ -n "${STUB_LOG:-}" ] && echo "$TMPDIR" >"$STUB_LOG"
[ -n "${STUB_ARGS:-}" ] && printf '%s\\n' "$@" >"$STUB_ARGS"
mkdir -p "$TMPDIR/cargo-mutants-stub-AAAAAA.tmp"
echo x >"$TMPDIR/cargo-mutants-stub-AAAAAA.tmp/file"
out=""
prev=""
for a in "$@"; do
    if [ "$prev" = "--output" ]; then
        out="$a"
        break
    fi
    prev="$a"
done
if [ -n "$out" ]; then
    mkdir -p "$out/mutants.out"
    if [ -n "${STUB_OUTCOMES_SRC:-}" ]; then
        cp "$STUB_OUTCOMES_SRC" "$out/mutants.out/outcomes.json"
    fi
    if [ -n "${STUB_MISSED_SRC:-}" ]; then
        cp "$STUB_MISSED_SRC" "$out/mutants.out/missed.txt"
    fi
fi
if [ -n "${STUB_STDOUT_SRC:-}" ]; then
    cat "$STUB_STDOUT_SRC"
fi
[ -n "${STUB_HANG:-}" ] && exec sleep 60
exit "${STUB_EXIT:-0}"
"""

STUB_GIT = """#!/usr/bin/env bash
if [ "${1:-}" = "show" ] && [ -n "${STUB_GIT_CT:-}" ]; then
    echo "$STUB_GIT_CT"
    exit 0
fi
exec /usr/bin/git "$@"
"""


def spike():
    d = os.path.join(ROOT, ".spike")
    os.makedirs(d, exist_ok=True)
    return d


def make_mutant_outcome(fpath, line, col, desc, summary="MissedMutant"):
    return {
        "scenario": {
            "Mutant": {
                "name": f"{fpath}:{line}:{col}: {desc}",
                "package": "gx-core",
                "file": fpath,
                "span": {"start": {"line": line, "column": col}, "end": {"line": line, "column": col + 1}},
                "replacement": "==",
                "genre": "BinaryOperator",
            }
        },
        "summary": summary,
    }


class ReportMutants(unittest.TestCase):
    def setUp(self):
        self.d = tempfile.mkdtemp(prefix="report-test-", dir=spike())
        self.addCleanup(shutil.rmtree, self.d, True)
        self.bin = os.path.join(self.d, "bin")
        os.makedirs(self.bin)
        cargo = os.path.join(self.bin, "cargo")
        with open(cargo, "w", encoding="utf-8") as f:
            f.write(STUB_CARGO)
        os.chmod(cargo, 0o755)
        git = os.path.join(self.bin, "git")
        with open(git, "w", encoding="utf-8") as f:
            f.write(STUB_GIT)
        os.chmod(git, 0o755)
        self.diff = os.path.join(self.d, "m.diff")
        with open(self.diff, "w", encoding="utf-8") as f:
            f.write(DIFF)
        self.scratch = os.path.join(self.d, "scratch")
        self.legacy = os.path.join(self.d, "legacy")
        self.out = os.path.join(self.d, "out")
        os.makedirs(self.legacy)
        os.makedirs(self.out)
        self.log = os.path.join(self.d, "tmpdir.txt")
        self.args_file = os.path.join(self.d, "args.txt")
        self.test_args_file = os.path.join(self.d, "test_args.txt")

    def env(self, **extra):
        e = dict(
            os.environ,
            REPORT_NO_TOOLS="1",
            REPORT_DIFF=self.diff,
            REPORT_SCRATCH=self.scratch,
            REPORT_OUT=self.out,
            LEGACY_TMP=self.legacy,
            STUB_LOG=self.log,
            STUB_ARGS=self.args_file,
            STUB_TEST_ARGS=self.test_args_file,
            HOME=self.d,
        )
        e["PATH"] = self.bin + ":" + os.environ["PATH"]
        e.update(extra)
        return e

    def write_file(self, name, content):
        p = os.path.join(self.d, name)
        with open(p, "w", encoding="utf-8") as f:
            f.write(content)
        return p

    def copies(self, d):
        return sorted(n for n in os.listdir(d) if n.startswith("cargo-mutants-")) if os.path.isdir(d) else []

    def run_report(self, cmd="mutants", **extra):
        return subprocess.run(
            ["bash", REPORT, cmd],
            env=self.env(**extra),
            capture_output=True,
            text=True,
            timeout=60,
        )

    def read_summary(self):
        with open(os.path.join(self.out, "mutants-summary.txt"), encoding="utf-8") as f:
            return dict(line.split("=", 1) for line in f.read().splitlines())

    def read_tsv(self):
        tsv = os.path.join(self.out, "mutants-survivors.tsv")
        with open(tsv, encoding="utf-8") as f:
            return [line.split("\t") for line in f.read().splitlines()]

    def test_tool_gets_a_disk_scratch_and_nothing_is_left(self):
        p = self.run_report(STUB_OUTCOMES_SRC=self.outcomes_of(1))
        self.assertEqual(p.returncode, 0, p.stderr)
        with open(self.log, encoding="utf-8") as f:
            self.assertEqual(f.read().strip(), self.scratch)
        self.assertTrue(self.scratch.startswith(os.path.join(ROOT, ".spike")))
        self.assertEqual(self.copies(self.scratch), [])

    def test_stale_copy_is_swept_at_start(self):
        stale = os.path.join(self.scratch, "cargo-mutants-old-ZZZZZZ.tmp")
        os.makedirs(stale)
        keep = os.path.join(self.scratch, "other")
        os.makedirs(keep)
        self.run_report()
        self.assertFalse(os.path.exists(stale))
        self.assertTrue(os.path.exists(keep))

    def test_sigterm_removes_the_copy(self):
        p = subprocess.Popen(
            ["bash", REPORT, "mutants"],
            env=self.env(STUB_HANG="1"),
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            start_new_session=True,
        )
        end = time.time() + 30
        while time.time() < end and not self.copies(self.scratch):
            time.sleep(0.05)
        self.assertTrue(self.copies(self.scratch), "the stub never made its copy")
        p.send_signal(signal.SIGTERM)
        # wait on the condition, not the clock: the copy is gone and the process has exited
        end = time.time() + 60
        while time.time() < end and (self.copies(self.scratch) or p.poll() is None):
            time.sleep(0.05)
        left, alive = self.copies(self.scratch), p.poll() is None
        if alive:
            p.kill()
        self.assertEqual(
            (left, alive),
            ([], False),
            "waited 60 s for the copy to be removed and the process to exit after SIGTERM",
        )
        p.communicate()

    def test_legacy_copies_swept_unless_in_use(self):
        repo = os.path.basename(ROOT)
        dead = os.path.join(self.legacy, f"cargo-mutants-{repo}-ABCDEF.tmp")
        busy = os.path.join(self.legacy, f"cargo-mutants-{repo}-GHIJKL.tmp")
        other = os.path.join(self.legacy, "cargo-mutants-elsewhere-ABCDEF.tmp")
        for d in (dead, busy, other):
            os.makedirs(d)
        user = subprocess.Popen(["sleep", "infinity"], cwd=busy)
        try:
            p = self.run_report()
        finally:
            user.kill()
            user.wait()
        self.assertFalse(os.path.exists(dead))
        self.assertTrue(os.path.exists(busy))
        self.assertTrue(os.path.exists(other))
        self.assertIn("removed 1 leaked", p.stdout)

    def test_baseline_failed_in_mutants_log_never_reports_no_survivors(self):
        stub_log = self.write_file(
            "baseline_fail.log",
            "Found 4 mutants to test\n"
            "FAILED   Unmutated baseline in 2s build + 1s test\n"
            "test corpus_check_damage ... FAILED\n"
            "ERROR cargo test failed in an unmutated tree, so no mutants were tested\n",
        )
        p = self.run_report(STUB_STDOUT_SRC=stub_log, STUB_EXIT="4")
        self.assertEqual(p.returncode, 1, p.stdout)
        self.assertIn("mutants: BASELINE FAILED; 0 mutants tested", p.stdout)
        self.assertIn("corpus_check_damage", p.stdout)
        self.assertNotIn("no survivors", p.stdout)
        self.assertEqual(self.read_summary()["status"], "baseline-failed")

    def test_baseline_failed_in_cargo_test_never_reports_no_survivors(self):
        p = self.run_report(STUB_CARGO_TEST_FAIL="1")
        self.assertEqual(p.returncode, 1, p.stdout)
        self.assertIn("mutants: FAIL: 0 of 1 mutants tested", p.stdout)
        self.assertIn("mutants: BASELINE FAILED; 0 mutants tested", p.stdout)
        self.assertIn("every_scenario_runs_on_the_core_engine", p.stdout)
        self.assertNotIn("no survivors", p.stdout)
        self.assertFalse(os.path.exists(self.args_file), "cargo mutants should not run after baseline failure")

    def test_zero_tested_never_reports_no_survivors(self):
        outcomes = self.write_file(
            "zero.json",
            json.dumps(
                {
                    "outcomes": [],
                    "total_mutants": 0,
                    "caught": 0,
                    "missed": 0,
                    "unviable": 0,
                    "timeout": 0,
                }
            ),
        )
        p = self.run_report(STUB_OUTCOMES_SRC=outcomes)
        self.assertEqual(p.returncode, 1, p.stdout)
        self.assertIn("mutants: 0 tested, 0 caught, 0 missed, 0 unviable, 0 timeout", p.stdout)
        self.assertNotIn("no survivors", p.stdout)
        self.assertEqual(self.read_summary(), {"status": "none-tested", "tried": "0", "survived": "0", "expected": "1"})

    def outcomes_of(self, n):
        return self.write_file(f"{n}.json", json.dumps({"outcomes": [], "total_mutants": n, "caught": n, "missed": 0,
                                                        "unviable": 0, "timeout": 0}))

    def test_under_a_quarter_of_the_sample_fails(self):
        # #6579: 3 to 19 of 123 to 150 were tested and the job was green in 7 of 7 runs. A deadline alone is no failure.
        p = self.run_report(STUB_LIST_COUNT="20", STUB_OUTCOMES_SRC=self.outcomes_of(4), STUB_EXIT="124")
        self.assertEqual(p.returncode, 1, p.stdout)
        self.assertIn("mutants: FAIL: 4 of 20 mutants tested, under 25%", p.stdout)
        self.assertIn("report: FAIL", p.stdout)
        p = self.run_report(STUB_LIST_COUNT="20", STUB_OUTCOMES_SRC=self.outcomes_of(5), STUB_EXIT="124")
        self.assertEqual(p.returncode, 0, p.stdout)
        self.assertIn("mutants: deadline reached after 5/20", p.stdout)

    def test_the_sample_is_spread_over_the_whole_diff(self):
        # Consecutive mutants are one file's: in 5 of 7 runs every survivor was in the diff's first file.
        p = self.run_report(STUB_LIST_COUNT="1386", STUB_OUTCOMES_SRC=self.outcomes_of(24), MUTANTS_MAX="24")
        self.assertEqual(p.returncode, 0, p.stdout)
        self.assertIn("mutants: 1386 mutants in the diff; testing 24, spread evenly (shard 0/58)", p.stdout)
        with open(self.args_file, encoding="utf-8") as f:
            args = f.read().splitlines()
        self.assertEqual(args[args.index("--shard") + 1], "0/58")
        self.assertIn("--sharding=round-robin", args)

    def test_in_place_mutates_the_checkout_and_keeps_its_build(self):
        self.run_report(REPORT_IN_PLACE="1")
        with open(self.args_file, encoding="utf-8") as f:
            self.assertIn("--in-place", f.read().splitlines())
        self.run_report()
        with open(self.args_file, encoding="utf-8") as f:
            self.assertNotIn("--in-place", f.read().splitlines())

    def test_two_missed_written_to_tsv_and_grouped_by_file(self):
        outcomes = self.write_file(
            "two_missed.json",
            json.dumps(
                {
                    "outcomes": [
                        make_mutant_outcome("crates/gx-core/src/exec.rs", 228, 12, "replace && with || in step_each"),
                        make_mutant_outcome("crates/gx-view/src/chars.rs", 413, 18, "replace == with != in calc"),
                        make_mutant_outcome("crates/gx-core/src/act.rs", 50, 9, "delete ! in enter", "CaughtMutant"),
                    ],
                    "total_mutants": 5,
                    "caught": 2,
                    "missed": 2,
                    "unviable": 1,
                    "timeout": 0,
                }
            ),
        )
        p = self.run_report(STUB_OUTCOMES_SRC=outcomes, STUB_EXIT="2")
        self.assertEqual(p.returncode, 0, p.stderr)
        self.assertIn("mutants: 5 tested, 2 caught, 2 missed, 1 unviable, 0 timeout", p.stdout)
        self.assertNotIn("no survivors", p.stdout)
        self.assertIn("  crates/gx-core/src/exec.rs:\n    L228: replace && with || in step_each", p.stdout)
        self.assertIn("  crates/gx-view/src/chars.rs:\n    L413: replace == with != in calc", p.stdout)

        rows = self.read_tsv()
        self.assertEqual(
            rows,
            [
                ["file", "line", "operator", "shard"],
                ["crates/gx-core/src/exec.rs", "228", "replace && with || in step_each", "0/1"],
                ["crates/gx-view/src/chars.rs", "413", "replace == with != in calc", "0/1"],
            ],
        )

        with open(self.test_args_file, encoding="utf-8") as f:
            test_args = f.read().splitlines()
        self.assertEqual(test_args, ["test", "-p", "gx-scenario", "--test", "tests", "real::"])

        with open(self.args_file, encoding="utf-8") as f:
            cm_args = f.read().splitlines()
        self.assertIn("--test-package", cm_args)
        self.assertEqual(cm_args[cm_args.index("--test-package") + 1], "gx-scenario")
        self.assertIn("--cargo-arg=--test", cm_args)
        self.assertIn("--cargo-arg=tests", cm_args)
        self.assertIn("--cargo-test-arg=real::", cm_args)
        self.assertIn("--timeout", cm_args)
        self.assertEqual(cm_args[cm_args.index("--timeout") + 1], "120")

    def test_all_caught_reports_no_survivors(self):
        outcomes = self.write_file(
            "all_caught.json",
            json.dumps(
                {
                    "outcomes": [
                        make_mutant_outcome("crates/gx-core/src/act.rs", 50, 9, "delete ! in enter", "CaughtMutant"),
                    ],
                    "total_mutants": 3,
                    "caught": 3,
                    "missed": 0,
                    "unviable": 0,
                    "timeout": 0,
                }
            ),
        )
        p = self.run_report(STUB_OUTCOMES_SRC=outcomes)
        self.assertEqual(p.returncode, 0, p.stderr)
        self.assertIn("mutants: 3 tested, 3 caught, 0 missed, 0 unviable, 0 timeout", p.stdout)
        self.assertIn("mutants: no survivors", p.stdout)
        self.assertEqual(self.read_tsv(), [["file", "line", "operator", "shard"]])
        self.assertEqual(self.read_summary(), {"status": "ok", "tried": "3", "survived": "0", "expected": "1"})

    def test_sweep_shard_is_deterministic_from_stub_head_date(self):
        outcomes = self.write_file(
            "sweep.json",
            json.dumps(
                {
                    "outcomes": [
                        make_mutant_outcome("crates/gx-core/src/mana.rs", 99, 5, "replace < with <= in pay"),
                    ],
                    "total_mutants": 2,
                    "caught": 1,
                    "missed": 1,
                    "unviable": 0,
                    "timeout": 0,
                }
            ),
        )
        # 1796198400 / 86400 == 20789; 20789 % 48 == 5
        p1 = self.run_report(
            "mutants-sweep",
            STUB_GIT_CT="1796198400",
            MUTANTS_SWEEP_SHARDS="48",
            STUB_LIST_COUNT="10",
            STUB_OUTCOMES_SRC=outcomes,
        )
        self.assertEqual(p1.returncode, 0, p1.stderr)
        with open(self.args_file, encoding="utf-8") as f:
            args1 = f.read().splitlines()

        p2 = self.run_report(
            "mutants-sweep",
            STUB_GIT_CT="1796198400",
            MUTANTS_SWEEP_SHARDS="48",
            STUB_LIST_COUNT="10",
            STUB_OUTCOMES_SRC=outcomes,
        )
        self.assertEqual(p2.returncode, 0, p2.stderr)
        with open(self.args_file, encoding="utf-8") as f:
            args2 = f.read().splitlines()

        self.assertEqual(args1, args2)
        self.assertEqual(args1[args1.index("--shard") + 1], "5/48")
        self.assertNotIn("--in-diff", args1)
        self.assertIn("crates/gx-core/src/**", args1)
        self.assertIn("crates/gx-view/src/**", args1)
        self.assertEqual(
            self.read_tsv(),
            [
                ["file", "line", "operator", "shard"],
                ["crates/gx-core/src/mana.rs", "99", "replace < with <= in pay", "5/48"],
            ],
        )

        # Next day advances shard to 6/48.
        p3 = self.run_report(
            "mutants-sweep",
            STUB_GIT_CT=str(1796198400 + 86400),
            MUTANTS_SWEEP_SHARDS="48",
            STUB_LIST_COUNT="10",
            STUB_OUTCOMES_SRC=outcomes,
        )
        self.assertEqual(p3.returncode, 0, p3.stderr)
        with open(self.args_file, encoding="utf-8") as f:
            args3 = f.read().splitlines()
        self.assertEqual(args3[args3.index("--shard") + 1], "6/48")

    def test_inner_deadline_reports_reached_and_writes_partial_survivors(self):
        outcomes = self.write_file(
            "partial.json",
            json.dumps(
                {
                    "outcomes": [
                        make_mutant_outcome("crates/gx-core/src/verify.rs", 20, 14, "replace < with == in frames"),
                    ],
                    "total_mutants": 1,
                    "caught": 0,
                    "missed": 1,
                    "unviable": 0,
                    "timeout": 0,
                }
            ),
        )
        p = self.run_report(
            "mutants-sweep",
            STUB_GIT_CT="1796198400",
            MUTANTS_SWEEP_SHARDS="48",
            # The stub exits as the inner timeout would (124) instead of hanging into a 1 s deadline:
            # SECONDS counts whole seconds, so a 1 s deadline could lapse before the stub even ran.
            # The real SIGTERM path is covered by the scratch-copy cleanup test above.
            MUTANTS_DEADLINE="60",
            STUB_LIST_COUNT="10",
            STUB_OUTCOMES_SRC=outcomes,
            STUB_EXIT="124",
        )
        self.assertEqual(p.returncode, 0, p.stderr)
        self.assertIn("mutants: deadline reached after 1/10 mutants in shard 5/48", p.stdout)
        self.assertIn("mutants: 1 tested, 0 caught, 1 missed, 0 unviable, 0 timeout", p.stdout)
        self.assertEqual(self.copies(self.scratch), [])
        self.assertEqual(
            self.read_tsv(),
            [
                ["file", "line", "operator", "shard"],
                ["crates/gx-core/src/verify.rs", "20", "replace < with == in frames", "5/48"],
            ],
        )

    def test_inner_deadline_enforces_real_timeout_on_hanging_stub(self):
        # `report.sh` wraps cargo-mutants in `timeout --signal=TERM --kill-after=20`. A stub that
        # exits 124 by itself (the test above) proves the reporting path, not the wrapper: only a
        # stub that really hangs shows the wrapper terminates it. 3 s is well above the 1 s
        # `SECONDS` tick, so the deadline is not a race.
        outcomes = self.write_file(
            "partial.json",
            json.dumps(
                {
                    "outcomes": [
                        make_mutant_outcome("crates/gx-core/src/verify.rs", 20, 14, "replace < with == in frames"),
                    ],
                    "total_mutants": 1,
                    "caught": 0,
                    "missed": 1,
                    "unviable": 0,
                    "timeout": 0,
                }
            ),
        )
        t0 = time.time()
        p = self.run_report(
            "mutants-sweep",
            STUB_GIT_CT="1796198400",
            MUTANTS_SWEEP_SHARDS="48",
            MUTANTS_DEADLINE="3",
            STUB_LIST_COUNT="10",
            STUB_OUTCOMES_SRC=outcomes,
            STUB_HANG="1",
        )
        elapsed = time.time() - t0
        self.assertEqual(p.returncode, 0, p.stderr)
        self.assertIn("mutants: deadline reached after 1/10 mutants in shard 5/48", p.stdout)
        self.assertEqual(self.copies(self.scratch), [])
        self.assertEqual(
            self.read_tsv(),
            [
                ["file", "line", "operator", "shard"],
                ["crates/gx-core/src/verify.rs", "20", "replace < with == in frames", "5/48"],
            ],
        )
        self.assertLess(elapsed, 15, "the inner deadline did not terminate the hanging stub")

    def test_survivors_classified_against_stub_lcov(self):
        lcov = self.write_file(
            "stub.lcov",
            (
                f"SF:{ROOT}/crates/gx-core/src/act.rs\n"
                "DA:468,12\n"
                "DA:470,0\n"
                "end_of_record\n"
            ),
        )
        missed = self.write_file(
            "missed.txt",
            (
                "crates/gx-core/src/act.rs:468:21: replace && with || in commit_body\n"
                "crates/gx-core/src/act.rs:470:9: delete ! in commit_body\n"
                "crates/gx-other/src/unlinked.rs:5:3: replace == with != in other_fn\n"
            ),
        )
        outcomes = self.write_file(
            "cov_missed.json",
            json.dumps(
                {
                    "outcomes": [
                        make_mutant_outcome("crates/gx-core/src/act.rs", 468, 21, "replace && with || in commit_body"),
                        make_mutant_outcome("crates/gx-core/src/act.rs", 470, 9, "delete ! in commit_body"),
                        make_mutant_outcome("crates/gx-other/src/unlinked.rs", 5, 3, "replace == with != in other_fn"),
                    ],
                    "total_mutants": 3,
                    "caught": 0,
                    "missed": 3,
                    "unviable": 0,
                    "timeout": 0,
                }
            ),
        )
        p = self.run_report(
            STUB_OUTCOMES_SRC=outcomes,
            STUB_MISSED_SRC=missed,
            REPORT_COVERAGE_LCOV=lcov,
            STUB_EXIT="2",
        )
        self.assertEqual(p.returncode, 0, p.stderr)
        self.assertIn(
            "mutants-coverage: 1 unreached, 1 reached not asserted, 1 unknown\n",
            p.stdout,
        )
        self.assertIn(
            "mutants-coverage: unreached (1):\n"
            "  crates/gx-core/src/act.rs:\n"
            "    L470: delete ! in commit_body\n",
            p.stdout,
        )
        self.assertIn(
            "mutants-coverage: reached not asserted (1):\n"
            "  crates/gx-core/src/act.rs:\n"
            "    L468: replace && with || in commit_body\n",
            p.stdout,
        )
        self.assertIn(
            "mutants-coverage: unknown (1):\n"
            "  crates/gx-other/src/unlinked.rs:\n"
            "    L5: replace == with != in other_fn\n",
            p.stdout,
        )
        out_json = os.path.join(os.path.dirname(lcov), "mutants-coverage.json")
        self.assertTrue(os.path.isfile(out_json))
        with open(out_json, encoding="utf-8") as fh:
            doc = json.load(fh)
        self.assertEqual(
            doc["counts"],
            {"reached": 1, "total": 3, "unknown": 1, "unreached": 1},
        )

    def test_missing_coverage_lcov_prints_notice_and_succeeds(self):
        missed = self.write_file(
            "missed_nocov.txt",
            "crates/gx-core/src/act.rs:468:21: replace && with || in commit_body\n",
        )
        outcomes = self.write_file(
            "nocov_missed.json",
            json.dumps(
                {
                    "outcomes": [
                        make_mutant_outcome("crates/gx-core/src/act.rs", 468, 21, "replace && with || in commit_body"),
                    ],
                    "total_mutants": 1,
                    "caught": 0,
                    "missed": 1,
                    "unviable": 0,
                    "timeout": 0,
                }
            ),
        )
        p = self.run_report(
            STUB_OUTCOMES_SRC=outcomes,
            STUB_MISSED_SRC=missed,
            REPORT_COVERAGE_LCOV=os.path.join(self.d, "absent.lcov"),
            STUB_EXIT="2",
        )
        self.assertEqual(p.returncode, 0, p.stderr)
        self.assertIn("mutants: no coverage data; survivors not classified", p.stdout)

# Stub release binaries for the checkers: STUB_MODE picks what they print.
STUB_TEMPLATE = """#!/usr/bin/env bash
[ "$STUB_MODE" = skip ] && exit 0
echo "rotate: finding scenarios/a/x.scn (Rotate(1)): life differs" >&2
echo "rotate: 4 of 5 passed, 1 findings, 0 misfits, 2 not eligible"
"""
STUB_OFFERS = """#!/usr/bin/env bash
if [ "$STUB_MODE" = skip ]; then echo "offers: SKIP: card data absent" >&2; exit 0; fi
if [ "$1" = "--hand" ]; then echo "offers: decisions=1 tried=1 completed=1 failed=0 errored=0 over_limit=0 abilities=1"; exit 0; fi
echo "FAIL seed=3 decision=7 action=0x40002800 card=2 board=[x y]"
echo "  replay: offers --lists D --table 1 --seed 3 --decision 7"
echo "offers: decisions=9 tried=9 completed=8 failed=1 errored=0 over_limit=0 abilities=4"
"""
STUB_BENCH = """#!/usr/bin/env bash
if [ "$STUB_MODE" = skip ]; then echo "cmdr_table: SKIP: card data absent"; exit 0; fi
echo "views: 10 decisions, chars equal a rebuild from zero at each"
"""
# Stub `cargo build` for checkers-build: records its argv, then STUB_BUILD picks the outcome
# (ok: writes the three binaries to STUB_BIN; fail: exit 101 with none; hang: sleeps past the deadline).
STUB_BUILD_CARGO = """#!/usr/bin/env bash
printf '%s\\n' "$@" >"$STUB_ARGS"
case "$STUB_BUILD" in
ok) for b in gx-template offers gx-bench; do printf '#!/bin/sh\\n' >"$STUB_BIN/$b"; chmod +x "$STUB_BIN/$b"; done
    echo "    Finished fast profile" ;;
fail) echo "error: could not compile gx-core" >&2; exit 101 ;;
hang) exec sleep 30 ;;
esac
"""


class ReportCheckers(unittest.TestCase):
    """The three scheduled checkers: one summary line each, NEW against the last artifact, SKIP counted."""

    def setUp(self):
        self.d = tempfile.mkdtemp(prefix="report-test-", dir=spike())
        self.addCleanup(shutil.rmtree, self.d, True)
        self.bins = os.path.join(self.d, "release")
        os.makedirs(self.bins)
        for name, text in (("gx-template", STUB_TEMPLATE), ("offers", STUB_OFFERS), ("gx-bench", STUB_BENCH)):
            path = os.path.join(self.bins, name)
            with open(path, "w", encoding="utf-8") as f:
                f.write(text)
            os.chmod(path, 0o755)
        self.out = os.path.join(self.d, "out")
        self.prev = os.path.join(self.d, "prev")

    def run_report(self, cmd="checkers", **extra):
        env = dict(os.environ, REPORT_NO_TOOLS="1", REPORT_NO_BUILD="1", REPORT_OUT=self.out,
                   REPORT_BIN=self.bins, REPORT_PREV=self.prev, HOME=self.d, GITHUB_ACTIONS="")
        env.update(extra)
        return subprocess.run(["bash", REPORT, cmd], env=env, capture_output=True, text=True, timeout=60)

    def test_findings_are_new_without_an_earlier_artifact(self):
        p = self.run_report()
        self.assertEqual(p.returncode, 0, p.stderr)
        self.assertIn("NEW relations: rotate scenarios/a/x.scn Rotate(1)", p.stdout)
        self.assertIn("NEW offers: FAIL seed=3 decision=7 action=0x40002800 card=2 table=1", p.stdout)
        self.assertIn("checker relations: FINDINGS findings=1 new=1 (no earlier artifact)", p.stdout)
        self.assertIn("checker cmdr: OK findings=0 new=0", p.stdout)
        self.assertIn("checkers: 3 steps, 3 ran, 0 SKIP, 0 stopped, 0 not run, findings=2 new=2", p.stdout)
        self.assertTrue(os.path.isfile(os.path.join(self.out, "checkers", "offers.log")))

    def test_a_key_in_the_last_artifact_is_not_new(self):
        self.run_report()
        os.makedirs(self.prev)
        for k in ("relations", "offers"):
            shutil.copy(os.path.join(self.out, "checkers", k + ".keys"), self.prev)
        p = self.run_report()
        self.assertNotIn("NEW ", p.stdout)
        self.assertIn("checker relations: FINDINGS findings=1 new=0", p.stdout)
        self.assertIn("findings=2 new=0", p.stdout)

    def test_a_missing_release_is_a_counted_skip(self):
        p = self.run_report(STUB_MODE="skip")
        self.assertEqual(p.returncode, 0, p.stderr)
        self.assertIn("checker offers: SKIP", p.stdout)
        self.assertIn("checker cmdr: SKIP", p.stdout)
        self.assertIn("checkers: 3 steps, 1 ran, 2 SKIP, 0 stopped, 0 not run", p.stdout)

    def test_a_missing_binary_fails_the_step_and_a_deadline_is_a_stop(self):
        # #6579: a step that ran nothing exits 1 (it printed ERROR and went green 8 runs in a row).
        os.remove(os.path.join(self.bins, "gx-bench"))
        p = self.run_report()
        self.assertEqual(p.returncode, 1, p.stdout)
        self.assertIn("checker cmdr: ERROR", p.stdout)
        self.assertIn("checker cmdr: FAIL: no binary in", p.stdout)
        self.assertIn("checkers: 3 steps, 2 ran, 0 SKIP, 0 stopped, 1 not run", p.stdout)
        self.assertEqual(self.run_report("relations").returncode, 0)
        self.assertEqual(self.run_report("cmdr-check").returncode, 1)
        slow = os.path.join(self.bins, "gx-template")
        with open(slow, "w", encoding="utf-8") as f:
            f.write("#!/usr/bin/env bash\nexec sleep 30\n")
        p = self.run_report("relations", RELATIONS_DEADLINE="1")
        self.assertIn("checker relations: STOPPED", p.stdout)
        self.assertEqual(p.returncode, 0, p.stdout)

    def test_zero_steps_ran_fails_the_summary(self):
        p = self.run_report(REPORT_BIN=os.path.join(self.d, "empty"))
        self.assertEqual(p.returncode, 1, p.stdout)
        self.assertIn("checkers: 3 steps, 0 ran, 0 SKIP, 0 stopped, 3 not run", p.stdout)
        self.assertIn("checkers-summary: FAIL: 0 of 3 steps ran", p.stdout)
        self.assertEqual(self.run_report("checkers-summary").returncode, 1)
        # Findings alone never fail.
        p = self.run_report()
        self.assertEqual(p.returncode, 0, p.stdout)
        self.assertEqual(self.run_report("checkers-summary").returncode, 0)

    def build(self, mode, **extra):
        cargo_bin = os.path.join(self.d, ".cargo", "bin")
        os.makedirs(cargo_bin, exist_ok=True)
        with open(os.path.join(cargo_bin, "cargo"), "w", encoding="utf-8") as f:
            f.write(STUB_BUILD_CARGO)
        os.chmod(os.path.join(cargo_bin, "cargo"), 0o755)
        built = os.path.join(self.d, "fast")
        os.makedirs(built, exist_ok=True)
        args = os.path.join(self.d, "build-args.txt")
        p = self.run_report("checkers-build", REPORT_NO_BUILD="", REPORT_BIN=built, STUB_BIN=built,
                            STUB_BUILD=mode, STUB_ARGS=args, **extra)
        return p, args

    def test_the_build_makes_three_fast_binaries(self):
        p, args = self.build("ok")
        self.assertEqual(p.returncode, 0, p.stdout)
        self.assertIn("checkers-build: 3 of 3 binaries in", p.stdout)
        with open(args, encoding="utf-8") as f:
            argv = f.read().split()
        self.assertEqual(argv[:3], ["build", "--profile", "fast"])
        self.assertNotIn("--release", argv)

    def test_a_failed_or_stopped_build_fails(self):
        p, _ = self.build("fail")
        self.assertEqual(p.returncode, 1, p.stdout)
        self.assertIn("checkers-build: FAIL: cargo exit 101; no gx-template offers gx-bench in", p.stdout)
        self.assertIn("could not compile", p.stdout)
        p, _ = self.build("hang", CHECKERS_BUILD_DEADLINE="1")
        self.assertEqual(p.returncode, 1, p.stdout)
        self.assertIn("checkers-build: FAIL: stopped at the 1s deadline; no gx-template offers gx-bench", p.stdout)


if __name__ == "__main__":
    unittest.main()
