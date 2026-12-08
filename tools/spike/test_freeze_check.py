"""Tests for tools/spike/freeze_check.py (record field layout freeze, D12, #123).

  python3 -m unittest tools/spike/test_freeze_check.py
"""
import io
import os
import shutil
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

EVENTS_BASE = """\
[row]
size = 16
kind_bits = 8
mask_bits = 128
max_used = 112
reserved_from = 96

[[free]]
start = 104
end = 127
reserved = true
note = "deferred slack"

[[kind]]
ordinal = 0
name = "ZoneMove"
group = "zone"

[[kind]]
ordinal = 1
name = "Draw"
group = "zone"

[[kind]]
ordinal = 2
name = "Shuffle"
group = "zone"

[[kind]]
ordinal = 96
name = "StickerPut"
group = "deferred"
deferred = "Stickers"
"""

FACETS_BASE = """\
max = 64

[[facet]]
bit = 0
name = "ZONE"
reserved = false

[[facet]]
bit = 1
name = "INCARNATION"
reserved = false

[[facet]]
bit = 41
name = "OWNER"
reserved = true

[[facet]]
bit = 42
name = "STICKERS"
reserved = true
"""

CHARS_FIELDS_BASE = """\
max = 16

[[field]]
bit = 0
name = "CHARS_COPY"

[[field]]
bit = 1
name = "CHARS_NAME"
"""

SIGNATURE_BASE = """\
[record]
name = "02-signature"
title = "Signature: test"
size = 16
fields = [
  { name = "head", bytes = 10, type = "u80", kind = "chars" },
  { name = "keywords", bytes = 6, type = "48 bits", kind = "chars" },
]

[[keyword]]
name = "flying"
bit = 0

[[keyword]]
name = "reach"
bit = 1
"""


def spike_dir():
    d = os.path.join(ROOT, ".spike")
    os.makedirs(d, exist_ok=True)
    return d


