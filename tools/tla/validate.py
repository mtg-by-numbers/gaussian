#!/usr/bin/env python3
"""Validates recorded runs of the engine against the control protocol's TLA+ spec.

    python3 tools/tla/validate.py --corpus soak=DIR [--corpus scenarios=DIR ...]
    python3 tools/tla/validate.py --corpus soak=DIR --resync --json OUT.json
    python3 tools/tla/validate.py --corpus soak=DIR --keep DIR    # keep the projected shards

For each corpus (a name and a folder of `*.ndjson` / `*.ndjson.gz` traces, see
tools/tla/project.py for the line format): every run is projected, the lines are
cut into shards of at most --shard lines (runs are never split; runs of
different seat counts go to different shards, since the spec's `N` is a
constant), and TLC checks each shard with docs/hld/tla/Trace.tla, at most --jobs
JVMs at once. TLC is the checker: this file holds no rule of the protocol.

It prints, per corpus: runs, rows checked in full, adopted and dropped (with
the reason of each dropped class), and the refused rows by property, guard
conjunct and action, each with up to three addresses (trace file, source line,
row index). The property of a conjunct is read from its comment in Control.tla.
The count of lines TLC says it read is checked against the shard: a shard that
was not read to its end fails the run. So does a corpus with no run or no row
(an empty or mistyped folder), a run with no header or no end line (a trace
that was cut), and a row of a kind or a line of a type this tool does not
know. A refused row alone fails the run only with --strict.

--resync: after a refused row the run is adopted up to the engine's next
return and checked on from there, so one run can report several refusals
(the default leaves the run at its first refusal).

Java 11 or newer on PATH; the jar is the 1.8.0 build of the TLA+ tools, which
ships the `Json` module Trace.tla reads its lines with. It must already be in
tools/tla/run.py's folder ($GX_TLA_TOOLS): it is never fetched, and the run
ends with one line that says so when it is absent. Work files go under
$GX_TLA_META/validate.
"""

import argparse
import gzip
import json
import os
import re
import shutil
import subprocess
import sys
import time
from concurrent.futures import ProcessPoolExecutor, ThreadPoolExecutor
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import project  # noqa: E402
import run as tlc  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
SPEC = ROOT / "docs" / "hld" / "tla"
MODULES = ("Control.tla", "Trace.tla")
SHARD = 200_000
REJECT = re.compile(r'^<<"REJECT", (\d+), (\d+), (\d+), "(\w*)", "(\w+)", \{([^}]*)\}, <<(.*)>>>>$')
DONE = re.compile(r'^<<"DONE", (\d+), (\d+), (\d+), (\d+), (\d+)>>$')
CONJUNCT = re.compile(r'<<"(\w+)",')
PROPERTY = re.compile(r"P-[A-Z]+")
# Conjuncts of Trace.tla itself (a row's field against the state) and their properties.
TRACE_CONJUNCTS = {
    "PushedWord": "P-WF",
    "TurnOfActive": "P-WF",
    "StepOfFrame": "P-WF",
    "GameAtBottom": "P-WF",
    "PopsTop": "P-WF",
    "UnknownRow": "P-WF",
    "BlockedForNoReason": "P-WF",
    "NoSavepoint": "P-WF",
    "AskedSeat": "P-REPL",
    "AskedOptions": "P-OPT",
}


def properties(text):
    """conjunct name -> the property ids its comment names, read from Control.tla.

    A conjunct's comment is on its own line or the lines up to the next
    conjunct; a name used by several guards gets the union.
    """
    table = {}
    name = None
    for raw in text.splitlines():
        m = CONJUNCT.search(raw)
        if m and ("CASE i" in raw or "[] i" in raw):
            name = m.group(1)
            table.setdefault(name, set())
        elif raw.strip() == "" or "==" in raw:
            name = None
        if name is not None and "\\*" in raw:
            table[name].update(PROPERTY.findall(raw.split("\\*", 1)[1]))
    for extra, prop in TRACE_CONJUNCTS.items():
        table.setdefault(extra, set()).add(prop)
    return {k: sorted(v) or ["P-WF"] for k, v in table.items()}


