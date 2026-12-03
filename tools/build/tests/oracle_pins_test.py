#!/usr/bin/env python3
"""Parity checks for the oracle_grammar Bazel repository rule pins.

Runs without card data under `python3 -I`:
- mirrors `parse_stamp` from `tools/build/oracle.bzl` and derives
  `tools/build/oracle_pins.txt` from `crates/gx-front/src/ogram.rs` with
  `--write`,
- checks that every pin in `crates/gx-front/src/ogram.rs` parses cleanly and
  every SHA-256 pin is 64 lowercase hex digits,
- checks that `tools/build/oracle_pins.txt` still holds exactly the consts
  `oracle.bzl` reads, and that it has not drifted from `ogram.rs`,
- checks that `tools/build/oracle.bzl` verifies the exact same file hashes and
  manifest/schema pins as `Release::open` (plus the two gzipped files
  `Release::lines` hashes) and that its code, not its docstring, enforces every
  `CHECKED_PINS` name, and
- checks that `tools/cards/fetch.sh`'s `sed` lines read a subset of the same
  consts and fetch the same five release files, and
- checks that every `crates/*/tests/**/*.rs` file calling `default_dir(`,
  `real::`, or `Release::open` is named in its crate's `gx_tests(card_data =
  [...])`, or carries a first-line `// card-data: none` comment with a reason.
"""

import ast
import os
import pathlib
import re
import sys
import unittest


# Crates whose card-data tests are scheduled for brief I479c (part of #479).
# Drop each entry as its crate adds `card_data = [...]` in BUILD.bazel; the
# guard fails if any crate listed here already declares `card_data`.
PENDING_CARD_DATA_CRATES = frozenset({
    "gx-client",
    "gx-encode",
    "gx-policy",
    "gx-server",
    "gx-web",
})

CARD_DATA_PATTERN = re.compile(r"default_dir\(|real::|Release::open")
CARD_DATA_NONE_RE = re.compile(r"^//\s*card-data:\s*none\b(.*)$")

# The pin stamp `oracle.bzl` reads instead of `crates/gx-front/src/ogram.rs`,
# and the consts it holds: exactly the ones the rule needs.
STAMP_PATH = "tools/build/oracle_pins.txt"
STAMP_STR_CONSTS = (
    "TAG",
    "FACES_SHA256",
    "MANIFEST_SHA256",
    "SOURCE_SHA256",
    "SCHEMA_SHA256",
    "SCHEMA_FILE",
    "ABSENT",
)
STAMP_INT_CONSTS = ("SCHEMA_VERSION",)
STAMP_HEADER = (
    "# Derived from crates/gx-front/src/ogram.rs; never edit by hand.\n"
    "# Regenerate with `python3 tools/build/tests/oracle_pins_test.py --write`;\n"
    "# `test_pin_stamp_matches_ogram` fails when this file and ogram.rs disagree.\n"
)


def repo_root() -> pathlib.Path:
    cwd = pathlib.Path.cwd()
    if (cwd / "crates/gx-front/src/ogram.rs").is_file():
        return cwd
    here = pathlib.Path(__file__).resolve()
    for parent in here.parents:
        if (parent / "crates/gx-front/src/ogram.rs").is_file():
            return parent
    raise RuntimeError(f"cannot locate workspace root from {here}")


def parse_str_const(text: str, name: str):
    """Reads one `pub const NAME: &str = "...";` out of `ogram.rs` for `--write`.

    `tools/cards/fetch.sh` `sed`s the same consts; this is the Python side that
    derives the stamp.
    """
    needle = "pub const " + name + ": &str ="
    idx = text.find(needle)
    if idx < 0:
        return None
    rest = text[idx + len(needle) :]
    start = rest.find('"')
    if start < 0:
        return None
    tail = rest[start + 1 :]
    end = tail.find('"')
    if end < 0:
        return None
    raw = tail[:end]
    parts = raw.split("\\\n")
    out = parts[0]
    for part in parts[1:]:
        out += part.lstrip(" \t")
    return out


