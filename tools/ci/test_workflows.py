"""Workflow regression tests for .github/workflows/pins.yml and pages.yml (#1271)."""
import pathlib
import re
import subprocess
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
PINS_YML = ROOT / ".github" / "workflows" / "pins.yml"
PAGES_YML = ROOT / ".github" / "workflows" / "pages.yml"
WORKFLOWS = ROOT / ".github" / "workflows"


def job_block(text, job_name):
    """Return the raw lines of top-level job `job_name` under `jobs:`."""
    lines = text.splitlines()
    in_jobs = False
    job_indent = None
    out = []
    capturing = False
    for line in lines:
        stripped = line.lstrip()
        if not stripped or stripped.startswith("#"):
            if capturing:
                out.append(line)
            continue
        indent = len(line) - len(stripped)
        if indent == 0:
            if capturing:
                break
            in_jobs = stripped == "jobs:"
            job_indent = None
            continue
        if not in_jobs:
            continue
        if job_indent is None:
            job_indent = indent
        if indent == job_indent:
            if capturing:
                break
            if re.match(rf"^{re.escape(job_name)}:\s*$", stripped):
                capturing = True
                out.append(line)
        elif capturing:
            out.append(line)
    if not out:
        raise AssertionError(f"job {job_name!r} not found")
    return "\n".join(out)


def step_run_block(job_text, step_name):
    """Return the dedented `run:` block of the named step inside `job_text`."""
    lines = job_text.splitlines()
    step_indent = None
    in_step = False
    run_indent = None
    body = []
    for line in lines:
        stripped = line.lstrip()
        indent = len(line) - len(stripped)
        if run_indent is not None:
            if not stripped:
                body.append("")
                continue
            if indent > run_indent:
                body.append(line[run_indent + 2 :] if len(line) >= run_indent + 2 else stripped)
                continue
            break
        if in_step:
            if stripped and not stripped.startswith("#") and indent <= step_indent:
                break
            if re.match(r"^run:\s*\|", stripped):
                run_indent = indent
                continue
        else:
            m = re.match(rf"^(\s*)-\s+name:\s+{re.escape(step_name)}\s*$", line)
            if m:
                step_indent = len(m.group(1))
                in_step = True
    if not body:
        raise AssertionError(f"run block for step {step_name!r} not found")
    return "\n".join(body)