def trace_files(folder):
    folder = Path(folder)
    return sorted(p for p in folder.rglob("*") if p.name.endswith((".ndjson", ".ndjson.gz")))


def project_one(args):
    """(path, seats, lines as text, stats, harness, point) of one trace file."""
    path, run_id = args
    raw = project.read_lines(path)
    lines, stats = project.project(raw, run_id)
    head = raw[0] if raw else {}
    text = "".join(project.dumps(ln) + "\n" for ln in lines)
    return str(path), head.get("seats", 0), len(lines), text, stats, head.get("point", ""), head.get("id", "")


def shards(runs, limit):
    """Groups (seats, n lines, ...) runs into shards of one seat count and at most `limit` lines."""
    by_seats = {}
    for run in runs:
        by_seats.setdefault(run[1], []).append(run)
    out = []
    for seats in sorted(by_seats):
        cur, size = [], 0
        for run in by_seats[seats]:
            if cur and size + run[2] > limit:
                out.append((seats, cur))
                cur, size = [], 0
            cur.append(run)
            size += run[2]
        if cur:
            out.append((seats, cur))
    return out


def run_shard(job):
    """Runs TLC on one shard; returns (name, output, seconds, peak rss in KiB)."""
    name, work, seats, jar_path, resync, heap = job
    for module in MODULES:
        shutil.copy(SPEC / module, work / module)
    cfg = (SPEC / "Trace.cfg").read_text()
    cfg = re.sub(r"(?m)^  N = \d+$", "  N = %d" % max(seats, 2), cfg)
    if resync:
        cfg = cfg.replace("Resync = FALSE", "Resync = TRUE")
    (work / "Trace.cfg").write_text(cfg)
    cmd = ["java", "-XX:+UseSerialGC", "-Xmx%s" % heap, "-cp", str(jar_path), "tlc2.TLC", "-workers", "1"]
    cmd += ["-metadir", str(work / "states"), "-config", "Trace.cfg", "Trace.tla"]
    if shutil.which("nice"):
        cmd = ["nice", "-n", "15", *cmd]
    timed = shutil.which("time") and Path("/usr/bin/time").exists()
    if timed:
        cmd = ["/usr/bin/time", "-f", "MAXRSS %M", *cmd]
    start = time.monotonic()
    done = subprocess.run(cmd, cwd=work, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, check=False)
    seconds = time.monotonic() - start
    (work / "tlc.out").write_text(done.stdout)
    shutil.rmtree(work / "states", ignore_errors=True)
    rss = re.search(r"MAXRSS (\d+)", done.stdout)
    return name, done.stdout, seconds, int(rss.group(1)) if rss else 0


def parse(out):
    """(rejects, done) of one TLC output: rejects are (run, source line, row, family, action, conjuncts, summary)."""
    rejects, done = [], None
    for raw in out.splitlines():
        raw = raw.strip()
        if raw.startswith('"<<'):  # TLC prints the line as a string value
            raw = raw[1:-1].replace('\\"', '"')
        m = REJECT.match(raw)
        if m:
            names = sorted(x.strip().strip('"') for x in m.group(6).split(",") if x.strip())
            rejects.append((int(m.group(1)), int(m.group(2)), int(m.group(3)), m.group(4), m.group(5), names, m.group(7)))
            continue
        m = DONE.match(raw)
        if m:
            done = tuple(int(x) for x in m.groups())
    return rejects, done