def parse_int_const(text: str, name: str):
    """Reads one `pub const NAME: i64 = <int>;` out of `ogram.rs` for `--write`."""
    needle = "pub const " + name + ": i64 ="
    idx = text.find(needle)
    if idx < 0:
        return None
    rest = text[idx + len(needle) :]
    semi = rest.find(";")
    if semi < 0:
        return None
    val = rest[:semi].strip()
    if not val or not val.isdigit():
        return None
    return int(val)


def extract_fn_body(text: str, signature_prefix: str) -> str:
    start = text.find(signature_prefix)
    if start < 0:
        raise AssertionError(f"signature not found: {signature_prefix}")
    brace = text.find("{", start)
    if brace < 0:
        raise AssertionError(f"opening brace not found for: {signature_prefix}")
    depth = 0
    for i in range(brace, len(text)):
        ch = text[i]
        if ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                return text[brace : i + 1]
    raise AssertionError(f"unterminated body for: {signature_prefix}")


def parse_stamp(text: str) -> dict[str, str]:
    """Same algorithm as `parse_stamp` in `tools/build/oracle.bzl`."""
    out: dict[str, str] = {}
    for line in text.splitlines():
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        name, sep, value = line.partition("=")
        if not sep:
            raise AssertionError(f"cannot parse the pin stamp line: {line}")
        out[name.strip()] = value.strip()
    return out


def render_stamp(ogram_text: str) -> str:
    """The stamp `--write` writes, from the pins in `crates/gx-front/src/ogram.rs`."""
    lines = [STAMP_HEADER.rstrip("\n")]
    for name in STAMP_STR_CONSTS:
        val = parse_str_const(ogram_text, name)
        if val is None:
            raise AssertionError(f"ogram.rs has no `pub const {name}: &str`")
        lines.append(f"{name} = {val}")
    for name in STAMP_INT_CONSTS:
        val = parse_int_const(ogram_text, name)
        if val is None:
            raise AssertionError(f"ogram.rs has no `pub const {name}: i64`")
        lines.append(f"{name} = {val}")
    return "\n".join(lines) + "\n"


def extract_def(text: str, name: str) -> str:
    """The whole `def <name>(...)` block of a Starlark file, by indentation."""
    lines = text.splitlines()
    start = next((i for i, line in enumerate(lines) if line.startswith(f"def {name}(")), None)
    if start is None:
        raise AssertionError(f"oracle.bzl has no `def {name}(`")
    end = start + 1
    while end < len(lines) and (not lines[end].strip() or lines[end].startswith((" ", "\t"))):
        end += 1
    return "\n".join(lines[start:end]) + "\n"


def starlark_parse_stamp(bzl_text: str):
    """`parse_stamp` from `oracle.bzl`, compiled and returned as Python.

    The stamp parser is plain control flow over a string, which is the same in
    Starlark and Python; `fail` is the only builtin it needs and is provided,
    so the rule's own parser is what the stamp is read with here.
    """

    def fail(message):
        raise AssertionError(message)

    namespace: dict = {"fail": fail}
    source = extract_def(bzl_text, "parse_stamp")
    exec(compile(source, "tools/build/oracle.bzl", "exec"), namespace)  # noqa: S102
    return namespace["parse_stamp"]


def parse_bzl_tuple(bzl_text: str, name: str) -> tuple:
    m = re.search(rf"(?m)^{re.escape(name)}\s*=\s*(\([^\)]*\))", bzl_text)
    if not m:
        raise AssertionError(f"{name} tuple not found in tools/build/oracle.bzl")
    val = ast.literal_eval(m.group(1))
    if not isinstance(val, tuple):
        raise AssertionError(f"{name} must be a tuple")
    return val


def parse_bzl_dict_keys(bzl_text: str, name: str) -> set[str]:
    """The `"key": value` keys of a flat `NAME = { ... }` table in a .bzl file."""
    m = re.search(rf"(?ms)^{re.escape(name)} = \{{(.*?)^\}}", bzl_text)
    if not m:
        raise AssertionError(f"{name} table not found in tools/build/oracle.bzl")
    return set(re.findall(r'^\s*"([^"]+)":', m.group(1), re.MULTILINE))


