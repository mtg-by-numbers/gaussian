#!/usr/bin/env python3
"""The Commander performance pass (docs/agents/skills/commander-perf-pass/SKILL.md): profile the table
set and compare two builds game by game. It builds nothing and writes only under the scratch directory.

  python3 -I tools/bench/cmdr_pass.py profile [--bin BIN] [--rows cmdr_mix,...] [--top 10] [--of PATTERN]
      [--json OUT]
      Ranks functions by their mean share of a decision over the tables, with the share in each
      table, calls and instructions per decision. Each table's line also gives the view pulls a decision
      and the idle ones (those that found nothing to do), from the calls of gx_view::derive::pull less
      those of derive::refresh_closure; a profile without either function is an error, never a 0. --of PATTERN lists only functions that match.
  python3 -I tools/bench/cmdr_pass.py compare --old BIN --new BIN [--rows cmdr_mix,...]
      One line per table: instructions per decision in both builds, the change, and how many games
      are the same game. Exits 1 when a game differs: then the change altered play, and the counts of
      that table do not compare.
  python3 -I tools/bench/cmdr_pass.py check --bin BIN [--old BIN] --lists DIR [--seeds 1,2,3]
      Plays every table of DIR (each *.ids.tsv at all four seats) and the mix of our four precons, and
      compares the incremental `chars` with a rebuild from zero at every decision. --old also compares
      the games with another build. Exits 1 on any difference. No valgrind.

Counts are Callgrind's, taken as tools/bench/run.py takes them: one unit less the bare setup. BIN is a
`cargo build --profile profiling -p gx-bench --bin gx-bench` binary (release code plus line tables).
Each Callgrind run is one core and under 1 GB; GX_BENCH_WORKERS caps how many run at once (here at most 4).
"""

import argparse
import collections
import contextlib
import glob
import json
import os
import re
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import run as R  # noqa: E402

BIN = os.path.join(R.ROOT, "target", "profiling", "gx-bench")
PREFIX = "cmdr_"
PULL, REFRESH = "gx_view::derive::pull", "gx_view::derive::refresh_closure"
GENERIC = re.compile(r"::<gx_(?:state|core)::.*$")


def short(name):
    """A function's name without its recursion level and its engine type parameters."""
    return GENERIC.sub("", re.sub(r"'\d+$", "", name))


def parse(lines):
    """(self, calls, inclusive) instructions and counts by function of one Callgrind file. Inclusive is
    what its callers paid for it, so a function nothing calls has none."""
    own, calls, incl = (collections.Counter() for _ in range(3))
    names, fn, callee, after_call = {}, None, None, False

    def named(text):
        m = re.match(r"\((\d+)\)(?: (.*))?$", text)
        if not m:
            return short(text)
        if m.group(2):
            names[m.group(1)] = short(m.group(2))
        return names.get(m.group(1), m.group(1))

    for line in lines:
        line = line.rstrip("\n")
        if line.startswith("fn="):
            fn = named(line[3:])
        elif line.startswith("cfn="):
            callee = named(line[4:])
        elif line.startswith("calls="):
            calls[callee] += int(line[6:].split()[0])
            after_call = True
        elif line and (line[0].isdigit() or line[0] in "+-*"):
            part = line.split()
            if len(part) < 2:
                continue
            if after_call:
                after_call = False
                if callee != fn:
                    incl[callee] += int(part[1])
            else:
                own[fn] += int(part[1])
    return own, calls, incl


def less(a, b):
    """a - b by key, zero and negative counts left out."""
    return {k: v - b.get(k, 0) for k, v in a.items() if v > b.get(k, 0)}


def pulls(calls, decisions):
    """Pulls a decision and the idle ones: each pull that refreshes goes through `refresh_closure` once, and
    one answered by the inlined mask test is no call, so it is in neither count."""
    pull, refresh = calls.get(PULL, 0), calls.get(REFRESH, 0)
    return {"pulls": pull / decisions, "idle": max(0, pull - refresh) / decisions}


