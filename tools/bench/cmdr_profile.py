#!/usr/bin/env python3
"""Commander game profiles: docs/bench/commander-games.md.

One four-seat Commander table of the committed M1 id lists
(`crates/gx-bench/tests/m1/{001,002,004,005}.ids.tsv`), played with the release
build and stand-in cards, measured in three ways:

  1. Two native `pair` runs, at a small and the full seed range, difference their
     wall time and decisions (or `perf stat`'s task-clock when the PMU is
     readable): decisions per second in play, with process start and the
     one-per-process card-data load cancelled.
  2. Two Callgrind runs (`--cache-sim=no`) at two seed counts, 4 and 12 by
     default: the difference of their totals is instructions per decision (the
     card-data load cancels); `callgrind_annotate --inclusive=yes|no` gives the
     top symbols per decision, and the self Ir of the per-game setup files
     separates the per-game setup from the play and the load.
  3. `perf stat` at the same two seed counts when the PMU is readable: cycles
     per decision. Skipped, and the page says so, when it is not.

The generator builds nothing: it runs the binaries the job already built. The
native runs use the release `pair` binary; the Callgrind runs use the same
code as `--profile profiling` (the release profile plus line tables), so
inlined frames resolve to the crate that owns them. No workflow runs it
yet: its decisions per second are wall time, so run it by hand on a quiet
box. Every number is recorded in
docs/hld/spec/bench-manifest.json, so the page check can trace it.

  python3 -I tools/bench/cmdr_profile.py --lists crates/gx-bench/tests/m1 \\
      --bin target/release/gx-bench --seeds 1-64 \\
      --out docs/bench/commander-games.md --img docs/bench/img/commander-games.svg

`--dry-run` prints every command without running it. A measurement the host
cannot take prints "not measured", never a stale value.
"""

import argparse
import json
import os
import re
import shlex
import shutil
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import charts  # noqa: E402
import gameprof as G  # noqa: E402
import manifest  # noqa: E402
import run as R  # noqa: E402

ROOT = R.ROOT
LISTS = os.path.join(ROOT, "crates", "gx-bench", "tests", "m1")
DECKS = ("001", "002", "004", "005")
GX_BENCH = os.path.join(ROOT, "target", "release", "gx-bench")
PAIR = os.path.join(ROOT, "target", "release", "pair")
CG_PAIR = os.path.join(ROOT, "target", "profiling", "pair")
TOOL = "tools/bench/cmdr_profile.py"
PERF_EVENTS = "task-clock,cycles:u,instructions:u"
CAP = 20000
PHASES = ("card-data load", "per-game setup", "per-decision play")
# What a run pays per game, not per decision: linking and seating a table. Every
# other instruction scales with the decisions (play) or is paid once (the load).
SETUP_FILES = ("crates/gx-run/src/pair/game.rs", "crates/gx-run/src/pair/seats.rs",
               "crates/gx-run/src/pair/share.rs", "crates/gx-bench/src/real_cmdr/",
               "crates/gx-bench/src/real/")


# ---------------------------------------------------------------- command lines


def quoted(cmd):
    return " ".join(shlex.quote(str(x)) for x in cmd)


def seed_range(spec):
    """"1-64" as (1, 64)."""
    m = re.fullmatch(r"\s*(\d+)\s*-\s*(\d+)\s*", spec or "")
    if not m or int(m.group(1)) > int(m.group(2)):
        raise ValueError(f"bad seed range {spec!r}: expected LO-HI with LO <= HI")
    return int(m.group(1)), int(m.group(2))


def count_pair(spec):
    """"4,12" as (4, 12): two seed counts, measured from the range's first seed."""
    parts = [x.strip() for x in (spec or "").split(",")]
    if len(parts) != 2 or not all(p.isdigit() for p in parts):
        raise ValueError(f"bad count pair {spec!r}: expected LO,HI counts")
    lo, hi = int(parts[0]), int(parts[1])
    if lo < 1 or hi <= lo:
        raise ValueError(f"bad count pair {spec!r}: expected 1 <= LO < HI")
    return lo, hi


