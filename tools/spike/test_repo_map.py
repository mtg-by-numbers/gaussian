"""Tests for tools/spike/repo_map.py (the repo map check, #2685).

  python3 -m unittest tools/spike/test_repo_map.py
"""
import os
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import repo_map as rm  # noqa: E402

FILES = ["README.md", "crates/a/x.rs", "docs/h.md", "tools/gate.sh", "tools/ci/a.py", "tools/ci/sub/b.py"]
HEAD = "| Directory | Purpose | Entry point | State | Area |\n|---|---|---|---|---|\n"


def table(*dirs):
    return HEAD + "".join(f"| `{d}` | p | e | live | area/core |\n" for d in dirs)


class RepoMap(unittest.TestCase):
    def test_dirs_come_from_tracked_files(self):
        self.assertEqual(rm.tracked_dirs(FILES), {"crates", "docs", "tools", "tools/ci"})

    def test_complete_map_passes(self):
        self.assertEqual(rm.problems(FILES, table("crates", "docs", "tools", "tools/ci")), [])

    def test_new_tools_dir_without_a_row_fails(self):
        bad = rm.problems(FILES + ["tools/newthing/x"], table("crates", "docs", "tools", "tools/ci"))
        self.assertEqual(len(bad), 1)
        self.assertIn("`tools/newthing`", bad[0])

    def test_row_for_a_missing_dir_fails(self):
        bad = rm.problems(FILES, table("crates", "docs", "tools", "tools/ci", "tools/gone"))
        self.assertEqual(len(bad), 1)
        self.assertIn("`tools/gone`", bad[0])

    def test_duplicate_row_fails(self):
        self.assertEqual(len(rm.problems(FILES, table("crates", "docs", "tools", "tools/ci", "docs"))), 1)

    def test_bad_state_and_area_fail(self):
        t = table("crates", "docs", "tools", "tools/ci").replace("| live | area/core |", "| maybe | core |", 1)
        self.assertEqual(len(rm.problems(FILES, t)), 1)
        t = table("crates", "docs", "tools", "tools/ci").replace("| area/core |", "| core |", 1)
        self.assertEqual(len(rm.problems(FILES, t)), 1)

    def test_the_tree_has_a_complete_map(self):
        self.assertEqual(rm.check(), [])


class NoGit(unittest.TestCase):
    def test_a_root_that_is_not_a_checkout_fails(self):
        import tempfile
        with tempfile.TemporaryDirectory() as d:
            bad = rm.check(d)
        self.assertEqual(len(bad), 1)
        self.assertIn("git ls-files failed", bad[0])


if __name__ == "__main__":
    unittest.main()
