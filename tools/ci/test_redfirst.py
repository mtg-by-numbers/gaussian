"""Tests for tools/ci/redfirst.py: the red-first scenario proof, with stubbed git and gx-ledger.

    python3 -I -m unittest tools/ci/test_redfirst.py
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
FIXTURES = os.path.join(HERE, "fixtures", "redfirst")
SPIKE = os.path.join(ROOT, ".spike")

sys.path.insert(0, HERE)
import redfirst  # noqa: E402


def read_fixture(name):
    with open(os.path.join(FIXTURES, name), encoding="utf-8") as fh:
        return fh.read()


def done(rc=0, stdout="", stderr=""):
    return subprocess.CompletedProcess(args=[], returncode=rc, stdout=stdout, stderr=stderr)


def scratch():
    os.makedirs(SPIKE, exist_ok=True)
    return tempfile.mkdtemp(dir=SPIKE)


class FakeGit:
    """Deterministic stub for `redfirst.run_git`."""

    def __init__(self, diffs_by_pair, ls_tree_by_base=None, history_lines="",
                 fail_checkout=False, create_tree=True):
        self.diffs_by_pair = diffs_by_pair
        self.ls_tree_by_base = ls_tree_by_base or {}
        self.history_lines = history_lines
        self.fail_checkout = fail_checkout
        self.create_tree = create_tree
        self.calls = []
        self.checkouts = []
        self.removed = []

    def __call__(self, args, cwd):
        self.calls.append((list(args), cwd))
        cmd = args[0]
        if cmd == "diff":
            sep = args.index("--")
            base, head = args[sep - 2], args[sep - 1]
            glob = args[sep + 1]
            entry = self.diffs_by_pair.get((base, head), {})
            if glob == redfirst.MUTANT_DIR:
                return done(0, entry.get("mutant_diff", ""))
            if glob == redfirst.SCENARIO_GLOB and "--diff-filter=A" in args:
                files = entry.get("added", [])
            elif glob == redfirst.SCENARIO_GLOB:
                files = entry.get("scenarios", [])
            elif glob == redfirst.PROD_GLOB:
                files = entry.get("prod", [])
            else:
                files = []
            return done(0, "\n".join(files) + ("\n" if files else ""))
        if cmd == "ls-tree":
            sep = args.index("--")
            base = args[sep - 1]
            asked = set(args[sep + 1:])
            present = sorted(asked & set(self.ls_tree_by_base.get(base, ())))
            return done(0, "\n".join(present) + ("\n" if present else ""))
        if cmd == "worktree":
            sub = args[1]
            if sub == "add":
                tree = args[3]
                if self.create_tree:
                    os.makedirs(tree, exist_ok=True)
                    # Seed added-only files so tests can assert deletion.
                    for entry in self.diffs_by_pair.values():
                        for rel in entry.get("prod", []):
                            full = os.path.join(tree, rel)
                            os.makedirs(os.path.dirname(full), exist_ok=True)
                            with open(full, "w", encoding="utf-8") as fh:
                                fh.write("// stub\n")
                return done(0)
            if sub == "remove":
                tree = args[3]
                self.removed.append(tree)
                shutil.rmtree(tree, ignore_errors=True)
                return done(0)
            if sub == "prune":
                return done(0)
        if cmd == "checkout":
            if self.fail_checkout:
                return done(1, stderr="error: pathspec failed")
            sep = args.index("--")
            self.checkouts.append((args[1], list(args[sep + 1:])))
            return done(0)
        if cmd == "rev-list":
            return done(0, self.history_lines)
        return done(1, stderr=f"unexpected git call: {args}")


class Classification(unittest.TestCase):
    def test_all_classes_from_fixture(self):
        tsv = read_fixture("ledger_all_classes.tsv")
        expected = [
            "scenarios/700/alpha-expect-fails.scn",
            "scenarios/700/beta-setup-fails.scn",
            "scenarios/700/delta-not-impl.scn",
            "scenarios/700/epsilon-invalid.scn",
            "scenarios/700/eta-passes.scn",
            "scenarios/700/gamma-refused.scn",
            "scenarios/700/zeta-panic.scn",
        ]
        rows = redfirst.parse_ledger_output(tsv, expected)
        self.assertEqual([r["scenario"] for r in rows], sorted(expected))
        by_sc = {r["scenario"]: (r["class"], r["cause"]) for r in rows}
        self.assertEqual(by_sc["scenarios/700/alpha-expect-fails.scn"], ("red", "expectation"))
        self.assertEqual(by_sc["scenarios/700/beta-setup-fails.scn"], ("absent", "setup"))
        self.assertEqual(by_sc["scenarios/700/gamma-refused.scn"], ("absent", "refused"))
        self.assertEqual(by_sc["scenarios/700/delta-not-impl.scn"], ("absent", "not-impl"))
        self.assertEqual(by_sc["scenarios/700/epsilon-invalid.scn"], ("absent", "invalid"))
        self.assertEqual(by_sc["scenarios/700/zeta-panic.scn"], ("absent", "panic"))
        self.assertEqual(by_sc["scenarios/700/eta-passes.scn"], ("vacuous", "pass"))

        counts, verdict = redfirst.summarize(rows)
        self.assertEqual(counts, {"red": 1, "absent": 5, "vacuous": 1, "unrevertable": 0, "total": 7})
        self.assertEqual(verdict, "ok")
        self.assertEqual(
            redfirst.format_report_line(counts, verdict),
            "red-first: REPORT 1 red, 5 absent, 1 vacuous, 0 unrevertable of 7; verdict ok",
        )

    def test_vacuous_and_absent_verdicts(self):
        vac_rows = redfirst.parse_ledger_output(
            read_fixture("ledger_vacuous.tsv"),
            ["scenarios/725/two-passes.scn", "scenarios/725/one-passes.scn"],
        )
        counts, verdict = redfirst.summarize(vac_rows)
        self.assertEqual((counts["vacuous"], counts["total"], verdict), (2, 2, "none-red"))

        abs_rows = redfirst.parse_ledger_output(
            read_fixture("ledger_absent.tsv"),
            [
                "scenarios/509/one-absent.scn",
                "scenarios/509/two-absent.scn",
                "scenarios/509/three-absent.scn",
                "scenarios/509/four-absent.scn",
            ],
        )
        counts, verdict = redfirst.summarize(abs_rows)
        self.assertEqual((counts["absent"], counts["total"], verdict), (4, 4, "none-red"))

    def test_parse_build_error_reads_first_code_and_file(self):
        err, loc = redfirst.parse_build_error(read_fixture("build_error.txt"))
        self.assertEqual(
            err,
            "error[E0599]: no variant or associated item named `NewHook` found for enum `HookKind` in the current scope",
        )
        self.assertEqual(loc, "crates/gx-scenario/src/run/engine/program.rs:142:21")


class Flow(unittest.TestCase):
    def setUp(self):
        self.root = scratch()
        self.addCleanup(shutil.rmtree, self.root, True)

    def run_cli(self, argv, fake_git, build_res=None, ledger_res=None):
        buf = io.StringIO()
        build_mock = mock.Mock(return_value=build_res or done(0))
        ledger_mock = mock.Mock(return_value=ledger_res or done(0))
        with (
            mock.patch.object(redfirst, "run_git", side_effect=fake_git),
            mock.patch.object(redfirst, "run_build", build_mock),
            mock.patch.object(redfirst, "run_ledger", ledger_mock),
            contextlib.redirect_stdout(buf),
        ):
            rc = redfirst.main(["--root", self.root, *argv])
        return rc, buf.getvalue(), build_mock, ledger_mock

    def test_skip_no_new_or_changed_scenario(self):
        git = FakeGit({("BASE", "HEAD"): {"scenarios": [], "prod": ["crates/gx-core/src/exec.rs"]}})
        json_path = os.path.join(self.root, "out.json")
        rc, out, build_m, ledger_m = self.run_cli(["--base", "BASE", "--json", json_path], git)
        self.assertEqual(rc, 0)
        self.assertEqual(out.strip(), "red-first: SKIP no new or changed scenario")
        build_m.assert_not_called()
        ledger_m.assert_not_called()
        with open(json_path, encoding="utf-8") as fh:
            doc = json.load(fh)
        self.assertEqual(doc["verdict"], "skip")
        self.assertEqual(doc["skip"], "no new or changed scenario")

    def test_skip_no_production_change_ignores_gx_scenario(self):
        git = FakeGit({
            ("BASE", "HEAD"): {
                "scenarios": ["scenarios/700/a.scn"],
                "prod": ["crates/gx-scenario/src/run/engine/mutant/foo.rs"],
            }
        })
        rc, out, build_m, ledger_m = self.run_cli(["--base", "BASE"], git)
        self.assertEqual(rc, 0)
        self.assertEqual(
            out.strip(),
            "red-first: SKIP no production change (scenario-only; its proof is the mutant)",
        )
        build_m.assert_not_called()
        ledger_m.assert_not_called()

    def test_revert_restores_existing_and_deletes_added_files(self):
        git = FakeGit(
            diffs_by_pair={
                ("BASE", "HEAD"): {
                    "scenarios": ["scenarios/725/one-passes.scn", "scenarios/725/two-passes.scn"],
                    "prod": [
                        "crates/gx-core/src/existing.rs",
                        "crates/gx-core/src/added_new.rs",
                        "crates/gx-scenario/src/ignored.rs",
                    ],
                }
            },
            ls_tree_by_base={"BASE": ["crates/gx-core/src/existing.rs"]},
        )
        json_path = os.path.join(self.root, "out.json")
        rc, out, build_m, ledger_m = self.run_cli(
            ["--base", "BASE", "--json", json_path, "--keep"],
            git,
            ledger_res=done(0, stdout=read_fixture("ledger_vacuous.tsv")),
        )
        self.assertEqual(rc, 0)
        self.assertEqual(git.checkouts, [("BASE", ["crates/gx-core/src/existing.rs"])])
        tree = os.path.join(self.root, redfirst.SCRATCH_REL)
        self.assertTrue(os.path.exists(os.path.join(tree, "crates/gx-core/src/existing.rs")))
        self.assertFalse(os.path.exists(os.path.join(tree, "crates/gx-core/src/added_new.rs")))
        build_m.assert_called_once_with(tree, os.path.join(self.root, "target", "redfirst"))
        ledger_m.assert_called_once()
        lines = out.strip().splitlines()
        self.assertEqual(
            lines[-1],
            "red-first: REPORT 0 red, 0 absent, 2 vacuous, 0 unrevertable of 2; verdict none-red",
        )
        with open(json_path, encoding="utf-8") as fh:
            doc = json.load(fh)
        self.assertEqual(doc["base"], "BASE")
        self.assertEqual(doc["head"], "HEAD")
        self.assertEqual(doc["verdict"], "none-red")
        self.assertEqual(doc["counts"]["vacuous"], 2)
        self.assertEqual(len(doc["rows"]), 2)

    def test_build_failure_is_unrevertable_and_cleans_scratch(self):
        git = FakeGit(
            diffs_by_pair={
                ("BASE", "HEAD"): {
                    "scenarios": ["scenarios/700/a.scn", "scenarios/700/b.scn"],
                    "prod": ["crates/gx-core/src/exec.rs"],
                }
            },
            ls_tree_by_base={"BASE": ["crates/gx-core/src/exec.rs"]},
        )
        json_path = os.path.join(self.root, "unrev.json")
        rc, out, _, ledger_m = self.run_cli(
            ["--base", "BASE", "--json", json_path],
            git,
            build_res=done(101, stderr=read_fixture("build_error.txt")),
        )
        self.assertEqual(rc, 0)
        ledger_m.assert_not_called()
        self.assertIn("unrevertable:", out)
        self.assertIn("error[E0599]:", out)
        self.assertIn("crates/gx-scenario/src/run/engine/program.rs:142:21", out)
        self.assertEqual(
            out.strip().splitlines()[-1],
            "red-first: REPORT 0 red, 0 absent, 0 vacuous, 2 unrevertable of 2; verdict unrevertable",
        )
        self.assertFalse(os.path.exists(os.path.join(self.root, redfirst.SCRATCH_REL)))
        with open(json_path, encoding="utf-8") as fh:
            doc = json.load(fh)
        self.assertEqual(doc["verdict"], "unrevertable")
        self.assertEqual(doc["counts"]["unrevertable"], 2)
        self.assertTrue(all(r["class"] == "unrevertable" for r in doc["rows"]))

    def test_scratch_tree_removed_after_error_even_with_keep(self):
        git = FakeGit(
            diffs_by_pair={
                ("BASE", "HEAD"): {
                    "scenarios": ["scenarios/700/a.scn"],
                    "prod": ["crates/gx-core/src/exec.rs"],
                }
            },
            ls_tree_by_base={"BASE": ["crates/gx-core/src/exec.rs"]},
        )
        tree = os.path.join(self.root, redfirst.SCRATCH_REL)
        with self.assertRaises(RuntimeError):
            self.run_cli(
                ["--base", "BASE", "--keep"],
                git,
                ledger_res=done(2, stderr="gx-ledger: file not found"),
            )
        self.assertFalse(os.path.exists(tree))
        self.assertIn(tree, git.removed)

    def test_scratch_tree_removed_after_checkout_error(self):
        git = FakeGit(
            diffs_by_pair={
                ("BASE", "HEAD"): {
                    "scenarios": ["scenarios/700/a.scn"],
                    "prod": ["crates/gx-core/src/exec.rs"],
                }
            },
            ls_tree_by_base={"BASE": ["crates/gx-core/src/exec.rs"]},
            fail_checkout=True,
        )
        tree = os.path.join(self.root, redfirst.SCRATCH_REL)
        with self.assertRaises(RuntimeError):
            self.run_cli(["--base", "BASE", "--keep"], git)
        self.assertFalse(os.path.exists(tree))
        self.assertIn(tree, git.removed)

    def test_history_appends_jsonl_for_each_first_parent_commit(self):
        history = "c3 c2\nc2 c1\nc1 c0\nc0\n"
        git = FakeGit(
            diffs_by_pair={
                ("c2", "c3"): {"scenarios": [], "prod": ["crates/gx-core/src/a.rs"]},
                ("c1", "c2"): {
                    "scenarios": ["scenarios/725/one-passes.scn", "scenarios/725/two-passes.scn"],
                    "prod": ["crates/gx-core/src/a.rs"],
                },
                ("c0", "c1"): {
                    "scenarios": ["scenarios/700/alpha-expect-fails.scn"],
                    "prod": ["crates/gx-core/src/a.rs"],
                },
            },
            ls_tree_by_base={
                "c1": ["crates/gx-core/src/a.rs"],
                "c0": ["crates/gx-core/src/a.rs"],
            },
            history_lines=history,
        )
        jsonl = os.path.join(self.root, "trend.jsonl")
        with open(jsonl, "w", encoding="utf-8") as fh:
            fh.write('{"existing": true}\n')

        ledger_outputs = iter([
            done(0, stdout=read_fixture("ledger_vacuous.tsv")),
            done(0, stdout="scenarios/700/alpha-expect-fails.scn\tfail\texpectation\tline 24: differs\n"),
        ])
        buf = io.StringIO()
        with (
            mock.patch.object(redfirst, "run_git", side_effect=git),
            mock.patch.object(redfirst, "run_build", return_value=done(0)),
            mock.patch.object(redfirst, "run_ledger", side_effect=lambda *a: next(ledger_outputs)),
            contextlib.redirect_stdout(buf),
        ):
            rc = redfirst.main(["--root", self.root, "--history", "4", "--json", jsonl])
        self.assertEqual(rc, 0)
        with open(jsonl, encoding="utf-8") as fh:
            records = [json.loads(line) for line in fh if line.strip()]
        # 1 pre-existing + 3 commits with parents (c0 has no parent and is skipped).
        self.assertEqual(len(records), 4)
        self.assertEqual(records[0], {"existing": True})
        self.assertEqual((records[1]["base"], records[1]["head"], records[1]["verdict"]), ("c2", "c3", "skip"))
        self.assertEqual((records[2]["base"], records[2]["head"], records[2]["verdict"]), ("c1", "c2", "none-red"))
        self.assertEqual((records[3]["base"], records[3]["head"], records[3]["verdict"]), ("c0", "c1", "ok"))
        self.assertEqual(records[3]["counts"]["red"], 1)

    def test_strict_fails_only_on_none_red(self):
        git_prod_scn = FakeGit(
            diffs_by_pair={
                ("BASE", "HEAD"): {
                    "scenarios": ["scenarios/725/one-passes.scn", "scenarios/725/two-passes.scn"],
                    "prod": ["crates/gx-core/src/exec.rs"],
                }
            },
            ls_tree_by_base={"BASE": ["crates/gx-core/src/exec.rs"]},
        )
        # none-red (vacuous): report-only exits 0, --strict exits 1.
        rc_rep, _, _, _ = self.run_cli(
            ["--base", "BASE"],
            git_prod_scn,
            ledger_res=done(0, stdout=read_fixture("ledger_vacuous.tsv")),
        )
        self.assertEqual(rc_rep, 0)
        rc_strict, _, _, _ = self.run_cli(
            ["--base", "BASE", "--strict"],
            git_prod_scn,
            ledger_res=done(0, stdout=read_fixture("ledger_vacuous.tsv")),
        )
        self.assertEqual(rc_strict, 1)

        # none-red (absent): --strict exits 1.
        git_absent = FakeGit(
            diffs_by_pair={
                ("BASE", "HEAD"): {
                    "scenarios": [
                        "scenarios/509/one-absent.scn",
                        "scenarios/509/two-absent.scn",
                        "scenarios/509/three-absent.scn",
                        "scenarios/509/four-absent.scn",
                    ],
                    "prod": ["crates/gx-core/src/exec.rs"],
                }
            },
            ls_tree_by_base={"BASE": ["crates/gx-core/src/exec.rs"]},
        )
        rc_abs, _, _, _ = self.run_cli(
            ["--base", "BASE", "--strict"],
            git_absent,
            ledger_res=done(0, stdout=read_fixture("ledger_absent.tsv")),
        )
        self.assertEqual(rc_abs, 1)

        # ok (at least one red): --strict exits 0.
        git_red = FakeGit(
            diffs_by_pair={
                ("BASE", "HEAD"): {
                    "scenarios": ["scenarios/700/alpha-expect-fails.scn"],
                    "prod": ["crates/gx-core/src/exec.rs"],
                }
            },
            ls_tree_by_base={"BASE": ["crates/gx-core/src/exec.rs"]},
        )
        rc_ok, _, _, _ = self.run_cli(
            ["--base", "BASE", "--strict"],
            git_red,
            ledger_res=done(0, stdout="scenarios/700/alpha-expect-fails.scn\tfail\texpectation\tline 10: differs\n"),
        )
        self.assertEqual(rc_ok, 0)

        # unrevertable: --strict exits 0.
        rc_unrev, _, _, _ = self.run_cli(
            ["--base", "BASE", "--strict"],
            git_red,
            build_res=done(101, stderr=read_fixture("build_error.txt")),
        )
        self.assertEqual(rc_unrev, 0)

        # SKIP (no new/changed scenario): --strict exits 0.
        git_no_scn = FakeGit({("BASE", "HEAD"): {"scenarios": [], "prod": ["crates/gx-core/src/exec.rs"]}})
        rc_skip1, _, _, _ = self.run_cli(["--base", "BASE", "--strict"], git_no_scn)
        self.assertEqual(rc_skip1, 0)

        # SKIP (scenario-only, no production change): --strict exits 0.
        git_no_prod = FakeGit({("BASE", "HEAD"): {"scenarios": ["scenarios/700/a.scn"], "prod": []}})
        rc_skip2, _, _, _ = self.run_cli(["--base", "BASE", "--strict"], git_no_prod)
        self.assertEqual(rc_skip2, 0)



MUTANT_DIFF = """\
diff --git a/crates/gx-scenario/src/run/engine/mutant/cr2_x.rs b/crates/gx-scenario/src/run/engine/mutant/cr2_x.rs
--- a/crates/gx-scenario/src/run/engine/mutant/cr2_x.rs
+++ b/crates/gx-scenario/src/run/engine/mutant/cr2_x.rs
@@ -10,3 +10,5 @@ group! {
     ShuffleIgnored,
+    /// A clash keeps the revealed card on top (CR 701.30a).
+    ClashKeepsTop,
     ClashBottomIgnored,
"""


class Guard(unittest.TestCase):
    """The guard: each added scenario is red on the base engine or killed by a mutant of the change."""

    def setUp(self):
        self.root = scratch()
        self.addCleanup(shutil.rmtree, self.root, True)

    def run_cli(self, argv, fake_git, ledger_out="", kills=None):
        """`kills`: {mutant name: [scenario paths it fails on an expectation]}; other names exit 2."""
        kills = kills or {}

        def mutant(binary, tree, name, scenarios):
            if name not in kills:
                return done(2, stderr=f"gx-ledger: no mutant row names {name!r}")
            out = "".join(
                f"{sc}\tfail\texpectation\tline 9: differs\n" if sc in kills[name] else f"{sc}\tpass\t-\t-\n"
                for sc in scenarios
            )
            return done(0, out)

        buf = io.StringIO()
        build_mock = mock.Mock(return_value=done(0))
        mutant_mock = mock.Mock(side_effect=mutant)
        with (
            mock.patch.object(redfirst, "run_git", side_effect=fake_git),
            mock.patch.object(redfirst, "run_build", build_mock),
            mock.patch.object(redfirst, "run_ledger", mock.Mock(return_value=done(0, ledger_out))),
            mock.patch.object(redfirst, "run_mutant", mutant_mock),
            contextlib.redirect_stdout(buf),
        ):
            rc = redfirst.main(["--root", self.root, *argv])
        return rc, buf.getvalue(), build_mock, mutant_mock

    def test_candidates_put_added_names_first(self):
        git = FakeGit({("BASE", "HEAD"): {"mutant_diff": MUTANT_DIFF}})
        with mock.patch.object(redfirst, "run_git", side_effect=git):
            names = redfirst.mutant_candidates("BASE", "HEAD", self.root)
        self.assertEqual(names, ["ClashKeepsTop", "ClashBottomIgnored", "ShuffleIgnored"])

    def test_red_or_killed_new_scenarios_pass_strict(self):
        red, vac = "scenarios/701/clash-red.scn", "scenarios/701/clash-kept.scn"
        git = FakeGit({("BASE", "HEAD"): {
            "scenarios": [red, vac], "added": [red, vac],
            "prod": ["crates/gx-core/src/exec.rs"], "mutant_diff": MUTANT_DIFF,
        }}, ls_tree_by_base={"BASE": ["crates/gx-core/src/exec.rs"]})
        base = f"{red}\tfail\texpectation\tline 4: differs\n{vac}\tpass\t-\t-\n"
        json_path = os.path.join(self.root, "out.json")
        rc, out, build_m, mutant_m = self.run_cli(
            ["--base", "BASE", "--strict", "--json", json_path], git, base, {"ClashKeepsTop": [vac]})
        self.assertEqual(rc, 0)
        self.assertEqual(build_m.call_count, 2)  # head, then the reverted base
        self.assertEqual(
            out.strip().splitlines()[-1],
            "red-first: GUARD 2 of 2 new scenarios guarded (1 red on base, 1 killed by a mutant "
            "of this change, 0 unrevertable); verdict ok",
        )
        with open(json_path, encoding="utf-8") as fh:
            g = json.load(fh)["guard"]
        self.assertEqual([(r["guard"], r["mutant"]) for r in g["rows"]], [("mutant", "ClashKeepsTop"), ("red", "-")])

    def test_vacuous_new_scenario_fails_strict_even_with_a_red_one(self):
        red, vac = "scenarios/701/clash-red.scn", "scenarios/701/clash-kept.scn"
        git = FakeGit({("BASE", "HEAD"): {
            "scenarios": [red, vac], "added": [red, vac], "prod": ["crates/gx-core/src/exec.rs"],
        }}, ls_tree_by_base={"BASE": ["crates/gx-core/src/exec.rs"]})
        base = f"{red}\tfail\texpectation\tline 4: differs\n{vac}\tpass\t-\t-\n"
        rc, out, build_m, mutant_m = self.run_cli(["--base", "BASE", "--strict"], git, base)
        self.assertEqual(rc, 1)
        self.assertEqual(build_m.call_count, 1)  # no candidate: no head build
        mutant_m.assert_not_called()
        self.assertIn("verdict unguarded; unguarded: scenarios/701/clash-kept.scn (the change names no mutant)",
                      out)
        rc_report, _, _, _ = self.run_cli(["--base", "BASE"], git, base)
        self.assertEqual(rc_report, 0)

    def test_scenario_only_change_needs_a_kill(self):
        new = "scenarios/701/clash-kept.scn"
        git = FakeGit({("BASE", "HEAD"): {
            "scenarios": [new], "added": [new], "prod": [], "mutant_diff": MUTANT_DIFF,
        }})
        rc, out, _, mutant_m = self.run_cli(["--base", "BASE", "--strict"], git, kills={"ClashKeepsTop": [new]})
        self.assertEqual(rc, 0)
        self.assertTrue(out.startswith("red-first: SKIP no production change"))
        self.assertIn("1 killed by a mutant of this change", out)
        rc, out, _, _ = self.run_cli(["--base", "BASE", "--strict"], git, kills={"Other": [new]})
        self.assertEqual(rc, 1)
        self.assertIn("unguarded: scenarios/701/clash-kept.scn", out)

    def test_history_runs_no_guard(self):
        new = "scenarios/701/clash-kept.scn"
        git = FakeGit({("P", "C"): {"scenarios": [new], "added": [new], "prod": []}}, history_lines="C P\n")
        rc, out, build_m, _ = self.run_cli(["--history", "1", "--strict"], git)
        self.assertEqual(rc, 0)
        self.assertNotIn("GUARD", out)
        build_m.assert_not_called()


if __name__ == "__main__":
    unittest.main()
