"""Every condition code of a static ability has a line in the payment check, or stands below (#7770).

`gx_prog::static_cond` names the codes. `of_static` in the payment check says of each what a payment
could change (CR 601.2g, 611.3a); a code without a line there falls to "anything could", and beside
a permanent with such a condition the check refuses plays that are right. Nothing told whoever added
one. This reads both files as text: the function is private to the engine's payment module.
"""
import os
import re
import unittest

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
CODES = "crates/gx-prog/src/static_cond.rs"
CHECK = "crates/gx-core/src/control/question/steady.rs"

# Codes without a line: the issue that asks for one. An entry whose code has a line by now only
# prints `stale, remove me`, so that a change to the payment check needs no edit here.
KNOWN = {"COMPOUND": 7770, "HAS_DESIGNATION": 7770}

CODE = re.compile(r"^pub const (\w+): u8 = (\d+);", re.M)
# The patterns of an arm from the start of its line to its `=>`; one under an `if` leaves the rest
# of its code open.
ARM = re.compile(r"^\s*(?:\w+ @ \()?((?:cond::\w+\s*\|\s*)*cond::\w+)\)?\s*=>", re.M)


def codes(text):
    """Name and number of each code; a flag or an alias is written another way."""
    return {name: int(n) for name, n in CODE.findall(text)}


def lines(text, every):
    """The codes that `of_static` names in a pattern of their own."""
    body = re.search(r"^fn of_static\(.*?^}", text, re.M | re.S)
    if body is None:
        raise ValueError("no `fn of_static` in the payment check: point this test at its new place")
    body = re.sub(r"//.*", "", body.group(0))
    named = {c for arm in ARM.findall(body) for c in re.findall(r"cond::(\w+)", arm)}
    if re.search(r"\bc if c < cond::DYNAMIC\s*=>", body):
        named |= {c for c, n in every.items() if n < every["SOURCE_UNTAPPED"]}
    return named


def read(path):
    with open(os.path.join(ROOT, path), encoding="utf-8") as fh:
        return fh.read()


class Reading(unittest.TestCase):
    EVERY = {"NONE": 0, "SOURCE_UNTAPPED": 4, "A": 5, "B": 6, "C": 7, "D": 8}

    def test_flags_and_aliases_are_no_codes(self):
        text = "pub const A: u8 = 5;\npub const NOT: u8 = 0x80;\npub const D: u8 = A;\nmod m {\n    pub const X: u8 = 1;\n}"
        self.assertEqual(codes(text), {"A": 5})

    def test_a_pattern_counts_and_a_guard_a_comment_or_a_body_does_not(self):
        text = (
            "fn of_static(x: u8) -> u8 {\n    match x {\n        c if c < cond::DYNAMIC => 0,\n"
            "        cond::A | cond::B => 1,\n        // cond::C => 2,\n"
            "        cond::D if theirs => 3,\n        y if y == cond::D => 3,\n        _ => if x == cond::C { 4 } else { 5 },\n    }\n}\n"
        )
        self.assertEqual(lines(text, self.EVERY), {"NONE", "A", "B"})

    def test_a_moved_function_is_said(self):
        with self.assertRaises(ValueError):
            lines("fn other() {\n}\n", self.EVERY)


class EveryCode(unittest.TestCase):
    def test_has_a_line_or_an_issue(self):
        every = codes(read(CODES))
        named = lines(read(CHECK), every)
        self.assertGreater(len(every), 20)
        self.assertLessEqual(set(KNOWN), set(every), "KNOWN names a code that is gone")
        for c in sorted(named & set(KNOWN)):
            print(f"stale, remove me: {c} has a line in {CHECK}")
        missing = sorted(set(every) - named - set(KNOWN))
        self.assertEqual(
            missing, [], f"no line in `of_static` ({CHECK}): add one, or file an issue and list it"
        )


if __name__ == "__main__":
    unittest.main()
