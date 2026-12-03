#!/usr/bin/env python3
"""Parity checks for the oracle_grammar Bazel repository rule pins.

Runs without card data under `python3 -I`:
- mirrors `parse_str_const` / `parse_int_const` from `tools/build/oracle.bzl`,
- checks that every pin in `crates/gx-front/src/ogram.rs` parses cleanly and
  every SHA-256 pin is 64 lowercase hex digits,
- checks that `tools/build/oracle.bzl` verifies the exact same file hashes and
  manifest/schema pins as `Release::open` (plus the two gzipped files
  `Release::lines` hashes), and
- checks that `tools/cards/fetch.sh`'s `sed` lines read a subset of the same
  consts and fetch the same five release files.
"""

import ast
import pathlib
import re
import unittest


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
    """Same algorithm and cases as `parse_str_const` in `tools/build/oracle.bzl`."""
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
    """Same algorithm and cases as `parse_int_const` in `tools/build/oracle.bzl`."""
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


def parse_bzl_tuple(bzl_text: str, name: str) -> tuple:
    m = re.search(rf"(?m)^{re.escape(name)}\s*=\s*(\([^\)]*\))", bzl_text)
    if not m:
        raise AssertionError(f"{name} tuple not found in tools/build/oracle.bzl")
    val = ast.literal_eval(m.group(1))
    if not isinstance(val, tuple):
        raise AssertionError(f"{name} must be a tuple")
    return val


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

        # The Starlark file defines the same parser helper names.
        self.assertIn("def parse_str_const(", bzl_text)
        self.assertIn("def parse_int_const(", bzl_text)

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

        # Every checked pin name is enforced by oracle.bzl.
        for pin_name in bzl_pins:
            self.assertIn(pin_name, bzl_text)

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
        bzl_parsed_consts = set(
            re.findall(r'(?:parse_(?:str|int)_const|_require_(?:str|int))\([^,]+,\s*"([A-Z0-9_]+)"\)', bzl_text)
        )
        self.assertTrue(
            fetch_consts.issubset(bzl_parsed_consts),
            f"fetch.sh consts {sorted(fetch_consts)} not all parsed by oracle.bzl {sorted(bzl_parsed_consts)}",
        )

        m = re.search(r'(?m)^ASSETS="([^"]+)"', self.fetch_text)
        self.assertIsNotNone(m, "ASSETS= line missing from tools/cards/fetch.sh")
        fetch_assets = set(m.group(1).split())
        bzl_files = set(parse_bzl_tuple(bzl_text, "PINNED_FILES"))
        self.assertEqual(fetch_assets, bzl_files)


if __name__ == "__main__":
    unittest.main()
