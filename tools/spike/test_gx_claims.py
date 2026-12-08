"""Tests for the rule-map gx claim check (tools/spike/gx_claims.py, check.py step 12).

  python3 -m unittest tools/spike/test_gx_claims.py
"""
import os
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import gx_claims  # noqa: E402

HEAD = "| CR | Subject | Home | Mechanism | Reference status |\n|---|---|---|---|---|\n"
MUTANT = "crates/gx-scenario/src/run/engine/mutant"


def tree(rows, cites=(), named=(), unobservable=()):
    """A throwaway root with one rule map, one scenario citing `cites` and one mutant group naming `named`."""
    root = tempfile.mkdtemp()
    os.makedirs(os.path.join(root, "docs/rules"))
    os.makedirs(os.path.join(root, "scenarios/700"))
    os.makedirs(os.path.join(root, MUTANT))
    with open(os.path.join(root, "docs/rules/700-general.md"), "w") as f:
        f.write("# Rules\n\n" + HEAD + "".join(r + "\n" for r in rows))
    with open(os.path.join(root, "scenarios/700/a.scn"), "w") as f:
        f.write("scenario a\n" + "".join(f"cites {c}\n" for c in cites))
    with open(os.path.join(root, MUTANT, "g.rs"), "w") as f:
        ids = ", ".join(f'"{i}"' for i in named)
        f.write(f"pub const ALL: &[(M, &[&str])] = &[(M::X, &[{ids}])];\n")
    with open(os.path.join(root, "scenarios/unobservable.txt"), "w") as f:
        f.write("".join(f"{i} unseen\n" for i in unobservable))
    return root


def classes(root):
    return sorted(c for c, *_ in gx_claims.findings(root))


class GxWord(unittest.TestCase):
    def test_tail_word(self):
        self.assertEqual(gx_claims.gx_word("follows; gx unbuilt (#90)"), "unbuilt")
        self.assertEqual(gx_claims.gx_word("none: no row; gx follows: x"), "follows")
        self.assertIsNone(gx_claims.gx_word("follows: one object, two faces"))
        self.assertIsNone(gx_claims.gx_word("partial: `gx-core::exec` reads it"))

    def test_any_weaker_word_wins(self):
        self.assertEqual(gx_claims.gx_word("follows; gx follows (2 scn); gx partial; open"), "partial")


class Findings(unittest.TestCase):
    def test_gx_follows_without_a_citing_scenario_fails(self):
        root = tree(["| 700.8 | Party | `gx-core::exec` | `op` | follows; gx follows |"])
        self.assertEqual(classes(root), ["follows-uncited"])
        self.assertEqual(len(gx_claims.check(root)), 1)

    def test_gx_follows_with_a_cited_named_id_passes(self):
        root = tree(["| 700.8 | Party | `gx-core::exec` | `op` | follows; gx follows |"], ["700.8"], ["700.8"])
        self.assertEqual(classes(root), [])

    def test_a_title_is_cited_through_its_subrules(self):
        root = tree(["| 700.8 | Party | `gx-core::exec` | `op` | partial; gx follows |"], ["700.8a"], ["700.8a"])
        self.assertEqual(classes(root), [])

    def test_a_range_with_an_uncited_subrule_fails(self):
        root = tree(["| 700.8a-700.8b | Party | `gx-core::exec` | `op` | follows; gx follows |"], ["700.8a"], ["700.8a"])
        self.assertEqual(classes(root), ["follows-uncited"])
        self.assertIn("700.8b", gx_claims.check(root)[0])

    def test_no_tail_on_an_open_row_fails_and_a_lead_follows_is_reported(self):
        root = tree(["| 700.8 | Party | `gx-core::exec` | `op` | follows |"])
        self.assertEqual(classes(root), ["untailed-follows", "untailed-open"])
        self.assertEqual(len(gx_claims.check(root)), 1)

    def test_a_tail_that_says_unbuilt_passes(self):
        root = tree(["| 700.8 | Party | `gx-core::exec` | `op` | follows; gx unbuilt (#1) |"])
        self.assertEqual(gx_claims.check(root), [])

    def test_definitions_and_unobservable_ids_are_exempt(self):
        root = tree([
            "| 700.8 | Party | none | `definition` | n/a |",
            "| 700.8a | Party | `gx-core::exec` | `op` | follows; gx follows |",
        ], unobservable=["700.8a"])
        self.assertEqual(gx_claims.check(root), [])

    def test_the_tree_has_no_failing_row(self):
        self.assertEqual(gx_claims.check(gx_claims.ROOT), [])


if __name__ == "__main__":
    unittest.main()
