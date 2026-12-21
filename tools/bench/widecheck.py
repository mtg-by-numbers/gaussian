#!/usr/bin/env python3
"""The fast, wide check (#4348): real Commander games of the 12 precons that are at least 95% supported, played
by `play` (gx-bench) under `perf stat -e instructions:u`, head against base. Report-only for now: it prints
what moved and the flags; `--blocking` (not yet used by CI) makes a flag exit 1.

  python3 -I tools/bench/widecheck.py run --bin PLAY --out DIR [--corpus pr|daily] [--seeds N] [--jobs N]
  python3 -I tools/bench/widecheck.py compare BASE_DIR HEAD_DIR [--blocking]
  python3 -I tools/bench/widecheck.py ci --base SHA [--jobs N] [--blocking] [--deadline S]
  python3 -I tools/bench/widecheck.py same-build --base SHA [--head SHA]
  python3 -I tools/bench/widecheck.py daily --bin PLAY --out DIR [--seeds N] [--data FILE] [--page FILE]
  python3 -I tools/bench/widecheck.py due --data FILE [--data FILE]
  python3 -I tools/bench/widecheck.py replay KEY --bin PLAY [--callgrind]

The pull request corpus (`pr`) is 300 games at fixed seeds: each deck as a mirror table (one deck at all four
seats, `hbot`) for 16 seeds, six fixed mixed pods in four seat orders for 4 seeds, and each deck's mirror once
more with a search seat (tree, 16 simulations) at seat 0. Each game is its own process, and its count is that
process's user instructions less those of the same table stopped before its first decision (`cap = 0`): the
card pool, the deck links and the deal are taken out, so the figure is the game's own, exact to about 1,000
instructions in 160 million. That setup is printed as its own line.

Comparing two runs: only games whose play hash is equal on both sides drive the flags (the corpus total over
+2%, a deck's mirror games over +10%), comparing instructions like for like; a single game over +25% is a
pointer with its replay command, never a flag. A game whose play changed is compared per decision and printed
as advisory. Every game that cannot be compared is a flag: on
one side only, an error or a timeout on either side, unplayed by the deadline, uncounted, or newly ending in a
cap, a stall, an error or a panic. `ci` has a deadline (420 s by default) and still compares what finished.

`daily` plays the mirror tables only, in blocks of seeds per process, and writes the per-deck table: per
decision, per turn and per game as multiples of the median deck, with an outlier flag (robust z of the log
over the decks, median and 1.4826 x MAD, at |z| > 3.5); a deck with no ended game or more than 5% of its games
capped or broken is flagged for that. A failed block, or a deck with no counted game, fails the run and writes
no table.

The deck lists are committed Oracle id lists (no card names): eight in crates/gx-bench/tests/m1/, the other
four in tools/bench/widecheck/. The card data is GX_ORACLE_DIR, as for `play`. With no perf, no binary or no
card data the run says so and exits 2: never a silent pass.
"""

import argparse
import fcntl
import fnmatch
import hashlib
import json
import os
import shutil
import signal
import statistics
import subprocess
import sys
import tempfile
import threading
import time
from concurrent.futures import ThreadPoolExecutor

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
DECKS = ("001", "002", "003", "004", "005", "087", "093", "094", "095", "096", "098", "117")
LIST_DIRS = ("tools/bench/widecheck", "crates/gx-bench/tests/m1")
# Fixed mixed pods: every deck sits in two pods, never with the same three others twice.
PODS = (("001", "087", "095", "117"), ("002", "093", "096", "098"), ("003", "004", "005", "094"),
        ("001", "004", "093", "098"), ("002", "005", "087", "096"), ("003", "094", "095", "117"))
CYCLIC = ("0123", "1230", "2301", "3012")
SEARCH = {"strategy": "tree", "sims": 16, "worlds": 0, "max_steps": 32, "limit": 4, "cpuct": 1.25}
CAP = 20000
TOTAL, DECK, GAME = 0.02, 0.10, 0.25  # the flag lines: corpus, deck; a game over GAME is a pointer
Z_FLAG = 3.5
BAD_SHARE = 0.05  # a deck with more of its games capped or broken than this is flagged in the daily table
BROKEN = ("error", "panic")
DAILY_HOUR = 7  # UTC: opsd's one bench run a day (gaussian-ops D-BENCH-DAILY-1221)
# Seconds a process may take: a game is well under one, a loop to the decision cap a few; a hang or a tenfold
# slowdown ends here as an error, never at the job's outer timeout.
PROC_BASE, PROC_PER_GAME = 30, 10
DEADLINE = 420  # `ci`: seconds from its start; what has not started by then is counted as unplayed
STALE = 3600  # `ci` sweeps its own scratch directories older than this (a killed run leaves them)


def game(table, decks, order, seed, seat0="hbot", group="mirror"):
    return {"key": f"{table}/{order}/{seed}", "table": table, "decks": list(decks), "order": order,
            "seeds": [seed, seed], "seat0": seat0, "group": group}


def corpus(name, seeds=None):
    """The work items of a corpus: one per process."""
    items = []
    if name == "pr":
        for d in DECKS:
            items += [game(f"m{d}", [d] * 4, "0123", s) for s in range(1, (seeds or 16) + 1)]
        for i, pod in enumerate(PODS):
            items += [game(f"p{i + 1}", pod, o, s, group="mixed") for o in CYCLIC for s in range(1, 5)]
        items += [game(f"s{d}", [d] * 4, "0123", 1, seat0="search", group="search") for d in DECKS]
    elif name == "daily":
        n, block = seeds or 1280, 20
        for d in DECKS:
            for lo in range(1, n + 1, block):
                it = game(f"m{d}", [d] * 4, "0123", lo)
                it["seeds"] = [lo, min(n, lo + block - 1)]
                it["key"] = f"m{d}/0123/{lo}-{it['seeds'][1]}"
                items.append(it)
    else:
        raise ValueError(f"no corpus {name!r}")
    return items


