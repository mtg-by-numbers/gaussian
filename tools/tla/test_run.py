"""Tests of tools/tla/run.py that need no Java: the parser, the verdicts, and that
the seed and mutation tables still match the spec's text."""
import contextlib
import io
import os
import re
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import run  # noqa: E402

CLEAN = """Model checking completed. No error has been found.
  Estimates of the probability that TLC did not check all reachable states
813246 states generated, 647628 distinct states found, 0 states left on queue.
The depth of the complete state graph search is 231.
Finished in 02min 07s at (2026-12-21 03:55:17)
"""

BROKEN = """Error: Invariant LeaveOnce is violated.
Error: The behavior up to this point is:
State 1: <Initial predicate>
/\\ over = FALSE

State 2: <M_SetDecision line 96, col 3 to line 101, col 50 of module MC>
/\\ over = FALSE

State 3: <M_Keep line 103, col 11 to line 103, col 46 of module MC>
/\\ over = FALSE

8332 states generated, 6375 distinct states found, 1211 states left on queue.
The depth of the complete state graph search is 25.
"""

DEADLOCK = """Error: Deadlock reached.
Error: The behavior up to this point is:
State 1: <Initial predicate>
State 2: <M_SetDecision line 96, col 3 to line 101, col 50 of module MC>
13771 states generated, 10774 distinct states found, 1808 states left on queue.
"""

TEMPORAL = """Error: Temporal properties were violated.
Error: The following behavior constitutes a counter-example:
State 1: <Initial predicate>
State 2: <M_PushTurn line 120, col 18 to line 120, col 74 of module MC>
Back to state 2: <M_PopTurn line 123, col 18 to line 123, col 51 of module MC>
100 states generated, 90 distinct states found, 0 states left on queue.
"""

COVER = """<MCInit line 61, col 1 to line 61, col 6 of module MC>: 1:1
<M_Keep line 103, col 1 to line 103, col 46 of module MC>: 2:3
<M_Pick line 125, col 1 to line 125, col 46 of module MC>: 0:0
<M_Keep line 103, col 1 to line 103, col 46 of module MC>: 7:12
<M_Put line 247, col 1 to line 247, col 5 of module MC (249 5 253 43)>: 2457:3096
<Init line 182, col 1 to line 182, col 4 of module Control>: 1:1
"""


class Parse(unittest.TestCase):
    def test_a_clean_run_has_its_counts_and_depth(self):
        r = run.parse(CLEAN)
        self.assertEqual((r["generated"], r["distinct"], r["depth"]), (813246, 647628, 231))
        self.assertTrue(r["clean"])
        self.assertIsNone(r["broken"])
        self.assertIsNone(r["trace"])

    def test_a_broken_invariant_is_named_with_its_trace_length(self):
        r = run.parse(BROKEN)
        self.assertEqual((r["broken"], r["trace"], r["distinct"]), ("LeaveOnce", 3, 6375))
        self.assertFalse(r["clean"])

    def test_a_deadlock_and_a_temporal_violation_are_named(self):
        self.assertEqual(run.parse(DEADLOCK)["broken"], "Deadlock")
        self.assertIsNone(run.parse(DEADLOCK)["depth"])
        self.assertEqual(run.parse(TEMPORAL)["broken"], "Temporal")
        named = TEMPORAL.replace("Temporal properties were violated", "Temporal property Progress was violated")
        self.assertEqual(run.parse(named)["broken"], "Progress")

    def test_output_with_no_counts_parses_to_nothing(self):
        r = run.parse("Error: TLC found an error in the configuration file at line 5\n")
        self.assertEqual((r["generated"], r["broken"], r["clean"]), (None, None, False))

    def test_coverage_keeps_the_last_report_of_each_action_of_the_model(self):
        self.assertEqual(run.coverage(COVER), {"MCInit": (1, 1), "M_Keep": (7, 12), "M_Pick": (0, 0), "M_Put": (2457, 3096)})
        self.assertIn("never fired: M_Pick", run.render_coverage(run.coverage(COVER)))

    def test_the_properties_of_a_config_are_read(self):
        cfg = "SPECIFICATION Spec\nPROPERTIES\n  Progress  \\* P-PROG\n  HandlersFinish\nINVARIANTS\n  TypeOK\n"
        self.assertEqual(run.temporal(cfg), ["Progress", "HandlersFinish"])
        self.assertEqual(run.temporal("INIT MCInit\nNEXT Next\n"), [])


