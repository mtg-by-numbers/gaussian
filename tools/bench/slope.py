#!/usr/bin/env python3
"""Refuse a per-decision board rescan by gating scaling slopes (docs/hld/14-speed-alloc.md).

Each gated `(op, axis)` pair in `tools/bench/gate-slopes.json` is measured at two points of its
axis (low and high) by Callgrind `Ir` differenced at two iteration counts (`tools/bench/scale.py`
method, run from a fixed-length symlink in `run.MEASURE_ENV` under `run.scratch()`). Ops that
restore their position each iteration subtract `restore` measured at the same point. The two-point
slope `(y_hi - y_lo) / (x_hi - x_lo)` (Ir per added unit of the axis) is compared against the
pair's ceiling.

The gate is one-sided: a smaller slope passes without an edit, so concurrent pull requests never
touch `gate-slopes.json`. A missing pair or a pair over its ceiling fails when `mode` is
`"enforce"`, and prints and passes when `mode` is `"report"` or `--report` is passed.

  python3 tools/bench/slope.py [--slopes FILE] [--from FILE.json] [--no-build]
                               [--pairs op@axis,...] [--changed-since REF]
                               [--jobs N] [--report] [--json OUT]
  python3 tools/bench/slope.py --refresh [--slopes FILE] [--from FILE.json] [--no-build] [--force]

Without valgrind it prints a loud skip and exits 0 locally, and fails under CI=true.
"""

import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import paths  # noqa: E402
import run  # noqa: E402
import scale  # noqa: E402

ROOT = run.ROOT
GATE_SLOPES = os.path.join(ROOT, "tools", "bench", "gate-slopes.json")
MODES = ("report", "enforce")


# The board every pair starts from: the sweep's base, and no used link row.
BASE = dict(scale.BASE, **{f: 0 for f in scale.GATED_FIELDS})


def point_key(pt):
    """A point's name: the sweep's key and the gated-only fields."""
    return ",".join(str(pt[f]) for f in scale.FIELDS + scale.GATED_FIELDS)


def key(row):
    return f"{row['op']}@{row['axis']}"


def axis_ends(axis):
    """(low, high) sweep points for `axis` on gaussian."""
    vals = scale.GATED_AXES[axis] if axis in scale.GATED_AXES else scale.AXES[axis]
    vals = vals["gaussian"] if isinstance(vals, dict) else vals
    return vals[0], vals[-1]


def axis_x(axis, value, seats=None):
    """The x-coordinate on `axis`: total permanents on `perms`, else the axis value directly."""
    if axis == "perms":
        return value * (scale.BASE["seats"] if seats is None else seats)
    return value


def slope_of(axis, lo_val, hi_val, y_lo, y_hi, seats=None):
    """Two-point slope in Ir per added unit of `axis`."""
    dx = axis_x(axis, hi_val, seats) - axis_x(axis, lo_val, seats)
    if dx <= 0:
        raise ValueError(f"{axis}: high value {hi_val} must exceed low value {lo_val}")
    sl = (y_hi - y_lo) / dx
    return 0.0 if sl == 0.0 else sl


def gate_config(doc):
    """(mode, rows) from a gate-slopes document."""
    mode = doc.get("mode", "report")
    if mode not in MODES:
        raise ValueError(f"mode is {mode!r}; want one of {', '.join(MODES)}")
    rows = list(doc.get("rows", []))
    return mode, rows


def select_rows(rows, wanted):
    """`rows` narrowed to `wanted` (`op@axis` names, in config order); unknown pairs fail."""
    gated = {key(r) for r in rows}
    unknown = [k for k in wanted if k not in gated]
    if unknown:
        raise ValueError(f"not gated pairs: {', '.join(unknown)}")
    want = set(wanted)
    return [r for r in rows if key(r) in want]


def load(path):
    with open(path) as f:
        return json.load(f)


def load_measurements(doc, rows):
    """Decode `--from` JSON into `{op@axis: measurement}` from either slope output or bench-scaling.json."""
    if "measurements" in doc:
        return {key(m): m for m in doc["measurements"]}
    if "sweeps" in doc and "gaussian" in doc["sweeps"]:
        by_axis = {}
        for r in doc["sweeps"]["gaussian"]:
            by_axis.setdefault(r["axis"], {})[r["value"]] = r
        out = {}
        for row in rows:
            op, axis = row["op"], row["axis"]
            lo, hi = row.get("from"), row.get("to")
            if lo is None or hi is None:
                lo, hi = axis_ends(axis)
            pts = by_axis.get(axis, {})
            if lo in pts and hi in pts and op in pts[lo] and op in pts[hi]:
                out[key(row)] = {
                    "op": op,
                    "axis": axis,
                    "from": lo,
                    "to": hi,
                    "y_lo": pts[lo][op],
                    "y_hi": pts[hi][op],
                }
        return out
    raise ValueError("input JSON has neither 'measurements' nor 'sweeps.gaussian'")


