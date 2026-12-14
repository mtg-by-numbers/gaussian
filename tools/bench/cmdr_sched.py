#!/usr/bin/env python3
"""The scheduled Commander run (docs/agents/skills/commander-perf-pass/SKILL.md): over a directory of lists,
the rebuild check at every decision and the cost of each list, kept as one data file per commit. Report-only:
it prints what changed and exits 1 only when a rebuild differs from the incremental state. It builds nothing.

  python3 -I tools/bench/cmdr_sched.py --lists DIR --bin BIN --out DATA_DIR [--commit SHA] [--against FILE]
      [--seeds 1,2,3] [--only 001,002] [--standins]

--standins plays a list that has a card which does not compile with a stand-in for it (its line says so);
without it that list fails to link.
DIR holds `*.ids.tsv` lists (they are not in the repository: the path is an argument, never a file in it).
With no DIR, no lists, or no card release the run says so and exits 2: never a silent pass.
BIN is a release `gx-bench`. A list's cost is the user instructions of one run of its table at four seats,
from `perf stat`, per decision; the count includes the table's setup, so compare a list only with itself.
DATA_DIR gets `<commit>.json` (games' play hashes, decisions, instructions, check verdicts per list), and
`reported.txt` (one cause per line, so a difference is named once). The earlier run is the newest other file
in DATA_DIR, or --against. Cost is compared only over lists whose games are the same games; a list whose
play changed is named with both commits, and that range is the merges that changed it.
"""

import argparse
import glob
import hashlib
import json
import os
import re
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import cmdr_pass as P  # noqa: E402
import run as R  # noqa: E402

SLOWER = 0.01  # a list this much dearer per decision, over the same games, is named


def commit():
    """The checkout's short commit, marked when the tree differs from it."""
    def git(*a):
        return subprocess.run(["git", "-C", R.ROOT, *a], capture_output=True, text=True).stdout.strip()
    return git("rev-parse", "--short=12", "HEAD") + ("+changes" if git("status", "--porcelain", "-uno") else "")


def instructions(stderr):
    """User instructions in the output of `perf stat -x,`; None when perf printed no count."""
    for line in stderr.splitlines():
        f = line.split(",")
        if len(f) > 2 and f[2].startswith("instructions") and f[0].isdigit():
            return int(f[0])
    return None


def measure(binary, files, seeds, standins=False):
    """(plays, decisions, instructions, error) of one table at four seats."""
    cmd = ["perf", "stat", "-x,", "-e", "instructions:u", binary, "--cmdr-table", "0", seeds, *files, *(["--standins"] if standins else [])]
    try:
        p = subprocess.run(cmd, capture_output=True, text=True)
    except FileNotFoundError:
        return {}, 0, None, "perf is not installed: no cost can be taken"
    plays = R.parse_plays(p.stdout)
    ir = instructions(p.stderr)
    if p.returncode or not plays or ir is None:
        return {}, 0, None, (p.stderr or p.stdout).strip()[-300:] or "no count"
    return plays, sum(n for n, _ in plays.values()), ir, None


def one(binary, seeds, item, standins=False):
    name, files = item
    code, out, err = (lambda p: (p.returncode, p.stdout, p.stderr))(
        subprocess.run([binary, "--cmdr-table", "check", seeds, *files, *(["--standins"] if standins else [])], capture_output=True, text=True))
    line, ok = P.verdict(name, (code, out, err))
    row = {"check": ok, "line": line}
    if not ok:
        m = re.search(r"\((\d+), (\d+), (\d+)\)", err + out)
        row["at"] = {"seed": int(m[1]), "decision": int(m[2]), "slot": int(m[3])} if m else None
    plays, decisions, ir, bad = measure(binary, files, seeds, standins)
    row.update(plays=plays, decisions=decisions, instructions=ir, error=bad)
    return name, row


def earlier(out, now, against):
    """(file, data) of the run to compare with, or (None, None)."""
    path = against
    if not path:
        old = [p for p in glob.glob(os.path.join(out, "*.json")) if os.path.basename(p) != f"{now}.json"]
        path = max(old, key=os.path.getmtime) if old else None
    if not path:
        return None, None
    with open(path, encoding="utf-8") as f:
        return path, json.load(f)


