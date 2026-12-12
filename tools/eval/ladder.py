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
"""
import argparse
import hashlib
import json
import math
import os
import sys
import tomllib

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import core_seconds as cs  # noqa: E402

HERE = os.path.dirname(os.path.abspath(__file__))
MIN_BLOCKS = 50       # fewer seed blocks than this give no verdict
FLOOR = -0.02         # the paired difference's lower bound must clear this
CPU_BAND = (0.95, 1.05)
HBOT = "hbot"


def load_config(path):
    with open(path, "rb") as f:
        cfg = tomllib.load(f)
    rungs = [r["name"] for r in cfg.get("rung", [])]
    today = [r["name"] for r in cfg.get("rung", []) if r.get("today")]
    if not rungs or len(today) != 1:
        raise ValueError("ladder config needs rungs and exactly one marked today = true")
    cfg["rungs"], cfg["today"] = rungs, today[0]
    return cfg


def pair_command(binary, cfg, arm, rung, seeds, commit, jobs):
    """The `pair` argument list for one cell, without `--out` (the hash names the file)."""
    cmd = [binary, "--candidate", arm, "--field", rung, "--seeds", seeds, "--commit", commit,
           "--cap", str(cfg["cap"]), "--lists", cfg["lists"],
           "--standins", "true" if cfg.get("standins") else "false",
           "--game-seats", str(cfg.get("game_seats", 4)), "--jobs", str(jobs)]
    if cfg.get("decks"):
        cmd += ["--decks", ",".join(cfg["decks"])]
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


def play(cmd, out_dir):
    """Runs one cell, or reuses its finished result. (doc, measure), or raises RuntimeError."""
    path = cell_path(out_dir, cmd)
    full = cmd + ["--out", path]
    side = path[:-5] + ".cpu.json"
    doc, m = load_json(path), load_json(side)
    if doc is not None and m is not None and doc.get("command") in (full, full[1:]):
        return doc, m
    for stale in (path, side):
        if os.path.exists(stale):
            os.remove(stale)
    code, _stdout, m = cs.run(full)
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
        "cpu_per_game": m.get("per_game"), "peak_rss_mb": m.get("peak_rss_mb"),
        "blocks": list(doc.get("blocks", {}).get("win_share", [])),
    }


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
            if cells[(arm, r)]["win_share"] is not None]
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
        "cells": [dict(cells[(a, r)], arm=a, rung=r) for a in arms for r in cfg["rungs"]],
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
    a = ap.parse_args(argv)
    cfg = load_config(a.config)
    seeds = a.seeds or cfg.get("seeds")
    if not seeds:
        print("ladder: no --seeds and none in the config", file=sys.stderr)
        return 2
    os.makedirs(a.out, exist_ok=True)
    cells = {}
    for arm in a.arm:
        for rung in cfg["rungs"]:
            cmd = pair_command(a.bin, cfg, arm, rung, seeds, a.commit, a.jobs)
            try:
                doc, m = play(cmd, a.out)
            except RuntimeError as e:
                print("ladder: %s" % e, file=sys.stderr)
                return 1
            cells[(arm, rung)] = cell(doc, m)
    blocks = max((len(c["blocks"]) for c in cells.values()), default=0)
    meta = {"seeds": seeds, "decks": cfg.get("decks", []), "commit": a.commit, "blocks": blocks}
    rep = build(cfg, a.arm, cells, meta)
    with open(os.path.join(a.out, "ladder.json"), "w") as fh:
        json.dump(rep, fh, indent=2)
        fh.write("\n")
    sys.stdout.write(render(rep))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
