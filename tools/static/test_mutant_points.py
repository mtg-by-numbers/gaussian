"""Tests for tools/static/mutant_points.py.

    python3 -m unittest tools/static/test_mutant_points.py
"""
import contextlib
import io
import os
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, os.path.dirname(__file__))
import mutant_points

FIX = Path(__file__).resolve().parent / "fixtures" / "mutant-points"


def run(*args):
    out = io.StringIO()
    with contextlib.redirect_stdout(out):
        code = mutant_points.main(list(args))
    return code, out.getvalue()


class MutantPoints(unittest.TestCase):
    def fails(self, name, *needles):
        code, out = run("--root", str(FIX / name))
        self.assertEqual(code, 1, out)
        for n in needles:
            self.assertIn(n, out)

    def test_clean_tree_passes_and_comments_are_ignored(self):
        code, out = run("--root", str(FIX / "clean"))
        self.assertEqual(code, 0, out)
        self.assertIn("1 point(s)", out)

    def test_non_literal_site(self):
        self.fails("non-literal", "a.rs:1", "string literal")

    def test_unregistered_site(self):
        self.fails("unregistered", "'point-two' is not in any POINTS table")

    def test_dangling_row(self):
        self.fails("dangling", "registered point 'point-two' has no mutant::on site")

    def test_duplicate_site(self):
        self.fails("duplicate", "site name 'point-one' repeats")

    def test_stray_with_caller(self):
        self.fails("stray-with", "b.rs:1", "mutant::with outside")

    def test_name_in_a_comment_of_an_embedded_source_fails(self):
        self.fails(
            "embedded-comment",
            "crates/gx-front/src/a.rs:1",
            "'point-one'",
            "take the name out of the comment",
        )

    def test_name_in_a_source_that_is_not_embedded_passes(self):
        code, out = run("--root", str(FIX / "unembedded-comment"))
        self.assertEqual(code, 0, out)

    def test_bad_name_shape(self):
        with tempfile.TemporaryDirectory() as d:
            p = Path(d) / "crates/gx-core/src"
            p.mkdir(parents=True)
            (p / "a.rs").write_text('fn f() { gx_state::mutant::on("Bad_Name"); }\n')
            code, out = run("--root", d)
        self.assertEqual(code, 1)
        self.assertIn("not lower-case words", out)

    def test_binary_containing_a_name_fails(self):
        with tempfile.NamedTemporaryFile() as b:
            b.write(b"\x00junk point-one junk")
            b.flush()
            code, out = run("--root", str(FIX / "clean"), "--release-binary", b.name)
        self.assertEqual(code, 1)
        self.assertIn("release binary contains point name 'point-one'", out)

    def test_binary_without_a_name_passes(self):
        with tempfile.NamedTemporaryFile() as b:
            b.write(b"\x00nothing here")
            b.flush()
            code, out = run("--root", str(FIX / "clean"), "--release-binary", b.name)
        self.assertEqual(code, 0, out)

    def test_missing_binary_skips(self):
        code, out = run("--root", str(FIX / "clean"), "--release-binary", "/nonexistent/bin")
        self.assertEqual(code, 0, out)
        self.assertIn("SKIP", out)


if __name__ == "__main__":
    unittest.main()
