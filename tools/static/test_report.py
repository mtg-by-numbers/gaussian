"""Tests for tools/static/report.sh's mutants section: where cargo-mutants' scratch copy goes,
what is swept, and what a SIGTERM leaves behind. A stub `cargo` stands in for cargo-mutants.

    python3 -m unittest tools/static/test_report.py
"""
import os, shutil, signal, subprocess, tempfile, time, unittest

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
REPORT = os.path.join(ROOT, "tools", "static", "report.sh")
DIFF = "--- a/crates/x/src/lib.rs\n+++ b/crates/x/src/lib.rs\n@@ -1 +1 @@\n-a\n+b\n"

# `cargo mutants ... --list` prints one mutant; a real run records TMPDIR, leaves a copy of the
# tree there, and (STUB_HANG=1) then waits to be killed.
STUB = """#!/usr/bin/env bash
case " $* " in
*" --list "*) echo m1; exit 0 ;;
esac
echo "$TMPDIR" >"$STUB_LOG"
mkdir -p "$TMPDIR/cargo-mutants-stub-AAAAAA.tmp"
echo x >"$TMPDIR/cargo-mutants-stub-AAAAAA.tmp/file"
[ -n "${STUB_HANG:-}" ] && exec sleep 60
exit 0
"""


def spike():
    d = os.path.join(ROOT, ".spike")
    os.makedirs(d, exist_ok=True)
    return d


class ReportMutants(unittest.TestCase):
    def setUp(self):
        self.d = tempfile.mkdtemp(prefix="report-test-", dir=spike())
        self.addCleanup(shutil.rmtree, self.d, True)
        self.bin = os.path.join(self.d, "bin")
        os.makedirs(self.bin)
        cargo = os.path.join(self.bin, "cargo")
        with open(cargo, "w") as f:
            f.write(STUB)
        os.chmod(cargo, 0o755)
        self.diff = os.path.join(self.d, "m.diff")
        with open(self.diff, "w") as f:
            f.write(DIFF)
        self.scratch = os.path.join(self.d, "scratch")
        self.legacy = os.path.join(self.d, "legacy")
        os.makedirs(self.legacy)
        self.log = os.path.join(self.d, "tmpdir.txt")

    def env(self, **extra):
        e = dict(os.environ, REPORT_NO_TOOLS="1", REPORT_DIFF=self.diff, REPORT_SCRATCH=self.scratch,
                 LEGACY_TMP=self.legacy, STUB_LOG=self.log, HOME=self.d)
        e["PATH"] = self.bin + ":" + os.environ["PATH"]
        e.update(extra)
        return e

    def copies(self, d):
        return sorted(n for n in os.listdir(d) if n.startswith("cargo-mutants-")) if os.path.isdir(d) else []

    def run_report(self, **extra):
        return subprocess.run(["bash", REPORT, "mutants"], env=self.env(**extra), capture_output=True, text=True, timeout=60)

    def test_tool_gets_a_disk_scratch_and_nothing_is_left(self):
        p = self.run_report()
        self.assertEqual(p.returncode, 0, p.stderr)
        with open(self.log) as f:
            self.assertEqual(f.read().strip(), self.scratch)
        self.assertTrue(self.scratch.startswith(os.path.join(ROOT, ".spike")))
        self.assertEqual(self.copies(self.scratch), [])

    def test_stale_copy_is_swept_at_start(self):
        stale = os.path.join(self.scratch, "cargo-mutants-old-ZZZZZZ.tmp")
        os.makedirs(stale)
        keep = os.path.join(self.scratch, "other")
        os.makedirs(keep)
        self.run_report()
        self.assertFalse(os.path.exists(stale))
        self.assertTrue(os.path.exists(keep))

    def test_sigterm_removes_the_copy(self):
        p = subprocess.Popen(["bash", REPORT, "mutants"], env=self.env(STUB_HANG="1"),
                             stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, start_new_session=True)
        end = time.time() + 30
        while time.time() < end and not self.copies(self.scratch):
            time.sleep(0.05)
        self.assertTrue(self.copies(self.scratch), "the stub never made its copy")
        p.send_signal(signal.SIGTERM)
        # wait on the condition, not the clock: the copy is gone and the process has exited
        end = time.time() + 60
        while time.time() < end and (self.copies(self.scratch) or p.poll() is None):
            time.sleep(0.05)
        left, alive = self.copies(self.scratch), p.poll() is None
        if alive:
            p.kill()
        self.assertEqual((left, alive), ([], False),
                         "waited 60 s for the copy to be removed and the process to exit after SIGTERM")
        p.communicate()

    def test_legacy_copies_swept_unless_in_use(self):
        repo = os.path.basename(ROOT)
        dead = os.path.join(self.legacy, f"cargo-mutants-{repo}-ABCDEF.tmp")
        busy = os.path.join(self.legacy, f"cargo-mutants-{repo}-GHIJKL.tmp")
        other = os.path.join(self.legacy, "cargo-mutants-elsewhere-ABCDEF.tmp")
        for d in (dead, busy, other):
            os.makedirs(d)
        user = subprocess.Popen(["sleep", "30"], cwd=busy)
        try:
            p = self.run_report()
        finally:
            user.kill()
            user.wait()
        self.assertFalse(os.path.exists(dead))
        self.assertTrue(os.path.exists(busy))
        self.assertTrue(os.path.exists(other))
        self.assertIn("removed 1 leaked", p.stdout)


if __name__ == "__main__":
    unittest.main()
