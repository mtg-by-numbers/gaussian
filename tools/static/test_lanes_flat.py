import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import lanes_flat  # noqa: E402


class LanesFlat(unittest.TestCase):
    def tree(self, files):
        d = tempfile.TemporaryDirectory()
        self.addCleanup(d.cleanup)
        for f in files:
            p = Path(d.name, lanes_flat.LANES, f)
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_text("")
        return d.name

    def test_flat_passes(self):
        self.assertEqual(lanes_flat.findings(self.tree(["a.rs", "ORDER"])), [])

    def test_subfolder_file_named(self):
        got = lanes_flat.findings(self.tree(["choose_act.rs", "choose_act/each.rs"]))
        self.assertEqual(len(got), 1)
        self.assertIn("lanes/choose_act/each.rs", got[0])
        self.assertIn("lanes_list", got[0])

    def test_repo_is_flat(self):
        self.assertEqual(lanes_flat.findings(Path(__file__).resolve().parents[2]), [])


if __name__ == "__main__":
    unittest.main()
