#!/usr/bin/env python3
"""Timed-out tests and tests over half their Bazel timeout, after the gate's bazel-test step.

    python3 tools/static/test_times.py BEP              # the report (a tools/gate.sh step, `test-times`)
    python3 tools/static/test_times.py --timed-out BEP  # exit 0 when every failed test timed out

BEP is the build event JSON file of that `bazel test` run. The report lists the timed-out tests
first, then at most ten tests over half their timeout, slowest first (durations from Bazel's
test XML), with a ::warning line under CI=true; it never fails. A timeout is a test to split or
speed up, not a red test: tools/gate.sh ends `gate: TIMEOUT` when every failed test timed out.
A test near its timeout fails on a loaded shared box: give it a longer Bazel timeout, then
split it.
"""
import json
import os
import subprocess
import sys
import xml.etree.ElementTree as ET

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
BAZEL = os.path.join(ROOT, ".bin", "bazelisk")
SECONDS = {"short": 60, "moderate": 300, "long": 900, "eternal": 3600}
BY_SIZE = {"small": "short", "medium": "moderate", "large": "long", "enormous": "eternal"}


def statuses(bep):
    """Each test's overall status in a build event JSON file (no status: NO_STATUS)."""
    out = {}
    with open(bep, encoding="utf-8") as f:
        for line in f:
            event = json.loads(line)
            label = event.get("id", {}).get("testSummary", {}).get("label")
            if label:
                out[label] = event.get("testSummary", {}).get("overallStatus", "NO_STATUS")
    return out


def timed_out(bep):
    """(timed-out labels, other failed labels), sorted."""
    st = statuses(bep)
    return (sorted(k for k, v in st.items() if v == "TIMEOUT"),
            sorted(k for k, v in st.items() if v not in ("PASSED", "FLAKY", "TIMEOUT")))


def bazel(*args):
    return subprocess.run([BAZEL, *args], cwd=ROOT, capture_output=True, text=True, check=True).stdout


def slow():
    """(seconds, label, timeout name) for each test over half its timeout, slowest first; tests read."""
    logs = bazel("info", "bazel-testlogs").strip()
    found, read = [], 0
    for rule in ET.fromstring(bazel("query", "tests(//...)", "--output=xml")).iter("rule"):
        attrs = {a.get("name"): a.get("value") for a in rule.findall("string")}
        timeout = attrs.get("timeout") or BY_SIZE[attrs.get("size") or "medium"]
        label = rule.get("name")
        path = os.path.join(logs, *label.lstrip("/").replace(":", "/").split("/"), "test.xml")
        if not os.path.exists(path):
            continue
        read += 1
        secs = max((float(c.get("duration") or c.get("time") or 0) for c in ET.parse(path).iter("testcase")), default=0)
        if secs > SECONDS[timeout] / 2:
            found.append((secs, label, timeout))
    return sorted(found, reverse=True), read


def report(bep):
    ci = os.environ.get("CI") == "true"
    try:
        timeouts = timed_out(bep)[0]
    except (OSError, ValueError) as err:
        timeouts = []
        print(f"test-times: no build events ({err})")
    for label in timeouts:
        print(f"test-times: TIMEOUT {label}: split it or speed it up")
    if timeouts and ci:
        print(f"::warning title=timed-out tests::{' '.join(timeouts)} (tools/static/test_times.py)")
    try:
        found, read = slow()
    except (OSError, subprocess.CalledProcessError, ET.ParseError) as err:
        print(f"test-times: durations not read ({err})")
        return 0
    print(f"test-times: {len(found)} of {read} tests over half their timeout [tier: report]")
    for secs, label, timeout in found[:10]:
        print(f"  {label:<50} {secs:>6.0f}s of {SECONDS[timeout]}s ({timeout})")
    if found and ci:
        secs, label, timeout = found[0]
        print(f"::warning title=slow tests::{len(found)} tests over half their Bazel timeout; "
              f"slowest {label} {secs:.0f}s of {SECONDS[timeout]}s (tools/static/test_times.py)")
    return 0


def main(argv):
    if len(argv) == 2 and argv[0] == "--timed-out":
        try:
            timeouts, failed = timed_out(argv[1])
        except (OSError, ValueError):
            return 1
        if timeouts and not failed:
            print(" ".join(timeouts))
            return 0
        return 1
    if len(argv) == 1:
        return report(argv[0])
    print("usage: tools/static/test_times.py [--timed-out] BEP", file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
