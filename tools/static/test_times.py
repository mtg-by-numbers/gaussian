#!/usr/bin/env python3
"""Timed-out tests and slow tests, after the gate's bazel-test step.

    python3 tools/static/test_times.py BEP              # the report (merge group): prints, never fails
    python3 tools/static/test_times.py --strict BEP     # the pull request check: a slow test fails it
    python3 tools/static/test_times.py --timed-out BEP  # exit 0 when every failed test timed out

BEP is the build event JSON file of that `bazel test` run. The report lists the timed-out tests
first, then at most ten tests over half their Bazel timeout, slowest first, with a ::warning line
under CI=true. A timeout is a test to split or speed up, not a red test: tools/gate.sh ends
`gate: TIMEOUT` when every failed test timed out, and retry.yml re-runs the job once.

A test is SLOW when one run of it (one shard, one attempt) took over 60% of its Bazel timeout, less
the time its threads were ready to run but waited for a processor: that is the machine's load, not
the test (two pull requests failed for it, #6697). tools/build/own_time.py, which .bazelrc puts before
every test, ends the test's log with how much was its own; a log without that line counts the whole
time, and a test that runs more threads than it is allowed waits on its own account. The list over
half the timeout keeps the whole time, since that is what Bazel's timeout sees.
--strict (tools/gate.sh --pr) fails on a slow test, naming it: split it or speed it up, and a
slowdown that comes from the pull request is reverted, not split (the test went from 125 s to 261 s
of 300 s on one pull request, merged, and timed out in the queue: 12-04). The merge group only
reports, so one slow runner never stops the queue.

Durations come from this run's build events (`testResult`, per attempt), never from test.xml files
under bazel-testlogs: those persist on a self-hosted runner, so a test this run never executed
showed another job's duration (a 300 s timeout read in a 61 s job). A result served from a cache
takes the cache's time, so only a test this run executed can be slow.

The one waiver is a checked-in line in tools/static/baseline/test-times-waivers.txt, never a
variable: `LABEL MAX_SECONDS why`. A waived test passes up to MAX_SECONDS and fails above it, so a
slow test already on main does not fail every pull request, and a slowdown of it still does. No
per-test median is recorded in the repository, so there is no "1.5 times its median" rule yet.
"""
import json
import os
import re
import subprocess
import sys
import xml.etree.ElementTree as ET
from urllib.parse import unquote

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
BAZEL = os.path.join(ROOT, ".bin", "bazelisk")
WAIVERS = os.path.join(ROOT, "tools", "static", "baseline", "test-times-waivers.txt")
SECONDS = {"short": 60, "moderate": 300, "long": 900, "eternal": 3600}
BY_SIZE = {"small": "short", "medium": "moderate", "large": "long", "enormous": "eternal"}
LIMIT = 0.6  # of the Bazel timeout: over it a test is slow
SHOW = 0.5   # of the Bazel timeout: over it a test is listed
ADVICE = "split it or speed it up; a slowdown from this PR is reverted, not split"
OWN = re.compile(r"own-time: (\d+) of (\d+) ms, (.*, load \S+)")  # tools/build/own_time.py
WAIVER = re.compile(r"(//\S+:\S+)\s+([1-9][0-9]*)\s+(\S.*)")


def events(bep):
    with open(bep, encoding="utf-8") as f:
        for line in f:
            if line.strip():
                yield json.loads(line)


def statuses(bep):
    """Each test's overall status in a build event JSON file (no status: NO_STATUS)."""
    out = {}
    for event in events(bep):
        label = event.get("id", {}).get("testSummary", {}).get("label")
        if label:
            out[label] = event.get("testSummary", {}).get("overallStatus", "NO_STATUS")
    return out


def timed_out(bep):
    """(timed-out labels, other failed labels), sorted."""
    st = statuses(bep)
    return (sorted(k for k, v in st.items() if v == "TIMEOUT"),
            sorted(k for k, v in st.items() if v not in ("PASSED", "FLAKY", "TIMEOUT")))


def attempt_seconds(result):
    """One testResult's duration in seconds (Bazel writes both forms; either may be missing)."""
    if "testAttemptDurationMillis" in result:
        return int(result["testAttemptDurationMillis"]) / 1000
    d = result.get("testAttemptDuration", "0s")
    return float(d[:-1]) if d.endswith("s") else 0.0


def waited(result):
    """(seconds, the reading): how long one testResult's test waited for a processor the machine did not
    give it, from the last line of its log; (0, "") without that line."""
    for out in result.get("testActionOutput", ()):
        if out.get("name") != "test.log" or not out.get("uri", "").startswith("file://"):
            continue
        try:
            with open(unquote(out["uri"][len("file://"):]), "rb") as f:
                f.seek(max(0, os.fstat(f.fileno()).st_size - 300))
                m = OWN.fullmatch(f.read().decode("utf-8", "replace").rstrip("\n").rpartition("\n")[2])
        except OSError:
            continue
        if m:
            return max(0, int(m[2]) - int(m[1])) / 1000, m[3]
    return 0, ""


