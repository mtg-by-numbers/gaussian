#!/usr/bin/env python3
"""Tests for tools/static/test_binaries.py.

    python3 -m unittest tools/static/test_test_binaries.py
"""
import contextlib
import io
import os
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import test_binaries  # noqa: E402

CARGO = '[package]\nname = "gx-x"\npublish = false\nautotests = false\n\n[[test]]\nname = "tests"\npath = "tests/main.rs"\n'
MAIN = ('//! doc\n\ngx_alloc::install!(root);\n\nmacro_rules! files {\n    () => {};\n}\n\n'
        'files! {\n    a = "a.rs",\n    r#gen = "gen.rs",\n}\n')
BUILD = 'load("//tools/build:tests.bzl", "gx_tests", "gx_unit_test")\n\n# One binary: no rust_tests here.\ngx_tests(lib = ":gx_x")\n'
GOOD = {
    "crates/gx-x/Cargo.toml": CARGO,
    "crates/gx-x/BUILD.bazel": BUILD,
    "crates/gx-x/tests/main.rs": MAIN,
    "crates/gx-x/tests/a.rs": "gx_alloc::install!();\n",
    "crates/gx-x/tests/a/child.rs": "",
    "crates/gx-x/tests/gen.rs": "gx_alloc::install!();\n",
    "crates/gx-y/Cargo.toml": '[package]\nname = "gx-y"\n',
    "crates/gx-y/BUILD.bazel": BUILD,
    "tools/build/tests.bzl": 'load("@rules_rust//rust:defs.bzl", "rust_test")\n',
}


@contextlib.contextmanager
def tree(changes):
    files = dict(GOOD)
    files.update(changes)
    with tempfile.TemporaryDirectory() as d:
        for rel, text in files.items():
            if text is None:
                continue
            path = Path(d, rel)
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text)
        yield d


def run(changes):
    with tree(changes) as d:
        return test_binaries.findings(d)


class TestBinaries(unittest.TestCase):
    def test_good_tree_passes(self):
        self.assertEqual(run({}), [])
        with tree({}) as d, contextlib.redirect_stdout(io.StringIO()) as out:
            self.assertEqual(test_binaries.main(["--root", d]), 0)
        self.assertIn("test-binaries: ok", out.getvalue())

    def test_rust_test_in_a_build_file(self):
        got = run({"crates/gx-y/BUILD.bazel": BUILD + 'rust_test(\n    name = "unit",\n    crate = ":gx_y",\n)\n'})
        self.assertEqual(len(got), 1)
        self.assertIn("crates/gx-y/BUILD.bazel:5: `rust_test` outside", got[0])

    def test_rust_test_loaded_or_in_another_bzl(self):
        got = run({
            "crates/gx-y/BUILD.bazel": 'load("@rules_rust//rust:defs.bzl", "rust_test")\n',
            "tools/other/defs.bzl": "rust_test_suite(name = 'x')\n",
        })
        self.assertEqual(sorted(g.split(":")[0] for g in got), ["crates/gx-y/BUILD.bazel", "tools/other/defs.bzl"])

    def test_comment_and_plural_pass(self):
        self.assertEqual(run({"crates/gx-y/BUILD.bazel": "# a rust_test once lived here\n# rust_tests\n"}), [])

    def test_autotests_on(self):
        got = run({"crates/gx-x/Cargo.toml": CARGO.replace("autotests = false\n", "")})
        self.assertEqual(len(got), 1)
        self.assertIn("autotests = false", got[0])

    def test_extra_test_entry(self):
        got = run({"crates/gx-x/Cargo.toml": CARGO + '\n[[test]]\nname = "corpus"\npath = "corpus/corpus.rs"\n'})
        self.assertEqual(len(got), 1)
        self.assertIn("'corpus' (corpus/corpus.rs) is a test binary of its own", got[0])

    def test_wrong_root_entry(self):
        got = run({"crates/gx-x/Cargo.toml": CARGO.replace('name = "tests"', 'name = "it"')})
        self.assertTrue(any("want one [[test]]" in g for g in got))

    def test_bench_entry_and_file(self):
        got = run({
            "crates/gx-y/Cargo.toml": '[package]\nname = "gx-y"\n\n[[bench]]\nname = "b"\n',
            "crates/gx-y/benches/b.rs": "",
        })
        self.assertEqual(len(got), 2)

    def test_file_left_out_of_main(self):
        got = run({"crates/gx-x/tests/new_one.rs": "gx_alloc::install!();\n"})
        self.assertEqual(got, ['crates/gx-x/tests/main.rs: add `new_one = "new_one.rs",`: tests/new_one.rs is in no test binary'])

    def test_main_names_a_missing_file(self):
        got = run({"crates/gx-x/tests/gen.rs": None})
        self.assertEqual(got, ["crates/gx-x/tests/main.rs: gen names no tests/gen.rs"])

    def test_order_twice_and_shape(self):
        swapped = MAIN.replace('    a = "a.rs",\n    r#gen = "gen.rs",\n', '    r#gen = "gen.rs",\n    a = "a.rs",\n')
        self.assertIn("in order", run({"crates/gx-x/tests/main.rs": swapped})[0])
        twice = MAIN.replace('    a = "a.rs",\n', '    a = "a.rs",\n    a = "a.rs",\n')
        self.assertIn("listed twice", run({"crates/gx-x/tests/main.rs": twice})[0])
        renamed = MAIN.replace('a = "a.rs"', 'b = "a.rs"')
        self.assertTrue(any("named after its file" in g for g in run({"crates/gx-x/tests/main.rs": renamed})))
        bare = MAIN.replace('    a = "a.rs",\n', '    mod a;\n')
        self.assertTrue(any("want `name" in g for g in run({"crates/gx-x/tests/main.rs": bare})))
        self.assertIn("no `files!", run({"crates/gx-x/tests/main.rs": "gx_alloc::install!(root);\n"})[0])

    def test_missing_main(self):
        self.assertIn("missing", run({"crates/gx-x/tests/main.rs": None})[0])

    def test_crate_without_tests(self):
        got = run({"crates/gx-y/Cargo.toml": '[package]\nname = "gx-y"\n\n[[test]]\nname = "t"\npath = "x.rs"\n'})
        self.assertEqual(got, ["crates/gx-y/Cargo.toml: [[test]] 't' but no tests/*.rs; drop it"])

    def test_skipped_dirs(self):
        self.assertEqual(run({".worktrees/w/crates/gx-z/BUILD.bazel": "rust_test()\n",
                              "tools/static/fixtures/f/BUILD.bazel": "rust_test()\n"}), [])


if __name__ == "__main__":
    unittest.main()
