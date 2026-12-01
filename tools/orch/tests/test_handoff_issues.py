"""Tests for the handoff issue filer (tools/orch/handoff_issues.py), on sample handoffs. No gh.

    python3 -m unittest tools/orch/tests/test_handoff_issues.py
"""
import io
import json
import os
import sys
import unittest
from contextlib import redirect_stdout
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.dirname(HERE))
import handoff_issues as h  # noqa: E402

FIX = os.path.join(HERE, "fixtures")


def sample(name, lane=None):
    with open(os.path.join(FIX, name)) as f:
        return h.parse(f.read(), lane or name.split(".")[0])


def known():
    with open(os.path.join(FIX, "open-issues.json")) as f:
        return json.load(f)


class Parse(unittest.TestCase):
    def test_exact_items_only(self):
        items = sample("handoff-exact.md")
        self.assertEqual([i.title for i in items], ["Wire the rule hook for static restrictions", "Delayed routines cannot name an object"])
        self.assertEqual(items[0].ids, ["508.1d", "509.1c"])
        self.assertEqual([i.status for i in items], ["ready", "needs-spec"])
        self.assertIn("forward it in the wrapper", items[0].body)

    def test_exact_fix_inferred(self):
        text = "- ISSUE: Add the thing | ids: 1.1\n  Fix: edit `a/b.rs` to add it.\n"
        self.assertEqual(h.parse(text, "x")[0].status, "ready")

    def test_free_form_sections(self):
        items = sample("handoff-free.md")
        titles = [i.title for i in items]
        self.assertEqual(len(items), 4, titles)
        self.assertTrue(titles[0].startswith("CR 610.3 610.3a: "), titles[0])
        self.assertEqual(items[0].status, "ready")  # names a fix and a file
        self.assertEqual(items[1].ids, ["611.2b", "611.2d"])
        self.assertEqual(items[2].ids, [])
        self.assertEqual(items[2].status, "ready")
        self.assertEqual(items[3].ids, ["120.3g"])
        self.assertEqual(items[3].status, "needs-spec")

    def test_nothing_outside_sections(self):
        for i in sample("handoff-free.md"):
            self.assertNotIn("777.7", i.ids)
            self.assertNotIn("888.8", i.ids)

    def test_junk_is_skipped(self):
        self.assertEqual(sample("handoff-junk.md"), [])

    def test_no_sections(self):
        self.assertEqual(h.parse("# x\n\nMoved: 1.1\n", "x"), [])

    def test_rule_ids(self):
        self.assertEqual(h.rule_ids("see 508.1d, 508.1d and 603.2a-c; line 420, v1.2.3 and run/engine/x.rs:12"), ["508.1d", "603.2a"])

    def test_titles(self):
        self.assertEqual(h.title_of("610.3, 610.3a-d: a thing is wrong. More.", ["610.3"]), "CR 610.3: a thing is wrong")
        self.assertEqual(h.title_of("Day and night (502.2, 702.145 and a-g). Missing: x.", ["502.2"]), "CR 502.2: Day and night")
        self.assertEqual(h.title_of("Counter names. The table is short.", [], "lane"), "lane: Counter names")
        t = h.title_of("x " * 100, [])
        self.assertLessEqual(len(t), 90)


class Dedupe(unittest.TestCase):
    def test_title_and_ids(self):
        items = sample("handoff-free.md")
        take, skip = h.plan(items, known())
        why = {i.title.split(":")[0]: w for i, w in skip}
        self.assertEqual(len(take), 2)
        self.assertEqual(len(skip), 2)
        reasons = " | ".join(w for _, w in skip)
        self.assertIn("duplicate of #11", reasons)
        self.assertIn("duplicate of #12", reasons)
        self.assertTrue(why)

    def test_repeats_within_a_run(self):
        a, b = sample("handoff-exact.md"), sample("handoff-exact.md", "lane-z")
        take, skip = h.plan(a + b, [])
        self.assertEqual(len(take), 2)
        self.assertEqual(len(skip), 2)

    def test_similar(self):
        self.assertTrue(h.similar("CR 1.1: Wire the rule hook for restrictions", "wire the rule hook for static restrictions"))
        self.assertFalse(h.similar("Wire the hook", "Delayed routines cannot name an object"))

    def test_junk_titles(self):
        self.assertIsNotNone(h.junk_title("CR 1.1: short"))
        self.assertIsNotNone(h.junk_title("CR 1.1: cut inside (parens"))
        self.assertIsNone(h.junk_title("CR 1.1: Wire the hook"))


class Cli(unittest.TestCase):
    def run_cli(self, *args):
        out = io.StringIO()
        with redirect_stdout(out):
            rc = h.main(list(args))
        return rc, out.getvalue()

    def test_dry_run_files_nothing(self):
        with mock.patch.object(h.subprocess, "run") as run:
            rc, out = self.run_cli("--issues-json", os.path.join(FIX, "no-issues.json"), os.path.join(FIX, "handoff-exact.md"))
        run.assert_not_called()
        self.assertEqual(rc, 0)
        self.assertIn("would file [ready] Wire the rule hook", out)
        self.assertIn("== total: 2 to file (1 ready, 1 needs-spec)", out)

    def test_apply_files_with_status_label_and_source(self):
        calls = []

        def fake(cmd, **kw):
            calls.append(cmd)
            return mock.Mock(stdout="https://example.test/issues/50\n")

        with mock.patch.object(h.subprocess, "run", fake):
            rc, out = self.run_cli("--apply", "--pr", "handoff-exact=#77", "--issues-json", os.path.join(FIX, "no-issues.json"), os.path.join(FIX, "handoff-exact.md"))
        self.assertEqual(rc, 0)
        self.assertEqual(len(calls), 2)
        first = calls[0]
        self.assertEqual(first[first.index("--label") + 1], "ready")
        body = first[first.index("--body") + 1]
        self.assertIn("Source lane: handoff-exact", body)
        self.assertIn("PR: #77", body)
        self.assertEqual(calls[1][calls[1].index("--label") + 1], "needs-spec")
        self.assertIn("PR: #77", calls[1][calls[1].index("--body") + 1])
        self.assertIn("not numbered yet", h.body_of(sample("handoff-exact.md")[0], None))

    def test_usage(self):
        self.assertEqual(self.run_cli()[0], 2)
        self.assertEqual(self.run_cli("--bogus")[0], 2)


if __name__ == "__main__":
    unittest.main()
