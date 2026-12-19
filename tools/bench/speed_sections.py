"""The sections of docs/bench/README.md that page.py lays out: the stat tiles, the four-seat Commander
and search sections, and the history of the bot's baselines.

Split out of page.py so the page generator stays small. Every function takes page.py's helpers as
arguments (`image`, `chart`, `ratio_words`, `short_num`, `num`, `load`) so this module imports nothing
from page.py, which also runs as `__main__`. Every printed number is a loaded JSON value (or arithmetic
on one), so `page.py --numbers` traces it to its source; nothing is typed in here.
"""
import json
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import charts  # noqa: E402
import figures  # noqa: E402
import manifest  # noqa: E402
import notes  # noqa: E402

DECISION = ("real_cmdr_game", 4)
WHOLE = ("real_cmdr_whole", 4)
SIM = ("search_sim_cmdr_d8_mark", 4)
DEPTHS = (0, 8, 32)
BUDGETS = (100, 1000)
SIM_FILE = "docs/hld/spec/bench-search-sim.json"
CMDR_WAIT = "Commander roots: waiting for the bot's first measurement."
WAITING = "waiting"
WAIT_LINE = "One whole Commander game: waiting for the bot's first measurement."
ANCHOR = "what-does-a-four-seat-commander-game-cost"
OWN_POD = "dirac (own pod)"
GATE_ROWS = os.path.join(os.path.dirname(os.path.abspath(__file__)), "gate-rows.json")
RELEASE = "release profile"
# The two rows whose symbols the page charts, and how many bars a chart draws (the bot lists ten a row).
SYMBOLS = (("transition", 4), ("search_mark", 4))
SHOWN = 10
# The steps of notes.METHOD's "How a number is taken" table that the re-make block quotes, in order.
REMAKE = ("run the suite", "one bench", "head against a base", "re-render the pages", "build the site")
# The moved-since threshold, stated: a row has to move more than this much to be drawn or named.
MOVED = manifest.stated(2, "tools/bench/speed_sections.py", "the moved-since threshold")
HISTORY_ABOUT = (
    "The bot's baselines, oldest first: the commit and date each was measured at, its build, and the rows it "
    "published in Callgrind instructions per unit. Every number here is already in "
    "docs/hld/spec/bench-baseline.json or docs/hld/spec/bench-reference.json; tools/bench/page.py appends the "
    "baseline it is rendering and writes this file, so nobody edits it by hand.")


def _inst(rows, key):
    r = rows.get(key)
    return r.get("instructions") if r else None


def dirac_pod(ref):
    """dirac's Commander reference row (id gate_edh4), or None. Its Callgrind field is null, so its
    hardware-counter figure is the number on file."""
    for r in ref.get("rows", []):
        if r.get("id") == "gate_edh4" and r.get("engine") == "dirac":
            return r
    return None


def _dirac_value(row):
    if row is None:
        return None
    return row["callgrind"] if row.get("callgrind") is not None else row.get("perf")


# the Commander decision row sets gaussian's decks, counter and unit against dirac's (see the fold below the chart)
UNLIKE = " (not like for like: other decks, counter and unit)"


def commander_section(rows, ref, image, chart, ratio_words, desc, num):
    """Markdown lines of the Commander section; [] when the decision row is not measured."""
    g = _inst(rows, DECISION)
    if g is None:
        return []
    d = _dirac_value(dirac_pod(ref))
    out = ["## What does a four-seat Commander game cost?", ""]
    vs = ratio_words(g, [("dirac", d)]) + UNLIKE if d is not None else ""
    verdict = f"**gaussian plays one Commander decision, four seats, in {num(g)} instructions"
    out += [verdict + (f": {vs}." if vs else ".") + "**", ""]
    out += chart("One Commander decision, four seats", ["gaussian", OWN_POD], [g, d]) + [""]
    whole = _inst(rows, WHOLE)
    if whole is None:
        out += [WAIT_LINE, ""]
    else:
        out += chart("One whole Commander game", ["gaussian"], [whole]) + [""]
    out += ["<details>", "<summary>How it is measured: the Commander game, four seats</summary>", "",
            f"{desc} gaussian's count is Callgrind instructions per posed decision. dirac's row is only partly like for "
            "like: it plays its own Commander decks, its figure is the hardware counter over a whole transition "
            "(one transition spans the elided decisions up to the next posed one), and it is not re-taken here.",
            "", "</details>", ""]
    return out


