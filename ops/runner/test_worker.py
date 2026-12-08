"""Tests for ops/runner/worker.sh with a fake box, fake gh and fake ssh. Nothing reaches the
network, systemd or a real machine; the box is a directory with its own PATH and HOME.

  python3 -m unittest ops/runner/test_worker.py

The fake gh prints what the real one prints after `--jq` (it ignores the expression).
Every fake logs its argv to argv.log, so a test can check that no token ever appears there.
"""
import os
import shutil
import subprocess
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
WORKER = os.path.join(HERE, "worker.sh")
# Throwaway boxes live under the checkout's untracked .spike/, never in a shared temp dir.
SCRATCH = os.path.join(os.path.dirname(os.path.dirname(HERE)), ".spike", "runner-test")
REAL = "bash cat sed awk grep nproc head tail sort cut tr ls mkdir rm touch dirname basename id date env sleep wc tee uniq true chmod mv cp".split()

LOG = 'echo "$(basename "$0") $*" >> "$FAKE/argv.log"\n'
STUBS = {
    "python3": 'echo "$(cat "$FAKE/py")"',
    "git": 'echo "git version 2.43.0"',
    "curl": 'echo "curl 8.5.0"',
    "cc": 'echo "cc (fake) 13.2.0"',
    "rustup": 'case "$1" in --version) echo "rustup 1.28.0";; toolchain) echo "1.98.0-x86_64-unknown-linux-gnu (default)";; esac',
    # df and stat answer from the fixture, never from the host: a test that read the runner's real
    # disk went red when the box had 17 GB free. $FAKE/df holds "work_gb tmp_gb tmp_total_gb".
    "df": 'read w t tt < "$FAKE/df"\n'
          'case "$*" in\n'
          '*--output=avail*) echo Avail; echo "${w}G";;\n'
          '*" /tmp") echo Header; echo "fake $((tt * 1048576)) 1 $((t * 1048576)) 1% /tmp";;\n'
          '*) echo Header; echo "fake $((w * 1048576)) 1 $((w * 1048576)) 1% /";;\n'
          'esac',
    "stat": 'cat "$FAKE/tmpfs_type"',
    "valgrind": 'echo "valgrind-3.22.0"',
    "sudo": '[ ! -e "$FAKE/nosudo" ] || exit 1\nshift\nexec "$@"',
    "apt-get": 'case "$*" in *install*valgrind*) cp "$(dirname "$0")/.valgrind" "$(dirname "$0")/valgrind";; esac',
    "loginctl": 'case "$1" in show-user) cat "$FAKE/linger";; enable-linger) echo yes > "$FAKE/linger";; esac',
    "systemctl": 'echo "systemctl $*" >> "$FAKE/events.log"\ncase "$2" in is-active) echo active;; esac',
}
GH = r"""#!/bin/bash
echo "gh $*" >> "$FAKE/argv.log"
case "$*" in
*runner-groups*) [ -e "$FAKE/nogroup" ] || echo gaussian ;;
*registration-token*) echo REG-SECRET ;;
*remove-token*) echo REM-SECRET ;;
*"-X DELETE"*) id=${@: -1}; id=${id##*/}; echo "gh DELETE $id" >> "$FAKE/events.log"; grep -v -P "^$id\\t" "$FAKE/org" > "$FAKE/org.new" || true; mv "$FAKE/org.new" "$FAKE/org" ;;
*actions/runners*) cat "$FAKE/org" ;;
esac
"""
SSH = r"""#!/bin/bash
echo "ssh $*" >> "$FAKE/argv.log"
[ ! -e "$FAKE/down" ] || exit 255
shift
exec env PATH="$FB" HOME="$HM" FAKE="$FAKE" bash -c "$*"
"""
INSTALLER = r"""#!/bin/bash
echo "install $2 $3" >> "$FAKE/events.log"
t=$(cat)
[ "$t" = REG-SECRET ] || { echo "installer got no token" >&2; exit 2; }
d=$HOME/gaussian-runner/$2
mkdir -p "$d"
printf '#!/bin/bash\necho "config.sh remove" >> "$FAKE/events.log"\n' > "$d/config.sh"
chmod +x "$d/config.sh"
n=$(wc -l < "$FAKE/org")
printf '%s\t%s\tonline\tfalse\t%s\n' "$((100 + n))" "$2" "$3" >> "$FAKE/org"
"""


