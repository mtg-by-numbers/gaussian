#!/usr/bin/env python3
"""The fast, wide check (#4348): real Commander games of the 12 precons that are at least 95% supported, played
by `play` (gx-bench) under `perf stat -e instructions:u`, head against base. Report-only for now: it prints
what moved and the flags; `--blocking` (not yet used by CI) makes a flag exit 1.

  python3 -I tools/bench/widecheck.py run --bin PLAY --out DIR [--corpus pr|daily] [--seeds N] [--jobs N]
  python3 -I tools/bench/widecheck.py compare BASE_DIR HEAD_DIR [--blocking]
  python3 -I tools/bench/widecheck.py ci --base SHA [--jobs N] [--blocking]
  python3 -I tools/bench/widecheck.py daily --bin PLAY --out DIR [--seeds N] [--data FILE] [--page FILE]
  python3 -I tools/bench/widecheck.py replay KEY --bin PLAY [--callgrind]

The pull request corpus (`pr`) is 300 games at fixed seeds: each deck as a mirror table (one deck at all four
seats, `hbot`) for 16 seeds, six fixed mixed pods in four seat orders for 4 seeds, and each deck's mirror once
more with a search seat (tree, 16 simulations) at seat 0. Each game is its own process, and its count is that
process's user instructions less those of the same table stopped before its first decision (`cap = 0`): the
card pool, the deck links and the deal are taken out, so the figure is the game's own, exact to about 1,000
instructions in 160 million. That setup is printed as its own line.

Comparing two runs: a game whose play hash is equal on both sides compares instructions; a game whose play
changed compares instructions per decision (scaled to the base's decisions, so it adds to the totals). Flags:
the corpus total over +2%, a deck (its mirror games) over +10%, one game over +25% with an equal hash.

`daily` plays the mirror tables only, in blocks of seeds per process, and writes the per-deck table: per
decision, per turn and per game as multiples of the median deck, with an outlier flag (robust z of the log
over the decks, median and 1.4826 x MAD, at |z| > 3.5).

The deck lists are committed Oracle id lists (no card names): eight in crates/gx-bench/tests/m1/, the other
four in tools/bench/widecheck/. The card data is GX_ORACLE_DIR, as for `play`. With no perf, no binary or no
card data the run says so and exits 2: never a silent pass.
"""

import argparse
import hashlib
import json
import os
import shutil
import statistics
import subprocess
import sys
import tempfile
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
TOTAL, DECK, GAME = 0.02, 0.10, 0.25  # the flag lines: corpus, deck, one game with an equal hash
Z_FLAG = 3.5
BROKEN = ("error", "panic")
DAILY_HOUR = 8  # UTC: opsd's morning bench slot
# What the play binary is built from: a change outside these cannot change a count.
BUILD_INPUTS = ("crates", "Cargo.toml", "Cargo.lock", "rust-toolchain.toml", ".cargo", "tools/gen", "alloc")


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


def play_one(binary, it, work, env):
    """Runs one item; returns (item, instructions, rows, summary, error)."""
    name = hashlib.sha1(it["key"].encode()).hexdigest()[:12]
    rf, out = os.path.join(work, name + ".toml"), name + ".jsonl"
    with open(rf, "w") as f:
        f.write(runfile(it, out))
    p = subprocess.run(["perf", "stat", "-x,", "-e", "instructions:u", "--", binary, rf, "--workers", "1"],
                       cwd=work, env=env, capture_output=True, text=True)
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


def split_out(binary, games, setup, work, env, jobs):
    """A block's game that hit a cap, stalled or broke is replayed alone and taken out of the block's count and
    rows (kept under `out`): one loop to the decision cap costs as much as a hundred games and would swamp its
    deck's figures."""
    todo = [(g, game(g["table"], g["decks"], g["order"], r["seed"], g["seat0"], g["group"]))
            for g in games if len(g["rows"]) > 1 and g["instr"] is not None
            for r in g["rows"] if r["outcome"] != "ended"]
    with ThreadPoolExecutor(jobs) as ex:
        done = list(ex.map(lambda t: play_one(binary, t[1], work, env), todo))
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


