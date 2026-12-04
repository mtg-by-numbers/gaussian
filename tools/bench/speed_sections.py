"""The four-seat Commander section and the stat tiles of docs/bench/README.md.

Split out of page.py so the page generator stays small. Every function takes page.py's helpers as
arguments (`image`, `chart`, `ratio_words`, `short_num`, `num`) so this module imports nothing from
page.py, which also runs as `__main__`. Every printed number is a loaded JSON value (or arithmetic on
one), so `page.py --numbers` traces it to its source; nothing is typed in here.
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import charts  # noqa: E402
import manifest  # noqa: E402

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


def commander_section(rows, ref, image, chart, ratio_words, desc, num):
    """Markdown lines of the Commander section; [] when the decision row is not measured."""
    g = _inst(rows, DECISION)
    if g is None:
        return []
    d = _dirac_value(dirac_pod(ref))
    out = ["## What does a four-seat Commander game cost?", ""]
    vs = ratio_words(g, [("dirac", d)]) if d is not None else ""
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
            ratio_words(g, [("dirac", d)]) if g is not None and d is not None else "")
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


FLOW = ["```mermaid", "flowchart LR",
        '  R{"root"} --> M["mark, or fork"]',
        '  M --> A["apply the action"]',
        '  A --> P["roll out D decisions"]',
        '  P --> L["read the leaf"]',
        '  L --> B["roll back, or discard"]',
        '  B -->|"next sim"| R', "```"]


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
            "plays D decisions on, reads the leaf and throws the child away.", ""] + FLOW + [""]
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
