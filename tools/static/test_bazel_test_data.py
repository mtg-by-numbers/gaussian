"""Tests for tools/static/bazel_test_data.py.

    python3 -m unittest tools/static/test_bazel_test_data.py

The fixtures reproduce the two shapes that passed under Cargo and failed only in
CI's Bazel shard on 12-04: #1969 (`#[path = "hbot/harness.rs"]` and no
`extra_srcs` entry, so the target's `srcs` lacks the helper) and #2011 (a test
that calls `ledger::root` and no `data` entry, so it panics in the sandbox).
"""
import contextlib
import io
import os
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, os.path.dirname(__file__))
import bazel_test_data

HEAD = 'load("//tools/build:tests.bzl", "gx_tests")\n'
POLICY = HEAD + 'gx_tests(\n    lib = ":gx_policy",\n)\n'
SCENARIO = HEAD + 'gx_tests(\n    lib = ":gx_scenario",\n)\n'

HARNESS = "pub fn seed_a_game() -> u32 { 7 }\n"
# #1969: the helper lives in tests/hbot/, which the per-test glob does not name.
STRENGTH = (
    '//! The strength series.\n'
    '\n'
    '#[path = "hbot/harness.rs"]\n'
    'mod harness;\n'
    '\n'
    '#[test]\n'
    'fn strength_grows() {\n'
    '    assert_eq!(harness::seed_a_game(), 7);\n'
    '}\n'
)
# #2011: the ledger's repo root, which the Bazel sandbox does not have.
CORE_LINK = (
    '//! The core link mutants.\n'
    '\n'
    'use gx_scenario::ledger;\n'
    '\n'
    '#[test]\n'
    'fn every_link_has_a_mutant() {\n'
    '    let root = ledger::root().expect("repo root");\n'
    '    let _ = ledger::inputs(&root).expect("ledger inputs");\n'
    '}\n'
)


def tree(files):
    d = tempfile.TemporaryDirectory()
    for rel, text in files.items():
        p = Path(d.name) / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(text)
    return d


