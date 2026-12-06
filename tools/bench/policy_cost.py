#!/usr/bin/env python3
"""Measure per-decision and per-game policy cost under Callgrind and perf stat.

Runs the `policy_cost` example binary (`crates/gx-bench/examples/policy_cost.rs`)
over the `fixed`, `random` and `heuristic` baselines on seeds 1..=3:

  (a) Instructions (Callgrind Ir, deterministic and load-independent):
      - `--collect-atstart=no --toggle-collect=*policy_call*` gives exact Ir
        inside `policy_call` (which includes `chars::pull` when `needs_chars`
        is set plus `gx_policy::answer`).
      - `--collect-atstart=no --toggle-collect=*play_policy_game*
        --toggle-collect=*play_replay_game*` on `--mode both` gives whole-game
        Ir with policy calls and with `Replay` (without policy calls), excluding
        card loading, while asserting identical `gxchain64` event-chain hashes.
  (b) Cycles (`perf stat -x, -e cycles:u,instructions:u`, pinned with
      `taskset -c 2`, never under `nice`):
      - Runs only when `load1 / nproc < 0.1` right before the timed run.
      - If `--skip-cycles` is passed, cycles are not run and record `"skipped"`
        without waiting.
      - If `perf` or `taskset` is absent, or a probe (`perf stat` on `true`,
        before any load check) finds a PMU counter that does not parse,
        cycles record `"unavailable"` without waiting.
      - If load is too high (the only case that waits), waits up to
        `--quiet-wait` seconds (default 300, shared across the run), then
        records `"busy"`; every later pair records `"busy"` without waiting.
      - If a measured pair still reports `<not supported>`, it and every
        later pair record `"unavailable"`, with no wait and no more runs.
      - Differences two repeat counts (`lo`, `hi`) for `--mode policy` and
        `--mode replay` so card-loading startup cancels cleanly.

Output JSON (medians + raw per-seed rows) is written under `target/policy-cost/`
and never committed.

  python3 tools/bench/policy_cost.py [--out target/policy-cost/policy-cost.json]
                                     [--policies fixed,random,heuristic]
                                     [--seeds 1,2,3] [--turn-cap 300]
                                     [--no-build] [--quiet-wait 300]
"""

import argparse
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

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import profiles as P  # noqa: E402
import run as R  # noqa: E402

sys.path.insert(0, os.path.join(R.ROOT, "tools", "lib"))
from jobs import job_budget  # noqa: E402

ROOT = R.ROOT
BIN = os.path.join(ROOT, "target", "fast", "examples", "policy_cost")
DEFAULT_OUT = os.path.join(ROOT, "target", "policy-cost", "policy-cost.json")
SCRATCH_ROOT = os.path.join(ROOT, "target", "policy-cost", "scratch")
SCHEMA = 1

POLICIES = ("fixed", "random", "heuristic")
DEFAULT_SEEDS = (1, 2, 3)
DEFAULT_TURN_CAP = 300
QUIET_THRESHOLD = 0.1
DEFAULT_QUIET_WAIT = 300.0
QUIET_POLL_S = 5.0
PERF_PIN_CORE = 2
DEFAULT_PERF_REPEATS = (2, 12)
CALLGRIND_TIMEOUT_S = 540.0
PERF_TIMEOUT_S = 120.0
PMU_PROBE_TIMEOUT_S = 10.0
NON_OK_STATUSES = ("skipped", "unavailable", "busy")

ANNOTATE_RE = re.compile(
    r"^\s*([\d,]+)\s+(?:\([^)]*\)\s+)?(\S.*?)(?:\s+\[[^\]]*\])?\s*$"
)


def parse_int_list(spec):
    out = [int(x.strip()) for x in spec.split(",") if x.strip()]
    if not out:
        raise ValueError(f"empty integer list: {spec!r}")
    return out


def parse_repeat_pair(spec):
    parts = [int(x.strip()) for x in spec.split(",") if x.strip()]
    if len(parts) != 2 or parts[0] <= 0 or parts[1] <= parts[0]:
        raise ValueError(f"bad repeat pair {spec!r}: expected LO,HI with 0 < LO < HI")
    return parts[0], parts[1]


