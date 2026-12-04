#!/usr/bin/env python3
"""Probe the hardware instruction counter (`perf stat -e instructions:u`) on this host.

The merge-queue gate counts instructions under Callgrind (`tools/bench/regress.py`). The hardware
counter reads a different number, about 100x faster, and two host questions decide whether it can
ever be the gate's: does every runner expose the counter, and do two hosts report the same count
for the same binary? This tool answers both per host; it changes no gate (report-only, no verdict).

  python3 tools/bench/perf_probe.py [--rows a@4,b@4] [--repeats 10] [--out FILE.json] [--no-build]
  python3 tools/bench/perf_probe.py --compare A.json B.json
  python3 tools/bench/perf_probe.py --against-baseline [--no-build]

A measure run preflights the counter first: `perf` on PATH, `/proc/sys/kernel/perf_event_paranoid`,
and a `perf stat -x, -e instructions:u true` probe. When the counter is missing or `<not supported>`
it prints one line `perf-probe: NO COUNTER (<reason>)` and exits 3: an answer, not a crash.

Each row runs `run.COUNTS`' two counts natively under `perf stat -x, -e instructions:u` exactly as
`run.perf` does, but from a fixed-length symlink with `run.MEASURE_ENV` (as `run.callgrind` does, so
the stack and the path do not move the count), `--repeats` times, and differences them per unit the
way `run.measure` does. Rows run one at a time: a hardware count moves with load, so two rows at
once would measure the load.

The JSON holds the rows (median, min, max, `run.spread`, seconds per pair), the environment the
counts depend on (`run.environment("perf")`: counter, compiler, C library, CPU family/model/stepping,
kernel), the binary's SHA-256 and the commit. `--compare` puts two such files side by side (both
medians, their difference in percent, the larger of the two spreads) and refuses two different
binaries (exit 2), so one build is ever compared across hosts. `--against-baseline` prints each
gated row's median beside the committed Callgrind count and their ratio: different counters, so a
ratio is reported, never a verdict.
"""

import argparse
import json
import os
import shutil
import statistics
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import regress as r  # noqa: E402
import run  # noqa: E402

ROOT = run.ROOT
SCHEMA = 1
EVENT = "instructions:u"
REPEATS = 10
PARANOID = "/proc/sys/kernel/perf_event_paranoid"
EXIT_NO_COUNTER = 3
EXIT_BAD_COMPARE = 2


def paranoid():
    """`kernel.perf_event_paranoid` (0-3, higher is stricter), or None when it cannot be read."""
    try:
        with open(PARANOID) as f:
            return int(f.read().strip())
    except (OSError, ValueError):
        return None


def parse_count(stderr):
    """The instructions count from `perf stat -x,` on stderr, or None when the counter is absent.
    The fields are count,unit,event,run-time,percent (the same column `run.perf` reads)."""
    for line in (stderr or "").splitlines():
        f = line.split(",")
        if len(f) > 2 and f[2].strip().startswith("instructions") and f[0].strip().isdigit():
            return int(f[0])
    return None


def preflight():
    """(why the counter cannot be used, or None) and the paranoid value; one `true` run proves it."""
    if not shutil.which("perf"):
        return "perf is not on PATH", paranoid()
    par = paranoid()
    try:
        p = subprocess.run(["perf", "stat", "-x,", "-e", EVENT, "true"],
                           capture_output=True, text=True, timeout=60)
    except (OSError, subprocess.TimeoutExpired) as e:
        return f"perf stat failed: {e}", par
    err = p.stderr or ""
    if p.returncode != 0:
        return ((err.strip().splitlines() or [f"perf stat exited {p.returncode}"])[-1]), par
    if "<not supported>" in err:
        return f"{EVENT} is <not supported> on this host", par
    if parse_count(err) is None:
        return "perf stat reported no instructions count", par
    return None, par


def count(name, seats, n, cwd):
    """One native run under the hardware counter: `./gx-bench` from `cwd` (the fixed-length link),
    with `run.MEASURE_ENV`, as `run.callgrind` runs it. Returns (instructions, None) or (None, why).
    `perf` is resolved here: MEASURE_ENV's PATH is the fixed `/usr/bin:/bin`, so a child that looks
    it up itself would find a different `perf` than the one this tool preflighted."""
    try:
        p = subprocess.run([shutil.which("perf") or "perf", "stat", "-x,", "-e", EVENT, "./gx-bench",
                            name, str(n), str(seats)],
                           capture_output=True, text=True, env=run.MEASURE_ENV, cwd=cwd, timeout=run.timeout())
    except subprocess.TimeoutExpired:
        return None, f"timed out after {run.timeout():.0f} s ({run.TIMEOUT_ENV})"
    if p.returncode != 0:
        return None, ((p.stderr or "").strip().splitlines() or ["failed"])[-1]
    ir = parse_count(p.stderr)
    return (ir, None) if ir is not None else (None, "no count")