def setup_items(items):
    """One `cap = 0` item per (table, order, seat 0): the setup each game's count leaves out."""
    seen = {}
    for it in items:
        k = (it["table"], it["order"], it["seat0"])
        if k not in seen:
            seen[k] = dict(it, key="setup/" + "/".join(k), seeds=[1, 1], cap=0)
    return list(seen.values())


def runfile(it, out):
    seats = ['[[seat]]\npolicy = "hbot"\n']
    if it["seat0"] == "search":
        s = "\n".join(f"{k} = {json.dumps(v)}" for k, v in SEARCH.items())
        seats = ['[[seat]]\npolicy = "search"\n\n[seat.search]\n' + s + "\n"] + ['[[seat]]\npolicy = "hbot"\n'] * 3
    return (f'# widecheck {it["key"]}\n[run]\nname = "widecheck"\ndecks = {json.dumps(it["decks"])}\nlists = "ids"\n'
            f'standins = true\norders = ["{it["order"]}"]\nseeds = [{it["seeds"][0]}, {it["seeds"][1]}]\n'
            f'cap = {it.get("cap", CAP)}\nout = "{out}"\n\n[game]\nautopay = true\n\n' + "\n".join(seats) + "\n[expect]\n")


def instructions(stderr):
    """User instructions in the output of `perf stat -x,` (a hybrid CPU's per-core-type lines summed)."""
    total = None
    for line in stderr.splitlines():
        f = line.split(",")
        if len(f) > 2 and "instructions" in f[2] and f[0].isdigit():
            total = (total or 0) + int(f[0])
    return total


def lists_dir(dest, root=ROOT):
    """Copies the 12 committed lists into `dest` (GX_DECKS_DIR for `play`); returns their digest."""
    os.makedirs(dest, exist_ok=True)
    h = hashlib.sha256()
    for d in DECKS:
        src = next((os.path.join(root, p, f"{d}.ids.tsv") for p in LIST_DIRS
                    if os.path.isfile(os.path.join(root, p, f"{d}.ids.tsv"))), None)
        if src is None:
            raise FileNotFoundError(f"no committed list {d}.ids.tsv under {', '.join(LIST_DIRS)}")
        with open(src, "rb") as f:
            data = f.read()
        h.update(d.encode() + b"\0" + data)
        with open(os.path.join(dest, f"{d}.ids.tsv"), "wb") as f:
            f.write(data)
    return h.hexdigest()[:16]


def play_env(decks):
    """`play`'s environment: the lists directory, and the card data named outright (a binary built from an
    archive no longer has the checkout its compiled-in path names)."""
    env = dict(os.environ, GX_DECKS_DIR=decks)
    if not env.get("GX_ORACLE_DIR"):
        env["GX_ORACLE_DIR"] = os.path.realpath(os.path.join(ROOT, ".cards", "oracle-grammar"))
    return env


RUNNING = set()  # the process groups this run started: a SIGTERM kills them before the scratch is removed
STOPPING = threading.Event()  # set by SIGTERM: queued items start nothing
_RUN_LOCK = threading.Lock()


def run_proc(cmd, timeout=None, **kw):
    """subprocess.run in its own process group, killed whole on a timeout (perf's child too) or a SIGTERM."""
    with _RUN_LOCK:
        if STOPPING.is_set():
            raise subprocess.TimeoutExpired(cmd, 0)
        p = subprocess.Popen(cmd, start_new_session=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE, **kw)
        RUNNING.add(p)
    try:
        out, err = p.communicate(timeout=timeout)
    except subprocess.TimeoutExpired:
        kill(p)
        p.communicate()
        raise
    finally:
        with _RUN_LOCK:
            RUNNING.discard(p)
    return subprocess.CompletedProcess(cmd, p.returncode, out, err)


def kill(p):
    try:
        os.killpg(p.pid, signal.SIGKILL)
    except (ProcessLookupError, PermissionError):
        pass


def on_term(signum, frame):
    """SIGTERM (the job's timeout): kill every child group, then unwind so the scratch directories go."""
    with _RUN_LOCK:
        STOPPING.set()
        for p in list(RUNNING):
            kill(p)
    raise SystemExit(128 + signum)


def proc_limit(it):
    return PROC_BASE + PROC_PER_GAME * (it["seeds"][1] - it["seeds"][0] + 1)


def play_one(binary, it, work, env, deadline=None):
    """Runs one item; returns (item, instructions, rows, summary, error). The error is "unplayed" for an item
    not finished by `deadline` (not started, or cut at it), "timeout after N s" for one that ran past its own
    limit."""
    limit = proc_limit(it)
    cut = False
    if STOPPING.is_set():
        return it, None, [], {}, "unplayed"
    if deadline is not None:
        left = deadline - time.time()
        if left <= 0:
            return it, None, [], {}, "unplayed"
        cut = left < limit
        limit = min(limit, left)
    name = hashlib.sha1(it["key"].encode()).hexdigest()[:12]
    rf, out = os.path.join(work, name + ".toml"), name + ".jsonl"
    with open(rf, "w") as f:
        f.write(runfile(it, out))
    try:
        p = run_proc(["perf", "stat", "-x,", "-e", "instructions:u", "--", binary, rf, "--workers", "1"],
                     timeout=limit, cwd=work, env=env, text=True)
    except subprocess.TimeoutExpired:
        return it, None, [], {}, "unplayed" if cut or STOPPING.is_set() else f"timeout after {limit:.0f} s"
    ir = instructions(p.stderr)
    rows = []
    if os.path.exists(os.path.join(work, out)):
        with open(os.path.join(work, out)) as f:
            rows = [json.loads(line) for line in f if line.strip()]
    summary = next((json.loads(line) for line in p.stdout.splitlines() if line.startswith('{"run"')), {})
    # exit 1 is a game that ended in an error or a panic: its row says so and the count stands
    ok = p.returncode in (0, 1) and ir is not None and (rows or it.get("cap") == 0)
    err = None if ok else (p.stderr.strip()[-400:] or f"exit {p.returncode}")
    return it, ir, rows, summary, err