def median(values):
    """Exact median of a non-empty numeric sequence; None if empty."""
    xs = sorted(values)
    n = len(xs)
    if n == 0:
        return None
    mid = n // 2
    if n % 2 == 1:
        return xs[mid]
    return (xs[mid - 1] + xs[mid]) / 2.0


def parse_game_json(stdout):
    """Parse the last JSON object line printed by `policy_cost`."""
    for line in reversed(stdout.splitlines()):
        s = line.strip()
        if s.startswith("{") and s.endswith("}"):
            return json.loads(s)
    raise ValueError("no JSON output line from policy_cost")


def parse_callgrind_summary(text):
    """Parse `events:` and `summary:`/`totals:` from a Callgrind output file."""
    events = summary = None
    for line in text.splitlines():
        if line.startswith("events:"):
            events = line.split()[1:]
        elif line.startswith("summary:") or line.startswith("totals:"):
            summary = [int(x) for x in line.split()[1:]]
    if not events or not summary:
        raise ValueError("missing events/summary in callgrind output")
    return dict(zip(events, summary))


def parse_callgrind_annotate_inclusive(text):
    """Parse `callgrind_annotate --auto=no --inclusive=yes` into `{symbol: max_ir}`."""
    out = {}
    for line in text.splitlines():
        m = ANNOTATE_RE.match(line)
        if not m or ":" not in m.group(2):
            continue
        raw = m.group(2)
        sym = raw if raw.startswith("<") else raw.split(":", 1)[1]
        val = int(m.group(1).replace(",", ""))
        if sym not in out or val > out[sym]:
            out[sym] = val
    return out


def find_symbol_ir(sym_map, suffix):
    """Return inclusive Ir for the symbol ending with `::suffix` (or equal to `suffix`)."""
    needle = f"::{suffix}"
    hits = [(k, v) for k, v in sym_map.items() if k == suffix or k.endswith(needle)]
    if not hits:
        raise KeyError(f"symbol {suffix!r} not found in callgrind_annotate output")
    hits.sort(key=lambda kv: (-kv[1], kv[0]))
    return hits[0][1]


def parse_perf_stat(stderr):
    """Parse `perf stat -x, -e cycles:u,instructions:u` CSV stderr into `{event: int | None}`."""
    out = {}
    for line in stderr.splitlines():
        parts = [p.strip() for p in line.split(",")]
        if len(parts) < 3 or not parts[2]:
            continue
        raw_val, ev = parts[0], parts[2]
        if not raw_val or raw_val.startswith("<"):
            out[ev] = None
        else:
            try:
                out[ev] = int(float(raw_val))
            except ValueError:
                out[ev] = None
    return out


def diff_perf_runs(lo_ev, hi_ev, dn, decisions):
    """Difference two `perf stat` counts over `dn = hi - lo` repeated games."""
    if dn <= 0:
        raise ValueError(f"invalid repeat difference {dn}")
    if decisions <= 0:
        raise ValueError(f"invalid decision count {decisions}")
    cyc_lo, cyc_hi = lo_ev.get("cycles:u"), hi_ev.get("cycles:u")
    ins_lo, ins_hi = lo_ev.get("instructions:u"), hi_ev.get("instructions:u")
    cycles_per_game = (cyc_hi - cyc_lo) / dn if (cyc_lo is not None and cyc_hi is not None) else None
    instr_per_game = (ins_hi - ins_lo) / dn if (ins_lo is not None and ins_hi is not None) else None
    ipc = (instr_per_game / cycles_per_game) if (instr_per_game and cycles_per_game and cycles_per_game > 0) else None
    return {
        "cycles_per_game": round(cycles_per_game, 1) if cycles_per_game is not None else None,
        "instructions_per_game": round(instr_per_game, 1) if instr_per_game is not None else None,
        "cycles_per_decision": round(cycles_per_game / decisions, 2) if cycles_per_game is not None else None,
        "instructions_per_decision": round(instr_per_game / decisions, 2) if instr_per_game is not None else None,
        "ipc": round(ipc, 3) if ipc is not None else None,
    }