def validate(name, folder, args, jar_path, meta, props):
    """Validates one corpus; returns its report (a dict)."""
    files = trace_files(folder)
    if args.only:
        files = [f for f in files if any(o in str(f) for o in args.only)]
    if args.limit:
        files = files[: args.limit]
    start = time.monotonic()
    with ProcessPoolExecutor(max_workers=args.jobs) as pool:
        runs = list(pool.map(project_one, [(f, i) for i, f in enumerate(files)], chunksize=8))
    projected = time.monotonic() - start
    total = {}
    for run in runs:
        project.merge(total, run[4])
    work_root = meta / name
    shutil.rmtree(work_root, ignore_errors=True)
    jobs = []
    for n, (seats, group) in enumerate(shards(runs, args.shard)):
        work = work_root / ("n%d-%03d" % (seats, n))
        work.mkdir(parents=True)
        with open(work / "trace.ndjson", "w") as fh:
            for run in group:
                fh.write(run[3])
        jobs.append((work.name, work, seats, jar_path, args.resync, args.heap))
    lines = {job[0]: (job[1] / "trace.ndjson").read_bytes().count(b"\n") for job in jobs}
    start = time.monotonic()
    with ThreadPoolExecutor(max_workers=args.jobs) as pool:
        results = list(pool.map(run_shard, jobs))
    wall = time.monotonic() - start
    rejects, unread, cpu, rss = [], [], 0.0, 0
    full = adopted = 0
    for shard, out, seconds, peak in results:
        got, done = parse(out)
        cpu += seconds
        rss = max(rss, peak)
        if done is None or done[0] != lines[shard]:
            unread.append(shard)
        else:
            full += done[3]
            adopted += done[4]
        rejects += got
    if args.keep:
        keep = Path(args.keep) / name
        keep.mkdir(parents=True, exist_ok=True)
        for job in jobs:
            with open(job[1] / "trace.ndjson", "rb") as src, gzip.open(keep / (job[0] + ".ndjson.gz"), "wb") as dst:
                shutil.copyfileobj(src, dst)
    if not args.keep_work:
        for job in jobs:
            (job[1] / "trace.ndjson").unlink()
    classes = {}
    rejected_runs = set()
    by_run = {}
    for run_id, src, row, family, action, names, summary in rejects:
        rejected_runs.add(run_id)
        path = runs[run_id][0]
        by_run.setdefault(path, []).append([[("/".join(props.get(c, ["?"])), c) for c in names], action, src, row])
        for conj in names or ["?"]:
            key = ("/".join(props.get(conj, ["?"])), conj, action)
            entry = classes.setdefault(key, {"count": 0, "runs": set(), "examples": [], "summary": summary})
            entry["count"] += 1
            entry["runs"].add(run_id)
            if len(entry["examples"]) < 3 and run_id not in [e[3] for e in entry["examples"]]:
                entry["examples"].append((path, src, row, run_id))
    return {
        "corpus": name,
        "files": len(files),
        "runs": len(runs),
        "lines": sum(lines.values()),
        "shards": len(jobs),
        "rows": total.get("rows", 0),
        "full": total.get("full", 0),
        "adopted": total.get("adopted", 0),
        "checked_by_tlc": full,
        "adopted_by_tlc": adopted,
        "dropped": total.get("dropped", {}),
        "diag": total.get("diag", {}),
        "unknown": total.get("unknown", 0),
        "broken": total.get("broken", {}),
        "rejects": len(rejects),
        "rejected_runs": len(rejected_runs),
        "rejected": by_run,
        "ids": {run[0]: [run[6], run[5]] for run in runs},
        "unread": unread,
        "classes": [
            {
                "property": k[0],
                "conjunct": k[1],
                "action": k[2],
                "count": v["count"],
                "runs": len(v["runs"]),
                "paths": sorted(runs[r][0] for r in v["runs"]),
                "state": v["summary"],
                "examples": [e[:3] for e in v["examples"]],
            }
            for k, v in sorted(classes.items(), key=lambda kv: -kv[1]["count"])
        ],
        "project_seconds": round(projected, 1),
        "tlc_wall_seconds": round(wall, 1),
        "tlc_cpu_seconds": round(cpu, 1),
        "max_rss_kib": rss,
    }


