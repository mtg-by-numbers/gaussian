#!/usr/bin/env python3
"""Run the scaling sweep (docs/bench/methods.md#scaling-with-the-board): how the cost of one decision grows with the board.

Each op runs at every point of six axes, one axis at a time from a fixed base
(four seats, 10 creatures per seat, nothing else in play), by the suite's
method: Callgrind Ir at two counts, differenced (tools/bench/run.py). An op
that restores its position each unit has the restore copy subtracted, measured
at the same point. Then each axis is fitted (least squares) and the profile of
the pass and turn ops is differenced between an axis's ends, so a cost that
grows with the board is named by function.

  python3 tools/bench/scale.py [--engine gaussian,dirac | --gaussian-only] [--jobs N] [--no-build]
                               [--dirac-bin BIN --dirac-dir DIR --gorge ROOT]
                               [--out docs/hld/spec/bench-scaling.json]
  python3 tools/bench/scale.py --fit-only        # refit and reprofile nothing: rewrite fits from the JSON

dirac runs through the cross-reference driver (`diracbench -mode scale`, built
from gorge at the commit recorded in the JSON); without it only gaussian runs.
`--gaussian-only` re-measures gaussian and keeps dirac's sweep, profiles and pod as
committed: that driver is an untracked copy, so dirac's numbers are not
reproducible from this repository. gaussian's sweep records its commit, build and
the SHA-256 of the binary it measured (tools/bench/run.py pins one copy); jobs
default to run.py's worker cap and Callgrind output lives under the workspace.
Report-only: it never fails on a number.
"""

import argparse
import concurrent.futures as cf
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import run as R  # noqa: E402

ROOT = R.ROOT
OUT = os.path.join(ROOT, "docs", "hld", "spec", "bench-scaling.json")
BASE = {"seats": 4, "perms": 10, "effects": 0, "triggers": 0, "replacements": 0, "yard": 0}
FIELDS = ["seats", "perms", "effects", "triggers", "replacements", "yard"]
AXES = {
    "perms": [5, 10, 20, 40],
    "effects": [0, 4, 16, 64],
    "triggers": [0, 4, 16, 64],
    "replacements": [0, 4, 16],
    "yard": [0, 50, 200],
    "seats": {"gaussian": [2, 4, 6, 8], "dirac": [2, 3, 4]},
}
# Axes only the slope gate sweeps, gaussian only: `gx-bench --scale` takes them as a ninth argument, the
# dirac sweep and the committed scaling tables do not know them (tools/bench/slope.py).
GATED_AXES = {"links": [0, 256]}
GATED_FIELDS = ["links"]
# The common op names, and each engine's op that stands for it.
OPS = {
    "gaussian": {"restore": "restore", "pass": "pass", "turn": "turn", "change": "tap", "anthem": "anthem",
                 "enter": "enter", "legal": "legal"},
    "dirac": {"restore": "restore", "pass": "pass", "turn": "turn", "change": "land", "anthem": "anthem",
              "enter": "enter", "legal": "legal"},
}
COUNTS = {"turn": (200, 1000), "legal": (200, 1000)}
DEFAULT_COUNT = (20, 100)
RESTORES = {"pass", "change", "anthem", "enter"}
# (op, axis) pairs whose profile is differenced between the axis's ends.
PROFILE = [("pass", "perms"), ("turn", "perms"), ("pass", "effects"), ("pass", "triggers"),
           ("pass", "replacements"), ("pass", "yard"), ("turn", "triggers"), ("change", "perms"),
           ("legal", "perms"), ("change", "effects"), ("change", "yard"), ("enter", "yard"),
           ("anthem", "perms"), ("pass", "seats")]
GO_ENV = {"GODEBUG": "asyncpreemptoff=1", "GOMAXPROCS": "1", "GOGC": "off"}


def commit_of(root):
    old = R.ROOT
    try:
        R.ROOT = root
        return R.commit()
    finally:
        R.ROOT = old


def argv(engine, op, n, pt, a):
    if engine == "gaussian":
        return [R.binary(), "--scale", op, str(n)] + [str(pt[f]) for f in FIELDS]
    return [a.dirac_bin, "-mode", "scale", "-op", op, "-n", str(n), "-point", ",".join(str(pt[f]) for f in FIELDS)]