def _front_leftover(own, limit=5):
    """(total, formatted top) of `gx_front::` instructions left over in `own`."""
    front = sorted(((v, k) for k, v in own.items() if "gx_front::" in k), key=lambda x: (-x[0], x[1]))
    return sum(v for v, _ in front), ", ".join(f"{k} ({v:,})" for v, k in front[:limit])


def table(count, row):
    """One table on one binary: its decisions, games, instructions and functions, per unit."""
    R.CACHE_SIM = False
    with tempfile.TemporaryDirectory(prefix="pass", dir=R.scratch()) as tmp:
        got = []
        for n in (0, 1):
            keep = os.path.join(tmp, f"{n}.out")
            ir, err, out = count(row, 4, n, keep)
            if ir is None:
                return {"row": row, "error": " ".join(err)}
            with open(keep, encoding="utf-8", errors="replace") as f:
                got.append((ir["ir"], parse(f), out))
    work = R.parse_work(got[1][2])
    if not work:
        return {"row": row, "error": "no decisions: is the card release linked (tools/cards/fetch.sh)?"}
    if got[1][0] <= got[0][0]:
        setup, top = _front_leftover(less(got[0][1][0], got[1][1][0]))
        detail = f" (bare setup had {setup:,} extra gx_front Ir; top: {top})" if top else ""
        return {"row": row, "error": f"the measured run cost no more than the bare setup: their setups differ{detail}"}
    for name in (PULL, REFRESH):
        if not got[1][1][1].get(name):
            return {"row": row, "error": f"{name} is not in the profile: the pull count cannot be taken "
                                         "(was the function renamed?)"}
    own, calls, incl = (less(b, a) for a, b in zip(got[0][1], got[1][1]))
    setup, top = _front_leftover(own)
    if setup > 0.01 * (got[1][0] - got[0][0]):
        return {"row": row, "error": f"the front end's work did not cancel: the two setups differ "
                                     f"({setup:,} / {got[1][0] - got[0][0]:,} Ir; top: {top})"}
    return {"row": row, "decisions": work, "ir": got[1][0] - got[0][0], "plays": R.parse_plays(got[1][2]),
            "own": own, "calls": calls, "incl": incl, **pulls(calls, work)}


RELEASE_ASSETS = ("SHA256SUMS", "manifest.json", "faces.jsonl.gz", "oracle-source.jsonl.gz")
CACHE_PREFIXES = ("lowered-", "verdicts-", "source-")
CACHE_EXTS = (".jsonl", ".idx", ".tsv")


def _release_dir():
    d = os.environ.get("GX_ORACLE_DIR") or os.path.join(R.ROOT, ".cards", "oracle-grammar")
    real = os.path.realpath(d)
    return real if os.path.isfile(os.path.join(real, "manifest.json")) else None


@contextlib.contextmanager
def _isolated_cards(src=None):
    """A private release directory under scratch so concurrent cache eviction in the shared card release
    cannot unlink `lowered-*`/`verdicts-*`/`source-*` between the bare setup and the measured run."""
    src = os.path.realpath(src) if src else _release_dir()
    if not src or not os.path.isfile(os.path.join(src, "manifest.json")):
        yield None
        return
    with tempfile.TemporaryDirectory(prefix="cards", dir=R.scratch()) as priv:
        for name in os.listdir(src):
            path = os.path.join(src, name)
            if not os.path.isfile(path):
                continue
            dst = os.path.join(priv, name)
            if name in RELEASE_ASSETS or (name.startswith("schema-") and name.endswith(".json")):
                os.symlink(path, dst)
            elif name.startswith(CACHE_PREFIXES) and name.endswith(CACHE_EXTS):
                try:
                    os.link(path, dst)
                except OSError:
                    pass
        yield priv


