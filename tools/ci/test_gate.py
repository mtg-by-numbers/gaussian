"""tools/gate.sh: the report-only red-first step's 60 s cap."""
import pathlib
import re
import shlex
import subprocess
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
GATE = (ROOT / "tools" / "gate.sh").read_text(encoding="utf-8")


def function(name):
    (body,) = re.findall(r"(?ms)^%s\(\) \{\n.*?^\}\n" % name, GATE)
    return body


def bash(script):
    return subprocess.run(["bash", "-c", "set -uo pipefail\n" + script], capture_output=True, text=True)


class RedFirstCap(unittest.TestCase):
    def capped(self, command):
        body = function("red_first_capped")
        self.assertIn(" 60 \"$@\"", body)
        # The same function with a cap of 1 s, run as `step` runs it: a background job.
        p = bash(body.replace(" 60 \"$@\"", " 1 \"$@\"") + "red_first_capped %s &\nwait $!" % command)
        return p.returncode, p.stdout

    def test_cut_short_passes_and_says_so(self):
        rc, out = self.capped("sleep 20")
        self.assertEqual(rc, 0)
        self.assertIn("red-first: CUT SHORT after 60 s (report only)", out)

    def test_a_command_in_time_keeps_its_result(self):
        self.assertEqual(self.capped("true"), (0, ""))
        self.assertEqual(self.capped("false")[0], 1)

    def test_redfirst_cleans_up_when_it_is_cut_short(self):
        code = ("import sys, time\nsys.path.insert(0, %r)\nimport redfirst\nredfirst.stop_on_term()\n"
                "try: time.sleep(20)\nfinally: print(\"removed\", flush=True)") % str(ROOT / "tools" / "ci")
        rc, out = self.capped("python3 -I -c %s" % shlex.quote(code))
        self.assertEqual(rc, 0)
        self.assertIn("removed", out)

    def test_the_cap_is_on_the_report_tier_only(self):
        self.assertIn('step red-first "${rf_cap[@]}" python3 -I tools/ci/redfirst.py', GATE)
        self.assertIn('[ "${GX_RED_FIRST_TIER:-}" != hard ] || { rf_strict=(--strict) rf_cap=(); }', GATE)


if __name__ == "__main__":
    unittest.main()
