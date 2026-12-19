#!/usr/bin/env python3
"""tools/eval/run.py: the stage's four decks reach every process, and an empty panel fails the run.

  python3 -m unittest tools/eval/test_run.py     (or python3 -I on this file)

The binaries are stand-ins: one Python script under the names `pair` and `leaf_screen` that records its
arguments and either exits 1 (a refusal) or writes the smallest result its `--out` names.
"""
import io
import json
import os
import stat
import sys
import tempfile
import tomllib
import unittest
from contextlib import redirect_stdout

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import run  # noqa: E402

FAKE = """#!{python}
import json, os, sys
argv = sys.argv[1:]
with open(os.path.join({log!r}, os.path.basename(sys.argv[0]) + "-" + str(os.getpid())), "w") as f:
    json.dump(argv, f)
if {fail!r}:
    print("refused", file=sys.stderr)
    sys.exit(1)
out = argv[argv.index("--out") + 1]
with open(out, "w") as f:
    if out.endswith(".json"):
        json.dump({{"win_share": {{"mean": 0.25, "lo": 0.1, "hi": 0.4}}, "candidate": "a", "field": "b",
                   "games": 16}}, f)
"""


def stage():
    with open(os.path.join(HERE, "stage.toml"), "rb") as f:
        return tomllib.load(f)


class Run(unittest.TestCase):
    def play(self, fail):
        """run.main over stand-in binaries in a scratch directory: (exit, document, every argv)."""
        old = os.getcwd()
        with tempfile.TemporaryDirectory() as tmp:
            bindir, log = os.path.join(tmp, "bin"), os.path.join(tmp, "log")
            os.makedirs(bindir)
            os.makedirs(log)
            for name in ("pair", "leaf_screen"):
                path = os.path.join(bindir, name)
                with open(path, "w") as f:
                    f.write(FAKE.format(python=sys.executable, log=log, fail=fail))
                os.chmod(path, os.stat(path).st_mode | stat.S_IXUSR)
            os.chdir(tmp)
            try:
                with redirect_stdout(io.StringIO()):
                    code = run.main(["--bin", bindir, "--commit", "x", "--out", "run.json", "--deadline", "60"])
                with open("run.json", encoding="utf-8") as f:
                    doc = json.load(f)
            finally:
                os.chdir(old)
            argvs = []
            for n in sorted(os.listdir(log)):
                with open(os.path.join(log, n), encoding="utf-8") as f:
                    argvs.append(json.load(f))
        return code, doc, argvs

    def test_the_stage_names_four_decks(self):
        self.assertEqual(stage()["decks"], ["001", "002", "004", "005"])

    def test_every_process_gets_the_lists_and_the_four_decks(self):
        code, doc, argvs = self.play(fail=False)
        self.assertEqual(code, 0)
        self.assertEqual(len(argvs), 3)
        for argv in argvs:
            self.assertEqual(argv[argv.index("--lists") + 1], stage()["lists"])
            self.assertEqual(argv[argv.index("--decks") + 1], "001,002,004,005")
        self.assertIsNotNone(doc["pair_hbot"])
        self.assertIsNotNone(doc["pair_champion"])

    def test_every_part_refused_exits_one_and_still_writes_the_document(self):
        code, doc, argvs = self.play(fail=True)
        self.assertEqual(code, 1)
        self.assertEqual(len(argvs), 3)
        self.assertTrue(run.empty(doc))

    def test_the_stage_pairs_two_different_arms(self):
        # Health recheck 12-19 (#6222): `search-tree-100-settle` against `search-tree-100` was the default
        # against itself from D26 (12-05) on, and the job still reported success.
        st = stage()
        self.assertFalse(run.same_arm(st["arm"], st["champion"]), (st["arm"], st["champion"]))

    def test_one_arm_under_two_names_is_refused(self):
        self.assertTrue(run.same_arm("search-tree-100-settle", "search-tree-100"))
        self.assertTrue(run.same_arm("search-tree-100-hbot-settle", "search-tree-100"))
        self.assertFalse(run.same_arm("search-tree-100-nosettle", "search-tree-100"))
        self.assertFalse(run.same_arm("search-tree-100-heuristic", "search-tree-100"))
        self.assertFalse(run.same_arm("hbot", "search-tree-100"))
        with tempfile.TemporaryDirectory() as tmp:
            path = os.path.join(tmp, "stage.toml")
            with open(path, "w") as f:
                f.write('stage = "x"\narm = "search-tree-100-settle"\nchampion = "search-tree-100"\n')
            with redirect_stdout(io.StringIO()) as out:
                code = run.main(["--bin", tmp, "--commit", "x", "--out", os.path.join(tmp, "o.json"), "--stage", path])
        self.assertEqual(code, 2)
        self.assertIn("refused", out.getvalue())

    def test_the_default_words_are_the_arm_parser_s(self):
        src = os.path.join(HERE, "..", "..", "crates", "gx-run", "src", "pair", "search_arm.rs")
        with open(src, encoding="utf-8") as f:
            text = " ".join(f.read().split())
        self.assertIn("`-settle` and `-hbot` stay accepted as the defaults", text)
        self.assertEqual(run.DEFAULT_WORDS, ("settle", "hbot"))

    def test_empty_reads_the_three_parts(self):
        blank = {"pair_hbot": None, "pair_champion": None, "screen": {"positions": 0}}
        self.assertTrue(run.empty(blank))
        self.assertFalse(run.empty(dict(blank, screen={"positions": 3})))
        self.assertFalse(run.empty(dict(blank, pair_champion={"mean": 0.3})))


if __name__ == "__main__":
    unittest.main()
