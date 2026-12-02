#!/usr/bin/env python3
"""Median, min, max of the third-party bench's figures over run*.out / run*.time in a directory."""
import glob, re, statistics, sys

d = sys.argv[1]
pats = {
    "games/s (one thread)": r"([\d.]+) games/s",
    "decisions/s (whole game incl. seat)": r"games/s, (\d+) decisions/s",
    "us/decision (whole)": r"per decision: ([\d.]+) us",
    "us/decision (engine only)": r"engine answering[^:]*: ([\d.]+) us per decision",
    "KB allocated/decision": r"per decision: [\d.]+ us, ([\d.]+) KB",
    "MB allocated/game (median)": r"allocated ([\d.]+) \[",
    "dealing ms": r"dealing a game: ([\d.]+) ms",
}
rows = {k: [] for k in pats}
rows["peak RSS MB"] = []
for f in sorted(glob.glob(d + "/run*.out")):
    t = open(f).read()
    for k, p in pats.items():
        m = re.search(p, t)
        if m:
            rows[k].append(float(m.group(1)))
    # state copy and fork figures at 50% / turn 5: first number of the median
    for k, p in {"state clone us @50%": r"at 50%.*\n\s+copy a position[^:]*: ([\d.]+)",
                 "fork_for_search us @turn5": r"turn 5:.*\n.*\n.*\n.*\n\s+fork for search[^:]*: ([\d.]+)",
                 "undo (answer+rollback) us @50%": r"at 50%.*\n.*\n.*\n\s+answer and come back[^:]*: ([\d.]+)"}.items():
        m = re.search(p, t)
        if m:
            rows.setdefault(k, []).append(float(m.group(1)))
for f in sorted(glob.glob(d + "/run*.time")):
    m = re.search(r"Maximum resident set size \(kbytes\): (\d+)", open(f).read())
    if m:
        rows["peak RSS MB"].append(int(m.group(1)) / 1024)
for k, v in rows.items():
    if v:
        print(f"{k}\t{statistics.median(v):.3f}\t{min(v):.3f}-{max(v):.3f}\t{len(v)}")