def perf_preflight_status(skip_cycles, has_perf, has_taskset):
    """Return initial non-ok perf status before checking load, or None to run perf."""
    if skip_cycles:
        return "skipped"
    if not (has_perf and has_taskset):
        return "unavailable"
    return None


def pmu_probe(run_fn=subprocess.run):
    """True when `perf stat` on `true` reads both `cycles:u` and `instructions:u`.

    Runs `taskset -c 2 perf stat -x, -e cycles:u,instructions:u -- true`
    (never under `nice`, a short timeout); any `OSError`, timeout or counter
    that does not parse to a number gives `False`.
    """
    cmd = [
        "taskset", "-c", str(PERF_PIN_CORE),
        "perf", "stat", "-x,", "-e", "cycles:u,instructions:u", "--", "true",
    ]
    try:
        p = run_fn(cmd, capture_output=True, text=True, timeout=PMU_PROBE_TIMEOUT_S)
    except (OSError, subprocess.TimeoutExpired):
        return False
    ev = parse_perf_stat(p.stderr or "")
    return ev.get("cycles:u") is not None and ev.get("instructions:u") is not None


def perf_counters_available(perf_policy, perf_replay):
    """True when both perf runs returned usable counter values (not `<not supported>`)."""
    if perf_policy is None or perf_replay is None:
        return False
    for p in (perf_policy, perf_replay):
        if p.get("cycles_per_game") is None or p.get("cycles_per_decision") is None:
            return False
        if "instructions_per_game" in p and p["instructions_per_game"] is None:
            return False
    return True


def summarize_perf_status(rows):
    """Summarize raw row perf statuses into one status word for the policy summary."""
    statuses = []
    for r in rows:
        st = r.get("perf", {}).get("status")
        if st is None:
            v = r.get("cycles_per_decision")
            st = "ok" if isinstance(v, (int, float)) else (v or "unavailable")
        statuses.append(st)
    non_ok = [s for s in statuses if s != "ok"]
    if not non_ok:
        return "ok"
    for candidate in NON_OK_STATUSES:
        if candidate in non_ok:
            return candidate
    return non_ok[0]


def compute_seed_metrics(
    game,
    policy_ir,
    game_ir_with,
    game_ir_without,
    perf_policy=None,
    perf_replay=None,
    perf_status=None,
):
    """Assemble one raw `(policy, seed)` row from Callgrind and optional perf stat counts."""
    decisions = int(game["decisions"])
    if decisions <= 0:
        raise ValueError(f"decisions must be positive, got {decisions}")
    if game.get("replay_match") is not True:
        raise ValueError(f"replay_match was not true for {game}")
    delta_ir_game = game_ir_with - game_ir_without
    row = {
        "policy": game["policy"],
        "seed": int(game["seed"]),
        "turn_cap": int(game["turn_cap"]),
        "decisions": decisions,
        "turns": int(game["turns"]),
        "winner": int(game["winner"]),
        "stalled": bool(game["stalled"]),
        "events": int(game["events"]),
        "chain_hash": game["chain_hash"],
        "replay_match": True,
        "policy_ir": int(policy_ir),
        "ir_per_decision": round(policy_ir / decisions, 1),
        "ir_per_game_with_policy": int(game_ir_with),
        "ir_per_game_without_policy": int(game_ir_without),
        "delta_ir_per_game": int(delta_ir_game),
        "delta_ir_per_decision": round(delta_ir_game / decisions, 1),
        "policy_share_pct": round(100.0 * policy_ir / game_ir_with, 2) if game_ir_with > 0 else 0.0,
    }
    if perf_policy is not None and perf_replay is not None:
        if perf_counters_available(perf_policy, perf_replay):
            p_cyc = perf_policy["cycles_per_game"]
            r_cyc = perf_replay["cycles_per_game"]
            delta_cyc_game = p_cyc - r_cyc
            row["perf"] = {
                "status": "ok",
                "with_policy": perf_policy,
                "without_policy": perf_replay,
                "delta_cycles_per_game": round(delta_cyc_game, 1),
                "delta_cycles_per_decision": round(delta_cyc_game / decisions, 2),
            }
            row["cycles_per_decision"] = perf_policy["cycles_per_decision"]
            row["delta_cycles_per_decision"] = row["perf"]["delta_cycles_per_decision"]
        else:
            row["perf"] = {
                "status": "unavailable",
                "with_policy": perf_policy,
                "without_policy": perf_replay,
                "delta_cycles_per_game": None,
                "delta_cycles_per_decision": None,
            }
            row["cycles_per_decision"] = "unavailable"
            row["delta_cycles_per_decision"] = "unavailable"
    else:
        status = "busy" if perf_status is None else perf_status
        if status not in NON_OK_STATUSES:
            raise ValueError(f"invalid non-ok perf status {status!r}")
        row["perf"] = {"status": status}
        row["cycles_per_decision"] = status
        row["delta_cycles_per_decision"] = status
    return row