def write(path, text, mode=0o755):
    with open(path, "w") as f:
        f.write(text)
    os.chmod(path, mode)


class Box(unittest.TestCase):
    def setUp(self):
        self.root = os.path.join(SCRATCH, self.id().rsplit(".", 1)[-1])
        shutil.rmtree(self.root, ignore_errors=True)
        self.fb = os.path.join(self.root, "bin")
        self.home = os.path.join(self.root, "home")
        os.makedirs(self.fb)
        os.makedirs(self.home)
        for tool in REAL:
            os.symlink(shutil.which(tool), os.path.join(self.fb, tool))
        for name, body in STUBS.items():
            write(os.path.join(self.fb, name), "#!/bin/bash\n" + LOG + body + "\n")
        shutil.copy(os.path.join(self.fb, "valgrind"), os.path.join(self.fb, ".valgrind"))
        write(os.path.join(self.root, "py"), "3.12\n")
        write(os.path.join(self.root, "linger"), "yes\n")
        self.disk(200, 100, 100)
        write(os.path.join(self.root, "tmpfs_type"), "ext4\n")
        write(os.path.join(self.root, "org"), "", 0o644)
        write(os.path.join(self.root, "gh"), GH)
        write(os.path.join(self.root, "ssh"), SSH)
        write(os.path.join(self.root, "install.sh"), INSTALLER)
        self.env = dict(
            os.environ,
            FAKE=self.root, FB=self.fb, HM=self.home,
            GAUSSIAN_ORG="testorg", GH_CMD=os.path.join(self.root, "gh"),
            SSH_CMD=os.path.join(self.root, "ssh"),
            RUN_CMD=f"env PATH={self.fb} HOME={self.home} FAKE={self.root}",
            WORKER_INSTALLER=os.path.join(self.root, "install.sh"),
            WORKER_WAIT="3", WORKER_POLL="1",
        )

    def tearDown(self):
        shutil.rmtree(self.root, ignore_errors=True)

    def worker(self, *args):
        p = subprocess.run(["bash", WORKER, *args], env=self.env, capture_output=True, text=True, timeout=60)
        return p.returncode, p.stdout + p.stderr

    def disk(self, work_gb, tmp_gb, tmp_total_gb):
        write(os.path.join(self.root, "df"), f"{work_gb} {tmp_gb} {tmp_total_gb}\n", 0o644)

    def no_valgrind(self):
        os.remove(os.path.join(self.fb, "valgrind"))

    def org(self, *rows):
        with open(os.path.join(self.root, "org"), "w") as f:
            for r in rows:
                f.write("\t".join(r) + "\n")

    def box_runner(self, name):
        d = os.path.join(self.home, "gaussian-runner", name)
        os.makedirs(d)
        write(os.path.join(d, "config.sh"), '#!/bin/bash\necho "config.sh remove" >> "$FAKE/events.log"\n')

    def lines(self, name):
        path = os.path.join(self.root, name)
        if not os.path.exists(path):
            return []
        with open(path) as f:
            return f.read().splitlines()

    def recorded(self):
        path = os.path.join(self.home, ".config", "gaussian", "runners")
        if not os.path.exists(path):
            return []
        with open(path) as f:
            return f.read().splitlines()

    def org_names(self):
        return [r.split("\t")[1] for r in self.lines("org")]