def changes(was, now):
    """The report lines of `now` against `was` (both run data), and whether any list's play changed."""
    out, moved = [], 0
    for name, row in sorted(now["lists"].items()):
        old = was["lists"].get(name)
        if old is None:
            out.append(f"{name}: new list, no earlier run")
            continue
        seeds = sorted(set(old["plays"]) | set(row["plays"]), key=int)
        same = [s for s in seeds if old["plays"].get(s) == row["plays"].get(s)]
        if len(same) != len(seeds):
            moved += 1
            diff = ",".join(s for s in seeds if s not in same)
            out.append(f"{name}: PLAY CHANGED at seeds {diff}, {was['commit']}..{now['commit']}; cost not compared")
        elif old["instructions"] and row["instructions"]:
            a, b = old["instructions"] / old["decisions"], row["instructions"] / row["decisions"]
            if abs(b / a - 1) >= SLOWER:
                out.append(f"{name}: {a:,.0f} -> {b:,.0f} instructions a decision ({100 * (b / a - 1):+.1f}%), same games")
    return out, moved


def causes(now, was):
    """(key, text) of each rebuild difference: one issue's worth, with the commit range."""
    rng = f"{was['commit']}..{now['commit']}" if was else f"up to {now['commit']}"
    found = []
    for name, row in sorted(now["lists"].items()):
        if row["check"]:
            continue
        at = row.get("at")
        where = f"seed {at['seed']}, decision {at['decision']}" if at else "no position in the output"
        found.append((hashlib.sha256(f"{name} {where}".encode()).hexdigest()[:12],
                      f"list {name}, {where}, commits {rng}: {row['line']}"))
    return found


def run(args):
    if not args.lists or not os.path.isdir(args.lists):
        print(f"cmdr_sched: no lists: {args.lists!r} is not a directory. The decks are not in the repository: "
              "pass the directory that holds the *.ids.tsv lists as --lists. Nothing was checked.", file=sys.stderr)
        return 2
    paths = sorted(glob.glob(os.path.join(args.lists, "*.ids.tsv")))
    if args.only:
        want = set(args.only.split(","))
        paths = [p for p in paths if os.path.basename(p)[: -len(".ids.tsv")] in want]
    if not paths:
        print(f"cmdr_sched: no *.ids.tsv list in {args.lists}. Nothing was checked.", file=sys.stderr)
        return 2
    if not os.path.exists(args.bin):
        print(f"cmdr_sched: no binary at {args.bin}: cargo build --release -p gx-bench --bin gx-bench", file=sys.stderr)
        return 2
    todo = [("mix", P.MIX)] + [(os.path.basename(p)[: -len(".ids.tsv")], [p]) for p in paths]
    with ThreadPoolExecutor(max_workers=min(6, R.workers(len(todo)))) as ex:
        rows = dict(ex.map(lambda t: one(args.bin, args.seeds, t, args.standins), todo))
    if all(r["decisions"] == 0 and not r["check"] for r in rows.values()):
        print("cmdr_sched: no table played a game: is the card release linked (tools/cards/fetch.sh)? "
              + next(iter(rows.values()))["line"], file=sys.stderr)
        return 2
    sha = args.commit or commit()
    now = {"commit": sha, "time": int(time.time()), "seeds": args.seeds, "lists": rows}
    os.makedirs(args.out, exist_ok=True)
    path, was = earlier(args.out, sha, args.against)
    with open(os.path.join(args.out, f"{sha}.json"), "w", encoding="utf-8") as f:
        json.dump(now, f, indent=1, sort_keys=True)
    print(f"{len(rows)} tables at {sha}; earlier run: {was['commit'] if was else 'none'}")
    bad = [n for n, r in sorted(rows.items()) if not r["check"]]
    for n in bad:
        print(rows[n]["line"])
    for n, r in sorted(rows.items()):
        if r["error"]:
            print(f"{n}: no cost: {r['error']}")
    if was:
        lines, moved = changes(was, now)
        print("\n".join(lines) or "no list changed play or cost")
        print(f"{moved} lists changed play since {was['commit']}")
    seen_file = os.path.join(args.out, "reported.txt")
    seen = set(open(seen_file).read().split()) if os.path.exists(seen_file) else set()
    for key, text in causes(now, was):
        if key in seen:
            print(f"known difference {key}: {text}")
        else:
            print(f"OPEN ISSUE {key}: {text}")
            with open(seen_file, "a") as f:
                f.write(key + "\n")
    return 1 if bad else 0


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--lists")
    ap.add_argument("--bin", default=os.path.join(R.ROOT, "target", "release", "gx-bench"))
    ap.add_argument("--out", required=True)
    ap.add_argument("--commit", help="what BIN was built from; else this checkout's commit")
    ap.add_argument("--against")
    ap.add_argument("--seeds", default="1,2,3")
    ap.add_argument("--only")
    ap.add_argument("--standins", action="store_true",
                    help="play every list with a stand-in for each card that does not compile (as training does)")
    return run(ap.parse_args(argv))


if __name__ == "__main__":
    sys.exit(main())