def compare(cfg, measured, rows=None):
    """Verdicts for each gated `(op, axis)` pair.

    `measured` maps `op@axis` to `{"y_lo", "y_hi", "from", "to", ...}` (or `{"slope": ...}`),
    or `{"error": ...}`. A gated pair absent from `measured` is always a failure, never a skip.
    """
    _, gated = gate_config(cfg)
    rows = gated if rows is None else rows
    out = []
    for row in rows:
        k = key(row)
        axis = row["axis"]
        lo, hi = row.get("from"), row.get("to")
        if lo is None or hi is None:
            lo, hi = axis_ends(axis)
        ceiling = row.get("ceiling")
        base = row.get("baseline")
        note = row.get("note", "")
        v = {
            "row": k,
            "op": row["op"],
            "axis": axis,
            "from": lo,
            "to": hi,
            "baseline": base,
            "ceiling": ceiling,
            "slope": None,
            "y_lo": None,
            "y_hi": None,
            "note": note,
            "verdict": "",
            "fails": False,
            "message": "",
        }
        m = measured.get(k)
        if ceiling is None:
            v.update(
                verdict="no ceiling",
                fails=True,
                message=f"pair {k} has no ceiling in tools/bench/gate-slopes.json",
            )
        elif m is None:
            v.update(
                verdict="missing",
                fails=True,
                message=f"pair {k} is gated but was not measured; restore the op/axis or drop it from gate-slopes.json",
            )
        elif m.get("error") is not None:
            v.update(
                verdict="error",
                fails=True,
                message=f"pair {k} failed to measure: {m['error']}",
            )
        else:
            m_lo = m.get("from", lo)
            m_hi = m.get("to", hi)
            if m.get("slope") is not None:
                sl = float(m["slope"]) + 0.0
            elif m.get("y_lo") is not None and m.get("y_hi") is not None:
                sl = slope_of(axis, m_lo, m_hi, float(m["y_lo"]), float(m["y_hi"]))
            else:
                v.update(
                    verdict="missing",
                    fails=True,
                    message=f"pair {k} measurement has neither 'slope' nor ('y_lo', 'y_hi')",
                )
                out.append(v)
                continue
            v["slope"] = sl
            v["y_lo"] = m.get("y_lo")
            v["y_hi"] = m.get("y_hi")
            if sl > float(ceiling):
                v.update(
                    verdict="REGRESSED",
                    fails=True,
                    message=f"pair {k} slope {sl:.1f} Ir/unit exceeds ceiling {float(ceiling):.1f} Ir/unit "
                            f"(possible board rescan; recover it or owner-approve tools/bench/slope.py --refresh)",
                )
            elif base is not None and sl < float(base):
                v["verdict"] = "better"
            elif base is not None and sl == float(base):
                v["verdict"] = "equal"
            else:
                v["verdict"] = "ok"
        out.append(v)
    return out


def table(verdicts, title=""):
    lines = []
    if title:
        lines.append(title)
    lines.append(f"{'pair':22} {'points':>9} {'base':>8} {'now':>8} {'ceiling':>8}  {'verdict':10} note")

    def num(x):
        return f"{x:>8.1f}" if x is not None else f"{'-':>8}"

    for v in verdicts:
        pts = f"{v['from']}..{v['to']}"
        lines.append(
            f"{v['row']:22} {pts:>9} {num(v['baseline'])} {num(v['slope'])} {num(v['ceiling'])}  "
            f"{v['verdict']:10} {v['note']}"
        )
    return "\n".join(lines)


def verdict_lines(verdicts, mode):
    """The closing lines and exit status for `mode`."""
    bad = [v for v in verdicts if v["fails"]]
    lines = [f"bench-slope: {v['message']}" for v in bad]
    if not bad:
        lines.append(f"bench-slope: PASS ({len(verdicts)} pairs, mode {mode})")
        return lines, 0
    if mode == "report":
        lines.append(
            f"bench-slope: report mode: would FAIL on {len(bad)} row(s); passing "
            f'(arm with "mode": "enforce" in tools/bench/gate-slopes.json)'
        )
        return lines, 0
    lines.append(f"bench-slope: FAIL on {len(bad)} row(s)")
    return lines, 1


