"""Tests for tools/static/struct_literals.py (#3291)."""
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ratchet  # noqa: E402
import struct_literals  # noqa: E402


def found(src):
    return [line for line, _ in struct_literals.literals(ratchet.strip(src))]


class StructLiterals(unittest.TestCase):
    def test_full_literal_fails(self):
        self.assertEqual(found("fn f() {\n let b = Body { targets: t, effects: e, divided: None };\n}"), [2])

    def test_multiline_full_literal_fails(self):
        self.assertEqual(found("let b = Spell(Body {\n targets: vec![],\n effects: vec![],\n divided: None,\n});"), [1])

    def test_update_base_passes(self):
        self.assertEqual(found("let b = Body {\n effects: vec![],\n ..Default::default()\n};"), [])
        self.assertEqual(found("let b = Body { effects, ..old };"), [])

    def test_not_literals(self):
        for src in (
            "pub struct Body { pub a: u8 }",
            "impl Body { fn f() {} }",
            "impl Trait for Body { }",
            "fn f() -> Body { make() }",
            "let Body { targets, effects, divided } = b;",
            "if let Some(Body { targets, .. }) = x {}",
            "match b { Body { targets, effects, divided } => 1 }",
            "match b { Body { targets, effects, divided } | Other => 1 }",
            "let s = \"Body { a }\"; // Body { a }",
        ):
            self.assertEqual(found(src), [], src)

    def test_other_names_pass(self):
        self.assertEqual(found("let b = ModalBody { a: 1 }; let c = Bodyguard { a: 1 };"), [])


if __name__ == "__main__":
    unittest.main()
