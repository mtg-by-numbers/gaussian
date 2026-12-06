#!/usr/bin/env python3
"""Assemble docs/hld/spec/bench-search-sim.json from the search sim's measurement outputs.

One entry point for the search sim's data (the search sim section of docs/bench/methods.md):

  python3 tools/bench/search_sim.py gx --out GX_DIR [--no-build]   # gaussian's raw outputs, below
  python3 tools/bench/search_sim.py assemble --gx GX_DIR (--dirac DIRAC_DIR --xref XREF_DIR | --gaussian-only) \\
      [--baseline docs/hld/spec/bench-baseline.json] [--runs A.json B.json] [--out docs/hld/spec/bench-search-sim.json]
  python3 tools/bench/search_sim.py stages A.out B.out UNITS gx|dirac   # one stage table, as JSON
  python3 tools/bench/search_sim.py incl A.out B.out UNITS [PATTERN]     # differenced cost per function

Inputs (every path from the arguments; nothing is read from a fixed place):

  --baseline   gaussian's explicit-payment rows: `search_sim_d{0,8,32}_{mark,fork}` under Callgrind and
               the perf fallback, and the baseline's commit.
  --runs       further `run.py` outputs (any backend); a row here adds a bench the baseline lacks
               (the `_autopay` benches); a bench the baseline holds keeps the baseline's number.
  --gx         gaussian's raw outputs: `ss-g.txt` and `ss-ga.txt` (`gx-bench --search-sim [autopay]`),
               `line-g.txt` (`GX_SIM_TRACE=1 gx-bench --search-sim`, stderr),
               `cg-{mark,fork,mark_autopay,fork_autopay}-d8-n{336,672}.out` (Callgrind of
               `gx-bench search_sim_d8_<child> <n> 4`), `rand-{1,3}-{1,2,3}.err` (perf stat of
               `gx-bench --random-game 1 {1,3}`), `cg-rand-{1,3}.out` (Callgrind of the same).
  --dirac      the reference engine's raw outputs from its untracked search-sim driver:
               `cg-{noelide,elide}-d{0,8,32}-n{336,672}.{out,txt}` (Callgrind, `--toggle-collect`
               not used: `main.measured` inclusive is read), `pp-{noelide,elide}-d{0,8,32}-n{336,3360}-{1,2,3}.err`
               (perf stat), `ss-d.txt` (its `-report`), `line-d.txt` (its main-line trace).
  --xref       the reference engine's re-taken random games: `pf-rand-{noelide,elide}-g{1,41}-{1,2,3}.{txt,err}`
               (`searchsim -random 1 -games {1,41} [-elide]` under perf stat).
  --gaussian-only  re-assemble gaussian's half from --gx and keep every reference-engine value of the committed
               --out file: dirac's rows, stage table, hashes, random games and searched moves. The sameness
               counts are carried only while gaussian's hashes are unchanged; when they move it stops, since the
               comparison needs dirac's leaves.

`gx` writes every --gx input from the built binary (pinned by its SHA-256, tools/bench/run.py), at most
GX_BENCH_WORKERS at once, Callgrind under the workspace scratch directory, plus `gx.json` (commit, build,
binary hash) that `assemble` records. The reference engine's inputs come from its untracked driver: no
command in this repository makes them, so its numbers are not reproducible from this repository.

`callgrind_annotate` must be on PATH for the stage tables.
"""
import argparse
import json
import os
import re
import statistics
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import profiles as P  # noqa: E402
import run as R  # noqa: E402

# Inputs are not published numbers: build and read the fast profile, not the gate's release binary.
R.BIN = os.path.join(R.ROOT, "target", "fast", "gx-bench")

GORGE = "28d54c578e2addac839f9cc5b159087290a9160e"
GO_BUILD = ("go1.26.3 linux/amd64, gc, -trimpath, no -gcflags (optimised: no -N -l), no -race, GOAMD64=v1 "
            "(read from the binary with `go version -m`)")
SIMS = 336


# ---------------------------------------------------------------- callgrind tables

