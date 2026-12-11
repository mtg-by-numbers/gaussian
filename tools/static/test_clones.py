"""Tests for tools/static/clones.py.

    python3 -m unittest tools/static/test_clones.py
"""
import io
import os
import subprocess
import sys
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import clones  # noqa: E402

SAMPLE_FN = (
    "pub fn compute(items: &[i32], limit: i32) -> i32 {\n    let mut acc = 0;\n"
    "    for &item in items {\n        if item > limit {\n            acc += item * 2;\n"
    "        } else if item < 0 {\n            acc -= item;\n"
    "        } else {\n            acc += 1;\n        }\n    }\n    acc\n}\n"
)
RENAMED_FN = (
    "// Renamed identifiers and literals.\n"
    "pub fn score(vals: &[i32], cap: i32) -> i32 {\n    let mut sum = 10;\n"
    "    for &v in vals {\n        if v > cap {\n            sum += v * 3;\n"
    "        } else if v < 5 {\n            sum -= v;\n"
    "        } else {\n            sum += 7;\n        }\n    }\n    sum\n}\n"
)
UNIQUE_FN = (
    "pub enum Mode { Fast, Slow }\n"
    "pub fn dispatch(m: Mode, x: u64) -> Option<u64> {\n"
    "    match m { Mode::Fast => x.checked_mul(4), Mode::Slow => x.checked_add(9) }\n}\n"
)


def git(cwd, *args):
    p = subprocess.run(["git", *args], cwd=cwd, capture_output=True, text=True)
    if p.returncode != 0:
        raise AssertionError(f"git {' '.join(args)}: {p.stderr}")
    return p.stdout.strip()


class ClonesTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.repo = Path(tmp.name)
        git(self.repo, "init", "-q", "-b", "main")
        self.write("crates/a/src/orig.rs", SAMPLE_FN)
        self.base = self.commit("base")

    def write(self, rel, text):
        p = self.repo / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(text, encoding="utf-8")

    def commit(self, msg):
        git(self.repo, "add", "-A")
        git(self.repo, "-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", msg)
        return git(self.repo, "rev-parse", "HEAD")

    def run_cli(self, *args, base=None):
        buf = io.StringIO()
        with redirect_stdout(buf):
            rc = clones.main(["--root", str(self.repo), "--base", base or self.base, *args])
        return rc, buf.getvalue()

    def test_fails_on_normalized_clone_of_50_plus_tokens(self):
        self.write("crates/b/src/dup.rs", RENAMED_FN)
        self.commit("copy")
        rc, out = self.run_cli()
        self.assertEqual(rc, 1, out)
        self.assertIn("crates/b/src/dup.rs:2", out)
        self.assertIn("crates/a/src/orig.rs:1", out)

    def test_report_tier_prints_findings_and_exits_zero(self):
        self.write("crates/b/src/dup.rs", RENAMED_FN)
        self.commit("copy")
        rc, out = self.run_cli("--report")
        self.assertEqual(rc, 0, out)
        self.assertIn("crates/b/src/dup.rs:2", out)
        self.assertIn("clones: REPORT 1", out)

    def test_passes_on_unique_code(self):
        self.write("crates/b/src/new.rs", UNIQUE_FN)
        self.commit("unique")
        rc, out = self.run_cli()
        self.assertEqual(rc, 0, out)

    def test_ignores_clones_in_tests_and_cfg_test(self):
        self.write("crates/b/tests/dup_test.rs", RENAMED_FN)
        self.write("crates/b/src/foo_tests.rs", RENAMED_FN)
        self.write("crates/b/src/with_tests.rs", UNIQUE_FN + "\n#[cfg(test)]\nmod tests {\n" + RENAMED_FN + "}\n")
        self.commit("tests only")
        rc, out = self.run_cli()
        self.assertEqual(rc, 0, out)

    def test_allows_moving_or_refactoring_existing_code(self):
        self.write("crates/a/src/orig.rs", "// moved out\n")
        self.write("crates/b/src/moved.rs", RENAMED_FN)
        self.commit("move")
        rc, out = self.run_cli()
        self.assertEqual(rc, 0, out)

    def test_ignores_use_imports_and_handles_nested_comments_and_lifetimes(self):
        imports = "".join(f"pub(crate) use crate::m{i}::sub::Item{i};\n" for i in range(15))
        self.write("crates/a/src/imp.rs", imports + "pub fn a<'a>(s: &'a str) -> impl Iterator<Item = char> + use<'a> { /* /* n */ */ s.chars() }\n")
        base2 = self.commit("imports")
        imports2 = "".join(f"pub(crate) use crate::n{i}::other::Thing{i};\n" for i in range(15))
        self.write("crates/b/src/imp2.rs", imports2 + 'pub fn b() -> &\'static str { r#"hello /* not */"# }\n')
        self.commit("more imports")
        rc, out = self.run_cli(base=base2)
        self.assertEqual(rc, 0, out)

    def test_skips_const_tables_and_literal_heavy_windows(self):
        rows = "".join(f'    ("n{i}", {i}, {i + 1}, {i + 2}),\n' for i in range(20))
        table = f"pub const T: &[(&str, u8, i8, i8)] = &[\n{rows}];\n"
        self.write("crates/a/src/t.rs", table)
        base2 = self.commit("table")
        self.write("crates/b/src/t2.rs", table.replace("T:", "U:"))
        self.write("crates/b/src/t3.rs", "pub fn f() -> [(u8, u8); 30] {\n    [" + "(1, 2), " * 30 + "]\n}\n")
        self.commit("copy table")
        rc, out = self.run_cli(base=base2)
        self.assertEqual(rc, 0, out)
        self.assertEqual(clones.structural_ok(tuple([1] * 3) + (clones._tid("LIT"),) * 7), False)

    def test_ignore_list_exempts_matching_paths(self):
        self.write("tools/static/clones-ignore.txt", "# why\ncrates/b/src/reg/**\n")
        base2 = self.commit("ignore")
        self.write("crates/b/src/reg/dup.rs", RENAMED_FN)
        self.commit("copy in ignored dir")
        rc, out = self.run_cli(base=base2)
        self.assertEqual(rc, 0, out)
        self.write("crates/b/src/other.rs", RENAMED_FN)
        self.commit("copy elsewhere")
        rc, out = self.run_cli(base=base2)
        self.assertEqual(rc, 1, out)


if __name__ == "__main__":
    unittest.main()