def result_path(first, last, tag):
    """The result file of one run: `pair` writes results under target/ only."""
    return os.path.join(ROOT, "target", "pair", "cmdr-profile", f"{tag}-{first}-{last}.json")


def pair_command(pair_bin, first, last, lists, tag, sha="HEAD"):
    """One four-seat table of the id lists, stood in, four rotations, one job."""
    return [pair_bin, "--seats", ",".join(["fixed-commander"] * 4), "--seeds", f"{first}..{last}",
            "--lists", lists, "--decks", ",".join(DECKS), "--standins", "true",
            "--rotations", "4", "--cap", str(CAP), "--commit", sha, "--summary", "--jobs", "1",
            "--live", "0", "--out", result_path(first, last, tag)]


def callgrind_command(pair_cmd, out_file):
    return ["env", "-i", "PATH=/usr/bin:/bin", "valgrind", "--tool=callgrind", "--cache-sim=no",
            "--vgdb=no", f"--callgrind-out-file={out_file}", *pair_cmd]


def annotate_command(out_file, inclusive):
    cmd = ["callgrind_annotate", "--auto=no", "--threshold=100", "--show-percs=no"]
    if inclusive:
        cmd.append("--inclusive=yes")
    cmd.append(out_file)
    return cmd


def perf_command(pair_cmd, slot):
    return ["perf", "stat", "-x,", "-e", PERF_EVENTS, "--", *G._taskset_prefix(slot["core"]), *pair_cmd]


def default_pair(bin_path):
    if bin_path:
        return os.path.join(os.path.dirname(os.path.abspath(bin_path)), "pair")
    return PAIR


def seed_runs(a):
    """The seed ranges the runs take: the low and full native runs, the two Callgrind counts."""
    first, last = seed_range(a.seeds)
    cg_lo, cg_hi = count_pair(a.callgrind_seeds)
    return first, min(last, first + a.low_seeds - 1), last, first + cg_lo - 1, first + cg_hi - 1


def scratch_dir():
    """The scratch directory under the workspace (never /tmp); made by the run, not by a dry run."""
    base = os.environ.get(R.SCRATCH_ENV) or os.path.join(ROOT, "target", "bench-scratch")
    return os.path.abspath(os.path.join(base, "cmdr-profile"))


def plan(a):
    """Every command the run executes, in order (dry-run prints this)."""
    first, lo_last, last, cg_lo, cg_hi = seed_runs(a)
    pair_bin = a.pair_bin or default_pair(a.bin)
    cg_bin = a.cg_bin or CG_PAIR
    out = [(["python3", "-I", TOOL, *sys.argv[1:]], "the page and its manifest rows")]
    for hi in (lo_last, last):
        out.append((pair_command(pair_bin, first, hi, a.lists, "pair"), f"pair, seeds {first}-{hi}"))
    for hi in (cg_lo, cg_hi):
        cmd = pair_command(cg_bin, first, hi, a.lists, "cg")
        cg = os.path.join(scratch_dir(), f"cg-{first}-{hi}.out")
        out.append((callgrind_command(cmd, cg), f"Callgrind, seeds {first}-{hi}"))
        out.append((annotate_command(cg, False), "self Ir"))
        out.append((annotate_command(cg, True), "inclusive Ir"))
    if pmu_readable() and shutil.which("perf"):
        for hi in (cg_lo, cg_hi):
            cmd = pair_command(pair_bin, first, hi, a.lists, "perf")
            out.append((perf_command(cmd, {"core": (os.cpu_count() or 1) - 1}), f"perf stat, seeds {first}-{hi}"))
    else:
        out.append((["#", "perf stat skipped: the PMU is not readable"], "no cycles tile"))
    return out