class Check(Box):
    def test_complete_box_passes(self):
        rc, out = self.worker("check", "local")
        self.assertEqual(rc, 0, out)
        self.assertNotIn("MISSING", out)
        self.assertIn("python3", out)

    def test_disk_above_threshold_passes(self):
        self.disk(200, 100, 100)
        rc, out = self.worker("check", "local")
        self.assertEqual(rc, 0, out)
        self.assertRegex(out, r"disk work\s+200G free\s+.*ok")

    def test_disk_below_threshold_fails_whatever_the_host_has(self):
        self.disk(17, 100, 100)
        rc, out = self.worker("check", "local")
        self.assertEqual(rc, 1, out)
        self.assertRegex(out, r"disk work\s+17G free.*MISSING")
        self.disk(200, 0, 100)
        rc, out = self.worker("check", "local")
        self.assertEqual(rc, 1, out)
        self.assertRegex(out, r"disk /tmp\s+0G free.*MISSING")

    def test_missing_tool_is_named_and_fails(self):
        self.no_valgrind()
        write(os.path.join(self.root, "nosudo"), "")
        rc, out = self.worker("check", "local")
        self.assertEqual(rc, 1, out)
        self.assertRegex(out, r"valgrind\s+none\s+any\s+MISSING")

    def test_installable_tool_does_not_fail(self):
        self.no_valgrind()
        rc, out = self.worker("check", "local")
        self.assertEqual(rc, 0, out)
        self.assertRegex(out, r"valgrind\s+none\s+any\s+will install")

    def test_python_and_node_are_fetched_by_the_gate(self):
        write(os.path.join(self.root, "py"), "3.10\n")
        rc, out = self.worker("check", "local")
        self.assertEqual(rc, 0, out)
        self.assertRegex(out, r"python3\s+3\.10\s+gate fetches 3\.\d+\.\d+\s+ok")
        self.assertRegex(out, r"node\s+none\s+gate fetches \d+\.\d+\.\d+\s+ok")

    def test_unreachable_group_fails(self):
        write(os.path.join(self.root, "nogroup"), "")
        rc, out = self.worker("check", "local")
        self.assertEqual(rc, 1, out)
        self.assertRegex(out, r"runner group.*MISSING")

    def test_box_that_does_not_answer_fails(self):
        write(os.path.join(self.root, "down"), "")
        rc, out = self.worker("check", "box1")
        self.assertEqual(rc, 1, out)
        self.assertIn("does not answer", out)