def split_out(binary, games, setup, work, env, jobs, deadline=None):
    """A block's game that hit a cap, stalled or broke is replayed alone and taken out of the block's count and
    rows (kept under `out`): one loop to the decision cap costs as much as a hundred games and would swamp its
    deck's figures."""
    todo = [(g, game(g["table"], g["decks"], g["order"], r["seed"], g["seat0"], g["group"]))
            for g in games if len(g["rows"]) > 1 and g["instr"] is not None
            for r in g["rows"] if r["outcome"] != "ended"]
    with ThreadPoolExecutor(jobs) as ex:
        done = list(ex.map(lambda t: play_one(binary, t[1], work, env, deadline), todo))
    for (g, _), (it, ir, rows, _, err) in zip(todo, done):
        if err or len(rows) != 1:
            g["instr"] = None  # the block cannot be split: it counts for nothing
            continue
        alone = ir - setup[(g["table"], g["order"], g["seat0"])]
        g["instr"] -= alone
        g["rows"] = [r for r in g["rows"] if r["seed"] != rows[0]["seed"]]
        g.setdefault("out", []).append({"seed": rows[0]["seed"], "outcome": rows[0]["outcome"], "instr": alone,
                                        "decisions": rows[0]["decisions"]})


def default_jobs():
    """The runner's core budget (GX_JOBS), else at most 16: the box is shared with other jobs."""
    return max(1, int(os.environ.get("GX_JOBS") or min(16, os.cpu_count() or 2)))


def run(binary, out, name="pr", seeds=None, jobs=None, log=print, deadline=None):
    """Plays a corpus with `binary`; writes and returns OUT/widecheck.json. An item not started by `deadline`
    (a time.time() value) is listed under `unplayed`; one that fails or times out under `errors`."""
    binary = os.path.abspath(binary)  # the processes run in the work directory
    os.makedirs(out, exist_ok=True)
    work = os.path.join(out, "work")
    os.makedirs(work, exist_ok=True)
    env = play_env(os.path.join(out, "decks"))
    digest = lists_dir(env["GX_DECKS_DIR"])
    items = corpus(name, seeds)
    todo = setup_items(items) + items
    jobs = jobs or default_jobs()
    t0 = time.time()
    setup, games, errors, standins, unplayed = {}, [], [], {}, []
    why = "not finished by the deadline"
    # A new build lowers the card release into the box's lowered cache on its first run (keyed by the lowering
    # sources); processes that start cold all pay for it. One stand-in table's setup first, alone, warms it.
    # If it fails, nothing else is played: the run is an error, never an empty pass.
    warm = next((s for s in todo if s.get("cap") == 0 and "087" in s["decks"]), todo[0])  # 087 has stand-ins
    _, _, _, _, werr = play_one(binary, dict(warm, key="warm/" + warm["key"]), work, env, deadline)
    if werr:
        errors.append({"key": "warm-up", "error": werr})
        unplayed = [it["key"] for it in items]
        why = "the warm-up failed"
        done = []
    else:
        with ThreadPoolExecutor(jobs) as ex:
            done = list(ex.map(lambda it: play_one(binary, it, work, env, deadline), todo))
    for it, ir, rows, summ, err in done:
        if err == "unplayed" and it.get("cap") != 0:
            unplayed.append(it["key"])  # an unplayed setup leaves its games uncounted, and they say so
            continue
        if err:
            errors.append({"key": it["key"], "error": err})
            continue
        if it.get("cap") == 0:
            setup[(it["table"], it["order"], it["seat0"])] = ir
            per = (summ.get("standins") or {}).get("per_deck") or []
            for d, n in zip(it["decks"], per):
                standins[d] = n
            continue
        games.append({**{k: it[k] for k in ("key", "table", "decks", "order", "seat0", "group")}, "process": ir,
                      "rows": [{k: r.get(k) for k in ("seed", "decisions", "turns", "hash", "outcome")} for r in rows]})
    for g in games:
        base = setup.get((g["table"], g["order"], g["seat0"]))
        g["instr"] = None if base is None else g["process"] - base
    split_out(binary, games, setup, work, env, jobs, deadline)
    data = {"version": 1, "corpus": name, "binary": os.path.abspath(binary), "lists": digest, "jobs": jobs,
            "wall_s": round(time.time() - t0, 1), "setup": {"/".join(k): v for k, v in sorted(setup.items())},
            "standins": dict(sorted(standins.items())), "games": games, "errors": errors, "unplayed": unplayed,
            "unplayed_why": why if unplayed else ""}
    with open(os.path.join(out, "widecheck.json"), "w") as f:
        json.dump(data, f, indent=0)
    shutil.rmtree(work, ignore_errors=True)
    log(f"widecheck: {len(games)} processes, {sum(len(g['rows']) for g in games)} games, "
        f"{len(errors)} errors, {len(unplayed)} unplayed, {data['wall_s']} s on {jobs} jobs")
    return data