def run(binary, out, name="pr", seeds=None, jobs=None, log=print):
    """Plays a corpus with `binary`; writes and returns OUT/widecheck.json."""
    os.makedirs(out, exist_ok=True)
    work = os.path.join(out, "work")
    os.makedirs(work, exist_ok=True)
    env = play_env(os.path.join(out, "decks"))
    digest = lists_dir(env["GX_DECKS_DIR"])
    items = corpus(name, seeds)
    todo = setup_items(items) + items
    jobs = jobs or default_jobs()
    t0 = time.time()
    # A new build lowers the card release into the box's lowered cache on its first run (keyed by the lowering
    # sources); processes that start cold all pay for it. One stand-in table's setup first, alone, warms it.
    warm = next((s for s in todo if s.get("cap") == 0 and "087" in s["decks"]), todo[0])  # 087 has stand-ins
    play_one(binary, dict(warm, key="warm/" + warm["key"]), work, env)
    with ThreadPoolExecutor(jobs) as ex:
        done = list(ex.map(lambda it: play_one(binary, it, work, env), todo))
    setup, games, errors, standins = {}, [], [], {}
    for it, ir, rows, summ, err in done:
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
    split_out(binary, games, setup, work, env, jobs)
    data = {"version": 1, "corpus": name, "binary": os.path.abspath(binary), "lists": digest, "jobs": jobs,
            "wall_s": round(time.time() - t0, 1), "setup": {"/".join(k): v for k, v in sorted(setup.items())},
            "standins": dict(sorted(standins.items())), "games": games, "errors": errors}
    with open(os.path.join(out, "widecheck.json"), "w") as f:
        json.dump(data, f, indent=0)
    shutil.rmtree(work, ignore_errors=True)
    log(f"widecheck: {len(games)} processes, {sum(len(g['rows']) for g in games)} games, "
        f"{len(errors)} errors, {data['wall_s']} s on {jobs} jobs")
    return data


def per_game(data):
    """key -> (instructions, decisions, hash, item) for single-game items with a count."""
    out = {}
    for g in data["games"]:
        if len(g["rows"]) == 1 and g.get("instr") is not None:
            r = g["rows"][0]
            out[g["key"]] = (g["instr"], r["decisions"], r["hash"], g)
    return out


def pct(r):
    return f"{(r - 1) * 100:+.2f}%"


