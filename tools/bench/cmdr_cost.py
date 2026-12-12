"""What each Commander deck costs to pilot, and which cost far more than the median: the `cost` command of
cmdr_pass.py (#4348). Report only: nothing here fails a build.

Each list is played at all four seats, and the mix has four lists, one a seat. One Callgrind run per table
(`gx-bench --cmdr-table turns`) writes a file at each turn; the calls into the trace's own functions split a
turn into the engine (the legal list and the apply) and the policy. The rest is the harness, which copies the
position for the policy: it is in neither. The counts are instructions; a shared machine gives no useful times.
"""

import collections
import glob
import json
import math
import os
import re
import statistics
import subprocess
import tempfile

MARK = "gx_bench::cmdr_set::trace::mark"
PART = re.compile(r"cmdr_set::trace::(list|engine|bot)::<(\d)>")
# A list is flagged when a game or a decision of it costs this many times the median list's.
FLAG = 2.0
FACTORS = (("turns_per_game", "more turns"), ("decisions_per_turn", "more decisions a turn"),
           ("engine_per_decision", "more work a decision"))


def split(lines):
    """Instructions of one Callgrind dump by (part, seat), each part with all it calls."""
    got, names, part, after = collections.Counter(), {}, None, False
    for line in lines:
        if line.startswith(("fn=", "cfn=")):
            m = re.match(r"c?fn=\((\d+)\)(?: (.*))?$", line.rstrip("\n"))
            if not m:
                continue
            if m.group(2):
                names[m.group(1)] = m.group(2)
            if line[0] == "c":
                part = PART.search(names.get(m.group(1), ""))
        elif line.startswith("calls="):
            after = True
        elif after:
            after = False
            if part:
                got[part.group(1), int(part.group(2))] += int(line.split()[1])
    return got


def span_lines(out):
    """The `span` lines of the bench, as dicts of numbers."""
    return [{k: int(v) for k, v in re.findall(r"(\w+)=(\d+)", x)} for x in out.splitlines() if x.startswith("span ")]


def dump_numbers(spans):
    """The number of the dump that holds each span. Dump 1 is the setup; each game's closing mark adds one."""
    out, k, seed = [], 1, None
    for s in spans:
        k += 2 if seed is not None and s["seed"] != seed else 1
        seed = s["seed"]
        out.append(k)
    return out


def command(binary, what, seeds, files, out):
    return ["valgrind", "--tool=callgrind", "--cache-sim=no", "--vgdb=no", f"--dump-before={MARK}",
            f"--callgrind-out-file={out}", binary, "--cmdr-table", what, seeds, *files]


def trace(binary, what, seeds, files, tmp, plays):
    """(spans with their costs, hash of each game) of one table."""
    with tempfile.TemporaryDirectory(prefix="cost", dir=tmp) as d:
        p = subprocess.run(command(binary, what, seeds, files, f"{d}/o"), capture_output=True, text=True,
                           env={"PATH": "/usr/bin:/bin"})
        spans = span_lines(p.stdout)
        if p.returncode or not spans:
            raise RuntimeError((p.stderr or p.stdout).strip()[-300:] or "no span: is the card release linked?")
        for s, k in zip(spans, dump_numbers(spans)):
            with open(f"{d}/o.{k}", encoding="utf-8", errors="replace") as f:
                got = split(f)
            s["dump"] = k
            s["engine"] = [got["list", n] + got["engine", n] for n in range(4)]
            s["bot"] = [got["bot", n] for n in range(4)]
        return spans, plays(p.stdout)


def engine(s):
    return sum(s["engine"])


def figures(spans):
    """One table's figures. The mulligans (turn 0) count as decisions and cost, not as a turn."""
    turns = [s for s in spans if s["turn"]]
    games, n = len({s["seed"] for s in spans}), sum(s["decisions"] for s in spans)
    worst = max(spans, key=engine)
    total, bot = sum(map(engine, spans)), sum(sum(s["bot"]) for s in spans)
    seats = [sum(s["engine"][k] for s in spans) / total for k in range(4)]
    return {"engine_per_game": total / games, "engine_per_decision": total / n, "bot_per_decision": bot / n,
            "engine_per_turn": total / len(turns), "turns_per_game": len(turns) / games,
            "decisions_per_turn": n / len(turns), "one_option": sum(s["single"] for s in spans) / n,
            "by_seat": seats, "worst": worst, "worst_over_median_turn": engine(worst) / statistics.median(map(engine, turns))}


def rank(figs):
    """(medians, lists dearest game first, flagged lists with the factor that is furthest over its median)."""
    mid = {k: statistics.median(f[k] for f in figs.values())
           for k in next(iter(figs.values())) if k not in ("worst", "by_seat")}
    order = sorted(figs, key=lambda k: (-figs[k]["engine_per_game"], k))
    flags = {}
    for k in order:
        f = figs[k]
        if any(f[x] >= FLAG * mid[x] for x in ("engine_per_game", "engine_per_decision")):
            flags[k] = max(FACTORS, key=lambda x: math.log(f[x[0]] / mid[x[0]]))[1]
    return mid, order, flags


def replaced(lists):
    """Cards of each list that stand in for another: DIR/replaced.tsv, `list<TAB>cards` a line, if it is there."""
    path = os.path.join(lists, "replaced.tsv")
    if not os.path.exists(path):
        return {}
    with open(path, encoding="utf-8") as f:
        return {a: int(b) for a, b in (x.split("\t")[:2] for x in f.read().splitlines() if x)}