# ---------------------------------------------------------------- measuring


def run(cmd, timeout, env=None):
    if "--out" in cmd:
        os.makedirs(os.path.dirname(cmd[cmd.index("--out") + 1]), exist_ok=True)
    p = subprocess.run(cmd, capture_output=True, text=True, cwd=ROOT, timeout=timeout, env=env)
    if p.returncode != 0:
        tail = ((p.stdout or "") + (p.stderr or "")).strip().splitlines()[-6:]
        raise RuntimeError(f"{cmd[0]} failed ({p.returncode}): " + " / ".join(tail))
    return p


def read_pair(cmd, text, seeds, wall_ms):
    """One pair run: its games, decisions and outcomes from the summary line and the result file."""
    summary = None
    for line in reversed((text or "").splitlines()):
        if line.startswith('{"games"') and line.endswith("}"):
            summary = json.loads(line)
            break
    with open(cmd[cmd.index("--out") + 1], encoding="utf-8") as f:
        result = json.load(f)
    if summary is None or not summary.get("games"):
        return None
    return {"seeds": seeds, "games": summary["games"], "decisions": result["decisions"],
            "ended": summary["ended"], "deccap": summary["deccap"], "turncap": summary["turncap"], "wall_ms": wall_ms,
            "standins": (result.get("decks") or {}).get("standins")}


def measure_pair(pair_bin, first, last, a):
    cmd = pair_command(pair_bin, first, last, a.lists, "pair", commit())
    t = time.monotonic()
    p = run(cmd, a.pair_timeout)
    got = read_pair(cmd, p.stdout, (first, last), (time.monotonic() - t) * 1000.0)
    if got is None:
        raise RuntimeError(f"pair seeds {first}-{last} played no game")
    return got


def measure_callgrind(cg_bin, scratch, first, last, a):
    cmd = pair_command(cg_bin, first, last, a.lists, "cg", commit())
    out = os.path.join(scratch, f"cg-{first}-{last}.out")
    p = run(callgrind_command(cmd, out), a.timeout, env={"PATH": "/usr/bin:/bin"})
    summary = G.read_callgrind_summary(out)
    if not summary or "Ir" not in summary:
        return None
    cg = {
        "total": summary["Ir"],
        "self": G.annotate_file(out, inclusive=False),
        "incl": G.annotate_file(out, inclusive=True),
        "files": annotate_by_file(out),
    }
    return cg, read_pair(cmd, p.stdout, (first, last), 0)


def measure_perf(pair_bin, first, last, slot, a):
    cmd = pair_command(pair_bin, first, last, a.lists, "perf", commit())
    return G.parse_perf_stat(run(perf_command(cmd, slot), a.perf_timeout).stderr)


def pmu_readable(path="/proc/sys/kernel/perf_event_paranoid"):
    try:
        with open(path, encoding="utf-8") as f:
            return int(f.read().strip()) <= 1
    except (OSError, ValueError):
        return False


# ---------------------------------------------------------------- the numbers


def parse_by_file(text):
    """Self Ir per source file, summed from `callgrind_annotate --inclusive=no` output."""
    out = {}
    for line in text.splitlines():
        m = G.ANNOTATE_RE.match(line)
        if not m:
            continue
        raw = m.group(2)
        if ":" not in raw:
            continue
        file = raw.split(":", 1)[0]
        out[file] = out.get(file, 0) + int(m.group(1).replace(",", ""))
    return out


def annotate_by_file(path):
    """Self Ir per source file, from `callgrind_annotate --inclusive=no` (summed per file)."""
    cmd = ["callgrind_annotate", "--auto=no", "--threshold=100", "--show-percs=no", path]
    p = subprocess.run(cmd, capture_output=True, text=True)
    if p.returncode != 0:
        cmd = ["callgrind_annotate", "--auto=no", "--threshold=100", path]
        p = subprocess.run(cmd, capture_output=True, text=True)
    return parse_by_file(p.stdout)


