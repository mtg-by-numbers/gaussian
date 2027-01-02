"""Tests for tools/ci/verdict.py (one status from all jobs) and for tools/gate.sh's group runner:
verdict lines, GITHUB_OUTPUT and the inner deadline, on stand-in steps (GATE_STEPS_FILE).

    python3 -m unittest tools/ci/test_verdict.py
"""
import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
import verdict as v  # noqa: E402


def needs(mode="pr", **jobs):
    """A `needs` document: passing static, lint and test (2 shards) and, in full mode, bench (2 shards)."""
    n = {"plan": {"result": "success", "outputs": {"mode": mode, "test": '["1/2","2/2"]', "bench": '["1/2","2/2"]'}},
         "static": {"result": "success", "outputs": {"verdict": "PASS"}},
         "lint": {"result": "success", "outputs": {"verdict": "PASS"}},
         "test": {"result": "success", "outputs": {"v1": "PASS", "v2": "PASS"}}}
    if mode == "full":
        n["bench"] = {"result": "success", "outputs": {"v1": "PASS", "v2": "PASS"}}
    else:
        n["bench"] = {"result": "skipped", "outputs": {}}
    n.update(jobs)
    return n


BENCH_PAGE_MODULES = ("page", "charts", "manifest", "notes", "scaling_page", "speed_sections")


class Decide(unittest.TestCase):
    def test_all_pass(self):
        self.assertEqual(v.decide(needs("full"), 1), ("success", "PASS 6 jobs", False))
        self.assertEqual(v.decide(needs("pr"), 1)[0:2], ("success", "PASS 4 jobs"))

    def test_a_fail_names_job_and_step_and_counts_the_rest(self):
        n = needs("full", lint={"result": "failure", "outputs": {"verdict": "FAIL clippy"}},
                  test={"result": "failure", "outputs": {"v1": "FAIL bazel-test", "v2": "PASS"}})
        self.assertEqual(v.decide(n, 1), ("failure", "FAIL lint: clippy (+1 more)", False))

    def test_a_fail_beats_a_timeout(self):
        n = needs("pr", static={"result": "failure", "outputs": {"verdict": "TIMEOUT static deadline (in step deny)"}},
                  lint={"result": "failure", "outputs": {"verdict": "FAIL fmt"}})
        self.assertEqual(v.decide(n, 1)[0], "failure")

    def test_a_timeout_is_rerun_once_then_fails(self):
        n = needs("pr", static={"result": "failure", "outputs": {"verdict": "TIMEOUT static deadline (in step deny)"}})
        state, desc, rerun = v.decide(n, 1)
        self.assertEqual((state, rerun), ("pending", True))
        self.assertIn("re-running static once", desc)
        self.assertEqual(v.decide(n, 2), ("failure", "TIMEOUT static twice", False))
        self.assertEqual(v.decide(n, 3)[0], "failure")

    def test_no_verdict_with_a_failed_or_cancelled_job_is_a_timeout(self):
        for result in ("failure", "cancelled"):
            n = needs("pr", test={"result": result, "outputs": {"v1": "PASS"}})
            state, desc, rerun = v.decide(n, 1)
            self.assertEqual((state, rerun), ("pending", True), result)
            self.assertIn("test 2/2", desc)
            self.assertEqual(v.decide(n, 2)[0], "failure")

    def test_a_skipped_job_is_never_green(self):
        n = needs("pr", lint={"result": "skipped", "outputs": {}})
        self.assertEqual(v.decide(n, 1), ("failure", "not run: lint", False))

    def test_a_job_with_a_skip_verdict_is_green_and_says_why(self):
        n = needs("full", bench={"result": "success", "outputs": {"v1": "SKIP no benchmarked path changed: 3 files", "v2": "SKIP no benchmarked path changed: 3 files"}})
        state, desc, _ = v.decide(n, 1)
        self.assertEqual(state, "success")
        self.assertIn("SKIP bench 1/2: no benchmarked path changed", desc)

    def test_bench_is_required_in_full_mode_and_absent_in_pr_mode(self):
        n = needs("full", bench={"result": "skipped", "outputs": {}})
        self.assertEqual(v.decide(n, 1), ("failure", "not run: bench", False))
        del n["bench"]
        self.assertEqual(v.decide(n, 1), ("failure", "not run: bench", False))
        self.assertEqual(v.decide(needs("pr"), 1)[0], "success")

    def test_success_without_a_verdict_is_not_green(self):
        n = needs("pr", static={"result": "success", "outputs": {}})
        self.assertEqual(v.decide(n, 1), ("failure", "not run: static", False))

    def test_description_is_cut_for_the_status(self):
        calls = []
        with mock.patch.object(v.subprocess, "run", side_effect=lambda cmd, **k: calls.append(cmd) or mock.Mock(returncode=0)):
            v.post(["gate"], "failure", "x" * 300, "abc", "o/r", "http://u")
        self.assertEqual(len(calls[0][calls[0].index("description=" + "x" * 140)]), 12 + 140)


