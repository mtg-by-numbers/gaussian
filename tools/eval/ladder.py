#!/usr/bin/env python3
"""One ladder report for every bot arm (#4176, #4169 PR 3).

  python3 tools/eval/ladder.py --bin PAIR --arm A [--arm B ...] --seeds A..B --jobs N
                               --commit SHA --out DIR [--config FILE]

Plays every arm against every rung of the ladder (tools/eval/ladder.toml): one `pair` process at
a time, through `core_seconds.run`, the arm as `--candidate` and the rung in the other seats. A
finished result whose `command` is the same is reused, so a stopped run resumes. Prints the
report as Markdown and writes it as DIR/ladder.json (DIR is under `target/`: `pair --out` says
so). The report holds the arm by rung table (win share, games, capped share, CPU s a game, peak
memory), each arm's worst rung, and for each arm against today's default the head-to-head read,
the paired difference in the `hbot` field, the CPU ratio and the `D25:` line
(docs/hld/00-decisions.md). Standard library only.

  --rungs A,B      play only these rungs (commas inside [...] do not split); the config's
                   `today` rung is still the reference
  --fixed-decks    leave out --lists, --decks and --standins: `pair`'s built-in fixed decks
                   (the config's `lists = "fixed"` does the same)
  --record DIR     pass `--record DIR` (under target/) so the games can feed the mistake counters
  --chunk N        seeds per chunk (0: one chunk); each chunk is its own `pair` run and its own
                   finished result, so a stopped run starts again at its first unfinished chunk
  --timeout S      kill a chunk after S seconds; the chunk is listed in the report under
                   "timed out" and the run exits 1 once every other chunk has been played

Chunks are played in turn, one seed range at a time over every arm and rung, so the CPU ratio of
two arms compares them under the same load. A cell's blocks are its chunks' blocks joined.
"""
import argparse
import hashlib
import json
import math
import os
import subprocess
import sys
import tomllib

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import core_seconds as cs  # noqa: E402

HERE = os.path.dirname(os.path.abspath(__file__))
MIN_BLOCKS = 50       # fewer seed blocks than this give no verdict
FLOOR = -0.02         # the paired difference's lower bound must clear this
CPU_BAND = (0.95, 1.05)
HBOT = "hbot"
FIXED = "fixed"       # `lists` value for pair's built-in decks


def load_config(path):
    with open(path, "rb") as f:
        cfg = tomllib.load(f)
    rungs = [r["name"] for r in cfg.get("rung", [])]
    today = [r["name"] for r in cfg.get("rung", []) if r.get("today")]
    if not rungs or len(today) != 1:
        raise ValueError("ladder config needs rungs and exactly one marked today = true")
    cfg["rungs"], cfg["today"] = rungs, today[0]
    return cfg


def split_top(text):
    """Splits on commas outside [...]."""
    parts, depth, start = [], 0, 0
    for i, ch in enumerate(text):
        depth += (ch == "[") - (ch == "]")
        if ch == "," and depth == 0:
            parts.append(text[start:i])
            start = i + 1
    parts.append(text[start:])
    return [p for p in parts if p]


def chunks(seeds, size):
    """`A..B` (or `A..=B`, both ends included) as a list of `A..B` strings of `size` seeds."""
    a, b = seeds.split("..", 1)
    a, b = int(a), int(b.lstrip("="))
    size = size if size and size > 0 else b - a + 1
    return ["%d..%d" % (lo, min(lo + size - 1, b)) for lo in range(a, b + 1, size)]


def pair_command(binary, cfg, arm, rung, seeds, commit, jobs, record=None):
    """The `pair` argument list for one cell, without `--out` (the hash names the file)."""
    cmd = [binary, "--candidate", arm, "--field", rung, "--seeds", seeds, "--commit", commit,
           "--cap", str(cfg["cap"])]
    if cfg["lists"] != FIXED:
        cmd += ["--lists", cfg["lists"], "--standins", "true" if cfg.get("standins") else "false"]
        if cfg.get("decks"):
            cmd += ["--decks", ",".join(cfg["decks"])]
    cmd += ["--game-seats", str(cfg.get("game_seats", 4)), "--jobs", str(jobs)]
    if record:
        cmd += ["--record", record]
    return cmd


