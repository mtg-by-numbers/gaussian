"""Unit tests for tools/cards/audit_next.py on a synthetic release (invented ids, no card text)."""

import gzip
import io
import json
from contextlib import redirect_stdout
from pathlib import Path
import re
import sys
import tempfile
import tomllib
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import audit_next as an  # noqa: E402

A, B, C, D = (f"{i:08x}-0000-4000-8000-000000000000" for i in range(1, 5))


class AuditNext(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        r = self.dir = Path(self.tmp.name)
        with gzip.open(r / "oracle-source.jsonl.gz", "wt") as f:
            for i in (A, B, C, D):
                f.write(json.dumps({"oracle_id": i, "layout": "normal", "name": i[:8], "type_line": "Thing", "oracle_text": "glorp"}) + "\n")
        with gzip.open(r / "faces.jsonl.gz", "wt") as f:
            f.write(json.dumps({"identity": {"provider_id": A, "face_index": 0}, "readings": [{"card": {"kind": "Glorp", "empty": []}}]}) + "\n")
        (r / "on.ids").write_text("\n".join((A, B, C, D)) + "\n")
        (r / "scn").mkdir()
        # A is brought into a game; B is defined and never used, which proves nothing of it.
        (r / "scn" / "a.scn").write_text(f'def "One" oracle {A}\ndef "Two" oracle {B}\ncard p1 hand "One" as @a\n')
        (r / "out.json").write_text(json.dumps({"passed": {}, "failed": {C: ["case.one"]}}))

    def run_tool(self, *args):
        out = io.StringIO()
        with redirect_stdout(out):
            an.main([*args[:1], *args[1:], "--ledger", str(self.dir / "ledger.tsv"), "--release", str(self.dir), "--compiled",
                     str(self.dir / "on.ids"), "--scenarios", str(self.dir / "scn"), "--outside", str(self.dir / "out.json")])
        return out.getvalue()

    def order(self):
        return [json.loads(x)["id"] for x in self.run_tool("next", "9").splitlines()]

    def test_a_failed_case_comes_first_and_a_played_card_last(self):
        self.assertEqual(self.order(), [C, B, D, A])

    def test_only_a_right_verdict_of_this_version_takes_a_card_off_the_list(self):
        v = self.dir / "v.tsv"
        v.write_text(f"{D}\tread\tnothing played\n{A}\tright\tplayed\n{B}\tunsure\twhich of two\n{C}\twrong #7\tproven\n")
        self.run_tool("add", str(v), "--commit", "abc")
        self.assertEqual(self.order(), [C, B])
        ledger = self.dir / "ledger.tsv"
        ledger.write_text(re.sub(r"(?m)^([^\t]+)\t\d+", r"\1\t0", ledger.read_text()))
        self.assertIn(A, self.order(), "the checklist grew since")

    def test_a_bad_verdict_writes_nothing(self):
        v = self.dir / "v.tsv"
        for bad in (f"{A}\tfine\tx\n", f"{A}\twrong\tno issue\n", f"{A}\tright\t\n", ""):
            v.write_text(bad)
            with self.assertRaises(SystemExit):
                self.run_tool("add", str(v), "--commit", "abc")
        self.assertFalse((self.dir / "ledger.tsv").exists())

    def test_show_prints_the_tree_without_empty_members(self):
        self.assertEqual(self.run_tool("show", A[:8]), f'{A} 0 [{{"kind":"Glorp"}}]\n')

    def test_every_item_of_the_checklist_can_be_asked(self):
        items = tomllib.loads(an.CHECKLIST.read_text())["item"]
        self.assertEqual(len({i["id"] for i in items}), len(items))
        self.assertLessEqual(len(items), 40, "merge items that ask the same thing")
        for i in items:
            re.compile(i["applies"])
            self.assertTrue(i["ask"].endswith("?") or "?" in i["ask"], i["id"])


if __name__ == "__main__":
    unittest.main()
