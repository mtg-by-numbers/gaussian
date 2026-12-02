#!/usr/bin/env python3
"""perf-compare-run.py: the timed part of the cross-engine comparison, one results file.

Called by `scripts/perf-compare.sh run` after its quietness check (load1 per physical core
below 0.1, no other busy process of this user); never run it directly on a loaded box.

  perf-compare-run.py run --out DIR --decks DIR [--seats 2] [--rounds 6] [--target-secs 3]
      [--min-games 40] [--max-games 20000] [--core N] [--sweep "1 8 all"] [--instructions auto|perf|none]
      [--manifest FILE] name=path [name=path ...]
  perf-compare-run.py report --out DIR | --in FILE

Every engine binary meets the shared contract (docs/site/performance/perf-compare.md):
`--seats N --decks DIR --games G --seed-list FILE --digest FILE`, one digest line per game,
and a last stdout line that is a JSON object with `games`, `turns` and `decisions`.

Method, per engine: one 0-game run (memory floor), one untimed warm run that also sizes the
engine's game count G so that G games take about --target-secs of play, then --rounds rounds
in rotated engine order; each round runs the engine twice, at G and at 3G games, pinned to one
core (taskset, GOMAXPROCS=1), wrapped in `perf stat -e instructions:u` when the PMU allows it.
A round's figures are the differences of the two runs over 2G games, so start-up and card
loading cancel: wall ns per game and per decision (monotonic clock around the process), CPU ns
per game (user+sys, wait4), instructions per game and per decision, turns and decisions per
game. Each figure is summarised over the rounds as median, mean, standard deviation,
coefficient of variation, min and max. Every engine plays the same seed list (game g uses line
g); engines that play more games play more of its lines. Determinism: every run's digest equals
the first run's on the games they share. Last, an optional core sweep runs N pinned copies at
once (G games each) for aggregate games per second.

Everything goes to DIR/results.json (one file); per-run artefacts under DIR/work and
DIR/digests. Never under /tmp.
"""

import hashlib
import json
import math
import os
import platform
import shutil
import statistics
import subprocess
import sys
import time

SCHEMA = "perf-compare/2"
WARNING = "Numbers collected on a loaded machine are not valid benchmark results."
METRICS = [
    "wall_ns_per_game", "wall_ns_per_decision", "wall_ns_per_turn", "cpu_ns_per_game",
    "instructions_per_game", "instructions_per_decision", "turns_per_game", "decisions_per_game",
    "self_ns_per_game",
]


def die(msg):
    print(f"perf-compare: {msg}", file=sys.stderr)
    sys.exit(1)


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def load1():
    with open("/proc/loadavg") as fh:
        return float(fh.read().split()[0])


def physical_cores():
    """One logical CPU id per physical core (no SMT siblings), sorted."""
    try:
        out = subprocess.run(["lscpu", "-p=CPU,CORE,SOCKET"], capture_output=True, text=True, check=True).stdout
        seen = {}
        for line in out.splitlines():
            if line.startswith("#") or not line.strip():
                continue
            cpu, core, sock = (int(x) for x in line.split(",")[:3])
            key = (sock, core)
            if key not in seen or cpu < seen[key]:
                seen[key] = cpu
        if seen:
            return sorted(seen.values())
    except (OSError, subprocess.CalledProcessError, ValueError):
        pass
    return list(range(os.cpu_count() or 1))


def cpu_model():
    try:
        with open("/proc/cpuinfo") as fh:
            for line in fh:
                if line.startswith("model name"):
                    return line.split(":", 1)[1].strip()
    except OSError:
        pass
    return platform.processor() or "unknown"


def perf_works():
    """Whether `perf stat -e instructions:u` counts here (it needs the PMU and perf_event_paranoid <= 2)."""
    if not shutil.which("perf"):
        return False, "perf not installed"
    r = subprocess.run(["perf", "stat", "-x,", "-e", "instructions:u", "--", "true"], capture_output=True, text=True)
    for line in r.stderr.splitlines():
        f = line.split(",")
        if len(f) > 2 and "instructions" in f[2]:
            if f[0].strip().isdigit():
                return True, "perf stat instructions:u"
            return False, f"perf counter unavailable: {f[0].strip()}"
    return False, f"perf stat failed: {r.stderr.strip()[-300:]}"


