#!/usr/bin/env python3
"""The data tests that read the shared census say so in their crate's BUILD.

Runs without card data under `python3 -I`:
- parses every `gx_tests(card_data = [...], census_data = [...])` call,
- asserts every `census_data` name is also in that call's `card_data`: a test
  named in `census_data` but not in `card_data` gets the shared census with no
  release to make it from, so it can only skip,
- asserts every test target whose sources call a lowered-table reader is named
  in its crate's `census_data`, and
- asserts `gx-front` alone declares the shared census (`gx_census(...)`,
  `tools/build/card_data.bzl`) that every crate's `gx_tests` points its tests
  at, so no second table is built, and
- asserts `crate_sources.bzl` lists one `//crates/<name>:test_sources` per crate
  on disk, and that every crate exports it (`gx_tests`, `tests.bzl`): those are
  the inputs Bazel reruns this check on when a test file is added.

The readers below are the calls that reach `lower/cache.rs`'s `cache_path` and
`verdicts_cache_path`, which is where `GX_CENSUS_RUNFILE` (`census_dir`) is read.
Two calls that look like readers are not, and naming them would force the census
into tests that derive their own table:

- `lower::census`, `lower::census_with_tokens` and `lower::census_into` walk the
  release and write the four files themselves (`lower.rs::census_beside`), so
  they never consult the census directory; a test that only uses them must
  derive, not read.
- `RealBook` is built from any `&[&Lowered]`, and the tests that make those
  cards by hand (`// card-data: none (hand-built ...)`) read no release at all.

The grep is a lower bound: a test that reaches a reader through a helper this
table does not name (`gx-bench`'s `whole_game`, `gx-server`'s session setups) is
listed by hand and is not detected here.

This is a Bazel test (`//tools/build:census_data_test`), and that was not enough: a
target runs only when a diff affects it, so #2016 (a new
`crates/gx-front/tests/copy_of.rs`) and the pull requests before it merged with the
listing missing, and a `tools/` pull request found it. The `census-data` step of the
gate's `static` group (`tools/gate.sh`) and `tools/orch/preflight.sh` run this on
every pull request instead; it takes under a second.

    python3 tools/build/tests/census_data_test.py            # the tree
    python3 tools/build/tests/census_data_test.py --root D   # a fixture tree

`--root` is how `tools/static/fixtures.sh` proves the check can fail
(`tools/static/fixtures/census-unlisted`).
"""

import argparse
import ast
import pathlib
import re
import sys
import unittest


# A call a test makes and the code it reaches: `lower/cache.rs::cache_path` or
# `verdicts_cache_path` (the two places `GX_CENSUS_RUNFILE` is read).
READERS = {
    "lower::cached(": "gx-front lower::cached -> cache_path",
    "cached_with_verdicts(": "gx-front lower::cached_with_verdicts -> both caches",
    "lower::verdicts(": "gx-front lower::verdicts -> verdicts_cache_path",
    "Index::open(": "gx-front lower::index::Index::open -> cache_path",
    "pinned_cards::lower_": "gx-bench tests/pinned_cards -> Index::open -> cache_path",
    "Pool::load()": "gx-bench real_cmdr::link::Pool::load -> Index::open + lower::verdicts",
    "real::load()": "gx-bench real::load -> lower::cached",
    "real_cmdr::load(": "gx-bench real_cmdr::load -> lower::cached",
    "bench_game(": "gx-server real::bench_game -> gx-bench real::load",
    "cmdr_game(": "gx-server real::cmdr_game -> gx-bench real_cmdr::load",
    "real::commander(": "gx-server real::commander -> gx-bench real_cmdr::load",
    "real::program(": "gx-server real::program -> gx-bench real::load",
}

READER_PATTERN = re.compile("|".join(re.escape(m) for m in READERS))
CENSUS_DECL = "gx_census("
# A `tests/<dir>/` that is a helper, not a test: it holds the reader (`Index::open(`) its callers
# are named for through `READERS`, and no `gx_tests` target is named after it.
HELPER_DIRS = frozenset({"pinned_cards"})
# The one crate that declares the shared census (`tests.bzl`'s CENSUS_PACKAGE).
CENSUS_CRATE = "gx-front"

# `--root DIR`: the tree to read instead of the checkout (a fixture tree).
ROOT: pathlib.Path | None = None

# The list of `//crates/<name>:test_sources` this check reads (`gx_tests`,
# tools/build/tests.bzl). A crate gets a line here when it gets a BUILD file.
CRATE_SOURCES_BZL = "tools/build/crate_sources.bzl"

# Crates whose data tests are scheduled for a later brief (part of #479): the
# same crates as `oracle_pins_test.py`'s PENDING_CARD_DATA_CRATES, whose data
# tests do not read the release through `@oracle_grammar` yet. Drop each entry
# as its crate adds `census_data = [...]`; the guard fails if one already has.
PENDING_CENSUS_CRATES = frozenset({
    "gx-client",
})


