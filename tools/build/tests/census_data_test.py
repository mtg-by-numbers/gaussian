#!/usr/bin/env python3
"""The data tests that read the shared census say so in their crate's BUILD.

Runs without card data under `python3 -I`:
- parses every `gx_tests(card_data = [...], census_data = [...])` call,
- asserts every `census_data` name is also in that call's `card_data`: a test
  named in `census_data` but not in `card_data` gets the shared census with no
  release to make it from, so it can only skip,
- asserts every test target whose sources open the release is named in its
  crate's `card_data`,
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

The second check is `gx-scenario`'s, which reaches the release without any reader above: a
scenario file with a `def "..." oracle <id>` line plays a real card (docs/hld/16-scenarios.md).
A `gx-scenario` test target (`tests/<name>.rs`, `tests/<dir>/`) that names such a scenario, or
walks the whole corpus (`run::files(`), must be in both `card_data` and `census_data`.
What it sees: a string literal in the target's sources that is a scenario's path under
`scenarios/` (`716/x.scn`, or with the `scenarios/` prefix), its name (the file stem), or a
directory of them (`scenarios/716`, `scenarios/716/`). What it cannot see: a path built at run
time (`format!`, `join` of pieces), a name read from a file, a scenario reached through another
crate's helper, a `.scn` outside `scenarios/`, and a scenario text written inline in the test
(`def "..." oracle <id>` in a string: `oracle_face` is listed by hand). The fixtures that prove it
can fail are text inside the check (`test_the_scenario_check_fails_...`), not a tree, so no
protected `tools/static/fixtures` path changes.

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
import tempfile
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
# The calls that open the pinned release itself, and `gx-bench`'s `real` module that loads it.
# This rule ran in `oracle_pins_test.py` too, a Bazel test whose sandbox has no crates tree, so
# it returned early there and six test files broke it unseen (#6659).
RELEASE_PATTERN = re.compile(r"default_dir\(|Release::open|\breal::")
CARD_DATA_NONE = re.compile(r"^//[ \t]*card-data:[ \t]*none\b[ \t:(]*\w")
CENSUS_DECL = "gx_census("
# A `tests/<dir>/` that is a helper, not a test: it holds the reader (`Index::open(`) its callers
# are named for through `READERS`, and no `gx_tests` target is named after it.
HELPER_DIRS = frozenset({"pinned_cards"})
# The crate whose tests play scenarios, and the call that walks the whole corpus.
SCENARIO_CRATE = "gx-scenario"
CORPUS_WALKERS = ("run::files(",)
STRING_LITERAL = re.compile(r'"((?:[^"\\\n]|\\.)*)"')
ORACLE_DEF = re.compile(r"^\s*def\s+.*\boracle\s+\S+", re.MULTILINE)
SCENARIO_NAME = re.compile(r"^\s*scenario\s+(\S+)", re.MULTILINE)

# The one crate that declares the shared census (`tests.bzl`'s CENSUS_PACKAGE).
CENSUS_CRATE = "gx-front"

# `--root DIR`: the tree to read instead of the checkout (a fixture tree).
ROOT: pathlib.Path | None = None

# The list of `//crates/<name>:test_sources` this check reads (`gx_tests`,
# tools/build/tests.bzl). A crate gets a line here when it gets a BUILD file.
CRATE_SOURCES_BZL = "tools/build/crate_sources.bzl"

# Crates whose data tests are scheduled for a later brief (part of #479): their
# data tests do not read the release through `@oracle_grammar` yet. Drop each entry
# as its crate adds `card_data` or `census_data`; the guard fails if one already has.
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


def oracle_scenarios(scenarios: dict[str, str]) -> dict[str, str]:
    """`{key: scenario-relative path}` for every `{path under scenarios/: text}` with an `oracle` def.

    A key is the path under `scenarios/` (`716/x.scn`), the file stem and the `scenario` name.
    """
    found: dict[str, str] = {}
    for rel, text in scenarios.items():
        if not ORACLE_DEF.search(text):
            continue
        found[rel] = rel
        found[pathlib.PurePosixPath(rel).stem] = rel
        named = SCENARIO_NAME.search(text)
        if named:
            found[named.group(1)] = rel
    return found


def read_scenarios(root: pathlib.Path) -> dict[str, str]:
    base = root / "scenarios"
    scns = sorted(base.rglob("*.scn")) if base.is_dir() else []
    return {p.relative_to(base).as_posix(): p.read_text(encoding="utf-8") for p in scns}


def scenario_hits(text: str, oracle: dict[str, str]) -> list[str]:
    """What in a test's source plays an `oracle` scenario: its paths, or a corpus walk."""
    code = strip_line_comments(text)
    hits = {f"{w} walks the corpus" for w in CORPUS_WALKERS if w in code}
    dirs = {rel.rsplit("/", 1)[0] for rel in oracle.values() if "/" in rel}
    for lit in STRING_LITERAL.findall(code):
        lit = lit.removeprefix("scenarios/").removesuffix("/")
        if lit in oracle:
            hits.add(f'"{lit}" -> {oracle[lit]}')
        elif lit in dirs:
            hits.add(f'"{lit}/" holds oracle scenarios')
    return sorted(hits)


