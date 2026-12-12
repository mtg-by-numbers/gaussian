"""Tests for tools/orch/id_clash.py on recorded pull request diffs (no network).

  python3 -m unittest tools/orch/test_id_clash.py
"""
import json
import os
import sys
import shutil
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import id_clash  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
TALLY = "crates/gx-prog/src/spell/tally.rs"
NEEDS = "crates/gx-prog/src/filter/needs.rs"


def diff(path, *consts):
    body = "".join(f"+pub const {n}: {t} = {v};\n" for n, t, v in consts)
    return (f"diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n"
            f"@@ -10,0 +11,{len(consts)} @@\n{body}")


class IdClash(unittest.TestCase):
    def test_values(self):
        self.assertEqual(id_clash.value("1 << 9"), 512)
        self.assertEqual(id_clash.value("0x7F71"), 0x7F71)
        self.assertEqual(id_clash.value("17"), 17)
        self.assertIsNone(id_clash.value("FIRST + 3"))

    def test_added_ids_only_in_registry_files(self):
        d = diff(TALLY, ("CRIMES", "u16", 17)) + diff("crates/x/src/a.rs", ("Y", "u16", 17))
        self.assertEqual(id_clash.added_ids(d), {("turn-tally", 17)})

    def fixture(self, prs, diffs):
        scratch = os.path.join(ROOT, ".spike", "id-clash-test")
        os.makedirs(scratch, exist_ok=True)
        tmp = tempfile.mkdtemp(prefix="idc-", dir=scratch)
        self.addCleanup(shutil.rmtree, tmp)
        json.dump(prs, open(os.path.join(tmp, "list.json"), "w"))
        for n, text in diffs.items():
            open(os.path.join(tmp, f"{n}.diff"), "w").write(text)
        return tmp

    def test_clash_found_and_budget(self):
        prs = [
            {"number": 4572, "headRefName": "a", "files": [{"path": TALLY}]},
            {"number": 3501, "headRefName": "me", "files": [{"path": TALLY}]},
            {"number": 9, "headRefName": "b", "files": [{"path": "README.md"}]},
            {"number": 10, "headRefName": "c", "files": [{"path": NEEDS}]},
        ]
        fx = self.fixture(prs, {
            4572: diff(TALLY, ("CRIMES", "u16", 17)),
            10: diff(NEEDS, ("NEW", "u16", "1 << 4")),
        })
        mine = id_clash.added_ids(diff(TALLY, ("DESCENDED", "u16", 17)) + diff(NEEDS, ("Z", "u16", "1 << 5")))
        got = [(n, sorted(mine & id_clash.added_ids(d))) for n, d in id_clash.others(fx, "me")]
        self.assertEqual(got, [(4572, [("turn-tally", 17)]), (10, [])])

    def test_bad_list_is_silent(self):
        fx = self.fixture([], {})
        open(os.path.join(fx, "list.json"), "w").write("not json")
        self.assertEqual(list(id_clash.others(fx, "me")), [])


if __name__ == "__main__":
    unittest.main()