def setup_ir(files):
    """The self Ir of the per-game setup files (link, stand-in and seat)."""
    return sum(ir for file, ir in (files or {}).items() if file.startswith(SETUP_FILES))


def phase_split(lo_cg, hi_cg, p_lo, p_hi, headline):
    """The three phases for a run the size of `headline`, from the measured rates.

    The difference of the two Callgrind runs gives instructions per decision
    (everything that grows with the decisions) and per game (the setup files
    that grow with the games; the link is once per worker and order, so it
    cancels). The load is the larger run's total less those two: it is paid
    once per process whatever the seed count.
    """
    dd = p_hi["decisions"] - p_lo["decisions"]
    dg = p_hi["games"] - p_lo["games"]
    dt = hi_cg["total"] - lo_cg["total"]
    if dd <= 0 or dg <= 0 or dt <= 0:
        return None
    setup_hi, setup_lo = setup_ir(hi_cg.get("files")), setup_ir(lo_cg.get("files"))
    seat = (setup_hi - setup_lo) / dg
    if seat < 0:
        seat = 0.0
    play_unit = (dt - seat * dg) / dd
    if play_unit < 0:
        return None
    link = max(0.0, setup_hi - seat * p_hi["games"])
    load = hi_cg["total"] - setup_hi - play_unit * p_hi["decisions"]
    if load < 0:
        return None
    play = play_unit * headline["decisions"]
    setup = seat * headline["games"] + link
    total = load + play + setup
    return {
        "phases": [(name, value, 100.0 * value / total)
                   for name, value in zip(PHASES, (load, setup, play))],
        "total": total,
        "per_decision": play_unit,
        "per_game": seat,
        "load": load,
        "games": headline["games"],
        "decisions": headline["decisions"],
    }


def native_rates(low, high):
    """Decisions per second in play: the two native runs' difference cancels the load."""
    dw = high["wall_ms"] - low["wall_ms"]
    dd = high["decisions"] - low["decisions"]
    return dd * 1000.0 / dw if dw > 0 and dd > 0 else None


def perf_rates(e_lo, e_hi, dd):
    """Hardware cycles and instructions per decision, and CPU seconds per decision."""
    cyc = (e_hi.get("cycles:u") or 0) - (e_lo.get("cycles:u") or 0)
    inst = (e_hi.get("instructions:u") or 0) - (e_lo.get("instructions:u") or 0)
    task = (e_hi.get("task-clock") or 0) - (e_lo.get("task-clock") or 0)
    if dd <= 0 or cyc <= 0:
        return None
    out = {"cycles_per_decision": cyc / dd,
           "instructions_per_decision": inst / dd if inst > 0 else None}
    if task > 0:
        out["decisions_per_s"] = dd * 1000.0 / task
    return out


def top_symbols(cg_lo, cg_hi, dd, per_decision, limit=15):
    selfd = G.diff_symbols(cg_lo["self"], cg_hi["self"], dd)
    inc = G.diff_symbols(cg_lo["incl"], cg_hi["incl"], dd)
    return (G.top_table(selfd, per_decision, limit=limit, exclude_crt=False),
            G.top_table(inc, per_decision, limit=limit, exclude_crt=True))


def callgrind_numbers(lo_cg, hi_cg, p_lo, p_hi, headline):
    """Instructions per decision, the phase split and the two symbol tables, from one pair."""
    dd = p_hi["decisions"] - p_lo["decisions"]
    dt = hi_cg["total"] - lo_cg["total"]
    if dd <= 0 or dt <= 0:
        return None
    ir = dt / dd
    self_rows, inc_rows = top_symbols(lo_cg, hi_cg, dd, ir)
    return {"ir_per_decision": ir, "phases": phase_split(lo_cg, hi_cg, p_lo, p_hi, headline),
            "top_self": self_rows, "top_inclusive": inc_rows}


