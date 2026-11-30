"""Tests for tools/ci/intersect.py: grades for pairs of pull requests.

    python3 -m unittest tools/ci/test_intersect.py

The grading is a pure function over file lists, a conflict oracle and a scope model, so most tests
need no git. One drives the real `git merge-tree` in a throwaway repository under `.spike/`.
"""
import contextlib
import io
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
import intersect  # noqa: E402
import scope  # noqa: E402

SPIKE = os.path.join(ROOT, ".spike")
GLOBS = ["crates/*/tests/census*", "crates/**/conformance.rs", "tools/static/baseline/*", "deny.toml"]
CRATES = {"a": "crates/a", "b": "crates/b", "c": "crates/c", "d": "crates/d"}
MODEL = {"crates": CRATES, "rdeps": {"a": {"b", "c"}, "b": {"c"}, "c": set(), "d": set()}, "outside": [], "items": []}


def pr(i, *files):
    return {"id": i, "files": list(files)}


def never(a, b):
    return []


def scratch():
    os.makedirs(SPIKE, exist_ok=True)
    return tempfile.mkdtemp(dir=SPIKE)


class Grades(unittest.TestCase):
    def test_textual_wins(self):
        a, b = pr("1", "crates/a/x.rs", "deny.toml"), pr("2", "crates/a/x.rs", "deny.toml")
        g = intersect.grade_pair(a, b, lambda x, y: ["crates/a/x.rs"], MODEL, GLOBS)
        self.assertEqual(g, ("TEXTUAL", {"paths": ["crates/a/x.rs"]}))

    def test_shared_beats_crate(self):
        a, b = pr("1", "crates/a/x.rs", "deny.toml"), pr("2", "crates/a/y.rs", "deny.toml")
        self.assertEqual(intersect.grade_pair(a, b, never, MODEL, GLOBS), ("SHARED", {"paths": ["deny.toml"]}))

    def test_shared_needs_the_same_path(self):
        a = pr("1", "crates/a/tests/census.ids")
        b = pr("2", "crates/b/tests/census.ids")
        g = intersect.grade_pair(a, b, never, MODEL, GLOBS)
        self.assertEqual(g[0], "CRATE")  # a affects b, c; b affects c: they share c
        self.assertEqual(g[1]["crates"], ["b", "c"])

    def test_crate_overlap(self):
        g = intersect.grade_pair(pr("1", "crates/a/x.rs"), pr("2", "crates/b/y.rs"), never, MODEL, GLOBS)
        self.assertEqual(g, ("CRATE", {"crates": ["b", "c"]}))

    def test_independent_pairs_have_no_line(self):
        self.assertIsNone(intersect.grade_pair(pr("1", "crates/d/x.rs"), pr("2", "crates/c/y.rs"), never, MODEL, GLOBS))
        self.assertIsNone(intersect.grade_pair(pr("1", "docs/a.md"), pr("2", "docs/b.md"), never, MODEL, GLOBS))

    def test_global_overlaps_everything(self):
        g = intersect.grade_pair(pr("1", "Cargo.lock"), pr("2", "crates/d/x.rs"), never, MODEL, GLOBS)
        self.assertEqual(g, ("CRATE", {"crates": ["d"]}))

    def test_grade_all_order_and_lines(self):
        prs = [pr("7", "crates/a/x.rs"), pr("8", "crates/a/x.rs"), pr("9", "crates/d/z.rs")]
        conflict = lambda x, y: ["crates/a/x.rs"] if (x["id"], y["id"]) == ("7", "8") else []
        rows = intersect.grade_all(prs, conflict, MODEL, GLOBS)
        self.assertEqual([intersect.line(r) for r in rows], ["TEXTUAL 7 8 crates/a/x.rs"])
        self.assertEqual(intersect.summary(3, rows), "intersect: 3 pull requests, 1 textual, 0 shared, 0 crate pairs")

    def test_line_formats(self):
        self.assertEqual(intersect.line({"grade": "CRATE", "earlier": "1", "later": "2", "crates": ["b", "c"]}),
                         "CRATE 1 2 2 b,c")
        self.assertEqual(intersect.line({"grade": "SHARED", "earlier": "1", "later": "2", "paths": ["x", "y"]}),
                         "SHARED 1 2 x,y")

    def test_summary_counts(self):
        prs = [pr("1", "deny.toml"), pr("2", "deny.toml"), pr("3", "crates/a/x.rs"), pr("4", "crates/b/x.rs")]
        rows = intersect.grade_all(prs, never, MODEL, GLOBS)
        self.assertEqual(intersect.summary(4, rows), "intersect: 4 pull requests, 0 textual, 1 shared, 1 crate pairs")