class BazelTestData(unittest.TestCase):
    def misses(self, files):
        with tree(files) as root:
            return bazel_test_data.scan(root)

    # --- #1969: a `#[path]` helper outside the test's own directory ----------

    def test_path_outside_own_directory_must_be_in_extra_srcs(self):
        got = self.misses({
            "crates/gx-policy/BUILD.bazel": POLICY,
            "crates/gx-policy/tests/hbot_strength.rs": STRENGTH,
            "crates/gx-policy/tests/hbot/harness.rs": HARNESS,
        })
        self.assertEqual(len(got), 1, got)
        self.assertIn("crates/gx-policy/tests/hbot_strength.rs", got[0])
        self.assertIn("missing extra_srcs", got[0])
        self.assertIn("tests/hbot/harness.rs", got[0])
        self.assertIn("crates/gx-policy/BUILD.bazel", got[0])

    def test_path_inside_own_directory_is_the_per_test_glob(self):
        # tests/<name>/**/*.rs is already in the target's srcs.
        got = self.misses({
            "crates/gx-policy/BUILD.bazel": POLICY,
            "crates/gx-policy/tests/hbot_strength.rs": (
                '#[path = "hbot_strength/harness.rs"]\n'
                'mod harness;\n'
                '\n'
                '#[test]\n'
                'fn strength_grows() {}\n'
            ),
            "crates/gx-policy/tests/hbot_strength/harness.rs": HARNESS,
        })
        self.assertEqual(got, [], got)

    def test_path_listed_in_extra_srcs_passes(self):
        got = self.misses({
            "crates/gx-policy/BUILD.bazel": HEAD + (
                'gx_tests(\n'
                '    lib = ":gx_policy",\n'
                '    extra_srcs = {"hbot_strength": ["tests/hbot/harness.rs"]},\n'
                ')\n'
            ),
            "crates/gx-policy/tests/hbot_strength.rs": STRENGTH,
            "crates/gx-policy/tests/hbot/harness.rs": HARNESS,
        })
        self.assertEqual(got, [], got)

    def test_a_glob_in_extra_srcs_is_a_listing_too(self):
        got = self.misses({
            "crates/gx-policy/BUILD.bazel": HEAD + (
                'gx_tests(\n'
                '    lib = ":gx_policy",\n'
                '    extra_srcs = {"hbot_strength": glob(["examples/play/*.rs"])},\n'
                ')\n'
            ),
            "crates/gx-policy/tests/hbot_strength.rs": (
                '#[path = "../examples/play/mod.rs"]\n'
                'mod play;\n'
            ),
            "crates/gx-policy/examples/play/mod.rs": HARNESS,
        })
        self.assertEqual(got, [], got)

    def test_a_glob_exclude_is_honoured(self):
        got = self.misses({
            "crates/gx-policy/BUILD.bazel": HEAD + (
                'gx_tests(\n'
                '    lib = ":gx_policy",\n'
                '    extra_srcs = {"hbot_strength": glob(\n'
                '        ["examples/play/*.rs"],\n'
                '        exclude = ["examples/play/mod.rs"],\n'
                '    )},\n'
                ')\n'
            ),
            "crates/gx-policy/tests/hbot_strength.rs": (
                '#[path = "../examples/play/mod.rs"]\n'
                'mod play;\n'
            ),
            "crates/gx-policy/examples/play/mod.rs": HARNESS,
        })
        self.assertEqual(len(got), 1, got)

    def test_a_commented_path_attribute_is_not_a_module(self):
        got = self.misses({
            "crates/gx-policy/BUILD.bazel": POLICY,
            "crates/gx-policy/tests/hbot_strength.rs": (
                '//! Built like tests/hbot/harness.rs, `#[path = "hbot/harness.rs"]`.\n'
                '\n'
                '#[test]\n'
                'fn strength_grows() {}\n'
            ),
        })
        self.assertEqual(got, [], got)

    # --- #2011: the ledger's repo root and its corpus -----------------------

    def test_ledger_root_must_be_in_data(self):
        got = self.misses({
            "crates/gx-scenario/BUILD.bazel": SCENARIO,
            "crates/gx-scenario/tests/core_link_mutants.rs": CORE_LINK,
        })
        self.assertEqual(len(got), 1, got)
        self.assertIn("crates/gx-scenario/tests/core_link_mutants.rs", got[0])
        self.assertIn("missing data", got[0])
        self.assertIn("crates/gx-scenario/BUILD.bazel", got[0])

    def test_ledger_data_listed_passes(self):
        got = self.misses({
            "crates/gx-scenario/BUILD.bazel": HEAD + (
                'LEDGER_DATA = ["//scenarios:corpus"]\n'
                'gx_tests(\n'
                '    lib = ":gx_scenario",\n'
                '    data = {"core_link_mutants": LEDGER_DATA},\n'
                ')\n'
            ),
            "crates/gx-scenario/tests/core_link_mutants.rs": CORE_LINK,
        })
        self.assertEqual(got, [], got)

    def test_a_data_entry_for_another_test_does_not_count(self):
        got = self.misses({
            "crates/gx-scenario/BUILD.bazel": HEAD + (
                'gx_tests(\n'
                '    lib = ":gx_scenario",\n'
                '    data = {"ledger": ["//scenarios:corpus"]},\n'
                ')\n'
            ),
            "crates/gx-scenario/tests/core_link_mutants.rs": CORE_LINK,
        })
        self.assertEqual(len(got), 1, got)

    def test_a_scenario_file_read_needs_the_corpus(self):
        got = self.misses({
            "crates/gx-scenario/BUILD.bazel": SCENARIO,
            "crates/gx-scenario/tests/reads_one.rs": (
                '#[test]\n'
                'fn one() {\n'
                '    let p = "scenarios/201/a-commander-in-the-command-zone-is-nameable.scn";\n'
                '    assert!(!p.is_empty());\n'
                '}\n'
            ),
        })
        self.assertEqual(len(got), 1, got)
        self.assertIn("missing data", got[0])

    def test_a_scenario_path_in_a_comment_is_not_a_read(self):
        got = self.misses({
            "crates/gx-scenario/BUILD.bazel": SCENARIO,
            "crates/gx-scenario/tests/reads_one.rs": (
                '//! The op half of scenarios/707/a-spell-copy-may-take-new-targets.scn.\n'
                '\n'
                '#[test]\n'
                'fn one() {}\n'
            ),
        })
        self.assertEqual(got, [], got)

    # --- card data and the census -------------------------------------------

    def test_a_release_read_without_an_absence_path_must_be_in_card_data(self):
        got = self.misses({
            "crates/gx-front/BUILD.bazel": HEAD + (
                'gx_tests(\n    lib = ":gx_front",\n    oracle = ORACLE,\n)\n'
            ),
            "crates/gx-front/tests/faces.rs": (
                'use gx_front::ogram;\n'
                '\n'
                '#[test]\n'
                'fn every_face_lowers() {\n'
                '    let dir = ogram::default_dir().expect("card data");\n'
                '    let _ = ogram::Release::open(&dir).unwrap();\n'
                '}\n'
            ),
        })
        self.assertEqual(len(got), 1, got)
        self.assertIn("missing card_data", got[0])

    def test_a_release_read_that_skips_when_absent_is_allowed(self):
        got = self.misses({
            "crates/gx-front/BUILD.bazel": HEAD + (
                'gx_tests(\n    lib = ":gx_front",\n    oracle = ORACLE,\n)\n'
            ),
            "crates/gx-front/tests/faces.rs": (
                'use gx_front::ogram;\n'
                '\n'
                '#[test]\n'
                'fn every_face_lowers() {\n'
                '    let Some(dir) = ogram::default_dir() else {\n'
                '        println!("faces: SKIP: {}", ogram::ABSENT);\n'
                '        return;\n'
                '    };\n'
                '    let _ = ogram::Release::open(&dir).unwrap();\n'
                '}\n'
            ),
        })
        self.assertEqual(got, [], got)

    def test_a_census_cache_read_must_be_in_census_data(self):
        got = self.misses({
            "crates/gx-front/BUILD.bazel": HEAD + (
                'gx_tests(\n'
                '    lib = ":gx_front",\n'
                '    card_data = ["faces"],\n'
                '    oracle = ORACLE,\n'
                ')\n'
            ),
            "crates/gx-front/tests/faces.rs": (
                'use gx_front::lower;\n'
                '\n'
                '#[test]\n'
                'fn every_face_lowers() {\n'
                '    let rel = release();\n'
                '    let _ = lower::cached(&rel).unwrap();\n'
                '}\n'
            ),
        })
        self.assertEqual(len(got), 1, got)
        self.assertIn("missing census_data", got[0])

    def test_an_in_memory_index_is_not_the_census(self):
        got = self.misses({
            "crates/gx-front/BUILD.bazel": HEAD + (
                'gx_tests(\n    lib = ":gx_front",\n    oracle = ORACLE,\n)\n'
            ),
            "crates/gx-front/tests/index_fallback.rs": (
                'use gx_front::lower::index::Index;\n'
                '\n'
                '#[test]\n'
                'fn from_cards() {\n'
                '    let _ = Index::from_cards(&[]);\n'
                '}\n'
            ),
        })
        self.assertEqual(got, [], got)

    # --- the parser and the walk -------------------------------------------

    def test_a_crate_that_does_not_use_gx_tests_is_skipped(self):
        got = self.misses({
            "crates/gx-raw/BUILD.bazel": 'load("@rules_rust//rust:defs.bzl", "rust_test")\n',
            "crates/gx-raw/tests/one.rs": CORE_LINK,
        })
        self.assertEqual(got, [], got)

    def test_the_build_file_is_parsed_tolerantly(self):
        got = self.misses({
            "crates/gx-policy/BUILD.bazel": (
                '# a comment, with "quotes" and a [ and a {\n'
                'DEPS = [\n'
                '    "//crates/gx-core:gx_core",  # trailing\n'
                ']\n'
                'EXTRA = DEPS + ["//crates/gx-alloc:gx_alloc"]\n'
                'load("//tools/build:tests.bzl", "gx_tests")\n'
                'gx_tests(\n'
                '    lib = ":gx_policy",\n'
                '    deps = EXTRA,\n'
                '    data = {},\n'
                '    extra_srcs = {"hbot_strength": ["tests/hbot/harness.rs"]},\n'
                ')\n'
            ),
            "crates/gx-policy/tests/hbot_strength.rs": STRENGTH,
            "crates/gx-policy/tests/hbot/harness.rs": HARNESS,
        })
        self.assertEqual(got, [], got)

    def test_a_module_reached_from_a_listed_source_must_be_in_the_srcs(self):
        build = """
rust_binary(name = "offers", srcs = ["examples/offers.rs"] + glob(["examples/offers/*.rs"]))
"""
        files = {
            "crates/a/BUILD.bazel": build,
            "crates/a/examples/offers.rs": "mod offers;\n",
            "crates/a/examples/offers/mod.rs": '#[path = "../monitors.rs"]\npub mod monitors;\nmod deep;\n',
            "crates/a/examples/offers/deep.rs": "// mod commented;\nmod inline {}\n",
            "crates/a/examples/monitors.rs": "",
        }
        with tempfile.TemporaryDirectory() as d:
            for rel, text in files.items():
                p = Path(d) / rel
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_text(text)
            misses = bazel_test_data.scan(d)
            self.assertEqual(len(misses), 1, misses)
            self.assertIn("module `monitors` is examples/monitors.rs", misses[0])
            (Path(d) / "crates/a/BUILD.bazel").write_text(
                build.replace('["examples/offers.rs"]', '["examples/offers.rs", "examples/monitors.rs"]'))
            self.assertEqual(bazel_test_data.scan(d), [])

    def test_a_module_reached_from_a_test_file_s_sources_must_be_in_them(self):
        build = """
gx_tests(lib = ":a", extra_srcs = {"t": ["shared/board.rs"]})
"""
        files = {
            "crates/a/BUILD.bazel": build,
            "crates/a/tests/main.rs": "mod t;\nmod u;\n",
            "crates/a/tests/t.rs": "mod child;\n",
            "crates/a/tests/t/child.rs": '#[path = "../../shared/deep.rs"]\nmod deep;\n',
            "crates/a/tests/u.rs": "",
            "crates/a/shared/board.rs": "mod cell;\n",
            "crates/a/shared/board/cell.rs": "",
            "crates/a/shared/deep.rs": "",
        }
        with tempfile.TemporaryDirectory() as d:
            for rel, text in files.items():
                p = Path(d) / rel
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_text(text)
            misses = bazel_test_data.scan(d)
            self.assertEqual(sorted(m.split(": module ")[1].split(",")[0] for m in misses),
                             ["`cell` is shared/board/cell.rs", "`deep` is shared/deep.rs"], misses)
            (Path(d) / "crates/a/BUILD.bazel").write_text(build.replace(
                '["shared/board.rs"]', '["shared/board.rs", "shared/deep.rs"] + glob(["shared/board/*.rs"])'))
            self.assertEqual(bazel_test_data.scan(d), [])

    def test_the_repo_is_clean(self):
        with contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(bazel_test_data.main([]), 0)

    def test_main_fails_on_a_miss(self):
        with tree({
            "crates/gx-scenario/BUILD.bazel": SCENARIO,
            "crates/gx-scenario/tests/core_link_mutants.rs": CORE_LINK,
        }) as root:
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                self.assertEqual(bazel_test_data.main(["--root", root]), 1)
            self.assertIn("missing data", out.getvalue())


if __name__ == "__main__":
    unittest.main()