def commit():
    try:
        p = subprocess.run(["git", "rev-parse", "--short=10", "HEAD"], capture_output=True,
                           text=True, cwd=ROOT, timeout=30)
        return p.stdout.strip() if p.returncode == 0 else "unknown"
    except (OSError, subprocess.TimeoutExpired):
        return "unknown"


def collect(a):
    pair_bin = a.pair_bin or default_pair(a.bin)
    cg_bin = a.cg_bin or CG_PAIR
    for path, profile in ((pair_bin, "--release"), (cg_bin, "--profile profiling")):
        if not os.path.exists(path):
            raise SystemExit(f"cmdr_profile: {path} is missing; build it with "
                             f"`cargo build {profile} -p gx-run --bin pair`")
    scratch = scratch_dir()
    os.makedirs(scratch, exist_ok=True)
    first, lo_last, last, cg_lo_last, cg_hi_last = seed_runs(a)
    doc = {"commit": commit(), "build": R.build_profile("release"), "machine": R.cpu_model(),
           "command": "python3 -I " + quoted([TOOL, *sys.argv[1:]]),
           "seeds": last - first + 1, "native": None, "callgrind": None, "perf": None}

    low = measure_pair(pair_bin, first, lo_last, a)
    high = measure_pair(pair_bin, first, last, a)
    doc["native"] = {"low": low, "high": high}
    rate = native_rates(low, high)
    if rate is not None:
        doc["native"]["decisions_per_s"] = rate

    cg_lo = measure_callgrind(cg_bin, scratch, first, cg_lo_last, a)
    cg_hi = measure_callgrind(cg_bin, scratch, first, cg_hi_last, a)
    if cg_lo and cg_hi and cg_lo[1] and cg_hi[1]:
        (lo_cg, p_lo), (hi_cg, p_hi) = cg_lo, cg_hi
        got = callgrind_numbers(lo_cg, hi_cg, p_lo, p_hi, high)
        if got:
            got["seeds"] = (cg_lo_last, cg_hi_last)
            doc["callgrind"] = got

    if pmu_readable() and shutil.which("perf"):
        try:
            with G.quiet_slot(max_wait=a.quiet_wait) as slot:
                e_lo = measure_perf(pair_bin, first, cg_lo_last, slot, a)
                e_hi = measure_perf(pair_bin, first, cg_hi_last, slot, a)
            if cg_lo and cg_hi and cg_lo[1] and cg_hi[1]:
                dd_cg = cg_hi[1]["decisions"] - cg_lo[1]["decisions"]
                got = perf_rates(e_lo, e_hi, dd_cg)
                doc["perf"] = got or {"skipped": "hardware counter skipped: no counter delta"}
                if got and got.get("decisions_per_s"):
                    doc["native"]["decisions_per_s"] = got["decisions_per_s"]
        except (RuntimeError, ValueError) as e:
            doc["perf"] = {"skipped": f"hardware counter skipped: {e}"}
    else:
        doc["perf"] = {"skipped": "hardware counter skipped: the PMU is not readable"}
    return doc


# ---------------------------------------------------------------- the page


def measured(value, key, counter="Ir"):
    """A published number with its source, so the manifest can trace it."""
    if value is None:
        return None
    return manifest.derived(value, manifest.stated(0, "cmdr_profile", key, counter))


def fmt(value, nd=0):
    if value is None:
        return "not measured"
    return f"{value:,.{nd}f}" if nd else f"{value:,.0f}"


def tile(href, question, value, unit, caption):
    return (f'<a class="stat" href="#{href}"><span class="stat-q">{question}</span>'
            f'<span class="stat-v">{value}</span><span class="stat-u">{unit}</span>'
            f'<span class="stat-c">{caption}</span></a>')


def image_ref(out, img):
    return os.path.relpath(img, os.path.dirname(os.path.abspath(out))).replace(os.sep, "/")