def load(path, inclusive=False):
    """{function: Ir} of one Callgrind out file, self or inclusive cost."""
    p = subprocess.run(["callgrind_annotate", f"--inclusive={'yes' if inclusive else 'no'}", "--threshold=100",
                        "--show-percs=no", path], capture_output=True, text=True)
    out = {}
    for line in p.stdout.splitlines():
        m = re.match(r"^\s*([\d,]+)\s+(?:\([^)]*\)\s+)?(\S.*?)(?:\s+\[[^\]]*\])?\s*$", line)
        if not m or ":" not in m.group(2):
            continue
        sym = m.group(2).split(":", 1)[1] if not m.group(2).startswith("<") else m.group(2)
        sym = re.sub(r"::h[0-9a-f]{16}$", "", sym)
        sym = re.sub(r"<[^<>]*>", "", re.sub(r"<[^<>]*>", "", re.sub(r"<[^<>]*>", "", sym)))
        sym = sym.replace("github.com/adams-shaun/gorge/", "")
        out[sym] = out.get(sym, 0) + int(m.group(1).replace(",", ""))
    return out


GX = [  # (stage, pattern): first match wins, so order matters
    ("make child", r"sim_child_|gx_state::fork|fork_from|open_mark"),
    ("undo and savepoints", r"sim_drop_mark|rollback|restore|read_header|MarkBuffer|journal::|save_frames"),
    ("read leaf", r"sim_leaf"),
    ("policy read", r"gx_bench::|::choose$|::list$|::play_j|::to_common|::sim_rollout|::sim_act|::sim$|::canonical|"
                    r"kind_index|owner_of|cursor|stack_of"),
    ("view or cache refresh", r"gx_view::|__memset"),
    ("legal option generation", r"gx_core::legal|control::activate|control::cast::list|cast::candidates|castable|"
                                r"combat::attack::options|combat::block::options|combat::unit|combat::solver|land::list|"
                                r"gx_core::mana::plan|gx_core::cost|target::legal|activate::potential|::ability$|"
                                r"::spell$|::face$|::statics$|keyword_counters"),
    ("SBA and triggers", r"control::sba|gx_core::trigger|control::trigger|act::"),
    ("advance the game", r"."),
]
DI = [
    ("make child", r"Rollout\)\.Fork|CopyFrom|makeChild|runtime\.memmove|copyCold"),
    ("read leaf", r"readLeaf|LifeOf"),
    ("policy read", r"^main\.|minBy|sort\."),
    ("SBA and triggers", r"\.sba|sbaScan|sbaBoard|leaveGame|sweepDeparted|legendGroup|legendName|beginSBAPass|"
                         r"poisonSBA|markPassLosses|aliveCount|trigger|Trigger|fire|pending"),
    ("view or cache refresh", r"refreshTy|tyCache|grCache|typecache|Memo|pcm|memo|talliesKeep|eachOverride|eachOvRec|"
                              r"eachStatic|battlefieldHasCDAPT"),
    ("legal option generation", r"Options|options|Offers|offers|avail|castLoud|quiet|plan|planner|Gen$|Gen[A-Z]|GenB|"
                                r"kwGen|stepGen|Pay|pay|nameCard|FeatNameCard|adjustCost|buildCost|scriptAny|runPrefixes|"
                                r"liftAttack|lexLeast|sortCanonical|battlefieldOrder|canBlock|canAttack|menace"),
    ("advance the game", r"."),
]
ORDER = ["make child", "advance the game", "SBA and triggers", "view or cache refresh", "legal option generation",
         "policy read", "undo and savepoints", "read leaf"]
SETUP = re.compile(r"kgen\.|engine/cards|os\.|syscall|internal/poll|fmt\.|runtime\.(mallocgc|gcBgMark|scanobject|"
                   r"mapassign)|bufio|io\.|compress|encoding")


def stages(a, b, units, rules, fork=False):
    """One sim's instructions by stage: differenced self cost per function, grouped by name pattern."""
    if fork:
        rules = [(s, p + r"|__memcpy" if s == "make child" else p) for s, p in rules]
    A, B = load(a), load(b)
    groups = {s: {"instructions": 0.0, "top": []} for s, _ in rules}
    for sym in set(A) | set(B):
        v = (B.get(sym, 0) - A.get(sym, 0)) / units
        if v <= 0.5 or SETUP.search(sym):
            continue
        for st, pat in rules:
            if re.search(pat, sym):
                groups[st]["instructions"] += v
                groups[st]["top"].append((v, sym))
                break
    tot = sum(g["instructions"] for g in groups.values())
    out = []
    for lab in ORDER:
        g = groups.get(lab, {"instructions": 0, "top": []})
        top = [[re.sub(r"^(dirac\.|gx_[a-z]+::)", r"\1", f).replace("dirac.(*State).", "dirac.State.")[-60:], round(v)]
               for v, f in sorted(g["top"], reverse=True)[:3]]
        out.append({"label": lab, "instructions": round(g["instructions"]),
                    "share": round(100 * g["instructions"] / tot, 1) if tot else 0, "top": top})
    return {"total": round(tot), "stages": out}