def callgrind(engine, op, n, pt, a, keep=None):
    with tempfile.TemporaryDirectory(prefix="scale", dir=R.scratch()) as tmp:
        out = keep or os.path.join(tmp, "cg.out")
        cmd = ["nice", "-n", "19", "valgrind", "--tool=callgrind", f"--callgrind-out-file={out}"]
        env, cwd = None, ROOT
        if engine == "dirac":
            cmd.append("--toggle-collect=main.scaleMeasured")
            env, cwd = dict(os.environ, **GO_ENV), a.dirac_dir
        p = subprocess.run(cmd + argv(engine, op, n, pt, a), capture_output=True, text=True, env=env, cwd=cwd,
                           timeout=R.timeout())
        if p.returncode != 0:
            raise RuntimeError(f"{engine} {op} {pt}: {(p.stderr.strip().splitlines() or ['failed'])[-1]}")
        with open(out) as f:
            for line in f:
                if line.startswith("summary:") or line.startswith("totals:"):
                    return int(line.split()[1]), p.stdout


def per_unit(engine, op, pt, a, keep=None):
    lo, hi = COUNTS.get(op, DEFAULT_COUNT)
    ka = kb = None
    if keep:
        ka, kb = keep + f".{lo}", keep + f".{hi}"
    ia, _ = callgrind(engine, OPS[engine][op], lo, pt, a, ka)
    ib, out = callgrind(engine, OPS[engine][op], hi, pt, a, kb)
    return (ib - ia) / (hi - lo), out


def points(engine):
    out = []
    for axis, vals in AXES.items():
        vals = vals[engine] if isinstance(vals, dict) else vals
        for v in vals:
            out.append((axis, v, dict(BASE, **{axis: v})))
    return out


def key(pt):
    return ",".join(str(pt[f]) for f in FIELDS)


def sweep(engine, a):
    pts = {key(pt): pt for _, _, pt in points(engine)}
    jobs = [(op, k) for k in pts for op in OPS[engine]]
    raw = {}
    with cf.ThreadPoolExecutor(max_workers=a.jobs) as ex:
        futs = {ex.submit(per_unit, engine, op, pts[k], a): (op, k) for op, k in jobs}
        for f in cf.as_completed(futs):
            op, k = futs[f]
            raw[(op, k)] = f.result()[0]
            print(f"scale: {engine} {op} {k} {raw[(op, k)]:,.1f}", file=sys.stderr)
    rows = []
    for axis, v, pt in points(engine):
        k = key(pt)
        r = {"axis": axis, "value": v, "point": pt, "restore": round(raw[("restore", k)], 1)}
        for op in OPS[engine]:
            if op == "restore":
                continue
            x = raw[(op, k)]
            r[op] = round(x - raw[("restore", k)] if op in RESTORES else x, 1)
        rows.append(r)
    return rows


def profile(engine, op, axis, a):
    """Self Ir per unit by function at the axis's two ends, differenced."""
    vals = AXES[axis][engine] if isinstance(AXES[axis], dict) else AXES[axis]
    if axis == "seats" and engine == "gaussian":
        vals = [6, 8]  # one layout (the eight-seat one), where the sweep's largest step is
    lo_pt, hi_pt = dict(BASE, **{axis: vals[0]}), dict(BASE, **{axis: vals[-1]})
    lo, hi = COUNTS.get(op, DEFAULT_COUNT)
    per = {}
    with tempfile.TemporaryDirectory(prefix="profile", dir=R.scratch()) as tmp:
        for tag, pt in (("lo", lo_pt), ("hi", hi_pt)):
            base = os.path.join(tmp, tag)
            per_unit(engine, op, pt, a, keep=base)
            sa, sb = R.symbols(base + f".{lo}"), R.symbols(base + f".{hi}")
            per[tag] = {R.short(s): (sb.get(s, 0) - sa.get(s, 0)) / (hi - lo) for s in sb}
    merged = {}
    for tag in ("lo", "hi"):
        for s, v in per[tag].items():
            merged.setdefault(s, {"lo": 0.0, "hi": 0.0})[tag] += v
    grow = sorted(merged.items(), key=lambda kv: -(kv[1]["hi"] - kv[1]["lo"]))[:10]
    return {"engine": engine, "op": op, "axis": axis, "from": vals[0], "to": vals[-1],
            "symbols": [[s, round(v["lo"], 1), round(v["hi"], 1)] for s, v in grow if v["hi"] - v["lo"] > 1]}


def xs(axis, rows):
    """The fitted x of each row: added objects (perms counts every seat's), or seats."""
    out = []
    for r in rows:
        v = r["value"]
        out.append(v * r["point"]["seats"] if axis == "perms" else v)
    return out


def fit(x, y):
    n = len(x)
    mx, my = sum(x) / n, sum(y) / n
    sxx = sum((a - mx) ** 2 for a in x)
    b = sum((a - mx) * (c - my) for a, c in zip(x, y)) / sxx if sxx else 0.0
    return my - b * mx, b