def tables(binary, rows):
    if not os.path.exists(binary):
        sys.exit(f"cmdr_pass: no binary at {binary}: cargo build --profile profiling -p gx-bench --bin gx-bench")
    R.PINNED["path"] = os.path.abspath(binary)
    with _isolated_cards() as priv:
        prev_env = dict(R.MEASURE_ENV)
        try:
            if priv:
                R.MEASURE_ENV["GX_ORACLE_DIR"] = priv
            # Populate any missing caches inside the private release directory in one plain run so both
            # Callgrind runs (`n=0` and `n=1`) read the exact same warmed caches with no concurrent eviction.
            warm = subprocess.run([R.binary(), rows[0], "0", "4"], capture_output=True, text=True, env=R.MEASURE_ENV)
            if warm.returncode:
                sys.exit(f"cmdr_pass: {rows[0]}: {warm.stderr.strip()[-300:]}")
            with ThreadPoolExecutor(max_workers=min(4, R.workers(len(rows)))) as ex:
                got = list(ex.map(lambda r: table(R.callgrind, r), rows))
        finally:
            R.MEASURE_ENV.clear()
            R.MEASURE_ENV.update(prev_env)
    for t in got:
        if "error" in t:
            sys.exit(f"cmdr_pass: {t['row']}: {t['error']}")
    return got


def rank(got, top, pattern=None):
    """The rows of the profile report: (mean share, name, share, calls and instructions per decision by table)."""
    want = re.compile(pattern) if pattern else None
    names = {k for t in got for k in t["own"]}
    out = []
    for k in names:
        if want and not want.search(k):
            continue
        cells = [(t["own"].get(k, 0) / t["ir"], t["calls"].get(k, 0) / t["decisions"],
                  t["own"].get(k, 0) / t["decisions"], t["incl"].get(k, 0) / t["ir"]) for t in got]
        out.append((sum(c[0] for c in cells) / len(cells), k, cells))
    return sorted(out, key=lambda x: (-x[0], x[1]))[:top]


def report(got, top, pattern=None):
    lines = ["table\tinstructions per decision\tdecisions per game\tview pulls a decision (idle: found nothing to do)"]
    for t in got:
        lines.append(f"{t['row']}\t{t['ir'] / t['decisions']:,.0f}\t{t['decisions'] / max(1, len(t['plays'])):,.0f}"
                     f"\tpulls {t['pulls']:.1f} (idle {t['idle']:.1f})")
    lines += ["", "rank\tmean share\tfunction, then per table: own share (with callees), calls and instructions a decision"]
    for i, (mean, name, cells) in enumerate(rank(got, top, pattern), 1):
        lines.append(f"{i}\t{100 * mean:.1f}%\t{name}")
        for t, (share, calls, ir, incl) in zip(got, cells):
            if share >= 0.002 or pattern:
                lines.append(f"\t\t  {t['row']}: {100 * share:.1f}% ({100 * incl:.1f}%), {calls:.2f} calls, {ir:,.0f}")
    return "\n".join(lines)


def compare(old, new):
    """(text, same): one line per table, and whether every game is the same game in both builds."""
    lines, same = [], True
    for a, b in zip(old, new):
        seeds = sorted(set(a["plays"]) | set(b["plays"]), key=int)
        hit = sum(a["plays"].get(s) == b["plays"].get(s) for s in seeds)
        x, y = a["ir"] / a["decisions"], b["ir"] / b["decisions"]
        note = "" if hit == len(seeds) else "  PLAY CHANGED: the counts do not compare"
        same &= hit == len(seeds)
        lines.append(f"{a['row']}: {x:,.0f} -> {y:,.0f} ({100 * (y / x - 1):+.2f}%), same games {hit}/{len(seeds)}{note}")
    return "\n".join(lines), same


MIX = [os.path.join(R.ROOT, "crates", "gx-bench", "tests", "m1", f"{k}.ids.tsv") for k in ("001", "002", "004", "005")]