def status(data):
    """Every game key of a run: ("ok", (instructions, decisions, hash, item)) or (why not, detail)."""
    st = {}
    for g in data.get("games", []):
        if g.get("instr") is None:
            st[g["key"]] = ("uncounted", "its table's setup has no count")
        elif len(g["rows"]) != 1:
            st[g["key"]] = ("uncounted", f"{len(g['rows'])} rows")
        else:
            r = g["rows"][0]
            st[g["key"]] = ("ok", (g["instr"], r["decisions"], r["hash"], g))
    for k in data.get("unplayed", []):
        st[k] = ("unplayed", "not started by the deadline")
    for e in data.get("errors", []):
        if not e["key"].startswith(("setup/", "warm")):
            st[e["key"]] = ("error", e["error"])
    return st


def pct(r):
    return f"{(r - 1) * 100:+.2f}%"


def tally(base, head):
    """The numbers of head against base, before any wording: the cost ratio over the games whose play is the
    same (`ratio`, None when no game kept its play), per deck over its mirror games (`decks`), the advisory
    per-decision ratio over the games whose play changed (`changed_ratio`), every compared game as
    (ratio, key, same) in `moved`, and `gaps`: every game that could not be compared or newly ends badly."""
    b, h = status(base), status(head)
    gaps, moved = [], []
    same_b = same_h = chg_b = chg_h = 0.0
    decks, chg_decks = {}, {}
    n_same = n_chg = 0
    for e in base.get("errors", []):
        gaps.append(f"error {e['key']} on base: {e['error'][-160:]}")
    for e in head.get("errors", []):
        gaps.append(f"error {e['key']} on head: {e['error'][-160:]}")
    unplayed = [k for k in sorted(b.keys() | h.keys()) if "unplayed" in (b.get(k, ("",))[0], h.get(k, ("",))[0])]
    if unplayed:
        why = "; ".join(sorted({d.get("unplayed_why") or "not finished by the deadline"
                                for d in (base, head) if d.get("unplayed")}))
        gaps.append(f"{len(unplayed)} games unplayed: {why} (base "
                    f"{sum(b.get(k, ('',))[0] == 'unplayed' for k in unplayed)}, head "
                    f"{sum(h.get(k, ('',))[0] == 'unplayed' for k in unplayed)})")
    for key in sorted(b.keys() | h.keys()):
        bs, hs = b.get(key, ("absent", "")), h.get(key, ("absent", ""))
        if bs[0] != "ok" or hs[0] != "ok":
            if "unplayed" not in (bs[0], hs[0]) and "error" not in (bs[0], hs[0]):
                gaps.append(f"game {key} not compared: base {bs[0]}, head {hs[0]}")
            continue
        (bi, bd, bh, g), (hi, hd, hh, hg) = bs[1], hs[1]
        bo, ho = g["rows"][0]["outcome"], hg["rows"][0]["outcome"]
        if ho != "ended" and ho != bo:
            gaps.append(f"game {key} now ends in {ho} (base: {bo})")
        if bh == hh:
            n_same += 1
            r = hi / bi
            same_b += bi
            same_h += hi
            if g["group"] == "mirror":
                acc = decks.setdefault(g["decks"][0], [0.0, 0.0])
                acc[0] += bi
                acc[1] += hi
        else:
            n_chg += 1
            r = (hi / max(hd, 1)) / (bi / max(bd, 1))
            chg_b += bi
            chg_h += bi * r
            if g["group"] == "mirror":
                chg_decks[g["decks"][0]] = chg_decks.get(g["decks"][0], 0) + 1
        moved.append((r, key, bh == hh))
    both = base.get("setup", {}).keys() & head.get("setup", {}).keys()
    setup = (sum(head["setup"][k] for k in both) / sum(base["setup"][k] for k in both)) if both else None
    return {"ratio": same_h / same_b if same_b else None, "n_same": n_same, "n_changed": n_chg,
            "decks": {d: y / x for d, (x, y) in decks.items()}, "changed_decks": chg_decks,
            "changed_ratio": chg_h / chg_b if chg_b else None, "moved": moved, "gaps": gaps, "setup": setup}


def compare(base, head, binary="PLAY"):
    """(lines, flags, advisory) of head against base.

    Only games whose play is the same on both sides drive the cost flags (the corpus and a deck): their counts
    compare like for like. A single game's rise is a pointer, never a flag: it names the game and its replay
    command. A game whose play changed is compared per decision and reported as advisory, since two different
    games' costs per decision differ for reasons that are not cost. Every game that cannot be compared is a
    flag: an error or timeout on either side, unplayed, uncounted, on one side only, or a game that now ends in
    a cap, a stall, an error or a panic where the base's did not."""
    t = tally(base, head)
    lines, flags, advisory = [], list(t["gaps"]), []
    if not t["moved"]:
        return ["widecheck: no game was counted on both sides: nothing compared"], flags + ["nothing compared"], advisory
    n_same, n_chg = t["n_same"], t["n_changed"]
    if t["ratio"] is not None:
        lines.append(f"widecheck: corpus {pct(t['ratio'])} over the {n_same} games whose play is the same "
                     f"({n_chg} changed play)")
        if t["ratio"] > 1 + TOTAL:
            flags.insert(0, f"corpus total {pct(t['ratio'])} over the games whose play is the same (over +{TOTAL:.0%})")
    else:
        lines.append(f"widecheck: no game kept its play ({n_chg} changed): cost is not compared like for like")
        advisory.append(f"play changed in all {n_chg} compared games: no like-for-like cost")
    if n_chg:
        advisory.append(f"play changed in {n_chg} games: {pct(t['changed_ratio'])} per decision over them (not a "
                        "cost comparison: different games)")
    chg = t["changed_decks"]
    for d, r in sorted(t["decks"].items(), key=lambda kv: -kv[1]):
        lines.append(f"  deck {d}: {pct(r)}" + (f" ({chg[d]} mirror games changed play)" if d in chg else ""))
        if r > 1 + DECK:
            flags.append(f"deck {d} {pct(r)} over its mirror games whose play is the same (over +{DECK:.0%})")
    for d in sorted(set(chg) - set(t["decks"])):
        advisory.append(f"deck {d}: play changed in all its {chg[d]} mirror games")
    risen = sorted((m for m in t["moved"] if m[2] and m[0] > 1 + GAME), key=lambda m: -m[0])
    if risen:
        advisory.append(f"{len(risen)} games rose over +{GAME:.0%} with the same play (pointers, never a flag: the "
                        f"corpus and deck lines carry the cost); the most: {risen[0][1]} {pct(risen[0][0])}")
    if t["setup"] is not None:
        lines.append(f"  setup (card pool, links, deal; not in the totals): {pct(t['setup'])}")
    lines.append("  worst 10 games (replay and profile with the command on each line):")
    for r, key, same in sorted(t["moved"], key=lambda m: -m[0])[:10]:
        lines.append(f"    {key} {pct(r)} {'same play' if same else 'play changed, per decision'}: "
                     f"python3 -I tools/bench/widecheck.py replay {key} --bin {binary} [--callgrind]")
    return lines, flags, advisory