def parse_build_card_data(build_text: str) -> tuple[bool, set[str]]:
    """Return `(has_attr, names)` from every `gx_tests(card_data = [...])` call."""
    tree = ast.parse(build_text)
    has_attr = False
    names: set[str] = set()
    for node in ast.walk(tree):
        if (
            isinstance(node, ast.Call)
            and isinstance(node.func, ast.Name)
            and node.func.id == "gx_tests"
        ):
            for kw in node.keywords:
                if kw.arg == "card_data":
                    has_attr = True
                    val = ast.literal_eval(kw.value)
                    if not isinstance(val, (list, tuple)):
                        raise AssertionError("gx_tests card_data must be a list of strings")
                    for item in val:
                        if not isinstance(item, str):
                            raise AssertionError(f"card_data entry is not a string: {item!r}")
                        names.add(item)
    return has_attr, names


def has_card_data_none_comment(text: str) -> bool:
    """True when line 1 is `// card-data: none` with a non-empty reason."""
    lines = text.splitlines()
    if not lines:
        return False
    m = CARD_DATA_NONE_RE.match(lines[0].strip())
    if not m:
        return False
    reason = m.group(1).strip(" :-—()[]")
    return bool(reason)


def strip_line_comments(text: str) -> str:
    return "\n".join(line.split("//", 1)[0] for line in text.splitlines())


def strip_module_docstring(text: str) -> str:
    """The file without its leading module docstring."""
    m = re.match(r'\s*"""(?:.|\n)*?"""\n', text)
    return text[m.end() :] if m else text


def strip_hash_comments(text: str) -> str:
    """The file without `#` comments (a `#` inside a string literal is kept)."""
    out: list[str] = []
    for line in text.splitlines():
        quote = None
        cut = len(line)
        i = 0
        while i < len(line):
            ch = line[i]
            if quote:
                if ch == "\\":
                    i += 2
                    continue
                if ch == quote:
                    quote = None
            elif ch in "\"'":
                quote = ch
            elif ch == "#":
                cut = i
                break
            i += 1
        out.append(line[:cut])
    return "\n".join(out)


def strip_calls(text: str, name: str) -> str:
    """The text without every `name(...)` call, its message included."""
    out: list[str] = []
    i = 0
    while True:
        j = text.find(name + "(", i)
        if j < 0:
            out.append(text[i:])
            return "".join(out)
        out.append(text[i:j])
        k = text.index("(", j)
        depth = 0
        while k < len(text):
            if text[k] == "(":
                depth += 1
            elif text[k] == ")":
                depth -= 1
                if depth == 0:
                    break
            k += 1
        i = k + 1


def strip_bzl_tuple(text: str, name: str) -> str:
    """The text without the `NAME = (...)` declaration itself.

    A pin name listed in `CHECKED_PINS` is the contract, not a check that
    enforces it, so the list's own declaration is cut before the search.
    """
    return re.sub(rf"(?ms)^{re.escape(name)} = \(.*?^\)\n", "", text)


def enforcement_code(bzl_text: str) -> str:
    """`oracle.bzl`'s code with its docstring, comments and `fail()` messages gone.

    A pin named only in the module docstring, in a `#` comment, inside a
    `fail("... <pin> ...")` message or in the `CHECKED_PINS` declaration that
    holds it is documentation, not a check: deleting the code that enforces it
    leaves every one of those in place.
    """
    code = strip_hash_comments(strip_calls(strip_module_docstring(bzl_text), "fail"))
    return strip_bzl_tuple(code, "CHECKED_PINS")


def card_data_hits(text: str) -> list[str]:
    return sorted(set(CARD_DATA_PATTERN.findall(strip_line_comments(text))))


def test_name_for_path(tests_dir: pathlib.Path, path: pathlib.Path) -> str:
    rel = path.relative_to(tests_dir)
    if len(rel.parts) == 1:
        return rel.stem
    return rel.parts[0]


class OraclePinsTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.root = repo_root()
        cls.ogram_text = (cls.root / "crates/gx-front/src/ogram.rs").read_text(encoding="utf-8")
        cls.fetch_text = (cls.root / "tools/cards/fetch.sh").read_text(encoding="utf-8")
        cls.bzl_path = cls.root / "tools/build/oracle.bzl"

    def test_parser_handles_same_line_next_line_and_continuations(self) -> None:
        sample = (
            'pub const SAME: &str = "abc";\n'
            "pub const NEXT: &str =\n"
            '    "def";\n'
            'pub const CONT: &str = "one \\\n'
            '    two";\n'
            "pub const NUM: i64 = 42;\n"
        )
        self.assertEqual(parse_str_const(sample, "SAME"), "abc")
        self.assertEqual(parse_str_const(sample, "NEXT"), "def")
        self.assertEqual(parse_str_const(sample, "CONT"), "one two")
        self.assertIsNone(parse_str_const(sample, "MISSING"))
        self.assertEqual(parse_int_const(sample, "NUM"), 42)
        self.assertIsNone(parse_int_const(sample, "MISSING"))

    def test_ogram_pins_parse_and_hashes_are_64_hex_digits(self) -> None:
        tag = parse_str_const(self.ogram_text, "TAG")
        schema_file = parse_str_const(self.ogram_text, "SCHEMA_FILE")
        schema_version = parse_int_const(self.ogram_text, "SCHEMA_VERSION")
        absent = parse_str_const(self.ogram_text, "ABSENT")

        self.assertTrue(tag and tag.startswith("faces-oracle-"), f"bad TAG: {tag!r}")
        self.assertIsNotNone(schema_version)
        self.assertEqual(schema_file, f"schema-{schema_version}.json")
        self.assertTrue(absent and "oracle-grammar release absent" in absent)

        hex64 = re.compile(r"^[0-9a-f]{64}$")
        for const_name in ("FACES_SHA256", "MANIFEST_SHA256", "SOURCE_SHA256", "SCHEMA_SHA256"):
            digest = parse_str_const(self.ogram_text, const_name)
            self.assertIsNotNone(digest, f"{const_name} did not parse")
            self.assertRegex(digest, hex64, f"{const_name} is not 64 lowercase hex digits")

    def test_oracle_bzl_matches_release_open_hashes_and_pins(self) -> None:
        self.assertTrue(
            self.bzl_path.is_file(),
            f"missing repository rule file: {self.bzl_path}",
        )
        bzl_text = self.bzl_path.read_text(encoding="utf-8")

        # The Starlark file defines the stamp parser the pins are read with.
        self.assertIn("def parse_stamp(", bzl_text)

        # Extract Release::open's Error::Hash(...) and Error::Pin(...) arms.
        open_body = extract_fn_body(self.ogram_text, "pub fn open(dir: &Path)")
        open_hashes = set(re.findall(r'Error::Hash\((?:"([^"]+)"|([A-Z0-9_]+))\)', open_body))
        open_hash_names = {a or b for a, b in open_hashes}
        open_pins = set(re.findall(r'Error::Pin\("([^"]+)"\)', open_body))

        # Plus the two gzipped files hashed lazily by Release::lines.
        lazy_files = set(re.findall(r'self\.lines\("([^"]+)"', self.ogram_text))
        expected_hashes = open_hash_names | lazy_files

        bzl_hashes = set(parse_bzl_tuple(bzl_text, "CHECKED_HASHES"))
        bzl_pins = set(parse_bzl_tuple(bzl_text, "CHECKED_PINS"))
        bzl_files = set(parse_bzl_tuple(bzl_text, "PINNED_FILES"))

        self.assertEqual(
            bzl_hashes,
            expected_hashes,
            "oracle.bzl CHECKED_HASHES drifted from ogram.rs Release::open/lines",
        )
        self.assertEqual(
            bzl_pins,
            open_pins,
            "oracle.bzl CHECKED_PINS drifted from ogram.rs Release::open",
        )
        self.assertEqual(
            bzl_files,
            {"faces.jsonl.gz", "oracle-source.jsonl.gz", "manifest.json", "SHA256SUMS"},
            "oracle.bzl PINNED_FILES drifted from the release file set (excluding SCHEMA_FILE)",
        )

    def test_pin_stamp_matches_ogram(self) -> None:
        stamp_path = self.root / STAMP_PATH
        self.assertTrue(stamp_path.is_file(), f"missing pin stamp: {STAMP_PATH}")
        stamp_text = stamp_path.read_text(encoding="utf-8")

        # Byte-exact: `--write` is idempotent, so a hand edit is a failure and
        # the stamp stays a derived artifact of ogram.rs.
        self.assertEqual(
            stamp_text,
            render_stamp(self.ogram_text),
            f"{STAMP_PATH} drifted from crates/gx-front/src/ogram.rs: "
            "regenerate it with `python3 tools/build/tests/oracle_pins_test.py --write`",
        )

    def test_pin_stamp_parser_is_the_rules_and_holds_only_what_it_reads(self) -> None:
        bzl_text = self.bzl_path.read_text(encoding="utf-8")
        stamp_text = (self.root / STAMP_PATH).read_text(encoding="utf-8")

        # The rule's own `parse_stamp`, not a copy of it.
        rule_parse = starlark_parse_stamp(bzl_text)
        rule_stamp = rule_parse(stamp_text)
        self.assertEqual(rule_stamp, parse_stamp(stamp_text), "parse_stamp mirrors drifted")

        # And the stamp holds exactly the consts the rule reads: no more (a
        # stale pin nobody checks) and no fewer (a value read from nowhere).
        read = set(
            re.findall(
                r'_require_(?:str|int)\(pins,\s*"([A-Z0-9_]+)"\)',
                bzl_text,
            )
        )
        self.assertEqual(read, set(rule_stamp), "oracle.bzl reads other consts than the stamp holds")

    def test_every_checked_pin_is_enforced_by_code(self) -> None:
        self.assertTrue(
            self.bzl_path.is_file(),
            f"missing repository rule file: {self.bzl_path}",
        )
        bzl_text = self.bzl_path.read_text(encoding="utf-8")
        checked = set(parse_bzl_tuple(bzl_text, "CHECKED_PINS"))
        pinned_files = set(parse_bzl_tuple(bzl_text, "PINNED_FILES"))
        # The rule's own body, not a helper it may stop calling: a name in
        # CHECKED_PINS that no code in there reads is documentation.
        code = enforcement_code(extract_def(bzl_text, "_oracle_grammar_impl"))

        # A pin that names a release file is enforced by the body's loop over
        # the watched release files; any other pin name must appear in the
        # checks themselves, not in prose.
        missing = sorted(name for name in checked if name not in pinned_files and name not in code)
        self.assertEqual(
            missing,
            [],
            "no check in _oracle_grammar_impl enforces these CHECKED_PINS names once its "
            "comments and fail() messages are removed: " + ", ".join(missing),
        )

        # And the list drives the checks: the body iterates it, resolves each
        # name through PIN_SOURCES, and compares the value it read.
        for pattern, what in (
            (r"for name in CHECKED_PINS:", "iterate CHECKED_PINS"),
            (r"PIN_SOURCES\.get\(name", "read the PIN_SOURCES row of each name"),
            (r"!= expected\[name\]|!= sums_expected\[", "compare each pin with its value"),
        ):
            self.assertTrue(
                re.search(pattern, code),
                f"oracle.bzl must {what}: the pin contract is code, not prose",
            )
        self.assertEqual(
            parse_bzl_dict_keys(bzl_text, "PIN_SOURCES"),
            checked,
            "oracle.bzl PIN_SOURCES must hold one row per CHECKED_PINS name",
        )

    def test_fetch_sh_reads_same_consts_and_release_files(self) -> None:
        self.assertTrue(
            self.bzl_path.is_file(),
            f"missing repository rule file: {self.bzl_path}",
        )
        bzl_text = self.bzl_path.read_text(encoding="utf-8")

        fetch_consts = set(re.findall(r"pub const ([A-Z0-9_]+):", self.fetch_text))
        self.assertEqual(
            fetch_consts,
            {"TAG", "SCHEMA_VERSION", "SCHEMA_SHA256", "SCHEMA_FILE"},
            f"unexpected fetch.sh consts: {sorted(fetch_consts)}",
        )
        bzl_stamp = set(parse_stamp((self.root / STAMP_PATH).read_text(encoding="utf-8")))
        self.assertTrue(
            fetch_consts.issubset(bzl_stamp),
            f"fetch.sh consts {sorted(fetch_consts)} not all in {STAMP_PATH} {sorted(bzl_stamp)}",
        )

        m = re.search(r'(?m)^ASSETS="([^"]+)"', self.fetch_text)
        self.assertIsNotNone(m, "ASSETS= line missing from tools/cards/fetch.sh")
        fetch_assets = set(m.group(1).split())
        bzl_files = set(parse_bzl_tuple(bzl_text, "PINNED_FILES"))
        self.assertEqual(fetch_assets, bzl_files)

    def test_card_data_guard_helpers(self) -> None:
        has_attr, names = parse_build_card_data(
            'gx_tests(lib = ":x", card_data = ["a", "b"])\n'
        )
        self.assertTrue(has_attr)
        self.assertEqual(names, {"a", "b"})
        self.assertEqual(parse_build_card_data('gx_tests(lib = ":x")\n'), (False, set()))

        self.assertTrue(has_card_data_none_comment("// card-data: none (hand-built rows)\n"))
        self.assertTrue(has_card_data_none_comment("// card-data: none: invented cards\n"))
        self.assertFalse(has_card_data_none_comment("// card-data: none\n"))
        self.assertFalse(has_card_data_none_comment("// card-data: none:\n"))
        self.assertFalse(
            has_card_data_none_comment("//! doc\n// card-data: none (wrong line)\n")
        )

        self.assertEqual(card_data_hits("let _ = ogram::default_dir();"), ["default_dir("])
        self.assertEqual(card_data_hits("use gx_bench::real::RealBook;"), ["real::"])
        self.assertEqual(card_data_hits("Release::open(&dir)"), ["Release::open"])
        self.assertEqual(card_data_hits("/// mentions gx-bench::real::RealBook\n"), [])

        tests_dir = pathlib.Path("crates/example/tests")
        self.assertEqual(test_name_for_path(tests_dir, tests_dir / "census.rs"), "census")
        self.assertEqual(
            test_name_for_path(tests_dir, tests_dir / "real_attached/commander.rs"),
            "real_attached",
        )

    def test_data_tests_are_listed_in_card_data(self) -> None:
        crates_dir = self.root / "crates"
        if not (crates_dir / "gx-bench/BUILD.bazel").is_file():
            self.assertTrue(
                bool(os.environ.get("TEST_SRCDIR")),
                f"crates tree missing at {crates_dir} outside Bazel sandbox",
            )
            return

        missing: list[str] = []
        stale_pending: list[str] = []
        for crate_dir in sorted(p for p in crates_dir.iterdir() if p.is_dir()):
            crate = crate_dir.name
            build_path = crate_dir / "BUILD.bazel"
            if not build_path.is_file():
                continue
            has_attr, declared = parse_build_card_data(build_path.read_text(encoding="utf-8"))
            if crate in PENDING_CARD_DATA_CRATES:
                if has_attr:
                    stale_pending.append(crate)
                continue
            tests_dir = crate_dir / "tests"
            if not tests_dir.is_dir():
                continue
            for rs in sorted(tests_dir.rglob("*.rs")):
                text = rs.read_text(encoding="utf-8")
                hits = card_data_hits(text)
                if not hits:
                    continue
                name = test_name_for_path(tests_dir, rs)
                if name in declared or has_card_data_none_comment(text):
                    continue
                rel = rs.relative_to(self.root)
                missing.append(f"{rel} (test `{name}`, matched {', '.join(hits)})")

        self.assertEqual(
            stale_pending,
            [],
            "remove migrated crates from PENDING_CARD_DATA_CRATES: " + ", ".join(stale_pending),
        )
        self.assertEqual(
            missing,
            [],
            "tests referencing card-data APIs must be listed in their crate's "
            "`gx_tests(card_data = [...])` or start with `// card-data: none (<reason>)`:\n  "
            + "\n  ".join(missing),
        )


if __name__ == "__main__":
    if "--write" in sys.argv[1:]:
        # The stamp is a derived artifact: `--write` regenerates it from
        # `ogram.rs`, and `test_pin_stamp_matches_ogram` fails when it drifts.
        _root = repo_root()
        (_root / STAMP_PATH).write_text(
            render_stamp((_root / "crates/gx-front/src/ogram.rs").read_text(encoding="utf-8")),
            encoding="utf-8",
        )
        print(f"wrote {STAMP_PATH}")
        sys.argv = [sys.argv[0]] + [a for a in sys.argv[1:] if a != "--write"]
    unittest.main()
