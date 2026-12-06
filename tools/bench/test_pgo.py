"""Tests for tools/bench/pgo.sh: the plan it prints, from its --dry-run output.

  python3 -m unittest tools/bench/test_pgo.py

No test builds, plays a training game, or calls valgrind: every case reads the plan
`pgo.sh --dry-run` prints (its own commands, in order) and checks it. The plan is
the contract: the two cargo commands (which flags, which target directory), the
merge step, every gated row at both of its counts, and the training and measure
seeds being disjoint, so a measured game is never one the profile trained on.
"""

import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import run  # noqa: E402

ROOT = run.ROOT
SCRIPT = os.path.join(ROOT, "tools", "bench", "pgo.sh")
GATE_ROWS = os.path.join(ROOT, "tools", "bench", "gate-rows.json")
GEN = os.path.join(ROOT, "target", "pgo-gen")
OUT = os.path.join(ROOT, "target", "pgo")
PROFDATA = os.path.join(GEN, "merged.profdata")


def pgo(*args):
    return subprocess.run(["bash", SCRIPT, *args], cwd=ROOT, capture_output=True, text=True)


def missing_tool():
    """Why pgo.sh cannot plan here (no rustc, or no llvm-profdata in rustc's sysroot), else None.

    The same check as pgo.sh's find_profdata, made directly rather than read from its stderr.
    """
    try:
        sysroot = subprocess.run(["rustc", "--print", "sysroot"], capture_output=True, text=True, cwd=ROOT)
        info = subprocess.run(["rustc", "-vV"], capture_output=True, text=True, cwd=ROOT)
    except OSError:
        return "rustc is not on PATH"
    if sysroot.returncode != 0 or info.returncode != 0:
        return "rustc does not run here"
    host = next((ln[6:] for ln in info.stdout.splitlines() if ln.startswith("host: ")), "")
    tool = os.path.join(sysroot.stdout.strip(), "lib", "rustlib", host, "bin", "llvm-profdata")
    if not os.access(tool, os.X_OK):
        return f"llvm-profdata is not installed for {host} (rustup component add llvm-tools)"
    return None


def plan_lines():
    """The lines `pgo.sh --dry-run` prints; skip the class when the toolchain lacks llvm-tools."""
    p = pgo("--dry-run")
    if p.returncode != 0:
        why = missing_tool()
        if why:
            raise unittest.SkipTest(f"pgo.sh needs a tool this box lacks: {why}")
        raise AssertionError(f"pgo.sh --dry-run failed ({p.returncode}): {p.stderr}")
    return p.stdout.splitlines()


def training_runs(lines):
    """(bench, count, seats) for every training run: the planned lines that carry a profile file."""
    out = []
    for line in lines:
        fields = line.split()
        if any(f.startswith("LLVM_PROFILE_FILE=") for f in fields):
            out.append(tuple(fields[-3:]))
    return out


class Plan(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.lines = plan_lines()

    def test_two_builds_and_their_flags(self):
        builds = [ln for ln in self.lines if ln.startswith("env RUSTFLAGS=") and " cargo build " in f"{ln} "]
        self.assertEqual(len(builds), 2, builds)
        for line in builds:
            self.assertIn("--profile release", line)
            self.assertIn("-p gx-bench --bin gx-bench", line)
        gen, use = builds
        self.assertIn(f"-Cprofile-generate={GEN}/profraw", gen)
        self.assertIn(f"--target-dir {GEN}", gen)
        self.assertIn(f"-Cprofile-use={PROFDATA}", use)
        self.assertIn(f"--target-dir {OUT}", use)

    def test_merge_step_reads_the_raw_profiles(self):
        merge = [ln for ln in self.lines if "llvm-profdata" in ln and " merge " in ln]
        self.assertEqual(len(merge), 1, merge)
        self.assertIn(f"-sparse -o {PROFDATA} {GEN}/profraw/*.profraw", merge[0])

    def test_training_and_measure_seeds_are_disjoint(self):
        pairs = []
        for line in self.lines:
            fields = line.split()
            for i, f in enumerate(fields):
                if f == "--random-game":
                    pairs.append((int(fields[i + 1]), int(fields[i + 2])))
        self.assertEqual(len(pairs), 2, pairs)
        trained = set(range(pairs[0][0], pairs[0][0] + pairs[0][1]))
        measured = set(range(pairs[1][0], pairs[1][0] + pairs[1][1]))
        self.assertEqual(pairs[0][0], 1, "training starts at seed 1")
        self.assertEqual(len(trained & measured), 0, sorted(trained & measured)[:5])

    def test_every_gated_row_is_trained_at_both_counts(self):
        wanted = set()
        with open(GATE_ROWS) as f:
            keys = json.load(f)["rows"]
        for key in keys:
            bench, seats = key.split("@")
            for n in run.COUNTS.get(bench, (100, 500)):
                wanted.add((bench, str(n), seats))
        runs = set(training_runs(self.lines))
        self.assertEqual(wanted - runs, set())
        # The gated rows at both counts and the two game runs, nothing else.
        self.assertEqual(len(runs), len(wanted) + 2)

    def test_prints_the_optimised_binary_last(self):
        self.assertEqual(self.lines[-1], os.path.join(OUT, "release", "gx-bench"))

    def test_dry_run_creates_nothing(self):
        tmp = tempfile.mkdtemp()
        try:
            gen, out = os.path.join(tmp, "gen"), os.path.join(tmp, "out")
            env = dict(os.environ, GX_PGO_GEN_DIR=gen, GX_PGO_OUT_DIR=out)
            p = subprocess.run(["bash", SCRIPT, "--dry-run"], cwd=ROOT, env=env, capture_output=True, text=True)
            self.assertEqual(p.returncode, 0, p.stderr)
            self.assertFalse(os.path.exists(gen) or os.path.exists(out), "a dry run made a directory")
        finally:
            shutil.rmtree(tmp)

    def test_unknown_argument_is_a_usage_error(self):
        p = pgo("--bad")
        self.assertEqual(p.returncode, 2)
        self.assertIn("unknown argument", p.stderr)


if __name__ == "__main__":
    unittest.main()