def robust(values):
    """Robust z of log(value) per key: median and 1.4826 x MAD over the keys."""
    import math
    logs = {k: math.log(v) for k, v in values.items() if v > 0}
    if len(logs) < 3:
        return {k: 0.0 for k in logs}
    med = statistics.median(logs.values())
    mad = 1.4826 * statistics.median(abs(x - med) for x in logs.values()) or 1e-9
    return {k: (x - med) / mad for k, x in logs.items()}


def deck_table(data):
    """Per deck: games, turns, decisions, instructions per decision / turn / game; x median and robust z. A deck
    with no ended game, or more than BAD_SHARE of its games capped or broken, is flagged for that."""
    acc = {}
    for g in data["games"]:
        if g["group"] != "mirror":
            continue
        a = acc.setdefault(g["decks"][0], {"games": 0, "turns": 0, "decisions": 0, "instr": 0, "capped": 0, "broken": 0})
        ended = [r for r in g["rows"] if r["outcome"] == "ended"]
        if g.get("instr") is None or len(ended) < len(g["rows"]):
            continue  # an uncounted block, or a single game that did not end: never in the figures
        a["games"] += len(ended)
        a["turns"] += sum(r["turns"] for r in ended)
        a["decisions"] += sum(r["decisions"] for r in ended)
        a["instr"] += g["instr"]
    for g in data["games"]:
        if g["group"] == "mirror":
            a = acc[g["decks"][0]]
            for r in g.get("out", []) + [r for r in g["rows"] if r["outcome"] != "ended"]:
                a["broken" if r["outcome"] in BROKEN else "capped"] += 1
    rows = {}
    for d, a in sorted(acc.items()):
        rows[d] = dict(a, standins=data.get("standins", {}).get(d), per_decision=a["instr"] / max(a["decisions"], 1),
                       per_turn=a["instr"] / max(a["turns"], 1), per_game=a["instr"] / max(a["games"], 1),
                       decisions_per_turn=a["decisions"] / max(a["turns"], 1), turns_per_game=a["turns"] / max(a["games"], 1))
    live = [d for d, r in rows.items() if r["games"]]
    for f in ("per_decision", "per_turn", "per_game", "decisions_per_turn", "turns_per_game"):
        vals = {d: rows[d][f] for d in live}
        med = statistics.median(vals.values()) if vals else 1
        z = robust(vals)
        for d in rows:
            rows[d][f + "_x"] = rows[d][f] / med if med else 0.0
            rows[d][f + "_z"] = z.get(d, 0.0)
    for d, r in rows.items():
        bad = r["capped"] + r["broken"]
        r["flag"] = abs(r["per_game_z"]) > Z_FLAG or abs(r["per_decision_z"]) > Z_FLAG
        # which factor drives the flag: more turns, more decisions per turn, or more cost per decision
        r["driver"] = max(("turns per game", "turns_per_game_z"), ("decisions per turn", "decisions_per_turn_z"),
                          ("cost per decision", "per_decision_z"), key=lambda t: abs(r[t[1]]))[0]
        if not r["games"]:
            r["flag"], r["driver"] = True, "no game ended"
        elif bad > BAD_SHARE * (r["games"] + bad):
            r["flag"], r["driver"] = True, f"{bad} of {r['games'] + bad} games capped or broken"
    return rows