class FreezeCheck(unittest.TestCase):
    def make_tree(self, records=None, specs=None):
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
        # The check fails on a missing spec file, so every tree has all four unless a test removes one.
        specs = {"events.toml": EVENTS_BASE, "facets.toml": FACETS_BASE,
                 "chars_fields.toml": CHARS_FIELDS_BASE, **(specs or {})}
        for name, body in specs.items():
            with open(os.path.join(root, "docs/hld/spec", name), "w") as fh:
                fh.write(body)
        sig = os.path.join(root, "docs/hld/layouts/02-signature.toml")
        if not os.path.exists(sig):
            with open(sig, "w") as fh:
                fh.write(SIGNATURE_BASE)
        return root

    def write_toml(self, root, name, body):
        with open(os.path.join(root, "docs/hld/layouts", name), "w") as fh:
            fh.write(body)

    def write_spec(self, root, name, body):
        with open(os.path.join(root, "docs/hld/spec", name), "w") as fh:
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

    def test_changed_kind_fails_and_write_keeps_the_locked_kind(self):
        root = self.make_tree()
        fc.write(root)
        before = self.read_lock(root)
        # Same name, offset and width; only the kind changes.
        rekinded = REC_B.replace('kind = "counters"', 'kind = "reserve"')
        self.write_toml(root, "02-beta.toml", rekinded)
        probs = fc.problems(root)
        self.assertEqual(
            probs,
            [f"{fc.LOCK_PATH}:{before.splitlines().index('F 02-beta val off=16 bits=16 kind=counters') + 1}: "
             "field 02-beta.val kind changed: locked kind=counters, now kind=reserve"],
        )
        # Repurposing a locked reserve without renaming it fails too.
        self.write_toml(root, "02-beta.toml", REC_B)
        repurposed = REC_A.replace(
            '{ name = "reserve", bytes = 3, kind = "reserve" }',
            '{ name = "reserve", bytes = 3, type = "u24", kind = "status" }',
        )
        self.write_toml(root, "01-alpha.toml", repurposed)
        joined = "\n".join(fc.problems(root))
        self.assertIn("field 01-alpha.reserve kind changed: locked kind=reserve, now kind=status", joined)
        # --write refuses and never rewrites the locked kind.
        with self.assertRaises(ValueError):
            fc.write(root)
        self.assertEqual(self.read_lock(root), before)

    def test_middle_carve_with_a_repeated_reserve_name_round_trips(self):
        rec = """\
[record]
name = "03-mid"
title = "Mid: a four-byte reserve"
size = 8
fields = [
  { name = "id", bytes = 4, type = "u32", kind = "identity" },
  { name = "reserve", bytes = 4, kind = "reserve" },
]
"""
        root = self.make_tree({"03-mid.toml": rec})
        fc.write(root)
        self.assertIn("F 03-mid reserve off=32 bits=32 kind=reserve", self.read_lock(root))
        carved = rec.replace(
            '  { name = "reserve", bytes = 4, kind = "reserve" },\n',
            '  { name = "reserve", bits = 8, kind = "reserve" },\n'
            '  { name = "mid", bits = 16, type = "u16", kind = "status" },\n'
            '  { name = "reserve", bits = 8, kind = "reserve" },\n',
        )
        self.write_toml(root, "03-mid.toml", carved)
        self.assertEqual(fc.problems(root), [])
        fc.write(root)
        lock = self.read_lock(root)
        self.assertIn("F 03-mid reserve off=32 bits=8 kind=reserve", lock)
        self.assertIn("F 03-mid mid off=40 bits=16 kind=status", lock)
        self.assertIn("F 03-mid reserve off=56 bits=8 kind=reserve", lock)
        self.assertNotIn("F 03-mid reserve off=32 bits=32 kind=reserve", lock)
        self.assertEqual(fc.problems(root), [])
        # A second --write leaves its own lock unchanged.
        fc.write(root)
        self.assertEqual(self.read_lock(root), lock)
        # Carving the leading reserve again passes; moving the trailing one fails.
        again = carved.replace(
            '  { name = "reserve", bits = 8, kind = "reserve" },\n  { name = "mid"',
            '  { name = "low", bits = 8, type = "u8", kind = "status" },\n  { name = "mid"',
        )
        self.write_toml(root, "03-mid.toml", again)
        self.assertEqual(fc.problems(root), [])
        swapped = carved.replace(
            '  { name = "mid", bits = 16, type = "u16", kind = "status" },\n'
            '  { name = "reserve", bits = 8, kind = "reserve" },\n',
            '  { name = "reserve", bits = 8, kind = "reserve" },\n'
            '  { name = "mid", bits = 16, type = "u16", kind = "status" },\n',
        )
        self.write_toml(root, "03-mid.toml", swapped)
        self.assertIn("03-mid.mid", "\n".join(fc.problems(root)))

    def test_carve_two_same_named_reserves_in_one_edit(self):
        rec = """\
[record]
name = "03-mid"
title = "Mid: two same-named reserves"
size = 8
fields = [
  { name = "id", bytes = 4, type = "u32", kind = "identity" },
  { name = "reserve", bits = 8, kind = "reserve" },
  { name = "mid", bits = 16, type = "u16", kind = "status" },
  { name = "reserve", bits = 8, kind = "reserve" },
]
"""
        root = self.make_tree({"03-mid.toml": rec})
        fc.write(root)
        lock = self.read_lock(root)
        self.assertIn("F 03-mid reserve off=32 bits=8 kind=reserve", lock)
        self.assertIn("F 03-mid mid off=40 bits=16 kind=status", lock)
        self.assertIn("F 03-mid reserve off=56 bits=8 kind=reserve", lock)

        # One edit carves BOTH locked reserves: each pair of new fields stays
        # inside one locked reserve span of the same name.
        carved = rec.replace(
            '  { name = "reserve", bits = 8, kind = "reserve" },\n'
            '  { name = "mid", bits = 16, type = "u16", kind = "status" },\n'
            '  { name = "reserve", bits = 8, kind = "reserve" },\n',
            '  { name = "low", bits = 4, type = "u4", kind = "status" },\n'
            '  { name = "reserve", bits = 4, kind = "reserve" },\n'
            '  { name = "mid", bits = 16, type = "u16", kind = "status" },\n'
            '  { name = "hi", bits = 4, type = "u4", kind = "status" },\n'
            '  { name = "reserve", bits = 4, kind = "reserve" },\n',
        )
        self.write_toml(root, "03-mid.toml", carved)
        self.assertEqual(fc.problems(root), [])
        fc.write(root)
        lock = self.read_lock(root)
        self.assertIn("F 03-mid low off=32 bits=4 kind=status", lock)
        self.assertIn("F 03-mid reserve off=36 bits=4 kind=reserve", lock)
        self.assertIn("F 03-mid hi off=56 bits=4 kind=status", lock)
        self.assertIn("F 03-mid reserve off=60 bits=4 kind=reserve", lock)
        self.assertNotIn("F 03-mid reserve off=32 bits=8 kind=reserve", lock)
        self.assertEqual(fc.problems(root), [])

        # A same-named reserve that lands outside every locked reserve span of
        # that name is still a move, not a carve: park it inside `mid`'s bits.
        moved = rec.replace(
            '  { name = "mid", bits = 16, type = "u16", kind = "status" },\n',
            '  { name = "reserve", bits = 4, kind = "reserve" },\n'
            '  { name = "mid", bits = 16, type = "u16", kind = "status" },\n',
        )
        self.write_toml(root, "03-mid.toml", moved)
        joined = "\n".join(fc.problems(root))
        self.assertIn("03-mid", joined)
        out = io.StringIO()
        with redirect_stdout(out):
            rc = fc.main(["--root", root, "--write"])
        self.assertEqual(rc, 1)

    def test_renumbered_event_kind_fails_and_names_it(self):
        root = self.make_tree(specs={"events.toml": EVENTS_BASE})
        fc.write(root)
        lock = self.read_lock(root)
        self.assertIn("E event_kind Draw 1", lock)
        renumbered = EVENTS_BASE.replace(
            'ordinal = 1\nname = "Draw"',
            'ordinal = 5\nname = "Draw"',
        )
        self.write_spec(root, "events.toml", renumbered)
        probs = fc.problems(root)
        self.assertTrue(probs)
        joined = "\n".join(probs)
        self.assertIn("event_kind", joined)
        self.assertIn("Draw", joined)
        self.assertIn("1", joined)
        self.assertIn("5", joined)
        # --write and --write --carve both refuse to rewrite an existing E line.
        before = self.read_lock(root)
        with self.assertRaises(ValueError):
            fc.write(root)
        with self.assertRaises(ValueError):
            fc.write(root, carve=True)
        self.assertEqual(self.read_lock(root), before)

    def test_appended_event_kind_passes_and_write_appends(self):
        root = self.make_tree(specs={"events.toml": EVENTS_BASE})
        fc.write(root)
        before = self.read_lock(root)
        appended = EVENTS_BASE + '\n[[kind]]\nordinal = 3\nname = "LibraryOrder"\ngroup = "zone"\n'
        self.write_spec(root, "events.toml", appended)
        self.assertEqual(fc.problems(root), [])
        fc.write(root)
        after = self.read_lock(root)
        self.assertTrue(after.startswith(before))
        self.assertIn("E event_kind LibraryOrder 3", after)
        self.assertEqual(fc.problems(root), [])

    def test_removed_event_kind_fails(self):
        root = self.make_tree(specs={"events.toml": EVENTS_BASE})
        fc.write(root)
        removed = EVENTS_BASE.replace(
            '\n[[kind]]\nordinal = 2\nname = "Shuffle"\ngroup = "zone"\n',
            "\n",
        )
        self.write_spec(root, "events.toml", removed)
        probs = fc.problems(root)
        self.assertTrue(probs)
        joined = "\n".join(probs)
        self.assertIn("event_kind", joined)
        self.assertIn("Shuffle", joined)
        self.assertIn("2", joined)

    def test_used_ordinal_in_reserved_range_fails_and_carve_frees_it(self):
        root = self.make_tree(specs={"events.toml": EVENTS_BASE})
        fc.write(root)
        lock = self.read_lock(root)
        self.assertIn("X event_kind 96-127 reserved", lock)
        # Claiming ordinal 104 inside the locked 96-127 reserved range fails.
        claimed = EVENTS_BASE + '\n[[kind]]\nordinal = 104\nname = "ClaimedKind"\ngroup = "zone"\n'
        self.write_spec(root, "events.toml", claimed)
        probs = fc.problems(root)
        self.assertTrue(probs)
        joined = "\n".join(probs)
        self.assertIn("event_kind", joined)
        self.assertIn("ClaimedKind", joined)
        self.assertIn("104", joined)
        self.assertIn("96-127", joined)
        # Plain --write refuses while the reserved range is violated.
        before = self.read_lock(root)
        out = io.StringIO()
        with redirect_stdout(out):
            rc = fc.main(["--root", root, "--write"])
        self.assertEqual(rc, 1)
        self.assertEqual(self.read_lock(root), before)
        # --write --carve rewrites only X lines (splitting 96-127 around 104) and appends the new E line.
        rc = fc.main(["--root", root, "--write", "--carve"])
        self.assertEqual(rc, 0)
        after = self.read_lock(root)
        self.assertNotIn("X event_kind 96-127 reserved", after)
        self.assertIn("X event_kind 96-103 reserved", after)
        self.assertIn("X event_kind 105-127 reserved", after)
        self.assertIn("E event_kind ClaimedKind 104", after)
        self.assertIn("E event_kind StickerPut 96", after)
        self.assertEqual(fc.problems(root), [])

    def test_facet_bit_reserved_carve_and_renumber(self):
        root = self.make_tree(specs={"facets.toml": FACETS_BASE})
        fc.write(root)
        lock = self.read_lock(root)
        self.assertIn("E facet_bit ZONE 0", lock)
        self.assertIn("E facet_bit OWNER 41", lock)
        self.assertIn("X facet_bit 41-42 reserved", lock)
        # Promoting reserved facet OWNER to live fails until carved.
        unreserved = FACETS_BASE.replace(
            'bit = 41\nname = "OWNER"\nreserved = true',
            'bit = 41\nname = "OWNER"\nreserved = false',
        )
        self.write_spec(root, "facets.toml", unreserved)
        probs = fc.problems(root)
        self.assertTrue(probs)
        joined = "\n".join(probs)
        self.assertIn("facet_bit", joined)
        self.assertIn("OWNER", joined)
        self.assertIn("41", joined)
        self.assertIn("41-42", joined)
        fc.write(root, carve=True)
        after = self.read_lock(root)
        self.assertNotIn("X facet_bit 41-42 reserved", after)
        self.assertIn("X facet_bit 42-42 reserved", after)
        self.assertIn("E facet_bit OWNER 41", after)
        self.assertEqual(fc.problems(root), [])
        # Renumbering a facet fails.
        renum = unreserved.replace('bit = 0\nname = "ZONE"', 'bit = 7\nname = "ZONE"')
        self.write_spec(root, "facets.toml", renum)
        probs = fc.problems(root)
        self.assertTrue(probs)
        joined = "\n".join(probs)
        self.assertIn("facet_bit", joined)
        self.assertIn("ZONE", joined)
        self.assertIn("0", joined)
        self.assertIn("7", joined)

    def test_chars_field_and_signature_bit_enums(self):
        root = self.make_tree(
            records={"02-signature.toml": SIGNATURE_BASE},
            specs={"chars_fields.toml": CHARS_FIELDS_BASE},
        )
        fc.write(root)
        lock = self.read_lock(root)
        self.assertIn("E chars_field CHARS_COPY 0", lock)
        self.assertIn("E signature_bit flying 80", lock)
        self.assertIn("E signature_bit reach 81", lock)
        self.assertEqual(fc.problems(root), [])
        # Renumbering a signature keyword bit fails and names it.
        swapped = SIGNATURE_BASE.replace(
            'name = "flying"\nbit = 0',
            'name = "flying"\nbit = 2',
        )
        self.write_toml(root, "02-signature.toml", swapped)
        probs = fc.problems(root)
        self.assertTrue(probs)
        joined = "\n".join(probs)
        self.assertIn("signature_bit", joined)
        self.assertIn("flying", joined)
        self.assertIn("80", joined)
        self.assertIn("82", joined)

    def assert_enum_breach(self, extra_kinds, *names):
        """Lock EVENTS_BASE, append `extra_kinds`; problems() names each of `names`, and --write refuses."""
        root = self.make_tree(specs={"events.toml": EVENTS_BASE})
        fc.write(root)
        before = self.read_lock(root)
        self.write_spec(root, "events.toml", EVENTS_BASE + extra_kinds)
        probs = fc.problems(root)
        self.assertTrue(probs)
        joined = "\n".join(probs)
        self.assertIn("event_kind", joined)
        for name in names:
            self.assertIn(name, joined)
        out = io.StringIO()
        with redirect_stdout(out):
            rc = fc.main(["--root", root, "--write"])
        self.assertEqual(rc, 1)
        self.assertEqual(self.read_lock(root), before)
        return joined

    def test_duplicate_name_beside_a_locked_entry_fails(self):
        joined = self.assert_enum_breach(
            '\n[[kind]]\nordinal = 66\nname = "Draw"\ngroup = "zone"\n', "Draw"
        )
        self.assertIn("66", joined)

    def test_two_new_entries_on_one_ordinal_fail(self):
        joined = self.assert_enum_breach(
            '\n[[kind]]\nordinal = 3\nname = "NewAlpha"\ngroup = "zone"\n'
            '\n[[kind]]\nordinal = 3\nname = "NewBeta"\ngroup = "zone"\n',
            "NewAlpha",
            "NewBeta",
        )
        self.assertIn("3", joined)

    def test_one_new_name_on_two_ordinals_fails(self):
        joined = self.assert_enum_breach(
            '\n[[kind]]\nordinal = 3\nname = "NewGamma"\ngroup = "zone"\n'
            '\n[[kind]]\nordinal = 4\nname = "NewGamma"\ngroup = "zone"\n',
            "NewGamma",
        )
        self.assertIn("3", joined)
        self.assertIn("4", joined)

    def test_negative_ordinal_fails(self):
        joined = self.assert_enum_breach(
            '\n[[kind]]\nordinal = -1\nname = "NewDelta"\ngroup = "zone"\n', "NewDelta"
        )
        self.assertIn("-1", joined)

    def test_fresh_write_rejects_bad_enums(self):
        # A tree with no lock at all still refuses to freeze a corrupt enum:
        # --write must run the enum checks before it creates layouts.lock.
        bad = {
            "negative ordinal": '\n[[kind]]\nordinal = -1\nname = "NewDelta"\ngroup = "zone"\n',
            "duplicate name": '\n[[kind]]\nordinal = 66\nname = "Draw"\ngroup = "zone"\n',
            "duplicate ordinal": '\n[[kind]]\nordinal = 1\nname = "NewEpsilon"\ngroup = "zone"\n',
        }
        want = {
            "negative ordinal": "NewDelta",
            "duplicate name": "Draw",
            "duplicate ordinal": "NewEpsilon",
        }
        for label, extra in bad.items():
            with self.subTest(label):
                root = self.make_tree(specs={"events.toml": EVENTS_BASE + extra})
                self.assertFalse(os.path.exists(os.path.join(root, fc.LOCK_PATH)))
                with self.assertRaises(ValueError) as raised:
                    fc.write(root)
                self.assertIn(want[label], str(raised.exception))
                self.assertFalse(
                    os.path.exists(os.path.join(root, fc.LOCK_PATH)),
                    f"{label}: write created a corrupt layouts.lock",
                )
                # And the command line reports it instead of writing.
                out = io.StringIO()
                with redirect_stdout(out):
                    rc = fc.main(["--root", root, "--write"])
                self.assertEqual(rc, 1)
                self.assertFalse(os.path.exists(os.path.join(root, fc.LOCK_PATH)))

    def test_write_is_idempotent_on_the_committed_lock(self):
        tmp = tempfile.TemporaryDirectory(dir=spike_dir())
        self.addCleanup(tmp.cleanup)
        root = tmp.name
        shutil.copytree(os.path.join(ROOT, fc.LAYOUTS_DIR), os.path.join(root, fc.LAYOUTS_DIR))
        shutil.copytree(os.path.join(ROOT, fc.SPEC_DIR), os.path.join(root, fc.SPEC_DIR))
        committed = self.read_lock(ROOT)
        self.assertEqual(fc.problems(root), [])
        fc.write(root)
        first = self.read_lock(root)
        fc.write(root)
        self.assertEqual(self.read_lock(root), first)
        self.assertEqual(first, committed)
        self.assertEqual(fc.problems(root), [])

    def test_committed_lock_passes_and_write_is_idempotent(self):
        self.assertEqual(fc.problems(ROOT), [])
        lock = self.read_lock(ROOT)
        self.assertIn("--write --carve", lock)
        self.assertIn("E event_kind ZoneMove 0", lock)
        self.assertIn("X event_kind 96-127 reserved", lock)
        self.assertIn("E facet_bit ZONE 0", lock)
        self.assertIn("X facet_bit 41-45 reserved", lock)
        self.assertIn("E chars_field CHARS_COPY 0", lock)
        self.assertIn("E signature_bit flying 80", lock)


class MissingSpec(unittest.TestCase):
    make_tree = FreezeCheck.make_tree

    def test_each_missing_spec_file_fails_and_names_it(self):
        for rel in fc.ENUM_SPEC_FILES:
            with self.subTest(rel):
                root = self.make_tree()
                fc.write(root)
                self.assertEqual(fc.problems(root), [])
                os.remove(os.path.join(root, rel))
                probs = fc.problems(root)
                self.assertEqual(len(probs), 1, probs)
                self.assertIn(rel, probs[0])


if __name__ == "__main__":
    unittest.main()
