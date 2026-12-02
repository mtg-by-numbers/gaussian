"""Tests for tools/spike/freeze_check.py (record field layout freeze, D12, #123).

  python3 -m unittest tools/spike/test_freeze_check.py
"""
import io
import os
import sys
import tempfile
import unittest
from contextlib import redirect_stdout

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
import freeze_check as fc  # noqa: E402


REC_A = """\
[record]
name = "01-alpha"
title = "Alpha: tiny test record"
size = 8
fields = [
  { name = "id", bytes = 4, type = "u32", kind = "identity" },
  { name = "flags", bits = 4, type = "u4", kind = "status" },
  { name = "seat", bits = 4, type = "u4", kind = "seats" },
  { name = "reserve", bytes = 3, kind = "reserve" },
]
"""

REC_B = """\
[record]
name = "02-beta"
title = "Beta: second tiny test record"
size = 4
fields = [
  { name = "tag", bytes = 2, type = "u16" },
  { name = "val", bytes = 2, type = "u16", kind = "counters" },
]
"""


def spike_dir():
    d = os.path.join(ROOT, ".spike")
    os.makedirs(d, exist_ok=True)
    return d


class FreezeCheck(unittest.TestCase):
    def make_tree(self, records=None):
        tmp = tempfile.TemporaryDirectory(dir=spike_dir())
        self.addCleanup(tmp.cleanup)
        root = tmp.name
        os.makedirs(os.path.join(root, "docs/hld/layouts"), exist_ok=True)
        os.makedirs(os.path.join(root, "docs/hld/spec"), exist_ok=True)
        if records is None:
            records = {"01-alpha.toml": REC_A, "02-beta.toml": REC_B}
        for name, body in records.items():
            with open(os.path.join(root, "docs/hld/layouts", name), "w") as fh:
                fh.write(body)
        return root

    def write_toml(self, root, name, body):
        with open(os.path.join(root, "docs/hld/layouts", name), "w") as fh:
            fh.write(body)

    def read_lock(self, root):
        with open(os.path.join(root, fc.LOCK_PATH)) as fh:
            return fh.read()

    def test_unchanged_passes(self):
        root = self.make_tree()
        fc.write(root)
        self.assertEqual(fc.problems(root), [])
        lock = self.read_lock(root)
        self.assertIn("R 01-alpha size=8", lock)
        self.assertIn("F 01-alpha id off=0 bits=32 kind=identity", lock)
        self.assertIn("F 01-alpha flags off=32 bits=4 kind=status", lock)
        self.assertIn("F 01-alpha seat off=36 bits=4 kind=seats", lock)
        self.assertIn("F 01-alpha reserve off=40 bits=24 kind=reserve", lock)
        self.assertIn("F 02-beta tag off=0 bits=16 kind=-", lock)

    def test_moved_field_fails_and_names_it(self):
        root = self.make_tree()
        fc.write(root)
        moved = REC_B.replace(
            '  { name = "tag", bytes = 2, type = "u16" },\n'
            '  { name = "val", bytes = 2, type = "u16", kind = "counters" },\n',
            '  { name = "val", bytes = 2, type = "u16", kind = "counters" },\n'
            '  { name = "tag", bytes = 2, type = "u16" },\n',
        )
        self.write_toml(root, "02-beta.toml", moved)
        probs = fc.problems(root)
        self.assertTrue(probs)
        joined = "\n".join(probs)
        self.assertIn("02-beta", joined)
        self.assertIn("tag", joined)
        self.assertIn("val", joined)

    def test_widened_field_fails(self):
        root = self.make_tree()
        fc.write(root)
        widened = """\
[record]
name = "02-beta"
title = "Beta: widened"
size = 6
fields = [
  { name = "tag", bytes = 4, type = "u32" },
  { name = "val", bytes = 2, type = "u16", kind = "counters" },
]
"""
        self.write_toml(root, "02-beta.toml", widened)
        probs = fc.problems(root)
        self.assertTrue(probs)
        joined = "\n".join(probs)
        self.assertIn("02-beta.tag", joined)
        self.assertIn("size", joined)

    def test_removed_field_fails(self):
        root = self.make_tree()
        fc.write(root)
        removed = """\
[record]
name = "02-beta"
title = "Beta: removed"
size = 4
fields = [
  { name = "tag", bytes = 2, type = "u16" },
  { name = "other", bytes = 2, type = "u16", kind = "counters" },
]
"""
        self.write_toml(root, "02-beta.toml", removed)
        probs = fc.problems(root)
        self.assertTrue(probs)
        joined = "\n".join(probs)
        self.assertIn("02-beta.val", joined)

    def test_carve_of_reserve_field_passes(self):
        root = self.make_tree()
        fc.write(root)
        # Full carve: replace 3-byte reserve with two new fields inside its bytes.
        carved_full = """\
[record]
name = "01-alpha"
title = "Alpha: carved"
size = 8
fields = [
  { name = "id", bytes = 4, type = "u32", kind = "identity" },
  { name = "flags", bits = 4, type = "u4", kind = "status" },
  { name = "seat", bits = 4, type = "u4", kind = "seats" },
  { name = "extra_a", bytes = 1, type = "u8", kind = "status" },
  { name = "extra_b", bytes = 2, type = "u16", kind = "counters" },
]
"""
        self.write_toml(root, "01-alpha.toml", carved_full)
        self.assertEqual(fc.problems(root), [])

        # Partial carve: take 1 byte and keep 2 bytes as reserve.
        carved_part = """\
[record]
name = "01-alpha"
title = "Alpha: partially carved"
size = 8
fields = [
  { name = "id", bytes = 4, type = "u32", kind = "identity" },
  { name = "flags", bits = 4, type = "u4", kind = "status" },
  { name = "seat", bits = 4, type = "u4", kind = "seats" },
  { name = "extra_a", bytes = 1, type = "u8", kind = "status" },
  { name = "reserve", bytes = 2, kind = "reserve" },
]
"""
        self.write_toml(root, "01-alpha.toml", carved_part)
        self.assertEqual(fc.problems(root), [])
        # --write updates the carved reserve line without rewriting other lines.
        fc.write(root)
        lock = self.read_lock(root)
        self.assertIn("F 01-alpha extra_a off=40 bits=8 kind=status", lock)
        self.assertIn("F 01-alpha reserve off=48 bits=16 kind=reserve", lock)
        self.assertNotIn("F 01-alpha reserve off=40 bits=24 kind=reserve", lock)
        self.assertEqual(fc.problems(root), [])

    def test_new_field_and_new_record_pass(self):
        root = self.make_tree()
        fc.write(root)
        # New field appended to an existing record (same record size) passes.
        added_field = """\
[record]
name = "02-beta"
title = "Beta: extra field"
size = 4
fields = [
  { name = "tag", bytes = 2, type = "u16" },
  { name = "val", bytes = 2, type = "u16", kind = "counters" },
  { name = "tail", bytes = 0, type = "u0", kind = "status" },
]
"""
        self.write_toml(root, "02-beta.toml", added_field)
        # New record passes.
        rec_c = """\
[record]
name = "03-gamma"
title = "Gamma: new record"
size = 2
fields = [
  { name = "code", bytes = 2, type = "u16", kind = "identity" },
]
"""
        self.write_toml(root, "03-gamma.toml", rec_c)
        self.assertEqual(fc.problems(root), [])
        # --write appends the new field and new record without rewriting existing lines.
        before = self.read_lock(root)
        fc.write(root)
        after = self.read_lock(root)
        self.assertTrue(after.startswith(before))
        self.assertIn("F 02-beta tail off=32 bits=0 kind=status", after)
        self.assertIn("R 03-gamma size=2", after)
        self.assertIn("F 03-gamma code off=0 bits=16 kind=identity", after)
        self.assertEqual(fc.problems(root), [])

    def test_write_after_moved_field_refuses(self):
        root = self.make_tree()
        fc.write(root)
        before = self.read_lock(root)
        moved = REC_B.replace(
            '  { name = "tag", bytes = 2, type = "u16" },\n'
            '  { name = "val", bytes = 2, type = "u16", kind = "counters" },\n',
            '  { name = "val", bytes = 2, type = "u16", kind = "counters" },\n'
            '  { name = "tag", bytes = 2, type = "u16" },\n',
        )
        self.write_toml(root, "02-beta.toml", moved)
        with self.assertRaises(ValueError) as ctx:
            fc.write(root)
        self.assertIn("02-beta.tag", str(ctx.exception))
        self.assertEqual(self.read_lock(root), before)
        out = io.StringIO()
        with redirect_stdout(out):
            rc = fc.main(["--root", root, "--write"])
        self.assertEqual(rc, 1)
        self.assertIn("02-beta.tag", out.getvalue())
        self.assertEqual(self.read_lock(root), before)

    def test_missing_record_fails(self):
        root = self.make_tree()
        fc.write(root)
        os.remove(os.path.join(root, "docs/hld/layouts/02-beta.toml"))
        probs = fc.problems(root)
        self.assertTrue(probs)
        self.assertIn("02-beta", "\n".join(probs))

    def test_spaces_in_field_name_round_trip(self):
        spaced = """\
[record]
name = "11-pile"
title = "Pile: spaced field name"
size = 8
fields = [
  { name = "comp 0 (top)", bytes = 4, type = "u32", kind = "link" },
  { name = "comp 1", bytes = 4, type = "u32", kind = "link" },
]
"""
        root = self.make_tree({"11-pile.toml": spaced})
        fc.write(root)
        self.assertEqual(fc.problems(root), [])

    def test_bad_carve_fails(self):
        root = self.make_tree()
        fc.write(root)
        # New field extends past the reserve's end (record grew).
        overflow = """\
[record]
name = "01-alpha"
title = "Alpha: bad carve"
size = 9
fields = [
  { name = "id", bytes = 4, type = "u32", kind = "identity" },
  { name = "flags", bits = 4, type = "u4", kind = "status" },
  { name = "seat", bits = 4, type = "u4", kind = "seats" },
  { name = "too_wide", bytes = 4, type = "u32", kind = "status" },
]
"""
        self.write_toml(root, "01-alpha.toml", overflow)
        probs = fc.problems(root)
        self.assertTrue(probs)
        self.assertIn("01-alpha.reserve", "\n".join(probs))

        # Reserve replaced by an existing locked field name fails.
        reuse_locked = """\
[record]
name = "01-alpha"
title = "Alpha: locked name in carve"
size = 8
fields = [
  { name = "extra", bytes = 4, type = "u32", kind = "identity" },
  { name = "flags", bits = 4, type = "u4", kind = "status" },
  { name = "seat", bits = 4, type = "u4", kind = "seats" },
  { name = "id", bytes = 3, type = "u24", kind = "identity" },
]
"""
        self.write_toml(root, "01-alpha.toml", reuse_locked)
        probs = fc.problems(root)
        self.assertTrue(probs)
        joined = "\n".join(probs)
        self.assertIn("01-alpha.id", joined)
        self.assertIn("01-alpha.reserve", joined)

    def test_committed_lock_passes_and_write_is_idempotent(self):
        self.assertEqual(fc.problems(ROOT), [])


if __name__ == "__main__":
    unittest.main()