def cell_path(out_dir, cmd):
    digest = hashlib.sha256(json.dumps(cmd).encode()).hexdigest()[:16]
    return os.path.join(out_dir, digest + ".json")


def load_json(path):
    try:
        with open(path) as f:
            return json.load(f)
    except (OSError, ValueError):
        return None


class TimedOut(RuntimeError):
    pass


def play(cmd, out_dir, timeout=None):
    """Runs one chunk, or reuses its finished result. (doc, measure); RuntimeError when pair
    fails, TimedOut (a RuntimeError) when it ran past `timeout` seconds."""
    path = cell_path(out_dir, cmd)
    full = cmd + ["--out", path]
    side = path[:-5] + ".cpu.json"
    doc, m = load_json(path), load_json(side)
    if doc is not None and m is not None and doc.get("command") in (full, full[1:]):
        return doc, m
    for stale in (path, side):
        if os.path.exists(stale):
            os.remove(stale)
    try:
        code, _stdout, m = cs.run(full, timeout=timeout)
    except subprocess.TimeoutExpired:
        raise TimedOut("pair timed out after %ss: %s" % (timeout, " ".join(full))) from None
    doc = load_json(path)
    if code != 0 or m is None or doc is None:
        raise RuntimeError("pair failed (exit %d): %s" % (code, " ".join(full)))
    with open(side, "w") as f:
        json.dump(m, f, indent=2)
        f.write("\n")
    return doc, m


def cell(doc, m):
    """The numbers the report keeps from one run."""
    ws = doc["win_share"]
    games = doc.get("games") or 0
    return {
        "candidate": doc["candidate"], "field": doc["field"],
        "win_share": ws["mean"], "lo": ws["lo"], "hi": ws["hi"], "null": ws["null"],
        "games": games, "capped": doc.get("capped", 0), "stalled": doc.get("stalled", 0),
        "capped_share": (doc.get("capped", 0) / games) if games else None,
        "cpu_seconds": m.get("cpu_seconds"), "chunks": 1,
        "cpu_per_game": m.get("per_game"), "peak_rss_mb": m.get("peak_rss_mb"),
        "blocks": list(doc.get("blocks", {}).get("win_share", [])),
    }


def merge(parts):
    """One cell from its chunks' cells: counts added, blocks joined, the mean and the 1.96
    interval taken over the joined blocks (pair's own rule), CPU a game over all games."""
    if len(parts) == 1:
        return parts[0]
    out = dict(parts[0])
    for k in ("games", "capped", "stalled", "chunks"):
        out[k] = sum(p[k] for p in parts)
    out["blocks"] = [x for p in parts for x in p["blocks"]]
    out["capped_share"] = out["capped"] / out["games"] if out["games"] else None
    n = len(out["blocks"])
    if n >= 2:
        mean = sum(out["blocks"]) / n
        sd = math.sqrt(sum((x - mean) ** 2 for x in out["blocks"]) / (n - 1))
        half = 1.96 * sd / math.sqrt(n)
        out.update(win_share=mean, lo=mean - half, hi=mean + half)
    cpus = [p["cpu_seconds"] for p in parts]
    if None not in cpus and out["games"]:
        out["cpu_seconds"] = sum(cpus)
        out["cpu_per_game"] = round(sum(cpus) / out["games"], 4)
    peaks = [p["peak_rss_mb"] for p in parts if p["peak_rss_mb"] is not None]
    out["peak_rss_mb"] = max(peaks) if peaks else None
    return out


