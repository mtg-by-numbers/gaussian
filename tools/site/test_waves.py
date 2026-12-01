#!/usr/bin/env python3
"""The roadmap's Waves section (tools/site/waves.py), on fake API data. Standard library only: no network.

    python3 -m unittest tools/site/test_waves.py
"""
import datetime as dt
import os
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import waves  # noqa: E402

NOW = dt.datetime(2026, 12, 1, 12, 0, tzinfo=dt.timezone.utc)


def ms(n, title, state="open", desc="", due=None):
    return {"number": n, "title": title, "state": state, "description": desc,
            "due_on": f"{due}T00:00:00Z" if due else None}


def iss(n, m=None, state="open", body="", closed_days_ago=None):
    closed = (NOW - dt.timedelta(days=closed_days_ago)).isoformat() if closed_days_ago is not None else None
    return {"number": n, "state": state, "body": body, "closed_at": closed,
            "milestone": {"number": m} if m else None}


def fake():
    milestones = [ms(1, "Foundations", "closed", "The store."), ms(2, "Rules", desc="Rule lanes.", due="2026-12-05"),
                  ms(3, "Keywords", desc="Keyword variants."), ms(4, "Service", desc="Parked until 12-31.", due="2026-12-31")]
    issues = [iss(10, 1, "closed", closed_days_ago=3), iss(11, 1, "closed", closed_days_ago=30),
              iss(20, 2, "closed", closed_days_ago=1), iss(21, 2), iss(22, 2),
              iss(30, 3, body="Depends on #21, #22\nmore"), iss(31, 3),
              iss(40, 4, body="Depends on #30"), iss(50, None)]
    return milestones, issues


class Waves(unittest.TestCase):
    def test_counting(self):
        ws, where, deps = waves.build(*fake())
        self.assertEqual([w["number"] for w in ws], [1, 2, 3, 4, 0])  # the unassigned open issue is a wave last
        self.assertEqual(len(ws), 5)
        self.assertEqual(where[50], 0)

    def test_grouping(self):
        ws, where, deps = waves.build(*fake())
        by = {w["number"]: w for w in ws}
        self.assertEqual(by[1]["closed"], [10, 11])
        self.assertEqual((by[2]["open"], by[2]["closed"]), ([21, 22], [20]))
        self.assertEqual(by[3]["open"], [30, 31])
        self.assertTrue(by[4]["parked"] and not by[2]["parked"])
        self.assertEqual(by[2]["due"], "2026-12-05")

    def test_depends_lines(self):
        self.assertEqual(waves.depends("x\nDepends on #3, #4 and #5\nDepends on #3"), [3, 4, 5])
        self.assertEqual(waves.depends("we depend on nothing, see #9"), [])
        self.assertEqual(waves.depends(None), [])

    def test_wave_edges_cross_only(self):
        ws, where, deps = waves.build(*fake())
        wedges, pairs = waves.wave_edges(where, deps)
        self.assertEqual(wedges, [(3, 2), (4, 3)])  # 3 depends on 2, 4 on 3
        self.assertEqual(pairs, [(30, 21), (30, 22), (40, 30)])
        same = waves.wave_edges({1: 2, 2: 2}, {1: [2]})
        self.assertEqual(same, ([], []))

    def test_rate_counts_the_window(self):
        _, issues = fake()
        self.assertAlmostEqual(waves.rate_of(issues, NOW), 2 / 7)  # #10 and #20; #11 is outside

    def test_projection(self):
        ws, where, deps = waves.build(*fake())
        wedges, _ = waves.wave_edges(where, deps)
        fin, seq, cycle = waves.project(ws, wedges, 2.0, NOW)
        self.assertEqual(seq[:4], [1, 2, 3, 4])
        self.assertIsNone(fin[1])  # a closed wave has no finish
        self.assertEqual(fin[2], NOW + dt.timedelta(days=1))   # 2 open at 2 a day
        self.assertEqual(fin[3], NOW + dt.timedelta(days=2))   # 2 more after its dependency
        # the parked wave waits for its due date, then spends its one issue
        self.assertEqual(fin[4], dt.datetime(2026, 12, 31, tzinfo=dt.timezone.utc) + dt.timedelta(days=0.5))
        self.assertEqual(cycle, [])
        self.assertTrue(all(v is None for v in waves.project(ws, wedges, 0, NOW)[0].values()))

    def test_cycle_safe_order(self):
        ws = [{"number": n} for n in (1, 2, 3)]
        seq, cycle = waves.order(ws, [(1, 2), (2, 1), (3, 3)])
        self.assertEqual(sorted(seq), [1, 2, 3])
        self.assertEqual(cycle, [1, 2])
        self.assertEqual(waves.order(ws, [(3, 1)]), ([1, 2, 3], []))  # a dependency first, then milestone order
        self.assertEqual(waves.order(ws, [(1, 3)]), ([2, 3, 1], []))

    def test_cycle_reaches_the_page(self):
        ms_, iss_ = fake()
        iss_[5]["body"] = "Depends on #21\nDepends on #40"  # 30 -> 21 and 30 -> 40; 40 -> 30: a cycle 3 <-> 4
        text = waves.section(NOW, "t", lambda tok: (ms_, iss_, 7))
        self.assertIn("dependency cycle", text)

    def test_mermaid(self):
        ws, where, deps = waves.build(*fake())
        wedges, pairs = waves.wave_edges(where, deps)
        fin, _, _ = waves.project(ws, wedges, 2.0, NOW)
        m = waves.mermaid_waves(ws, wedges, fin)
        self.assertTrue(m.startswith("flowchart LR"))
        self.assertIn("W2 --> W3", m)
        self.assertIn("W3 --> W4", m)
        self.assertIn(":::data", m)    # the closed wave
        self.assertIn(":::engine", m)  # the parked wave
        i = waves.mermaid_issues(ws, pairs, where)
        self.assertIn("I21 --> I30", i)
        self.assertIn('subgraph G3["Keywords"]', i)
        self.assertEqual(waves.mermaid_issues(ws, [], where), "")

    def test_section(self):
        text = waves.section(NOW, "t", lambda tok: (*fake(), 14))
        self.assertIn("5 waves: 1 done, 4 open", text)
        self.assertIn("**estimates**", text)
        self.assertIn("0.3 issues closed a day", text)
        self.assertIn("2.0 pull requests merged a day", text)
        self.assertIn("<summary>Full numbers: every wave, 5 rows</summary>", text)
        self.assertEqual(text.count("```mermaid"), 2)
        self.assertIn("<svg", text)
        self.assertIn("milestone/2?closed=0", text)

    def test_offline_fallback(self):
        def down(tok):
            raise OSError("no network")
        self.assertEqual(waves.section(NOW, "", down), waves.UNAVAILABLE + "\n")
        self.assertIn("unavailable", waves.section(NOW, "", down))
        self.assertIn("no milestones", waves.section(NOW, "t", lambda tok: ([], [], 0)))


if __name__ == "__main__":
    unittest.main()