def tiles_items(rows, v, vs, dpg, ref, ratio_words, short_num, num):
    """The five tiles: Commander decision, Commander search sim, one real game, try a move, one whole
    Commander game. `v` is the at-a-glance values by question, `vs` its ratio phrase for a value dict."""
    trymove, game = v["Try one move, take it back"], v["One real game, same decks"]
    g = _inst(rows, DECISION)
    d = _dirac_value(dirac_pod(ref))
    cmdr = (f"{g:,.0f}" if g is not None else WAITING,
            ratio_words(g, [("dirac", d)]) + UNLIKE if g is not None and d is not None else "")
    sim = _inst(rows, SIM)
    whole = _inst(rows, WHOLE)
    return [
        ("One Commander decision", cmdr[0], "instructions, four seats", cmdr[1], ANCHOR),
        ("Commander search sim, depth 8", short_num(sim) if sim is not None else WAITING,
         "instructions, four-seat roots", "" if sim is not None else "waiting for the first measurement", ANCHOR),
        ("One whole game", short_num(game["gaussian"]), "instructions, same real decks", vs(game),
         "what-does-a-whole-game-cost"),
        ("Try a move, take it back", f"{trymove['gaussian']:,.0f}", "instructions, by undo", vs(trymove),
         "what-does-trying-a-move-cost"),
        ("One whole Commander game", short_num(whole) if whole is not None else WAITING,
         "instructions, four seats", "" if whole is not None else "waiting for the first measurement", ANCHOR),
    ]


SEARCH = ("search_tree_cmdr_s100", 4)
STALE = "**stale**"


def measure_table(doc, rows, ref, num, short_num):
    """Markdown lines of "What we measure": one row per kind of number, what it is now, when and by whom
    it was taken, and the command that re-makes it. The bot's rows come from the baseline being rendered;
    the hand-run rows quote notes.py and say they are stale."""
    taken = f"`{str(doc['commit'])[:10]}`, {doc.get('date') or 'undated'}, by the pins bot"
    gate = gated_rows(doc)
    measured = [r for r in doc.get("results") or [] if r.get("instructions") is not None]
    zero = [r for r in measured if r.get("allocs") == 0]
    cmdr, whole = _inst(rows, DECISION), _inst(rows, WHOLE)
    s100, sim = _inst(rows, SEARCH), _inst(rows, SIM)
    tol = (doc.get("gate") or {}).get("tolerance_pct")
    fails = f" (a row more than {tol:.0f}% over the baseline fails the gate)" if tol is not None else ""
    instr = (f"{len(gate)} rows gated{fails}; {num(cmdr)} per Commander decision (`real_cmdr_game@4`), "
             f"{short_num(whole) if whole else WAITING} per whole Commander game ([how they moved](#how-has-it-moved))"
             if cmdr is not None else f"{len(gate)} rows gated{fails}")
    allocs = (f"none on {len(zero)} of the {len(measured)} rows measured" if len(zero) == len(measured)
              else f"none on {len(zero)} of the {len(measured)} rows measured; the others allocate")
    search = WAITING if s100 is None or sim is None else (
        f"{short_num(s100)} per searched Commander decision at 100 simulations (`search_tree_cmdr_s100@4`); "
        f"{short_num(sim)} per simulation at depth 8 from a Commander root")
    engines = (f"dirac and gorge at gorge `{str(ref['commit'])[:10]}`, {notes.REFERENCE_TAKEN}, {STALE}; cantrip at "
               f"`{notes.ENGINES_AT['cantrip']}` and mtg-kernel at `{notes.ENGINES_AT['mtg-kernel']}`, {notes.ENGINES_AT['date']}, "
               "instructions only; [every engine-to-engine number](#every-engine-to-engine-number)")
    return ["## What we measure", "",
            "Five kinds of number, each with the commit it was taken at. The pins bot re-takes the first three as "
            "main moves; the last two were run by hand, and each stale one is marked.", "",
            "| Measure | Now | Taken | Re-make |", "|---|---|---|---|",
            f"| Instructions per unit of work, Callgrind | {instr} | {taken} | `python3 tools/bench/regress.py` |",
            f"| Heap allocations per unit | {allocs} | {taken} | `python3 tools/bench/run.py` (each row's `allocs`) |",
            f"| Search, instructions | {search} | {taken} | "
            f"`python3 tools/bench/run.py --only {SEARCH[0]}@{SEARCH[1]},{SIM[0]}@{SIM[1]}` |",
            f"| Wall time per game | {notes.WALL_NOW} | by hand on a quiet box; {STALE} | "
            f"{notes.WALL_REMAKE} |",
            f"| Other engines | {engines} | by hand | dirac and gorge: not reproducible from this repository; cantrip: "
            "`tools/xengine/third-party/headtohead.sh`; mtg-kernel: [how it was run](#how-does-gaussian-compare-with-cantrip-and-mtg-kernel) |", ""]