def aggregate_policy(policy, rows):
    """Compute per-policy medians across seeds."""
    mine = [r for r in rows if r["policy"] == policy]
    if not mine:
        raise ValueError(f"no raw rows for policy {policy!r}")
    cyc_vals = [r["cycles_per_decision"] for r in mine if isinstance(r["cycles_per_decision"], (int, float))]
    dcyc_vals = [
        r["delta_cycles_per_decision"]
        for r in mine
        if isinstance(r["delta_cycles_per_decision"], (int, float))
    ]
    all_cyc = len(cyc_vals) == len(mine)
    all_dcyc = len(dcyc_vals) == len(mine)
    raw_status = summarize_perf_status(mine)
    if raw_status == "ok" and all_cyc and all_dcyc:
        perf_status = "ok"
        cyc_summary = round(median(cyc_vals), 1)
        dcyc_summary = round(median(dcyc_vals), 1)
    else:
        perf_status = raw_status if raw_status != "ok" else "unavailable"
        cyc_summary = perf_status
        dcyc_summary = perf_status
    return {
        "policy": policy,
        "seeds": [r["seed"] for r in mine],
        "decisions_per_game": round(median([r["decisions"] for r in mine]), 1),
        "turns_per_game": round(median([r["turns"] for r in mine]), 1),
        "ir_per_decision": round(median([r["ir_per_decision"] for r in mine]), 1),
        "ir_per_game_with_policy": round(median([r["ir_per_game_with_policy"] for r in mine]), 1),
        "ir_per_game_without_policy": round(median([r["ir_per_game_without_policy"] for r in mine]), 1),
        "delta_ir_per_game": round(median([r["delta_ir_per_game"] for r in mine]), 1),
        "delta_ir_per_decision": round(median([r["delta_ir_per_decision"] for r in mine]), 1),
        "policy_share_pct": round(median([r["policy_share_pct"] for r in mine]), 2),
        "perf_status": perf_status,
        "cycles_per_decision": cyc_summary,
        "delta_cycles_per_decision": dcyc_summary,
    }


def is_quiet(load1, nproc, threshold=QUIET_THRESHOLD):
    """True when `load1 / nproc < threshold`."""
    return (load1 / max(1, nproc)) < threshold


def wait_for_quiet(
    remaining_budget_s,
    threshold=QUIET_THRESHOLD,
    poll_s=QUIET_POLL_S,
    load_fn=None,
    nproc=None,
    sleep_fn=time.sleep,
    clock_fn=time.monotonic,
):
    """Wait up to `remaining_budget_s` for `load1 / nproc < threshold`.

    Returns `(quiet, load1, waited_s, remaining_budget_s)`.
    """
    load_fn = load_fn or (lambda: os.getloadavg()[0])
    nproc = nproc or (os.cpu_count() or 1)
    t0 = clock_fn()
    load1 = float(load_fn())
    if is_quiet(load1, nproc, threshold):
        return True, round(load1, 2), 0.0, remaining_budget_s
    deadline = t0 + max(0.0, remaining_budget_s)
    while clock_fn() < deadline:
        step = min(poll_s, max(0.0, deadline - clock_fn()))
        if step <= 0:
            break
        sleep_fn(step)
        load1 = float(load_fn())
        waited = clock_fn() - t0
        rem = max(0.0, remaining_budget_s - waited)
        if is_quiet(load1, nproc, threshold):
            return True, round(load1, 2), round(waited, 2), rem
    waited = clock_fn() - t0
    return False, round(load1, 2), round(waited, 2), 0.0