def paired(a, b):
    """Mean and 95% interval (1.96 sd/sqrt(n)) of a - b over seed blocks, or None (not paired)
    when the lists differ in length, a stalled game dropped a block, or fewer than 2 blocks."""
    if a["stalled"] or b["stalled"] or len(a["blocks"]) != len(b["blocks"]) or len(a["blocks"]) < 2:
        return None
    d = [x - y for x, y in zip(a["blocks"], b["blocks"])]
    n = len(d)
    mean = sum(d) / n
    sd = math.sqrt(sum((x - mean) ** 2 for x in d) / (n - 1))
    half = 1.96 * sd / math.sqrt(n)
    return {"mean": mean, "lo": mean - half, "hi": mean + half, "blocks": n}


def verdict(h2h, diff):
    """The D25 word: pass, fail or not separated."""
    if h2h["lo"] > h2h["null"] and diff is not None and diff["lo"] > FLOOR:
        return "pass"
    if h2h["hi"] < h2h["null"] or (diff is not None and diff["hi"] < 0):
        return "fail"
    return "not separated"


def compare(arm, cells, today_rung, today_arm):
    """One arm against today's default: head to head, paired difference in `hbot`, CPU ratio."""
    h2h, mine, theirs = cells[(arm, today_rung)], cells.get((arm, HBOT)), cells.get((today_arm, HBOT))
    out = {"arm": arm, "h2h": {k: h2h[k] for k in ("win_share", "lo", "hi", "null")}}
    diff = paired(mine, theirs) if mine and theirs else None
    out["paired"] = diff
    ratio = None
    if mine and theirs and mine["cpu_per_game"] and theirs["cpu_per_game"]:
        ratio = mine["cpu_per_game"] / theirs["cpu_per_game"]
    out["cpu_ratio"] = ratio
    n = min(len(h2h["blocks"]), len(mine["blocks"])) if mine else len(h2h["blocks"])
    out["blocks"] = n
    if n < MIN_BLOCKS:
        out["d25"] = None
        return out
    word = verdict({k: h2h[k] for k in ("lo", "hi", "null")}, diff)
    if ratio is not None and not CPU_BAND[0] <= ratio <= CPU_BAND[1]:
        word += " at unequal CPU"
    out["d25"] = word
    return out


def worst_rung(arm, rungs, cells):
    rows = [(cells[(arm, r)]["win_share"] - cells[(arm, r)]["null"], r) for r in rungs
            if (arm, r) in cells and cells[(arm, r)]["win_share"] is not None]
    return min(rows) if rows else None


def build(cfg, arms, cells, meta):
    today = cfg["today"]
    cmp_rows = []
    for arm in arms:
        if arm == today:
            continue
        if (arm, today) in cells:
            cmp_rows.append(compare(arm, cells, today, today if (today, HBOT) in cells else None))
    return {
        "arms": arms, "rungs": cfg["rungs"], "today": today, **meta,
        "cells": [dict(cells[(a, r)], arm=a, rung=r) for a in arms for r in cfg["rungs"]
                  if (a, r) in cells],
        "worst": {a: worst_rung(a, cfg["rungs"], cells) for a in arms},
        "against_today": cmp_rows,
    }


def f(x, fmt):
    return "n/a" if x is None else format(x, fmt)


def signed(x):
    return "n/a" if x is None else format(x, "+.4f")