def _sim_row(rows, depth, child, cmdr=False, auto=False):
    name = f"search_sim_{'cmdr_' if cmdr else ''}d{depth}_{child}{'_autopay' if auto else ''}"
    return _inst(rows, (name, 4))


def dirac_sim(sim, depth):
    """dirac's fork sim at `depth` from bench-search-sim.json: Callgrind, plain roots, fixed policy, every
    decision posed (the figure the one-sim chart has always used); None when absent."""
    for r in (sim or {}).get("rows", []):
        if (r["engine"] == "dirac" and r["child"] == "fork" and r["depth"] == depth and r["counter"] == "callgrind"
                and r["policy"] == "fixed" and r["format"] == "plain" and r.get("elision", "none") != "default"):
            return r["instructions"]
    return None


FLOW_IMAGE = ("![One search sim: from the root decision make a child (mark, or fork), apply the action, roll out D "
              "decisions, read the leaf, roll back or discard, then the next sim](img/flow-search-sim.svg)")


def search_section(rows, sim, image, ratio_words, num):
    """Markdown lines of the four-seat search section; [] when the plain depth-8 mark sim is not measured."""
    plain8 = _sim_row(rows, 8, "mark")
    if plain8 is None:
        return []
    cmdr8 = _sim_row(rows, 8, "mark", cmdr=True)
    d8 = dirac_sim(sim, 8)
    out = ["## What does a search cost on four seats?", ""]
    if cmdr8 is not None:
        vs = ratio_words(cmdr8, [("plain roots", plain8)])
        out += [f"**gaussian's depth-8 mark sim costs {num(cmdr8)} instructions on Commander roots against "
                f"{num(plain8)} on plain roots" + (f": {vs}." if vs else ".") + "**", ""]
    else:
        vs = ratio_words(plain8, [("dirac's fork sim", d8)]) if d8 is not None else ""
        out += [f"**gaussian's depth-8 mark sim costs {num(plain8)} instructions on plain roots"
                + (f": {vs}." if vs else ".") + "**", ""]
    out += ["A search explores moves without playing them. One search sim makes a child of the root, applies one action, "
            "plays D decisions on, reads the leaf and throws the child away.", ""] + [FLOW_IMAGE, ""]
    # Chart C: one sim by rollout depth
    series = {"gaussian mark": [_sim_row(rows, d, "mark") for d in DEPTHS],
              "gaussian fork": [_sim_row(rows, d, "fork") for d in DEPTHS],
              "gaussian mark, Commander": [_sim_row(rows, d, "mark", cmdr=True) for d in DEPTHS],
              "gaussian fork, Commander": [_sim_row(rows, d, "fork", cmdr=True) for d in DEPTHS],
              "dirac fork": [dirac_sim(sim, d) for d in DEPTHS]}
    series = {k: v for k, v in series.items() if any(x is not None for x in v)}
    title = "One search sim by rollout depth"
    labels = [f"D = {d}" for d in DEPTHS]
    out += image(title, charts.trend(title, "instructions", labels, series, log=True),
                 f"{title}: " + "; ".join(f"{k} at D = {DEPTHS[max(i for i, x in enumerate(v) if x is not None)]} "
                                          f"{num([x for x in v if x is not None][-1])}" for k, v in series.items())) + [""]
    if cmdr8 is None:
        out += [CMDR_WAIT, ""]
    # Chart D: one searched decision at a budget
    engines = ["gaussian"] + (["gaussian, Commander"] if cmdr8 is not None else []) + (["dirac"] if d8 is not None else [])
    per = {"gaussian": plain8, "gaussian, Commander": cmdr8, "dirac": d8}
    groups = []
    for b in BUDGETS:
        n = manifest.stated(b, SIM_FILE, "sims in a stated search budget")
        groups.append((f"{n:,} sims", {e: manifest.derived(n * per[e], n, per[e]) for e in engines}))
    title = "One searched decision at a budget, depth 8"
    out += image(title, charts.grouped_bars(title, "instructions", groups, engines, log=True),
                 f"{title}: " + "; ".join(f"{g} " + ", ".join(f"{e} {num(v[e])}" for e in engines)
                                          for g, v in groups)) + [""]
    # Chart E: explicit against automatic payment, in a closed fold
    pay = [(f"D = {d}", {"explicit": _sim_row(rows, d, "mark"), "automatic": _sim_row(rows, d, "mark", auto=True)})
           for d in DEPTHS]
    title = "Explicit payment against automatic, mark child"
    out += ["<details>", "<summary>How it is measured: roots, depth, payment</summary>", ""]
    out += image(title, charts.grouped_bars(title, "instructions", pay, ["explicit", "automatic"], log=True),
                 f"{title}: " + "; ".join(f"{g} " + ", ".join(f"{e} {num(v[e])}" for e in v) for g, v in pay)) + [""]
    out += ["Plain roots are the two-deck real game; Commander roots are the four-seat Commander game. Explicit payment "
            "poses one decision per mana ability; automatic payment lets the engine pay itself.", "", "</details>", ""]
    return out