class Bootstrap(Box):
    def test_twice_installs_once(self):
        self.no_valgrind()
        rc, out = self.worker("bootstrap", "box1")
        self.assertEqual(rc, 0, out)
        rc, out = self.worker("bootstrap", "box1")
        self.assertEqual(rc, 0, out)
        installs = [x for x in self.lines("events.log") if x.startswith("install ")]
        self.assertEqual(installs, ["install gaussian-runner-1 gaussian,bazel"])
        self.assertEqual(len([x for x in self.lines("argv.log") if x.startswith("apt-get") and "install" in x]), 1)
        self.assertTrue(os.path.exists(os.path.join(self.home, ".config", "gaussian", "runner.env")))

    def test_numbering_continues_in_the_org(self):
        self.org(("1", "gaussian-runner-3", "online", "false", "gaussian"), ("2", "other-7", "online", "false", "x"))
        rc, out = self.worker("bootstrap", "local", "--runners", "2")
        self.assertEqual(rc, 0, out)
        self.assertEqual(self.org_names(), ["gaussian-runner-3", "other-7", "gaussian-runner-4", "gaussian-runner-5"])

    def test_names_are_recorded_on_the_box(self):
        rc, out = self.worker("bootstrap", "box1", "--runners", "2")
        self.assertEqual(rc, 0, out)
        self.assertEqual(self.recorded(), ["gaussian-runner-1", "gaussian-runner-2"])
        rc, out = self.worker("bootstrap", "box1", "--runners", "2")
        self.assertEqual(rc, 0, out)
        self.assertEqual(self.recorded(), ["gaussian-runner-1", "gaussian-runner-2"])

    def test_smaller_count_refuses_and_names_the_remove_command(self):
        self.worker("bootstrap", "box1", "--runners", "3")
        rc, out = self.worker("bootstrap", "box1", "--runners", "1", "--prefix", "gaussian-runner")
        self.assertEqual(rc, 1, out)
        self.assertRegex(out, r"remove box1 --runners 2")
        self.assertEqual(self.org_names(), ["gaussian-runner-1", "gaussian-runner-2", "gaussian-runner-3"])
        self.assertEqual(len(self.recorded()), 3)

    def test_refusal_command_carries_a_custom_prefix(self):
        self.worker("bootstrap", "box1", "--runners", "2", "--prefix", "ci")
        rc, out = self.worker("bootstrap", "box1", "--runners", "1", "--prefix", "ci")
        self.assertEqual(rc, 1, out)
        self.assertIn("remove box1 --runners 1 --prefix ci", out)

    def test_missing_requirement_changes_nothing(self):
        write(os.path.join(self.root, "nogroup"), "")
        rc, out = self.worker("bootstrap", "local")
        self.assertEqual(rc, 1, out)
        self.assertEqual(self.lines("events.log"), [])

    def test_runner_that_never_comes_online_fails(self):
        write(os.path.join(self.root, "install.sh"), INSTALLER.replace("online", "offline"))
        rc, out = self.worker("bootstrap", "local")
        self.assertEqual(rc, 1, out)
        self.assertIn("not online", out)

    def test_no_token_in_any_argv(self):
        self.no_valgrind()
        self.worker("bootstrap", "box1")
        self.worker("remove", "box1", "--all")
        log = "\n".join(self.lines("argv.log"))
        self.assertIn("registration-token", log)
        self.assertNotIn("SECRET", log)