def render(report, root=None):
    out = []
    r = report
    out.append(
        "%s: %d runs, %d rows: %d checked in full, %d adopted, %d dropped; %d lines in %d shards"
        % (r["corpus"], r["runs"], r["rows"], r["full"], r["adopted"], sum(r["dropped"].values()), r["lines"], r["shards"])
    )
    out.append(
        "  refused rows: %d in %d runs; projection %.0fs, TLC %.0fs wall (%.0fs summed), largest JVM %d MiB"
        % (r["rejects"], r["rejected_runs"], r["project_seconds"], r["tlc_wall_seconds"], r["tlc_cpu_seconds"], r["max_rss_kib"] // 1024)
    )
    for reason, n in sorted(r["dropped"].items(), key=lambda kv: -kv[1]):
        out.append("  dropped %9d  %s" % (n, reason))
    for what, n in sorted(r["diag"].items(), key=lambda kv: -kv[1]):
        out.append("  projector  %7d  %s" % (n, what))
    if r["unknown"]:
        out.append("  UNKNOWN ROWS: %d (a kind or a line type this tool does not know; each is a refused row)" % r["unknown"])
    for what, n in sorted(r["broken"].items()):
        out.append("  BROKEN RUNS: %d with %s" % (n, what))
    if not r["runs"] or not r["rows"]:
        out.append("  EMPTY CORPUS: %d runs, %d rows" % (r["runs"], r["rows"]))
    for c in r["classes"]:
        out.append("  %-7s %-22s %-26s %6d rows %5d runs  at %s" % (c["property"], c["conjunct"], c["action"], c["count"], c["runs"], c["state"]))
        for path, src, row in c["examples"]:
            shown = os.path.relpath(path, root) if root else path
            out.append("      %s line %d row %d" % (shown, src + 1, row))
    for shard in r["unread"]:
        out.append("  NOT READ TO ITS END: shard %s (see its tlc.out)" % shard)
    return "\n".join(out)


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--corpus", action="append", required=True, metavar="NAME=DIR")
    ap.add_argument("--jobs", type=int, default=8, help="JVMs (and projector processes) at once, at most 8")
    ap.add_argument("--shard", type=int, default=SHARD, help="lines per shard")
    ap.add_argument("--heap", default="3g", help="heap of one JVM")
    ap.add_argument("--resync", action="store_true", help="go on after a refused row")
    ap.add_argument("--only", action="append", help="only traces whose path contains this")
    ap.add_argument("--limit", type=int, default=0, help="only the first N traces of a corpus")
    ap.add_argument("--keep", help="write the projected shards (gzip) under this folder")
    ap.add_argument("--keep-work", action="store_true", help="leave trace.ndjson in the work folders")
    ap.add_argument("--json", help="write the reports as JSON here")
    ap.add_argument("--root", help="print trace paths relative to this folder")
    ap.add_argument("--strict", action="store_true", help="exit 1 when any row is refused")
    args = ap.parse_args(argv)
    args.jobs = max(1, min(8, args.jobs))
    if not shutil.which("java"):
        sys.exit("validate.py: java is not on PATH")
    jar_path = tlc.trace_jar()
    if jar_path is None:
        sys.exit("validate.py: " + tlc.trace_jar_missing())
    meta = Path(os.environ.get("GX_TLA_META") or Path.home() / ".cache" / "gaussian" / "tla-meta") / "validate"
    props = properties((SPEC / "Control.tla").read_text())
    reports, bad = [], []
    for spec in args.corpus:
        name, _, folder = spec.partition("=")
        report = validate(name, folder, args, jar_path, meta, props)
        reports.append(report)
        if report["unread"]:
            bad.append("%s: a shard was not read to its end" % name)
        if not report["runs"] or not report["rows"]:
            bad.append("%s: no run or no row (an empty or mistyped corpus)" % name)
        if report["broken"]:
            bad.append("%s: %d broken runs (no header or no end line)" % (name, sum(report["broken"].values())))
        if report["unknown"]:
            bad.append("%s: %d unknown rows" % (name, report["unknown"]))
        print(render(report, args.root))
        sys.stdout.flush()
    if args.json:
        with open(args.json, "w") as fh:
            json.dump(reports, fh, indent=1)
    if bad:
        print("validate: FAIL " + "; ".join(bad))
        return 1
    refused = sum(r["rejects"] for r in reports)
    if args.strict and refused:
        print("validate: FAIL %d refused rows" % refused)
        return 1
    print("validate: PASS %d corpora read to their ends, %d refused rows" % (len(reports), refused))
    return 0


if __name__ == "__main__":
    sys.exit(main())