def shape(x, y, b):
    """flat, linear, sublinear or superlinear, from the fitted rise and the end segments."""
    rise = b * (x[-1] - x[0])
    if abs(rise) < 0.03 * max(abs(y[0]), 1):
        return "flat"
    first = (y[1] - y[0]) / (x[1] - x[0])
    last = (y[-1] - y[-2]) / (x[-1] - x[-2])
    if first <= 0 < last or (first > 0 and last / first > 2.0):
        return "superlinear"
    if first > 0 and last / first < 0.5:
        return "sublinear"
    return "linear"


def fits(doc):
    out = []
    for engine, rows in doc["sweeps"].items():
        for axis in AXES:
            ar = [r for r in rows if r["axis"] == axis]
            if len(ar) < 2:
                continue
            x = xs(axis, ar)
            for op in OPS[engine]:
                if op == "restore":
                    continue
                y = [r[op] for r in ar]
                a0, b = fit(x, y)
                out.append({"engine": engine, "axis": axis, "op": op, "intercept": round(a0, 1),
                            "slope": round(b, 1), "shape": shape(x, y, b)})
    return out


def base_x(axis):
    return BASE["perms"] * BASE["seats"] if axis == "perms" else BASE[axis]


def crossover(doc):
    """Per axis and op: which engine is lower at the base, and where the fitted lines cross beyond it."""
    f = {(r["engine"], r["axis"], r["op"]): r for r in doc["fits"]}
    out = []
    for axis in AXES:
        for op in OPS["gaussian"]:
            g, d = f.get(("gaussian", axis, op)), f.get(("dirac", axis, op))
            if not g or not d:
                continue
            x0 = base_x(axis)
            gb, db = g["intercept"] + g["slope"] * x0, d["intercept"] + d["slope"] * x0
            lower = "gaussian" if gb < db else "dirac"
            at = None
            if g["slope"] != d["slope"]:
                x = (d["intercept"] - g["intercept"]) / (g["slope"] - d["slope"])
                if x > x0:
                    at = round(x)
            out.append({"axis": axis, "op": op, "gaussian_at_base": round(gb), "dirac_at_base": round(db),
                        "lower_at_base": lower, "cross_at": at})
    return out


# Self cost by function name, grouped (first match wins); the pod decomposition.
POD_GROUPS = [
    ("state-based checks", r"sba|SBA|legend|saga|enchantLegal|leaveGame|loss\d|countExile|removeNoncreature|"
                           r"markPassLosses|ceaseTokens"),
    ("triggers", r"trig|Trig|pend|listen|watch|fire|delayed"),
    ("payability", r"mana|Mana|avail|pay|cost|planner|plan|consider|valid|lexLeast|produce|refl|pain"),
    ("legal listing", r"Options|Offers|offer|pose|priority|Legal|mayPlay|MayPlay|attack|block"),
    ("characteristics and filters", r"type|Ty|chars|Chars|kw|pt|PT|l6|lfx|lose|Lost|stat|grant|Grant|ovr|Static|"
                                    r"match|cond|Cond|expr|eval|prot|face|Face|cda|walk|Walk|name|colour|Colour|"
                                    r"filt|bless|impHas|split|wordCard"),
]
POD_ENTRIES = ["sba", "sbaBoard", "posePriority", "priorityOptions", "activateOffers", "availForMode", "manaPCGen",
               "typesCalc", "chars", "kwGen", "ptGen", "Apply"]


def annotate(path, inclusive):
    args = ["callgrind_annotate", "--threshold=100", "--show-percs=no"] + (["--inclusive=yes"] if inclusive else [])
    p = subprocess.run(args + [path], capture_output=True, text=True)
    out = {}
    for line in p.stdout.splitlines():
        m = re.match(r"^\s*([\d,]+)\s+(?:\([^)]*\)\s+)?(\S.*?)(?:\s+\[[^\]]*\])?\s*$", line)
        if not m or ":" not in m.group(2):
            continue
        s = R.short(m.group(2).split(":", 1)[1]).replace("github.com/adams-shaun/gorge/dirac.", "")
        out[s] = out.get(s, 0) + int(m.group(1).replace(",", ""))
    return out