class Plan(unittest.TestCase):
    def rows(self, *pairs):
        return [{"grade": "TEXTUAL", "earlier": a, "later": b} for a, b in pairs]

    def test_first_fit_in_order(self):
        ids = ["A", "B", "C", "D", "E"]
        got = intersect.plan_batches(ids, self.rows(("A", "B"), ("B", "D")), 3)
        # A -> 1; B conflicts with A -> 2; C -> 1; D conflicts with B -> 1 (full: A C D); E -> 2
        self.assertEqual(got, [["A", "C", "D"], ["B", "E"]])

    def test_size_limit_and_no_conflicts(self):
        self.assertEqual(intersect.plan_batches(list("ABCDE"), [], 2), [["A", "B"], ["C", "D"], ["E"]])

    def test_non_textual_grades_do_not_split(self):
        rows = [{"grade": "SHARED", "earlier": "A", "later": "B"}, {"grade": "CRATE", "earlier": "A", "later": "C"}]
        self.assertEqual(intersect.plan_batches(list("ABC"), rows, 8), [["A", "B", "C"]])

    def test_chain_of_conflicts(self):
        got = intersect.plan_batches(list("ABC"), self.rows(("A", "B"), ("A", "C"), ("B", "C")), 8)
        self.assertEqual(got, [["A"], ["B"], ["C"]])

    def test_plan_file_shared_globs_are_the_real_ones(self):
        plan = intersect.load_plan()
        self.assertEqual((plan["split_at_p95_seconds"], plan["job_limit_seconds"]), (360, 600))
        self.assertTrue(plan["shared"])


class SharedGlobsMatchTheTree(unittest.TestCase):
    def test_every_glob_but_known_ones_matches_a_real_file(self):
        files = []
        for dp, dns, fns in os.walk(ROOT):
            dns[:] = [d for d in dns if d not in (".git", "target", ".spike", "node_modules", ".cards", ".worktrees")]
            for f in fns:
                files.append(os.path.relpath(os.path.join(dp, f), ROOT).replace(os.sep, "/"))
        dead = [g for g in intersect.load_plan()["shared"] if not any(scope.glob_match(g, f) for f in files)]
        self.assertEqual(dead, [], "a shared glob matches nothing in the tree")


def git(cwd, *args):
    env = dict(os.environ, GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@example.invalid",
               GIT_COMMITTER_NAME="t", GIT_COMMITTER_EMAIL="t@example.invalid",
               GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_SYSTEM=os.devnull)
    p = subprocess.run(["git", *args], cwd=cwd, capture_output=True, text=True, env=env)
    if p.returncode != 0:
        raise AssertionError(f"git {' '.join(args)}: {p.stderr}")
    return p.stdout