class Cli(unittest.TestCase):
    def run_cli(self, mode, engine, doc, attempt="1", event="pull_request"):
        posted = []
        env = {"NEEDS_JSON": json.dumps(doc), "GITHUB_RUN_ATTEMPT": attempt, "MODE": mode, "QUEUE_ENGINE": engine, "EVENT": event,
               "SHA": "abc", "GITHUB_REPOSITORY": "o/r", "RUN_URL": "http://run"}
        with mock.patch.dict(os.environ, env), mock.patch.object(
                v.subprocess, "run", side_effect=lambda cmd, **k: posted.append(cmd) or mock.Mock(returncode=0)):
            rc = v.main(["--post"])
        return rc, [[a for a in c if a.startswith("context=")][0][8:] for c in posted], posted

    def test_contexts(self):
        for engine in ("native", "batch", ""):
            self.assertEqual(self.run_cli("full", engine, needs("full"), event="merge_group")[:2], (0, ["gate"]))
            self.assertEqual(self.run_cli("full", engine, needs("full"), event="pull_request")[:2], (0, ["gate", "pr"]))
        self.assertEqual(self.run_cli("pr", "native", needs("pr"))[:2], (0, ["pr", "gate"]))
        self.assertEqual(self.run_cli("pr", "batch", needs("pr"))[:2], (0, ["pr"]))
        self.assertEqual(self.run_cli("pr", "", needs("pr"))[:2], (0, ["pr", "gate"]))
        # A scheduled or hand run on main posts no status; its exit status is the result.
        for event in ("schedule", "workflow_dispatch"):
            self.assertEqual(self.run_cli("full", "native", needs("full"), event=event)[:2], (0, []))
            bad = needs("full", lint={"result": "failure", "outputs": {"verdict": "FAIL fmt"}})
            self.assertEqual(self.run_cli("full", "native", bad, event=event)[:2], (1, []))

    def test_exit_status(self):
        bad = needs("pr", lint={"result": "failure", "outputs": {"verdict": "FAIL fmt"}})
        rc, _, posted = self.run_cli("pr", "native", bad)
        self.assertEqual(rc, 1)
        self.assertIn("state=failure", posted[0])
        slow = needs("pr", static={"result": "cancelled", "outputs": {}})
        rc, _, posted = self.run_cli("pr", "native", slow)
        self.assertEqual(rc, 0)
        self.assertIn("state=pending", posted[0])
        self.assertIn("target_url=http://run", posted[0])

    def test_kind_is_shared_with_the_retry_decision(self):
        import retry_decide
        self.assertIs(retry_decide.kind, v.kind)


