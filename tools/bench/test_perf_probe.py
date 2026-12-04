"""Tests for tools/bench/perf_probe.py: the parse, the differencing, the NO COUNTER answer and --compare.

  python3 -m unittest tools/bench/test_perf_probe.py

Nothing here runs perf, valgrind or cargo: a fake `perf` on PATH answers with a count that is a
known function of the unit count, and a fake gx-bench lists one row.
"""
import io
import json
import os
import sys
import tempfile
import unittest
import unittest.mock
from contextlib import redirect_stderr, redirect_stdout

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import perf_probe as p  # noqa: E402
import run  # noqa: E402

# A `perf` that counts 1000 + 10 * n instructions, so one unit is 10 instructions. It logs the
# working directory and environment each measured run got, to prove the fixed-length link. The
# log path is baked in: a measured run gets MEASURE_ENV and nothing else.
FAKE_PERF = """#!/bin/sh
if [ "$1" = "--version" ]; then echo "perf version 0.0 (fake)"; exit 0; fi
printf '%s|%s|%s\\n' "$PWD" "$PATH" "$5" >> "@LOG@"
if [ "$5" = "true" ]; then printf '1,,instructions:u,0,100.00\\n' >&2; exit 0; fi
n="$7"
case "$n" in
  ''|*[!0-9]*) echo "perf: no count" >&2; exit 1 ;;
esac
printf '%s,,instructions:u,0,100.00\\n' "$((1000 + 10 * n))" >&2
exit 0
"""

FAKE_BIN = """#!/bin/sh
if [ "$1" = "--list" ]; then printf 'transition\\t4\\t2\\t\\tunit\\n'; fi
exit 0
"""

# perf that cannot count: a paranoid kernel, and one that answers <not supported>.
FAKE_DENIED = """#!/bin/sh
if [ "$1" = "--version" ]; then echo "perf version 0.0 (fake)"; exit 0; fi
echo "Access to performance monitoring and observability operations is limited" >&2
exit 255
"""

FAKE_UNSUPPORTED = """#!/bin/sh
if [ "$1" = "--version" ]; then echo "perf version 0.0 (fake)"; exit 0; fi
printf '<not supported>,,instructions:u,0,0.00\\n' >&2
exit 0
"""


def script(path, text):
    with open(path, "w") as f:
        f.write(text)
    os.chmod(path, 0o755)
    return path


def write_json(path, doc):
    with open(path, "w") as f:
        json.dump(doc, f)
    return path


def probe_doc(sha, rows, commit="abc"):
    return {"schema": 1, "commit": commit, "binary_sha256": sha, "repeats": 3,
            "env": {"counter": "perf version 0.0", "cpu": "x86_64"}, "results": rows}


class Parse(unittest.TestCase):
    def test_the_count_is_read_from_the_event_column(self):
        self.assertEqual(p.parse_count("12345,,instructions:u,146399,100.00,,\n"), 12345)
        self.assertEqual(p.parse_count("1,,instructions:u,0,100.00\n"), 1)

    def test_a_missing_counter_reads_as_none(self):
        for text in ("<not supported>,,instructions:u,0,0.00\n", "<not counted>,,instructions:u,0,0\n", "", None):
            self.assertIsNone(p.parse_count(text))