def last_json(text):
    for line in reversed(text.strip().splitlines()):
        line = line.strip()
        if line.startswith("{") and line.endswith("}"):
            try:
                return json.loads(line)
            except json.JSONDecodeError:
                continue
    return {}


def run_once(core, binary, args, out_prefix, use_perf):
    """Runs one engine process pinned to `core`; returns its measures."""
    perf_out = out_prefix + ".perf"
    cmd = ["taskset", "-c", str(core)]
    if use_perf:
        cmd += ["perf", "stat", "-x,", "-e", "instructions:u", "-o", perf_out, "--"]
    cmd += [binary] + args
    env = dict(os.environ, GOMAXPROCS="1")
    with open(out_prefix + ".stdout", "w") as so, open(out_prefix + ".stderr", "w") as se:
        t0 = time.monotonic_ns()
        p = subprocess.Popen(cmd, stdout=so, stderr=se, env=env)
        _, status, ru = os.wait4(p.pid, 0)
        t1 = time.monotonic_ns()
    code = os.waitstatus_to_exitcode(status)
    if code != 0:
        die(f"{' '.join(cmd)} exited {code}: {open(out_prefix + '.stderr').read()[-2000:]}")
    stats = last_json(open(out_prefix + ".stdout").read())
    instr = None
    if use_perf and os.path.isfile(perf_out):
        for line in open(perf_out):
            f = line.split(",")
            if len(f) > 2 and "instructions" in f[2] and f[0].strip().isdigit():
                instr = int(f[0])
    return {
        "wall_ns": t1 - t0,
        "cpu_ns": int((ru.ru_utime + ru.ru_stime) * 1e9),
        "maxrss_kb": ru.ru_maxrss,
        "instructions": instr,
        "games": stats.get("games"),
        "turns": stats.get("turns"),
        "decisions": stats.get("decisions"),
        "stalls": stats.get("stalls"),
        "self_secs": stats.get("secs", stats.get("cpu_s")),
        "self_clock": "wall" if "secs" in stats else ("cpu" if "cpu_s" in stats else None),
    }


def digest_lines(path):
    with open(path) as fh:
        return [ln.rstrip("\n") for ln in fh if ln.strip()]


def summarise(values):
    v = [x for x in values if x is not None and not (isinstance(x, float) and math.isnan(x))]
    if not v:
        return None
    mean = statistics.fmean(v)
    sd = statistics.stdev(v) if len(v) > 1 else 0.0
    return {"median": statistics.median(v), "mean": mean, "stdev": sd, "cv": (sd / mean) if mean else None,
            "min": min(v), "max": max(v), "n": len(v)}


def diff(a, b, key):
    if a.get(key) is None or b.get(key) is None:
        return None
    return b[key] - a[key]


def ratio(num, den):
    return (num / den) if (num is not None and den) else None