def pod(lo_path, hi_path, lo, hi):
    """dirac's gate pod loop (BenchmarkTransitionEDH4) per transition: totals, entry points, self cost by group."""
    per = {}
    for inclusive in (False, True):
        a, b = annotate(lo_path, inclusive), annotate(hi_path, inclusive)
        per[inclusive] = {s: (b.get(s, 0) - a.get(s, 0)) / (hi - lo) for s in b}
    total = per[True].get("main.measured", 0)
    groups = {g: 0.0 for g, _ in POD_GROUPS}
    groups["other"] = 0.0
    for s, v in per[False].items():
        name = re.sub(r"(\.func\d+)+$", "", s).rsplit(".", 1)[-1]
        g = next((g for g, rx in POD_GROUPS if re.search(rx, name)), "other")
        groups[g] += v
    entries = [[e, round(per[True].get(f"(*State).{e}", 0))] for e in POD_ENTRIES]
    return {"workload": "gate BenchmarkTransitionEDH4's loop: 16 Commander pods, random policy, rules only",
            "per_transition": round(total), "groups": [[g, round(v)] for g, v in groups.items()],
            "entries": entries, "counts": [lo, hi]}


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--engine", default="gaussian,dirac")
    ap.add_argument("--gaussian-only", action="store_true", help="re-measure gaussian; keep dirac's values as committed")
    ap.add_argument("--jobs", type=int, default=0, help="Callgrind runs at once (default: run.py's worker cap)")
    ap.add_argument("--no-build", action="store_true")
    ap.add_argument("--no-profile", action="store_true")
    ap.add_argument("--fit-only", action="store_true")
    ap.add_argument("--profile-only", action="store_true")
    ap.add_argument("--pod", nargs=2, metavar=("LO.out", "HI.out"),
                    help="decompose dirac's pod loop from two Callgrind files named <name>.<count>.out")
    ap.add_argument("--dirac-bin")
    ap.add_argument("--dirac-dir", help="gorge's dirac/ directory (the driver reads its card tables from there)")
    ap.add_argument("--gorge", help="the gorge checkout the driver was built from (its commit is recorded)")
    ap.add_argument("--out", default=OUT)
    a = ap.parse_args()
    if a.gaussian_only:
        a.engine = "gaussian"
    a.jobs = a.jobs or R.workers()
    doc = {}
    if os.path.exists(a.out):
        with open(a.out) as f:
            doc = json.load(f)
    if a.pod:
        lo_path, hi_path = a.pod
        lo, hi = (int(re.search(r"\.(\d+)\.out$", x).group(1)) for x in a.pod)
        doc["pod"] = dict(pod(lo_path, hi_path, lo, hi), commit=commit_of(a.gorge) if a.gorge else doc["commits"]["dirac"])
    elif a.profile_only:
        engines = a.engine.split(",")
        doc["profiles"] = [p for p in doc.get("profiles", []) if p["engine"] not in engines]
        for e in engines:
            for op, axis in PROFILE:
                doc["profiles"].append(profile(e, op, axis, a))
    elif not a.fit_only:
        if not shutil.which("valgrind"):
            print("scale: skipped (no valgrind)")
            return 0
        if not a.no_build:
            subprocess.run(["cargo", "build", "--release", "-q", "-p", "gx-bench"], cwd=ROOT, check=True)
        digest = R.pin_binary()
        engines = a.engine.split(",")
        if "dirac" in engines and not (a.dirac_bin and a.dirac_dir and a.gorge):
            print("scale: dirac skipped (needs --dirac-bin, --dirac-dir and --gorge)", file=sys.stderr)
            engines.remove("dirac")
        doc.setdefault("sweeps", {})
        doc.setdefault("commits", {})
        doc["schema"] = 1
        doc["backend"] = "callgrind"
        doc["base"] = BASE
        doc["axes"] = AXES
        doc["ops"] = OPS
        profiles = [p for p in doc.get("profiles", []) if p["engine"] not in engines]
        for e in engines:
            doc["sweeps"][e] = sweep(e, a)
            doc["commits"][e] = commit_of(ROOT) if e == "gaussian" else commit_of(a.gorge)
            if e == "gaussian":
                doc.setdefault("builds", {})["gaussian"] = R.build_profile()
                doc.setdefault("binary_sha256", {})["gaussian"] = digest
            if not a.no_profile:
                for op, axis in PROFILE:
                    profiles.append(profile(e, op, axis, a))
        doc["profiles"] = profiles
        if "gaussian" in engines and R.sha256(R.binary()) != digest:
            print("scale: the measured binary changed during the run; nothing written")
            return 1
    doc["fits"] = fits(doc)
    doc["crossover"] = crossover(doc)
    with open(a.out, "w") as f:
        json.dump(doc, f, indent=1)
        f.write("\n")
    print(f"scale: wrote {os.path.relpath(a.out, ROOT)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