def scratch_dir():
    os.makedirs(SCRATCH_ROOT, exist_ok=True)
    return os.path.abspath(SCRATCH_ROOT)


def build_binary():
    """Build `policy_cost` in the fast profile under `nice -n 19`."""
    env = dict(os.environ)
    cargo_bin = os.path.join(os.path.expanduser("~"), ".cargo", "bin")
    if os.path.isdir(cargo_bin):
        env["PATH"] = cargo_bin + os.pathsep + env.get("PATH", "")
    env["CARGO_BUILD_JOBS"] = job_budget(env)
    cmd = ["nice", "-n", "19", "cargo", "build", "--profile", "fast", "-q", "-p", "gx-bench", "--example", "policy_cost"]
    p = subprocess.run(cmd, cwd=ROOT, env=env)
    if p.returncode != 0:
        raise RuntimeError(f"build failed with exit code {p.returncode}")


def pin_binary():
    digest = R.sha256(BIN)
    dst = os.path.join(scratch_dir(), f"policy_cost-{digest[:16]}")
    if not os.path.exists(dst) or R.sha256(dst) != digest:
        shutil.copy2(BIN, dst + ".part")
        os.replace(dst + ".part", dst)
    return dst, digest


def measure_env():
    """Fixed minimal environment for Callgrind/perf runs, keeping `GX_ORACLE_DIR` if set."""
    env = dict(R.MEASURE_ENV)
    if os.environ.get("GX_ORACLE_DIR"):
        env["GX_ORACLE_DIR"] = os.environ["GX_ORACLE_DIR"]
    return env


def run_callgrind_pass(bin_path, policy, seed, turn_cap, mode, toggles):
    """Run one Callgrind pass from a fixed-length symlink under `scratch_dir()`."""
    with tempfile.TemporaryDirectory(prefix="cg", dir=scratch_dir()) as tmp:
        out_path = os.path.join(tmp, "cg.out")
        link = os.path.join(tmp, "policy_cost")
        os.symlink(os.path.abspath(bin_path), link)
        cmd = ["valgrind", "--tool=callgrind", "--vgdb=no", "--collect-atstart=no"]
        for t in toggles:
            cmd.append(f"--toggle-collect={t}")
        cmd += [
            f"--callgrind-out-file={out_path}",
            "./policy_cost",
            "--policy", policy,
            "--seed", str(seed),
            "--turn-cap", str(turn_cap),
            "--mode", mode,
            "--repeats", "1",
        ]
        p = subprocess.run(
            cmd,
            capture_output=True,
            text=True,
            env=measure_env(),
            cwd=tmp,
            timeout=CALLGRIND_TIMEOUT_S,
        )
        if p.returncode != 0:
            raise RuntimeError(
                f"callgrind failed ({policy} seed={seed} mode={mode}): "
                + (p.stderr.strip().splitlines()[-1] if p.stderr.strip() else "no stderr")
            )
        with open(out_path, encoding="utf-8", errors="replace") as f:
            summary = parse_callgrind_summary(f.read())
        syms = None
        if mode == "both":
            ann = subprocess.run(
                ["callgrind_annotate", "--auto=no", "--inclusive=yes", "--threshold=100", "--show-percs=no", out_path],
                capture_output=True,
                text=True,
                timeout=60,
            )
            if ann.returncode != 0:
                ann = subprocess.run(
                    ["callgrind_annotate", "--auto=no", "--inclusive=yes", "--threshold=100", out_path],
                    capture_output=True,
                    text=True,
                    timeout=60,
                )
            if ann.returncode != 0:
                raise RuntimeError(f"callgrind_annotate failed ({policy} seed={seed})")
            syms = parse_callgrind_annotate_inclusive(ann.stdout)
        return parse_game_json(p.stdout), summary, syms