class WorkflowRegressionTests(unittest.TestCase):
    def test_pins_bench_shards_come_from_a_variable_without_cache_sim(self):
        text = PINS_YML.read_text(encoding="utf-8")
        job = job_block(text, "bench")
        self.assertIn("fromJSON(needs.census.outputs.bench_shards)", job)
        self.assertNotRegex(job, r'shard: \["1/')
        run = step_run_block(job, "measure this shard")
        self.assertIn("--no-cache-sim", run)
        self.assertIn("timeout-minutes: 30", job)
        census = job_block(text, "census")
        self.assertIn("vars.GX_PINS_BENCH_SHARDS", census)
        self.assertIn("shard.py bench-matrix", census)

    def test_pins_bench_no_move_path_regenerates_pages_and_charts(self):
        """#2361: the `merge.py --same` early exit must still run page.py and article_charts.py, then diff."""
        text = PINS_YML.read_text(encoding="utf-8")
        job = job_block(text, "bench-merge")
        head, sep, _ = job.partition("          fi\n          # Always writes")
        self.assertTrue(sep, "the no-move branch moved")
        i = head.index("merge.py --same")
        branch = head[i:]
        for needle in ("tools/bench/page.py", "tools/bench/article_charts.py", "git add -N -- docs",
                       "pins.py --only-ours", "git diff --binary > bench.patch", 'changed=1'):
            self.assertIn(needle, branch)
        self.assertLess(branch.index("tools/bench/page.py"), branch.index("exit 0"))

    def test_pins_bench_merge_keeps_missing_rows_and_runs_after_a_failed_shard(self):
        """#5072: a shard over its time limit must not throw the whole baseline away."""
        text = PINS_YML.read_text(encoding="utf-8")
        job = job_block(text, "bench-merge")
        self.assertIn("always()", job.split("steps:")[0])
        run = step_run_block(job, "merge the shards")
        for needle in ("set -o pipefail", "--keep-missing", "--missing-out missing.md"):
            self.assertIn(needle, run)
        self.assertIn("missing.md", step_run_block(job, "rewrite the baseline and the pages"))
        self.assertIn("always()", job.split("name: missing rows")[1])

    def test_pins_bench_runs_once_a_day_on_opsd_dispatch(self):
        """D-BENCH-DAILY-1221: no schedule (opsd dispatches at 07 UTC); held rows go up for opsd; the
        mutant-point scan of the release binary moved here from the gate's bench group."""
        text = PINS_YML.read_text(encoding="utf-8")
        head = text[:text.index("\njobs:")]
        self.assertNotRegex(head, r"(?m)^  schedule:")
        self.assertRegex(head, r"(?m)^  workflow_dispatch:")
        job = job_block(text, "bench-merge")
        self.assertIn("--held-json held.json", step_run_block(job, "rewrite the baseline and the pages"))
        self.assertIn("name: bench-held", job)
        build = job_block(text, "bench-build")
        self.assertIn("tools/static/mutant_points.py --release-binary", build)
        self.assertNotIn("mutant_points", job_block(text, "bench"))

    def test_pins_only_the_bench_build_bench_and_drift_shards_run_30_minutes(self):
        """D-BENCH-DAILY-1221: the once-a-day bench is the one exception to the 10-minute job rule."""
        text = PINS_YML.read_text(encoding="utf-8")
        for name in ("bench-build", "bench", "drift"):
            self.assertIn("timeout-minutes: 30", job_block(text, name))
        for name in ("census", "bench-merge", "coverage-build", "coverage-run", "coverage", "stream", "m1-floors",
                     "deck-cost-deps", "deck-cost-build", "deck-cost", "evidence-ledger", "evidence-games",
                     "evidence", "drift-plan", "drift-retro", "parity"):
            self.assertRegex(job_block(text, name), r"timeout-minutes: 10\b", name)

    def test_pins_bench_builds_once_and_shards_only_measure(self):
        """One `bench-build` job builds gx-bench; no shard runs cargo (155-232 s of each of 80 shards before)."""
        text = PINS_YML.read_text(encoding="utf-8")
        build = job_block(text, "bench-build")
        self.assertIn("buildonce.py ensure", step_run_block(build, "build gx-bench once"))
        self.assertIn("needs.census.outputs.bench == '1'", build)
        self.assertRegex(build, r"needs: census\n")
        # the build and the shards share one condition: a pins run with no bench due builds nothing
        cond = lambda job: re.search(r"(?m)^    if: (.*)$", job).group(1)  # noqa: E731
        self.assertEqual(cond(build), cond(job_block(text, "bench")))
        bench = job_block(text, "bench")
        self.assertRegex(bench, r"needs: \[census, bench-build\]")
        run = step_run_block(bench, "measure this shard")
        self.assertIn("run.py --bin", run)
        self.assertNotIn("cargo build", run)
        self.assertNotIn("--no-build", run)  # --bin implies it
        self.assertLess(run.index("buildonce.py ensure"), run.index("run.py --bin"))
        # the inner deadlines end before the 30-minute job is killed and each ends in a verdict line
        for step in (step_run_block(build, "build gx-bench once"), run):
            self.assertRegex(step, r"timeout --signal=TERM --kill-after=20 (1[0-7]\d\d)\b")
            self.assertIn("gate: TIMEOUT", step)
            self.assertIn("gate: FAIL", step)

    def test_pins_drift_measures_the_days_merges_in_shards_and_lists_what_did_not_fit(self):
        """#4348: the chained drift runs once a day in the pins run, never on a push: a plan deals the merges that
        change play into shards (a matrix), each shard chains its run under the 30-minute cap, and the retro job
        appends the ledger, lists the carried and unmeasured merges and uploads the retro and drift.patch."""
        text = PINS_YML.read_text(encoding="utf-8")
        self.assertFalse((ROOT / ".github" / "workflows" / "merge-cost.yml").exists(), "no per-push measurement")
        plan = job_block(text, "drift-plan")
        self.assertIn("if: github.event_name != 'push'", plan)
        run = step_run_block(plan, "plan")
        for needle in ("drift.py plan", "--pending", '--max-shards "$MAX_SHARDS"', "OVER CAPACITY", "matrix="):
            self.assertIn(needle, run)
        self.assertIn("vars.GX_DRIFT_SHARDS", plan)
        shard = job_block(text, "drift")
        self.assertIn("needs: drift-plan", shard)
        self.assertIn("fromJSON(needs.drift-plan.outputs.matrix)", shard)
        self.assertIn("needs.drift-plan.outputs.shards != '0'", shard)
        run = step_run_block(shard, "measure this run of merges")
        for needle in ("drift.py chain", '--src "$RUNNER_WORKSPACE/.gx-cache/drift-src"', "--deadline", "gate: TIMEOUT",
                       "gate: FAIL"):
            self.assertIn(needle, run)
        self.assertNotIn("cargo build", run)  # the chain builds incrementally itself
        retro = job_block(text, "drift-retro")
        self.assertIn("always()", retro.split("steps:")[0])
        self.assertIn("needs: [drift-plan, drift]", retro)
        run = step_run_block(retro, "ledger and retro")
        for needle in ("drift.py ledger --plan", "--page docs/bench/deck-cost-drift.md", "drift.py prs"):
            self.assertIn(needle, run)
        self.assertIn("name: deck-cost-retro", retro)
        self.assertIn("name: pins-patch-drift", retro)
        self.assertIn("drift-retro", job_block(text, "open").split("steps:")[0])
        self.assertNotIn("drift.py", job_block(text, "deck-cost"))  # the table job is the table only

    def test_pins_coverage_skip_is_decided_by_coverage_skip_py(self):
        # #1575: the decision (push vs schedule backstop) lives in tools/ci/coverage_skip.py, tested there.
        text = PINS_YML.read_text(encoding="utf-8")
        job = job_block(text, "coverage-build")
        run = step_run_block(job, "build the instrumented drivers")
        self.assertRegex(run, r'coverage_skip\.py "\$EVENT"')
        self.assertNotIn("HEAD^1 HEAD", run)
        self.assertIn("fetch-depth: 0", job)

    def test_pins_coverage_is_built_once_run_in_legs_and_joined(self):
        """As one job it passed 10 minutes. The legs of the matrix are the ones the join asks for."""
        text = PINS_YML.read_text(encoding="utf-8")
        run = job_block(text, "coverage-run")
        self.assertIn("needs: coverage-build\n", run)
        (legs,) = re.findall(r"(?m)^        leg: \[(.*)\]$", run)
        join = step_run_block(job_block(text, "coverage"), "measure coverage")
        (k,) = re.findall(r"coverage_split\.py join .* --legs (\d+)", join)
        k = int(k)
        self.assertEqual(legs, ", ".join('"%d/%d"' % (i, k) for i in range(1, k + 1)) + ', "games"')
        self.assertIn("coverage_split.py run --leg", step_run_block(run, "run this leg"))
        self.assertNotIn("coverage.py measure", text[text.index("\njobs:"):])
        joined = job_block(text, "coverage")
        self.assertIn("needs: [coverage-build, coverage-run]", joined)
        self.assertIn("always()", joined.split("steps:")[0])
        self.assertIn("needs.coverage-run.result != 'success'", joined)

    def test_pins_evidence_is_three_jobs_and_red_without_a_ledger(self):
        text = PINS_YML.read_text(encoding="utf-8")
        self.assertIn("gx-ledger", step_run_block(job_block(text, "evidence-ledger"), "ledger run"))
        self.assertNotIn("||", step_run_block(job_block(text, "evidence-ledger"), "ledger run"),
                         "a failed ledger run fails its job")
        job = job_block(text, "evidence")
        self.assertIn("needs: [evidence-ledger, evidence-games]", job)
        self.assertIn("always()", job.split("steps:")[0])
        self.assertNotRegex(job, r"cargo (run|build|test)")
        check = step_run_block(job, "the ledger is in the row")
        with tempfile.TemporaryDirectory() as d:
            def rc():
                return subprocess.run(["bash", "-e", "-c", check], cwd=d, capture_output=True).returncode
            self.assertEqual(rc(), 1, "no ledger: red")
            (pathlib.Path(d) / ".spike").mkdir()
            (pathlib.Path(d) / ".spike" / "ledger.tsv").write_text("cr\tstatus\n")
            self.assertEqual(rc(), 0)
        # the row and its patch go out first
        self.assertLess(job.index("name: pins-patch-evidence"), job.index("name: the ledger is in the row"))

    def test_pins_play_is_built_in_two_jobs_over_one_target_directory(self):
        text = PINS_YML.read_text(encoding="utf-8")
        deps = step_run_block(job_block(text, "deck-cost-deps"), "build the libraries")
        build = step_run_block(job_block(text, "deck-cost-build"), "build")
        target = 'CARGO_TARGET_DIR="$HOME/.cache/gaussian/deck-cost-target"'
        for run in (deps, build):
            self.assertIn(target, run)
            self.assertIn("timeout --signal=TERM --kill-after=20 540 cargo build", run)
        self.assertIn("needs: deck-cost-deps\n", job_block(text, "deck-cost-build"))
        self.assertIn("needs.deck-cost-deps.outputs.due == '1'", job_block(text, "deck-cost"))

    def test_pins_parity_ships_its_patch_even_when_it_alerts(self):
        # #3436: the standing lockstep run publishes the number, then fails on PARITY DROP or STALE.
        text = PINS_YML.read_text(encoding="utf-8")
        job = job_block(text, "parity")
        self.assertIn("if: github.event_name != 'push'", job)
        run = step_run_block(job, "standing lockstep run")
        for needle in ("tools/xengine/parity/standing.sh", "pins.py --only-ours", "> parity.patch", 'exit "$rc"'):
            self.assertIn(needle, run)
        self.assertLess(run.index("> parity.patch"), run.index('exit "$rc"'))
        self.assertIn("always() && steps.d.outputs.changed == '1'", job)
        opener = job_block(text, "open")
        self.assertIn("parity]", opener)
        self.assertIn("needs.parity.outputs.changed == '1'", opener)

    def test_pins_m1_floors_ships_its_patch(self):
        # #2427: the deck counts are floors written only by this job.
        text = PINS_YML.read_text(encoding="utf-8")
        job = job_block(text, "m1-floors")
        run = step_run_block(job, "deck counts")
        for needle in ("m1_progress", "m1_floors.py repin", "git add -N", "pins.py --only-ours", "> m1-floors.patch"):
            self.assertIn(needle, run)
        self.assertIn("name: pins-patch-m1", job)
        self.assertIn("tools/cards/fetch.sh", job)
        opener = job_block(text, "open")
        self.assertIn("m1-floors,", opener)
        self.assertIn("needs['m1-floors'].outputs.changed == '1'", opener)

    def test_report_jobs_that_run_tests_fetch_the_card_data_first(self):
        """#463: a clean checkout has no .cards/oracle-grammar, so every data test skips unless fetched."""
        text = (WORKFLOWS / "report.yml").read_text(encoding="utf-8")
        for jname, step in (("mutants", "- name: mutants\n"),):
            job = job_block(text, jname)
            fetch = job.find("tools/cards/fetch.sh")
            self.assertGreaterEqual(fetch, 0, f"report.yml {jname} has no card data step")
            self.assertLess(fetch, job.index(step), f"{jname}: fetch comes before the run")

    def test_report_leaves_coverage_to_pins(self):
        """pins.yml measures line coverage; a second job here would spend a runner on it twice."""
        self.assertNotIn("report.sh coverage", (WORKFLOWS / "report.yml").read_text(encoding="utf-8"))

    def test_report_mutants_that_run_next_to_nothing_turn_the_run_red(self):
        """#6579: mutants run in sequential shards on a kept target and merge into mutants-summary."""
        text = (WORKFLOWS / "report.yml").read_text(encoding="utf-8")
        job = job_block(text, "mutants")
        self.assertNotRegex(job, r"(?m)^\s*continue-on-error:")
        self.assertIn("timeout-minutes: 10", job)
        self.assertIn("max-parallel: 1", job)
        self.assertIn("$RUNNER_WORKSPACE/.gx-cache/target", job)
        run = step_run_block(job, "mutants")
        self.assertIn("tools/static/report.sh mutants", run)
        self.assertIn("MUTANTS_SHARD_INDEX=${{ matrix.shard }}", run)
        self.assertIn("CARGO_INCREMENTAL=0", run)
        self.assertNotIn("||", run, "a failure must fail the step")
        summary = job_block(text, "mutants-summary")
        self.assertIn("mutants_report.py --merge", step_run_block(summary, "merge shard summaries"))
        self.assertIn("name: mutants-summary", summary)

    def test_report_checkers_that_run_nothing_turn_the_run_red(self):
        """#6579: checkers-build runs in its own job with kept target and uploads binaries; checkers runs them."""
        text = (WORKFLOWS / "report.yml").read_text(encoding="utf-8")
        build = job_block(text, "checkers-build")
        self.assertNotRegex(build, r"(?m)^\s*continue-on-error:")
        self.assertIn("timeout-minutes: 10", build)
        self.assertIn("$RUNNER_WORKSPACE/.gx-cache/target", build)
        build_run = step_run_block(build, "build")
        self.assertIn("tools/static/report.sh checkers-build", build_run)
        self.assertNotIn("||", build_run, "build: a failure must fail the step")
        self.assertIn("name: checkers-bins", build)

        job = job_block(text, "checkers")
        self.assertNotRegex(job, r"(?m)^\s*continue-on-error:")
        self.assertIn("timeout-minutes: 10", job)
        self.assertIn("needs: checkers-build", job)
        self.assertIn("name: checkers-bins", job)
        for step, cmd in (("relations", "relations"), ("offers", "offers"),
                          ("cmdr-table check", "cmdr-check"), ("summary", "checkers-summary")):
            run = step_run_block(job, step)
            self.assertIn(f"tools/static/report.sh {cmd}", run)
            self.assertNotIn("||", run, f"{step}: a failure must fail the step")

    def test_pages_job_skips_a_cancelled_run(self):
        job = job_block(PAGES_YML.read_text(encoding="utf-8"), "pages")
        lines = job.splitlines()
        job_indent = len(lines[0]) - len(lines[0].lstrip())
        conds = [
            line.strip()
            for line in lines
            if len(line) - len(line.lstrip()) == job_indent + 2 and line.strip().startswith("if:")
        ]
        self.assertEqual(len(conds), 1, f"expected one job-level if:, got {conds!r}")
        cond = conds[0]
        self.assertIn("!cancelled()", cond, f"pages must not deploy after a cancel: {cond!r}")
        self.assertIn("needs.measure.result == 'success'", cond, f"pages must still need measure: {cond!r}")

    def test_pages_coverage_runs_ever_with_the_ever_cache(self):
        job = job_block(PAGES_YML.read_text(encoding="utf-8"), "coverage")
        self.assertRegex(
            job,
            r"restore-keys:\s*(?:\|\s*\n\s*)?coverage-ever-",
            "pages coverage job must restore the coverage-ever- cache",
        )
        self.assertNotIn("cache/save", job, "pages coverage job must not save the ever cache")
        run = step_run_block(job, "measure coverage")
        measure_match = re.search(r"coverage\.py\s+measure\b", run)
        row_match = re.search(r"coverage\.py\s+row\b", run)
        ever_matches = list(re.finditer(r"coverage\.py\s+ever\b", run))
        self.assertIsNotNone(measure_match, "pages coverage step must run coverage.py measure")
        self.assertIsNotNone(row_match, "pages coverage step must run coverage.py row")
        self.assertTrue(ever_matches, "pages coverage step must run coverage.py ever")
        for m in ever_matches:
            self.assertGreater(m.start(), measure_match.start(), "ever must run after measure")
            self.assertLess(m.start(), row_match.start(), "ever must run before row")