def history(doc, ref, path, read=manifest.load):
    """The bot's baselines, oldest first: {commit, date, build, rows}. Read from `path` (through `read`,
    so page.py passes its own `load` and every number carries the baseline's commit), or seeded while
    the file does not exist yet from bench-reference.json's release-profile baselines that keep their
    rows (the earlier baselines predate the release profile, so their rows do not compare). The
    baseline being published is appended when it is not the last entry. Pure: writes nothing."""
    if os.path.exists(path):
        hist = list(read(path).get("baselines") or [])
    else:
        hist = [{"commit": h["commit"], "date": h.get("date"), "build": h.get("build"), "rows": dict(h["rows"])}
                for h in (ref.get("history") or {}).get("baselines") or []
                if (h.get("build") or "").startswith(RELEASE) and h.get("rows")]
    if not hist or str(hist[-1]["commit"]) != str(doc["commit"]):
        hist.append({"commit": doc["commit"], "date": doc.get("date"), "build": doc.get("build"),
                     "rows": {f"{r['bench']}@{r['seats']}": r["instructions"] for r in doc.get("results") or []}})
    return hist


def _gate():
    """The gated rows tools/bench/gate-rows.json adds to the baseline's own (read only)."""
    with open(GATE_ROWS, encoding="utf-8") as f:
        return list(json.load(f)["rows"])


def gated_rows(doc=None):
    """Every row `bench-regress` gates, as tools/bench/regress.py merges them: the baseline's `gate.rows`,
    then the rows of tools/bench/gate-rows.json it lacks."""
    own = [str(k) for k in ((doc or {}).get("gate") or {}).get("rows") or []]
    return own + [k for k in _gate() if k not in own]


def _ir(v):
    """One row's count as printed in the fold: thousands separators and one decimal, or a dash for a
    baseline that did not measure the row."""
    return "\u2013" if v is None else f"{v:,.1f}"


def _first_last(hist, key):
    """A row's count in the first baseline that measured it and in the newest, or None."""
    got = [h["rows"][key] for h in hist if (h.get("rows") or {}).get(key) is not None]
    return (got[0], got[-1]) if len(got) > 1 and got[0] else None


