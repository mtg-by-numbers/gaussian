"""docs/policy-cost.md follows docs/hld/spec/bench-policy-cost.json (tools/bench/policy_cost_page.py).

  python3 -m unittest tools/bench/test_policy_cost_page.py
"""
import json
import os
import sys
import tempfile
import unittest
import unittest.mock

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import manifest  # noqa: E402
import policy_cost_page as pcp  # noqa: E402


class PolicyCostPage(unittest.TestCase):
    def test_committed_page_figure_and_rows_match_the_json(self):
        self.assertIsNone(pcp.check())

    def test_a_typed_number_on_the_page_fails_the_check(self):
        with tempfile.TemporaryDirectory() as tmp:
            page = os.path.join(tmp, "policy-cost.md")
            text = open(pcp.PAGE, encoding="utf-8").read().replace("6,265", "6,266", 1)
            open(page, "w", encoding="utf-8").write(text)
            with unittest.mock.patch.object(pcp, "PAGE", page):
                self.assertIn("disagrees with docs/hld/spec/bench-policy-cost.json", pcp.check())

    def test_a_new_run_moves_every_quoted_number(self):
        doc = json.load(open(pcp.SPEC, encoding="utf-8"))
        for s in doc["summary"]:
            if s["policy"] == "random":
                s["ir_per_decision"] = 901.0
        with tempfile.TemporaryDirectory() as tmp:
            spec = os.path.join(tmp, "p.json")
            json.dump(doc, open(spec, "w"))
            manifest.begin()
            with unittest.mock.patch.object(pcp, "SPEC", spec):
                text, _ = pcp.generate()
        page = text[pcp.PAGE]
        self.assertIn("costs 901 instructions for `random`", page)
        self.assertNotIn("833 instructions", page)

    def test_every_block_the_generator_writes_is_on_the_page(self):
        page = open(pcp.PAGE, encoding="utf-8").read()
        for name in pcp.blocks(manifest.load(pcp.SPEC)):
            self.assertIn(f"<!-- gen:{name} -->", page)

    def test_publish_refuses_a_run_without_a_full_commit(self):
        doc = json.load(open(pcp.SPEC, encoding="utf-8"))
        doc["env"]["commit"] = "725f87f79c"
        with tempfile.TemporaryDirectory() as tmp:
            run = os.path.join(tmp, "run.json")
            json.dump(doc, open(run, "w"))
            with self.assertRaises(SystemExit):
                pcp.publish(run)


if __name__ == "__main__":
    unittest.main()