def verdict(name, new, old=None):
    """(line, ok) of one checked table: `new` and `old` are (exit code, stdout, stderr) of `--cmdr-table`."""
    code, out, err = new
    plays = R.parse_plays(out)
    views = re.search(r"^views: (\d+) decisions, chars equal", out, re.M)
    if code or not views:
        return f"{name}: FAILED {(err or out).strip()[-300:]}", False
    line = f"{name}: {len(plays)} games, {int(views.group(1)):,} decisions, every slot equals a rebuild"
    stood = re.search(r"^stand-ins: (\d+) (\d+) (\d+) (\d+)$", out, re.M)
    if stood:
        line += f" (played with stand-ins: {', '.join(stood.groups())} a seat)"
    if old is None:
        return line, True
    was = R.parse_plays(old[1])
    hit = sum(was.get(s) == plays[s] for s in plays)
    same = not old[0] and hit == len(plays) == len(was)
    return f"{line}; same games {hit}/{len(plays)}{'' if same else '  PLAY CHANGED'}", same


def check(args):
    """Runs `check` over a directory of lists and the mix; the exit code."""
    if not os.path.isdir(args.lists):
        sys.exit(f"cmdr_pass: no directory {args.lists}. The deck lists are not in the repository: "
                 "ask the orchestrator for their path and pass it with --lists.")
    lists = sorted(glob.glob(os.path.join(args.lists, "*.ids.tsv")))
    if not lists:
        sys.exit(f"cmdr_pass: {args.lists} holds no *.ids.tsv list")
    todo = [("mix", MIX)] + [(os.path.basename(p)[: -len(".ids.tsv")], [p]) for p in lists]

    def play(binary, n, files):
        extra = ["--standins"] if args.standins else []
        p = subprocess.run([binary, "--cmdr-table", n, args.seeds, *files, *extra], capture_output=True, text=True)
        return p.returncode, p.stdout, p.stderr

    def one(t):
        new = play(args.bin, "check", t[1])
        return verdict(t[0], new, play(args.old, "0", t[1]) if args.old else None)

    start, bad = time.monotonic(), 0
    with ThreadPoolExecutor(max_workers=min(6, R.workers(len(todo)))) as ex:
        for line, ok in ex.map(one, todo):
            bad += not ok
            print(line, flush=True)
    print(f"{len(todo)} tables, {bad} with a difference, {time.monotonic() - start:.0f} s")
    return 1 if bad else 0


def rows_of(args):
    if args.rows:
        return args.rows.split(",")
    return [n for n, s in R.ROWS if n.startswith(PREFIX) and s == 4]


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    p = sub.add_parser("profile")
    p.add_argument("--bin", default=BIN)
    p.add_argument("--top", type=int, default=10)
    p.add_argument("--of")
    p.add_argument("--json")
    c = sub.add_parser("compare")
    c.add_argument("--old", required=True)
    c.add_argument("--new", required=True)
    for x in (p, c):
        x.add_argument("--rows")
    k = sub.add_parser("check")
    k.add_argument("--bin", default=BIN)
    k.add_argument("--old")
    k.add_argument("--lists", required=True)
    k.add_argument("--seeds", default="1,2,3")
    k.add_argument("--standins", action="store_true",
                   help="play a list with a stand-in for each card that does not compile, as training does")
    args = ap.parse_args(argv)
    if args.cmd == "check":
        return check(args)
    rows = rows_of(args)
    if args.cmd == "profile":
        got = tables(args.bin, rows)
        if args.json:
            with open(args.json, "w", encoding="utf-8") as f:
                json.dump(got, f)
        print(report(got, args.top, args.of))
        return 0
    text, same = compare(tables(args.old, rows), tables(args.new, rows))
    print(text)
    return 0 if same else 1


if __name__ == "__main__":
    sys.exit(main())
