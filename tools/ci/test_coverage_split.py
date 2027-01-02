"""tools/ci/coverage_split.py: the legs run every input file once, and a join without a leg fails."""
import json
import pathlib
import sys
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools" / "ci"))
import coverage_split  # noqa: E402


class Legs(unittest.TestCase):
    def test_a_join_needs_every_leg(self):
        with tempfile.TemporaryDirectory() as d:
            for leg, status in (("1", {"scenarios": "ok"}), ("2", {"scenarios": "ok"}), ("games", {"games": "ok"})):
                pathlib.Path(d, "leg-%s.json" % leg).write_text(json.dumps(status))
            self.assertEqual(coverage_split.legs_present(d, 2), {"scenarios": "ok", "games": "ok"})
            with self.assertRaisesRegex(RuntimeError, "leg 3 is missing"):
                coverage_split.legs_present(d, 3)
            pathlib.Path(d, "leg-games.json").unlink()
            with self.assertRaisesRegex(RuntimeError, "leg games is missing"):
                coverage_split.legs_present(d, 2)

    def test_a_file_that_does_not_pass_fails_its_leg(self):
        with tempfile.TemporaryDirectory() as d:
            prints = pathlib.Path(d, "driver")
            prints.write_text('#!/bin/sh\nfor f in "$@"; do case $f in bad*) r=fail;; *) r=pass;; esac; '
                              'printf "%s\\t%s\\n" "$f" $r; done\n')
            prints.chmod(0o755)
            coverage_split.run_files("s", {"args": []}, prints, ["a", "b", "c"], pathlib.Path(d))
            with self.assertRaisesRegex(RuntimeError, "1 files did not pass, the first is bad"):
                coverage_split.run_files("s", {"args": []}, prints, ["a", "bad", "c"], pathlib.Path(d))


if __name__ == "__main__":
    unittest.main()