def callgrind_point(op_name, n, pt):
    """Total Callgrind Ir for one `--scale` run from a fixed-length symlink in `run.MEASURE_ENV`."""
    with tempfile.TemporaryDirectory(prefix="slope", dir=run.scratch()) as tmp:
        out = os.path.join(tmp, "cg.out")
        os.symlink(os.path.abspath(run.binary()), os.path.join(tmp, "gx-bench"))
        cmd = [
            "nice", "-n", "19", "valgrind", "--tool=callgrind", "--vgdb=no",
            f"--callgrind-out-file={out}", "./gx-bench", "--scale", op_name, str(n),
        ] + [str(pt[f]) for f in scale.FIELDS + scale.GATED_FIELDS]
        try:
            p = subprocess.run(
                cmd,
                capture_output=True,
                text=True,
                env=run.MEASURE_ENV,
                cwd=tmp,
                timeout=run.timeout(),
            )
        except subprocess.TimeoutExpired:
            return None, f"timed out after {run.timeout():.0f} s ({run.TIMEOUT_ENV})"
        if p.returncode != 0:
            err = (p.stderr.strip().splitlines() or ["failed"])[-1]
            return None, err
        with open(out) as f:
            for line in f:
                if line.startswith("summary:") or line.startswith("totals:"):
                    return int(line.split()[1]), None
        return None, "no callgrind summary line"


def per_unit(op, pt):
    """Differenced Callgrind Ir per unit of `op` at board point `pt`."""
    lo_n, hi_n = scale.COUNTS.get(op, scale.DEFAULT_COUNT)
    op_name = scale.OPS["gaussian"][op]
    ia, err = callgrind_point(op_name, lo_n, pt)
    if err:
        return None, err
    ib, err = callgrind_point(op_name, hi_n, pt)
    if err:
        return None, err
    return (ib - ia) / (hi_n - lo_n), None


def measure_pairs(rows, jobs=None):
    """Measure all unique `(op, point)` jobs for `rows` in parallel and return `{op@axis: measurement}`."""
    digest = run.pin_binary()
    pts = {}
    needed = set()
    specs = []
    for row in rows:
        op, axis = row["op"], row["axis"]
        lo, hi = row.get("from"), row.get("to")
        if lo is None or hi is None:
            lo, hi = axis_ends(axis)
        lo_pt = dict(BASE, **{axis: lo})
        hi_pt = dict(BASE, **{axis: hi})
        k_lo, k_hi = point_key(lo_pt), point_key(hi_pt)
        pts[k_lo], pts[k_hi] = lo_pt, hi_pt
        needed.add((op, k_lo))
        needed.add((op, k_hi))
        if op in scale.RESTORES:
            needed.add(("restore", k_lo))
            needed.add(("restore", k_hi))
        specs.append((row, lo, hi, k_lo, k_hi))

    job_list = sorted(needed)
    raw = {}
    errs = {}

    def one(item):
        op, k = item
        val, err = per_unit(op, pts[k])
        return item, val, err

    max_w = jobs if jobs else run.workers(len(job_list))
    with ThreadPoolExecutor(max_workers=max(1, min(max_w, len(job_list) or 1))) as ex:
        for (op, k), val, err in ex.map(one, job_list):
            if err:
                errs[(op, k)] = err
            else:
                raw[(op, k)] = val
                print(f"slope: {op} {k} {val:,.1f}", file=sys.stderr, flush=True)

    if run.sha256(run.binary()) != digest:
        raise RuntimeError("the measured binary changed during the run")

    out = {}
    for row, lo, hi, k_lo, k_hi in specs:
        op, axis = row["op"], row["axis"]
        k = key(row)
        checks = [(op, k_lo), (op, k_hi)]
        if op in scale.RESTORES:
            checks += [("restore", k_lo), ("restore", k_hi)]
        bad = next((errs[c] for c in checks if c in errs), None)
        if bad is not None:
            out[k] = {"op": op, "axis": axis, "from": lo, "to": hi, "error": bad}
            continue
        y_lo = raw[(op, k_lo)] - (raw[("restore", k_lo)] if op in scale.RESTORES else 0.0)
        y_hi = raw[(op, k_hi)] - (raw[("restore", k_hi)] if op in scale.RESTORES else 0.0)
        sl = slope_of(axis, lo, hi, y_lo, y_hi)
        out[k] = {
            "op": op,
            "axis": axis,
            "from": lo,
            "to": hi,
            "y_lo": round(y_lo, 1),
            "y_hi": round(y_hi, 1),
            "slope": round(sl, 2) + 0.0,
        }
    return out


def build():
    b = subprocess.run(["nice", "-n", "19", "cargo", "build", "--release", "-q", "-p", "gx-bench"], cwd=ROOT)
    return b.returncode == 0


def merge_refresh(old, verdicts, force=False):
    """Updated gate-slopes document with refreshed baselines (and ceilings only when `--force`)."""
    by_key = {v["row"]: v for v in verdicts}
    rows = []
    for row in old.get("rows", []):
        r = dict(row)
        v = by_key.get(key(r))
        if v and v["slope"] is not None:
            new_sl = round(v["slope"], 1)
            r["baseline"] = new_sl
            if force and (r.get("ceiling") is None or new_sl > float(r["ceiling"])):
                r["ceiling"] = new_sl
        rows.append(r)
    doc = dict(old)
    doc["commit"] = run.commit()
    doc["rows"] = rows
    return doc