def measure_callgrind_seed(bin_path, policy, seed, turn_cap):
    """Run both Callgrind passes for one `(policy, seed)` and cross-check `policy_call`."""
    _, pol_sum, _ = run_callgrind_pass(
        bin_path, policy, seed, turn_cap, "policy", ["*policy_call*"]
    )
    policy_ir = pol_sum["Ir"]
    game, _, syms = run_callgrind_pass(
        bin_path,
        policy,
        seed,
        turn_cap,
        "both",
        ["*play_policy_game*", "*play_replay_game*"],
    )
    game_ir_with = find_symbol_ir(syms, "play_policy_game")
    game_ir_without = find_symbol_ir(syms, "play_replay_game")
    both_policy_ir = find_symbol_ir(syms, "policy_call")
    if both_policy_ir != policy_ir:
        raise RuntimeError(
            f"policy_call Ir mismatch ({policy} seed={seed}): "
            f"toggle={policy_ir} vs inclusive={both_policy_ir}"
        )
    return game, policy_ir, game_ir_with, game_ir_without


def run_perf_one(bin_path, policy, seed, turn_cap, mode, repeats):
    """Run `taskset -c 2 perf stat -x, -e cycles:u,instructions:u` (never under `nice`)."""
    cmd = [
        "taskset", "-c", str(PERF_PIN_CORE),
        "perf", "stat", "-x,", "-e", "cycles:u,instructions:u",
        bin_path,
        "--policy", policy,
        "--seed", str(seed),
        "--turn-cap", str(turn_cap),
        "--mode", mode,
        "--repeats", str(repeats),
    ]
    p = subprocess.run(
        cmd,
        capture_output=True,
        text=True,
        env=measure_env(),
        cwd=ROOT,
        timeout=PERF_TIMEOUT_S,
    )
    if p.returncode != 0:
        raise RuntimeError(
            f"perf stat failed ({policy} seed={seed} mode={mode} r={repeats}): "
            + (p.stderr.strip().splitlines()[-1] if p.stderr.strip() else "no stderr")
        )
    return parse_game_json(p.stdout), parse_perf_stat(p.stderr)


def measure_perf_seed(bin_path, policy, seed, turn_cap, lo, hi):
    """Measure differenced hardware cycles and instructions for policy and Replay runs."""
    game_lo, pol_lo = run_perf_one(bin_path, policy, seed, turn_cap, "policy", lo)
    _, pol_hi = run_perf_one(bin_path, policy, seed, turn_cap, "policy", hi)
    _, rep_lo = run_perf_one(bin_path, policy, seed, turn_cap, "replay", lo)
    _, rep_hi = run_perf_one(bin_path, policy, seed, turn_cap, "replay", hi)
    decisions = int(game_lo["decisions"])
    dn = hi - lo
    return (
        diff_perf_runs(pol_lo, pol_hi, dn, decisions),
        diff_perf_runs(rep_lo, rep_hi, dn, decisions),
    )


def format_table(summary_rows):
    lines = [
        f"{'policy':10} {'dec/game':>9} {'Ir/dec (pol)':>13} {'Ir/game (pol)':>14} "
        f"{'Ir/game (rep)':>14} {'delta Ir/dec':>13} {'cyc/dec':>11} {'d-cyc/dec':>11}"
    ]
    for r in summary_rows:
        cyc = (
            f"{r['cycles_per_decision']:>11,.1f}"
            if isinstance(r["cycles_per_decision"], (int, float))
            else f"{r['cycles_per_decision']:>11}"
        )
        dcyc = (
            f"{r['delta_cycles_per_decision']:>11,.1f}"
            if isinstance(r["delta_cycles_per_decision"], (int, float))
            else f"{r['delta_cycles_per_decision']:>11}"
        )
        lines.append(
            f"{r['policy']:10} {r['decisions_per_game']:>9,.1f} {r['ir_per_decision']:>13,.1f} "
            f"{r['ir_per_game_with_policy']:>14,.0f} {r['ir_per_game_without_policy']:>14,.0f} "
            f"{r['delta_ir_per_decision']:>13,.1f} {cyc} {dcyc}"
        )
    return "\n".join(lines)


