#!/usr/bin/env python3
"""The tests Bazel is running in this checkout, for the gate's TIMEOUT verdict (tools/gate.sh).

    python3 tools/ci/running.py watch FILE CHECKOUT    # rewrite FILE every few seconds while the parent lives

Bazel's progress line names only one of the tests it runs, so the list is read from the processes: each
test has TEST_TARGET in its environment, and its sandbox lies in this checkout's output base, which
Bazel names by the MD5 of the checkout's path. The gate's deadline ends the tests at once, so a watcher
writes the list while they run. FILE holds one line, the longest-running first:
`//pkg:target 140s, //pkg:other (shard 2) 12s`.
"""
import hashlib
import os
import sys
import time

EVERY_S = 3
MOST = 8  # names on the line; a runner runs 8 to 10 tests at once


def started(proc, pid):
    """Seconds after boot at which `pid` started."""
    with open("%s/%s/stat" % (proc, pid), "rb") as fh:
        fields = fh.read().rpartition(b")")[2].split()
    return int(fields[19]) / os.sysconf("SC_CLK_TCK")


def running(checkout, proc="/proc"):
    """[(name, seconds)] of the tests of `checkout`'s Bazel, the longest-running first."""
    mark = ("/%s/" % hashlib.md5(os.path.realpath(checkout).encode()).hexdigest()).encode()
    with open(proc + "/uptime") as fh:
        now = float(fh.read().split()[0])
    found = {}
    for pid in os.listdir(proc):
        if not pid.isdigit():
            continue
        try:
            with open("%s/%s/environ" % (proc, pid), "rb") as fh:
                env = dict(e.partition(b"=")[::2] for e in fh.read().split(b"\0"))
            name = env.get(b"TEST_TARGET")
            if not name or not any(mark in env.get(k, b"") for k in (b"TEST_SRCDIR", b"TEST_TMPDIR")):
                continue
            age = now - started(proc, pid)
        except (OSError, ValueError, IndexError):  # gone, or another user's
            continue
        name = name.decode("utf-8", "replace")
        if env.get(b"TEST_TOTAL_SHARDS", b"0") not in (b"0", b"1"):
            name += " (shard %d)" % (int(env.get(b"TEST_SHARD_INDEX", b"0")) + 1)
        found[name] = max(found.get(name, 0), age)
    return sorted(found.items(), key=lambda t: (-t[1], t[0]))


def line(tests):
    names = ["%s %ds" % (n, s) for n, s in tests[:MOST]]
    if len(tests) > MOST:
        names.append("and %d more" % (len(tests) - MOST))
    return ", ".join(names)


def watch(out, checkout):
    parent = os.getppid()
    while os.getppid() == parent:
        text = line(running(checkout))
        with open(out + ".tmp", "w") as fh:
            fh.write(text + "\n" if text else "")
        os.replace(out + ".tmp", out)
        time.sleep(EVERY_S)


def main(argv):
    if len(argv) != 3 or argv[0] != "watch":
        print("usage: running.py watch FILE CHECKOUT", file=sys.stderr)
        return 2
    watch(argv[1], argv[2])
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