def render(rep):
    L = ["| arm | rung | win share [95%] | games | capped | CPU s/game | peak MB |",
         "|---|---|---|---|---|---|---|"]
    for c in rep["cells"]:
        L.append("| `%s` | `%s` | %s [%s, %s] | %d | %s | %s | %s |" % (
            c["arm"], c["rung"], f(c["win_share"], ".4f"), f(c["lo"], ".4f"), f(c["hi"], ".4f"),
            c["games"], "n/a" if c["capped_share"] is None else "%.1f%%" % (100 * c["capped_share"]),
            f(c["cpu_per_game"], ".3f"), f(c["peak_rss_mb"], ".1f")))
    L += ["", "Worst rung by win share less its null:", ""]
    for arm, w in rep["worst"].items():
        L.append("- `%s`: %s" % (arm, "none" if w is None else "`%s` (%+.4f)" % (w[1], w[0])))
    L += ["", "Against today's default `%s`:" % rep["today"], ""]
    for r in rep["against_today"]:
        h, d = r["h2h"], r["paired"]
        L.append("- `%s`: head to head %s [%s, %s] (null %s); `hbot` paired difference %s; CPU ratio %s"
                 % (r["arm"], f(h["win_share"], ".4f"), f(h["lo"], ".4f"), f(h["hi"], ".4f"),
                    f(h["null"], ".2f"),
                    "not paired" if d is None else "%s [%s, %s] over %d blocks"
                    % (signed(d["mean"]), signed(d["lo"]), signed(d["hi"]), d["blocks"]),
                    f(r["cpu_ratio"], ".3f")))
        L.append("  - " + ("too few blocks for a verdict" if r["d25"] is None else "D25: " + r["d25"]))
    if rep.get("timed_out"):
        L += ["", "Timed out (not in the cells above; run again to retry):", ""]
        L += ["- `%s` against `%s`, seeds %s" % t for t in map(tuple, rep["timed_out"])]
    L += ["", "Seeds %s; decks %s; commit %s; %d blocks." % (
        rep["seeds"], rep["decks"], rep["commit"], rep["blocks"])]
    return "\n".join(L) + "\n"


def main(argv):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--bin", required=True)
    ap.add_argument("--arm", action="append", required=True)
    ap.add_argument("--seeds")
    ap.add_argument("--jobs", type=int, default=1)
    ap.add_argument("--commit", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--config", default=os.path.join(HERE, "ladder.toml"))
    ap.add_argument("--rungs")
    ap.add_argument("--fixed-decks", action="store_true")
    ap.add_argument("--record")
    ap.add_argument("--chunk", type=int)
    ap.add_argument("--timeout", type=float)
    a = ap.parse_args(argv)
    cfg = load_config(a.config)
    if a.fixed_decks:
        cfg["lists"] = FIXED
    cfg.setdefault("lists", FIXED)
    if a.rungs:
        cfg["rungs"] = split_top(a.rungs)
    seeds = a.seeds or cfg.get("seeds")
    if not seeds:
        print("ladder: no --seeds and none in the config", file=sys.stderr)
        return 2
    size = cfg.get("chunk", 0) if a.chunk is None else a.chunk
    timeout = (cfg.get("timeout") or None) if a.timeout is None else (a.timeout or None)
    os.makedirs(a.out, exist_ok=True)
    parts, timed_out = {}, []
    for span in chunks(seeds, size):
        for arm in a.arm:
            for rung in cfg["rungs"]:
                cmd = pair_command(a.bin, cfg, arm, rung, span, a.commit, a.jobs, a.record)
                try:
                    doc, m = play(cmd, a.out, timeout)
                except TimedOut as e:
                    print("ladder: %s" % e, file=sys.stderr)
                    timed_out.append([arm, rung, span])
                    continue
                except RuntimeError as e:
                    print("ladder: %s" % e, file=sys.stderr)
                    return 1
                parts.setdefault((arm, rung), []).append(cell(doc, m))
    cells = {k: merge(v) for k, v in parts.items()}
    blocks = max((len(c["blocks"]) for c in cells.values()), default=0)
    meta = {"seeds": seeds, "decks": cfg.get("decks", []) if cfg["lists"] != FIXED else FIXED,
            "commit": a.commit, "blocks": blocks, "timed_out": timed_out}
    rep = build(cfg, a.arm, cells, meta)
    with open(os.path.join(a.out, "ladder.json"), "w") as fh:
        json.dump(rep, fh, indent=2)
        fh.write("\n")
    sys.stdout.write(render(rep))
    return 1 if timed_out else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