def incl(a, b, units, pat=""):
    for inc in (True, False):
        A, B = load(a, inc), load(b, inc)
        d = sorted(((B.get(s, 0) - A.get(s, 0)) / units, s) for s in B)
        print("== inclusive" if inc else "== self")
        for v, s in reversed(d[-60:]):
            if not pat or re.search(pat, s):
                print(f"{v:12.0f}  {s[:170]}")


# ---------------------------------------------------------------- readers

def perf_count(path):
    for line in open(path):
        p = line.split(",")
        if len(p) > 2 and p[2].startswith("instructions"):
            return int(p[0])
    raise SystemExit(f"search_sim: no instructions:u line in {path}")


def cg_total(path):
    for line in open(path):
        if line.startswith(("summary:", "totals:")):
            return int(line.split()[1])
    raise SystemExit(f"search_sim: no totals in {path}")


def measured_incl(path):
    p = subprocess.run(["callgrind_annotate", "--inclusive=yes", "--threshold=100", "--show-percs=no", path],
                       capture_output=True, text=True)
    for line in p.stdout.splitlines():
        if "main.go:main.measured " in line:
            return int(line.split()[0].replace(",", ""))
    raise SystemExit(f"search_sim: no main.measured in {path}")


def report(path):
    """(roots, hashes {(depth, child): (hash, common, posed, saved)}, leaf lines) of a sameness report."""
    text = open(path).read()
    roots = [{"at": int(m.group(2)), "kind": int(m.group(3)), "turn": int(m.group(4)), "n": int(m.group(6))}
             for m in re.finditer(r"root (\d+) at (\d+) kind (\d+) turn (\d+) seat (\d+) n (\d+)", text)]
    hashes = {}
    for m in re.finditer(r"hash D(\d+) (?:(\w+) )?([0-9a-f]{16}) sims \d+(?: common (\d+) posed (\d+) saved (\d+))?",
                         text):
        child = (m.group(2) or "fork").lower()
        hashes[(int(m.group(1)), child)] = (m.group(3), *(int(m.group(i) or 0) / SIMS for i in (4, 5, 6)))
    return roots, hashes, text


def leaves(text, child):
    """Each simulation's normalised leaf line, `child` given for gaussian's report."""
    out = []
    for line in text.splitlines():
        if not line.startswith("sim D"):
            continue
        if child and f" {child} " not in line:
            continue
        line = re.sub(r" (Mark|Fork) ", " ", line)
        line = re.sub(r" posed \d+", "", line)
        out.append(re.sub(r"[\[\],]", "", line))
    return out


def searched_moves(path):
    """Common decisions of the fixed game with two or more common actions (the main-line trace)."""
    n = [int(m.group(1)) for m in re.finditer(r"^line \d+ .* n (\d+) keys", open(path).read(), re.M)]
    return len(n), sum(1 for x in n if x >= 2)


# ---------------------------------------------------------------- gaussian's raw outputs

def _callgrind(args, out):
    """Callgrind of the pinned binary with `args`, run as run.py runs a bench (fixed environment, a
    fixed-length path under the scratch directory); the out file is written at `out`."""
    with tempfile.TemporaryDirectory(prefix="ss", dir=R.scratch()) as tmp:
        os.symlink(os.path.abspath(R.binary()), os.path.join(tmp, "gx-bench"))
        p = subprocess.run(["valgrind", "--tool=callgrind", "--vgdb=no", f"--callgrind-out-file={os.path.abspath(out)}",
                            "./gx-bench"] + args, capture_output=True, text=True, env=R.MEASURE_ENV, cwd=tmp,
                           timeout=R.timeout())
    if p.returncode != 0:
        raise SystemExit(f"search_sim: callgrind {' '.join(args)} failed: {(p.stderr.strip().splitlines() or ['?'])[-1]}")
    return p


def _native(args, env=None):
    p = subprocess.run([R.binary()] + args, capture_output=True, text=True, timeout=R.timeout(),
                       env=dict(os.environ, **(env or {})))
    if p.returncode != 0:
        raise SystemExit(f"search_sim: gx-bench {' '.join(args)} failed: {(p.stderr.strip().splitlines() or ['?'])[-1]}")
    if "SKIP" in p.stdout:
        raise SystemExit(f"search_sim: gx-bench {' '.join(args)} skipped (no card data): {p.stdout.strip()[:120]}")
    return p


