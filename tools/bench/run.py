#!/usr/bin/env python3
"""Run the gx-bench suite and difference its instruction counts (docs/hld/14-speed-alloc.md).

Each bench runs in the `gx-bench` binary at two counts; the per-unit count is
`(I(n_large) - I(n_small)) / (n_large - n_small) / per`, so setup cancels.

Backends, picked automatically (`--backend` overrides):
  callgrind  `valgrind --tool=callgrind --cache-sim=yes` Ir, D1 and LL misses
             (the primary backend, 14); each count runs once (`--repeats N` for more, which must agree).
             `--no-cache-sim` drops the cache simulation: Ir only, much faster (the gate's mode).
  perf       `perf stat -x, -e instructions:u` (the fallback when valgrind is
             missing); each count runs five times and the spread is reported.
With neither, it prints "bench: skipped (no counter)" and exits 0.

The binary is copied once into the scratch directory and every count runs that
copy, so a build that lands mid-run cannot mix two binaries; its SHA-256 is
recorded (`binary_sha256`) with the measuring environment (`env`: valgrind,
compiler, C library, CPU model, kernel). Rows run in parallel, at most
GX_BENCH_WORKERS at once (default: half the cores, at most 8); each counter run
stops after GX_BENCH_TIMEOUT seconds (default 1800). Callgrind output and the
link the program runs from live under GX_BENCH_SCRATCH (default target/bench-scratch
in the workspace), never /tmp.

  python3 tools/bench/run.py [--bin BUILT_GX_BENCH (tools/bench/buildonce.py; implies --no-build)] [--out .spike/bench/bench.json] [--only NAME[@SEATS],...]
                             [--compare OLD.json] [--backend callgrind|perf] [--no-build]
                             [--fallback PERF.json] [--no-top] [--no-cache-sim] [--repeats N]
  python3 tools/bench/run.py --show FILE.json [--compare OLD.json]

Report-only: it never fails on a number (14 "Budgets").
"""

import argparse
import hashlib
import json
import os
import platform
import re
import shutil
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
# The cargo profile of the measured program (Cargo.toml), named here alone; BUILD then `--bin` builds it.
PROFILE = "measured"
BUILD = ["cargo", "build", "--profile", PROFILE, "-q", "-p", "gx-bench"]
BIN = os.path.join(ROOT, "target", PROFILE, "gx-bench")
SCHEMA = 1