def compare(base, head, binary="PLAY"):
    """(lines, flags) of head against base."""
    b, h = per_game(base), per_game(head)
    lines, flags, moved = [], [], []
    tot_b = tot_h = 0.0
    decks = {}
    changed = 0
    for key in sorted(b.keys() & h.keys()):
        (bi, bd, bh, g), (hi, hd, hh, _) = b[key], h[key]
        same = bh == hh
        changed += not same
        r = hi / bi if same else (hi / max(hd, 1)) / (bi / max(bd, 1))
        tot_b += bi
        tot_h += bi * r
        if g["group"] == "mirror":
            acc = decks.setdefault(g["decks"][0], [0.0, 0.0])
            acc[0] += bi
            acc[1] += bi * r
        moved.append((r, key, same, g))
        if same and r > 1 + GAME:
            flags.append(f"game {key} {pct(r)} with the same play (over +{GAME:.0%})")
        if h[key][3]["rows"][0]["outcome"] in BROKEN and g["rows"][0]["outcome"] not in BROKEN:
            flags.append(f"broken {key} now ends in {h[key][3]['rows'][0]['outcome']} (base: {g['rows'][0]['outcome']})")
    gone = sorted(b.keys() - h.keys())
    if not tot_b:
        return ["widecheck: no game was played on both sides: nothing compared"], ["nothing compared"]
    total = tot_h / tot_b
    lines.append(f"widecheck: corpus {pct(total)} over {len(moved)} games ({changed} with changed play, compared per "
                 f"decision); {len(gone)} base games missing from head")
    if total > 1 + TOTAL:
        flags.insert(0, f"corpus total {pct(total)} (over +{TOTAL:.0%})")
    for d, (x, y) in sorted(decks.items(), key=lambda kv: -kv[1][1] / kv[1][0]):
        lines.append(f"  deck {d}: {pct(y / x)}")
        if y / x > 1 + DECK:
            flags.append(f"deck {d} {pct(y / x)} (over +{DECK:.0%})")
    both = base.get("setup", {}).keys() & head.get("setup", {}).keys()
    if both:
        sb, sh = sum(base["setup"][k] for k in both), sum(head["setup"][k] for k in both)
        lines.append(f"  setup (card pool, links, deal; not in the totals): {pct(sh / sb)}")
    lines.append("  worst 10 games (replay and profile with the command on each line):")
    for r, key, same, g in sorted(moved, key=lambda t: -t[0])[:10]:
        lines.append(f"    {key} {pct(r)} {'same play' if same else 'play changed, per decision'}: "
                     f"python3 -I tools/bench/widecheck.py replay {key} --bin {binary} [--callgrind]")
    for key in gone[:10]:
        lines.append(f"  missing in head: {key}")
    for e in head.get("errors", [])[:10]:
        flags.append(f"error {e['key']}: {e['error'][-160:]}")
    return lines, flags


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
    """Per deck: games, turns, decisions, instructions per decision / turn / game; x median and robust z."""
    acc = {}
    for g in data["games"]:
        if g["group"] != "mirror" or g.get("instr") is None:
            continue
        a = acc.setdefault(g["decks"][0], {"games": 0, "turns": 0, "decisions": 0, "instr": 0, "capped": 0, "broken": 0})
        ended = [r for r in g["rows"] if r["outcome"] == "ended"]
        if len(ended) < len(g["rows"]):
            continue  # a single game that did not end: counted below, never in the figures
        a["games"] += len(ended)
        a["turns"] += sum(r["turns"] for r in ended)
        a["decisions"] += sum(r["decisions"] for r in ended)
        a["instr"] += g["instr"]
    for g in data["games"]:
        if g["group"] == "mirror" and g["decks"][0] in acc:
            a = acc[g["decks"][0]]
            for r in g.get("out", []) + [r for r in g["rows"] if r["outcome"] != "ended"]:
                a["broken" if r["outcome"] in BROKEN else "capped"] += 1
    rows = {}
    for d, a in sorted(acc.items()):
        rows[d] = dict(a, standins=data.get("standins", {}).get(d), per_decision=a["instr"] / max(a["decisions"], 1),
                       per_turn=a["instr"] / max(a["turns"], 1), per_game=a["instr"] / max(a["games"], 1),
                       decisions_per_turn=a["decisions"] / max(a["turns"], 1), turns_per_game=a["turns"] / max(a["games"], 1))
    for f in ("per_decision", "per_turn", "per_game", "decisions_per_turn", "turns_per_game"):
        vals = {d: r[f] for d, r in rows.items()}
        med = statistics.median(vals.values()) if vals else 1
        z = robust(vals)
        for d in rows:
            rows[d][f + "_x"] = vals[d] / med
            rows[d][f + "_z"] = z.get(d, 0.0)
    for d, r in rows.items():
        r["flag"] = abs(r["per_game_z"]) > Z_FLAG or abs(r["per_decision_z"]) > Z_FLAG
        # which factor drives the flag: more turns, more decisions per turn, or more cost per decision
        r["driver"] = max(("turns per game", "turns_per_game_z"), ("decisions per turn", "decisions_per_turn_z"),
                          ("cost per decision", "per_decision_z"), key=lambda t: abs(r[t[1]]))[0]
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


def due(data_file, now, hour=DAILY_HOUR):
    """Whether the day's table is due at `now` (a UTC struct_time): 08:00 UTC has passed and the data file has
    no run of this date. The pins workflow runs often (every two hours, and opsd's 00:00, 08:00 and 16:00
    dispatches); this keeps it to the first run after 08:00, and a missed slot is caught by the next run."""
    if now.tm_hour < hour:
        return False
    today = time.strftime("%Y-%m-%d", now)
    try:
        with open(data_file) as f:
            runs = json.load(f).get("runs", [])
    except FileNotFoundError:
        runs = []
    return all(r.get("date") != today for r in runs)


def git(*a, cwd=ROOT):
    p = subprocess.run(["git", "-C", cwd, *a], capture_output=True, text=True)
    return p.stdout.strip() if p.returncode == 0 else ""