def write_config(path, doc):
    with open(path, "w") as f:
        json.dump(doc, f, indent=1)
        f.write("\n")


def refresh(a):
    old = load(a.slopes)
    _, rows = gate_config(old)
    if a.from_file:
        measured = load_measurements(load(a.from_file), rows)
    else:
        if not shutil.which("valgrind"):
            print("bench-slope: refresh: valgrind is not on PATH")
            return 1
        if not a.no_build and not build():
            print("bench-slope: refresh: cargo build --release -p gx-bench failed")
            return 1
        measured = measure_pairs(rows, jobs=a.jobs)
    verdicts = compare(old, measured, rows)
    print(table(verdicts, "Before/after (paste into the pull request body):"))
    bad = [v for v in verdicts if v["fails"] and v["verdict"] != "no ceiling"]
    if bad and not a.force:
        print(
            "bench-slope: refresh REFUSED: a gated pair regressed past its ceiling (or is missing or failed); "
            "nothing written. Recover it, or rerun with --force after owner approval."
        )
        print("\n".join(v["message"] for v in bad))
        return 3
    doc = merge_refresh(old, verdicts, force=a.force)
    write_config(a.slopes, doc)
    print(f"bench-slope: wrote {a.slopes} at commit {str(doc.get('commit'))[:10]}")
    return 0


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--slopes", default=GATE_SLOPES, help="gate-slopes JSON (default tools/bench/gate-slopes.json)")
    ap.add_argument("--from", dest="from_file", help="compare pre-measured JSON (slope output or bench-scaling.json)")
    ap.add_argument("--no-build", action="store_true")
    ap.add_argument("--pairs", help="gate only these pairs (comma-separated op@axis, all gated)")
    ap.add_argument("--changed-since", metavar="REF", help="pass without measuring when REF..HEAD changes "
                    "no benchmarked path (an unreadable diff measures)")
    ap.add_argument("--jobs", type=int, default=0, help="Callgrind runs at once (default: run.py's worker cap)")
    ap.add_argument("--report", action="store_true", help="print the table and exit 0 whatever the verdicts")
    ap.add_argument("--json", metavar="OUT", help="write the measurements and verdicts to OUT")
    ap.add_argument("--refresh", action="store_true", help="owner-approved: update baselines from a fresh run")
    ap.add_argument("--force", action="store_true", help="with --refresh: write even when a pair regressed")
    a = ap.parse_args(argv)
    if a.refresh:
        return refresh(a)
    ci = os.environ.get("CI") == "true"
    cfg = load(a.slopes)
    mode, rows = gate_config(cfg)
    try:
        if a.pairs:
            rows = select_rows(rows, [k for k in a.pairs.split(",") if k])
    except ValueError as e:
        print(f"bench-slope: FAIL: {e}")
        return 1
    if a.changed_since:
        why = paths.skip_reason(paths.changed_files(a.changed_since), paths.prefixes(paths.load_meta()))
        if why:
            print(why.replace("bench-regress:", "bench-slope:", 1))
            return 0
    if a.from_file:
        measured = load_measurements(load(a.from_file), rows)
    else:
        if not shutil.which("valgrind"):
            if ci:
                print("bench-slope: FAIL: valgrind is missing on a CI runner (CI=true); the gate needs Callgrind")
                return 1
            print("bench-slope: SKIPPED: valgrind is not on PATH, so no slope was measured; "
                  "install valgrind to run this step (CI never skips it)")
            return 0
        if not a.no_build and not build():
            print("bench-slope: FAIL: cargo build --release -p gx-bench failed")
            return 1
        measured = measure_pairs(rows, jobs=a.jobs)
    verdicts = compare(cfg, measured, rows)
    commit_tag = str(cfg.get("commit", "unknown"))[:10]
    print(table(verdicts, f"bench-slope: Callgrind Ir/unit vs ceilings ({commit_tag}, mode {mode})"))
    lines, rc = verdict_lines(verdicts, "report" if a.report else mode)
    print("\n".join(lines))
    if a.json:
        os.makedirs(os.path.dirname(os.path.abspath(a.json)), exist_ok=True)
        with open(a.json, "w") as f:
            json.dump(
                {
                    "commit": run.commit(),
                    "measurements": [measured[k] for k in sorted(measured)],
                    "verdicts": verdicts,
                },
                f,
                indent=1,
            )
            f.write("\n")
    return rc


if __name__ == "__main__":
    sys.exit(main())