# (n_small, n_large) per bench: large enough that the body dominates, small
# enough that a Callgrind run stays within seconds. A transition run stays
# inside one game (gx-bench tests/suite.rs checks 10,000 at both layouts).
COUNTS = {
    "transition": (1000, 5000),
    "cast_resolve": (50, 250),
    "trigger_wipe": (10, 50),
    "trigger_wipe4": (10, 50),
    "replace_choice": (200, 1000),
    "fork": (200, 1000),
    "search_mark": (100, 500),
    "search_fork": (100, 500),
    "undo_1": (500, 2500),
    "undo_16": (100, 500),
    "undo_256": (10, 50),
    "derive_dirty1": (200, 1000),
    "derive_full": (20, 100),
    "legal": (500, 2500),
    "blob": (10, 50),
    "real_game": (1000, 5000),
    "search_sim_d0_mark": (336, 672),
    "search_sim_d8_mark": (336, 672),
    "search_sim_d32_mark": (336, 672),
    "search_sim_d0_fork": (336, 672),
    "search_sim_d8_fork": (336, 672),
    "search_sim_d32_fork": (336, 672),
    "real_game_autopay": (1000, 5000),
    "real_cmdr_whole": (2, 6),
    "search_sim_d0_mark_autopay": (336, 672),
    "search_sim_d8_mark_autopay": (336, 672),
    "search_sim_d32_mark_autopay": (336, 672),
    "search_sim_d0_fork_autopay": (336, 672),
    "search_sim_d8_fork_autopay": (336, 672),
    "search_sim_d32_fork_autopay": (336, 672),
    # The Commander search sim: the card release open is about 47 s of every
    # Callgrind run (as it is for the plain search_sim rows), so one pass of
    # the root sequence (33 roots x 16 = 528 simulations) is the largest count
    # that stays under a minute; n_small = 0 differences that whole pass
    # against the bare setup, the same sequence `--search-sim-cmdr` reports.
    "search_sim_cmdr_d8_mark": (0, 528),
    "search_sim_cmdr_d8_fork": (0, 528),
    "search_sim_cmdr_d32_mark": (0, 528),
    "search_sim_cmdr_d32_fork": (0, 528),
    "search_sim_cmdr_d48_mark": (0, 528),
    "search_sim_cmdr_d48_fork": (0, 528),
    # The tree at a simulation budget: the same card-release open as the sim
    # rows above, so the measured body has to stay small (the open is about 49 s
    # of every Callgrind run and the body may take about 8 s). 16 units is one
    # pass over the 16 roots at 64 and 100 simulations (0.06 and 0.10 GIr a
    # unit, about 2 s and 3 s a pass); 4 units is a quarter pass at 400
    # simulations (0.5 GIr a unit, about 4 s); 64 units is four passes of the
    # redeal, a world being 0.0001 GIr. n_small = 0 differences the whole pass
    # against the bare setup, the same root sequence `--search-tree-cmdr`
    # reports.
    "search_tree_cmdr_s64": (0, 16),
    "search_tree_cmdr_s100": (0, 16),
    "search_tree_cmdr_s100_held8": (0, 16),
    "search_tree_cmdr_s400": (0, 4),
    "search_redeal_cmdr": (0, 64),
    "search_tree_cmdr_s100_skip": (0, 16),
    "search_tree_cmdr_s100_opp0": (0, 16),
    # The late concession (#3109): the board is a store copy per unit.
    "granted_marks": (200, 1000),
    "leave": (20, 100),
    # The Commander table set: a unit is every recorded game of the table, so one unit against none is exact.
    "cmdr_mix": (0, 1),
    "cmdr_tokens": (0, 1),
}
# Every (bench, seats) `gx-bench --list` prints, in its order (crates/gx-bench/src/suite.rs `all()`): the
# pins workflow reads this where it cannot build gx-bench. tools/bench/test_run.py checks it against the list.
_SUITE = ["transition", "cast_resolve", "trigger_wipe", "trigger_wipe4", "replace_choice", "fork", "search_mark",
          "search_fork", "undo_1", "undo_16", "undo_256", "derive_dirty1", "derive_full", "legal", "blob",
          "real_game", "search_sim_d0_mark", "search_sim_d0_fork", "search_sim_d8_mark", "search_sim_d8_fork",
          "search_sim_d32_mark", "search_sim_d32_fork", "real_game_autopay", "real_cmdr_game", "real_cmdr_whole",
          "search_sim_d0_mark_autopay", "search_sim_d0_fork_autopay", "search_sim_d8_mark_autopay",
          "search_sim_d8_fork_autopay", "search_sim_d32_mark_autopay", "search_sim_d32_fork_autopay"]
_REPORT_ONLY_4 = ["search_sim_cmdr_d8_mark", "search_sim_cmdr_d8_fork", "search_sim_cmdr_d32_mark",
                  "search_sim_cmdr_d32_fork", "search_sim_cmdr_d48_mark", "search_sim_cmdr_d48_fork",
                  "search_tree_cmdr_s64", "search_tree_cmdr_s100", "search_tree_cmdr_s100_held8",
                  "search_tree_cmdr_s400",
                  "search_redeal_cmdr",
                  "search_tree_cmdr_s100_skip", "search_tree_cmdr_s100_opp0",
                  "statics_dirty1", "statics_dirty2", "repl_counter_source", "granted_marks", "leave", "cmdr_mix", "cmdr_tokens"]
# The two-seat layout's rows (suite.rs `N2`, report-only, in no gate row), listed last.
_REPORT_ONLY_2 = ["transition", "cast_resolve", "trigger_wipe", "trigger_wipe4", "replace_choice", "fork",
                  "search_mark", "search_fork", "undo_1", "undo_16", "undo_256", "derive_dirty1", "derive_full",
                  "legal", "blob", "statics_dirty1", "statics_dirty2", "repl_counter_source", "granted_marks"]
ROWS = ([(n, 4) for n in _SUITE] + [(n, 4) for n in _REPORT_ONLY_4] + [(n, 8) for n in _SUITE]
        + [(n, 2) for n in _REPORT_ONLY_2])
