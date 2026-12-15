"""#5174: class `chars`, a permanent's layer results differing where D and S agree."""
import os
import struct
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
if HERE not in sys.path:
    sys.path.insert(0, HERE)
import chars_diff  # noqa: E402
import parity  # noqa: E402

HEAD = "# engine=%s commit=c policy=canon-fixed start=%s seats=2 trace=2\n"
D = "D\t0\t%d\t0\t1\t0000000000000000\t0\t0000000000000001\t0\t0000000000000007\n"
FNV = (0xcbf29ce484222325, 0x100000001b3)


def fnv(b):
    h = FNV[0]
    for x in b:
        h = ((h ^ x) * FNV[1]) & (2**64 - 1)
    return h


def chars(*perms):
    """The `F` bytes of (ref, power, toughness, types, colours) rows."""
    return struct.pack("<H", len(perms)) + b"".join(struct.pack("<HhhBB", *p) for p in perms)


def trace(engine, per_k, s_hash=1):
    """A game with one S at each k in per_k, whose F bytes are the value; `s_hash` the S hash of all."""
    text = HEAD % (engine, "0" * 64)
    for k, f in per_k.items():
        text += D % k + f"S\t0\t{k}\t{s_hash:016x}\n"
        if f is not None:
            text += f"C\t0\t{k}\t{fnv(f):016x}\nF\t0\t{k}\t{f.hex()}\n"
    return parity.parse_trace(engine + ".tsv", text + "E\t0\t0\t3\t3\t3\t0\n")["games"][0]


class Chars(unittest.TestCase):
    BASE = chars((16384, 2, 2, 0x02, 0x01), (16385, 3, 3, 0x02, 0x04))

    def test_golden_shared_with_rust(self):
        """The bytes and hash `trace/chars.rs` asserts in its own test."""
        f = chars((3, 2, -1, 0x02, 0x04), (0x0102, 0, 0, 0x01, 0))
        self.assertEqual(f.hex(), "020003000200ffff02040201000000000100")
        self.assertEqual(f"{fnv(f):016x}", "5b75765a5c1204e2")

    def test_toughness_alone_is_class_chars_at_that_sync_point(self):
        small = chars((16384, 2, 2, 0x02, 0x01), (16385, 3, 2, 0x02, 0x04))
        a = trace("gaussian", {1: self.BASE, 2: self.BASE})
        b = trace("gorge", {1: self.BASE, 2: small})
        res = parity.compare_game(a, b)
        self.assertEqual((res["status"], res["class"], res["k"]), ("diverged", "chars", 2))
        self.assertEqual(res["field"], "chars.toughness")
        self.assertEqual(res["detail"]["permanents"], [
            {"ref": 16385, "left": "3/3 types=0x02 colours=0x04", "right": "3/2 types=0x02 colours=0x04"}])

    def test_fields_and_set(self):
        a = self.BASE
        self.assertEqual(chars_diff.chars_fields(a, a), [])
        other = chars((16384, 3, 2, 0x06, 0x03), (16385, 3, 3, 0x02, 0x04))
        self.assertEqual(chars_diff.chars_fields(a, other),
                         ["chars.colours", "chars.power", "chars.types"])
        self.assertEqual(chars_diff.chars_fields(a, chars((16384, 2, 2, 0x02, 0x01))), ["chars.set"])

    def test_an_earlier_d_or_s_difference_wins_and_a_missing_c_is_not_one(self):
        small = chars((16384, 1, 1, 0x02, 0x01))
        a = trace("gaussian", {1: self.BASE})
        # S differs at the same k: class projection, not chars.
        res = parity.compare_game(a, trace("gorge", {1: small}, s_hash=2))
        self.assertEqual(res["class"], "projection")
        # The partner writes no C: identical, nothing to compare.
        self.assertEqual(parity.compare_game(a, trace("gorge", {1: None}))["status"], "identical")
        self.assertEqual(parity.compare_game(a, trace("gorge", {1: self.BASE}))["status"], "identical")

    def test_a_later_s_difference_does_not_hide_an_earlier_chars_one(self):
        small = chars((16384, 1, 1, 0x02, 0x01))
        a = trace("gaussian", {1: self.BASE, 2: self.BASE})
        b = trace("gorge", {1: small, 2: self.BASE})
        b["stream"][3] = b["stream"][3][:3] + ("0000000000000002",)  # S at k=2 differs
        res = parity.compare_game(a, b)
        self.assertEqual((res["class"], res["k"]), ("chars", 1))

    def test_two_engines_pair_c_by_k_with_no_s(self):
        """Partner B writes no S and `matched.strip` drops gaussian's: the n-th C of a k pairs with the other's."""
        import matched
        small = chars((16384, 2, 2, 0x02, 0x01), (16385, 2, 3, 0x02, 0x04))

        def two(engine, per_k, sync):
            # the game's start (k 0), then a C before each D, then the game's end (k 3, never compared)
            text = HEAD % (engine, "0" * 64) + f"C\t0\t0\t{fnv(chars()):016x}\nF\t0\t0\t{chars().hex()}\n"
            for k, f in per_k.items():
                text += (f"S\t0\t{k}\t{1:016x}\n" if sync else "") + f"C\t0\t{k}\t{fnv(f):016x}\n"
                text += f"F\t0\t{k}\t{f.hex()}\n" + D % k
            end = chars((16384, 9, 9, 0x02, 0x01))
            text += f"C\t0\t3\t{fnv(end):016x}\n" if sync else ""
            text += "E\t0\t0\t3\t3\t3\t0\n"
            return parity.parse_trace(engine + ".tsv", matched.strip(text))["games"][0]

        a = two("gaussian", {0: self.BASE, 1: self.BASE, 2: self.BASE}, True)
        self.assertEqual(parity.compare_game(a, two("third-party", {0: self.BASE, 1: self.BASE, 2: self.BASE},
                                                    False))["status"], "identical")
        res = parity.compare_game(a, two("third-party", {0: self.BASE, 1: small, 2: small}, False))
        self.assertEqual((res["status"], res["class"], res["k"], res["field"]), ("diverged", "chars", 1, "chars.power"))
        self.assertEqual(res["detail"]["permanents"][0]["ref"], 16385)

    def test_class_is_listed(self):
        self.assertIn("chars", parity.CLASSES)


if __name__ == "__main__":
    unittest.main()