class Verdict(unittest.TestCase):
    def test_a_check_passes_only_when_tlc_found_no_error(self):
        self.assertEqual(run.verdict("check", run.parse(CLEAN), ()), ("pass", True))
        self.assertEqual(run.verdict("check", run.parse(BROKEN), ()), ("FAIL", False))
        self.assertEqual(run.verdict("check", run.parse("java: not found\n"), ()), ("FAIL", False))

    def test_a_seed_is_caught_only_by_a_listed_invariant(self):
        r = run.parse(BROKEN)
        self.assertEqual(run.verdict("seed", r, ("LeaveOnce",)), ("caught", True))
        self.assertEqual(run.verdict("seed", r, ("Options",)), ("caught, not as listed", False))
        self.assertEqual(run.verdict("seed", run.parse(CLEAN), ("LeaveOnce",)), ("NOT CAUGHT", False))
        self.assertEqual(run.verdict("seed", run.parse(""), ("LeaveOnce",)), ("ERROR", False))

    def test_a_temporal_violation_counts_for_a_listed_property_of_the_config(self):
        r = run.parse(TEMPORAL)
        self.assertEqual(run.verdict("mutation", r, ("Progress",), ["Progress"]), ("caught", True))
        self.assertEqual(run.verdict("mutation", r, ("Progress",), []), ("caught, not as listed", False))
        self.assertEqual(run.verdict("mutation", run.parse(DEADLOCK), ("Deadlock",)), ("caught", True))


class Tables(unittest.TestCase):
    def spec(self, name):
        return (run.SPEC / name).read_text()

    def test_every_seed_is_a_defect_the_spec_reads_and_the_reverse(self):
        read = set()
        for module in run.MODULES:
            read |= set(re.findall(r'Def\("([a-z0-9-]+)"\)', self.spec(module)))
        self.assertEqual(read, {name for name, _source, _expected in run.SEEDS})

    def test_every_expected_name_is_an_invariant_or_a_property_of_its_config(self):
        named = {}
        for cfg in ("MC.cfg", "MC-b3.cfg", "MC-order.cfg", "MC-live.cfg", "MC-wide.cfg"):
            named[cfg] = set(re.findall(r"^\s+(\w+)\s*$", self.spec(cfg), re.M)) | {"Deadlock"}
        for name, _source, expected in run.SEEDS:
            self.assertTrue(set(expected) <= named["MC.cfg"], name)
        for name, _prop, _module, _old, _new, cfg, expected in run.MUTATIONS:
            self.assertTrue(set(expected) <= named[cfg], name)
        self.assertEqual(named["MC.cfg"], named["MC-wide.cfg"])
        self.assertEqual(named["MC.cfg"], named["MC-b3.cfg"])
        self.assertEqual(named["MC.cfg"], named["MC-order.cfg"])

    def test_every_mutation_edits_one_line_of_the_spec(self):
        for name, _prop, module, old, new, _cfg, _expected in run.MUTATIONS:
            text = self.spec(module)
            self.assertEqual(text.count(old), 1, name)
            self.assertNotEqual(run.mutated(text, old, new), text, name)

    def test_every_property_has_a_mutation(self):
        props = {prop for _name, prop, *_rest in run.MUTATIONS}
        self.assertEqual(props, {"P-PRIO", "P-SBA", "P-TRIG", "P-REPL", "P-LEAVE", "P-OPT", "P-WF", "P-PROG"})

    def test_a_seeded_config_turns_one_defect_on(self):
        cfg = run.seeded(self.spec("MC.cfg"), "stale-seat-leaves")
        self.assertIn('Defects = {"stale-seat-leaves"}', cfg)
        with self.assertRaises(ValueError):
            run.seeded(cfg, "game-goes-on")

    def test_the_plan_runs_the_base_check_first_and_filters_by_name(self):
        args = run.argparse.Namespace(wide=True, liveness=True, mutations=True, only=None)
        names = [r[0] for r in run.plan(args)]
        self.assertEqual(names[:5], ["base", "deep", "order", "wide", "liveness"])
        self.assertEqual(len(names), 5 + len(run.SEEDS) + len(run.MUTATIONS))
        args.only = ["seed game"]
        self.assertEqual([r[0] for r in run.plan(args)], ["seed game-goes-on"])

    def test_a_name_no_run_has_is_an_error_not_a_pass(self):
        with contextlib.redirect_stderr(io.StringIO()) as err:
            self.assertEqual(run.main(["--only", "no-such-run"]), 2)
        self.assertIn("no-such-run", err.getvalue())

    def test_the_table_has_one_line_per_run(self):
        rows = [run.row("base", run.parse(CLEAN), 127.4, "pass"), run.row("seed x", run.parse(BROKEN), 3.2, "caught")]
        lines = run.render(rows).splitlines()
        self.assertEqual(len(lines), 3)
        self.assertEqual(lines[1].split(), ["base", "813246", "647628", "231", "127s", "pass", "-", "-"])
        self.assertEqual(lines[2].split()[-3:], ["caught", "LeaveOnce", "3"])


if __name__ == "__main__":
    unittest.main()
