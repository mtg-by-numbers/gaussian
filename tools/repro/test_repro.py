"""Argument handling and manifest format of tools/repro (seconds, no cargo)."""
import contextlib
import io
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import repro  # noqa: E402


def run(argv):
    buf = io.StringIO()
    with contextlib.redirect_stdout(buf):
        code = repro.main(argv)
    return code, buf.getvalue()


class Manifest(unittest.TestCase):
    def write(self, text):
        d = tempfile.mkdtemp(dir=os.environ.get("GX_BENCH_SCRATCH") or None)
        p = os.path.join(d, "manifest.tsv")
        with open(p, "w") as f:
            f.write(text)
        return p

    def test_round_trip(self):
        line = repro.manifest_line("gx-server", "tcp_game", "/b/gx-server.tcp_game", "abc1234567")
        rows = repro.read_manifest(self.write(line + "\n"))
        self.assertEqual(rows, [("gx-server", "tcp_game", "/b/gx-server.tcp_game", "abc1234567")])

    def test_malformed_line_is_an_error(self):
        with self.assertRaises(ValueError):
            repro.read_manifest(self.write("gx-server\ttcp_game\tonly-three\n"))

    def test_find(self):
        rows = [("a", "t1", "/p", "s"), ("a", "t2", "/q", "s")]
        self.assertEqual(repro.find(rows, "a", "t2")[2], "/q")
        with self.assertRaises(repro.Usage):
            repro.find(rows, "a", "nope")
        # A file's tests are a module of the crate's one binary, `tests`.
        rows.append(("a", "tests", "/all", "s"))
        self.assertEqual(repro.find(rows, "a", "some_file")[1:3], ("tests", "/all"))

    def test_flake_with_fake_manifest(self):
        d = tempfile.mkdtemp(dir=os.environ.get("GX_BENCH_SCRATCH") or None)
        ok = os.path.join(d, "ok.sh")
        with open(ok, "w") as f:
            f.write("#!/bin/sh\nexit 0\n")
        os.chmod(ok, 0o755)
        mf = self.write(repro.manifest_line("fakecrate", "t", ok, "s") + "\n")
        code, out = run(["flake", "fakecrate", "t", "3", "--load", "2", "--manifest", mf])
        self.assertEqual(code, 0)
        self.assertIn("flake: 3/3 passed", out)


class CacheKey(unittest.TestCase):
    def test_dir_is_keyed_by_profile(self):
        fast = repro.default_dir("abc1234567")
        rel = repro.default_dir("abc1234567", "release")
        self.assertNotEqual(fast, rel)
        self.assertTrue(fast.endswith("abc1234567-fast") and rel.endswith("abc1234567-release"))

    def test_build_refuses_an_unknown_profile(self):
        with self.assertRaises(repro.Usage):
            repro.build(profile="dev")


class Pkg(unittest.TestCase):
    def test_package_name(self):
        self.assertEqual(repro.package_name("path+file:///w/crates/gx-server#0.0.0", "x"), "gx-server")
        self.assertEqual(repro.package_name("registry+https://h/idx#serde@1.0.1", "x"), "serde")
        self.assertEqual(repro.package_name("gx-a 0.0.0 (path+file:///w)", "x"), "gx-a")


class Args(unittest.TestCase):
    def test_row_syntax(self):
        self.assertEqual(repro.parse_row("real_cmdr_game@4"), ("real_cmdr_game", 4))
        for bad in ("real_cmdr_game", "x@", "@4", "a@b"):
            with self.assertRaises(repro.Usage):
                repro.parse_row(bad)

    def test_cost_bad_row_exits_2(self):
        code, out = run(["cost", "nonsense"])
        self.assertEqual(code, 2)
        self.assertIn("usage", out)

    def test_seed_rejects_other_seat_counts(self):
        code, out = run(["seed", "3", "--seats", "2"])
        self.assertEqual(code, 2)
        self.assertIn("four", out)

    def test_flake_rejects_zero(self):
        code, _ = run(["flake", "c", "t", "0"])
        self.assertEqual(code, 2)

    def test_seed_runfile_is_one_seed(self):
        path, out, cap = repro.seed_runfile(7, 10)
        text = open(path).read()
        self.assertIn("seeds = [7, 7]", text)
        self.assertEqual(cap, 4000)
        self.assertTrue(out.endswith("seed7.jsonl"))


if __name__ == "__main__":
    unittest.main()