def durations(bep):
    """{label: (own seconds, whole seconds, reading)} over this run's testResult events: the most of its
    executed attempts, and the reading of the longest. A result served from the local or the remote
    cache was not executed here and is left out."""
    out = {}
    for event in events(bep):
        label = event.get("id", {}).get("testResult", {}).get("label")
        if not label:
            continue
        result = event.get("testResult", {})
        if result.get("cachedLocally") or (result.get("executionInfo") or {}).get("cachedRemotely"):
            continue
        whole = attempt_seconds(result)
        wait, reading = waited(result)
        own0, whole0, reading0 = out.get(label, (0.0, 0.0, ""))
        out[label] = (max(own0, whole - wait), max(whole0, whole), reading if whole >= whole0 else reading0)
    return out


def waivers(path=WAIVERS):
    """{label: max seconds} from the checked-in waiver list; a malformed line is an error."""
    out = {}
    if not os.path.exists(path):
        return out
    with open(path, encoding="utf-8") as f:
        for n, line in enumerate(f, 1):
            line = line.strip()
            if not line or line.startswith("#"):
                continue
            m = WAIVER.fullmatch(line)
            if not m:
                raise ValueError(f"{path}:{n}: want `//pkg:test MAX_SECONDS why`, got {line!r}")
            out[m.group(1)] = int(m.group(2))
    return out


def bazel(*args):
    return subprocess.run([BAZEL, *args], cwd=ROOT, capture_output=True, text=True, check=True).stdout


def timeouts():
    """{label: timeout name} for every test rule (an explicit timeout, else the size's)."""
    out = {}
    for rule in ET.fromstring(bazel("query", "tests(//...)", "--output=xml")).iter("rule"):
        attrs = {a.get("name"): a.get("value") for a in rule.findall("string")}
        out[rule.get("name")] = attrs.get("timeout") or BY_SIZE[attrs.get("size") or "medium"]
    return out


def judge(secs_by_label, timeout_by_label, waived, skip=()):
    """(listed, slow): listed is (secs, label, timeout name) over SHOW of the timeout, slowest first;
    slow is (secs, label, timeout name, why) for each listed test over LIMIT that no waiver covers.
    Labels in skip (the timed-out tests, which the TIMEOUT path handles) are neither."""
    listed, slow = [], []
    for label, secs in secs_by_label.items():
        name = timeout_by_label.get(label)
        if name is None or label in skip:
            continue
        cap = SECONDS[name]
        if secs <= cap * SHOW:
            continue
        listed.append((secs, label, name))
        if secs <= cap * LIMIT:
            continue
        if label in waived and secs <= waived[label]:
            continue
        why = (f"over its waiver's {waived[label]}s (tools/static/baseline/test-times-waivers.txt)" if label in waived
               else f"{secs / cap:.0%} of its timeout; the limit is {LIMIT:.0%}, {cap * LIMIT:.0f}s")
        slow.append((secs, label, name, why))
    return sorted(listed, reverse=True), sorted(slow, reverse=True)


def report(bep, strict=False):
    ci = os.environ.get("CI") == "true"
    tier = "hard" if strict else "report"
    try:
        timeouts_hit = timed_out(bep)[0]
        times = durations(bep)
    except (OSError, ValueError) as err:
        print(f"test-times: no build events ({err})")
        return 1 if strict else 0
    for label in timeouts_hit:
        print(f"test-times: TIMEOUT {label}: split it or speed it up")
    if timeouts_hit and ci:
        print(f"::warning title=timed-out tests::{' '.join(timeouts_hit)} (tools/static/test_times.py)")
    try:
        names = timeouts()
        waived = waivers()
    except (OSError, ValueError, subprocess.CalledProcessError, ET.ParseError) as err:
        print(f"test-times: timeouts or waivers not read ({err})")
        return 1 if strict else 0
    skip = set(timeouts_hit)
    listed = judge({label: t[1] for label, t in times.items()}, names, waived, skip)[0]
    slow = judge({label: t[0] for label, t in times.items()}, names, waived, skip)[1]
    # What a line adds when the log holds a reading: the test's own time beside the whole, its threads and the load.
    note = {label: f"; {own:.0f}s its own of {whole:.0f}s in all, {reading}"
            for label, (own, whole, reading) in times.items() if reading}
    print(f"test-times: {len(listed)} of {len(times)} executed tests over half their timeout, "
          f"{len(slow)} over {LIMIT:.0%} [tier: {tier}]")
    for s, label, name in listed[:10]:
        print(f"  {label:<50} {s:>6.0f}s of {SECONDS[name]}s ({name}{note.get(label, '')})")
    for s, label, name, why in slow:
        why += note.get(label, "")
        print(f"test-times: SLOW {label} {s:.0f}s of {SECONDS[name]}s, {why}: {ADVICE}")
        if ci:
            kind = "error" if strict else "warning"
            print(f"::{kind} title=slow test::{label} {s:.0f}s of {SECONDS[name]}s, {why}: {ADVICE} (tools/static/test_times.py)")
    return 1 if strict and slow else 0


def main(argv):
    if len(argv) == 2 and argv[0] == "--timed-out":
        try:
            timeouts_hit, failed = timed_out(argv[1])
        except (OSError, ValueError):
            return 1
        if timeouts_hit and not failed:
            print(" ".join(timeouts_hit))
            return 0
        return 1
    if len(argv) == 2 and argv[0] == "--strict":
        return report(argv[1], strict=True)
    if len(argv) == 1:
        return report(argv[0])
    print("usage: tools/static/test_times.py [--timed-out|--strict] BEP", file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