def measure(bench, repeats):
    """One row: `repeats` lo/hi pairs, differenced per unit as `run.measure` does."""
    name, seats, per = bench["bench"], bench["seats"], bench["per"]
    lo, hi = run.COUNTS.get(name, (100, 500))
    row = dict(bench, backend="perf", n_small=lo, n_large=hi)
    units, secs = [], []
    with tempfile.TemporaryDirectory(prefix="pp", dir=run.scratch()) as tmp:
        os.symlink(os.path.abspath(run.binary()), os.path.join(tmp, "gx-bench"))
        for _ in range(repeats):
            t0 = time.perf_counter()
            a, err = count(name, seats, lo, tmp)
            b, err2 = count(name, seats, hi, tmp) if a is not None else (None, err)
            secs.append(time.perf_counter() - t0)
            if a is None or b is None:
                row["error"] = " ".join(x for x in (err, err2) if x)
                return row
            units.append((b - a) / ((hi - lo) * per))
    row.update(instructions=round(statistics.median(units), 1),
               min=round(min(units), 1), max=round(max(units), 1), spread=run.spread(units),
               runs=[round(u, 1) for u in units], seconds_per_pair=round(statistics.median(secs), 3))
    return row


def measure_rows(keys, listed, repeats):
    """The rows in `keys` order, one at a time; a row the suite cannot run says why instead."""
    rows = []
    for k in keys:
        b = listed[k]
        why = b.get("waiting") or r.skipped(b["bench"], b["seats"])
        if why:
            rows.append(dict(b, skipped=why))
            continue
        print(f"perf-probe: {k}", file=sys.stderr, flush=True)
        rows.append(measure(b, repeats))
    return rows


def table(rows):
    print(f"{'row':24} {'instr/unit':>14} {'min':>14} {'max':>14} {'spread':>8} {'s/pair':>7}")
    for row in rows:
        k = r.key(row)
        if row.get("instructions") is None:
            print(f"{k:24} {'not run':>14}  {row.get('error') or row.get('skipped') or ''}")
            continue
        print(f"{k:24} {row['instructions']:>14,.1f} {row['min']:>14,.1f} {row['max']:>14,.1f} "
              f"{100 * row['spread']:>7.3f}% {row['seconds_per_pair']:>7.2f}")


def compare(a, b):
    """Per row of either file: both medians, the difference in percent and the larger spread;
    None when the two files did not measure the same binary."""
    sa, sb = a.get("binary_sha256"), b.get("binary_sha256")
    if not sa or not sb or sa != sb:
        return None
    left = {r.key(x): x for x in a.get("results", [])}
    right = {r.key(x): x for x in b.get("results", [])}
    out = []
    for k in dict.fromkeys(list(left) + list(right)):
        x, y = left.get(k, {}), right.get(k, {})
        row = {"row": k, "a": x.get("instructions"), "b": y.get("instructions"),
               "diff_pct": None, "spread_a": x.get("spread"), "spread_b": y.get("spread")}
        if row["a"] is not None and row["b"]:
            row["diff_pct"] = 100 * (row["b"] - row["a"]) / row["a"]
        out.append(row)
    return out


def table_compare(a, b, rows):
    def num(x):
        return f"{x:>14,.1f}" if x is not None else f"{'-':>14}"

    def sp(x):
        return f"{100 * x:>8.3f}%" if x is not None else f"{'-':>9}"

    print(f"{'row':24} {'A median':>14} {'B median':>14} {'diff':>9} {'A spread':>9} {'B spread':>9} {'larger':>8}")
    for row in rows:
        d = f"{row['diff_pct']:>+8.3f}%" if row["diff_pct"] is not None else f"{'-':>9}"
        big = max([s for s in (row["spread_a"], row["spread_b"]) if s is not None], default=None)
        print(f"{row['row']:24} {num(row['a'])} {num(row['b'])} {d} {sp(row['spread_a'])} "
              f"{sp(row['spread_b'])} {sp(big)}")
    print(f"perf-probe: A {str(a.get('commit'))[:10]}, B {str(b.get('commit'))[:10]}, "
          f"one binary ({str(a.get('binary_sha256'))[:12]})")


