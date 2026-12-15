"""Tests for tools/coverage/mutant_reach.py.

    python3 -m unittest tools/coverage/test_mutant_reach.py
"""
import os
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, os.path.dirname(__file__))
import mutant_reach

ENG = Path("crates/gx-scenario/src/run/engine")

GROUP = """group! {
    Demo;
    /// Doc.
    OnlyDsl,
    /// Doc.
    Hooked,
    /// Doc.
    Point,
}

pub const POINTS: &[(M, &str)] = &[(M::Point, "point")];

pub const ALL: &[(M, &[&str])] = &[
    (M::OnlyDsl, &["101.1"]),
    (M::Hooked, &["101.1", "101.2"]),
    (M::Point, &["101.3"]),
];

fn hook() { if m == M::Hooked {} }
"""


def tree(root, extra=None):
    files = {
        "mutant/demo.rs": GROUP,
        "program/demo.rs": "fn row() { if m == Mutation::Demo(M::OnlyDsl) {} }",
        "program/face.rs": "fn mutate() { if m == Mutation::Demo(M::Hooked) {} }",
    }
    files.update(extra or {})
    for rel, text in files.items():
        p = root / ENG / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(text)


class Reach(unittest.TestCase):
    def rows(self, extra=None):
        with tempfile.TemporaryDirectory() as d:
            tree(Path(d), extra)
            return {r[1]: r for r in mutant_reach.census(d)}

    def test_kinds(self):
        r = self.rows()
        self.assertEqual(r["OnlyDsl"][2], "dsl-only")
        self.assertEqual(r["Hooked"][2], "real")
        self.assertEqual(r["Point"][2], "real")

    def test_ids_and_table_rows_are_not_sites(self):
        r = self.rows()
        self.assertEqual(r["Hooked"][3], ["101.1", "101.2"])

    def test_a_shared_site_makes_it_reach_real_cards(self):
        r = self.rows({"oracle/program.rs": "fn f() { M::OnlyDsl }"})
        self.assertEqual(r["OnlyDsl"][2], "real")

    def test_rules_with_only_dsl_killers(self):
        extra = {"program/demo.rs": "fn row() { M::OnlyDsl; M::Extra }"}
        with tempfile.TemporaryDirectory() as d:
            tree(Path(d), extra)
            text = mutant_reach.render(mutant_reach.census(d))
        self.assertIn("#summary\tmutants=3\treal=2\tdsl-only=1\tunused=0", text)
        # 101.1 is also killed by a mutant that reaches real cards.
        self.assertNotIn("101.1", text.split("#dsl-only-rules")[1])
        self.assertNotIn("101.2", text.split("#dsl-only-rules")[1])

    def test_a_rule_killed_only_by_a_dsl_mutant_is_listed(self):
        with tempfile.TemporaryDirectory() as d:
            tree(Path(d))
            p = Path(d) / ENG / "mutant/demo.rs"
            p.write_text(GROUP.replace('(M::OnlyDsl, &["101.1"])', '(M::OnlyDsl, &["101.9"])'))
            text = mutant_reach.render(mutant_reach.census(d))
        self.assertIn("101.9", text.split("#dsl-only-rules")[1])


if __name__ == "__main__":
    unittest.main()