def collect_perf(
    policies,
    seeds,
    skip_cycles,
    has_perf,
    has_taskset,
    quiet_wait,
    nproc,
    measure_fn,
    load_fn=None,
    sleep_fn=time.sleep,
    clock_fn=time.monotonic,
    log_fn=None,
    probe_fn=None,
):
    """Collect optional perf stat results and load readings for each `(policy, seed)`.

    Only high load waits. `--skip-cycles` records `"skipped"`; missing
    `perf`/`taskset` or a failed PMU probe (`probe_fn`, default `pmu_probe`,
    run before any load check) records `"unavailable"` for every pair with no
    wait. Once one pair is `"busy"` or reports `<not supported>` counters,
    every later pair records the same status with a load reading but no wait
    and no `measure_fn` call.
    """
    load_fn = load_fn or (lambda: os.getloadavg()[0])
    probe_fn = probe_fn or pmu_probe
    preflight = perf_preflight_status(skip_cycles, has_perf, has_taskset)
    if preflight is None and not probe_fn():
        preflight = "unavailable"
        if log_fn:
            log_fn("policy_cost: cycles unavailable (PMU probe found no cycles:u/instructions:u)")
    perf_results = {}
    load_readings = []
    if preflight is not None:
        for policy in policies:
            for seed in seeds:
                perf_results[(policy, seed)] = (None, None, preflight)
        return perf_results, load_readings

    remaining_wait = max(0.0, quiet_wait)
    perf_aborted_busy = False
    perf_aborted_unavailable = False
    for policy in policies:
        for seed in seeds:
            key = (policy, seed)
            if perf_aborted_busy or perf_aborted_unavailable:
                aborted_status = "busy" if perf_aborted_busy else "unavailable"
                load1 = round(float(load_fn()), 2)
                load_readings.append({
                    "policy": policy,
                    "seed": seed,
                    "load1": load1,
                    "nproc": nproc,
                    "load_per_core": round(load1 / nproc, 4),
                    "waited_s": 0.0,
                    "status": aborted_status,
                })
                perf_results[key] = (None, None, aborted_status)
                continue
            quiet, load1, waited, remaining_wait = wait_for_quiet(
                remaining_wait,
                nproc=nproc,
                load_fn=load_fn,
                sleep_fn=sleep_fn,
                clock_fn=clock_fn,
            )
            entry = {
                "policy": policy,
                "seed": seed,
                "load1": load1,
                "nproc": nproc,
                "load_per_core": round(load1 / nproc, 4),
                "waited_s": waited,
                "status": "ok" if quiet else "busy",
            }
            load_readings.append(entry)
            if not quiet:
                perf_aborted_busy = True
                perf_results[key] = (None, None, "busy")
                if log_fn:
                    log_fn(
                        f"policy_cost: cycles skipped (busy: load1={load1} on {nproc} cores after {waited:.1f}s)"
                    )
                continue
            if log_fn:
                log_fn(f"policy_cost: perf {policy} seed={seed} (load1={load1} on {nproc} cores)")
            p_pol, p_rep = measure_fn(policy, seed)
            row_status = "ok" if perf_counters_available(p_pol, p_rep) else "unavailable"
            entry["status"] = row_status
            perf_results[key] = (p_pol, p_rep, row_status)
            if row_status == "unavailable":
                perf_aborted_unavailable = True
                if log_fn:
                    log_fn("policy_cost: cycles unavailable (<not supported> counters); not measuring the rest")
    return perf_results, load_readings