def cmd_run(argv):
    import argparse
    ap = argparse.ArgumentParser(prog="perf-compare-run.py run")
    ap.add_argument("--out", required=True)
    ap.add_argument("--decks", required=True)
    ap.add_argument("--seats", type=int, default=2)
    ap.add_argument("--rounds", type=int, default=6)
    ap.add_argument("--target-secs", type=float, default=3.0)
    ap.add_argument("--min-games", type=int, default=40)
    ap.add_argument("--max-games", type=int, default=20000)
    ap.add_argument("--warm-games", type=int, default=20)
    ap.add_argument("--games", type=int, default=0, help="fixed G for every engine (0: size per engine)")
    ap.add_argument("--core", type=int, default=-1)
    ap.add_argument("--sweep", default="1 8 all")
    ap.add_argument("--instructions", default="auto", choices=["auto", "perf", "none"])
    ap.add_argument("--manifest", default="")
    ap.add_argument("--check", default="", help="the quietness check's output, recorded as is")
    ap.add_argument("engines", nargs="+")
    a = ap.parse_args(argv)

    out = os.path.realpath(a.out)
    if out == "/tmp" or out.startswith("/tmp/"):
        die(f"--out must never be under /tmp (got {out})")
    decks = os.path.realpath(a.decks)
    deck_files = sorted(f for f in os.listdir(decks) if f.endswith(".txt"))
    if len(deck_files) < a.seats:
        die(f"--decks {decks}: need {a.seats} *.txt lists")
    engines = []
    for spec in a.engines:
        name, _, path = spec.partition("=")
        if not name or not path or not os.access(path, os.X_OK):
            die(f"bad engine spec or binary not executable: {spec}")
        engines.append((name, os.path.realpath(path)))
    phys = physical_cores()
    core = a.core if a.core >= 0 else phys[-1]
    use_perf, perf_note = False, "not requested"
    if a.instructions in ("auto", "perf"):
        use_perf, perf_note = perf_works()
        if a.instructions == "perf" and not use_perf:
            die(f"--instructions perf: {perf_note}")
    os.makedirs(os.path.join(out, "work"), exist_ok=True)
    os.makedirs(os.path.join(out, "digests"), exist_ok=True)
    host = {
        "cpu_model": cpu_model(), "physical_cores": len(phys), "logical_cores": os.cpu_count(),
        "kernel": platform.release(), "load1_before": load1(), "pinned_core": core,
        "instructions": use_perf, "instructions_note": perf_note,
        "timestamp_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "quiet_check": a.check,
    }
    manifest = json.load(open(a.manifest)) if a.manifest and os.path.isfile(a.manifest) else None

    def args_for(games, seeds, digest):
        return ["--seats", str(a.seats), "--decks", decks, "--games", str(games), "--seed-list", seeds, "--digest", digest]

    work = os.path.join(out, "work")
    warm_seeds = os.path.join(work, "seeds-warm.txt")
    with open(warm_seeds, "w") as fh:
        fh.write("\n".join(str(i) for i in range(1, a.warm_games + 1)) + "\n")

    # 1. Memory floor and warm run; the warm run sizes G.
    floor, warm, games_g = {}, {}, {}
    for name, binary in engines:
        pre = os.path.join(work, f"floor-{name}")
        floor[name] = run_once(core, binary, args_for(0, warm_seeds, pre + ".tsv"), pre, False)
        pre = os.path.join(work, f"warm-{name}")
        w = run_once(core, binary, args_for(a.warm_games, warm_seeds, pre + ".tsv"), pre, False)
        warm[name] = w
        if a.games > 0:
            g = a.games
        else:
            per = (w["self_secs"] or max(w["wall_ns"] - floor[name]["wall_ns"], 1) / 1e9) / max(a.warm_games, 1)
            g = int(math.ceil(a.target_secs / max(per, 1e-7)))
            g = max(a.min_games, min(a.max_games, g))
        games_g[name] = g + (g % 2)  # even: both seatings equally often
        print(f"{name}: G={games_g[name]} (warm {a.warm_games} games, floor RSS {floor[name]['maxrss_kb']} KB)", flush=True)

    n_seeds = 3 * max(games_g.values())
    seeds = os.path.join(out, "seed-list.txt")
    with open(seeds, "w") as fh:
        fh.write("\n".join(str(i) for i in range(1, n_seeds + 1)) + "\n")

    # 2. Rounds: G and 3G per engine, engine order rotated.
    runs, rounds = [], []
    canon = {}
    for r in range(a.rounds):
        l1 = load1()
        quiet = l1 / len(phys) < 0.1
        for pos in range(len(engines)):
            name, binary = engines[(pos + r) % len(engines)]
            g = games_g[name]
            res = {}
            for tag, n in (("g", g), ("3g", 3 * g)):
                pre = os.path.join(work, f"r{r}-{name}-{tag}")
                dig = os.path.join(out, "digests", f"r{r}-{name}-{tag}.tsv")
                m = run_once(core, binary, args_for(n, seeds, dig), pre, use_perf)
                lines = digest_lines(dig)
                m.update({"engine": name, "round": r, "order_pos": pos, "run": tag, "games_asked": n,
                          "digest_lines": len(lines), "digest_sha256": sha256(dig), "load1_before_round": l1})
                if len(lines) != n or (m["games"] is not None and m["games"] != n):
                    die(f"{name} round {r} {tag}: asked {n} games, digest has {len(lines)}, stats say {m['games']}")
                if name not in canon:
                    canon[name] = lines
                common = min(len(lines), len(canon[name]))
                m["deterministic"] = lines[:common] == canon[name][:common]
                runs.append(m)
                res[tag] = m
            gg, g3 = res["g"], res["3g"]
            dg = 2 * g
            ddec = diff(gg, g3, "decisions")
            dturns = diff(gg, g3, "turns")
            dwall = diff(gg, g3, "wall_ns")
            dinstr = diff(gg, g3, "instructions")
            self_ns = (g3["self_secs"] * 1e9 / (3 * g)) if (g3["self_secs"] is not None) else None
            rounds.append({
                "engine": name, "round": r, "order_pos": pos, "games_g": g, "quiet": quiet, "load1": l1,
                "wall_ns_per_game": dwall / dg,
                "wall_ns_per_decision": ratio(dwall, ddec),
                "wall_ns_per_turn": ratio(dwall, dturns),
                "cpu_ns_per_game": diff(gg, g3, "cpu_ns") / dg,
                "instructions_per_game": ratio(dinstr, dg),
                "instructions_per_decision": ratio(dinstr, ddec),
                "turns_per_game": ratio(dturns, dg),
                "decisions_per_game": ratio(ddec, dg),
                "self_ns_per_game": self_ns,
                "self_clock": g3["self_clock"],
                "peak_rss_kb": max(gg["maxrss_kb"], g3["maxrss_kb"]),
                "stalls_3g": g3["stalls"],
                "deterministic": gg["deterministic"] and g3["deterministic"],
            })
            print(f"round {r + 1}/{a.rounds} {name}: {dwall / dg / 1e3:.1f} us/game"
                  + (f", {dinstr / dg / 1e6:.2f} M instr/game" if dinstr is not None else ""), flush=True)

    # 3. Core sweep: N pinned copies at once, G games each.
    sweep = []
    levels = []
    for tok in a.sweep.split():
        n = len(phys) if tok == "all" else int(tok)
        if 1 <= n <= len(phys) and n not in levels:
            levels.append(n)
    for name, binary in engines:
        g = games_g[name]
        for n in sorted(levels):
            procs = []
            t0 = time.monotonic_ns()
            for w in range(n):
                pre = os.path.join(work, f"sweep-{name}-c{n}-w{w}")
                cmd = ["taskset", "-c", str(phys[w]), binary] + args_for(g, seeds, pre + ".tsv")
                so, se = open(pre + ".stdout", "w"), open(pre + ".stderr", "w")
                procs.append((subprocess.Popen(cmd, stdout=so, stderr=se, env=dict(os.environ, GOMAXPROCS="1")), pre, so, se))
            ok = True
            for p, pre, so, se in procs:
                ok &= p.wait() == 0
                so.close()
                se.close()
            t1 = time.monotonic_ns()
            if not ok:
                die(f"sweep failed: {name} at {n} cores")
            first = canon[name][:g]
            det = all(digest_lines(pre + ".tsv") == first for _, pre, _, _ in procs)
            wall = (t1 - t0) / 1e9
            sweep.append({"engine": name, "cores": n, "games_per_worker": g, "wall_s": wall,
                          "aggregate_games_per_s": n * g / wall, "per_core_games_per_s": g / wall, "deterministic": det})
            print(f"sweep {name} x{n}: {n * g / wall:.1f} games/s aggregate", flush=True)

    summary = {}
    for name, _ in engines:
        rs = [x for x in rounds if x["engine"] == name]
        summary[name] = {k: summarise([x[k] for x in rs]) for k in METRICS}
        summary[name]["peak_rss_kb"] = max(x["peak_rss_kb"] for x in rs)
        summary[name]["floor_rss_kb"] = floor[name]["maxrss_kb"]
        summary[name]["deterministic"] = all(x["deterministic"] for x in rs) and all(
            s["deterministic"] for s in sweep if s["engine"] == name)
        summary[name]["all_rounds_quiet"] = all(x["quiet"] for x in rs)
        summary[name]["games_g"] = games_g[name]

    host["load1_after"] = load1()
    doc = {
        "schema": SCHEMA, "warning": WARNING, "host": host,
        "config": {
            "decks_dir": decks, "decks": {f: sha256(os.path.join(decks, f)) for f in deck_files},
            "seats": a.seats, "rounds": a.rounds, "target_secs": a.target_secs, "games_g": games_g,
            "seed_list": seeds, "seed_list_sha256": sha256(seeds), "sweep": levels,
            "engines": [{"name": n, "bin": b, "bin_sha256": sha256(b)} for n, b in engines],
            "manifest": manifest,
        },
        "floor": floor, "warm": warm, "runs": runs, "rounds": rounds, "sweep": sweep, "summary": summary,
        "digests": {n: os.path.join(out, "digests", f"r0-{n}-3g.tsv") for n, _ in engines},
    }
    with open(os.path.join(out, "results.json"), "w") as fh:
        json.dump(doc, fh, indent=1)
        fh.write("\n")
    print(f"perf-compare: wrote {os.path.join(out, 'results.json')}")