def symbol_table(rows, prefix):
    out = ["| Symbol | Ir per decision | Share |", "|---|---:|---:|"]
    for r in rows:
        ir = measured(r["ir"], f"{prefix}.{r['symbol']}.ir")
        pct = measured(r["pct"], f"{prefix}.{r['symbol']}.pct", "%")
        out.append(f"| `{r['symbol']}` | {fmt(ir)} | {fmt(pct, 1)}% |")
    return out


def standins_sentence(native):
    """The pair run's stand-in stamp as the page states it: the picker version, the stand-ins per
    deck, which commanders were stood in and the digest of the Oracle id pairs."""
    st = ((native or {}).get("high") or {}).get("standins")
    if not st:
        return "Stand-ins: not recorded by this build."
    per = ", ".join(str(n) for n in st.get("per_deck", []))
    cmd = sum(1 for c in st.get("commander", []) if c)
    return (f"Stand-ins (picker `{st.get('picker')}`): `{per}` per deck, `{cmd}` commanders, "
            f"digest `{st.get('digest')}`.")


def render(doc):
    """The page as text; every measured number traces to the manifest."""
    commit_ = doc.get("commit") or "unknown"
    native = doc.get("native")
    cg = doc.get("callgrind")
    perf = doc.get("perf") or {}
    machine = doc.get("machine") or "machine class not recorded"
    build = doc.get("build") or "release profile"
    command = doc.get("command") or "python3 -I " + TOOL
    tiles, out = [], ["# Commander game profiles", "",
                      f"One four-seat Commander table of the committed M1 id lists, stood in with cards every "
                      f"engine supports, played to its end or its cap. Numbers from: gaussian commit "
                      f"`{commit_}`, {build}, one worker on {machine}. The command: `{command}`. "
                      f"{standins_sentence(native)}", ""]

    if native:
        high = native["high"]
        dps = measured(native.get("decisions_per_s"), "native.decisions_per_s", "decisions/s")
        per_dec = measured((cg or {}).get("ir_per_decision"), "callgrind.ir_per_decision")
        cycles = measured((perf or {}).get("cycles_per_decision"), "perf.cycles_per_decision", "cycles")
        games = measured(high["games"], "native.games", "games")
        seeds = measured(doc.get("seeds"), "native.seeds", "seeds")
        ended = measured(100.0 * high["ended"] / high["games"], "native.ended_share", "%")
        tiles.append(tile("where-the-instructions-go", "Decisions a second", fmt(dps),
                          "decisions/s", "one worker, release profile, load cancelled"))
        tiles.append(tile("where-the-instructions-go", "One decision", fmt(per_dec), "instructions",
                          "Callgrind, two seed counts, setup included"))
        tiles.append(tile("where-the-instructions-go", "One decision, cycles", fmt(cycles), "cycles",
                          perf.get("skipped") or "hardware counter, two seed counts"))
        tiles.append(tile("how-it-is-measured", "Games and seeds", fmt(games), "games",
                          f"{fmt(seeds)} seeds, four cyclic seat orders"))
        tiles.append(tile("how-it-is-measured", "Games that end", fmt(ended, 1) + "%", "reached an end",
                          "capped games are counted, not hidden"))
    out.append(f'<div class="stats{" cols5" if len(tiles) == 5 else ""}">' + "".join(tiles) + "</div>")
    out.append("")

    out += ["## Where the instructions go", ""]
    if cg and cg.get("phases"):
        split = cg["phases"]
        chart_rows = [(name, {"instructions": value}) for name, value, _ in split["phases"]]
        note = f"one run of {fmt(measured(split['games'], 'phase.games', 'games'))} games"
        svg = charts.grouped_bars("Instruction phases of one four-seat Commander run", "instructions",
                                  chart_rows, ["instructions"], note=note)
        out.append("**The card-data load is one bill per process; the rest is what the games cost.**")
        out.append("")
        alt = "; ".join(f"{name} {fmt(measured(value, f'phase.{name}.ir'))}"
                        for name, value, _ in split["phases"])
        out.append(f"![Instruction phases of one four-seat Commander run: {alt}]({image_ref(doc['out'], doc['img'])})")
        out.append("")
        out.append("| Phase | Instructions | Share |")
        out.append("|---|---:|---:|")
        for name, value, pct in split["phases"]:
            out.append(f"| {name} | {fmt(measured(value, f'phase.{name}.ir'))} | "
                       f"{fmt(measured(pct, f'phase.{name}.pct', '%'), 1)}% |")
        out.append("")
        out.append("<details>")
        out.append(f"<summary>Full numbers: instruction phases, {len(split['phases'])} rows</summary>")
        out.append("")
        out.append(f"One run of {fmt(measured(split['games'], 'phase.games', 'games'))} games and "
                   f"{fmt(measured(split['decisions'], 'phase.decisions', 'decisions'))} decisions, from the rates "
                   f"the two Callgrind seed counts measure: {fmt(measured(split['per_decision'], 'phase.per_decision'))} "
                   f"instructions per decision of play, {fmt(measured(split['per_game'], 'phase.per_game'))} per game "
                   f"of setup (link and seat), and {fmt(measured(split['load'], 'phase.load'))} once per process "
                   f"before the first game. The load is the card data: the front end, the compiler and the allocator "
                   f"that read and lower the release.")
        out.append("")
        out.append("</details>")
        doc.setdefault("images", {})[doc["img"]] = svg
    else:
        out.append("Not measured: this host could not take the Callgrind pair (no Callgrind output). Nothing here is a stale number.")
    out.append("")

    out += ["## The symbols behind a decision", ""]
    if cg and cg.get("top_self"):
        out.append("**Self Ir is a symbol's own instructions; inclusive Ir adds its callees.** Both are per "
                   "decision, from the difference of the two Callgrind runs, so the card-data load cancels.")
        out.append("")
        for title, rows, prefix in (
                ("top 15 symbols by self Ir per decision", cg["top_self"], "self"),
                ("top 15 symbols by inclusive Ir per decision", cg["top_inclusive"], "incl")):
            out.append("<details>")
            out.append(f"<summary>Full numbers: {title}, {len(rows)} rows</summary>")
            out.append("")
            out += symbol_table(rows, prefix)
            out.append("")
            out.append("</details>")
            out.append("")
    else:
        out.append("Not measured: no Callgrind symbols for this host.")
        out.append("")

    out += ["## How it is measured", ""]
    if native:
        out.append(f"Two native runs over the table, at seeds "
                   f"{fmt(measured(native['low']['seeds'][0], 'native.low.lo', 'seeds'))} to "
                   f"{fmt(measured(native['low']['seeds'][1], 'native.low.hi', 'seeds'))} and at "
                   f"{fmt(measured(native['high']['seeds'][1], 'native.high.hi', 'seeds'))}: their difference "
                   f"cancels process start and the card-data load, leaving decisions per second in play.")
        out.append("")
    if cg:
        out.append(f"Two Callgrind runs (`--cache-sim=no`) over the same table, at the seeds "
                   f"{fmt(measured(cg['seeds'][0], 'cg.lo', 'seeds'))} and "
                   f"{fmt(measured(cg['seeds'][1], 'cg.hi', 'seeds'))}: `callgrind_annotate --inclusive=no` "
                   f"and `--inclusive=yes` give the symbols, and the difference of the totals gives "
                   f"instructions per decision and per game of setup; the phases are those rates at the "
                   f"headline run's size, with the load measured once. Callgrind runs the `--profile "
                   f"profiling` build: the release profile plus line tables, the same machine code, so "
                   f"inlined frames resolve to the file that owns them; the native runs use `--release`.")
        out.append("")
    out.append(f"`perf stat` on the same two seed counts when the PMU is readable. "
               f"{perf.get('skipped') or 'The PMU was readable.'}")
    out.append("")
    out.append(f"Machine class: {machine}. Build: {build}. Commit: `{commit_}`. The exact command is the "
               f"one at the top of this page; it re-makes every number here.")
    out.append("")
    out.append("Provenance: generated by `tools/bench/cmdr_profile.py`. Numbers are derived pins: only the "
               "pins workflow writes this page, and the same run records each number in "
               "[`bench-manifest.json`](../hld/spec/bench-manifest.json).")
    return "\n".join(out).rstrip("\n") + "\n"