class GateScheduleTests(unittest.TestCase):
    """#2678: with the merge queue off, gate.yml runs full mode on main every 2 hours and by hand, on
    every crate and every gated bench row, posting no status and sharing no concurrency group."""

    GATE = WORKFLOWS / "gate.yml"

    def plan(self, **env):
        import json
        import os
        import subprocess
        import tempfile
        run = step_run_block(job_block(self.GATE.read_text(encoding="utf-8"), "plan"), "plan")
        base = {"EVENT": "", "HEAD_REF": "", "MAIN_SHA": "", "MG_BASE": "", "MG_HEAD": "", "PR_BASE": "",
                "PR_HEAD": "", "BATCH_RUNS_ON": "", "PR_RUNS_ON": "", "TEST_SHARDS": "", "BENCH_SHARDS": "",
                "PR_TEST_SHARDS": "", "BENCH_INPUT": ""}
        base.update(env)
        with tempfile.TemporaryDirectory() as d:
            out = pathlib.Path(d) / "out"
            out.write_text("")
            full = dict(os.environ, GITHUB_OUTPUT=str(out), **base)
            subprocess.run(["bash", "-c", run], env=full, check=True, capture_output=True, text=True)
            pairs = [l.split("=", 1) for l in out.read_text().splitlines() if l]
        got = dict(pairs)
        for k in ("test", "bench", "runs_on"):
            got[k] = json.loads(got[k])
        return got

    def test_triggers_and_the_plan_condition(self):
        # Plain text, not yaml: the pinned Python the gate runs need not have PyYAML.
        text = self.GATE.read_text(encoding="utf-8")
        head = text[:text.index("\njobs:")]
        self.assertRegex(head, r"(?m)^  workflow_dispatch:\s*$")
        (minute,) = re.findall(r'(?m)^    - cron: "(\d+) \*/2 \* \* \*"\s*$', head)
        report = re.findall(r'(?m)^    - cron: "(\d+) ', (WORKFLOWS / "report.yml").read_text(encoding="utf-8"))
        self.assertTrue(report)
        self.assertNotIn(minute, report, "clear of report.yml's minute")
        plan = job_block(text, "plan")
        self.assertIn("github.repository == 'mtg-by-numbers/gaussian'", plan)
        self.assertIn("github.event_name == 'schedule'", plan)
        self.assertIn("github.event_name == 'workflow_dispatch' && github.ref == 'refs/heads/main'", plan)
        (group,) = re.findall(r"(?m)^  group: (.*)$", head)
        self.assertIn("'gate-schedule'", group)
        (cancel,) = re.findall(r"(?m)^  cancel-in-progress: (.*)$", head)
        self.assertIn("github.event_name == 'pull_request' &&", cancel, "only a pull request run is cancelled")

    def test_a_scheduled_or_hand_run_is_full_on_main_with_no_base(self):
        for event in ("schedule", "workflow_dispatch"):
            got = self.plan(EVENT=event, MAIN_SHA="abc123", BATCH_RUNS_ON='["batch"]', PR_RUNS_ON='["pr"]',
                            TEST_SHARDS="3", BENCH_SHARDS="2", PR_TEST_SHARDS="1")
            self.assertEqual(got["mode"], "full")
            self.assertEqual(got["base"], "", "an empty base: every crate and every gated row")
            self.assertEqual(got["sha"], "abc123")
            self.assertEqual(got["runs_on"], ["batch"])
            self.assertEqual(got["test"], ["1/3", "2/3", "3/3"])
            # D-BENCH-3X-1221: the bench group is one SKIP job unless a hand run asks for it.
            self.assertEqual((got["bench"], got["bench_on"]), (["1/1"], "0"))
        got = self.plan(EVENT="workflow_dispatch", MAIN_SHA="abc123", BENCH_SHARDS="2", BENCH_INPUT="true")
        self.assertEqual((got["bench"], got["bench_on"]), (["1/2", "2/2"], "1"))
        got = self.plan(EVENT="schedule", MAIN_SHA="abc123", BENCH_SHARDS="2", BENCH_INPUT="true")
        self.assertEqual(got["bench_on"], "0", "a schedule run has no inputs")

    def test_the_bench_job_passes_the_switch_to_the_gate(self):
        text = self.GATE.read_text(encoding="utf-8")
        head = text[:text.index("\njobs:")]
        self.assertRegex(head, r"(?m)^      bench:\n(?:        .*\n)*?        default: false\s*$")
        self.assertIn("GX_BENCH: ${{ needs.plan.outputs.bench_on == '1' && 'on' || 'off' }}", job_block(text, "bench"))
        gate = (self.GATE.parents[2] / "tools" / "gate.sh").read_text(encoding="utf-8")
        self.assertIn('if [ "${GX_BENCH:-on}" = off ]; then', gate)

    def test_pull_request_and_merge_group_plans_are_unchanged(self):
        got = self.plan(EVENT="pull_request", PR_BASE="b", PR_HEAD="h", MAIN_SHA="m", TEST_SHARDS="3")
        self.assertEqual((got["mode"], got["base"], got["sha"], got["test"]), ("pr", "b", "h", ["1/1"]))
        self.assertEqual(got["bench_on"], "1", "pr mode has no bench job at all; the switch is for full mode on main")
        got = self.plan(EVENT="merge_group", MG_BASE="gb", MG_HEAD="gh", MAIN_SHA="m", TEST_SHARDS="2")
        self.assertEqual((got["mode"], got["base"], got["sha"], got["test"]), ("full", "gb", "gh", ["1/2", "2/2"]))

    def test_an_empty_base_is_not_fetched_and_reaches_the_gate_as_no_base(self):
        text = self.GATE.read_text(encoding="utf-8")
        for job in ("static", "lint", "test", "bench"):
            self.assertIn('--base "$BASE"', job_block(text, job), job)
        self.assertEqual(text.count('git fetch -q --depth=1 origin "$BASE"'), 4)
        self.assertEqual(text.count('[ -z "$BASE" ] || git fetch -q --depth=1 origin "$BASE"'), 4)


class PullRequestTargetTests(unittest.TestCase):
    """GitHub's default Actions policy blocks pull_request_target on a public repository: every such
    run ended `startup_failure` with no job."""

    def test_no_workflow_triggers_on_pull_request_target(self):
        for path in sorted(WORKFLOWS.glob("*.yml")):
            text = "\n".join(l.split("#")[0] for l in path.read_text(encoding="utf-8").splitlines())
            self.assertNotRegex(text, r"\bpull_request_target\b", f"{path.name}: blocked by the default policy")


if __name__ == "__main__":
    unittest.main()