class Remove(Box):
    def test_busy_runner_is_left_without_gone(self):
        self.box_runner("gaussian-runner-1")
        self.org(("1", "gaussian-runner-1", "online", "true", "gaussian"))
        rc, out = self.worker("remove", "local", "--all")
        self.assertEqual(rc, 1, out)
        self.assertIn("busy", out)
        self.assertEqual(self.org_names(), ["gaussian-runner-1"])
        self.assertTrue(os.path.isdir(os.path.join(self.home, "gaussian-runner", "gaussian-runner-1")))

    def test_deregisters_before_touching_the_box(self):
        self.box_runner("gaussian-runner-1")
        self.org(("1", "gaussian-runner-1", "online", "false", "gaussian"))
        rc, out = self.worker("remove", "box1", "--all")
        self.assertEqual(rc, 0, out)
        events = self.lines("events.log")
        self.assertLess(events.index("gh DELETE 1"), min(i for i, e in enumerate(events) if e.startswith("systemctl")))
        self.assertIn("config.sh remove", events)
        self.assertEqual(self.org_names(), [])
        self.assertFalse(os.path.exists(os.path.join(self.home, "gaussian-runner", "gaussian-runner-1")))
        self.assertIn("left in place", out)

    def test_idempotent(self):
        rc, out = self.worker("remove", "local", "--all")
        self.assertEqual(rc, 0, out)

    def test_runners_n_removes_the_highest(self):
        for n in ("gaussian-runner-1", "gaussian-runner-2"):
            self.box_runner(n)
        self.org(("1", "gaussian-runner-1", "online", "false", "g"), ("2", "gaussian-runner-2", "online", "false", "g"))
        rc, out = self.worker("remove", "local", "--runners", "1")
        self.assertEqual(rc, 0, out)
        self.assertEqual(self.org_names(), ["gaussian-runner-1"])

    def test_gone_box_is_deregistered_even_when_busy(self):
        write(os.path.join(self.root, "down"), "")
        self.org(("1", "gaussian-runner-1", "online", "true", "g"))
        rc, out = self.worker("remove", "box1", "--runners", "1")
        self.assertEqual(rc, 1, out)
        self.assertIn("does not answer", out)
        rc, out = self.worker("remove", "box1", "--gone", "--names", "gaussian-runner-1")
        self.assertEqual(rc, 0, out)
        self.assertEqual(self.org_names(), [])

    def test_gone_names_removes_only_the_named_of_two_boxes(self):
        write(os.path.join(self.root, "down"), "")
        self.org(
            ("1", "ci-1", "online", "false", "g"), ("2", "ci-2", "online", "false", "g"),
            ("3", "ci-3", "online", "false", "g"), ("4", "ci-4", "offline", "false", "g"),
        )
        rc, out = self.worker("remove", "box2", "--gone", "--prefix", "ci", "--names", "ci-3,ci-4")
        self.assertEqual(rc, 0, out)
        self.assertEqual(self.org_names(), ["ci-1", "ci-2"])

    def test_gone_refuses_a_name_outside_the_prefix(self):
        self.org(("1", "ci-1", "online", "false", "g"), ("2", "other-1", "online", "false", "g"))
        rc, out = self.worker("remove", "box1", "--gone", "--prefix", "ci", "--names", "ci-1,other-1")
        self.assertEqual(rc, 1, out)
        self.assertIn("other-1 does not start with ci-", out)
        self.assertEqual(self.org_names(), ["ci-1", "other-1"])

    def test_gone_no_longer_takes_a_count(self):
        self.org(("1", "gaussian-runner-1", "online", "false", "g"))
        rc, out = self.worker("remove", "box1", "--gone", "--runners", "1")
        self.assertEqual(rc, 1, out)
        self.assertIn("--names", out)
        self.assertEqual(self.org_names(), ["gaussian-runner-1"])

    def test_gone_needs_names(self):
        rc, out = self.worker("remove", "box1", "--gone", "--all")
        self.assertEqual(rc, 1, out)
        self.assertIn("--names", out)
        rc, out = self.worker("remove", "box1", "--gone")
        self.assertEqual(rc, 1, out)
        self.assertIn("--names", out)

    def test_names_without_gone_is_refused(self):
        rc, out = self.worker("remove", "local", "--names", "gaussian-runner-1")
        self.assertEqual(rc, 1, out)
        self.assertIn("--gone", out)

    def test_all_removes_a_recorded_name_whose_directory_is_gone(self):
        rc, out = self.worker("bootstrap", "box1", "--runners", "2")
        self.assertEqual(rc, 0, out)
        shutil.rmtree(os.path.join(self.home, "gaussian-runner", "gaussian-runner-2"))
        self.assertEqual(self.org_names(), ["gaussian-runner-1", "gaussian-runner-2"])
        rc, out = self.worker("remove", "box1", "--all")
        self.assertEqual(rc, 0, out)
        self.assertEqual(self.org_names(), [])
        self.assertEqual(self.recorded(), [])
        self.assertFalse(os.path.exists(os.path.join(self.home, "gaussian-runner", "gaussian-runner-1")))

    def test_runners_n_forgets_only_what_it_removed(self):
        self.worker("bootstrap", "box1", "--runners", "2")
        rc, out = self.worker("remove", "box1", "--runners", "1")
        self.assertEqual(rc, 0, out)
        self.assertEqual(self.recorded(), ["gaussian-runner-1"])


class Status(Box):
    def test_lists_org_and_box(self):
        self.box_runner("gaussian-runner-1")
        self.org(("1", "gaussian-runner-1", "online", "false", "gaussian,bazel"))
        rc, out = self.worker("status", "local")
        self.assertEqual(rc, 0, out)
        self.assertRegex(out, r"gaussian-runner-1\s+online\s+false\s+gaussian,bazel")
        self.assertRegex(out, r"gaussian-runner-1\s+active")
        self.assertIn("free disk", out)


if __name__ == "__main__":
    unittest.main()
