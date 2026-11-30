"""The queue lab's test file: the gate's lab hook runs it on the lab branch, where it is copied to
tools/ci/lab/test_lab.py next to parts/*.txt and budget.txt. On main it passes with no parts.

A part is a file of key=value lines. GX_LAB_PARTS and GX_LAB_BUDGET override where this file looks
(the tests of this file use them).

    python3 -m unittest tools/ci/labkit/test_lab.py
"""
import glob
import os
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
PARTS = os.environ.get("GX_LAB_PARTS", os.path.join(HERE, "parts"))
BUDGET = os.environ.get("GX_LAB_BUDGET", os.path.join(HERE, "budget.txt"))


def parts():
    out = []
    for path in sorted(glob.glob(os.path.join(PARTS, "*.txt"))):
        keys = {}
        with open(path) as f:
            for line in f:
                line = line.strip()
                if line and not line.startswith("#") and "=" in line:
                    k, v = line.split("=", 1)
                    keys[k.strip()] = v.strip()
        out.append(keys)
    return out


def budget():
    with open(BUDGET) as f:
        return int(f.read().split()[0])


class Lab(unittest.TestCase):
    def test_budget(self):
        total = sum(int(p.get("weight", "0")) for p in parts())
        self.assertLessEqual(total, budget())

    def test_no_culprit(self):
        if os.environ.get("GATE_MODE") != "full":
            return
        self.assertFalse([p for p in parts() if p.get("culprit") == "1"])

    def test_timeout_once(self):
        if os.environ.get("GATE_MODE") != "full":
            return
        if any(p.get("timeout_once") == "1" for p in parts()) and os.environ.get("GITHUB_RUN_ATTEMPT") == "1":
            os._exit(124)


if __name__ == "__main__":
    unittest.main()