def compare_files(a_path, b_path):
    with open(a_path) as fa, open(b_path) as fb:
        a, b = json.load(fa), json.load(fb)
    rows = compare(a, b)
    if rows is None:
        print(f"perf-probe: REFUSED: different binaries ({str(a.get('binary_sha256'))[:12]} against "
              f"{str(b.get('binary_sha256'))[:12]}); only one build is ever compared across hosts")
        return EXIT_BAD_COMPARE
    table_compare(a, b, rows)
    return 0


def against_baseline(rows, base):
    """The counting-probe median beside the committed Callgrind count. Different counters: a ratio, no verdict."""
    old = {r.key(x): x for x in base.get("results", [])}
    print(f"perf-probe: hardware count beside Callgrind (baseline {str(base.get('commit'))[:10]}): "
          "different counters, so the ratio is reported and no row is judged")
    print(f"{'row':24} {'perf median':>14} {'callgrind':>14} {'ratio':>8}")
    for row in rows:
        k = r.key(row)
        cg = (old.get(k) or {}).get("instructions")
        perf = row.get("instructions")
        ratio = f"{perf / cg:>8.3f}" if perf is not None and cg else f"{'-':>8}"
        if perf is None:
            print(f"{k:24} {'not run':>14} {'-' if cg is None else f'{cg:>14,.1f}'} {ratio}  "
                  f"{row.get('error') or row.get('skipped') or ''}")
        elif cg is None:
            print(f"{k:24} {perf:>14,.1f} {'no baseline':>14} {ratio}")
        else:
            print(f"{k:24} {perf:>14,.1f} {cg:>14,.1f} {ratio}")


def gated_rows():
    """The gate's rows, read through regress.py's own merge of the baseline and gate-rows.json."""
    base = r.load(r.BASELINE)
    return r.gate_config(base, r.load_gate_rows(r.GATE_ROWS))[2]


def doc(rows, par, repeats, digest):
    """The run's JSON: the rows, the environment the counts depend on, the binary and the commit."""
    env = dict(run.environment("perf"), perf_event_paranoid=par)
    if hasattr(os, "getloadavg"):
        env["load"] = [round(x, 1) for x in os.getloadavg()]
    return {"schema": SCHEMA, "counter": f"perf stat -x, -e {EVENT}", "repeats": repeats,
            "commit": run.commit(), "binary_sha256": digest, "env": env, "results": rows,
            "date": time.strftime("%Y-%m-%d %H:%M UTC", time.gmtime())}


def write(path, document):
    os.makedirs(os.path.dirname(os.path.abspath(path)), exist_ok=True)
    with open(path, "w") as f:
        json.dump(document, f, indent=1)
        f.write("\n")


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--rows", help="rows to probe (comma-separated bench@seats; default: the gated rows)")
    ap.add_argument("--repeats", type=int, default=REPEATS)
    ap.add_argument("--out", default=os.path.join(ROOT, "target", "perf-probe.json"))
    ap.add_argument("--no-build", action="store_true")
    ap.add_argument("--compare", nargs=2, metavar=("A", "B"))
    ap.add_argument("--against-baseline", action="store_true",
                    help="print each gated row's count beside the committed Callgrind count and their ratio")
    a = ap.parse_args(argv)
    if a.compare:
        return compare_files(a.compare[0], a.compare[1])
    reason, par = preflight()
    if reason:
        print(f"perf-probe: NO COUNTER ({reason})")
        return EXIT_NO_COUNTER
    if a.repeats < 1:
        print("perf-probe: FAIL: --repeats must be at least 1")
        return 1
    keys = [k for k in (a.rows.split(",") if a.rows else gated_rows()) if k]
    if not a.no_build and (not shutil.which("cargo") or not r.build()):
        print("perf-probe: FAIL: cargo build --release -p gx-bench failed")
        return 1
    if not os.path.exists(run.BIN):
        print(f"perf-probe: FAIL: {run.BIN} is absent; build it (drop --no-build)")
        return 1
    digest = run.pin_binary()
    listed = {r.key(b): b for b in run.listing()}
    unknown = [k for k in keys if k not in listed]
    if unknown:
        print(f"perf-probe: FAIL: the suite does not list {', '.join(unknown)}")
        return 1
    rows = measure_rows(keys, listed, a.repeats)
    if run.sha256(run.binary()) != digest:
        print("perf-probe: the measured binary changed during the run; nothing written")
        return 1
    if a.against_baseline:
        against_baseline(rows, r.load(r.BASELINE))
        return 0
    write(a.out, doc(rows, par, a.repeats, digest))
    table(rows)
    print(f"perf-probe: wrote {a.out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
