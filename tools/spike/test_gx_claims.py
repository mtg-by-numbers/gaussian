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


def ledger(root, rows):
    path = os.path.join(root, "ledger.tsv")
    with open(path, "w") as f:
        f.write("id\tstatus\n" + "".join(f"{i}\t{s}\n" for i, s in rows))
    return path


def page(root):
    with open(os.path.join(root, "docs/rules/700-general.md"), newline="") as f:
        return f.read().split("\n")


class Fix(unittest.TestCase):
    ROW = "| 700.8 | Party | `gx-core::exec` | `op` | follows |"

    def run_fix(self, rows, statuses, files="docs/rules/*.md"):
        root = tree(rows)
        done = gx_claims.fix(root, "untailed-follows", files, ledger(root, statuses))
        return root, done

    def test_an_id_the_run_reads_follows(self):
        root, done = self.run_fix([self.ROW], [("700.8", "follows")])
        self.assertEqual(page(root)[4], self.ROW[:-2] + "; gx follows |")
        self.assertEqual(done, [("docs/rules/700-general.md:5", "700.8", "; gx follows")])

    def test_an_id_the_run_reads_partial(self):
        root, _ = self.run_fix([self.ROW], [("700.8", "partial")])
        self.assertTrue(page(root)[4].endswith("follows; gx partial (700.8 partial) |"))

    def test_a_row_of_two_ids_that_differ(self):
        row = "| 700.8a-700.8b | Party | `gx-core::exec` | `op` | follows |"
        root, _ = self.run_fix([row], [("700.8a", "follows"), ("700.8b", "not-impl")])
        self.assertTrue(page(root)[4].endswith("follows; gx partial (700.8b not-impl) |"))

    def test_exempt_ids_give_their_word(self):
        row = "| 700.8 | Party | none | `deferred` | follows |"
        root, _ = self.run_fix([row], [])
        self.assertTrue(page(root)[4].endswith("follows; gx deferred |"))

    def test_a_row_with_a_tail_is_unchanged(self):
        row = "| 700.8 | Party | `gx-core::exec` | `op` | follows; gx partial (x) |"
        root, done = self.run_fix([row], [("700.8", "follows")])
        self.assertEqual((page(root)[4], done), (row, []))

    def test_an_escaped_pipe_and_the_other_bytes_are_kept(self):
        row = "|  700.8  | A \\| B |   `gx-core::exec` | `op` |  follows: a \\| b   |  \t"
        root, _ = self.run_fix([row], [("700.8", "follows")])
        self.assertEqual(page(root)[4], row.replace("b   |", "b; gx follows   |"))

    def test_a_row_without_a_closing_pipe(self):
        root, _ = self.run_fix([self.ROW[:-2]], [("700.8", "follows")])
        self.assertEqual(page(root)[4], self.ROW[:-2] + "; gx follows")

    def test_the_files_glob_limits_the_pages(self):
        root, done = self.run_fix([self.ROW], [("700.8", "follows")], files="docs/rules/800*.md")
        self.assertEqual((page(root)[4], done), (self.ROW, []))

    def test_a_second_run_is_a_no_op(self):
        root, _ = self.run_fix([self.ROW], [("700.8", "follows")])
        before = page(root)
        done = gx_claims.fix(root, "untailed-follows", "docs/rules/*.md", os.path.join(root, "ledger.tsv"))
        self.assertEqual((page(root), done), (before, []))

    def test_dry_run_writes_nothing(self):
        root = tree([self.ROW])
        done = gx_claims.fix(root, "untailed-follows", "docs/rules/*.md", ledger(root, [("700.8", "follows")]), True)
        self.assertEqual((page(root)[4], len(done)), (self.ROW, 1))

    def test_an_unknown_class_is_refused(self):
        self.assertEqual(gx_claims.main(["--fix", "untailed-open", "--files", "x", "--ledger", "l"]), 2)

    def test_fix_without_a_ledger_is_refused(self):
        self.assertEqual(gx_claims.main(["--fix", "untailed-follows", "--files", "x"]), 2)


class SaysUncited(unittest.TestCase):
    def row(self, status, ids="700.8"):
        return f"| {ids} | Party | `gx-core::exec` | `op` | {status} |"

    def test_a_row_that_says_no_scenario_cites_it_fails_when_one_does(self):
        root = tree([self.row("follows; gx not-impl: no scenario cites it")], ["700.8"], ["700.8"])
        self.assertEqual(classes(root), ["says-uncited"])
        self.assertEqual(len(gx_claims.check(root)), 1)

    def test_the_same_row_passes_when_none_does(self):
        root = tree([self.row("follows; gx not-impl: no scenario cites it")])
        self.assertEqual(classes(root), [])

    def test_a_range_counts_each_id(self):
        row = self.row("partial; gx partial: no scenario cites it", "700.8a-700.8c")
        root = tree([row], ["700.8b"])
        self.assertEqual(classes(root), ["says-uncited"])

    def test_a_named_list_fails_only_for_a_cited_name(self):
        row = self.row("partial; gx partial: no scenario cites 700.8c, 700.8d", "700.8-700.8d")
        self.assertEqual(classes(tree([row], ["700.8a"])), [])
        self.assertEqual(classes(tree([row], ["700.8d"])), ["says-uncited"])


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
        self.assertEqual(len(gx_claims.check(root)), 2)

    def test_a_lead_follows_without_a_tail_fails_alone(self):
        root = tree(["| 700.8 | Party | `gx-core::exec` | `op` | follows |"], ["700.8"], ["700.8"])
        self.assertEqual(classes(root), ["untailed-follows"])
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