class GateScript(unittest.TestCase):
    """tools/gate.sh with GATE_STEPS_FILE: the group runner, its verdict lines and its deadline."""

    def gate(self, steps, *args, wait=30, term_after=None, term_when=()):
        """Run the gate on stand-in steps; TERM it `term_after` seconds in, or once every path in
        `term_when` exists (the steps that create them are running), so the deadline hits a known state."""
        with tempfile.TemporaryDirectory(dir=os.path.join(ROOT, ".spike")) as d:
            stub, out = os.path.join(d, "steps.sh"), os.path.join(d, "out")
            open(stub, "w").write(steps)
            env = dict(os.environ, GATE_STEPS_FILE=stub, GITHUB_OUTPUT=out)
            p = subprocess.Popen(["bash", os.path.join(ROOT, "tools", "gate.sh"), *args], cwd=ROOT, env=env,
                                 stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
            if term_after:
                time.sleep(term_after)
                p.send_signal(signal.SIGTERM)
            if term_when:
                end = time.time() + wait
                while not all(os.path.exists(m) for m in term_when):
                    if time.time() > end or p.poll() is not None:
                        p.kill()
                        self.fail(f"the steps never started: {term_when}")
                    time.sleep(0.05)
                p.send_signal(signal.SIGTERM)
            text, _ = p.communicate(timeout=wait)
            written = open(out).read() if os.path.exists(out) else ""
        return p.returncode, text, written

    @classmethod
    def setUpClass(cls):
        os.makedirs(os.path.join(ROOT, ".spike"), exist_ok=True)

    def test_a_step_that_writes_a_tracked_file_fails_the_gate_and_names_it(self):
        """#6664: every run rewrote Cargo.lock and MODULE.bazel.lock, and the run still passed."""
        with tempfile.TemporaryDirectory(dir=os.path.join(ROOT, ".spike")) as d:
            os.makedirs(os.path.join(d, "tools"))
            shutil.copy(os.path.join(ROOT, "tools", "gate.sh"), os.path.join(d, "tools", "gate.sh"))
            for name in ("Cargo.lock", "notes"):
                with open(os.path.join(d, name), "w") as f:
                    f.write("a\n")
            for args in (("init", "-q"), ("add", "Cargo.lock", "notes", "tools"),
                         ("-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "t")):
                subprocess.run(["git", "-C", d, *args], check=True)

            def gate(step):
                stub = os.path.join(d, "steps.sh")
                with open(stub, "w") as f:
                    f.write("group_static() { step %s; }\n" % step)
                env = dict(os.environ, GATE_STEPS_FILE=stub)
                env.pop("GITHUB_OUTPUT", None)
                return subprocess.run(["bash", os.path.join(d, "tools", "gate.sh"), "--group", "static"],
                                      env=env, capture_output=True, text=True, timeout=30)

            def refused(step, name):
                p = gate(step)
                self.assertEqual(p.returncode, 1, p.stdout + p.stderr)
                self.assertEqual(p.stdout.strip().splitlines()[-1], "gate: FAIL tree-unchanged", p.stdout)
                self.assertIn("gate: changed %s\n" % name, p.stdout)
                return p.stdout

            p = gate("ok true")
            self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
            refused("repin bash -c 'echo b >>Cargo.lock'", "Cargo.lock")
            # A tree the author left dirty is not the gate's doing...
            p = gate("ok true")
            self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
            # ...but a step that writes the dirty file again, or restores it, is, and only that file is named.
            with open(os.path.join(d, "notes"), "a") as f:
                f.write("mine\n")
            self.assertNotIn("changed notes", refused("repin bash -c 'echo c >>Cargo.lock'", "Cargo.lock"))
            refused("restore git checkout -q -- Cargo.lock", "Cargo.lock")
            refused("remove rm notes", "notes")

    def test_pass_fail_and_skip_verdicts(self):
        rc, text, out = self.gate("group_static() { step ok true; }\n", "--group", "static")
        self.assertEqual(rc, 0)
        self.assertEqual(text.strip().splitlines()[-1], "gate: PASS")
        self.assertEqual(out, "verdict=PASS\n")
        rc, text, out = self.gate("group_lint() { step ok true; step bad false; step never true; }\n", "--group", "lint")
        self.assertEqual((rc, text.strip().splitlines()[-1], out), (1, "gate: FAIL bad", "verdict=FAIL bad\n"))
        self.assertNotIn("never", text)
        rc, text, out = self.gate('group_test() { SKIP_REASON="no crate changed"; }\n', "--group", "test", "--shard", "2/3")
        self.assertEqual((rc, text.strip().splitlines()[-1]), (0, "gate: SKIP no crate changed"))
        self.assertEqual(out, "verdict=SKIP no crate changed\nv2=SKIP no crate changed\n")

    def test_a_timed_out_step_goes_on_and_ends_in_a_timeout(self):
        rc, text, out = self.gate("group_static() { step slow bash -c 'exit 124'; step after true; }\n", "--group", "static")
        self.assertEqual(rc, 1)
        self.assertEqual(text.strip().splitlines()[-1], "gate: TIMEOUT slow")
        self.assertIn("== after: rc=0", text)
        self.assertEqual(out, "verdict=TIMEOUT slow\n")

    def test_term_prints_the_deadline_and_stops_the_step(self):
        t0 = time.time()
        rc, text, out = self.gate("group_lint() { step ok true; step sleeper sleep 60; }\n", "--group", "lint", term_after=2)
        self.assertEqual(rc, 124)
        self.assertLess(time.time() - t0, 20)
        self.assertEqual(text.strip().splitlines()[-1], "gate: TIMEOUT lint deadline (in step sleeper)")
        self.assertEqual(out, "verdict=TIMEOUT lint deadline (in step sleeper)\n")

    def test_the_wrapper_deadline_works_the_same(self):
        with tempfile.TemporaryDirectory(dir=os.path.join(ROOT, ".spike")) as d:
            stub = os.path.join(d, "steps.sh")
            open(stub, "w").write("group_static() { step sleeper sleep 60; }\n")
            env = dict(os.environ, GATE_STEPS_FILE=stub)
            p = subprocess.run(["timeout", "--signal=TERM", "--kill-after=20", "2", "bash", "tools/gate.sh", "--group", "static"],
                               cwd=ROOT, env=env, capture_output=True, text=True, timeout=40)
        self.assertEqual(p.returncode, 124)
        self.assertIn("gate: TIMEOUT static deadline (in step sleeper)", p.stdout)

    # A step that leaves its lane's mark and waits for the others': lanes run one after the other never get
    # past it. Order proves "side by side", not a stopwatch; the bound (600 waits of 0.1 s) only ends the wait
    # of a broken run, and the first lane to give up ends the others' too.
    MEET = """meet() {
    touch "$MARKS/$1"; shift
    local o n=0
    for o; do
        until [ -e "$MARKS/$o" ]; do
            n=$((n + 1))
            if [ -e "$MARKS/alone" ] || [ "$n" -gt 600 ]; then
                touch "$MARKS/alone"; echo "lane $o never started: the lanes did not run side by side"; return 1
            fi
            sleep 0.1
        done
    done
}
"""

    def side_by_side(self, steps, group):
        """Run `steps` (which call `meet`) as `group`."""
        marks = tempfile.mkdtemp(dir=os.path.join(ROOT, ".spike"))
        self.addCleanup(shutil.rmtree, marks, True)
        return self.gate(f"MARKS={marks}\n" + self.MEET + steps, "--group", group, wait=180)

    def test_lanes_run_together_and_print_lane_by_lane(self):
        steps = ("la() { step a1 eval 'meet la lb && echo A1'; step a2 bash -c 'echo A2'; }\n"
                 "lb() { step b1 eval 'meet lb la && echo B1'; }\n"
                 "group_static() { lanes la lb; step after true; }\n")
        rc, text, out = self.side_by_side(steps, "static")
        self.assertEqual((rc, out), (0, "verdict=PASS\n"), text)
        order = [text.index(x) for x in ("==== lane la", "A1\n", "A2\n", "== a2: rc=0", "==== lane lb", "B1\n",
                                         "== b1: rc=0", "== after: rc=0")]
        self.assertEqual(order, sorted(order))
        self.assertEqual(text.strip().splitlines()[-1], "gate: PASS")

    def test_lanes_run_in_parallel(self):
        lanes = [f"l{i}" for i in range(4)]
        steps = "".join(f"{a}() {{ step s{a} meet {a} {' '.join(b for b in lanes if b != a)}; }}\n" for a in lanes)
        rc, text, _ = self.side_by_side(steps + "group_lint() { lanes l0 l1 l2 l3; }\n", "lint")
        self.assertEqual(rc, 0, text)

    def test_a_failed_step_ends_its_lane_and_fails_the_gate_after_all_lanes(self):
        steps = ("la() { step ok1 true; step bad1 false; step never1 true; }\n"
                 "lb() { step slow2 bash -c 'sleep 1; echo SLOW2'; step bad2 false; }\n"
                 "group_lint() { lanes la lb; step never3 true; }\n")
        rc, text, out = self.gate(steps, "--group", "lint")
        self.assertEqual((rc, text.strip().splitlines()[-1], out), (1, "gate: FAIL bad1", "verdict=FAIL bad1\n"))
        self.assertNotIn("never1", text)
        self.assertNotIn("never3", text)
        self.assertIn("SLOW2", text)
        self.assertIn("== bad2: rc=1", text)

    def test_a_timed_out_step_in_a_lane_goes_on(self):
        steps = ("la() { step slow bash -c 'exit 124'; step after true; }\n"
                 "lb() { step other true; }\n"
                 "group_static() { lanes la lb; }\n")
        rc, text, out = self.gate(steps, "--group", "static")
        self.assertEqual((rc, text.strip().splitlines()[-1], out), (1, "gate: TIMEOUT slow", "verdict=TIMEOUT slow\n"))
        self.assertIn("== after: rc=0", text)

    def test_term_in_lanes_stops_them_and_names_the_running_steps(self):
        marks = tempfile.mkdtemp(dir=os.path.join(ROOT, ".spike"))
        self.addCleanup(shutil.rmtree, marks, True)
        m1, m2 = os.path.join(marks, "sleeper"), os.path.join(marks, "napper")
        steps = (f"la() {{ step quick true; step sleeper bash -c 'touch {m1}; exec sleep 60'; step never true; }}\n"
                 f"lb() {{ step napper bash -c 'touch {m2}; exec sleep 60'; }}\n"
                 "lc() { step done true; }\n"
                 "group_lint() { lanes la lb lc; }\n")
        t0 = time.time()
        rc, text, out = self.gate(steps, "--group", "lint", term_when=(m1, m2))
        self.assertEqual(rc, 124)
        self.assertLess(time.time() - t0, 20)
        self.assertEqual(text.strip().splitlines()[-1], "gate: TIMEOUT lint deadline (in step sleeper,napper)")
        self.assertIn("==== lane lc", text)
        self.assertNotIn("== never", text)
        self.assertEqual(out, "verdict=TIMEOUT lint deadline (in step sleeper,napper)\n")

    def test_pr_mode_is_visible_to_steps(self):
        rc, text, _ = self.gate('group_static() { step mode bash -c \'echo mode=$GATE_MODE\'; }\n', "--group", "static", "--pr", "--base", "x")
        self.assertIn("mode=pr", text)
        rc, text, _ = self.gate('group_static() { step mode bash -c \'echo mode=$GATE_MODE\'; }\n', "--group", "static")
        self.assertIn("mode=full", text)

    def test_bad_arguments(self):
        p = subprocess.run(["bash", "tools/gate.sh", "--group", "nope"], cwd=ROOT, capture_output=True, text=True)
        self.assertEqual(p.returncode, 2)
        p = subprocess.run(["bash", "tools/gate.sh", "--group", "test", "--shard", "x"], cwd=ROOT, capture_output=True, text=True)
        self.assertEqual(p.returncode, 2)

    def test_sitestep_routes_on_docs_and_site_paths(self):
        """PR mode runs docs-site when docs/, tools/site/ or tools/spike/site.py change and skips otherwise;
        full mode (merge queue) and unreadable bases always run it."""
        with tempfile.TemporaryDirectory(dir=os.path.join(ROOT, ".spike")) as d:
            repo = os.path.join(d, "repo")
            os.makedirs(os.path.join(repo, "tools", "site"))
            os.makedirs(os.path.join(repo, "tools", "spike"))
            os.makedirs(os.path.join(repo, "docs", "hld"))
            os.makedirs(os.path.join(repo, "crates"))
            shutil.copy(os.path.join(ROOT, "tools", "gate.sh"), os.path.join(repo, "tools", "gate.sh"))
            stub = os.path.join(d, "steps.sh")
            with open(stub, "w", encoding="utf-8") as fh:
                fh.write("group_static() { sitestep docs-site bash -c 'echo DOCS_SITE_RAN'; }\n")

            def git(*a):
                return subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@t", *a],
                                      cwd=repo, check=True, capture_output=True, text=True)

            def write(rel, body):
                p = os.path.join(repo, rel)
                os.makedirs(os.path.dirname(p), exist_ok=True)
                with open(p, "w", encoding="utf-8") as fh:
                    fh.write(body)

            def run_gate(*args):
                env = dict(os.environ, GATE_STEPS_FILE=stub)
                p = subprocess.run(["bash", os.path.join(repo, "tools", "gate.sh"), *args],
                                   cwd=repo, env=env, capture_output=True, text=True, timeout=30)
                return p.returncode, p.stdout + p.stderr

            git("init", "-q", "-b", "main")
            write("crates/a.rs", "pub fn a() {}\n")
            write("docs/hld/sample.md", "# Sample\n")
            write("tools/site/nav.py", "# nav\n")
            write("tools/spike/site.py", "# render\n")
            for mod in BENCH_PAGE_MODULES + ("regress",):
                write("tools/bench/%s.py" % mod, "# %s\n" % mod)
            git("add", "-A")
            git("commit", "-qm", "base")
            base = git("rev-parse", "HEAD").stdout.strip()

            # Unrelated PR change: skipped in --pr mode, run in full mode.
            write("crates/a.rs", "pub fn a() -> u8 { 1 }\n")
            git("commit", "-qam", "crate only")
            rc, out = run_gate("--group", "static", "--pr", "--base", base)
            self.assertEqual(rc, 0, out)
            self.assertIn("== docs-site: skipped", out)
            self.assertNotIn("DOCS_SITE_RAN", out)
            rc, out = run_gate("--group", "static", "--base", base)
            self.assertEqual(rc, 0, out)
            self.assertIn("DOCS_SITE_RAN", out)

            # tools/site/build.py loads tools/bench/page.py and its imports: a change to any of them runs the
            # docs-site check (#1591 b); a bench module the page does not load does not.
            for mod in BENCH_PAGE_MODULES:
                git("reset", "-q", "--hard", base)
                write("tools/bench/%s.py" % mod, "# changed\n")
                git("commit", "-qam", mod)
                rc, out = run_gate("--group", "static", "--pr", "--base", base)
                self.assertEqual(rc, 0, out)
                self.assertIn("DOCS_SITE_RAN", out, mod)
            git("reset", "-q", "--hard", base)
            write("tools/bench/regress.py", "# changed\n")
            git("commit", "-qam", "regress")
            rc, out = run_gate("--group", "static", "--pr", "--base", base)
            self.assertIn("== docs-site: skipped", out)

            # Unreadable base in --pr mode: fail-safe runs the check.
            rc, out = run_gate("--group", "static", "--pr", "--base", "no-such-ref")
            self.assertEqual(rc, 0, out)
            self.assertIn("DOCS_SITE_RAN", out)

            # Docs, tools/site, and tools/spike/site.py changes each enable docs-site in --pr mode.
            for rel, body in (
                ("docs/hld/sample.md", "# Sample\n\nUpdated.\n"),
                ("tools/site/nav.py", "# nav updated\n"),
                ("tools/spike/site.py", "# render updated\n"),
            ):
                git("checkout", "-q", base)
                write(rel, body)
                git("commit", "-qam", f"touch {rel}")
                rc, out = run_gate("--group", "static", "--pr", "--base", base)
                self.assertEqual(rc, 0, out)
                self.assertIn("DOCS_SITE_RAN", out, f"expected docs-site to run for {rel}:\n{out}")


if __name__ == "__main__":
    unittest.main()