def history_verdict(hist, gate):
    """The bold line over the history: how many gated rows fell since the first baseline, and the one
    that fell most, as a share of its first count. Empty when no gated row was measured twice."""
    moves = {k: fl for k in gate for fl in [_first_last(hist, k)] if fl}
    if not moves:
        return ""
    fell = [k for k, (a, b) in moves.items() if b < a]
    rose = [k for k, (a, b) in moves.items() if b > a]
    best = min(moves, key=lambda k: moves[k][1] / moves[k][0])
    share = 100 * moves[best][1] / moves[best][0]
    first = hist[0]
    line = (f"**Since `{str(first['commit'])[:7]}` ({str(first.get('date') or 'undated')[:10]}), {len(fell)} of the "
            f"{len(moves)} gated rows cost fewer instructions and "
            + (f"{len(rose)} cost more" if rose else "none costs more")
            + (f"; `{best}` fell most, to {share:.1f}% of its first count.**" if fell else ".**"))
    return line


def history_section(hist, image, doc=None):
    """Markdown lines of "How has it moved?": a verdict over the window, the gated rows over the bot's
    baselines as a share of the first, what moved since the previous baseline, and every baseline in a
    closed fold. [] until two baselines have been published (there is nothing to compare)."""
    if len(hist) < 2:
        return []
    gate = gated_rows(doc)
    rows = [k for k in gate if all(k in (h.get("rows") or {}) for h in hist)]
    labels = [str(h["commit"])[:7] for h in hist]
    tol = ((doc or {}).get("gate") or {}).get("tolerance_pct")
    out = ["## How has it moved?", ""]
    verdict = history_verdict(hist, gate)
    out += [verdict, ""] if verdict else []
    out += ["The pins bot re-measures the whole suite once main has changed a path the bench builds and the baseline "
            "is at least four hours old, and publishes the result as the next baseline; each baseline keeps the rows "
            "it measured. The rows charted are the gated ones every baseline measured: `bench-regress` fails main's "
            "two-hourly full gate when one is more than " + (f"{tol:.0f}% " if tol is not None else "its tolerance ") + "over the baseline, and "
            "an author runs the same check (`tools/gate.sh --group bench`) before labelling a pull request "
            "`benched=true`. Each line is a share of the first release-profile baseline; a dash in the fold is a row "
            "that baseline did not measure.", ""]
    if rows:
        base = {k: hist[0]["rows"][k] for k in rows}
        series = {k: [round(100 * h["rows"][k] / base[k], 1) for h in hist] for k in rows}
        title = "Gated rows over the bot's baselines, first release baseline = 100"
        out += image(title, charts.trend(title, "percent of the first release baseline", labels, series, log=False),
                     f"{title}: " + "; ".join(f"{k} {vs[0]:.0f} to {vs[-1]:.1f}" for k, vs in series.items())) + [""]
    prev, now = hist[-2], hist[-1]
    tag = str(prev["commit"])[:7]
    old_rows, new_rows = prev.get("rows") or {}, now.get("rows") or {}
    moved = []
    for k in [k for k in gate if k in old_rows and k in new_rows]:
        old, new = old_rows[k], new_rows[k]
        if old and new is not None:
            pct = 100 * (new - old) / old
            if abs(pct) > MOVED:
                moved.append((k, pct))
    moved.sort(key=lambda m: m[1])  # the biggest drop (the most improvement) first
    out += [f"Change against the previous baseline, `{tag}`, on each gated row more than {MOVED:.0f}% away from it: "
            "Callgrind `Ir`, so a positive change is more instructions, which is worse.", ""]
    if moved:
        title = "Moved since the previous baseline"
        out += image(title, charts.delta_bars(title, moved),
                     f"{title} (`{tag}`): " + ", ".join(f"{k} {p:+.1f}%" for k, p in moved)) + [""]
    else:
        out += [f"No row moved more than {MOVED:.0f}% since `{tag}`.", ""]
    out += ["<details>", "<summary>Full numbers: every baseline</summary>", "",
            "| Commit | Date | " + " | ".join(f"`{k}`" for k in gate) + " |",
            "|---|---|" + "---:|" * len(gate)]
    for h in hist:
        got = h.get("rows") or {}
        out.append(f"| `{str(h['commit'])[:10]}` | {h.get('date') or 'not recorded'} | "
                   + " | ".join(_ir(got.get(k)) for k in gate) + " |")
    out += ["", "</details>", ""]
    return out


