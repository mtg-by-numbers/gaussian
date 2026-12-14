"""Tests for tools/xengine/fuzz/poolnow.py (the pool of the build in use; #5105).

    python3 -I tools/xengine/fuzz/test_poolnow.py
"""
import contextlib, io, json, sys, tempfile, unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import poolnow  # noqa: E402

HEAD = "oracle_id\tname\tfaces\tno_cost\ttypes"
LAND = 256


def _id(n):
    return f"00000000-0000-0000-0000-{n:012d}"


# (id, stand-in name, faces, no_cost, types)
ROWS = [(1, "Alpha", 1, 0, 8), (2, "Beta", 1, 0, 32), (3, "Gamma", 2, 0, 8),
        (4, "Delta", 1, 1, 8), (5, "Epsilon", 1, 1, LAND), (6, "Zeta", 1, 0, 8)]
REFUSED = ["Beta"]


def facts_text(rows=ROWS):
    return "\n".join([HEAD] + [f"{_id(i)}\t{n}\t{f}\t{c}\t{t}" for i, n, f, c, t in rows]) + "\n"


def check_text(refused=REFUSED):
    return "".join(f"all\t{n}\tno\n" for n in refused)


class Derive(unittest.TestCase):
    def test_pool_is_common_one_face_castable(self):
        r = poolnow.derive(facts_text(), check_text())
        # Beta refused by the partner, Gamma has two faces, Delta has no cost and is no land
        self.assertEqual(r["ids"], [_id(1), _id(5), _id(6)])
        self.assertEqual((r["cards"], r["refused"], r["common"], r["two_face"], r["pool"]), (6, 1, 5, 1, 3))

    def test_a_card_the_partner_takes_now_enters_with_no_old_list(self):
        r = poolnow.derive(facts_text(), check_text([]), allow_empty_refusals=True)
        self.assertIn(_id(2), r["ids"])

    def test_broken_answers_refuse(self):
        with self.assertRaises(ValueError):
            poolnow.derive(facts_text([]), check_text())
        with self.assertRaises(ValueError):
            poolnow.derive(facts_text(), "")  # no refusals at all: the partner did not answer


class Stamp(unittest.TestCase):
    def setUp(self):
        self.d = tempfile.TemporaryDirectory()
        self.pool = Path(self.d.name) / "pool"
        facts, chk = Path(self.d.name) / "f.tsv", Path(self.d.name) / "c.tsv"
        facts.write_text(facts_text()), chk.write_text(check_text())
        self.args = ["build", "--facts", str(facts), "--check", str(chk), "--build", "abc1234567", "--out", str(self.pool)]

    def tearDown(self):
        self.d.cleanup()

    def run_main(self, argv):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = poolnow.main(argv)
        return code, out.getvalue(), err.getvalue()

    def test_build_prints_build_and_count_and_writes_stamp(self):
        code, out, _ = self.run_main(self.args)
        self.assertEqual(code, 0)
        self.assertIn("build abc1234567", out)
        self.assertIn("pool 3", out)
        stamp = json.loads((self.pool / "STAMP.json").read_text())
        self.assertEqual((stamp["build"], stamp["pool"], stamp["two_face"]), ("abc1234567", 3, 1))
        self.assertEqual((self.pool / "ids.txt").read_text().split(), [_id(1), _id(5), _id(6)])
        self.assertNotIn("Alpha", (self.pool / "STAMP.json").read_text())  # counts and hashes, never names

    def test_check_passes_on_the_same_build(self):
        self.run_main(self.args)
        code, out, _ = self.run_main(["check", "--pool", str(self.pool), "--build", "abc1234567"])
        self.assertEqual(code, 0)
        self.assertIn("pool 3", out)

    def test_check_refuses_a_pool_of_an_older_build(self):
        self.run_main(self.args)
        code, _, err = self.run_main(["check", "--pool", str(self.pool), "--build", "def7654321"])
        self.assertEqual(code, 1)
        self.assertIn("old", err)
        self.assertIn("abc1234567", err)

    def test_check_refuses_a_pool_whose_ids_changed_after_the_stamp(self):
        self.run_main(self.args)
        (self.pool / "ids.txt").write_text(_id(1) + "\n")
        code, _, err = self.run_main(["check", "--pool", str(self.pool), "--build", "abc1234567"])
        self.assertEqual(code, 1)
        self.assertIn("hash", err)

    def test_check_refuses_a_pool_with_no_stamp(self):
        self.pool.mkdir()
        (self.pool / "ids.txt").write_text(_id(1) + "\n")
        code, _, err = self.run_main(["check", "--pool", str(self.pool), "--build", "abc1234567"])
        self.assertEqual(code, 1)
        self.assertIn("no stamp", err)

    def test_a_failed_build_leaves_the_old_pool_alone(self):
        self.run_main(self.args)
        before = (self.pool / "ids.txt").read_text()
        bad = Path(self.d.name) / "empty.tsv"
        bad.write_text("")
        code, _, _ = self.run_main(["build", "--facts", str(bad), "--check", self.args[4], "--build", "new", "--out", str(self.pool)])
        self.assertEqual(code, 1)
        self.assertEqual((self.pool / "ids.txt").read_text(), before)


class Label(unittest.TestCase):
    def test_unsupported_report_names_its_build_and_marks_an_old_one(self):
        self.assertEqual(poolnow.unsupported_label(7, "aaa", "aaa"), "7 unsupported (build aaa)")
        self.assertEqual(poolnow.unsupported_label(7, "aaa", "bbb"), "7 unsupported (build aaa, old: build in use bbb)")


if __name__ == "__main__":
    unittest.main()