def deck_page(rows, meta):
    flagged = [d for d, r in rows.items() if r["flag"]]
    top = max(rows, key=lambda d: rows[d]["per_game"]) if rows else None
    def med(f):
        return statistics.median(r[f] for r in rows.values()) if rows else 0.0
    named = ", ".join(f"{d} ({rows[d]['driver']})" for d in sorted(flagged))
    verdict = (f"Flagged: {named}." if flagged else
               "No deck is flagged." if top is None else
               f"No deck is flagged; the dearest per game is {top} at {rows[top]['per_game_x']:.2f}x the median.")
    out = [f"Measured at `{meta['commit']}` on {meta['date']}: each deck at all four seats (`hbot`, automatic payment), "
           f"seeds 1 to {meta['seeds']:,}, {sum(r['games'] for r in rows.values()):,} games, release `play`, user "
           "instructions less the table's setup (`tools/bench/widecheck.py daily`). Multiples are of the median deck; "
           f"a deck is flagged at a robust z over {Z_FLAG} (log scale, median and 1.4826 x MAD over the decks) on cost "
           f"per game or per decision, with the factor that drives it. {verdict} The median deck, measured at "
           f"`{meta['commit']}`: {med('per_decision') / 1e3:.1f}k instructions a decision, {med('per_game') / 1e6:.0f}M "
           "a game (the absolute figures of every deck are in the data file).", "",
           "<details>", f"<summary>The {len(rows)} decks, dearest per game first</summary>", "",
           "Games that hit a cap or stalled (`capped`) and games that ended in an error or a panic (`broken`) are "
           "replayed alone and left out of the figures.", "",
           "| deck | stand-ins | games | capped | broken | turns/game | decisions/turn | per decision (x median) | per turn (x) | per game (x) | z (decision) | flag |",
           "|---|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|---|"]
    for d, r in sorted(rows.items(), key=lambda kv: -kv[1]["per_game"]):
        out.append(f"| {d} | {r['standins'] if r['standins'] is not None else '-'} | {r['games']:,} | {r['capped']} | "
                   f"{r['broken']} | {r['turns_per_game']:.1f} | "
                   f"{r['decisions_per_turn']:.1f} | {r['per_decision_x']:.2f} | "
                   f"{r['per_turn_x']:.2f} | {r['per_game_x']:.2f} | {r['per_decision_z']:+.1f} | "
                   f"{('yes: ' + r['driver']) if r['flag'] else ''} |")
    return "\n".join(out + ["", "</details>"]) + "\n"


def write_daily(rows, meta, data_file, page_file):
    hist = []
    if data_file and os.path.exists(data_file):
        with open(data_file) as f:
            hist = json.load(f).get("runs", [])
    keep = ("standins", "games", "turns_per_game", "decisions_per_turn", "per_decision", "per_decision_x",
            "per_turn_x", "per_game", "per_game_x", "per_decision_z", "flag", "driver", "capped", "broken")
    entry = dict(meta, decks={d: {k: (round(r[k], 3) if isinstance(r[k], float) else r[k]) for k in keep}
                              for d, r in rows.items()})
    hist = [h for h in hist if h.get("date") != meta["date"]] + [entry]
    if data_file:
        about = json.dumps("per-deck cost of the precon mirror tables, one run a day (tools/bench/widecheck.py daily)")
        with open(data_file, "w") as f:  # one line a day, so a day's change is one line of diff
            f.write('{"about": ' + about + ',\n "runs": [\n' + ",\n".join(json.dumps(h, sort_keys=True) for h in hist[-120:])
                    + "\n]}\n")
    if page_file:
        begin, end = "<!-- deck-cost:begin (generated) -->", "<!-- deck-cost:end -->"
        with open(page_file) as f:
            text = f.read()
        if begin not in text or end not in text:
            raise ValueError(f"{page_file} has no generated section markers")
        head, rest = text.split(begin, 1)
        text = head + begin + "\n" + deck_page(rows, meta) + end + rest.split(end, 1)[1]
        with open(page_file, "w") as f:
            f.write(text)


def due(data_files, now, hour=DAILY_HOUR):
    """Whether the day's table is due at `now` (a UTC struct_time): 07:00 UTC has passed and no data file has a
    run of this date. opsd dispatches the pins workflow once a day at 07:00 (and re-runs it on each new main head
    while a failed bench holds merging); this keeps the table to the first run after 07:00. Pass main's file and the
    open pins pull request's copy: a table made at 07:00 whose pull request has not merged by a re-run is not made
    twice."""
    if now.tm_hour < hour:
        return False
    today = time.strftime("%Y-%m-%d", now)
    for data_file in [data_files] if isinstance(data_files, str) else data_files:
        try:
            with open(data_file) as f:
                if any(r.get("date") == today for r in json.load(f).get("runs", [])):
                    return False
        except (FileNotFoundError, ValueError):
            continue
    return True


def git(*a, cwd=ROOT):
    p = subprocess.run(["git", "-C", cwd, *a], capture_output=True, text=True)
    return p.stdout.strip() if p.returncode == 0 else ""


def build_inputs(root=ROOT):
    """What the play binary is built from: every crate, and the inputs outside them that tools/ci/benched.py
    names for the bench (the Cargo files, the toolchain pin, the generator and its layout and spec TOMLs, the
    allocator sign-offs). One list, so the two never drift."""
    sys.path.insert(0, os.path.join(root, "tools", "ci"))
    try:
        import benched
    finally:
        sys.path.pop(0)
    return ("crates/",) + tuple(benched.EXTRA)


def build_key(sha, root=ROOT):
    """A digest of the tree objects the play binary is built from at `sha` (a glob input: its matching entries)."""
    parts = []
    for p in build_inputs(root):
        if any(c in p for c in "*?["):
            listed = git("ls-tree", sha, os.path.dirname(p) + "/", cwd=root).splitlines()
            parts.append(p + "=" + "|".join(sorted(x for x in listed if fnmatch.fnmatchcase(x.split("\t", 1)[-1], p))))
        else:
            parts.append(p + "=" + git("rev-parse", f"{sha}:{p.rstrip('/')}", cwd=root))
    return hashlib.sha256(";".join(parts).encode()).hexdigest()[:20]