# Benches whose top symbols the report lists (14 "Measured").
TOP = [("transition", 4), ("search_mark", 4)]
# One run per count: `Ir` is exact, so a repeat only checks it. `--repeats 2` brings the check back.
CALLGRIND_REPEATS = 1
# Callgrind simulates the caches (D1 and LL misses) unless this is False; `Ir` is the same either way.
# regress.py (the gate) sets it False; --no-cache-sim does so for a run.
CACHE_SIM = True
PERF_REPEATS = 5
# Worker cap, per-run timeout and scratch directory (the module docstring).
WORKERS_ENV, TIMEOUT_ENV, SCRATCH_ENV = "GX_BENCH_WORKERS", "GX_BENCH_TIMEOUT", "GX_BENCH_SCRATCH"
DEFAULT_TIMEOUT = 1800.0


def workers(jobs=None):
    """Rows measured at once: GX_BENCH_WORKERS, else half the cores and at most 8; never more than `jobs`."""
    env = os.environ.get(WORKERS_ENV, "").strip()
    w = max(1, int(env)) if env else max(1, min(8, (os.cpu_count() or 2) // 2))
    return max(1, min(w, jobs)) if jobs else w


def timeout():
    """Seconds one counter run may take: GX_BENCH_TIMEOUT, else 1800."""
    env = os.environ.get(TIMEOUT_ENV, "").strip()
    return float(env) if env else DEFAULT_TIMEOUT


def scratch():
    """The directory for Callgrind output and the measured link, under the workspace (never /tmp)."""
    d = os.environ.get(SCRATCH_ENV) or os.path.join(ROOT, "target", "bench-scratch")
    os.makedirs(d, exist_ok=True)
    return os.path.abspath(d)


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


# The binary every count runs: BIN until pin_binary() copies it into the scratch directory.
PINNED = {"path": None, "sha256": None}


def pin_binary():
    """Copies the built binary into the scratch directory and runs that copy from now on, so a build
    landing mid-run cannot mix two binaries; returns its SHA-256."""
    digest = sha256(BIN)
    dst = os.path.join(scratch(), f"gx-bench-{digest[:16]}")
    if not os.path.exists(dst) or sha256(dst) != digest:
        shutil.copy2(BIN, dst + ".part")
        os.replace(dst + ".part", dst)
    PINNED.update(path=dst, sha256=digest)
    return digest


def binary():
    return PINNED["path"] or BIN


def first_line(cmd):
    try:
        p = subprocess.run(cmd, capture_output=True, text=True, cwd=ROOT, timeout=60)
    except (OSError, subprocess.TimeoutExpired):
        return None
    out = (p.stdout or p.stderr or "").strip().splitlines()
    return out[0].strip() if p.returncode == 0 and out else None


def cpu_model():
    """The CPU by family, model and stepping numbers (the public pages name no vendor)."""
    keys = {}
    try:
        with open("/proc/cpuinfo") as f:
            for line in f:
                if not line.strip():
                    break
                k, _, v = line.partition(":")
                keys[k.strip()] = v.strip()
    except OSError:
        return None
    parts = [f"{k} {keys[k]}" for k in ("cpu family", "model", "stepping") if k in keys]
    return f"{platform.machine()} " + ", ".join(parts) if parts else None


def environment(backend):
    """What a count depends on beyond the source: the counter's version, the compiler, the C library
    (block copies run its `memcpy`), and for the hardware counter the CPU model and kernel."""
    libc = " ".join(x for x in platform.libc_ver() if x) or None
    try:
        libc = os.confstr("CS_GNU_LIBC_VERSION") or libc
    except (ValueError, OSError, AttributeError):
        pass
    env = {"counter": first_line(["valgrind", "--version"]) if backend == "callgrind" else
           first_line(["perf", "--version"]),
           "compiler": first_line(["rustc", "--version"]), "libc": libc,
           "cpu": cpu_model(), "kernel": platform.release(), "machine": platform.machine()}
    return env


def commit():
    """HEAD's commit read from the .git files (no git process)."""
    env = os.environ.get("GITHUB_SHA")
    if env:
        return env
    try:
        dot = os.path.join(ROOT, ".git")
        gitdir = dot
        if os.path.isfile(dot):
            with open(dot) as f:
                gitdir = os.path.join(ROOT, f.read().split(":", 1)[1].strip())
        with open(os.path.join(gitdir, "HEAD")) as f:
            head = f.read().strip()
        if not head.startswith("ref:"):
            return head
        ref = head.split(" ", 1)[1]
        common = gitdir
        if os.path.exists(os.path.join(gitdir, "commondir")):
            with open(os.path.join(gitdir, "commondir")) as f:
                common = os.path.normpath(os.path.join(gitdir, f.read().strip()))
        for base in (gitdir, common):
            p = os.path.join(base, ref)
            if os.path.exists(p):
                with open(p) as f:
                    return f.read().strip()
        with open(os.path.join(common, "packed-refs")) as f:
            for line in f:
                if line.strip().endswith(" " + ref):
                    return line.split()[0]
    except (OSError, IndexError):
        pass
    return "unknown"


def build_profile(name=PROFILE):
    """How the cargo profile `name` builds, read from the workspace Cargo.toml: the `build` text of every number."""
    try:
        with open(os.path.join(ROOT, "Cargo.toml")) as f:
            text = f.read()
    except OSError:
        return f"{name} profile"
    keys = {}
    for section in ("release", name):  # `name` inherits release; its own keys win
        m = re.search(rf"^\[profile\.{section}\]\n(.*?)(?:^\[|\Z)", text, re.S | re.M)
        keys.update(re.findall(r'^([\w-]+)\s*=\s*"?([^"\n]+)"?', m.group(1), re.M) if m else [])
    parts = []
    if keys.get("lto"):
        parts.append(f"{keys['lto']} link-time optimisation" if keys["lto"] != "true" else "link-time optimisation")
    if keys.get("codegen-units"):
        parts.append(f"{keys['codegen-units']} codegen unit" + ("" if keys["codegen-units"] == "1" else "s"))
    return f"{name} profile" + (f" ({', '.join(parts)})" if parts else "")


def optimised(build):
    """Whether a baseline's `build` text names an optimised profile, the measured one or `release` before it;
    earlier rows ran cargo's default settings."""
    return str(build or "").startswith(("release profile", f"{PROFILE} profile"))


def pick_backend(want):
    if want:
        return want
    if shutil.which("valgrind"):
        return "callgrind"
    if shutil.which("perf"):
        probe = subprocess.run(["perf", "stat", "-x,", "-e", "instructions:u", "true"],
                               capture_output=True, text=True)
        if probe.returncode == 0 and "<not supported>" not in probe.stderr and "instructions" in probe.stderr:
            return "perf"
    return None


def parse_out(stdout):
    m = re.search(r"allocs=(\d+) bytes=(\d+) work=(\d+)", stdout)
    return (int(m.group(1)), int(m.group(2))) if m else (None, None)


def parse_work(stdout):
    m = re.search(r"work=(\d+)", stdout or "")
    return int(m.group(1)) if m else None


def parse_plays(stdout):
    """The `cmdr_*` rows' games: {seed: [decisions, hash of every legal list and answer]}. Two runs with the
    same hash played the same game; with another hash their counts do not compare."""
    found = re.findall(r"^game seed=(\d+) decisions=(\d+) .*play=([0-9a-f]{16})$", stdout or "", re.M)
    return {seed: [int(n), h] for seed, n, h in found}


def run_bin(args):
    return subprocess.run([binary()] + args, capture_output=True, text=True)


# The measured program runs in this fixed environment: the size of the environment moves the
# stack, which moves an alignment-dependent path or two (about 1% of a small row), so counts taken
# in a shell, a CI job or a gate would otherwise differ. For the same reason the program runs from a
# link at a path of fixed length (a worktree's own path would move the stack too).
MEASURE_ENV = {"PATH": "/usr/bin:/bin"}


def callgrind(name, seats, n, keep=None):
    """{Ir, D1 misses, LL misses} of one run; the out file is kept at `keep`. The program runs as
    `./gx-bench` from a directory under the scratch directory, so its path has the same length
    wherever the workspace is."""
    with tempfile.TemporaryDirectory(prefix="cg", dir=scratch()) as tmp:
        out = os.path.abspath(keep) if keep else os.path.join(tmp, "cg.out")
        os.symlink(os.path.abspath(binary()), os.path.join(tmp, "gx-bench"))
        try:
            cmd = ["valgrind", "--tool=callgrind"] + (["--cache-sim=yes"] if CACHE_SIM else []) + [
                "--vgdb=no", f"--callgrind-out-file={out}", "./gx-bench", name, str(n), str(seats)]
            p = subprocess.run(cmd, capture_output=True, text=True, env=MEASURE_ENV, cwd=tmp, timeout=timeout())
        except subprocess.TimeoutExpired:
            return None, [f"timed out after {timeout():.0f} s ({TIMEOUT_ENV})"], ""
        if p.returncode != 0:
            return None, p.stderr.strip().splitlines()[-1:] or ["failed"], p.stdout
        events = summary = None
        with open(out) as f:
            for line in f:
                if line.startswith("events:"):
                    events = line.split()[1:]
                elif line.startswith("summary:") or line.startswith("totals:"):
                    summary = [int(x) for x in line.split()[1:]]
        v = dict(zip(events, summary))
        if not CACHE_SIM:
            return {"ir": v["Ir"]}, None, p.stdout
        return {"ir": v["Ir"], "d1": v.get("D1mr", 0) + v.get("D1mw", 0),
                "ll": v.get("DLmr", 0) + v.get("DLmw", 0) + v.get("ILmr", 0)}, None, p.stdout


def perf(name, seats, n):
    try:
        p = subprocess.run(["perf", "stat", "-x,", "-e", "instructions:u", binary(), name, str(n), str(seats)],
                           capture_output=True, text=True, timeout=timeout())
    except subprocess.TimeoutExpired:
        return None, [f"timed out after {timeout():.0f} s ({TIMEOUT_ENV})"], ""
    if p.returncode != 0:
        return None, p.stderr.strip().splitlines()[-1:] or ["failed"], p.stdout
    for line in p.stderr.splitlines():
        f = line.split(",")
        if len(f) > 2 and f[2].startswith("instructions"):
            return {"ir": int(f[0])}, None, p.stdout
    return None, ["no count"], p.stdout


def spread(values):
    vals = sorted(values)
    mid = vals[len(vals) // 2]
    return (vals[-1] - vals[0]) / mid if mid else 0.0


def measure(bench, backend):
    name, seats, per = bench["bench"], bench["seats"], bench["per"]
    lo, hi = COUNTS.get(name, (100, 500))
    row = dict(bench, backend=backend, n_small=lo, n_large=hi)
    probe = run_bin([name, "1", str(seats)])
    row["allocs"], row["bytes"] = parse_out(probe.stdout)
    if probe.returncode != 0:
        row["error"] = (probe.stderr.strip().splitlines() or ["failed"])[-1]
        return row
    reps = CALLGRIND_REPEATS if backend == "callgrind" else PERF_REPEATS
    count = callgrind if backend == "callgrind" else perf
    units, d1, ll = [], [], []
    works = []
    for _ in range(reps):
        if backend == "callgrind":
            # The two counts are independent processes: run them at once (same numbers as in turn).
            with ThreadPoolExecutor(max_workers=2) as pair:
                fa, fb = pair.submit(count, name, seats, lo), pair.submit(count, name, seats, hi)
                (a, err, out_a), (b, err2, out) = fa.result(), fb.result()
        else:
            a, err, out_a = count(name, seats, lo)
            b, err2, out = count(name, seats, hi)
        works.append((parse_work(out_a), parse_work(out)))
        if a is None or b is None:
            row["error"] = " ".join(err or err2)
            return row
        allocs, _ = parse_out(out)
        row["allocs"] = max(row["allocs"] or 0, allocs or 0)
        dn = (hi - lo) * per
        units.append((b["ir"] - a["ir"]) / dn)
        if "d1" in a:
            d1.append((b["d1"] - a["d1"]) / dn)
            ll.append((b["ll"] - a["ll"]) / dn)
    row["instructions"] = round(sorted(units)[len(units) // 2], 1)
    row["runs"] = [round(u, 3) for u in units]
    row["spread"] = spread(units)
    wa, wb = works[0]
    if name.startswith(("search_sim", "cmdr_", "real_cmdr_whole")) and wa is not None and wb is not None and wb > wa:
        # Work per unit (rollout decisions per simulation, a table's or a game's decisions), differenced like the
        # count: regress.py tells a changed game from slower code by it.
        row["work_per_unit"] = round((wb - wa) / (hi - lo), 4)
    plays = parse_plays(out)
    if plays:
        row["plays"] = plays
    if d1:
        row["d1_misses"] = round(d1[0], 2)
        row["ll_misses"] = round(ll[0], 2)
    return row




def symbols(path):
    p = subprocess.run(["callgrind_annotate", "--threshold=100", "--show-percs=no", path],
                       capture_output=True, text=True)
    if p.returncode != 0:
        p = subprocess.run(["callgrind_annotate", "--threshold=100", path], capture_output=True, text=True)
    out = {}
    for line in p.stdout.splitlines():
        m = re.match(r"^\s*([\d,]+)\s+(?:\([^)]*\)\s+)?(\S.*?)(?:\s+\[[^\]]*\])?\s*$", line)
        if not m or ":" not in m.group(2):
            continue
        sym = m.group(2).split(":", 1)[1] if not m.group(2).startswith("<") else m.group(2)
        out[sym] = out.get(sym, 0) + int(m.group(1).replace(",", ""))
    return out


def short(sym):
    """A symbol without its hash and generic arguments; `<A as B>::f` keeps A's last segment."""
    sym = re.sub(r"::h[0-9a-f]{16}$", "", sym)
    out, depth, i = [], 0, 0
    while i < len(sym):
        c = sym[i]
        if c == "<":
            if depth == 0 and (i == 0 or not (sym[i - 1].isalnum() or sym[i - 1] == "_")):
                j, d = i, 0
                while j < len(sym):
                    d += {"<": 1, ">": -1}.get(sym[j], 0)
                    if d == 0:
                        break
                    j += 1
                if i < 2 or sym[i - 1] != ":":
                    inner = sym[i + 1:j].split(" as ")[0]
                    out.append(short(inner).split("::")[-1])
                elif out[-2:] == [":", ":"]:
                    del out[-2:]
                i = j + 1
                continue
            depth += 1
        elif c == ">" and depth:
            depth -= 1
        elif depth == 0:
            out.append(c)
        i += 1
    return "".join(out)[-90:]


def top_symbols(name, seats):
    """Top 10 symbols by self Ir per unit, differenced like the totals."""
    lo, hi = COUNTS[name]
    with tempfile.TemporaryDirectory(prefix="top", dir=scratch()) as tmp:
        files = []
        for n in (lo, hi):
            f = os.path.join(tmp, f"{n}.out")
            r, err, _ = callgrind(name, seats, n, keep=f)
            if r is None:
                return []
            files.append(f)
        a, b = symbols(files[0]), symbols(files[1])
    diff = {s: (b.get(s, 0) - a.get(s, 0)) / (hi - lo) for s in b}
    total = sum(v for v in diff.values() if v > 0) or 1
    best = sorted(diff.items(), key=lambda kv: -kv[1])[:10]
    return [[short(s), round(v, 1), round(100 * v / total, 1)] for s, v in best]


def table(rows, base=None):
    old = {(r["bench"], r["seats"]): r for r in (base or {}).get("results", [])}
    head = f"{'bench':16} {'seats':>5} {'backend':9} {'instr/unit':>12} {'spread':>8} {'D1 miss':>8} {'LL miss':>8} {'allocs':>6}"
    if base:
        head += f" {'base':>12} {'change':>8}"
    print(head)
    for r in rows:
        if r.get("instructions") is None:
            note = r.get("error") or r.get("waiting") or "not run"
            print(f"{r['bench']:16} {r['seats']:>5} {r.get('backend', ''):9} {'waiting':>12}  {note}")
            continue
        line = (f"{r['bench']:16} {r['seats']:>5} {r['backend']:9} {r['instructions']:>12,.1f} "
                f"{100 * r['spread']:>7.3f}% {r.get('d1_misses', ''):>8} {r.get('ll_misses', ''):>8} {r['allocs']:>6}")
        o = old.get((r["bench"], r["seats"]))
        if base and o and o.get("instructions") is not None:
            if o.get("backend") != r["backend"]:
                line += f" {'-':>12} {'backend differs':>8}"
            else:
                pct = 100 * (r["instructions"] - o["instructions"]) / o["instructions"]
                line += f" {o['instructions']:>12,.1f} {pct:>+7.2f}%"
        elif base:
            line += f" {'-':>12} {'new':>8}"
        print(line)
    for r in rows:
        if r.get("instructions") is not None and r["spread"] > 0.001:
            print(f"note: {r['bench']}@{r['seats']} spread {100 * r['spread']:.3f}% is above 0.1%")


def listing():
    p = run_bin(["--list"])
    out = []
    for line in p.stdout.splitlines():
        name, seats, per, waiting, unit = line.split("\t")
        out.append({"bench": name, "seats": int(seats), "per": int(per), "unit": unit,
                    **({"waiting": waiting} if waiting else {})})
    if [(b["bench"], b["seats"]) for b in out] != ROWS:
        print("bench: note: ROWS differs from gx-bench --list; update ROWS in run.py", file=sys.stderr)
    return out


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--out", default=os.path.join(ROOT, ".spike", "bench", "bench.json"))
    ap.add_argument("--only", default="")
    ap.add_argument("--compare")
    ap.add_argument("--backend", choices=["callgrind", "perf"])
    ap.add_argument("--no-build", action="store_true")
    ap.add_argument("--bin", help="a built gx-bench to measure (tools/bench/buildonce.py ensure prints one); implies --no-build")
    ap.add_argument("--no-top", action="store_true")
    ap.add_argument("--no-cache-sim", action="store_true", help="callgrind without --cache-sim=yes: Ir only")
    ap.add_argument("--repeats", type=int, default=1, help="callgrind runs per count (default 1)")
    ap.add_argument("--show")
    ap.add_argument("--fallback", help="a perf-backend run whose spreads to embed (the baseline's fallback rows)")
    a = ap.parse_args()
    global CACHE_SIM, CALLGRIND_REPEATS
    CACHE_SIM = not a.no_cache_sim
    CALLGRIND_REPEATS = a.repeats
    base = None
    if a.compare:
        with open(a.compare) as f:
            base = json.load(f)
    if a.show:
        with open(a.show) as f:
            table(json.load(f)["results"], base)
        return 0
    if a.bin:
        global BIN
        BIN, a.no_build = os.path.abspath(a.bin), True
    backend = pick_backend(a.backend)
    if backend is None:
        print("bench: skipped (no counter)")
        return 0
    if not a.no_build:
        if not shutil.which("cargo"):
            print("bench: skipped (no cargo)")
            return 0
        b = subprocess.run(BUILD + ["--bin", "gx-bench"], cwd=ROOT)
        if b.returncode != 0:
            print("bench: skipped (build failed)")
            return 0
    digest = pin_binary()
    load0 = os.getloadavg()[0] if hasattr(os, "getloadavg") else None
    benches = listing()
    if a.only:
        want = a.only.split(",")
        benches = [b for b in benches if b["bench"] in want or f"{b['bench']}@{b['seats']}" in want]

    def one(b):
        if b.get("waiting"):
            return dict(b, backend=backend, instructions=None)
        row = measure(b, backend)
        print(f"bench: {b['bench']}@{b['seats']} {row.get('instructions')}", file=sys.stderr, flush=True)
        return row
    with ThreadPoolExecutor(max_workers=workers(len(benches))) as ex:
        rows = list(ex.map(one, benches))
    top = {}
    if backend == "callgrind" and not a.no_top:
        for name, seats in TOP:
            if any(r["bench"] == name and r["seats"] == seats for r in rows):
                top[f"{name}@{seats}"] = top_symbols(name, seats)
    sizes = {}
    for line in run_bin(["--sizes"]).stdout.splitlines():
        seats, store, derived, scratch = (int(x) for x in line.split("\t"))
        sizes[str(seats)] = {"store": store, "derived": derived, "scratch": scratch}
    if sha256(binary()) != digest:
        print("bench: the measured binary changed during the run; nothing written")
        return 1
    env = environment(backend)
    if load0 is not None:
        # the machine's 1-minute load average when the run started and ended, and its cores: a hardware
        # count moves a little with load; a Callgrind count does not
        env.update(load=[round(load0, 1), round(os.getloadavg()[0], 1)], cores=os.cpu_count())
    doc = {"schema": SCHEMA, "commit": commit(), "build": build_profile(), "backend": backend, "results": rows,
           "top": top, "sizes": sizes, "binary_sha256": digest, "env": env,
           "date": time.strftime("%Y-%m-%d %H:%M UTC", time.gmtime())}
    if a.fallback:
        with open(a.fallback) as f:
            fb = json.load(f)
        doc["fallback"] = {"backend": fb["backend"], "repeats": PERF_REPEATS,
                           "results": [{k: r.get(k) for k in ("bench", "seats", "instructions", "spread")}
                                       for r in fb["results"]]}
        for k in ("binary_sha256", "env"):
            if fb.get(k) is not None:
                doc["fallback"][k] = fb[k]
    os.makedirs(os.path.dirname(os.path.abspath(a.out)), exist_ok=True)
    with open(a.out, "w") as f:
        json.dump(doc, f, indent=1)
        f.write("\n")
    table(rows, base)
    if base and base.get("backend") != backend:
        print(f"note: base backend {base.get('backend')} differs from {backend}: changes not compared")
    print(f"bench: wrote {a.out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