def main(argv=None):
    ap = argparse.ArgumentParser(description="Commander game profiles for docs/bench")
    ap.add_argument("--lists", default=LISTS, help="the committed id list directory")
    ap.add_argument("--seeds", default="1-64", help="the headline seed range LO-HI (default 1-64)")
    ap.add_argument("--low-seeds", type=int, default=4, help="the low run's seed count (default 4)")
    ap.add_argument("--callgrind-seeds", default="4,12", help="the two Callgrind seed counts (default 4,12)")
    ap.add_argument("--bin", default=None, help="a release binary beside `pair` (locates it)")
    ap.add_argument("--pair-bin", default=None, help="the release pair binary (default: beside --bin)")
    ap.add_argument("--cg-bin", default=None,
                    help="the profiling pair binary for Callgrind (default: target/profiling/pair)")
    ap.add_argument("--out", default=os.path.join(ROOT, "docs", "bench", "commander-games.md"))
    ap.add_argument("--img", default=os.path.join(ROOT, "docs", "bench", "img", "commander-games.svg"))
    ap.add_argument("--timeout", type=int, default=240, help="seconds one Callgrind run may take")
    ap.add_argument("--pair-timeout", type=int, default=120, help="seconds one pair run may take")
    ap.add_argument("--perf-timeout", type=int, default=120, help="seconds one perf run may take")
    ap.add_argument("--quiet-wait", type=int, default=120, help="seconds perf waits for a quiet machine")
    ap.add_argument("--dry-run", action="store_true", help="print the commands, run nothing")
    ap.add_argument("--no-manifest", action="store_true",
                    help="write the page only, not its bench-manifest rows (a local check)")
    a = ap.parse_args(argv)
    a.lists = os.path.abspath(a.lists)
    a.bin = os.path.abspath(a.bin) if a.bin else GX_BENCH
    a.pair_bin = os.path.abspath(a.pair_bin) if a.pair_bin else None
    a.cg_bin = os.path.abspath(a.cg_bin) if a.cg_bin else None
    a.out = os.path.abspath(a.out)
    a.img = os.path.abspath(a.img)

    if a.dry_run:
        for cmd, what in plan(a):
            print(f"# {what}")
            print(quoted(cmd))
        return 0

    doc = collect(a)
    doc["out"] = a.out
    doc["img"] = a.img
    manifest.begin()
    text = render(doc)
    os.makedirs(os.path.dirname(a.out), exist_ok=True)
    with open(a.out, "w", encoding="utf-8") as f:
        f.write(text)
    for path, svg in (doc.get("images") or {}).items():
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w", encoding="utf-8") as f:
            f.write(svg + "\n")
    meta = {"commit": doc["commit"], "build": doc["build"], "command": doc["command"],
            "env": {"cpu": doc["machine"], "counter": R.first_line(["valgrind", "--version"])},
            "whole_page": True, "date": None}
    if a.no_manifest:
        print(f"cmdr_profile: wrote {os.path.relpath(a.out, ROOT)} (manifest skipped)")
        return 0
    entries = {manifest.rel(a.out): manifest.entry(a.out, TOOL, text, meta)}
    manifest.update(entries)
    print(f"cmdr_profile: wrote {os.path.relpath(a.out, ROOT)} and its manifest rows")
    return 0


if __name__ == "__main__":
    sys.exit(main())
