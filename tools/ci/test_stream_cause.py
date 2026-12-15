"""tools/ci/stream_cause.py: the cause line comes from the patch's changed drives."""
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import stream_cause as sc  # noqa: E402

PATCH = """--- a/crates/gx-bench/tests/stream_hash.pins
+++ b/crates/gx-bench/tests/stream_hash.pins
@@ -1,3 +1,3 @@
 search4\t200\t5
-walk4\t35023\t11
-walk8\t27609\t22
+walk4\t35100\t12
+walk8\t27609\t23
"""


class Cause(unittest.TestCase):
    def test_changed_drives_only(self):
        self.assertEqual(sc.rows(PATCH), {"walk4": ((35023, 11), (35100, 12)), "walk8": ((27609, 22), (27609, 23))})

    def test_the_line_names_each_move(self):
        text = sc.cause(PATCH, "")
        self.assertIn("walk4 (rows 35023 -> 35100, hash 11 -> 12)", text)
        self.assertIn("walk8 (same rows, hash 22 -> 23)", text)
        self.assertNotIn("search4", text)

    def test_no_move_no_line(self):
        self.assertEqual(sc.cause("", ""), "")

    def test_a_drive_added(self):
        self.assertEqual(sc.moved("x", None, (1, 2)), "x added")


class Pinned(unittest.TestCase):
    def test_the_stream_pins_are_a_derived_pin(self):
        import pins
        p = "crates/gx-bench/tests/stream_hash.pins"
        self.assertEqual(pins.problems(["crates/gx-core/src/lib.rs", p]), [p])
        self.assertEqual(pins.problems([p]), [])
        self.assertFalse(pins.census_moved([p]))


if __name__ == "__main__":
    unittest.main()
