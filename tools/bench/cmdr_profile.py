#!/usr/bin/env python3
"""Commander game profiles: docs/bench/commander-games.md.

One four-seat Commander table of the committed M1 id lists
(`crates/gx-bench/tests/m1/{001,002,004,005}.ids.tsv`), played with the release
build and stand-in cards, measured in three ways:

  1. Two native play runs, at a small and the full seed range, difference their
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
native runs use the release `play` example; the Callgrind runs use the same
code as `--profile profiling` (the release profile plus line tables), so
inlined frames resolve to the crate that owns them. Its numbers are
derived pins: only the pins bot writes the page
(`.github/workflows/pins.yml`). Every number is recorded in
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

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import charts  # noqa: E402
import gameprof as G  # noqa: E402
import manifest  # noqa: E402
import run as R  # noqa: E402

ROOT = R.ROOT
LISTS = os.path.join(ROOT, "crates", "gx-bench", "tests", "m1")
DECKS = ("001", "002", "004", "005")
GX_BENCH = os.path.join(ROOT, "target", "release", "gx-bench")
PLAY = os.path.join(ROOT, "target", "release", "play")
CG_PLAY = os.path.join(ROOT, "target", "profiling", "play")
TOOL = "tools/bench/cmdr_profile.py"
PERF_EVENTS = "task-clock,cycles:u,instructions:u"
CAP = 20000
PHASES = ("card-data load", "per-game setup", "per-decision play")
# What a run pays per game, not per decision: linking and seating a table. Every
# other instruction scales with the decisions (play) or is paid once (the load).
SETUP_FILES = ("crates/gx-bench/examples/play/game.rs", "crates/gx-bench/examples/play/decks.rs",
               "crates/gx-bench/examples/play/runner.rs", "crates/gx-bench/src/real_cmdr/",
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


def run_text(name, first, last, out):
    """A play run file: the committed id lists, stood in, four cyclic orders."""
    decks = ", ".join(f'"{d}"' for d in DECKS)
    return "\n".join([
        f"# {name}: the Commander profile's seeds, ids only, stood in.",
        "[run]",
        f'name = "{name}"',
        f"decks = [{decks}]",
        'lists = "ids"',
        "standins = true",
        'orders = "cyclic"',
        f"seeds = [{first}, {last}]",
        f"cap = {CAP}",
        f'out = "{out}"',
        "",
        "[[seat]]",
        'policy = "commander"',
        "",
        "[expect]",
        "loops = 0",
        "panics = 0",
        "errors = 0",
        "",
    ])


def play_command(play_bin, run_file):
    return [play_bin, run_file, "--workers", "1"]


def callgrind_command(play_bin, run_file, out_file, lists):
    return ["env", "-i", "PATH=/usr/bin:/bin", f"GX_DECKS_DIR={lists}", "valgrind",
            "--tool=callgrind", "--cache-sim=no", "--vgdb=no",
            f"--callgrind-out-file={out_file}", play_bin, run_file, "--workers", "1"]


def annotate_command(out_file, inclusive):
    cmd = ["callgrind_annotate", "--auto=no", "--threshold=100", "--show-percs=no"]
    if inclusive:
        cmd.append("--inclusive=yes")
    cmd.append(out_file)
    return cmd


def perf_command(play_bin, run_file, slot):
    return ["perf", "stat", "-x,", "-e", PERF_EVENTS, "--", *G._taskset_prefix(slot["core"]),
            play_bin, run_file, "--workers", "1"]


def default_play(bin_path):
    if bin_path:
        return os.path.join(os.path.dirname(os.path.abspath(bin_path)), "play")
    return PLAY


def run_files(a, scratch):
    first, last = seed_range(a.seeds)
    lo_last = min(last, first + a.low_seeds - 1)
    cg_lo, cg_hi = count_pair(a.callgrind_seeds)
    out = []
    for tag, hi in (("low", lo_last), ("all", last)):
        out.append((f"play, seeds {first}-{hi}", os.path.join(scratch, f"play-{first}-{hi}.toml"),
                    os.path.join(scratch, f"play-{first}-{hi}.jsonl")))
    for tag, n in (("low", cg_lo), ("high", cg_hi)):
        out.append((f"Callgrind, seeds {first}-{first + n - 1}",
                    os.path.join(scratch, f"cg-{first}-{first + n - 1}.toml"),
                    os.path.join(scratch, f"cg-{first}-{first + n - 1}.jsonl")))
    for n in (cg_lo, cg_hi):
        out.append((f"perf stat, seeds {first}-{first + n - 1}",
                    os.path.join(scratch, f"perf-{first}-{first + n - 1}.toml"),
                    os.path.join(scratch, f"perf-{first}-{first + n - 1}.jsonl")))
    return first, lo_last, last, cg_lo, cg_hi, out


def scratch_dir():
    """The scratch directory under the workspace (never /tmp); made by the run, not by a dry run."""
    base = os.environ.get(R.SCRATCH_ENV) or os.path.join(ROOT, "target", "bench-scratch")
    return os.path.abspath(os.path.join(base, "cmdr-profile"))


def plan(a):
    """Every command the run executes, in order (dry-run prints this)."""
    scratch = scratch_dir()
    first, lo_last, last, cg_lo, cg_hi, files = run_files(a, scratch)
    play_bin = a.play_bin or default_play(a.bin)
    cg_bin = a.cg_bin or CG_PLAY
    out = [(["python3", "-I", TOOL, *sys.argv[1:]], "the page and its manifest rows")]
    out.append((play_command(play_bin, files[0][1]), files[0][0]))
    out.append((play_command(play_bin, files[1][1]), files[1][0]))
    for i, n in ((2, cg_lo), (3, cg_hi)):
        cg = files[i][1].replace(".toml", ".out")
        out.append((callgrind_command(cg_bin, files[i][1], cg, a.lists), files[i][0]))
        out.append((annotate_command(cg, False), "self Ir"))
        out.append((annotate_command(cg, True), "inclusive Ir"))
    if pmu_readable() and shutil.which("perf"):
        slot = {"core": (os.cpu_count() or 1) - 1}
        for i, n in ((4, cg_lo), (5, cg_hi)):
            out.append((perf_command(play_bin, files[i][1], slot), files[i][0]))
    else:
        out.append((["#", "perf stat skipped: the PMU is not readable"], "no cycles tile"))
    return out


# ---------------------------------------------------------------- measuring


def run(cmd, timeout, env=None):
    p = subprocess.run(cmd, capture_output=True, text=True, cwd=ROOT, timeout=timeout, env=env)
    if p.returncode != 0:
        tail = ((p.stdout or "") + (p.stderr or "")).strip().splitlines()[-6:]
        raise RuntimeError(f"{cmd[0]} failed ({p.returncode}): " + " / ".join(tail))
    return p


def read_play(out_path, text, seeds):
    """One play run: its games, decisions, outcomes and wall time."""
    rows = []
    if os.path.exists(out_path):
        with open(out_path, encoding="utf-8") as f:
            for line in f:
                line = line.strip()
                if line:
                    rows.append(json.loads(line))
    summary = None
    for line in reversed((text or "").splitlines()):
        line = line.strip()
        if line.startswith("{") and line.endswith("}"):
            summary = json.loads(line)
            break
    if summary is None or not rows:
        return None
    return {
        "seeds": seeds,
        "games": len(rows),
        "decisions": sum(r.get("decisions", 0) for r in rows),
        "ended": summary.get("ended", 0),
        "deccap": summary.get("deccap", 0),
        "turncap": summary.get("turncap", 0),
        "panics": summary.get("panics", 0),
        "errors": summary.get("errors", 0),
        "wall_ms": summary.get("wall_ms", 0),
        "commit": summary.get("commit", ""),
        "standins": summary.get("standins"),
    }


def env_for(lists):
    e = dict(os.environ)
    e["GX_DECKS_DIR"] = lists
    return e


def measure_play(play_bin, scratch, first, last, a):
    rf = os.path.join(scratch, f"play-{first}-{last}.toml")
    out = os.path.join(scratch, f"play-{first}-{last}.jsonl")
    with open(rf, "w", encoding="utf-8") as f:
        f.write(run_text(f"cmdr-profile-{first}-{last}", first, last, out))
    p = run(play_command(play_bin, rf), a.play_timeout, env=env_for(a.lists))
    got = read_play(out, p.stdout, (first, last))
    if got is None:
        raise RuntimeError(f"play seeds {first}-{last} wrote no rows")
    return got


def measure_callgrind(cg_bin, scratch, first, last, tag, a):
    rf = os.path.join(scratch, f"cg-{first}-{last}.toml")
    out = os.path.join(scratch, f"cg-{first}-{last}.out")
    rows = os.path.join(scratch, f"cg-{first}-{last}.jsonl")
    with open(rf, "w", encoding="utf-8") as f:
        f.write(run_text(f"cmdr-profile-cg-{tag}", first, last, rows))
    p = run(callgrind_command(cg_bin, rf, out, a.lists), a.timeout, env={"PATH": "/usr/bin:/bin"})
    summary = G.read_callgrind_summary(out)
    if not summary or "Ir" not in summary:
        return None
    cg = {
        "total": summary["Ir"],
        "self": G.annotate_file(out, inclusive=False),
        "incl": G.annotate_file(out, inclusive=True),
        "files": annotate_by_file(out),
    }
    return cg, read_play(rows, p.stdout, (first, last))


def measure_perf(play_bin, scratch, first, last, slot, a):
    rf = os.path.join(scratch, f"perf-{first}-{last}.toml")
    rows = os.path.join(scratch, f"perf-{first}-{last}.jsonl")
    with open(rf, "w", encoding="utf-8") as f:
        f.write(run_text(f"cmdr-profile-perf-{first}-{last}", first, last, rows))
    p = run(perf_command(play_bin, rf, slot), a.perf_timeout, env=env_for(a.lists))
    return G.parse_perf_stat(p.stderr)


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


def play_rates(low, high):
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
    play_bin = a.play_bin or default_play(a.bin)
    cg_bin = a.cg_bin or CG_PLAY
    if not os.path.exists(play_bin):
        raise SystemExit(f"cmdr_profile: {play_bin} is missing; build it with "
                         f"`cargo build --release -p gx-bench --bin play`")
    if not os.path.exists(cg_bin):
        raise SystemExit(f"cmdr_profile: {cg_bin} is missing; build it with "
                         f"`cargo build --profile profiling -p gx-bench --bin play`")
    scratch = scratch_dir()
    os.makedirs(scratch, exist_ok=True)
    first, lo_last, last, cg_lo_n, cg_hi_n, _ = run_files(a, scratch)
    doc = {"commit": commit(), "build": R.build_profile(), "machine": R.cpu_model(),
           "command": "python3 -I " + quoted([TOOL, *sys.argv[1:]]),
           "seeds": last - first + 1, "play": None, "callgrind": None, "perf": None}

    low = measure_play(play_bin, scratch, first, lo_last, a)
    high = measure_play(play_bin, scratch, first, last, a)
    doc["play"] = {"low": low, "high": high}
    rate = play_rates(low, high)
    if rate is not None:
        doc["play"]["decisions_per_s"] = rate

    cg_lo = measure_callgrind(cg_bin, scratch, first, first + cg_lo_n - 1, "low", a)
    cg_hi = measure_callgrind(cg_bin, scratch, first, first + cg_hi_n - 1, "high", a)
    if cg_lo and cg_hi and cg_lo[1] and cg_hi[1]:
        (lo_cg, p_lo), (hi_cg, p_hi) = cg_lo, cg_hi
        got = callgrind_numbers(lo_cg, hi_cg, p_lo, p_hi, high)
        if got:
            got["seeds"] = (first + cg_lo_n - 1, first + cg_hi_n - 1)
            doc["callgrind"] = got

    if pmu_readable() and shutil.which("perf"):
        try:
            with G.quiet_slot(max_wait=a.quiet_wait) as slot:
                e_lo = measure_perf(play_bin, scratch, first, first + cg_lo_n - 1, slot, a)
                e_hi = measure_perf(play_bin, scratch, first, first + cg_hi_n - 1, slot, a)
            if cg_lo and cg_hi and cg_lo[1] and cg_hi[1]:
                dd_cg = cg_hi[1]["decisions"] - cg_lo[1]["decisions"]
                got = perf_rates(e_lo, e_hi, dd_cg)
                doc["perf"] = got or {"skipped": "hardware counter skipped: no counter delta"}
                if got and got.get("decisions_per_s"):
                    doc["play"]["decisions_per_s"] = got["decisions_per_s"]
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


def standins_sentence(play):
    """The play run's stand-in stamp as the page states it: the picker version, the stand-ins per
    deck, which commanders were stood in and the digest of the Oracle id pairs."""
    st = ((play or {}).get("high") or {}).get("standins")
    if not st:
        return "Stand-ins: not recorded by this build."
    per = ", ".join(str(n) for n in st.get("per_deck", []))
    cmd = sum(1 for c in st.get("commander", []) if c)
    return (f"Stand-ins (picker `{st.get('picker')}`): `{per}` per deck, `{cmd}` commanders, "
            f"digest `{st.get('digest')}`.")


def render(doc):
    """The page as text; every measured number traces to the manifest."""
    commit_ = doc.get("commit") or "unknown"
    play = doc.get("play")
    cg = doc.get("callgrind")
    perf = doc.get("perf") or {}
    machine = doc.get("machine") or "machine class not recorded"
    build = doc.get("build") or "release profile"
    command = doc.get("command") or "python3 -I " + TOOL
    tiles, out = [], ["# Commander game profiles", "",
                      f"One four-seat Commander table of the committed M1 id lists, stood in with cards every "
                      f"engine supports, played to its end or its cap. Numbers from: gaussian commit "
                      f"`{commit_}`, {build}, one worker on {machine}. The command: `{command}`. "
                      f"{standins_sentence(play)}", ""]

    if play:
        high = play["high"]
        dps = measured(play.get("decisions_per_s"), "play.decisions_per_s", "decisions/s")
        per_dec = measured((cg or {}).get("ir_per_decision"), "callgrind.ir_per_decision")
        cycles = measured((perf or {}).get("cycles_per_decision"), "perf.cycles_per_decision", "cycles")
        games = measured(high["games"], "play.games", "games")
        seeds = measured(doc.get("seeds"), "play.seeds", "seeds")
        ended = measured(100.0 * high["ended"] / high["games"], "play.ended_share", "%")
        tiles.append(tile("where-the-instructions-go", "Decisions a second", fmt(dps),
                          "decisions/s in play", "one worker, release profile, load cancelled"))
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
        out.append("Not measured: this host could not take the Callgrind pair (no `play_j` symbol or no "
                   "Callgrind output). Nothing here is a stale number.")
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
    if play:
        out.append(f"Two native runs over the table, at seeds "
                   f"{fmt(measured(play['low']['seeds'][0], 'play.low.lo', 'seeds'))} to "
                   f"{fmt(measured(play['low']['seeds'][1], 'play.low.hi', 'seeds'))} and at "
                   f"{fmt(measured(play['high']['seeds'][1], 'play.high.hi', 'seeds'))}: their difference "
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
    ap.add_argument("--bin", default=None, help="the release gx-bench binary (locates the play binary)")
    ap.add_argument("--play-bin", default=None, help="the release play binary (default: beside --bin)")
    ap.add_argument("--cg-bin", default=None,
                    help="the profiling play binary for Callgrind (default: target/profiling/play)")
    ap.add_argument("--out", default=os.path.join(ROOT, "docs", "bench", "commander-games.md"))
    ap.add_argument("--img", default=os.path.join(ROOT, "docs", "bench", "img", "commander-games.svg"))
    ap.add_argument("--timeout", type=int, default=240, help="seconds one Callgrind run may take")
    ap.add_argument("--play-timeout", type=int, default=120, help="seconds one play run may take")
    ap.add_argument("--perf-timeout", type=int, default=120, help="seconds one perf run may take")
    ap.add_argument("--quiet-wait", type=int, default=120, help="seconds perf waits for a quiet machine")
    ap.add_argument("--dry-run", action="store_true", help="print the commands, run nothing")
    ap.add_argument("--no-manifest", action="store_true",
                    help="write the page only, not its bench-manifest rows (a local check)")
    a = ap.parse_args(argv)
    a.lists = os.path.abspath(a.lists)
    a.bin = os.path.abspath(a.bin) if a.bin else GX_BENCH
    a.play_bin = os.path.abspath(a.play_bin) if a.play_bin else None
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