def table(data):
    """The report of one run's data as text."""
    mix = data["figures"].get("mix")
    figs = {k: f for k, f in data["figures"].items() if k != "mix"}
    mid, order, flags = rank(figs)
    out = [f"commit {data['commit']}, seeds {data['seeds']}, {len(figs)} lists at all four seats. "
           "Instructions; in brackets the multiple of the median list.", "",
           "| List | Replaced | Engine a game | Turns a game | Decisions a turn | Engine a decision | Policy a decision "
           "| One option | Dearest turn (seed:turn, first decision) | Its cost | Permanents, tokens, stack |",
           "|---|--:|--:|--:|--:|--:|--:|--:|---|--:|---|"]
    for k in order + (["mix"] if mix else []):
        f = mix if k == "mix" else figs[k]
        x = {n: f"({f[n] / mid[n]:.2f})" for n in mid}
        w = f["worst"]
        out.append(f"| {k} | {data['replaced'].get(k, '-')} | {f['engine_per_game'] / 1e6:.0f}M {x['engine_per_game']} "
                   f"| {f['turns_per_game']:.1f} {x['turns_per_game']} | {f['decisions_per_turn']:.1f} {x['decisions_per_turn']} "
                   f"| {f['engine_per_decision'] / 1e3:.1f}k {x['engine_per_decision']} "
                   f"| {f['bot_per_decision'] / 1e3:.1f}k {x['bot_per_decision']} | {100 * f['one_option']:.0f}% "
                   f"| {w['seed']}:{w['turn']}, {w['first']} | {engine(w) / 1e6:.0f}M "
                   f"| {w['permanents']}, {w['tokens']}, {w['stack']} |")
    if mix:
        out += ["", "The mix by answering seat: " + ", ".join(f"{100 * x:.0f}%" for x in mix["by_seat"])]
    out += ["", f"Flagged: a game or a decision costs {FLAG:g} times the median list's or more."]
    for k, why in flags.items():
        w = figs[k]["worst"]
        line = f"- {k}: mostly {why}. Its dearest turn is {figs[k]['worst_over_median_turn']:.0f} times its median turn"
        if d := data["dearest"].get(k):
            line += f"; the dearest decision in it is {d['first']}, {engine(d) / 1e6:.1f}M"
        out.append(line + f". Profile: dump {w['dump']} of `{data['commands'][k]}`")
    return "\n".join(out if flags else [*out, "none"])


def against(old, new):
    """One line per list in both runs: the engine's cost a decision over the games that are the same game."""
    out = [f"engine a decision, {old['commit']} -> {new['commit']}"]
    for k in new["spans"]:
        if k not in old["spans"]:
            out.append(f"{k}: not in the earlier run")
            continue
        a, b = old["plays"][k], new["plays"][k]
        same = {s for s in b if a.get(s) == b[s]}

        def cost(run):
            got = [s for s in run["spans"][k] if str(s["seed"]) in same]
            return sum(map(engine, got)) / sum(s["decisions"] for s in got)
        note = f"same games {len(same)}/{len(b)}"
        out.append(f"{k}: {cost(old):,.0f} -> {cost(new):,.0f} ({100 * (cost(new) / cost(old) - 1):+.2f}%), {note}"
                   if same else f"{k}: {note}, nothing to compare")
    return "\n".join(out)


def tables_of(lists, mix):
    """The tables to play: the mix and each list of the directory. A directory without lists ends the run."""
    if not os.path.isdir(lists):
        raise SystemExit(f"cmdr_pass: no directory {lists}. The deck lists are not in the repository: "
                         "ask the orchestrator for their path and pass it with --lists.")
    found = sorted(glob.glob(os.path.join(lists, "*.ids.tsv")))
    if not found:
        raise SystemExit(f"cmdr_pass: {lists} holds no *.ids.tsv list")
    return [("mix", mix)] + [(os.path.basename(p)[: -len(".ids.tsv")], [p]) for p in found]


def run(binary, todo, seeds, commit, names, tmp, pool, plays):
    """Plays every table and returns the run's data."""
    warm = subprocess.run([binary, "--cmdr-table", "0", seeds.split(",")[0], *todo[0][1]], capture_output=True, text=True)
    if warm.returncode:
        raise SystemExit(f"cmdr_pass: {warm.stderr.strip()[-300:]}")
    got = list(pool.map(lambda t: trace(binary, "turns", seeds, t[1], tmp, plays), todo))
    spans = {t[0]: g[0] for t, g in zip(todo, got)}
    figs = {k: figures(s) for k, s in spans.items()}
    flags = rank({k: f for k, f in figs.items() if k != "mix"})[2]
    files = dict(todo)

    def dearest(k):
        w = figs[k]["worst"]
        ds = trace(binary, f"turn:{w['turn']}", str(w["seed"]), files[k], tmp, plays)[0]
        return max((d for d in ds if d["turn"] == w["turn"]), key=engine)
    return {"commit": commit, "seeds": seeds, "replaced": names, "spans": spans, "figures": figs,
            "plays": {t[0]: g[1] for t, g in zip(todo, got)}, "dearest": dict(zip(flags, pool.map(dearest, flags))),
            "commands": {k: " ".join(command(binary, "turns", seeds, files[k], "OUT")) for k in flags}}


def main(args, mix, plays, commit, tmp, pool):
    """The `cost` command; the exit code."""
    todo = tables_of(args.lists, mix)
    if args.only:
        todo = [t for t in todo if t[0] in {"mix", *args.only.split(",")}]
    data = run(args.bin, todo, args.seeds, commit, replaced(args.lists), tmp, pool, plays)
    with open(args.out, "w", encoding="utf-8") as f:
        json.dump(data, f)
    print(table(data))
    if args.against:
        with open(args.against, encoding="utf-8") as f:
            print("\n" + against(json.load(f), json.loads(json.dumps(data))))
    return 0
