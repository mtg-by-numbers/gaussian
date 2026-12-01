#!/usr/bin/env python3
"""Is the pins workflow's bench re-measurement due? Prints 1 or 0 and why.

A full re-measurement is about two runner-hours over the bench shards, and the merge queue shares
those runners, so it never runs on a push. It is due on a manual run, or on the one daily schedule
run at BENCH_HOUR (UTC) when the census floors changed or the diff from the baseline's commit to HEAD
touches a path the bench builds (tools/bench/paths.py) or cannot be read.

  python3 tools/bench/due.py --event EVENT [--census-changed] [--hour H] [--baseline FILE]
"""
import argparse
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import paths  # noqa: E402

BASELINE = os.path.join(paths.ROOT, "docs", "hld", "spec", "bench-baseline.json")
BENCH_HOUR = 6  # UTC: a pins cron hour ("41 */2"), quiet for the merge queue


def due(event, census_changed, files, prefs, hour=BENCH_HOUR):
    """(due, why). `files` is the changed files since the baseline's commit, None when unknown."""
    if event == "workflow_dispatch":
        return True, "a manual run"
    if event != "schedule":
        return False, f"a {event or 'push'} run never re-measures (the queue shares the runners)"
    if hour != BENCH_HOUR:
        return False, f"schedule run at {hour:02d}Z; the bench runs at {BENCH_HOUR:02d}Z"
    if census_changed:
        return True, "the census floors changed"
    if files is None:
        return True, "the diff since the baseline cannot be read"
    hit = paths.touched(files, prefs)
    if hit:
        return True, f"{len(hit)} benchmarked paths changed, e.g. {hit[0]}"
    return False, f"no benchmarked path changed ({len(files)} files)"


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--event", default="")
    ap.add_argument("--census-changed", action="store_true")
    ap.add_argument("--hour", type=int, default=None, help="UTC hour (default: now)")
    ap.add_argument("--baseline", default=BASELINE)
    a = ap.parse_args(argv)
    import datetime
    hour = a.hour if a.hour is not None else datetime.datetime.now(datetime.timezone.utc).hour
    files = prefs = None
    if a.event == "schedule" and hour == BENCH_HOUR and not a.census_changed:
        with open(a.baseline) as f:
            ref = json.load(f).get("commit")
        files = paths.changed_files(ref) if ref else None
        try:
            prefs = paths.prefixes(paths.load_meta()) if files is not None else None
        except (RuntimeError, OSError, ValueError):
            files = None  # the cargo graph cannot be read: measure
    ok, why = due(a.event, a.census_changed, files, prefs, hour)
    print(f"{int(ok)} {why}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
