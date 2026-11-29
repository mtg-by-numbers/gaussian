#!/usr/bin/env python3
"""Hardware counters and time per bench unit, differenced like run.py (docs/hld/14-speed-alloc.md).

Each bench runs in the `gx-bench` binary at two counts; a counter's per-unit value is
`(C(n_large) - C(n_small)) / (n_large - n_small) / per`, so process start and setup cancel.
The counters are read with `perf stat` in groups small enough that none is multiplexed
(each group is its own pair of runs), every group with `task-clock` for time. Counters the
CPU or kernel does not expose are dropped and listed. With no usable `perf` it prints
"hw: skipped (no perf)" and exits 0. Report-only: it never fails on a number.

  python3 tools/bench/hw.py [--bin target/release/gx-bench] [--only transition@4,real_game@4]
                            [--repeats 5] [--scale 0 --target 0.4] [--pin CPU] [--procs K --cpus 0,2,4,...]
                            [--json OUT.json]

--pin CPU runs every process under `taskset -c CPU`. --procs K starts K copies of the large
run at once, copy i pinned to the i-th of --cpus, and reports each copy's time per unit
(the throughput-scaling measurement); the small run is taken alone. Wall clock moves with
load, frequency boost and the scheduler: read time with its spread, never alone.
"""

import argparse
import json
import os
import shutil
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
BIN = os.path.join(ROOT, "target", "release", "gx-bench")
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from run import COUNTS  # noqa: E402  (the suite's counts, scaled up here)

# Groups of at most four hardware counters (Zen has six; the NMI watchdog may hold one).
GROUPS = [
    ["cycles", "instructions", "branches", "branch-misses"],
    ["L1-dcache-loads", "L1-dcache-load-misses", "L1-icache-load-misses", "dTLB-load-misses"],
    # AMD: where a demand L1d miss was filled from (L2, L3 in this CCX, DRAM), and hardware-prefetch fills.
    ["ls_dmnd_fills_from_sys.local_l2", "ls_dmnd_fills_from_sys.local_ccx",
     "ls_dmnd_fills_from_sys.dram_io_all", "ls_hw_pf_dc_fills.all"],
    # Intel names for the last-level cache, used where the AMD ones are missing.
    ["LLC-loads", "LLC-load-misses"],
]
SHORT = {
    "task-clock": "ns", "cycles": "cycles", "instructions": "instr", "branches": "branches",
    "branch-misses": "br-miss", "L1-dcache-loads": "L1d-loads", "L1-dcache-load-misses": "L1d-miss",
    "L1-icache-load-misses": "L1i-miss", "dTLB-load-misses": "dTLB-miss",
    "ls_dmnd_fills_from_sys.local_l2": "fill-L2", "ls_dmnd_fills_from_sys.local_ccx": "fill-L3",
    "ls_dmnd_fills_from_sys.dram_io_all": "fill-DRAM", "ls_hw_pf_dc_fills.all": "hwpf-fill",
    "LLC-loads": "LLC-loads", "LLC-load-misses": "LLC-miss",
}


def supported(events):
    """The events `perf stat` counts on this machine, user space only."""
    ok = []
    for e in events:
        p = subprocess.run(["perf", "stat", "-x,", "-e", e + ":u", "true"], capture_output=True, text=True)
        if p.returncode == 0 and any(line.split(",")[2:3] == [e + ":u"] and line.split(",")[0][:1].isdigit()
                                     for line in p.stderr.splitlines()):
            ok.append(e)
    return ok


def prefix(pin):
    return ["taskset", "-c", str(pin)] if pin is not None else []


def stat_cmd(binary, bench, seats, n, events, pin):
    ev = ",".join(["task-clock"] + [e + ":u" for e in events])
    return prefix(pin) + ["perf", "stat", "-x,", "-e", ev, binary, bench, str(n), str(seats)]


def parse(stderr):
    out = {}
    for line in stderr.splitlines():
        f = line.split(",")
        if len(f) < 3 or not f[0][:1].isdigit():
            continue
        name = f[2].removesuffix(":u")
        # task-clock prints msec; keep nanoseconds.
        out[name] = float(f[0]) * (1e6 if name == "task-clock" else 1)
    return out


