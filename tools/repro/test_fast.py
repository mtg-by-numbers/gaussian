"""tools/repro/fast.sh: arguments, the commands each mode runs, and the PGO run files (seconds, no cargo)."""
import os
import subprocess
import tomllib
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
FAST = os.path.join(HERE, "fast.sh")
PGO = os.path.join(ROOT, "runs", "pgo")


def fast(*args):
    p = subprocess.run(["bash", FAST, *args], capture_output=True, text=True, cwd=ROOT)
    return p.returncode, p.stdout, p.stderr


class Args(unittest.TestCase):
    def test_help(self):
        code, out, _ = fast("--help")
        self.assertEqual(code, 0)
        self.assertIn("--mode pgo|pgo-native|release|native", out)
        self.assertIn("--bin play|gx-bench", out)

    def test_bad_mode_and_argument(self):
        self.assertEqual(fast("--mode", "fastest")[0], 2)
        self.assertEqual(fast("--frobnicate")[0], 2)


class DryRun(unittest.TestCase):
    def plan(self, *args):
        code, out, err = fast("--dry-run", *args)
        self.assertEqual(code, 0, err)
        return out, err

    def test_pgo_instruments_trains_merges_and_uses_the_profile(self):
        out, err = self.plan("--mode", "pgo")
        steps = [line for line in err.splitlines() if line.startswith("+ ")]
        gen = next(i for i, s in enumerate(steps) if "profile-generate=" in s)
        train = [i for i, s in enumerate(steps) if "GX_DECKS_DIR=" in s and "train-" in s]
        merge = next(i for i, s in enumerate(steps) if "llvm-profdata merge" in s)
        use = next(i for i, s in enumerate(steps) if "profile-use=" in s)
        self.assertEqual(len(train), len([f for f in os.listdir(PGO) if f.startswith("train-")]))
        self.assertTrue(gen < min(train) and max(train) < merge < use)
        self.assertNotIn("target-cpu=native", err)
        self.assertRegex(out.strip().splitlines()[-1], r"^fast: .*/fast-pgo/play \(pgo\) at [0-9a-f]+$")

    def test_bin_gx_bench_trains_on_games_and_builds_that_binary(self):
        out, err = self.plan("--mode", "pgo", "--bin", "gx-bench")
        steps = [line for line in err.splitlines() if line.startswith("+ ")]
        self.assertEqual(sum("--bin gx-bench" in s for s in steps), 2)
        self.assertNotIn("--bin play", err)
        train = [i for i, s in enumerate(steps) if "release/gx-bench --random-game" in s or "gx-bench real_cmdr_whole" in s]
        merge = next(i for i, s in enumerate(steps) if "llvm-profdata merge" in s)
        self.assertEqual(len(train), 2)
        self.assertLess(max(train), merge)
        self.assertRegex(out.strip().splitlines()[-1], r"/fast-gx-bench-pgo/gx-bench \(pgo\) at [0-9a-f]+$")

    def test_bin_gx_bench_has_no_check_and_bad_bin_fails(self):
        self.assertEqual(fast("--dry-run", "--bin", "gx-bench", "--check")[0], 2)
        self.assertEqual(fast("--bin", "other")[0], 2)

    def test_native_modes_add_target_cpu(self):
        _, err = self.plan("--mode", "pgo-native")
        self.assertIn("profile-use=", err)
        self.assertIn("target-cpu=native", err)
        _, err = self.plan("--mode", "native")
        self.assertIn("target-cpu=native", err)
        self.assertNotIn("profile-", err)

    def test_release_builds_once(self):
        _, err = self.plan("--mode", "release")
        self.assertEqual(err.count("cargo build"), 1)
        self.assertNotIn("profile-", err)

    def test_check_plays_every_check_file_with_both_binaries(self):
        out, err = self.plan("--mode", "release", "--check", "--out", "/nowhere")
        checks = sorted(f for f in os.listdir(PGO) if f.startswith("check-"))
        self.assertEqual(err.count("+ play runs/pgo/check-"), 2 * len(checks))
        self.assertTrue(out.strip().endswith("same games as release"))


class RunFiles(unittest.TestCase):
    def load(self, name):
        with open(os.path.join(PGO, name), "rb") as f:
            return tomllib.load(f)

    def test_training_covers_both_seat_counts_and_both_policies(self):
        train = [self.load(f) for f in sorted(os.listdir(PGO)) if f.startswith("train-") and f.endswith(".toml")]
        seats = {t.get("game", {}).get("seats", 4) for t in train}
        policies = {t["seat"][0]["policy"] for t in train if t.get("game", {}).get("seats", 4) == 4}
        self.assertEqual(seats, {2, 4})
        self.assertEqual(policies, {"commander", "uniform"})

    def test_training_never_plays_a_bench_seed_and_records_nothing(self):
        for f in (f for f in os.listdir(PGO) if f.endswith(".toml")):
            run = self.load(f)["run"]
            self.assertIs(run["record"], False, f)
            if f.startswith("train-"):
                self.assertGreaterEqual(run["seeds"][0], 9001, f)


if __name__ == "__main__":
    unittest.main()