def env_metadata(commit_override=None):
    rustc = shutil.which("rustc") or os.path.join(os.path.expanduser("~"), ".cargo", "bin", "rustc")
    return {
        "commit": commit_override or R.commit(),
        "build": P.describe("fast"),
        "compiler": R.first_line([rustc, "--version"]),
        "valgrind": R.first_line(["valgrind", "--version"]),
        "perf": R.first_line(["perf", "--version"]),
        "cpu": R.cpu_model(),
        "cores": os.cpu_count(),
        "kernel": platform.release(),
        "machine": platform.machine(),
    }


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--out", default=DEFAULT_OUT)
    ap.add_argument("--policies", default=",".join(POLICIES))
    ap.add_argument("--seeds", default=",".join(str(s) for s in DEFAULT_SEEDS))
    ap.add_argument("--turn-cap", type=int, default=DEFAULT_TURN_CAP)
    ap.add_argument("--no-build", action="store_true")
    ap.add_argument("--skip-cycles", action="store_true")
    ap.add_argument("--quiet-wait", type=float, default=DEFAULT_QUIET_WAIT)
    ap.add_argument("--perf-repeats", default=",".join(str(x) for x in DEFAULT_PERF_REPEATS))
    ap.add_argument("--workers", type=int, default=0)
    ap.add_argument("--commit", default=None)
    a = ap.parse_args(argv)

    policies = [p.strip() for p in a.policies.split(",") if p.strip()]
    seeds = parse_int_list(a.seeds)
    perf_lo, perf_hi = parse_repeat_pair(a.perf_repeats)

    if not shutil.which("valgrind"):
        print("policy_cost: FAIL: valgrind is not on PATH", file=sys.stderr)
        return 1
    if not a.no_build:
        build_binary()
    bin_path, digest = pin_binary()

    # Step (b) FIRST: timed perf stat while machine may be quiet (never under nice).
    nproc = os.cpu_count() or 1
    perf_results, load_readings = collect_perf(
        policies=policies,
        seeds=seeds,
        skip_cycles=a.skip_cycles,
        has_perf=bool(shutil.which("perf")),
        has_taskset=bool(shutil.which("taskset")),
        quiet_wait=a.quiet_wait,
        nproc=nproc,
        measure_fn=lambda p, s: measure_perf_seed(bin_path, p, s, a.turn_cap, perf_lo, perf_hi),
        log_fn=lambda msg: print(msg, file=sys.stderr, flush=True),
    )

    # Step (a) SECOND: Callgrind Ir (deterministic, load-independent, parallel across workers).
    tasks = [(p, s) for p in policies for s in seeds]
    max_w = a.workers if a.workers > 0 else min(6, max(1, nproc // 4))
    max_w = max(1, min(max_w, len(tasks)))

    def cg_one(pair):
        policy, seed = pair
        game, pol_ir, with_ir, without_ir = measure_callgrind_seed(bin_path, policy, seed, a.turn_cap)
        p_pol, p_rep, p_status = perf_results.get((policy, seed), (None, None, "busy"))
        row = compute_seed_metrics(game, pol_ir, with_ir, without_ir, p_pol, p_rep, perf_status=p_status)
        print(
            f"policy_cost: cg {policy} seed={seed} dec={row['decisions']} "
            f"ir/dec={row['ir_per_decision']} with={row['ir_per_game_with_policy']} "
            f"without={row['ir_per_game_without_policy']}",
            file=sys.stderr,
            flush=True,
        )
        return row

    with ThreadPoolExecutor(max_workers=max_w) as ex:
        raw_rows = list(ex.map(cg_one, tasks))

    summary_rows = [aggregate_policy(p, raw_rows) for p in policies]
    doc = {
        "schema": SCHEMA,
        "date": time.strftime("%Y-%m-%d %H:%M UTC", time.gmtime()),
        "binary_sha256": digest,
        "turn_cap": a.turn_cap,
        "seeds": seeds,
        "perf_repeats": [perf_lo, perf_hi],
        "perf_pin_core": PERF_PIN_CORE,
        "quiet_wait_s": a.quiet_wait,
        "quiet_threshold_per_core": QUIET_THRESHOLD,
        "env": env_metadata(a.commit),
        "load1_readings": load_readings,
        "summary": summary_rows,
        "raw": raw_rows,
    }
    os.makedirs(os.path.dirname(os.path.abspath(a.out)), exist_ok=True)
    with open(a.out, "w", encoding="utf-8") as f:
        json.dump(doc, f, indent=2)
        f.write("\n")
    print(format_table(summary_rows))
    print(f"policy_cost: wrote {a.out}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
