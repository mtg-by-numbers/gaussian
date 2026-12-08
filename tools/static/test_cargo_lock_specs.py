import os
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import cargo_lock_specs as c  # noqa: E402

LOCK = '[[package]]\nname = "a"\nversion = "0.7.1+5.3.1-0-gabc"\n\n[[package]]\nname = "b"\nversion = "1.4.2"\n'


def mod(*pairs):
    return "".join(
        f'crate.spec(\n    default_features = False,\n    features = ["x"],\n    package = "{p}",\n    version = "{v}",\n)\n'
        for p, v in pairs
    )


def run(module, lock=LOCK):
    with tempfile.TemporaryDirectory() as d:
        (Path(d) / "MODULE.bazel").write_text(module)
        (Path(d) / "Cargo.lock").write_text(lock)
        return c.check(Path(d))


class Specs(unittest.TestCase):
    def test_met(self):
        self.assertEqual(run(mod(("a", "0.7.1"), ("b", "1"), ("b", "1.4"))), [])

    def test_missing_package(self):
        bad = run(mod(("zzz", "1.0.0")))
        self.assertEqual(len(bad), 1)
        self.assertIn("zzz", bad[0])

    def test_version_not_held(self):
        self.assertEqual(len(run(mod(("a", "0.8.0")))), 1)
        self.assertEqual(len(run(mod(("b", "2.0.0")))), 1)
        self.assertEqual(len(run(mod(("b", "1.5.0")))), 1)

    def test_operators(self):
        self.assertEqual(run(mod(("b", "=1.4.2"), ("b", "~1.4"), ("b", "^1.2"))), [])
        self.assertEqual(len(run(mod(("b", "=1.4.3")))), 1)

    def test_real_tree(self):
        self.assertEqual(c.check(Path(c.__file__).resolve().parents[2]), [])


if __name__ == "__main__":
    unittest.main()