def _perf(args, err, txt):
    p = subprocess.run(["perf", "stat", "-x,", "-e", "instructions:u", "-o", os.path.abspath(err), R.binary()] + args,
                       capture_output=True, text=True, timeout=R.timeout())
    if p.returncode != 0:
        raise SystemExit(f"search_sim: perf stat {' '.join(args)} failed")
    if txt:
        with open(txt, "w") as f:
            f.write(p.stdout)


def gx(a):
    """Writes every --gx input of `assemble` into a.out from the built binary."""
    if not a.no_build:
        if subprocess.run(["cargo", "build", "--profile", "fast", "-q", "-p", "gx-bench"], cwd=R.ROOT).returncode:
            raise SystemExit("search_sim: cargo build --profile fast -p gx-bench failed")
    digest = R.pin_binary()
    os.makedirs(a.out, exist_ok=True)
    G = a.out
    jobs = []

    def report(name, args, env=None, stderr_to=None):
        def job():
            p = _native(args, env)
            with open(os.path.join(G, name), "w") as f:
                f.write(p.stderr if stderr_to else p.stdout)
        return job
    jobs.append(report("ss-g.txt", ["--search-sim"]))
    jobs.append(report("ss-ga.txt", ["--search-sim", "autopay"]))
    jobs.append(report("line-g.txt", ["--search-sim"], {"GX_SIM_TRACE": "1"}, stderr_to=True))
    for child in ("mark", "fork", "mark_autopay", "fork_autopay"):
        for n in (SIMS, 2 * SIMS):
            jobs.append(lambda c=child, n=n: _callgrind([f"search_sim_d8_{c}", str(n), "4"],
                                                         os.path.join(G, f"cg-{c}-d8-n{n}.out")))
    for games in (1, 3):
        jobs.append(lambda g=games: _callgrind(["--random-game", "1", str(g)], os.path.join(G, f"cg-rand-{g}.out")))
    # perf runs are machine dependent: run them one after another, after the Callgrind ones
    with ThreadPoolExecutor(max_workers=R.workers(len(jobs))) as ex:
        for f in [ex.submit(j) for j in jobs]:
            f.result()
    for games in (1, 3):
        for r in (1, 2, 3):
            _perf(["--random-game", "1", str(games)], os.path.join(G, f"rand-{games}-{r}.err"),
                  os.path.join(G, f"rand-{games}-{r}.txt"))
    if R.sha256(R.binary()) != digest:
        raise SystemExit("search_sim: the measured binary changed during the run")
    with open(os.path.join(G, "gx.json"), "w") as f:
        json.dump({"commit": R.commit(), "build": P.describe("fast"), "binary_sha256": digest}, f, indent=1)
        f.write("\n")
    print(f"search_sim: wrote gaussian's raw outputs to {G}")
    return 0


# ---------------------------------------------------------------- assemble

KINDS = ["priority", "mana window", "declare attackers", "declare blockers", "target", "mulligan", "trigger order"]


