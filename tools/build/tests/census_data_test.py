#!/usr/bin/env python3
"""The data tests that read the shared census say so in their crate's BUILD.

Runs without card data under `python3 -I`:
- parses every `gx_tests(card_data = [...], census_data = [...])` call,
- asserts every `census_data` name is also in that call's `card_data`: a test
  named in `census_data` but not in `card_data` gets the shared census with no
  release to make it from, so it can only skip,
- asserts every test target whose sources call a lowered-table reader is named
  in its crate's `census_data`, and
- asserts a crate with a non-empty `census_data` declares the shared census
  (`gx_census(...)`, `tools/build/card_data.bzl`) that `gx_tests` points its
  tests at.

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
"""

import ast
import pathlib
import re
import unittest


# A call a test makes and the code it reaches: `lower/cache.rs::cache_path` or
# `verdicts_cache_path` (the two places `GX_CENSUS_RUNFILE` is read).
READERS = {
    "lower::cached(": "gx-front lower::cached -> cache_path",
    "cached_with_verdicts(": "gx-front lower::cached_with_verdicts -> both caches",
    "lower::verdicts(": "gx-front lower::verdicts -> verdicts_cache_path",
    "Index::open(": "gx-front lower::index::Index::open -> cache_path",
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

# Crates whose data tests are scheduled for a later brief (part of #479): the
# same crates as `oracle_pins_test.py`'s PENDING_CARD_DATA_CRATES, whose data
# tests do not read the release through `@oracle_grammar` yet. Drop each entry
# as its crate adds `census_data = [...]`; the guard fails if one already has.
PENDING_CENSUS_CRATES = frozenset({
    "gx-client",
})


def repo_root() -> pathlib.Path:
    cwd = pathlib.Path.cwd()
    if (cwd / "tools/build/card_data.bzl").is_file():
        return cwd
    here = pathlib.Path(__file__).resolve()
    for parent in here.parents:
        if (parent / "tools/build/card_data.bzl").is_file():
            return parent
    raise RuntimeError(f"cannot locate workspace root from {here}")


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
        cls.root = repo_root()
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
                if name in census:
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

    def test_census_data_crates_declare_the_census(self) -> None:
        undeclared: list[str] = []
        for crate, build_path in crate_builds(self.crates_dir):
            text = build_path.read_text(encoding="utf-8")
            _, _, census = parse_gx_tests(text)
            if census and CENSUS_DECL not in text:
                undeclared.append(f"crates/{crate}/BUILD.bazel lists census_data but no gx_census(...)")
        self.assertEqual(
            undeclared,
            [],
            "`gx_tests(census_data = [...])` points its tests at `//<crate>:census_table/`, "
            "which the crate declares with `gx_census(...)`:\n  " + "\n  ".join(undeclared),
        )


if __name__ == "__main__":
    unittest.main()