def run_once(cmd):
    p = subprocess.run(cmd, capture_output=True, text=True)
    if p.returncode != 0:
        raise RuntimeError((p.stderr.strip().splitlines() or ["failed"])[-1])
    return parse(p.stderr)


def run_many(cmds):
    """Start every command at once; their parsed counters, in order."""
    procs = [subprocess.Popen(c, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True) for c in cmds]
    outs = []
    for p in procs:
        _, err = p.communicate()
        if p.returncode != 0:
            raise RuntimeError((err.strip().splitlines() or ["failed"])[-1])
        outs.append(parse(err))
    return outs


def spread(vals):
    s = sorted(vals)
    mid = s[len(s) // 2]
    return (s[-1] - s[0]) / mid if mid else 0.0


def listing(binary):
    p = subprocess.run([binary, "--list"], capture_output=True, text=True)
    per = {}
    for line in p.stdout.splitlines():
        name, seats, n, waiting, _ = line.split("\t")
        if not waiting:
            per[(name, int(seats))] = int(n)
    return per


def measure(binary, bench, seats, per, groups, a):
    lo, hi = COUNTS.get(bench, (100, 500))
    scale = a.scale
    if not scale:
        # Auto: the large run takes about --target seconds.
        probe = run_once(stat_cmd(binary, bench, seats, hi, [], a.pin))["task-clock"] / 1e9
        scale = max(1, min(2000, round(a.target / max(probe, 1e-4))))
    lo, hi = lo * scale, hi * scale
    dn = (hi - lo) * per
    vals, smalls, larges = {}, {}, {}
    for events in groups:
        for _ in range(a.repeats):
            small = run_once(stat_cmd(binary, bench, seats, lo, events, a.pin))
            if a.procs > 1:
                cpus = a.cpus[: a.procs]
                bigs = run_many([stat_cmd(binary, bench, seats, hi, events, c) for c in cpus])
            else:
                bigs = [run_once(stat_cmd(binary, bench, seats, hi, events, a.pin))]
            for k, v in small.items():
                smalls.setdefault(k, []).append(v)
            for big in bigs:
                for k, v in big.items():
                    larges.setdefault(k, []).append(v)
                    vals.setdefault(k, []).append((v - small.get(k, 0.0)) / dn)
    row = {"bench": bench, "seats": seats, "scale": scale, "n_small": lo, "n_large": hi, "procs": a.procs, "pin": a.pin}
    for k, v in vals.items():
        s = sorted(v)
        # min: the fastest large run less the fastest small run, each count's least-disturbed run.
        low = (min(larges[k]) - min(smalls.get(k, [0.0]))) / dn
        row[k] = {"median": s[len(s) // 2], "min": low, "mean": sum(s) / len(s), "spread": spread(s),
                  "runs": len(s)}
    return row


STAT = "median"


def med(row, k):
    return row[k][STAT] if k in row else None


def table(rows):
    cols = ["task-clock", "instructions", "cycles", "branch-misses", "L1-dcache-loads", "L1-dcache-load-misses",
            "ls_dmnd_fills_from_sys.local_l2", "ls_dmnd_fills_from_sys.local_ccx",
            "ls_dmnd_fills_from_sys.dram_io_all", "ls_hw_pf_dc_fills.all", "L1-icache-load-misses",
            "dTLB-load-misses", "LLC-loads", "LLC-load-misses"]
    cols = [c for c in cols if any(c in r for r in rows)]
    print(f"{'bench':16} " + " ".join(f"{SHORT.get(c, c):>10}" for c in cols)
          + f" {'ns sprd':>8} {'IPC':>5} {'br-miss%':>8} {'L1d-miss%':>9}")
    for r in rows:
        line = f"{r['bench'] + '@' + str(r['seats']):16} "
        line += " ".join(f"{med(r, c):>10,.1f}" if c in r else f"{'-':>10}" for c in cols)
        ns = r.get("task-clock", {})
        ipc = (med(r, "instructions") / med(r, "cycles")) if med(r, "cycles") else None
        br = (100 * med(r, "branch-misses") / med(r, "branches")) if med(r, "branches") else None
        l1 = (100 * med(r, "L1-dcache-load-misses") / med(r, "L1-dcache-loads")) if med(r, "L1-dcache-loads") else None
        line += f" {100 * ns.get('spread', 0):>7.1f}%"
        line += f" {ipc:>5.2f}" if ipc else f" {'-':>5}"
        line += f" {br:>8.3f}" if br is not None else f" {'-':>8}"
        line += f" {l1:>9.2f}" if l1 is not None else f" {'-':>9}"
        print(line)
    print(f"per unit, {STAT}s; ns from task-clock; 'ns sprd' is (max - min) / median over every run")


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--bin", default=BIN)
    ap.add_argument("--only", default="transition@4,search_mark@4,fork@4,real_game@4")
    ap.add_argument("--repeats", type=int, default=5)
    ap.add_argument("--scale", type=int, default=0,
                    help="multiplies run.py's counts; 0 (default) picks one per bench from --target")
    ap.add_argument("--target", type=float, default=0.4, help="seconds per large run when --scale is 0")
    ap.add_argument("--pin", type=int)
    ap.add_argument("--procs", type=int, default=1)
    ap.add_argument("--cpus", default="", help="comma-separated CPUs for --procs")
    ap.add_argument("--time-only", action="store_true", help="only task-clock, cycles and instructions")
    ap.add_argument("--stat", choices=["median", "min"], default="median",
                    help="min reads through a busy machine (a run can only be slowed by others)")
    ap.add_argument("--json")
    a = ap.parse_args()
    global STAT
    STAT = a.stat
    a.cpus = [int(c) for c in a.cpus.split(",") if c]
    if a.procs > 1 and len(a.cpus) < a.procs:
        ap.error("--procs K needs K CPUs in --cpus")
    if not shutil.which("perf"):
        print("hw: skipped (no perf)")
        return 0
    if a.pin is not None and not shutil.which("taskset"):
        print("hw: skipped (no taskset)")
        return 0
    if not os.path.exists(a.bin):
        print(f"hw: skipped (no {a.bin}; cargo build --release -p gx-bench)")
        return 0
    wanted = [["cycles", "instructions"]] if a.time_only else GROUPS
    groups, dropped = [], []
    for g in wanted:
        ok = supported(g)
        dropped += [e for e in g if e not in ok]
        if ok:
            groups.append(ok)
    if not groups or "instructions" not in groups[0]:
        print("hw: skipped (no perf)")
        return 0
    if "ls_dmnd_fills_from_sys.local_ccx" in sum(groups, []):
        groups = [g for g in groups if not g[0].startswith("LLC")]
        dropped = [d for d in dropped if not d.startswith("LLC")]
    per = listing(a.bin)
    rows = []
    for item in a.only.split(","):
        name, _, seats = item.partition("@")
        seats = int(seats or 4)
        if (name, seats) not in per:
            print(f"hw: {item}: no such bench or it is waiting", file=sys.stderr)
            continue
        try:
            rows.append(measure(a.bin, name, seats, per[(name, seats)], groups, a))
        except RuntimeError as e:
            print(f"hw: {item}: {e}", file=sys.stderr)
    pin = f"pinned to CPU {a.pin}" if a.pin is not None else "unpinned"
    if a.procs > 1:
        pin = f"{a.procs} copies at once on CPUs {a.cpus[:a.procs]}"
    print(f"hw: {a.bin}, {a.repeats} repeats per group, counts x{a.scale or 'auto'}, {pin}")
    if dropped:
        print("hw: not counted here: " + ", ".join(dropped))
    table(rows)
    if a.json:
        with open(a.json, "w") as f:
            json.dump({"bin": a.bin, "groups": groups, "dropped": dropped, "results": rows}, f, indent=1)
            f.write("\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