def assemble(a):
    base = json.load(open(a.baseline))
    prev = json.load(open(a.out)) if os.path.exists(a.out) else {}
    gonly = a.gaussian_only
    if gonly and not prev:
        raise SystemExit("search_sim: --gaussian-only keeps the reference engine's values of --out, which is missing")
    if not gonly and not (a.dirac and a.xref):
        raise SystemExit("search_sim: give --dirac and --xref, or --gaussian-only")
    gxmeta = json.load(open(os.path.join(a.gx, "gx.json"))) if os.path.exists(os.path.join(a.gx, "gx.json")) else {}
    build = base.get("build") or P.describe("fast")
    bench = {}
    # Runs first, so a bench the baseline holds keeps the baseline's number; runs add the rest.
    for doc in [json.load(open(p)) for p in a.runs] + [
            base, {"backend": base["fallback"]["backend"], "commit": base["commit"], "results": base["fallback"]["results"]}]:
        for r in doc["results"]:
            if r.get("instructions") is not None and r.get("seats") == 4:
                bench[(r["bench"], doc["backend"])] = dict(r, commit=doc["commit"])
    G = a.gx
    roots, gh, gtext = report(os.path.join(G, "ss-g.txt"))
    _, gah, gatext = report(os.path.join(G, "ss-ga.txt"))
    if gonly:
        dh = {(r["depth"], "fork"): (r["dirac"],) for r in prev["sameness"]["per_depth"]}
        dtext = None
    else:
        _, dh, dtext = report(os.path.join(a.dirac, "ss-d.txt"))
    sz = base["sizes"]["4"]
    whole = sz["store"] + sz["derived"]
    rows = []
    for pay, sfx, hashes in (("explicit", "", gh), ("automatic", "_autopay", gah)):
        for counter in ("callgrind", "perf"):
            for child in ("mark", "fork"):
                b0 = None
                for d in (0, 8, 32):
                    r = bench.get((f"search_sim_d{d}_{child}{sfx}", counter))
                    if r is None:
                        continue
                    _, com, posed, saved = hashes[(d, child)]
                    if d == 0:
                        b0 = (r["instructions"], com)
                    per = (r["instructions"] - b0[0]) / (com - b0[1]) if d and b0 else None
                    rows.append({
                        "engine": "gaussian", "label": child + (", automatic payment" if sfx else ""),
                        "commit": r["commit"], "build": build,
                        "format": "plain", "policy": "fixed", "payment": pay, "child": child, "depth": d,
                        "counter": counter, "instructions": r["instructions"],
                        "per_decision": round(per, 1) if per else None, "decisions_per_sim": round(com, 3),
                        "posed_per_sim": round(posed, 3), "elided_per_sim": 0, "allocs": r.get("allocs", 0),
                        "bytes_note": (f"{saved:,.0f} saved in the mark buffer" if child == "mark" else
                                       f"{whole:,} (whole store + `derived`; the live-bytes copy is less)"),
                        "command": f"python3 tools/bench/run.py --backend {counter} --only search_sim_d{d}_{child}{sfx}@4"})
    D = a.dirac
    work = {}
    if gonly:
        rows += [r for r in prev["rows"] if r["engine"] != "gaussian"]
        for d, v in zip((0, 8, 32), prev["sameness"]["elided_progress"]):
            work[("elide", d)] = v
    for el in ("noelide", "elide") if not gonly else ():
        for d in (0, 8, 32):
            w = [int(re.search(r"work (\d+)", open(f"{D}/cg-{el}-d{d}-n{n}.txt").read()).group(1)) for n in (336, 672)]
            work[(el, d)] = (w[1] - w[0]) / SIMS
    for counter in ("callgrind", "perf") if not gonly else ():
        for el in ("noelide", "elide"):
            b0 = None
            for d in (0, 8, 32):
                if counter == "callgrind":
                    v = (measured_incl(f"{D}/cg-{el}-d{d}-n672.out") - measured_incl(f"{D}/cg-{el}-d{d}-n336.out")) / SIMS
                    cmd = (f"GODEBUG=asyncpreemptoff=1 GOGC=off GOMAXPROCS=1 valgrind --tool=callgrind xref/bin/searchsim "
                           f"{'-elide ' if el == 'elide' else ''}-sims {{336,672}} -depth {d} (main.measured inclusive)")
                else:
                    lo = sorted(perf_count(f"{D}/pp-{el}-d{d}-n336-{r}.err") for r in (1, 2, 3))
                    hi = sorted(perf_count(f"{D}/pp-{el}-d{d}-n3360-{r}.err") for r in (1, 2, 3))
                    v = statistics.median([(y - x) / 3024 for x, y in zip(lo, hi)])
                    cmd = (f"GODEBUG=asyncpreemptoff=1 GOGC=off GOMAXPROCS=1 perf stat -e instructions:u xref/bin/searchsim "
                           f"{'-elide ' if el == 'elide' else ''}-sims {{336,3360}} -depth {d}, 3 runs each")
                com = work[(el, d)]
                if d == 0:
                    b0 = (v, com)
                per = (v - b0[0]) / (com - b0[1]) if d else None
                posed = d if el == "elide" else com
                rows.append({
                    "engine": "dirac", "label": "every decision posed" if el == "noelide" else "default elision",
                    "elision": "none" if el == "noelide" else "default", "commit": GORGE, "build": GO_BUILD,
                    "format": "plain", "policy": "fixed", "payment": "automatic", "child": "fork", "depth": d,
                    "counter": counter, "instructions": round(v, 1), "per_decision": round(per, 1) if per else None,
                    "decisions_per_sim": round(com, 3), "posed_per_sim": round(posed, 3),
                    "elided_per_sim": round(com - posed, 3), "allocs": 0,
                    "bytes_note": "30,688 copied (`CopyFrom`: core, live permanents, cold buffer)",
                    "command": "cd dirac && " + cmd + " (untracked driver copy)"})
    # sameness: gaussian's mark leaves (both payments) against dirac's, simulation by simulation
    dl = leaves(dtext, None) if dtext is not None else None
    per_depth = []
    for d in (0, 8, 32):
        row = {"depth": d, "gaussian": gh[(d, "mark")][0], "gaussian_autopay": gah[(d, "mark")][0],
               "dirac": dh[(d, "fork")][0]}
        if dl is None:
            old = next(x for x in prev["sameness"]["per_depth"] if x["depth"] == d)
            if (old["gaussian"], old["gaussian_autopay"]) != (row["gaussian"], row["gaussian_autopay"]):
                raise SystemExit(f"search_sim: gaussian's leaves moved at D = {d} (hash {row['gaussian']}, was "
                                 f"{old['gaussian']}): comparing them with dirac's needs its raw outputs (--dirac)")
            for k in ("differ", "roots", "differ_autopay", "roots_autopay"):
                row[k] = old[k]
        for key, text in (("", gtext), ("_autopay", gatext)) if dl is not None else ():
            gl = [x for x in leaves(text, "Mark") if x.startswith(f"sim D{d} ")]
            dd = [x for x in dl if x.startswith(f"sim D{d} ")]
            diff = [x for x, y in zip(gl, dd) if x != y]
            row["differ" + key] = len(diff)
            row["roots" + key] = sorted({int(re.search(r" r(\d+) ", x).group(1)) for x in diff})
        row["mark_equals_fork"] = gh[(d, "mark")][0] == gh[(d, "fork")][0] and gah[(d, "mark")][0] == gah[(d, "fork")][0]
        per_depth.append(row)
    live_equal = all(m.group(1) == m.group(2) for t in (gtext, gatext)
                     for m in re.finditer(r"roots_live_equal (\d+)/(\d+)", t))
    common_g, moves_g = searched_moves(os.path.join(G, "line-g.txt"))
    if gonly:
        common_d, moves_d = prev["game"]["common"], prev["game"]["searched_moves_dirac"]
    else:
        common_d, moves_d = searched_moves(os.path.join(D, "line-d.txt"))
    st = {"gaussian mark": stages(f"{G}/cg-mark-d8-n336.out", f"{G}/cg-mark-d8-n672.out", SIMS, GX),
          "gaussian fork": stages(f"{G}/cg-fork-d8-n336.out", f"{G}/cg-fork-d8-n672.out", SIMS, GX, fork=True),
          "gaussian mark, automatic payment": stages(f"{G}/cg-mark_autopay-d8-n336.out",
                                                      f"{G}/cg-mark_autopay-d8-n672.out", SIMS, GX),
          "dirac": (prev["stages"]["dirac"] if gonly else
                    stages(f"{D}/cg-noelide-d8-n336.out", f"{D}/cg-noelide-d8-n672.out", SIMS, DI))}
    # random games
    def med(xs):
        return statistics.median(xs)
    gx_rand = med([(perf_count(f"{G}/rand-3-{r}.err") - perf_count(f"{G}/rand-1-{r}.err")) / 2 for r in (1, 2, 3)])
    gx_rand_cg = (cg_total(f"{G}/cg-rand-3.out") - cg_total(f"{G}/cg-rand-1.out")) / 2
    gx_last = open(f"{G}/rand-1-1.txt").read()
    gx_posed = int(re.search(r"decisions: (\d+)", gx_last).group(1))
    gx_turns = int(re.search(r"turns: (\d+)", gx_last).group(1))
    gx_over = "over: true" in gx_last
    X = a.xref
    drand = {}
    for el in ("noelide", "elide") if not gonly else ():
        # 40 games differenced: the driver's one-time setup varies by a few million instructions per run.
        v = med([(perf_count(f"{X}/pf-rand-{el}-g41-{r}.err") - perf_count(f"{X}/pf-rand-{el}-g1-{r}.err")) / 40
                 for r in (1, 2, 3)])
        t = open(f"{X}/pf-rand-{el}-g1-1.txt").read()
        m = re.search(r"decisions (\d+) skipped (\d+) turns (\d+) over (\w+)", t)
        drand[el] = (v, int(m.group(1)), int(m.group(2)), int(m.group(3)), m.group(4) == "true")
    gm = {x["label"]: x["instructions"] for x in st["gaussian mark"]["stages"]}
    gf = {x["label"]: x["instructions"] for x in st["gaussian fork"]["stages"]}
    dv = {x["label"]: x["instructions"] for x in st["dirac"]["stages"]}
    ga = {x["label"]: x["instructions"] for x in st["gaussian mark, automatic payment"]["stages"]}

    def r_(x):
        return f"{x:,.0f}"

    def gap(k):
        return gm[k] / dv[k] if dv.get(k) else 0
    why = {
        "view or cache refresh": "gaussian keeps `derived` views and refreshes the slots a change dirtied; dirac has no "
                                 "derived views, only small type and grant caches.",
        "legal option generation": "gaussian rebuilds the list at every posed decision and its policy lists the "
                                   "options again, since a decision carries only their count. Open work: the "
                                   "designed `cast_cand` and `mana_potential` caches.",
        "advance the game": "every control write is an emitted event with its journal record under a mark; rollback "
                            f"and re-pose add {r_(gm['undo and savepoints'])} more.",
    }
    ranked = sorted(why, key=gap, reverse=True)
    meaning = [f"{k[0].upper() + k[1:]}: {r_(gm[k])} instructions per simulation on gaussian (mark) against "
               f"{r_(dv[k])} on dirac ({gap(k):,.1f}x){', the widest gap' if i == 0 else ''}. {why[k][0].upper() + why[k][1:]}"
               for i, k in enumerate(ranked)]
    meaning += [
        f"State-based actions and triggers: {r_(gm['SBA and triggers'])} on gaussian against "
        f"{r_(dv['SBA and triggers'])} on dirac, whose check rescans for seats leaving the game and legend groups at "
        "every pass.",
        f"Making the child: a mark costs {r_(gm['make child'])} instructions (the cost moves into undo records), "
        f"gaussian's live-bytes fork {r_(gf['make child'])} under Callgrind, which counts every copied word, and "
        f"dirac's copy {r_(dv['make child'])}, because its state is about 30 KB, not 222 KB.",
        f"Automatic payment removes the mana window: the D = 8 mark simulation's legal option generation falls from "
        f"{r_(gm['legal option generation'])} to {r_(ga['legal option generation'])} and its total from "
        f"{r_(st['gaussian mark']['total'])} to {r_(st['gaussian mark, automatic payment']['total'])}.",
    ]
    d8 = {(x["payment"], x["child"], x["counter"]): x for x in rows if x["engine"] == "gaussian" and x["depth"] == 8}
    ex, au = d8[("explicit", "mark", "callgrind")], d8.get(("automatic", "mark", "callgrind"))
    game = prev.get("game", {})
    game.update({"searched_moves": moves_g, "searched_moves_dirac": moves_d, "common": common_g})
    game["per_decision"] = {
        pay: {c: bench[(name, c)]["instructions"] for c in ("callgrind", "perf") if (name, c) in bench}
        for pay, name in (("explicit", "real_game"), ("automatic", "real_game_autopay"))}
    if common_g != common_d:
        raise SystemExit(f"search_sim: common decisions differ ({common_g} against {common_d})")
    sim = {
        "schema": 1, "gaussian_commit": base["commit"], "gaussian_build": build,
        "gaussian_binary_sha256": gxmeta.get("binary_sha256"),
        "gorge_commit": GORGE, "go_build": GO_BUILD,
        "reference_kept": ("dirac's rows, stage table, hashes, random games and searched moves kept from the previous "
                           "assembly (search_sim.py --gaussian-only); not reproducible from this repository")
        if gonly else prev.get("reference_kept"),
        "definition": {"every": 50, "per_root": 16, "attack_from": 500, "depths": [0, 8, 32], "turn_cap": 40,
                       "n_small": SIMS, "n_large": 2 * SIMS},
        "game": game,
        "roots": [dict(r, kind=KINDS[r["kind"]]) for r in roots], "rows": rows,
        "sameness": {
            "sims": SIMS, "per_depth": per_depth, "roots_live_equal": live_equal,
            "elided_progress": [work[("elide", d)] for d in (0, 8, 32)],
            "list_differences": [762, 801],
            "why": "both come from one seat's defender mana creature. At two blocker decisions (common decisions 762 "
                   "and 801) dirac lists it as a blocker and gaussian does not: gaussian's payment, the fixed "
                   "policy's explicit one and the engine's automatic one alike, tapped that creature for an earlier "
                   "cast, while dirac's automatic payment tapped lands. The creature stays tapped through the "
                   "opponents' turns on gaussian only. Root 17 is one of those decisions (so its action lists "
                   "differ), and some root-11 rollouts at D = 32 reach the same blocks. A difference in which "
                   "sources an automatic payment picks, not a rules difference; the other common decisions match "
                   "option for option.",
            "elided_roots": prev.get("sameness", {}).get("elided_roots", "")},
        "stages": st, "meaning": meaning,
        "payment": {"posed_share": 100 * (ex["posed_per_sim"] - ex["decisions_per_sim"]) / ex["posed_per_sim"],
                    "instr_saved": (100 * (ex["instructions"] - au["instructions"]) / ex["instructions"]) if au else None,
                    "autopay_posed": game.get("posed_autopay"),
                    "rows": {f"D{x['depth']} {x['child']} {x['counter']}": [x["instructions"], y["instructions"]]
                             for x in rows for y in rows
                             if x["engine"] == y["engine"] == "gaussian" and x["payment"] == "explicit"
                             and y["payment"] == "automatic" and (x["depth"], x["child"], x["counter"]) ==
                             (y["depth"], y["child"], y["counter"])}},
        "random": {
            "seed": 1, "definition": prev["random"]["definition"],
            "rows": [
                {"engine": "gaussian", "payment": "explicit", "counter": "perf", "posed": gx_posed, "turns": gx_turns,
                 "over": gx_over, "per_game": gx_rand, "per_decision": gx_rand / gx_posed, "commit": base["commit"]},
                {"engine": "gaussian", "payment": "explicit", "counter": "callgrind", "posed": gx_posed,
                 "turns": gx_turns, "over": gx_over, "per_game": gx_rand_cg, "per_decision": gx_rand_cg / gx_posed,
                 "commit": base["commit"]}] + [
                {"engine": "dirac", "payment": "automatic", "counter": "perf",
                 "elision": ("every decision posed" if el == "noelide" else
                             f"default elision ({v[1]:,} posed, {v[2]:,} elided)"),
                 "posed": v[1], "elided": v[2], "turns": v[3], "over": v[4], "per_game": v[0],
                 "per_decision": v[0] / (v[1] + v[2]), "commit": GORGE, "build": GO_BUILD}
                for el, v in drand.items()] + ([r for r in prev["random"]["rows"] if r["engine"] != "gaussian"]
                                               if gonly else []),
            "first_difference": prev["random"]["first_difference"], "gate": prev["random"]["gate"]},
        "commander": prev["commander"],
        "not_run": [
            ("plain, random policy, any child, D = 0, 8, 32 (search sim)",
             "random play is measured as whole games only; random rollouts need agreeing option lists to compare"),
            ("Commander, fixed or random, any payment, any child, any D", "the Commander variant is defined above; budget"),
            ("gorge (the first reference engine), every cell",
             "skipped as not cheap (its copy is a pointer-graph clone)"),
            ("dirac, default elision: the same leaves",
             "not comparable by construction (later leaf positions); measured, hashes differ")],
        "api_findings": [f for f in prev.get("api_findings", []) if "automatic payment" not in f],
    }
    with open(a.out, "w") as f:
        json.dump(sim, f, indent=1)
        f.write("\n")
    for d in per_depth:
        print(d)
    for k, v in st.items():
        print(k, v["total"], [(x["label"], x["instructions"]) for x in v["stages"]])
    print("searched moves", moves_g, moves_d, "common", common_g)
    return 0


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    s = sub.add_parser("assemble")
    s.add_argument("--baseline", default="docs/hld/spec/bench-baseline.json")
    s.add_argument("--runs", nargs="*", default=[])
    s.add_argument("--gx", required=True)
    s.add_argument("--dirac")
    s.add_argument("--xref")
    s.add_argument("--gaussian-only", action="store_true")
    s.add_argument("--out", default="docs/hld/spec/bench-search-sim.json")
    x = sub.add_parser("gx")
    x.add_argument("--out", required=True)
    x.add_argument("--no-build", action="store_true")
    t = sub.add_parser("stages")
    t.add_argument("a")
    t.add_argument("b")
    t.add_argument("units", type=float)
    t.add_argument("which", choices=["gx", "dirac"])
    i = sub.add_parser("incl")
    i.add_argument("a")
    i.add_argument("b")
    i.add_argument("units", type=float)
    i.add_argument("pattern", nargs="?", default="")
    a = ap.parse_args()
    if a.cmd == "assemble":
        return assemble(a)
    if a.cmd == "gx":
        return gx(a)
    if a.cmd == "stages":
        print(json.dumps(stages(a.a, a.b, a.units, GX if a.which == "gx" else DI), indent=1))
        return 0
    incl(a.a, a.b, a.units, a.pattern)
    return 0


if __name__ == "__main__":
    sys.exit(main())