def short_symbols(names):
    """Each symbol's own name: its last `::` segment. A name that two of them share keeps one parent
    segment more, until every name in the list is distinct; two identical symbols keep the full name."""
    parts = [n.split("::") for n in names]
    depth = [1] * len(names)
    while True:
        shorts = ["::".join(p[-d:]) for p, d in zip(parts, depth)]
        shared = {s for s in shorts if shorts.count(s) > 1}
        grown = [i for i, s in enumerate(shorts) if s in shared and depth[i] < len(parts[i])]
        if not grown:
            return shorts
        for i in grown:
            depth[i] += 1


def symbols_section(doc, image):
    """Markdown lines of "Where do the instructions go?": for each of SYMBOLS the SHOWN largest symbols
    by share of the row, one bar each, a verdict naming the largest of each, and every listed symbol in
    a closed fold. [] when the baseline lists no symbols for a row it also measured."""
    totals = {(r["bench"], r["seats"]): r.get("instructions") for r in doc.get("results") or []}
    top = doc.get("top") or {}
    out = ["## Where do the instructions go?", "",
           "Self instructions per unit by symbol, differenced like the totals (`callgrind_annotate` over both "
           "runs): a bar is that symbol's share of the row's instructions, and the fold lists every symbol the "
           "baseline keeps.", ""]
    verdict, listed = [], []
    for name, seats in SYMBOLS:
        syms = sorted(top.get(f"{name}@{seats}") or [], key=lambda s: -s[1])
        total = totals.get((name, seats))
        if not syms or not total:
            continue
        shares = [manifest.derived(round(100 * s[1] / total, 1), s[1], total) for s in syms]
        short = short_symbols([s[0] for s in syms])
        title = f"Where {name} spends its instructions, {seats} seats"
        bars = list(zip(short, shares))[:SHOWN]
        rest = max(0.0, 100.0 - sum(p for _, p in bars))
        out += image(title, figures.shares(title, "percent of the row", bars,
                                           other=("the other symbols", rest) if rest >= 0.05 else None),
                     f"{title}: " + "; ".join(f"{s} {p:.1f}%" for s, p in bars)) + [""]
        verdict.append(f"`{short[0]}` is the largest symbol of one `{name}@{seats}`, at {shares[0]:.1f}% of the row")
        listed.append((name, seats, [(s[0], s[1], p) for s, p in zip(syms, shares)]))
    if not listed:
        return []
    out += ["**" + "; ".join(verdict) + ".**", ""]
    out += ["<details>", "<summary>Full numbers: every listed symbol</summary>", "",
            "| Row | Symbol | Instructions per unit | Share |", "|---|---|---:|---:|"]
    for name, seats, syms in listed:
        out += [f"| `{name}@{seats}` | `{full}` | {v:,.1f} | {p:.1f}% |" for full, v, p in syms]
    out += ["", "</details>", ""]
    return out


def _method_commands(steps):
    """The command of each step, in order, from notes.METHOD's "How a number is taken" table: the page's
    re-make block and the methods page quote the same rows, so they cannot drift apart."""
    rows, inside = {}, False
    for ln in notes.METHOD.splitlines():
        if ln.startswith("## "):
            inside = ln[3:] == "How a number is taken"
            continue
        if not inside or not ln.startswith("|"):
            continue
        cells = [c.strip() for c in ln.strip().strip("|").split("|")]
        m = re.search(r"`([^`]+)`", cells[1]) if len(cells) > 1 else None
        if m:
            rows.setdefault(cells[0], m.group(1))
    missing = [s for s in steps if s not in rows]
    if missing:
        raise KeyError("notes.METHOD has no command for: " + ", ".join(missing))
    return [rows[s] for s in steps]


def remake_section():
    """Markdown lines of "Re-make these numbers": the five commands of notes.METHOD's table, in one `sh`
    fence, and no number of its own."""
    return ["## Re-make these numbers", "",
            "Every number on this page comes from these commands, in this order:", "",
            "```sh"] + _method_commands(REMAKE) + ["```", ""]