class RealMergeTree(unittest.TestCase):
    def setUp(self):
        self.repo = scratch()
        self.addCleanup(shutil.rmtree, self.repo, True)
        r = self.repo
        git(r, "init", "-q", "-b", "main")
        self.put("crates/a/src/lib.rs", "one\ntwo\nthree\nfour\nfive\n")
        self.put("crates/b/src/lib.rs", "b\n")
        self.put("deny.toml", "x\n")
        git(r, "add", "-A")
        git(r, "commit", "-q", "-m", "base")
        for name, edits in {
            "p1": {"crates/a/src/lib.rs": "ONE\ntwo\nthree\nfour\nfive\n", "deny.toml": "x\np1\n"},
            "p2": {"crates/a/src/lib.rs": "uno\ntwo\nthree\nfour\nfive\n"},
            "p3": {"crates/a/src/lib.rs": "one\ntwo\nthree\nfour\nFIVE\n", "deny.toml": "p3\nx\n"},
            "p4": {"crates/b/src/lib.rs": "b\nmore\n"},
        }.items():
            git(r, "checkout", "-q", "-b", name, "main")
            for f, t in edits.items():
                self.put(f, t)
            git(r, "commit", "-q", "-am", name)
        git(r, "checkout", "-q", "main")

    def put(self, rel, text):
        p = os.path.join(self.repo, rel)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, "w") as fh:
            fh.write(text)

    def test_merge_tree_conflicts_and_clean(self):
        r = self.repo
        self.assertEqual(intersect.merge_conflicts("main", "p1", "p2", r), ["crates/a/src/lib.rs"])
        self.assertEqual(intersect.merge_conflicts("main", "p1", "p3", r), [])
        self.assertEqual(intersect.merge_conflicts("main", "p1", "p4", r), [])
        with self.assertRaises(RuntimeError):
            intersect.merge_conflicts("main", "p1", "no-such-ref", r)

    def test_ref_files(self):
        self.assertEqual(intersect.ref_files("main", "p1", self.repo), ["crates/a/src/lib.rs", "deny.toml"])

    def test_cli_on_refs(self):
        meta = {"packages": [{"id": n, "name": n, "source": None,
                              "manifest_path": os.path.join(self.repo, "crates", n, "Cargo.toml")} for n in ("a", "b")],
                "resolve": {"nodes": [{"id": "a", "deps": []}, {"id": "b", "deps": [{"pkg": "a"}]}]}}
        out, err = io.StringIO(), io.StringIO()
        js = os.path.join(self.repo, "out.json")
        with mock.patch.object(scope.paths, "load_meta", return_value=meta), \
                contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            rc = intersect.main(["--refs", "--base", "main", "--root", self.repo, "--plan", "2", "--json", js,
                                 "p1", "p2", "p3", "p4"])
        self.assertEqual(rc, 1, err.getvalue())
        lines = out.getvalue().splitlines()
        self.assertEqual(lines, [
            "TEXTUAL p1 p2 crates/a/src/lib.rs",
            "SHARED p1 p3 deny.toml",
            "CRATE p1 p4 1 b",
            "CRATE p2 p3 2 a,b",
            "CRATE p2 p4 1 b",
            "CRATE p3 p4 1 b",
            "intersect: 4 pull requests, 1 textual, 1 shared, 4 crate pairs",
            "batch 1: p1 p3",
            "batch 2: p2 p4",
        ])
        with open(js) as fh:
            doc = json.load(fh)
        self.assertEqual(doc["batches"], [["p1", "p3"], ["p2", "p4"]])
        self.assertEqual(len(doc["pairs"]), 6)

    def test_cli_exit_zero_without_textual_and_2_on_bad_ref(self):
        meta = {"packages": [{"id": "a", "name": "a", "source": None,
                              "manifest_path": os.path.join(self.repo, "crates", "a", "Cargo.toml")}],
                "resolve": {"nodes": [{"id": "a", "deps": []}]}}
        with mock.patch.object(scope.paths, "load_meta", return_value=meta), \
                contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(intersect.main(["--refs", "--base", "main", "--root", self.repo, "p1", "p3"]), 0)
            self.assertEqual(intersect.main(["--refs", "--base", "main", "--root", self.repo, "p1", "nope"]), 2)

    def test_usage_errors_exit_2(self):
        with contextlib.redirect_stderr(io.StringIO()):
            for argv in ([], ["--plan", "0", "x"], ["x", "x"]):
                with self.assertRaises(SystemExit) as cm:
                    intersect.main(argv)
                self.assertEqual(cm.exception.code, 2, argv)


if __name__ == "__main__":
    unittest.main()