def repo_root() -> pathlib.Path:
    """The workspace root to read: the checkout, else the runfiles tree.

    Under `bazel test` the script is a runfiles symlink into the checkout, so
    `__file__` resolves into the real tree; reading it means this check sees
    every crate, including one `crate_sources.bzl` does not list yet, and can
    name it. In a runfiles tree with no checkout beside it, `card_data.bzl` is
    data of this test, so the working directory is the root and the files
    `data` declares are what there is to read.
    """
    here = pathlib.Path(__file__).resolve()
    for candidate in [*here.parents, pathlib.Path.cwd()]:
        if (candidate / "tools/build/card_data.bzl").is_file():
            return candidate
    raise RuntimeError(f"cannot locate workspace root from {here}")


def crate_test_sources(root: pathlib.Path) -> list[str]:
    """The `//crates/<name>:test_sources` labels `crate_sources.bzl` lists."""
    tree = ast.parse((root / CRATE_SOURCES_BZL).read_text(encoding="utf-8"))
    for node in tree.body:
        if not isinstance(node, ast.Assign):
            continue
        if not any(getattr(t, "id", None) == "CRATE_TEST_SOURCES" for t in node.targets):
            continue
        value = ast.literal_eval(node.value)
        if not isinstance(value, list) or not all(isinstance(v, str) for v in value):
            raise AssertionError("CRATE_TEST_SOURCES must be a list of labels")
        return value
    raise AssertionError(f"{CRATE_SOURCES_BZL} declares no CRATE_TEST_SOURCES")


def parse_gx_tests(build_text: str) -> tuple[bool, set[str], set[str]]:
    """`(has_census_attr, card_data, census_data)` of every `gx_tests(...)` call."""
    tree = ast.parse(build_text)
    has_attr = False
    lists = {"card_data": set(), "census_data": set()}
    for node in ast.walk(tree):
        if (
            isinstance(node, ast.Call)
            and isinstance(node.func, ast.Name)
            and node.func.id == "gx_tests"
        ):
            for kw in node.keywords:
                if kw.arg not in lists:
                    continue
                if kw.arg == "census_data":
                    has_attr = True
                val = ast.literal_eval(kw.value)
                if not isinstance(val, (list, tuple)):
                    raise AssertionError(f"gx_tests {kw.arg} must be a list of strings")
                for item in val:
                    if not isinstance(item, str):
                        raise AssertionError(f"{kw.arg} entry is not a string: {item!r}")
                    lists[kw.arg].add(item)
    return has_attr, lists["card_data"], lists["census_data"]


def strip_line_comments(text: str) -> str:
    """The source without `//` comments, so a doc mention is not a call."""
    return "\n".join(line.split("//", 1)[0] for line in text.splitlines())


def reader_hits(text: str) -> list[str]:
    return sorted(set(READER_PATTERN.findall(strip_line_comments(text))))


def test_name_for_path(tests_dir: pathlib.Path, path: pathlib.Path) -> str:
    """The `gx_tests` target a `tests/**/*.rs` file compiles into."""
    rel = path.relative_to(tests_dir)
    if len(rel.parts) == 1:
        return rel.stem
    return rel.parts[0]


def crate_builds(crates_dir: pathlib.Path) -> list[tuple[str, pathlib.Path]]:
    return [
        (p.name, p / "BUILD.bazel")
        for p in sorted(crates_dir.iterdir())
        if p.is_dir() and (p / "BUILD.bazel").is_file()
    ]


class CensusDataTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.root = ROOT or repo_root()
        cls.crates_dir = cls.root / "crates"

    def test_parser_reads_both_lists_of_every_call(self) -> None:
        has_attr, card, census = parse_gx_tests(
            'gx_tests(lib = ":x", card_data = ["a", "b"], census_data = ["b"])\n'
        )
        self.assertTrue(has_attr)
        self.assertEqual(card, {"a", "b"})
        self.assertEqual(census, {"b"})

        self.assertEqual(parse_gx_tests('gx_tests(lib = ":x")\n'), (False, set(), set()))

    def test_reader_hits_ignores_comments_and_names_the_reader(self) -> None:
        self.assertEqual(reader_hits("let all = lower::cached(&rel);"), ["lower::cached("])
        self.assertEqual(reader_hits("let ix = Index::open(&rel)?;"), ["Index::open("])
        self.assertEqual(reader_hits("match link::Pool::load() {"), ["Pool::load()"])
        self.assertEqual(reader_hits("match real_cmdr::load() {"), ["real_cmdr::load("])
        self.assertEqual(reader_hits("//! reads lower::cached(&rel) itself\n"), [])
        # The writers derive their own table and never read the shared census.
        self.assertEqual(reader_hits("let run = lower::census_with_tokens(&rel);"), [])
        self.assertEqual(reader_hits("let (_, cards) = lower::census(&rel);"), [])
        self.assertEqual(reader_hits("use gx_bench::real::RealBook;"), [])
        self.assertEqual(reader_hits("let ix = Index::from_cards(cards);"), [])
        self.assertEqual(
            reader_hits("pinned_cards::lower_with_basics(&rel, ids)"), ["pinned_cards::lower_"]
        )

    def test_test_name_for_path(self) -> None:
        tests_dir = pathlib.Path("crates/example/tests")
        self.assertEqual(test_name_for_path(tests_dir, tests_dir / "census.rs"), "census")
        self.assertEqual(
            test_name_for_path(tests_dir, tests_dir / "real_attached/commander.rs"),
            "real_attached",
        )

    def test_census_data_is_card_data(self) -> None:
        extra: list[str] = []
        for crate, build_path in crate_builds(self.crates_dir):
            _, card, census = parse_gx_tests(build_path.read_text(encoding="utf-8"))
            for name in sorted(census - card):
                extra.append(f"crates/{crate}/BUILD.bazel: `{name}` is in census_data, not card_data")
        self.assertEqual(
            extra,
            [],
            "a `census_data` test needs its crate's release too (card_data):\n  "
            + "\n  ".join(extra),
        )

    def test_lowered_table_readers_are_census_data(self) -> None:
        missing: list[str] = []
        stale_pending: list[str] = []
        for crate, build_path in crate_builds(self.crates_dir):
            _, _, census = parse_gx_tests(build_path.read_text(encoding="utf-8"))
            if crate in PENDING_CENSUS_CRATES:
                if census:
                    stale_pending.append(crate)
                continue
            tests_dir = build_path.parent / "tests"
            if not tests_dir.is_dir():
                continue
            for rs in sorted(tests_dir.rglob("*.rs")):
                hits = reader_hits(rs.read_text(encoding="utf-8"))
                if not hits:
                    continue
                name = test_name_for_path(tests_dir, rs)
                if name in HELPER_DIRS or name in census:
                    continue
                rel = rs.relative_to(self.root)
                why = "; ".join(f"{hit} -> {READERS[hit]}" for hit in hits)
                missing.append(f"{rel} (test `{name}`: {why})")
        self.assertEqual(
            stale_pending,
            [],
            "remove migrated crates from PENDING_CENSUS_CRATES: " + ", ".join(stale_pending),
        )
        self.assertEqual(
            missing,
            [],
            "tests that read the lowered table through the cache must be named in their "
            "crate's `gx_tests(census_data = [...])` (BUILD edit only, no test edit):\n  "
            + "\n  ".join(missing),
        )

    def test_the_census_is_declared_once(self) -> None:
        declared = [
            crate
            for crate, build_path in crate_builds(self.crates_dir)
            if CENSUS_DECL in build_path.read_text(encoding="utf-8")
        ]
        self.assertEqual(
            declared,
            [CENSUS_CRATE],
            "`gx_tests(census_data = [...])` points every crate's tests at "
            f"`//crates/{CENSUS_CRATE}:census_table/`, which only `{CENSUS_CRATE}` declares with "
            "`gx_census(...)`; a second table is the same census built again:\n  "
            + "\n  ".join(declared),
        )

    def test_every_crate_is_listed_for_the_check(self) -> None:
        listed = crate_test_sources(self.root)
        on_disk = [f"//crates/{crate}:test_sources" for crate, _ in crate_builds(self.crates_dir)]
        for label in listed:
            self.assertRegex(
                label,
                r"^//crates/[^:]+:test_sources$",
                f"{CRATE_SOURCES_BZL}: not a crate's `test_sources` label",
            )
        self.assertEqual(
            listed,
            on_disk,
            f"{CRATE_SOURCES_BZL} is what makes Bazel rerun this check when a crate's "
            "BUILD file or test sources change, so it lists one line per crate on disk, "
            "in the same order. Add what is missing, drop what is stale:\n  "
            + "\n  ".join(sorted(set(listed) ^ set(on_disk))),
        )

    def test_every_crate_exports_its_test_sources(self) -> None:
        missing = [
            f"crates/{crate}/BUILD.bazel: no `gx_tests(...)`, so no `test_sources` to read"
            for crate, build_path in crate_builds(self.crates_dir)
            if "gx_tests(" not in build_path.read_text(encoding="utf-8")
        ]
        self.assertEqual(
            missing,
            [],
            "`gx_tests` (`tests.bzl`) declares the crate's `test_sources` filegroup, "
            "the BUILD file and `tests/**/*.rs` this check reads:\n  " + "\n  ".join(missing),
        )


def main(argv: list[str] | None = None) -> None:
    """Run the suite: `--root DIR` reads a fixture tree instead of the checkout."""
    global ROOT
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--root", help="the tree to read (a fixture); default the checkout")
    args = parser.parse_args(argv)
    if args.root:
        ROOT = pathlib.Path(args.root).resolve()
    # unittest reads sys.argv: hand it the program name only, so it does not see --root.
    unittest.main(argv=[sys.argv[0]])


if __name__ == "__main__":
    main()