def build_key(sha):
    """A digest of the tree objects the play binary is built from at `sha`."""
    return hashlib.sha256("".join(f"{p}={git('rev-parse', f'{sha}:{p}')};" for p in BUILD_INPUTS).encode()).hexdigest()[:20]


def build(sha, cache, jobs, profile="fast", log=print):
    """A play binary built at `sha` in `profile`, from the box cache keyed by build_key and the profile.

    `fast` (no LTO, 16 units) builds in about a minute where `release` (fat LTO) takes six: two release builds do
    not fit a 10-minute job. Both sides use the same profile and only their ratio is read, never a fast count
    on its own (runs/README.md)."""
    key = f"{build_key(sha)}-{profile}"
    dest = os.path.join(cache, "bin", key, "play")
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
        p = subprocess.run(["cargo", "build", "-q", "--profile", profile, "-p", "gx-bench", "--bin", "play"], cwd=src, env=env)
        if p.returncode:
            raise RuntimeError(f"cargo build at {sha[:10]} failed (exit {p.returncode})")
        os.makedirs(os.path.dirname(dest), exist_ok=True)
        shutil.copy2(os.path.join(target, profile, "play"), dest + ".tmp")
        os.replace(dest + ".tmp", dest)
        log(f"widecheck: built play at {sha[:10]} ({profile}) in {time.time() - t0:.0f} s ({key})")
    finally:
        shutil.rmtree(work, ignore_errors=True)
    prune(os.path.join(cache, "bin"))
    return dest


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


def report(lines, flags, blocking, most=12):
    for line in lines:
        print(line)
    games = [f for f in flags if f.startswith("game ")]  # the rest (corpus, decks, broken games, errors) all print
    for f in [f for f in flags if not f.startswith("game ")] + games[:most]:
        print(f"widecheck: FLAG {f}")
    if len(games) > most:
        print(f"widecheck: FLAG and {len(games) - most} more games over +{GAME:.0%} with the same play")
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
    dl = sub.add_parser("daily")
    dl.add_argument("--bin", required=True)
    dl.add_argument("--out", required=True)
    dl.add_argument("--seeds", type=int, default=1280)
    dl.add_argument("--jobs", type=int)
    dl.add_argument("--data")
    dl.add_argument("--page")
    dl.add_argument("--commit", default="")
    du = sub.add_parser("due", help="print 1 when the day's table is due (no run today, 08:00 UTC passed), else 0")
    du.add_argument("--data", required=True)
    rp = sub.add_parser("replay")
    rp.add_argument("key")
    rp.add_argument("--bin", required=True)
    rp.add_argument("--callgrind", action="store_true")
    a = ap.parse_args(argv)

    if a.cmd == "compare":
        with open(os.path.join(a.base, "widecheck.json")) as f:
            base = json.load(f)
        with open(os.path.join(a.head, "widecheck.json")) as f:
            head = json.load(f)
        return report(*compare(base, head, head.get("binary", "PLAY")), a.blocking)
    if a.cmd == "due":
        print(int(due(a.data, time.gmtime())))
        return 0
    why = preconditions(getattr(a, "bin", None))
    if why:
        print(f"widecheck: SKIP {why}. Nothing was measured.", file=sys.stderr)
        return 2
    if a.cmd == "run":
        run(a.bin, a.out, a.corpus, a.seeds, a.jobs)
        return 0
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
        data = run(a.bin, a.out, "daily", a.seeds, a.jobs)
        if data["errors"]:
            print(f"widecheck: {len(data['errors'])} blocks failed: {data['errors'][0]}", file=sys.stderr)
            return 1
        rows = deck_table(data)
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
    jobs = a.jobs or default_jobs()
    os.makedirs(a.cache, exist_ok=True)
    bins = {side: build(sha, a.cache, jobs, a.profile) for side, sha in (("base", base), ("head", head))}
    out = tempfile.mkdtemp(prefix="widecheck-", dir=a.cache)
    try:
        res = {side: run(b, os.path.join(out, side), "pr", jobs=jobs) for side, b in bins.items()}
        return report(*compare(res["base"], res["head"], bins["head"]), a.blocking)
    finally:
        shutil.rmtree(out, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
