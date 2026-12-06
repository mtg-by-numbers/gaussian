"""Tests for tools/static/engine_headroom.py, on fake sources.

    python3 -m unittest tools/static/test_engine_headroom.py
"""
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(__file__))
import engine_headroom as h

CODE = """
#[repr(u8)]
#[derive(Clone, Copy)]
pub enum Opcode { A = 0 }
ops! {
    Ret = 0x00 "RET" Control [None None None] reads [] chars [] emits [];
    Return = 0x01 "RETURN" Control [Val None None] reads [] chars [] emits [];
}
pub const DEFERRED: [(u8, &str); 1] = [(0xC8, "ante")];
"""
TEST = "const HELD: [u8; 2] = [0xA2, 0xA8];"
EVENTS = """
[row]
reserved_from = 4
ordinary_from = 8
ordinary_to = 9
[[kind]]
ordinal = 0
[[kind]]
ordinal = 1
[[kind]]
ordinal = 8
"""


class Headroom(unittest.TestCase):
    def test_opcodes_count_rows_held_and_blocks(self):
        self.assertEqual(h.opcodes(CODE, TEST), (256 - 2 - 2 - 8, 2))

    def test_wide_opcode_space(self):
        wide = CODE.replace("#[repr(u8)]", "#[repr(u16)]")
        self.assertEqual(h.opcodes(wide, TEST)[0], 1024 - 12)

    def test_kinds_without_internal(self):
        self.assertEqual(h.kinds(EVENTS), (6 - 3, 3, None, 0))

    def test_internal_kinds_appear_with_the_row_key(self):
        ev = EVENTS.replace("ordinary_to = 9", "ordinary_to = 9\ninternal_from = 128")
        ev += "[[kind]]\nordinal = 128\n"
        self.assertEqual(h.kinds(ev), (3, 3, 127, 1))

    def test_count_bits(self):
        self.assertIsNone(h.count_bits(None))
        src = "pub const EXT_A: u16 = 1 << 0;\npub const EXT_B: u16 = 0b0;\npub const EXT_C: u16 = 0xF0;"
        self.assertEqual(h.count_bits(src), (16 - 5, 5))

    def test_missing_spaces_are_not_yet(self):
        files = {h.CODE: CODE, h.HEADROOM_TEST: TEST, h.EVENTS: EVENTS}
        now = h.spaces(files.get)
        self.assertIsNone(now["internal kinds"])
        text = h.report(now, None, 7)
        self.assertIn("internal kinds: n/a (not yet)", text)
        self.assertIn("count bits: n/a (not yet)", text)

    def test_warn_and_weeks_left(self):
        out = h.line("opcodes", (44, 100), (40, 86), 7)
        self.assertIn("44 free, 14 added in 7 days, weeks left 3.1", out)
        self.assertIn("WARN", out)
        self.assertNotIn("WARN", h.line("opcodes", (108, 100), (108, 100), 7))
        self.assertIn("no growth", h.line("opcodes", (108, 100), (108, 100), 7))

    def test_report_never_fails(self):
        self.assertEqual(h.main(["--report"]), 0)


if __name__ == "__main__":
    unittest.main()