class Fake(unittest.TestCase):
    """The fake counter and binary on PATH, with the pinned binary and the scratch directory diverted."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.dir = self.tmp.name
        self.log = os.path.join(self.dir, "perf.log")
        self.perf = script(os.path.join(self.dir, "perf"), FAKE_PERF.replace("@LOG@", self.log))
        self.bin = script(os.path.join(self.dir, "gx-bench-fake"), FAKE_BIN)
        self.saved = {k: os.environ.get(k) for k in ("PATH", run.SCRATCH_ENV, run.TIMEOUT_ENV)}
        os.environ.update({"PATH": self.dir + os.pathsep + (self.saved["PATH"] or ""),
                           run.SCRATCH_ENV: os.path.join(self.dir, "scratch")})
        os.environ.pop(run.TIMEOUT_ENV, None)
        self.pins = dict(run.PINNED)
        self.patcher = unittest.mock.patch.object(run, "BIN", self.bin)
        self.patcher.start()
        run.PINNED.update(path=None, sha256=None)

    def tearDown(self):
        self.patcher.stop()
        run.PINNED.clear()
        run.PINNED.update(self.pins)
        for k, v in self.saved.items():
            os.environ.pop(k, None)
            if v is not None:
                os.environ[k] = v

    def use(self, text):
        """Point PATH at a different fake perf."""
        script(self.perf, text)

    def main(self, argv):
        out, err = io.StringIO(), io.StringIO()
        with redirect_stdout(out), redirect_stderr(err):
            rc = p.main(argv)
        return rc, out.getvalue()

    def bench(self):
        run.pin_binary()
        return {p.r.key(b): b for b in run.listing()}["transition@4"]


class Measure(Fake):
    def test_the_unit_count_is_differenced_like_run_measure(self):
        # 1000 + 10 * n over (1000, 5000) units of 2: (51000 - 11000) / (4000 * 2) = 5.0
        row = p.measure(self.bench(), 3)
        self.assertEqual(row["backend"], "perf")
        self.assertEqual((row["n_small"], row["n_large"]), (1000, 5000))
        self.assertEqual(row["instructions"], 5.0)
        self.assertEqual(len(row["runs"]), 3)
        self.assertEqual(row["spread"], 0.0)
        self.assertEqual((row["min"], row["max"]), (5.0, 5.0))
        self.assertLess(row["seconds_per_pair"], 60)

    def test_each_count_runs_from_the_fixed_length_link_in_measure_env(self):
        p.measure(self.bench(), 1)
        with open(self.log) as f:
            lines = [ln.split("|") for ln in f.read().splitlines() if ln.split("|")[2] == "./gx-bench"]
        self.assertEqual(len(lines), 2, "one lo and one hi count")
        for cwd, env, _ in lines:
            self.assertTrue(cwd.startswith(os.path.join(self.dir, "scratch")), cwd)
            self.assertEqual(len(os.path.basename(cwd)), len("pp12345678"), "a fixed-length path")
            self.assertEqual(env, run.MEASURE_ENV["PATH"])

    def test_a_count_that_does_not_parse_is_an_error_not_a_number(self):
        self.use(FAKE_DENIED)
        row = p.measure(self.bench(), 1)
        self.assertIsNone(row.get("instructions"))
        self.assertIn("Access to performance monitoring", row["error"])


class Preflight(Fake):
    def test_no_counter_answers_on_one_line_and_exits_three(self):
        self.use(FAKE_DENIED)
        rc, out = self.main(["--no-build"])
        self.assertEqual(rc, p.EXIT_NO_COUNTER)
        self.assertEqual(out.strip().splitlines().__len__(), 1, out)
        self.assertTrue(out.startswith("perf-probe: NO COUNTER ("), out)
        self.assertIn("Access to performance monitoring", out)

    def test_an_unsupported_event_answers_too(self):
        self.use(FAKE_UNSUPPORTED)
        rc, out = self.main(["--no-build", "--rows", "transition@4"])
        self.assertEqual(rc, p.EXIT_NO_COUNTER)
        self.assertIn("NO COUNTER", out)

    def test_a_working_counter_reports_the_json_and_the_table(self):
        out_json = os.path.join(self.dir, "probe.json")
        rc, out = self.main(["--no-build", "--rows", "transition@4", "--repeats", "2", "--out", out_json])
        self.assertEqual(rc, 0, out)
        with open(out_json) as f:
            doc = json.load(f)
        self.assertEqual(doc["schema"], p.SCHEMA)
        self.assertEqual(doc["repeats"], 2)
        self.assertEqual(len(doc["binary_sha256"]), 64)
        self.assertNotEqual(doc["commit"], "")
        for k in ("counter", "cpu", "libc", "kernel"):
            self.assertIn(k, doc["env"])
        self.assertIn("perf_event_paranoid", doc["env"])
        self.assertEqual(p.r.key(doc["results"][0]), "transition@4")
        self.assertIn("transition@4", out)
        self.assertIn("wrote", out)

    def test_an_unknown_row_is_refused(self):
        rc, out = self.main(["--no-build", "--rows", "nope@4"])
        self.assertEqual(rc, 1)
        self.assertIn("does not list nope@4", out)

    def test_a_missing_binary_is_refused(self):
        os.unlink(self.bin)
        rc, out = self.main(["--no-build", "--rows", "transition@4"])
        self.assertEqual(rc, 1)
        self.assertIn("is absent", out)


class Compare(Fake):
    def files(self, a, b):
        pa, pb = os.path.join(self.dir, "a.json"), os.path.join(self.dir, "b.json")
        write_json(pa, a)
        write_json(pb, b)
        return pa, pb

    def row(self, name, seats, instr):
        return {"bench": name, "seats": seats, "per": 2, "n_small": 100, "n_large": 500, "instructions": instr}

    def test_two_runs_of_one_binary_are_compared(self):
        a = probe_doc("aa", [dict(self.row("transition", 4, 1000.0), spread=0.001)])
        b = probe_doc("aa", [dict(self.row("transition", 4, 1010.0), spread=0.02)])
        rc, out = self.main(["--compare", *self.files(a, b)])
        self.assertEqual(rc, 0, out)
        self.assertIn("transition@4", out)
        self.assertIn("+1.000%", out)
        self.assertIn("2.000%", out, "the larger of the two spreads")

    def test_two_different_binaries_are_refused(self):
        a = probe_doc("aa", [self.row("transition", 4, 1000.0)])
        b = probe_doc("bb", [self.row("transition", 4, 1000.0)])
        rc, out = self.main(["--compare", *self.files(a, b)])
        self.assertEqual(rc, p.EXIT_BAD_COMPARE)
        self.assertIn("REFUSED", out)
        self.assertIn("only one build is ever compared", out)

    def test_a_file_without_a_binary_sha_is_refused(self):
        a = probe_doc(None, [self.row("transition", 4, 1000.0)])
        b = probe_doc(None, [self.row("transition", 4, 1000.0)])
        rc, _ = self.main(["--compare", *self.files(a, b)])
        self.assertEqual(rc, p.EXIT_BAD_COMPARE)

    def test_a_row_only_one_file_measured_still_lines_up(self):
        a = probe_doc("aa", [self.row("transition", 4, 1000.0), self.row("legal", 4, 200.0)])
        b = probe_doc("aa", [self.row("legal", 4, 200.0)])
        rc, out = self.main(["--compare", *self.files(a, b)])
        self.assertEqual(rc, 0)
        self.assertEqual(sum(1 for ln in out.splitlines() if ln.startswith(("transition@4", "legal@4"))), 2)


class AgainstBaseline(Fake):
    def test_the_ratio_is_printed_and_no_row_is_judged(self):
        rc, out = self.main(["--no-build", "--against-baseline", "--rows", "transition@4", "--repeats", "1"])
        self.assertEqual(rc, 0, out)
        self.assertIn("transition@4", out)
        self.assertIn("ratio", out)
        self.assertIn("no row is judged", out)
        for word in ("PASS", "FAIL", "verdict", "REGRESSED"):
            self.assertNotIn(word, out)

    def test_a_row_the_baseline_does_not_hold_prints_no_ratio(self):
        rc, out = self.main(["--no-build", "--against-baseline", "--rows", "transition@4"])
        self.assertEqual(rc, 0)
        self.assertNotIn("no baseline", out)


class Rows(unittest.TestCase):
    def test_the_default_rows_are_the_gated_ones(self):
        rows = p.gated_rows()
        self.assertIn("transition@4", rows)
        self.assertIn("real_cmdr_game@4", rows)
        self.assertEqual(len(rows), len(set(rows)))

    def test_the_probe_changes_no_gate(self):
        self.assertFalse(hasattr(p, "compare_verdict"))
        self.assertEqual(p.r.DEFAULT_TOLERANCE_PCT, 2.0)


if __name__ == "__main__":
    unittest.main()