def build(sha, cache, jobs, profile="fast", log=print, deadline=None):
    """A play binary built at `sha` in `profile`, from the box cache keyed by build_key and the profile.

    `fast` (no LTO, 16 units) builds in about a minute where `release` (fat LTO) takes six: two release builds do
    not fit a 10-minute job. Both sides use the same profile and only their ratio is read, never a fast count
    on its own (runs/README.md). One build per key at a time (a lock per key): a second run of the same key
    waits and takes the first one's binary. The binary is published by a rename of a file in its own directory,
    so a reader sees the whole file or none."""
    key = f"{build_key(sha)}-{profile}"
    dest = os.path.join(cache, "bin", key, "play")
    os.makedirs(os.path.dirname(dest), exist_ok=True)
    os.makedirs(os.path.join(cache, "locks"), exist_ok=True)
    with open(os.path.join(cache, "locks", key), "w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        if os.path.isfile(dest):
            os.utime(os.path.dirname(dest))
            log(f"widecheck: play at {sha[:10]} from the cache ({key})")
            return dest
        work = tempfile.mkdtemp(prefix="widecheck-build-", dir=cache)
        src, target = os.path.join(work, "src"), os.path.join(work, "target")
        try:
            os.makedirs(src)
            arch = subprocess.run(["git", "-C", ROOT, "archive", sha], capture_output=True, check=True).stdout
            subprocess.run(["tar", "-x", "-C", src], input=arch, check=True)
            t0 = time.time()
            env = dict(os.environ, CARGO_TARGET_DIR=target, CARGO_BUILD_JOBS=os.environ.get("CARGO_BUILD_JOBS") or str(jobs))
            left = None if deadline is None else max(1.0, deadline - time.time())
            try:
                p = run_proc(["cargo", "build", "-q", "--profile", profile, "-p", "gx-bench", "--bin", "play"],
                             timeout=left, cwd=src, env=env, text=True)
            except subprocess.TimeoutExpired:
                raise RuntimeError(f"cargo build at {sha[:10]} did not finish by the deadline") from None
            if p.returncode:
                raise RuntimeError(f"cargo build at {sha[:10]} failed (exit {p.returncode}): {p.stderr.strip()[-400:]}")
            fd, tmp = tempfile.mkstemp(prefix=".play-", dir=os.path.dirname(dest))
            with os.fdopen(fd, "wb") as out, open(os.path.join(target, profile, "play"), "rb") as built:
                shutil.copyfileobj(built, out)
            os.chmod(tmp, 0o755)
            os.replace(tmp, dest)
            log(f"widecheck: built play at {sha[:10]} ({profile}) in {time.time() - t0:.0f} s ({key})")
        finally:
            shutil.rmtree(work, ignore_errors=True)
    prune(os.path.join(cache, "bin"))
    return dest


def sweep(cache, now=None, age=STALE):
    """Removes this tool's scratch directories in `cache` older than `age` seconds (a killed run's)."""
    now = time.time() if now is None else now
    for name in os.listdir(cache):
        path = os.path.join(cache, name)
        if name.startswith("widecheck-") and os.path.isdir(path) and now - os.path.getmtime(path) > age:
            shutil.rmtree(path, ignore_errors=True)


def prune(bindir, keep=24):
    """Keeps the `keep` most recently used binaries."""
    dirs = sorted((os.path.join(bindir, d) for d in os.listdir(bindir)), key=os.path.getmtime, reverse=True)
    for d in dirs[keep:]:
        shutil.rmtree(d, ignore_errors=True)


def preconditions(binary=None):
    if shutil.which("perf") is None:
        return "perf is not installed: no count can be taken"
    if binary is not None and not os.access(binary, os.X_OK):
        return f"no play binary at {binary}: cargo build --release -p gx-bench --bin play"
    if not os.environ.get("GX_ORACLE_DIR") and not os.path.isdir(os.path.join(ROOT, ".cards", "oracle-grammar")):
        return "no card data: set GX_ORACLE_DIR or run tools/cards/fetch.sh"
    return None


def flag_kind(f):
    """Per-game flags group by what they say (a rise, a new ending, not compared), errors together."""
    w = f.split(" ")
    if w[0] == "game" and len(w) > 2:
        return "game rise" if w[2][:1] in "+-" else "game " + w[2]
    return "error" if w[0] == "error" else f


def report(lines, flags, blocking, advisory=(), most=12):
    """Prints the comparison; a run of per-game flags of one kind is cut at `most` lines with a count."""
    for line in lines:
        print(line)
    kinds = {}
    for f in flags:
        kinds.setdefault(flag_kind(f), []).append(f)
    for kind, fs in kinds.items():
        for f in fs[:most]:
            print(f"widecheck: FLAG {f}")
        if len(fs) > most:
            print(f"widecheck: FLAG and {len(fs) - most} more like the last")
    for a in advisory:
        print(f"widecheck: ADVISORY {a}")
    verdict = "FLAG" if flags else "QUIET"
    print(f"widecheck: {verdict}" + ("" if blocking else " (report-only: never fails)"))
    return 1 if flags and blocking else 0


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    r = sub.add_parser("run")
    r.add_argument("--bin", required=True)
    r.add_argument("--out", required=True)
    r.add_argument("--corpus", default="pr", choices=("pr", "daily"))
    r.add_argument("--seeds", type=int)
    r.add_argument("--jobs", type=int)
    r.add_argument("--deadline", type=float, help="seconds; what has not started by then is unplayed")
    c = sub.add_parser("compare")
    c.add_argument("base")
    c.add_argument("head")
    c.add_argument("--blocking", action="store_true")
    ci = sub.add_parser("ci")
    ci.add_argument("--base", required=True)
    ci.add_argument("--head", default="HEAD")
    ci.add_argument("--jobs", type=int)
    ci.add_argument("--blocking", action="store_true")
    ci.add_argument("--profile", default="fast", choices=("fast", "release"))
    ci.add_argument("--force", action="store_true", help="measure even when both sides build the same binary")
    ci.add_argument("--cache", default=os.path.join(os.path.expanduser("~"), ".cache", "gaussian", "widecheck"))
    ci.add_argument("--deadline", type=float, default=DEADLINE,
                    help=f"seconds from the start (default {DEADLINE}); builds and games past it are flagged, and "
                         "what finished is still compared")
    sb = sub.add_parser("same-build", help="print 1 when both commits build the same play binary, else 0")
    sb.add_argument("--base", required=True)
    sb.add_argument("--head", default="HEAD")
    dl = sub.add_parser("daily")
    dl.add_argument("--bin", required=True)
    dl.add_argument("--out", required=True)
    dl.add_argument("--seeds", type=int, default=1280)
    dl.add_argument("--jobs", type=int)
    dl.add_argument("--data")
    dl.add_argument("--page")
    dl.add_argument("--commit", default="")
    dl.add_argument("--deadline", type=float, help="seconds; a block not started by then fails the run")
    du = sub.add_parser("due", help="print 1 when the day's table is due (no run today, 07:00 UTC passed), else 0")
    du.add_argument("--data", required=True, action="append",
                    help="a data file; repeat it (main's and the pending pins pull request's): due when none has today")
    rp = sub.add_parser("replay")
    rp.add_argument("key")
    rp.add_argument("--bin", required=True)
    rp.add_argument("--callgrind", action="store_true")
    a = ap.parse_args(argv)
    t_start = time.time()
    if threading.current_thread() is threading.main_thread():
        signal.signal(signal.SIGTERM, on_term)

    if a.cmd == "same-build":
        print(int(build_key(git("rev-parse", a.base)) == build_key(git("rev-parse", a.head))))
        return 0
    if a.cmd == "compare":
        with open(os.path.join(a.base, "widecheck.json")) as f:
            base = json.load(f)
        with open(os.path.join(a.head, "widecheck.json")) as f:
            head = json.load(f)
        lines, flags, adv = compare(base, head, head.get("binary", "PLAY"))
        return report(lines, flags, a.blocking, adv)
    if a.cmd == "due":
        print(int(due(a.data, time.gmtime())))
        return 0
    why = preconditions(getattr(a, "bin", None))
    if why:
        print(f"widecheck: SKIP {why}. Nothing was measured.", file=sys.stderr)
        return 2
    if a.cmd == "run":
        data = run(a.bin, a.out, a.corpus, a.seeds, a.jobs, deadline=a.deadline and t_start + a.deadline)
        return 1 if data["errors"] or data["unplayed"] else 0
    if a.cmd == "replay":
        it = next((i for i in corpus("pr") + corpus("daily") if i["key"] == a.key), None)
        if it is None:
            print(f"widecheck: no corpus game {a.key!r}", file=sys.stderr)
            return 2
        work = tempfile.mkdtemp(prefix="widecheck-replay-")
        env = play_env(os.path.join(work, "decks"))
        lists_dir(env["GX_DECKS_DIR"])
        rf = os.path.join(work, "game.toml")
        with open(rf, "w") as f:
            f.write(runfile(it, "game.jsonl"))
        tool = ["valgrind", "--tool=callgrind", f"--callgrind-out-file={work}/cg.out"] if a.callgrind else \
            ["perf", "stat", "-e", "instructions:u", "--"]
        print(f"widecheck: run file {rf} (GX_DECKS_DIR={env['GX_DECKS_DIR']})", flush=True)
        return subprocess.run([*tool, a.bin, rf, "--workers", "1"], cwd=work, env=env).returncode
    if a.cmd == "daily":
        data = run(a.bin, a.out, "daily", a.seeds, a.jobs, deadline=a.deadline and t_start + a.deadline)
        if data["errors"] or data["unplayed"]:
            print(f"widecheck: FAIL {len(data['errors'])} blocks failed, {len(data['unplayed'])} unplayed; no table is "
                  f"written. First: {(data['errors'] or [{'key': data['unplayed'][0], 'error': 'unplayed'}])[0]}",
                  file=sys.stderr)
            return 1
        rows = deck_table(data)
        missing = [d for d in DECKS if d not in rows]
        if missing:
            print(f"widecheck: FAIL no counted game for decks {', '.join(missing)}; no table is written", file=sys.stderr)
            return 1
        meta = {"commit": a.commit or git("rev-parse", "--short=10", "HEAD"), "seeds": a.seeds,
                "date": time.strftime("%Y-%m-%d", time.gmtime()), "lists": data["lists"]}
        print(deck_page(rows, meta))
        write_daily(rows, meta, a.data, a.page)
        return 0
    # ci: build both sides (or take them from the box cache), play both, compare.
    head, base = git("rev-parse", a.head), git("rev-parse", a.base)
    if not head or not base:
        print(f"widecheck: SKIP cannot resolve {a.head} or {a.base}", file=sys.stderr)
        return 2
    if build_key(head) == build_key(base) and not a.force:
        print("widecheck: QUIET the diff changes nothing the play binary is built from")
        return 0
    deadline = t_start + a.deadline
    jobs = a.jobs or default_jobs()
    os.makedirs(a.cache, exist_ok=True)
    sweep(a.cache)
    try:
        bins = {side: build(sha, a.cache, jobs, a.profile, deadline=deadline) for side, sha in (("base", base), ("head", head))}
    except (RuntimeError, subprocess.CalledProcessError) as e:
        print(f"widecheck: FAIL {e}")
        return 3
    out = tempfile.mkdtemp(prefix="widecheck-", dir=a.cache)
    try:
        # the base gets half of what is left, so a slow base cannot leave the head nothing
        res = {"base": run(bins["base"], os.path.join(out, "base"), "pr", jobs=jobs,
                           deadline=time.time() + (deadline - time.time()) / 2)}
        res["head"] = run(bins["head"], os.path.join(out, "head"), "pr", jobs=jobs, deadline=deadline)
        lines, flags, adv = compare(res["base"], res["head"], bins["head"])
        return report(lines, flags, a.blocking, adv)
    finally:
        shutil.rmtree(out, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
