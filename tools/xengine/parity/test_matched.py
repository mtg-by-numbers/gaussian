"""Tests of matched.py: the two-level match rule, the per-engine run hash, and the Callgrind and DHAT readers.

    python3 -m unittest tools/xengine/parity/test_matched.py
"""
import importlib.util
import json
import os
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
spec = importlib.util.spec_from_file_location("matched", os.path.join(HERE, "matched.py"))
matched = importlib.util.module_from_spec(spec)
spec.loader.exec_module(matched)

HEAD = "# engine={} commit=t policy=canon-fixed view=masked start=" + "0" * 63 + "1 seats=2\n"
D = "D\t{g}\t{k}\t0\t1\t0000000000000000\t2\t00000000000000aa\t{c}\t300010000000000{c}\n"


def game(g, choices, winner=0, native=3, sync=False, x=False):
    out = ""
    for k, c in enumerate(choices):
        if sync:
            out += f"S\t{g}\t{k}\t00000000000000{k:02x}\n"
        out += D.format(g=g, k=k, c=c)
        if x and k == 0:
            out += f"X\t{g}\t{k}\tunencodable\ttarget with no ref\n"
    return out + f"E\t{g}\t{winner}\t5\t{len(choices)}\t{native}\t0\n"


# The leader writes S lines and its own native count; the follower writes neither.
LEAD = HEAD.format("gaussian") + game(0, [0, 1], sync=True) + game(1, [0, 0], sync=True) \
    + game(2, [1, 0], sync=True) + game(3, [0, 1], sync=True) + "M\t3\t0\t0\t0\t1\t-\t-\t-\n"
FOLL = HEAD.format("third-party") + game(0, [0, 1], native=9) + game(1, [0, 1], native=9) \
    + game(2, [1, 0], winner=1) + game(3, [0, 1], x=True)


class MatchTest(unittest.TestCase):
    def test_side_records_and_native_counts_do_not_count(self):
        doc = matched.match({"gaussian": LEAD, "third-party": FOLL}, minimum=1)
        self.assertEqual(doc["matched"], [0])
        self.assertEqual(doc["games"], 4)
        self.assertTrue(doc["speed_row"])
        self.assertEqual(doc["canonical_decisions"], 2)
        self.assertEqual(doc["census"], {"policy:chosen": 1, "terminal:winner": 1})
        self.assertEqual(doc["excluded"], {"unencodable": 1})

    def test_under_the_minimum_no_speed_row(self):
        doc = matched.match({"gaussian": LEAD, "third-party": FOLL})
        self.assertFalse(doc["speed_row"])
        self.assertEqual(doc["min"], 20)

    def test_strip_keeps_header_d_e_x(self):
        tags = [l[0] for l in matched.strip(LEAD + FOLL).splitlines()]
        self.assertEqual(set(tags), {"#", "D", "E", "X"})


class HashTest(unittest.TestCase):
    def test_hash_folds_own_lines_in_play_order(self):
        roll = matched.rolling(LEAD)
        h = matched.FNV_OFFSET
        for line in [l for l in LEAD.splitlines() if l[:2] in ("D\t", "S\t", "E\t") and l.split("\t")[1] == "2"]:
            h = matched.fnv(matched.fnv(h, line.encode()), b"\n")
        self.assertEqual(roll[2], (h, 2))
        one = matched.fnv(matched.FNV_OFFSET, h.to_bytes(8, "little"))
        self.assertEqual(matched.trace_hash(LEAD, [2]), f"{one:016x}")
        self.assertEqual(matched.trace_hash(LEAD, [2], 3), matched.trace_hash(LEAD, [2, 2, 2]))
        self.assertNotEqual(matched.trace_hash(LEAD, [0, 2]), matched.trace_hash(LEAD, [2, 0]))
        with self.assertRaises(ValueError):
            matched.trace_hash(LEAD, [7])

    def test_hash_matches_the_fnv_reference(self):
        # FNV-1a 64 of "a" is af63dc4c8601ec8c.
        self.assertEqual(matched.fnv(matched.FNV_OFFSET, b"a"), 0xAF63DC4C8601EC8C)


class ReaderTest(unittest.TestCase):
    def test_callgrind_totals_first(self):
        self.assertEqual(matched.callgrind_total("events: Ir\nsummary: 900\nfl=x\ntotals: 700\n"), 700)
        self.assertEqual(matched.callgrind_total("summary: 900\n"), 900)
        with self.assertRaises(ValueError):
            matched.callgrind_total("events: Ir\n")

    def test_dhat_frame_split(self):
        doc = {"ftbl": ["[root]", "0x1: main", "0x2: xengine::xe_ops::xe_engine_step (x.rs:9)", "0x3: alloc"],
               "pps": [{"tb": 100, "tbk": 2, "fs": [3, 2, 1]}, {"tb": 40, "tbk": 1, "fs": [3, 1]}]}
        out = matched.dhat_split(doc, "xe_engine_step")
        self.assertEqual(out["total"], {"blocks": 3, "bytes": 140})
        self.assertEqual(out["frame"], {"blocks": 2, "bytes": 100})
        json.dumps(out)


if __name__ == "__main__":
    unittest.main()