def scenario_missing(build_text: str, sources: dict[str, str], oracle: dict[str, str]) -> list[str]:
    """One line per `gx-scenario` test target that plays an oracle scenario and lacks a list.

    `sources` is `{test target: its source text}`.
    """
    _, card, census = parse_gx_tests(build_text)
    missing: list[str] = []
    for name, text in sorted(sources.items()):
        hits = scenario_hits(text, oracle)
        for label, listed in (("card_data", card), ("census_data", census)):
            if hits and name not in listed:
                missing.append(f"test `{name}` is not in `{label}`: " + "; ".join(hits[:3]))
    return missing


def read_test_sources(tests_dir: pathlib.Path) -> dict[str, str]:
    """`{test target: the text of its files}` for `tests/*.rs` and `tests/<dir>/**/*.rs`."""
    out: dict[str, str] = {}
    for rs in sorted(tests_dir.rglob("*.rs")):
        name = test_name_for_path(tests_dir, rs)
        out[name] = out.get(name, "") + rs.read_text(encoding="utf-8") + "\n"
    return out


def release_missing(tests_dir: pathlib.Path, card: set[str], crate: str) -> list[str]:
    """One line per test file of a crate that opens the release and is not in `card_data`."""
    missing: list[str] = []
    if not tests_dir.is_dir():
        return missing
    for rs in sorted(tests_dir.rglob("*.rs")):
        text = rs.read_text(encoding="utf-8")
        hit = RELEASE_PATTERN.search(strip_line_comments(text))
        name = test_name_for_path(tests_dir, rs)
        if hit and name not in card and not CARD_DATA_NONE.match(text):
            missing.append(f"crates/{crate}: test `{name}` ({hit.group(0)})")
    return missing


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

    def test_release_readers_are_card_data(self) -> None:
        missing: list[str] = []
        stale_pending: list[str] = []
        for crate, build_path in crate_builds(self.crates_dir):
            _, card, _ = parse_gx_tests(build_path.read_text(encoding="utf-8"))
            if crate in PENDING_CENSUS_CRATES:
                if card:
                    stale_pending.append(crate)
                continue
            missing += release_missing(build_path.parent / "tests", card, crate)
        self.assertEqual(
            stale_pending,
            [],
            "remove migrated crates from PENDING_CENSUS_CRATES: " + ", ".join(stale_pending),
        )
        self.assertEqual(
            missing,
            [],
            "a test that opens the release is named in its crate's `gx_tests(card_data = [...])`, "
            "or it skips in CI and passes; one that only builds cards by hand starts with "
            "`// card-data: none (<reason>)`:\n  " + "\n  ".join(missing),
        )

    def test_the_release_check_fails_on_an_unlisted_file(self) -> None:
        opens = "use gx_bench::real::RealBook;\n"
        with tempfile.TemporaryDirectory() as d:
            tests = pathlib.Path(d)
            (tests / "plain.rs").write_text("// gx_bench::real::load\nfn f() {}\n")
            (tests / "opens.rs").write_text(opens)
            (tests / "hand.rs").write_text("// card-data: none (hand-built cards)\n" + opens)
            (tests / "bare.rs").write_text("// card-data: none\n" + opens)
            (tests / "dir").mkdir()
            (tests / "dir/mod.rs").write_text("//! doc\n")
            (tests / "dir/more.rs").write_text("fn f() { Release::open(&d); }\n")
            self.assertEqual(
                release_missing(tests, set(), "x"),
                [
                    "crates/x: test `bare` (real::)",
                    "crates/x: test `dir` (Release::open)",
                    "crates/x: test `opens` (real::)",
                ],
            )
            self.assertEqual(release_missing(tests, {"bare", "dir", "opens"}, "x"), [])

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

    def test_scenario_hits_reads_paths_names_dirs_and_walks(self) -> None:
        oracle = {"716/a-b.scn": "716/a-b.scn", "a-b": "716/a-b.scn"}
        self.assertEqual(scenario_hits('f("scenarios/716/a-b.scn")', oracle), ['"716/a-b.scn" -> 716/a-b.scn'])
        self.assertEqual(scenario_hits('f("716/a-b.scn")', oracle), ['"716/a-b.scn" -> 716/a-b.scn'])
        self.assertEqual(scenario_hits('run("a-b")', oracle), ['"a-b" -> 716/a-b.scn'])
        self.assertEqual(scenario_hits('read_dir(r.join("scenarios/716"))', oracle), ['"716/" holds oracle scenarios'])
        self.assertEqual(scenario_hits("for f in run::files(&root) {", oracle), ["run::files( walks the corpus"])
        self.assertEqual(scenario_hits('// "a-b"\nf("other.scn")', oracle), [])

    def test_oracle_scenario_tests_are_card_and_census_data(self) -> None:
        build_path = self.crates_dir / SCENARIO_CRATE / "BUILD.bazel"
        tests_dir = build_path.parent / "tests"
        if not tests_dir.is_dir():
            return
        missing = scenario_missing(
            build_path.read_text(encoding="utf-8"),
            read_test_sources(tests_dir),
            oracle_scenarios(read_scenarios(self.root)),
        )
        self.assertEqual(
            missing,
            [],
            f"`{SCENARIO_CRATE}` tests that play a scenario with an `oracle` definition read "
            "the release and the census: name them in `gx_tests(card_data = [...], "
            "census_data = [...])` (BUILD edit only):\n  " + "\n  ".join(missing),
        )

    def test_the_scenario_check_fails_on_an_unlisted_target_and_passes_a_listed_one(self) -> None:
        # The fixtures are text here, not a tree: `tools/static/fixtures*` is protected.
        scenarios = {
            "716/plays-a-card.scn": "scenario plays-a-card\ndef \"Stand-in X\" oracle 0-0\n",
            "716/plain.scn": "scenario plain\ndef \"Hand\" creature\n",
        }
        oracle = oracle_scenarios(scenarios)
        by_path = 'fn t() { run("scenarios/716/plays-a-card.scn"); }'
        by_name = 'fn t() { play("plays-a-card"); }'
        by_walk = "fn t() { for f in run::files(&root) {} }"
        plain = 'fn t() { run("scenarios/716/plain.scn"); }'
        unlisted = 'gx_tests(lib = ":x", card_data = ["other"], census_data = ["other"])\n'
        listed = 'gx_tests(lib = ":x", card_data = ["a", "b", "c"], census_data = ["a", "b", "c"])\n'
        half = 'gx_tests(lib = ":x", card_data = ["a"], census_data = [])\n'
        sources = {"a": by_path, "b": by_name, "c": by_walk, "d": plain}
        self.assertEqual(len(scenario_missing(unlisted, sources, oracle)), 6)
        self.assertEqual(scenario_missing(listed, sources, oracle), [])
        self.assertEqual(
            scenario_missing(half, {"a": by_path}, oracle),
            ['test `a` is not in `census_data`: "716/plays-a-card.scn" -> 716/plays-a-card.scn'],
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