def fmt(s, scale=1.0, unit=""):
    if not s:
        return "-"
    return f"{s['median'] / scale:.3g}{unit} (cv {100 * (s['cv'] or 0):.1f}%, {s['min'] / scale:.3g}-{s['max'] / scale:.3g})"


def cmd_report(argv):
    path = ""
    it = iter(argv)
    for x in it:
        if x == "--in":
            path = next(it, "")
        elif x == "--out":
            path = os.path.join(next(it, ""), "results.json")
        else:
            path = x
    if not path or not os.path.isfile(path):
        die("report needs --in results.json or --out DIR")
    doc = json.load(open(path))
    h, c = doc["host"], doc["config"]
    print(f"> **Note:** {doc['warning']}")
    print()
    print(f"- CPU: {h['cpu_model']} ({h['physical_cores']} physical cores), kernel {h['kernel']}, pinned core {h['pinned_core']}")
    print(f"- load1 before {h['load1_before']:.2f}, after {h.get('load1_after', 0):.2f}; instructions: {h['instructions_note']}")
    print(f"- seats {c['seats']}, rounds {c['rounds']}, decks {', '.join(sorted(c['decks']))}; G per engine {c['games_g']}")
    print()
    print("| Engine | us/game | ns/decision | M instr/game | instr/decision | turns/game | decisions/game | self-timed us/game | peak RSS MB | floor RSS MB | det. | quiet |")
    print("|---|---|---|---|---|---|---|---|---|---|---|---|")
    for name, s in doc["summary"].items():
        print(f"| {name} | {fmt(s['wall_ns_per_game'], 1e3)} | {fmt(s['wall_ns_per_decision'])} | "
              f"{fmt(s['instructions_per_game'], 1e6)} | {fmt(s['instructions_per_decision'])} | "
              f"{fmt(s['turns_per_game'])} | {fmt(s['decisions_per_game'])} | {fmt(s['self_ns_per_game'], 1e3)} | "
              f"{s['peak_rss_kb'] / 1024:.0f} | {s['floor_rss_kb'] / 1024:.0f} | "
              f"{'yes' if s['deterministic'] else 'NO'} | {'yes' if s['all_rounds_quiet'] else 'NO'} |")
    if doc.get("sweep"):
        print()
        print("| Engine | cores | aggregate games/s | per core games/s | det. |")
        print("|---|---|---|---|---|")
        for s in doc["sweep"]:
            print(f"| {s['engine']} | {s['cores']} | {s['aggregate_games_per_s']:.1f} | {s['per_core_games_per_s']:.1f} | {'yes' if s['deterministic'] else 'NO'} |")
    lines = {n: digest_lines(p) for n, p in doc["digests"].items() if os.path.isfile(p)}
    names = list(lines)
    if len(names) >= 2:
        print()
        print("## Digest agreement")
        print()
        print("Same seeds on every engine; an engine that shuffles its own way plays other games, so")
        print("agreement is expected only between engines that share a shuffle.")
        print()
        n_games = min(len(v) for v in lines.values())
        same = sum(len({lines[e][k] for e in names}) == 1 for k in range(n_games))
        print(f"- **All-engine identical games:** {same}/{n_games} ({100.0 * same / n_games if n_games else 0:.1f}%)")
        print()
        print("| Pair | Identical | First divergence |")
        print("|---|---:|---|")
        for i in range(len(names)):
            for j in range(i + 1, len(names)):
                la, lb = lines[names[i]], lines[names[j]]
                m = min(len(la), len(lb))
                eq = sum(la[k] == lb[k] for k in range(m))
                first = next((k for k in range(m) if la[k] != lb[k]), None)
                where = "none" if first is None else f"game {first} (seed {la[first].split(chr(9))[0]})"
                print(f"| {names[i]} vs {names[j]} | {eq}/{m} | {where} |")


def main():
    if len(sys.argv) < 2 or sys.argv[1] not in ("run", "report"):
        die("usage: perf-compare-run.py run|report ...")
    (cmd_run if sys.argv[1] == "run" else cmd_report)(sys.argv[2:])


if __name__ == "__main__":
    main()
