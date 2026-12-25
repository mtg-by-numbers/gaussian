#!/usr/bin/env -S python3 -I
"""own_time.py CMD...: runs a test and ends its log with how much of its time was its own (#6697):

    own-time: 14012 of 43010 ms, 1.0 threads ready of 1 allowed, load 78.77

The rest is time its threads were ready to run and the machine gave them no processor: other programs,
or a limit on the whole job. .bazelrc puts this before every test (`--run_under`), and
tools/static/test_times.py takes the rest off the test's time.

The kernel counts how long each thread ran and how long it was ready but waited
(/proc/PID/task/TID/schedstat). Once a second [`own`] asks what that second's work would have taken
with every allowed processor free. A test that sleeps or waits for a lock is not ready, and keeps the
time. So does one that crowds itself: with more threads than it is allowed (RUST_TEST_THREADS, which
tools/build/tests.bzl sets to what the target may use; 1 without it), the waiting is its own doing.
"""
import os
import subprocess
import sys
import time

TICK = 1 / os.sysconf("SC_CLK_TCK")


def own(dt, ran, waited, allowed):
    """The seconds of a stretch of `dt` seconds the test would have needed with `allowed` free
    processors; its threads ran and waited `ran` and `waited` seconds, summed over them."""
    ready = (ran + waited) / dt  # threads ready at once
    if ready <= 1:
        return dt - min(waited, dt)  # the rest of the stretch nothing was ready: a sleep, a lock
    return min(dt, ran / min(ready, allowed))


def read(path):
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            return f.read()
    except OSError:  # it ended meanwhile
        return ""


def sample():
    """(seconds run by every process below this one, ended threads and children too;
    {thread: (seconds run, seconds waited)} of the live ones)."""
    ran, threads, me = 0.0, {}, os.getpid()
    pids = read(f"/proc/{me}/task/{me}/children").split()
    while pids:
        pid = pids.pop()
        # Fields 14 to 17, counted after the name, which may hold spaces: user and system ticks, the
        # process's own and those of its children that ended.
        ran += sum(map(int, read(f"/proc/{pid}/stat").rpartition(")")[2].split()[11:15])) * TICK
        try:
            tids = os.listdir(f"/proc/{pid}/task")
        except OSError:
            continue
        for tid in tids:
            at = f"/proc/{pid}/task/{tid}/"
            got = read(at + "schedstat").split()
            if len(got) == 3:
                threads[tid] = (int(got[0]) / 1e9, int(got[1]) / 1e9)
            pids += read(at + "children").split()
    return ran, threads


def stretch(before, after):
    """(ran, waited) between two samples. A thread that ended in between took its waiting with it, so
    the live threads' share of waiting stands for all the time that was run."""
    ran = max(0.0, after[0] - before[0])
    live = [(a - b, c - d) for t, (a, c) in after[1].items()
            for b, d in [before[1].get(t, (0, 0))] if a >= b and c >= d]
    seen, waited = sum(x for x, _ in live), sum(x for _, x in live)
    return (ran, waited * max(1.0, ran / seen)) if seen > 0 else (ran, waited)


def main(argv):
    try:
        allowed = max(1, int(os.environ.get("RUST_TEST_THREADS", "1")))
    except ValueError:
        allowed = 1
    start = now = time.monotonic()
    mine = ready = 0.0
    last = (0.0, {})
    p = subprocess.Popen(argv)
    while True:
        try:
            p.wait(timeout=1)
        except subprocess.TimeoutExpired:
            pass
        then, now = now, time.monotonic()
        if p.returncode is not None:
            mine += now - then  # the last part of a second: nothing left to read, all its own
            break
        this = sample()
        ran, waited = stretch(last, this)
        mine += own(now - then, ran, waited, allowed)
        ready += ran + waited
        last = this
    whole = now - start
    print(f"own-time: {mine * 1000:.0f} of {whole * 1000:.0f} ms, {ready / whole:.1f} threads ready of "
          f"{allowed} allowed, load {read('/proc/loadavg').split()[0]}", flush=True)
    return p.returncode if p.returncode >= 0 else 128 - p.returncode


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
