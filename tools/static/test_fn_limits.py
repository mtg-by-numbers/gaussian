"""Tests for tools/static/fn_limits.py and ratchet.py function limits / file-length warning (#3876).

    python3 -m unittest tools/static/test_fn_limits.py
"""
import io
import os
import sys
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fn_limits  # noqa: E402
import ratchet  # noqa: E402


class FnMetricsTest(unittest.TestCase):
    def test_simple_and_padded_length(self):
        src = "pub fn add(a: i32, b: i32) -> i32 {\n    if a > 0 {\n        a + b\n    } else {\n        b\n    }\n}\n"
        m = fn_limits.analyze(src)[0]
        self.assertEqual((m.name, m.line, m.lines, m.nesting, m.complexity), ("add", 1, 5, 1, 2))
        self.assertEqual(fn_limits.violations(src), [])

        padded = "pub fn pad(mut x: u32) -> u32 {\n" + "".join("    // c\n\n    x += 1;\n" for _ in range(40)) + "    x\n}\n"
        self.assertEqual(fn_limits.analyze(padded)[0].lines, 41)
        long_src = "pub fn big(mut x: u32) -> u32 {\n" + "".join("    x += 1;\n" for _ in range(fn_limits.MAX_LINES)) + "    x\n}\n"
        self.assertEqual([(c, n) for c, n, _, _, _ in fn_limits.violations(long_src)], [("fn-length", "big")])

    def test_nesting_and_else_if_flat(self):
        chain = (
            "pub fn chain(x: i32) -> i32 {\n    if x == 1 { 1 } else if x == 2 { 2 }\n"
            "    else if x == 3 { 3 } else if x == 4 { 4 } else if x == 5 { 5 } else { 0 }\n}\n"
        )
        m = fn_limits.analyze(chain)[0]
        self.assertEqual((m.nesting, m.complexity), (1, 6))

        deep = (
            "pub fn deep(xs: &[i32], ok: bool) -> i32 {\n    for &x in xs { if ok { match x {\n"
            "        1 => { while x > 0 { if x == 1 { return 1; } } }\n        _ => {}\n    } } }\n    0\n}\n"
        )
        self.assertEqual(fn_limits.analyze(deep)[0].nesting, 5)
        self.assertIn("fn-nesting", {c for c, _, _, _, _ in fn_limits.violations(deep)})

    def test_complexity_booleans_closures_and_nested_generics(self):
        src = (
            "pub fn complex<T: Into<Vec<u8>>>(xs: &[i32], a: bool, b: bool, c: bool) -> i32 {\n"
            "    let mut acc = 0;\n"
            "    for &x in xs {\n"                      # +1 (nest 0) -> 1
            "        if a && b && c || x > 0 {\n"       # +2 +1 +1 -> 5
            "            let _ = xs.iter().for_each(|&y| {\n"
            "                if y > 0 { if y > 1 { if y > 2 {\n"  # +3 +4 +5 -> 17
            "                    if y > 3 && a || b { acc += y; }\n"  # +6 +1 +1 -> 25
            "                } } }\n"
            "            });\n"
            "        } else if x < 0 { acc -= x; }\n"   # +1 -> 26
            "    }\n    acc\n}\n"
        )
        m = fn_limits.analyze(src)[0]
        self.assertEqual((m.name, m.nesting, m.complexity), ("complex", 6, 26))
        self.assertEqual({c for c, _, _, _, _ in fn_limits.violations(src)}, {"fn-nesting", "fn-complexity"})

    def test_match_guard_and_struct_pattern_do_not_inflate_nesting(self):
        src = (
            "pub fn guarded(v: Option<S>, flag: bool) -> i32 {\n    match v {\n"
            "        Some(S { a }) if flag && a > 0 => { if a > 1 { a } else { 0 } }\n        _ => 0,\n    }\n}\n"
        )
        self.assertEqual(fn_limits.analyze(src)[0].nesting, 2)

    def test_skips_cfg_test_decls_and_isolates_nested_fn(self):
        deep = "if a { if b { if c { if d { if e { 1 } else { 0 } } else { 0 } } else { 0 } } else { 0 } } else { 0 }"
        src = (
            "pub trait T { fn decl(&self) -> i32; }\n"
            f"pub fn outer(a: bool, b: bool, c: bool, d: bool, e: bool) -> i32 {{\n    fn inner(a: bool, b: bool, c: bool, d: bool, e: bool) -> i32 {{ {deep} }}\n    inner(a, b, c, d, e)\n}}\n"
            f"#[cfg(test)]\nmod tests {{ fn test_deep(a: bool, b: bool, c: bool, d: bool, e: bool) -> i32 {{ {deep} }} }}\n"
        )
        ms = {m.name: m for m in fn_limits.analyze(src)}
        self.assertNotIn("decl", ms)
        self.assertNotIn("test_deep", ms)
        self.assertEqual((ms["outer"].nesting, ms["inner"].nesting), (0, 5))


class RatchetIntegrationTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)

    def write(self, rel, text):
        p = self.root / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(text, encoding="utf-8")

    def run_ratchet(self, baseline, *extra):
        buf = io.StringIO()
        with redirect_stdout(buf):
            rc = ratchet.main(["--root", str(self.root), "--baseline", str(baseline), "--text-only", *extra])
        return rc, buf.getvalue()

    def test_file_over_750_lines_warns_only_and_exits_zero(self):
        self.write("crates/a/src/big.rs", "".join(f"pub fn f{i}() -> u32 {{ {i} }}\n" for i in range(760)))
        rc, out = self.run_ratchet(self.root / "baseline.txt")
        self.assertEqual(rc, 0, out)
        self.assertIn("WARN file-length", out)
        self.assertIn("crates/a/src/big.rs", out)
        self.assertNotIn("NEW file-length", out)

    def test_ratchets_fn_limits_per_crate_and_supports_baseline_shrink(self):
        body = "".join("    x += 1;\n" for _ in range(fn_limits.MAX_LINES))
        self.write("crates/a/src/lib.rs", f"pub fn long_fn(mut x: u32) -> u32 {{\n{body}    x\n}}\n")
        self.write("crates/a/tests/int.rs", f"fn long_test(mut x: u32) -> u32 {{\n{body}    x\n}}\n")
        base = self.root / "baseline.txt"
        rc, out = self.run_ratchet(base)
        self.assertEqual(rc, 1, out)
        self.assertIn("NEW fn-length", out)
        self.assertIn("long_fn", out)
        self.assertNotIn("long_test", out)

        self.assertEqual(self.run_ratchet(base, "--update")[0], 0)
        self.assertIn("fn-length\ta\tcrates/a/src/lib.rs\tlong_fn", base.read_text(encoding="utf-8"))
        self.assertEqual(self.run_ratchet(base)[0], 0)

        self.write("crates/a/src/lib.rs", "pub fn long_fn(x: u32) -> u32 { x }\n")
        rc_stale, out_stale = self.run_ratchet(base)
        self.assertEqual(rc_stale, 0, out_stale)
        self.assertIn("stale, remove me: fn-length", out_stale)


if __name__ == "__main__":
    unittest.main()
