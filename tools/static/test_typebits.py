"""Tests for tools/static/typebits.py.

    python3 -m unittest tools/static/test_typebits.py
"""
import os
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, os.path.dirname(__file__))
import typebits


def tree(files):
    d = tempfile.TemporaryDirectory()
    for rel, text in files.items():
        p = Path(d.name) / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(text)
    return d


class TypeBits(unittest.TestCase):
    def hits(self, files):
        with tree(files) as root:
            return typebits.scan(root)

    def test_refuses_each_spelling(self):
        for line in (
            "const CREATURE: u16 = 1 << 3;",
            "const ENCHANT: u16 = 2;",
            "pub const LAND: u16 = 1 << 8;",
            "pub(crate) const ARTIFACT_BOTH: u8 = 3;",
            "    const BATTLE: u32 = 1 << 1;",
            "const KINDRED : u16 = 4;",
        ):
            self.assertEqual(len(self.hits({"crates/a/tests/t.rs": line + "\n"})), 1, line)

    def test_covers_benches_and_subdirs(self):
        files = {
            "crates/a/benches/b.rs": "const SORCERY: u16 = 1 << 13;\n",
            "crates/a/tests/sub/c.rs": "const INSTANT: u16 = 64;\n",
        }
        self.assertEqual(len(self.hits(files)), 2)

    def test_allows_imports_and_other_names(self):
        ok = (
            "use gx_compile::layout::types::{CREATURE, LAND};\n"
            "const FIELD: u16 = 3;\n"
            "const LANDS: usize = 3;\n"
            "const CREATURE_NAME: &str = \"x\";\n"
        )
        self.assertEqual(self.hits({"crates/a/tests/t.rs": ok}), [])

    def test_ignores_src(self):
        self.assertEqual(self.hits({"crates/a/src/lib.rs": "const CREATURE: u16 = 8;\n"}), [])

    def test_the_repo_is_clean(self):
        self.assertEqual(typebits.main([]), 0)


if __name__ == "__main__":
    unittest.main()
