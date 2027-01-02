#!/usr/bin/env python3
"""Generate the two benchmark pages from the bench JSON under docs/hld/spec/:

- docs/bench/README.md, "How fast is gaussian": the headline numbers against the reference engines,
  one chart per question, the method of each in a fold;
- docs/bench/methods.md, "Methods and data": what each bench measures and how it is counted, every
  result table, the reference-engine detail, the search sim, the scaling sweep, the number audit and
  the history, mostly in folds.

The old pages (results, compare, search-sim, scaling, audit) are redirects written by the site build
(tools/site/build.py MOVED).

The bot's baselines are kept in docs/bench/history.json (one entry per published baseline, the rows it
measured): `main` appends the baseline it renders and writes the file, so the history grows on every
re-measure without anyone editing JSON by hand; `check` refuses a file that does not end at the baseline
being published.

  python3 tools/bench/page.py            # rewrite the page
  python3 tools/bench/page.py --check    # exit 1 if the page and the JSON disagree

The numbers live in the JSON only (D8); the page is generated from it, and the
site build runs the check so the two cannot drift.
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
import run as R  # noqa: E402
import scaling_page  # noqa: E402
import speed_sections  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
BASELINE = os.path.join(ROOT, "docs", "hld", "spec", "bench-baseline.json")
PAGE = os.path.join(ROOT, "docs", "bench", "README.md")
METHODS = os.path.join(ROOT, "docs", "bench", "methods.md")
REFERENCE = os.path.join(ROOT, "docs", "hld", "spec", "bench-reference.json")
HISTORY = os.path.join(ROOT, "docs", "bench", "history.json")
SEARCH_SIM = os.path.join(ROOT, "docs", "hld", "spec", "bench-search-sim.json")
SCALING = os.path.join(ROOT, "docs", "hld", "spec", "bench-scaling.json")
IMG = os.path.join(ROOT, "docs", "bench", "img")
GATE_ROWS = os.path.join(ROOT, "tools", "bench", "gate-rows.json")
# Charts each render writes, {file name: SVG}; filled by the page functions, written or checked by main.
IMAGES = {}
GORGE = "https://github.com/adams-shaun/gorge/tree/28d54c578e2addac839f9cc5b159087290a9160e"

ORDER = ["transition", "cast_resolve", "trigger_wipe", "trigger_wipe4", "replace_choice", "fork",
         "search_mark", "search_fork", "undo_1", "undo_16", "undo_256", "derive_dirty1", "derive_full",
         "legal", "blob", "real_game", "real_cmdr_game"]


# What each bench is, in a player's words: (heading, what a player would see, what one unit is,
# what it stands for). The one place a bench is described; results.md groups by heading.
PLAYING, SEARCHING, BOOKKEEPING, IMPORT = "Playing a game", "Searching", "Bookkeeping", "Import and export"
GROUPS = [
    (PLAYING, "One move of a game and the rules work it sets off."),
    (SEARCHING, "What a search pays to explore moves without playing them for real."),
    (BOOKKEEPING, "The engine's own upkeep: undo records and the `derived` characteristics."),
    (IMPORT, "Turning a game into bytes and back."),
]
DESC = {
    "transition": (PLAYING, "Every seat keeps its hand and passes; the game walks to the next point where someone must decide.",
                   "one posed decision: `apply` plus `step` to the next decision", "play and training throughput: one move of a self-play game"),
    "cast_resolve": (PLAYING, "A player casts a spell at another player, everyone passes, and it resolves.",
                     "one cast-to-resolve cycle, including one restore copy of the position", "play: the smallest real action"),
    "real_game": (PLAYING, "Four seats play a whole game of real cards (four 100-card decks, a fixed policy) to its end.",
                  "one posed decision of that game: the policy reads the legal list, answers, and the engine steps to "
                  "the next decision", "play: a real game, not a pass-only walk"),
    "real_cmdr_game": (PLAYING, "Four seats play a Commander game of real cards from a fixed Commander deck list, each with "
                       "its commander, to its end or its turn cap.",
                       "one posed decision of that game (policy, `apply`, step to the next decision; the game is "
                       "recorded)", "play: a real Commander pod, the design's main case"),
    "replace_choice": (PLAYING, "A player draws; a draw-two and a gain-life-instead effect both apply, and the player picks the order (CR 616.1).",
                       "one draw with its two replacements and the choice", "play: replacement effects"),
    "trigger_wipe": (PLAYING, "A wipe destroys 10 creatures per seat; one watcher per seat triggers on each death, and every trigger goes on the stack in APNAP order.",
                     "one wipe with every trigger placed, including one restore copy", "play: a large trigger batch"),
    "trigger_wipe4": (PLAYING, "The same wipe with four watchers per seat.",
                      "one wipe, four times the triggers", "play: the sizing case for trigger storage"),
    "fork": (SEARCHING, "Nothing visible: a mid-game position is copied to a second buffer.",
             "one copy of the store and `derived`", "search: every branch that starts from a copy"),
    "search_mark": (SEARCHING, "A search tries one legal action at a main-phase priority, then takes it back.",
                    "one action tried: mark, `apply` to the next decision, roll back, re-pose", "search with undo: the inner loop of tree search"),
    "search_fork": (SEARCHING, "The same try, made on a copy that is then thrown away.",
                    "one action tried: fork, `apply` to the next decision, drop the copy", "search without undo: the loop the reference engines run"),
    "legal": (SEARCHING, "The engine lists every legal action at a main-phase priority, casts included.",
              "one listing of the legal list", "play and search: every posed decision lists its options"),
    "undo_1": (BOOKKEEPING, "Nothing visible: a permanent taps once, then the engine rewinds.",
               "one event under a mark (k = 1: mark, one event, roll back)", "search: the fixed cost of a mark"),
    "undo_16": (BOOKKEEPING, "The same with 16 taps and untaps before the rewind.",
                "one event under a mark (k = 16)", "search: undo per event in a typical move"),
    "undo_256": (BOOKKEEPING, "The same with 256 taps and untaps before the rewind.",
                 "one event under a mark (k = 256)", "search: undo per event in a long move"),
    "derive_dirty1": (BOOKKEEPING, "One of 10 creatures per seat taps, and the engine refreshes what every object currently is.",
                      "one change plus the `chars` pull", "play: `derived` after one change, the common case"),
    "derive_full": (BOOKKEEPING, "The same board's `chars` (and `ce`) rebuilt from nothing.",
                    "one full rebuild of `derived`", "replication: the first pull after a load"),
    "blob": (IMPORT, "Nothing visible: a mid-game store is written to its blob and read back into a second store.",
             "one encode plus one decode", "replication: saving, sending and replaying a game"),
}
# The measured loop, where a picture helps (labels at most four words).
LOOPS = {  # heading -> (static figure under docs/bench/img/, its alt text); drawn by a script outside the repo
    PLAYING: ("flow-playing-loop", "Playing: a decision is posed, entry 0 is applied, events are emitted, state-based "
              "actions step, and the next decision is posed"),
    SEARCHING: ("flow-searching-loop", "Searching: from a priority root, open a mark, apply one action and roll back "
                "(search_mark), or fork a copy, apply one action and drop the copy (search_fork)"),
    BOOKKEEPING: ("flow-bookkeeping-loop", "Bookkeeping: open a mark, emit k events and roll back, per event; tap one "
                  "permanent and pull its characteristics, per derive_dirty1"),
    IMPORT: ("flow-import", "Import: encode a store to blob bytes, decode them into a second store"),
}


def num(v, nd=0):
    return "waiting" if v is None else f"{v:,.{nd}f}"


def cheaper(mark, fork):
    return "mark and rollback" if mark < fork else "fork and discard"


def by_key(doc):
    return {(r["bench"], r["seats"]): r for r in doc["results"]}


def slug(title):
    return re.sub(r"[^a-z0-9]+", "-", title.lower()).strip("-")[:60]


def image(title, svg, alt):
    """Registers chart `svg` under a name from `title`; the markdown line that shows it."""
    name = slug(title)
    while name in IMAGES and IMAGES[name] != svg:
        name += "-2"
    IMAGES[name] = svg
    return [f"![{alt}](img/{name}.svg)"]


def alt_of(title, labels, values):
    return f"{title}: " + "; ".join(f"{lab} {num(v)}" for lab, v in zip(labels, values))


def chart(title, labels, values, axis="instructions"):
    """A bar chart as an SVG image (tools/bench/charts.py): one bar per engine in the engine's colour
    when every label names an engine, else one gaussian-coloured bar per label."""
    rows = list(zip(labels, values))
    if all(lab.split(" ", 1)[0] in charts.ENGINES for lab in labels):
        svg = charts.engine_bars(title, axis, rows)
    else:
        svg = charts.grouped_bars(title, axis, [(lab, {"gaussian": v}) for lab, v in rows], ["gaussian"])
    return image(title, svg, alt_of(title, labels, values))


def dumbbell(title, rows, series, axis="instructions", ratio=None, note=None):
    """A dumbbell figure (tools/bench/figures.py): a row per category, a dot per series."""
    alt = f"{title}: " + "; ".join(f"{c} " + ", ".join(f"{s} {num(v[s])}" for s in series if v.get(s) is not None)
                                   for c, v in rows)
    return image(title, figures.dumbbells(title, axis, rows, series, ratio=ratio, note=note), alt)


def groups(doc):
    """The benches under the four headings, each with its plain description."""
    rows = by_key(doc)
    out = []
    for head, blurb in GROUPS:
        names = [n for n in ORDER if DESC.get(n, (None,))[0] == head and (n, 4) in rows]
        if not names:
            continue
        out += [f"## {head}", "", blurb, "",
                ]
        if head in LOOPS:
            out += [f"![{LOOPS[head][1]}](img/{LOOPS[head][0]}.svg)", ""]
        out += [f"FOLD: Full numbers: the {len(names)} benches of {head.lower()}, what each stands for, 4 and 8 seats",
                "| Bench | What a player would see | One unit, and what it stands for | 4 seats | 8 seats |",
                "|---|---|---|---:|---:|"]
        for n in names:
            _, sees, unit, use = DESC[n]
            b = rows.get((n, 8))
            out.append(f"| `{n}` | {sees} | {unit}; stands for {use} | {num(rows[(n, 4)].get('instructions'))} "
                       f"| {num(b.get('instructions') if b else None)} |")
        out.append("")
    return out


def trend(doc, ref):
    """The committed baselines from bench-reference.json's history, with what moved them and the build each
    was taken on: rows before the release profile are marked and not comparable with later ones."""
    hist = list(ref.get("history", {}).get("baselines", []))
    if not hist:
        return []
    keys = [("transition", "`transition` (per decision)"), ("search_mark", "`search_mark` (per action tried)"),
            ("cast_resolve", "`cast_resolve` (per cycle)")]
    rows = by_key(doc)
    if hist[-1]["commit"] != doc["commit"]:
        hist.append({"pr": None, "change": "this baseline (not yet in the history)", "commit": doc["commit"],
                     "build": doc.get("build"), **{k: rows[(k, 4)]["instructions"] for k, _ in keys if (k, 4) in rows}})
    out = ["## History", "",
           "Each committed baseline, the change that moved it (its pull request subject, kept in "
           "[`bench-reference.json`](../hld/spec/bench-reference.json)), the build it was taken on, and Callgrind `Ir` "
           "per unit at four seats. Rows before #283 ran cargo's default release settings, not the release profile "
           "(fat link-time optimisation, one codegen unit): they are not comparable with the rows after it. Rows of the "
           "measured profile (thin link-time optimisation, 16 codegen units) differ from release profile rows by a few "
           "percent from the build alone.", "",
           "| Baseline | Change | Build | " + " | ".join(lab for _, lab in keys) + " |", "|---|---|---|" + "---:|" * len(keys)]
    for h in hist:
        tag = f"#{h['pr']}" if h.get("pr") else f"`{h['commit'][:10]}`"
        b = h.get("build") or "not recorded"
        mark = b.split(" (")[0] if R.optimised(b) else "default settings (before #283)"
        out.append(f"| {tag} | {h['change']} | {mark} | " + " | ".join(num(h.get(k)) for k, _ in keys) + " |")
    first = next((h for h in hist if R.optimised(h.get("build"))), hist[0])
    rel_hist = hist[hist.index(first):]
    out += ["", f"The same on the optimised builds only, as a share of the first such baseline "
            f"({'#' + str(first['pr']) if first.get('pr') else 'first'} = 100); lines in table order: "
            + ", ".join(f"`{k}`" for k, _ in keys) + ".", "",
            ]
    labels = [f"PR {h['pr']}" if h.get("pr") else "now" for h in rel_hist]
    series = {k: [round(100 * h[k] / first[k], 1) for h in rel_hist] for k, _ in keys}
    title = "Instructions per unit, first optimised baseline = 100"
    out += image(title, charts.trend(title, "percent of the first baseline", labels, series),
                 f"{title}: " + "; ".join(f"{k} now {v[-1]}" for k, v in series.items()))
    out += [""]
    prev = next((h for h in reversed(hist) if h["commit"] != doc["commit"] and h.get("rows")), None)
    if prev:
        moved = []
        for r in doc["results"]:
            k = f"{r['bench']}@{r['seats']}"
            old, new = prev["rows"].get(k), r.get("instructions")
            if old is not None and new is not None and old and abs(new - old) / old > 0.02:
                moved.append((k, old, new, 100 * (new - old) / old))
        tag = f"#{prev['pr']}" if prev.get("pr") else f"`{prev['commit'][:10]}`"
        out += ["## Moved since the previous baseline", "",
                f"Rows more than 2% away from the previous baseline ({tag}, measured at `{prev['commit'][:10]}`), "
                "Callgrind `Ir` per unit.", ""]
        if moved:
            out += ["| Row | Previous | Now | Change |", "|---|---:|---:|---:|"]
            out += [f"| `{k}` | {num(o)} | {num(n)} | {c:+.1f}% |" for k, o, n, c in sorted(moved, key=lambda m: m[3])]
        else:
            out += ["None."]
        out += [""]
    return out


def results_sections(doc):
    """Every suite result, the fallback spread, sizes, the small charts and the symbol tables."""
    rows = by_key(doc)
    out = [f"Numbers from: commit `{doc['commit'][:10]}`, backend `{doc['backend']}`, "
           f"{doc.get('build', R.build_profile())}. Every number is Callgrind instructions per unit unless a section "
           "says otherwise ([how to read these numbers](#how-to-read-these-numbers)); how the numbers are taken: "
           "[14](../hld/14-speed-alloc.md#measured).", ""]
    out += ["## Instructions per unit", "",
           "Each number is `(Ir(n_large) - Ir(n_small)) / (n_large - n_small)` per unit; spread is the "
           "relative range over repeated runs (Callgrind repeats must agree exactly). Misses are Callgrind's "
           "simulated D1 and LL misses per unit, advisory only.", "",
           "| Bench | Unit | 4 seats | 8 seats | Spread (4 / 8) | D1 misses (4) | LL misses (4) | Allocations |",
           "|---|---|---:|---:|---:|---:|---:|---:|"]
    for name in ORDER:
        a, b = rows.get((name, 4)), rows.get((name, 8))
        if not a:
            continue
        sp = " / ".join(f"{100 * r['spread']:.3f}%" if r and r.get("spread") is not None else "-" for r in (a, b))
        allocs = max((r.get("allocs") or 0) for r in (a, b) if r)
        out.append(f"| `{name}` | {a['unit']} | {num(a.get('instructions'))} | {num(b.get('instructions') if b else None)} "
                   f"| {sp} | {num(a.get('d1_misses'), 1) if a.get('d1_misses') is not None else '-'} "
                   f"| {num(a.get('ll_misses'), 1) if a.get('ll_misses') is not None else '-'} | {allocs} |")
    out += [""]

    def val(name, seats):
        r = rows.get((name, seats))
        return r.get("instructions") if r else None

    waiting = [r for r in doc["results"] if r.get("instructions") is None]
    if waiting:
        out += ["", "## Waiting", "", "| Bench | Seats | Why |", "|---|---:|---|"]
        out += [f"| `{r['bench']}` | {r['seats']} | {r.get('waiting') or r.get('error')} |" for r in waiting]

    fb = doc.get("fallback")
    if fb:
        out += ["", "## Fallback spread", "",
                f"`perf stat -e instructions:u`, {fb['repeats']} runs per count on the baseline host: the relative "
                "range of the differenced count per unit, and the per-unit count for scale (never compared with "
                "the Callgrind column).", "",
                "| Bench | Seats | Instructions per unit (perf) | Spread | Above 0.1%? |", "|---|---:|---:|---:|---|"]
        for r in fb["results"]:
            if r.get("instructions") is None:
                continue
            flag = "yes" if r["spread"] > 0.001 else "no"
            out.append(f"| `{r['bench']}` | {r['seats']} | {num(r['instructions'])} | {100 * r['spread']:.3f}% | {flag} |")
        fbv = {(r["bench"], r["seats"]): r.get("instructions") for r in fb["results"]}
        trio = [("fork", 4), ("search_mark", 4), ("search_fork", 4)]
        if all(fbv.get(k) is not None and val(*k) is not None for k in trio):
            out += ["", "### Copies count differently", "",
                    "Callgrind counts every iteration of a `rep movs` or `rep stos` copy as an instruction, while the "
                    "hardware counter counts the instruction about once, so copy-heavy benches (`fork`, `search_fork`, "
                    "each restore copy) read far higher under Callgrind. "
                    f"Cheaper probe at four seats: {cheaper(val('search_mark', 4), val('search_fork', 4))} under Callgrind, "
                    f"{cheaper(fbv[('search_mark', 4)], fbv[('search_fork', 4)])} under the hardware counter. "
                    "Neither backend is wall time.", ""]
            out += dumbbell("Four seats: Callgrind Ir and perf instructions:u",
                            [(k[0], {"perf instructions:u": fbv[k], "Callgrind Ir": val(*k)}) for k in trio],
                            ["perf instructions:u", "Callgrind Ir"], ratio="last/first")
    sz = doc.get("sizes", {})
    if sz:
        out += ["", "## What a fork copies", "",
                "A fork copies the store and `derived` and never `Scratch` "
                "([14](../hld/14-speed-alloc.md#read-sets-and-write-sets)); sizes are the layouts' own "
                "(`size_of`, from `docs/hld/layouts/*.toml` through `tools/gen`).", "",
                "| Seats | Store (B) | `derived` (B) | Fork total (B) | `Scratch`, not copied (B) |", "|---:|---:|---:|---:|---:|"]
        for s in sorted(sz, key=int):
            v = sz[s]
            out.append(f"| {s} | {v['store']:,} | {v['derived']:,} | {v['store'] + v['derived']:,} | {v['scratch']:,} |")

    pairs = [(f"{k} {s} seats", val(f"search_{k}", s)) for s in (4, 8) for k in ("mark", "fork")]
    if all(v is not None for _, v in pairs):
        out += ["", "## Mark and rollback against fork and discard", "",
                "One action tried at a main-phase priority decision: open an undo mark, `apply` to the next "
                "decision, roll back and re-pose; against copying the game to a second buffer, `apply` there, "
                "and dropping it.", ""]
        out += dumbbell("Instructions per action tried",
                        [(f"{s} seats", {"mark": val("search_mark", s), "fork": val("search_fork", s)}) for s in (4, 8)],
                        ["mark", "fork"], ratio="last/first")
    undo = [(f"k = {k}", val(f"undo_{k}", 4)) for k in (1, 16, 256)]
    if all(v is not None for _, v in undo):
        out += ["", "## Undo per event", "", "Open a mark, emit k events, roll back; per event, four seats.", ""]
        out += dumbbell("Instructions per event under one mark",
                        [(lab, {"per event": v}) for lab, v in undo], ["per event"])
    seats = [(f"{n} {s} seats", val(n, s)) for n in ("transition", "legal") for s in (4, 8)]
    if all(v is not None for _, v in seats):
        out += ["", "## Four seats against eight", ""]
        out += dumbbell("Instructions per unit by seat count",
                        [(n, {"4 seats": val(n, 4), "8 seats": val(n, 8)}) for n in ("transition", "legal")],
                        ["4 seats", "8 seats"], ratio="last/first")

    for key, syms in sorted(doc.get("top", {}).items()):
        if not syms:
            continue
        name, s = key.split("@")
        out += ["", f"## Where `{name}` spends its instructions ({s} seats)", "",
                "Self instructions per unit by symbol, differenced like the totals "
                "(`callgrind_annotate` over both runs).", "",
                "| Symbol | Instructions per unit | Share |", "|---|---:|---:|"]
        out += [f"| `{sym}` | {v:,.0f} | {p:.1f}% |" for sym, v, p in syms]
    return out


ENGINES = ("gaussian", "dirac", "gorge")


def ratio_cell(v, vals, nd=0):
    """The number and, beside it, its ratio to the best (lowest) of the three."""
    if v is None:
        return "to be measured"
    best = min(x for x in vals if x is not None)
    if v == best:
        return f"{v:,.{nd}f} (best)"
    if best == 0:
        return f"{v:,.{nd}f} (best is 0)"
    return f"{v:,.{nd}f} ({v / best:,.1f}x)"


def at_a_glance(doc, ref):
    """The engine-to-engine numbers: {"table": the full table and its notes, "verdict": one sentence,
    "rows": {question: (title, axis, {engine: value})}, "charts": {question: chart lines}}; None when a
    number is missing."""
    rows = by_key(doc)

    def val(name):
        r = rows.get((name, 4))
        return r.get("instructions") if r else None

    def pick(rid, engine):
        hits = [r for r in ref["rows"] if r["id"] == rid and r["engine"] == engine]
        return hits[0] if hits else None

    p = {e: pick("pass_decision", e) for e in ("dirac", "gorge")}
    f = {e: pick("fork", e) for e in ("dirac", "gorge")}
    s = {e: pick("search", e) for e in ("dirac", "gorge")}
    clone = pick("clone", "gorge")
    need = [val("transition"), val("fork"), val("search_mark"), clone] + list(p.values()) + list(f.values()) + list(s.values())
    if any(x is None for x in need):
        return None
    dpt = doc.get("decisions_per_turn", {}).get("4")
    sz = doc.get("sizes", {}).get("4", {})
    fb = {(r["bench"], r["seats"]): r.get("instructions") for r in doc.get("fallback", {}).get("results", [])}
    game_bytes = sz.get("store", 0) + sz.get("derived", 0)
    t = rows[("transition", 4)]
    rg = {e: pick("real_game", e) for e in ("dirac", "gorge")}
    g_rg = rows.get(("real_game", 4))
    dpg = ref.get("gaussian_real_game", {}).get("decisions_per_game")
    g_game = g_rg["instructions"] * dpg if g_rg and g_rg.get("instructions") is not None and dpg else None
    ss = load(SEARCH_SIM) if os.path.exists(SEARCH_SIM) else None
    ssv = {}
    if ss:
        for r in ss["rows"]:
            if r["depth"] == 8 and r["counter"] == "callgrind" and r["policy"] == "fixed" and r["format"] == "plain" \
                    and (r["engine"] != "gaussian" or r["payment"] == "explicit"):
                if (r["engine"], r["child"]) in (("gaussian", "mark"), ("dirac", "fork")) and r.get("elision", "none") != "default":
                    ssv[r["engine"]] = r["instructions"]
    # (question, chart title, axis, {engine: value}, decimals, comparable, why)
    table = [
        ("One pass-only decision", "One pass-only decision",
         "instructions", {"gaussian": val("transition"), "dirac": p["dirac"]["callgrind"], "gorge": p["gorge"]["callgrind"]}, 0,
         "partly", "same pass-only workload, but stub cards against compiled cards; Callgrind `Ir`"),
        ("One pass-only turn", "One pass-only turn", "instructions",
         {"gaussian": val("transition") * dpt, "dirac": p["dirac"]["callgrind"] * p["dirac"]["decisions_per_turn"],
          "gorge": p["gorge"]["callgrind"] * p["gorge"]["decisions_per_turn"]}, 0,
         "partly", f"the row above times decisions per turn ({dpt} / {p['dirac']['decisions_per_turn']} / "
         f"{p['gorge']['decisions_per_turn']}); a pass-only turn, not a played one; gaussian's decisions per turn are "
         "carried from an earlier count, not re-measured by the refresh"),
        ("Copy one mid-game state", "Copy one mid-game state", "instructions",
         {"gaussian": val("fork"), "dirac": f["dirac"]["callgrind"], "gorge": f["gorge"]["callgrind"]}, 0,
         "partly", "same operation on states of different sizes; Callgrind counts every copied word (hardware counter: "
         f"{num(fb.get(('fork', 4)))} / {f['dirac']['perf']:,} / {f['gorge']['perf']:,})"),
        ("Try one move, take it back", "Try one move, take it back",
         "instructions", {"gaussian": val("search_mark"), "dirac": s["dirac"]["callgrind"], "gorge": s["gorge"]["callgrind"]}, 0,
         "partly", "gaussian undoes, the references copy then drop; dirac with every decision posed (`NoElide`)"),
        ("Bytes of one game", "Bytes of one game", "bytes",
         {"gaussian": game_bytes, "dirac": f["dirac"]["state_bytes"], "gorge": clone["bytes"]}, 0,
         "partly", "gaussian is store + `derived` (`Scratch` is per thread), dirac its fixed state; gorge has no fixed size, "
         "so this is what one full clone allocates, event log included"),
        ("Allocations per decision", "Allocations per pass-only decision",
         "allocations", {"gaussian": t.get("allocs", 0), "dirac": p["dirac"]["allocs"], "gorge": p["gorge"]["allocs"]}, 1,
         "yes", "allocation calls per posed decision of the same pass-only game"),
        ("One real game, same decks", "One real game on the same decks", "instructions per game",
         {"gaussian": g_game, "dirac": rg["dirac"]["per_game"] if rg["dirac"] else None,
          "gorge": rg["gorge"]["per_game"] if rg["gorge"] else None}, 0,
         "partly", "all three play the identical 23-turn game (the same lands, casts, attackers, combat damage and winner); "
         "per game, since a decision means different things per engine (gaussian poses each payment, gorge declares "
         "attackers at once, dirac pays itself); gaussian's is `real_game` per posed decision times "
         f"{num(dpg)} posed decisions; every decision posed on the references"),
        ("One search sim, depth 8", "One search sim at depth 8", "instructions per simulation",
         {"gaussian": val("search_sim_d8_mark"), "dirac": ssv.get("dirac"), "gorge": None}, 0,
         "yes", "the same roots, actions and rollouts on the real game ([search sim](search-sim.md)); gaussian by "
         "mark and rollback with explicit payment (`search_sim_d8_mark`, this baseline), dirac by fork, every "
         "decision posed; gorge not run"),
    ]
    out = ["| Question | gaussian | dirac | gorge | Comparable? |", "|---|---:|---:|---:|---|"]
    for i, (q, _, _, v, nd, cmp, _) in enumerate(table):
        vals = [v[e] for e in ENGINES]
        cells = [ratio_cell(v[e], vals, nd if v[e] != int(v[e] or 0) else 0) if any(x is not None for x in vals)
                 else "to be measured" for e in ENGINES]
        out.append(f"| {q} | " + " | ".join(c.replace(" (", "&nbsp;(") for c in cells) + f" | {cmp} [{i + 1}] |")
    out += ["", "Why each row is or is not like for like:", ""]
    out += [f"{i + 1}. {why}." for i, (_, _, _, _, _, _, why) in enumerate(table)]
    out += ["", "The dirac and gorge columns are not reproducible from this repository: their drivers are untracked "
            "copies (each row in [`bench-reference.json`](../hld/spec/bench-reference.json) says so)."]
    # The verdict, worded from the numbers.
    dec, cp, tr, mem = (table[i][3] for i in (0, 2, 3, 4))
    lo, hi = sorted((dec["dirac"], dec["gorge"]))
    where = ("between the two reference engines" if lo < dec["gaussian"] < hi else
             "below both reference engines" if dec["gaussian"] <= lo else "above both reference engines")
    others = min(tr["dirac"], tr["gorge"])
    try_word = (f"the cheapest of the three ({others / tr['gaussian']:.0f}x below the next) because gaussian undoes "
                "instead of copying" if tr["gaussian"] < others else "not the cheapest of the three")
    big = max(cp["dirac"], cp["gorge"])
    copy_word = (f"its copy is the most expensive of the three" if cp["gaussian"] > big else
                 f"its copy costs {cp['gaussian'] / cp['dirac']:.0f}x dirac's under Callgrind "
                 + (f"({fb[('fork', 4)] / f['dirac']['perf']:.0f}x on the hardware counter) " if fb.get(("fork", 4)) else "")
                 + f"because its state is "
                 f"{mem['gaussian'] / mem['dirac']:.1f}x larger, though it stays below gorge's pointer-graph copy")
    verdict = (f"Per decision gaussian sits {where}, trying a move is {try_word}, and "
               f"{copy_word}; the real-game and search-sim rows put the engines on the identical game of real cards, "
               "while the pass-only rows still run stub cards on gaussian.")
    figs = {}
    for q, title, axis, v, _, _, _ in table:
        if all(v[e] is None for e in ENGINES):
            continue
        rows_ = [(e, v[e]) if v[e] is not None else (e, None, "to be measured") for e in ENGINES]
        figs[q] = image(title, charts.engine_bars(title, axis, rows_),
                        alt_of(title, list(ENGINES), [v[e] for e in ENGINES]))
    return {"table": out, "verdict": verdict, "rows": {q: (t, a, v) for q, t, a, v, _, _, _ in table},
            "why": {q: w for q, _, _, _, _, _, w in table}, "charts": figs}


def here(r):
    """Whether a reference row can be re-made from public source: the phrase the pages print beside it."""
    if r.get("reproducible"):
        return f"reproducible: `{r['reproduce']['path'].split(' ')[0]}` at the pin"
    return "not reproducible from this repository"


NOT_LIKE = [
    "- gaussian's pass-only, cast, copy and search-step rows run stub cards: every card is one test spell with a "
    "vanilla 3/3 face. Its real-game, Commander-game and search-sim rows play compiled real cards.",
    "- Every dirac and gorge number is not reproducible from this repository: their drivers are untracked copies "
    "([reference engines](methods.md#reference-engines) marks the two gate rows that are).",
    "- Both reference engines still run legal-option generation over real compiled hands on every decision, even "
    "when every seat passes; gaussian's listing scans stub cards.",
    "- gaussian's `transition` is a pass-only game: every seat keeps, passes and discards entry 0. Nothing is cast and "
    "no combat is fought, so it is not a full game.",
    "- Cast and resolve runs different spells on each engine (real card text on the references), so those rows are "
    "upper references only and stay off the charts."]


def compare_sections(doc, ref):
    rows = by_key(doc)

    def val(name, seats):
        r = rows.get((name, seats))
        return r.get("instructions") if r else None

    def pick(rid, engine, nth=0):
        hits = [r for r in ref["rows"] if r["id"] == rid and r["engine"] == engine]
        return hits[nth] if len(hits) > nth else None

    dpt = doc.get("decisions_per_turn", {})
    t4 = val("transition", 4)
    fb = {(r["bench"], r["seats"]): r.get("instructions") for r in doc.get("fallback", {}).get("results", [])}
    sz = doc.get("sizes", {}).get("4", {})
    out = [f"Numbers from: gaussian commit `{doc['commit'][:10]}`, {doc.get('build', R.build_profile())}; gorge and "
           f"dirac at gorge commit `{ref['commit'][:10]}`, {ref['build']}.", "",
           "## Method and sources", "",
           "Generated by `tools/bench/page.py` from [`bench-baseline.json`](../hld/spec/bench-baseline.json) "
           f"(commit `{doc['commit'][:10]}`) and [`bench-reference.json`](../hld/spec/bench-reference.json); do not edit "
           "by hand. gorge and dirac (gorge's second engine, under `dirac/`) are public reference engines, measured at "
           f"gorge commit [`{str(ref['commit'])[:10]}`]({GORGE}) with driver copies of the engines' own bench loops, "
           "differenced the same way. Every row names its workload; Callgrind is compared only with Callgrind. The "
           "driver copies are untracked, so every reference number below is not reproducible from this repository, "
           "except the two gate rows whose benchmark source is public at the pin; each table says which.", ""]

    dd, gd = pick("pass_decision", "dirac"), pick("pass_decision", "gorge")
    if t4 is not None and dd and gd:
        out += ["## Pass-only transition", "",
                "One posed decision of a pass-only four-seat game, Callgrind `Ir`. dirac runs with `NoElide`, so it "
                "poses every decision as gaussian and gorge do. The references still generate legal options over real "
                "compiled cards; gaussian does not.", ""]
        out += chart("Pass-only, per posed decision", ["dirac", "gaussian", "gorge"], [dd["callgrind"], t4, gd["callgrind"]])
        g_turn = t4 * dpt.get("4", 0)
        out += ["", "| Engine | Workload | Ir per decision | Decisions per turn | Ir per turn | Allocations per transition |",
                "|---|---|---:|---:|---:|---:|",
                f"| dirac | {dd['workload']}; {here(dd)} | {dd['callgrind']:,} | {dd['decisions_per_turn']} | {dd['callgrind'] * dd['decisions_per_turn']:,.0f} | {dd['allocs']} |",
                f"| gaussian | `transition`: pass-only game, stub cards | {t4:,.0f} | {dpt.get("4")} (carried) | {g_turn:,.0f} | {val('transition', 4) and rows[('transition', 4)]['allocs']} |",
                f"| gorge | {gd['workload']}; {here(gd)} | {gd['callgrind']:,} | {gd['decisions_per_turn']} | {gd['callgrind'] * gd['decisions_per_turn']:,.0f} | {gd['allocs']} |"]
        out += ["", "Per turn, four seats:", ""]
        out += chart("Pass-only, per turn", ["dirac", "gaussian", "gorge"],
                     [dd["callgrind"] * dd["decisions_per_turn"], g_turn, gd["callgrind"] * gd["decisions_per_turn"]])

    df, gf = pick("fork", "dirac"), pick("fork", "gorge")
    if df and gf and val("fork", 4) is not None:
        out += ["", "## Fork", "",
                "Copying a mid-game state for a search node. Callgrind counts each iteration of a string copy, so its copy "
                "counts run far above the hardware counter's: compare Callgrind with Callgrind, and `perf` with `perf`.", ""]
        out += chart("Fork, Callgrind Ir", ["dirac", "gaussian", "gorge"], [df["callgrind"], val("fork", 4), gf["callgrind"]])
        out += ["", "| Engine | Workload | Ir (Callgrind) | instructions:u (perf) | Bytes | Allocations |",
                "|---|---|---:|---:|---:|---:|",
                f"| dirac | {df['workload']}; {here(df)} | {df['callgrind']:,} | {df['perf']:,} | {df['bytes']:,} copied | {df['allocs']} |",
                f"| gaussian | `fork`: store + `derived` | {val('fork', 4):,.0f} | {num(fb.get(('fork', 4)))} | "
                f"{sz.get('store', 0) + sz.get('derived', 0):,} copied | 0 |"]
        for r in (gf, pick("clone", "gorge")):
            if r:
                out.append(f"| gorge | {r['workload']}; {here(r)} | {r['callgrind']:,} | {r['perf']:,} | {r['bytes']:,} allocated | {r['allocs']} |")
        out += ["", f"State bytes: dirac's state is {df['state_bytes']:,} B; gaussian's four-seat store is {sz.get('store', 0):,} B "
                f"and `derived` {sz.get('derived', 0):,} B (`Scratch`, {sz.get('scratch', 0):,} B, is never copied); gorge's state "
                "is heap-linked and has no fixed size."]

    ds, gs = pick("search", "dirac"), pick("search", "gorge")
    sm, sf = val("search_mark", 4), val("search_fork", 4)
    if ds and gs and sm is not None and sf is not None:
        out += ["", "## Search inner loop", "",
                "One action tried at a priority root, no policy. Neither reference engine has undo, so theirs is fork, "
                "apply to the next posed decision, discard; gaussian runs both its mark-and-rollback and its "
                "fork-and-discard loops. Callgrind `Ir`, four seats.", ""]
        out += chart("Per action tried, Callgrind Ir", ["dirac fork", "gaussian mark", "gaussian fork", "gorge fork"],
                     [ds["callgrind"], sm, sf, gs["callgrind"]])
        out += ["", "| Engine | Workload | Ir per action | Allocations |", "|---|---|---:|---:|"]
        out += [f"| {r['engine']} | {r['workload']}; {here(r)} | {r['callgrind']:,} | {r['allocs']} |"
                for r in ref["rows"] if r["id"] == "search"]
        out += [f"| gaussian | `search_mark`: mark, apply to the next decision, rollback, re-pose | {sm:,.0f} | 0 |",
                f"| gaussian | `search_fork`: fork, apply to the next decision, discard | {sf:,.0f} | 0 |"]

    out += ["", "## Cast and resolve (upper references only)", "",
            "Different spells on each engine; the references run real card text. Not comparable, so not charted.", "",
            "| Engine | Workload | Ir per cycle | Allocations |", "|---|---|---:|---:|"]
    out += [f"| {r['engine']} | {r['workload']}; {here(r)} | {r['callgrind']:,} | {r['allocs']} |" for r in ref["rows"] if r["id"] == "cast"]
    if val("cast_resolve", 4) is not None:
        out.append(f"| gaussian | `cast_resolve`: restore + cast a stub spell + target + resolve | {val('cast_resolve', 4):,.0f} | 0 |")

    e4, f2 = pick("gate_edh4", "dirac"), pick("gate_fdn", "dirac")
    if e4 and f2:
        out += ["", "## Open question M8: dirac's rules-only transition", "",
                f"dirac's gate figure is already rules-only: a random policy with no bot search. At gorge "
                f"`{str(e4['commit'])[:10]}` it is {e4['perf']:,} instructions per four-seat transition (`perf`, as the "
                "gate counts); under Callgrind the same loop is decomposed in "
                "[Where dirac's Commander-pod cost goes](#where-diracs-commander-pod-cost-goes). 14's older figure for it "
                "came from an older commit (the row's workload names it). It elides single-option decisions, so one "
                "transition spans several posed decisions; per posed decision (`NoElide`) the yardstick is the pass-only "
                f"row above. The gate's two-seat FDN bench measures {f2['perf']:,}. Both gate benches are public at the "
                "pin, so these two rows can be re-run from source (the command is in the row).", ""]
        out += ["| Engine | Workload | Seats | instructions:u (perf) | Ir (Callgrind) | Elided decisions |",
                "|---|---|---:|---:|---:|---|"]
        out += [f"| dirac | {r['workload']}; {here(r)} | {r['seats']} | {r['perf']:,} | "
                f"{'see the pod decomposition' if r.get('callgrind') is None else format(r['callgrind'], ',')} | "
                f"{r.get('elided', 'not counted')} |"
                for r in (e4, f2, pick("pass_elided", "dirac"))]
    return out


# ---------------------------------------------------------------------------
# The search sim section of docs/bench/methods.md, from bench-search-sim.json.

# How the reference game is played: the one table the drivers mirror
# (crates/gx-bench/src/real_game.rs and search_sim.rs; the reference driver copies say the same).
# (setting, value)
SETTINGS = [
    ("Seats", "4, turn order by seat number"),
    ("Format row and starting life", "plain: format row 0 with 20 life, no commander, no command zone (the Commander variant is separate, below)"),
    ("Decks", "gaussian's four real-card decks: the four colours with the most mono-coloured nonland cards gaussian lowers "
     "(ties in WUBRG order); each is 60 singleton nonland cards of its colour or colourless, in (mana value, Oracle id) "
     "order, plus 40 basic lands of its colour: 100 cards, no commander. No card name appears in any tracked file."),
    ("Deal", "Xoshiro256** seeded through splitmix64 from 3 (gx-state `rng`); the starting seat is `below(4)` (seat 2); "
     "then each seat's library is a Fisher-Yates shuffle with swap index `below(i + 1)`; the opening hand is the top 7. "
     "The reference engines receive the same hands and library order as a scripted start, and the engine seed whose "
     "first-player toss is seat 2."),
    ("Mulligans", "gaussian poses each seat's London mulligan decision once (the fixed policy keeps); the references are "
     "started with mulligans off, so they pose none"),
    ("Turn cap", "40 turns; the fixed game ends on turn 23 (seat 3 wins)"),
]

# (decision kind, how the fixed policy answers, how gaussian poses it, how dirac poses it; the count keys in the JSON)
DECISIONS = [
    ("Mulligan", "keep", "one decision per seat, keep or mulligan", "none (started with mulligans off)", "mulligan"),
    ("Priority, nothing to do", "pass", "posed to every seat at every priority", "posed with every decision posed "
     "(`NoElide`); answered in place by default, being a single option", "priority_pass"),
    ("Land play", "the active seat, stack empty, at its first precombat-main priority of the turn: the lowest-slot land "
     "in hand, else pass", "a listed `SPECIAL` action at priority", "a listed play-land option at priority", "land"),
    ("Cast choice", "the active seat, stack empty, at postcombat main: the castable spell with the lowest slot (seat x 100 "
     "plus its library position after the deal), else pass", "a listed `CAST` action at priority", "a listed cast option "
     "at priority", "cast"),
    ("Mode, X, divided amount", "not in this workload (no lowered card has one)", "a `Choose` decision", "a mode or "
     "choose decision", None),
    ("Target", "an opponent seat (the lowest seat number that is not the caster), else the lowest-slot object an "
     "opponent owns", "a `Choose` decision listing seats and objects", "a target decision", "target"),
    ("Mana payment", "the mana window: `DONE` if listed, else the first listed mana ability", "explicit: one `Choose` "
     "decision per mana ability activated, then `DONE`", "automatic: the engine pays itself; nothing posed", "mana"),
    ("Attacker declaration and its target", "every creature that can attack, one at a time, lowest slot first, at the "
     "lowest-numbered live opponent", "one decision per attacker (attacker, defender) until none is left; the "
     "declaration closes itself", "one decision per attacker, then a lone closing `Done` (not a common decision)",
     "attackers"),
    ("Blocker declaration", "no blocks: `DONE`", "one decision (blocker, attacker row) pairs plus `DONE`",
     "the same pairs plus `Done`", "blockers"),
    ("Combat damage assignment", "not posed: no attacker is blocked by the policy", "not in this workload",
     "not in this workload", None),
    ("Trigger order", "the first listed", "a `TriggerOrder` decision", "an order decision", "order"),
    ("Replacement choice", "not in this workload (no lowered card has one)", "a `Choose` decision", "a choose decision", None),
    ("State-based choices (legend rule, commander return)", "not in this workload (no legendary permanent is cast; no "
     "commander)", "a `Choose` decision", "a choose decision", None),
    ("Discard to hand size", "not in this workload (no seat ends a turn above seven cards)", "a `Choose` decision",
     "a choose decision", None),
]


def cell(r):
    """The matrix cell a number belongs to (rule: no number without its cell)."""
    el = {"none": "every decision posed", "default": "default elision"}.get(r.get("elision", "none"), r.get("elision"))
    return (f"{r['format']}, {r['policy']} policy, {r['payment']} payment, child by {r['child']}, D = {r['depth']}, "
            f"{r['counter']}" + (f", {el}; not reproducible from this repository" if r["engine"] == "dirac" else ""))


def stage_path(engine, stages):
    """One engine's path through a search sim, a box per stage (tools/bench/figures.py): its share of the sim
    in the box and the colour (red from 25%, amber from 10%), two rows of four."""
    live = [st for st in stages if st["instructions"] > 0]
    nodes, edges = [], []
    for i, st in enumerate(live):
        kind = "hot" if st["share"] >= 25 else "warm" if st["share"] >= 10 else "step"
        words = st["label"].split()
        cut = max(1, round(len(words) / 2)) if len(st["label"]) > 14 else len(words)
        label = " ".join(words[:cut]) + ("<br/>" + " ".join(words[cut:]) if words[cut:] else "")
        nodes.append((f"S{i}", f"{label}<br/>{st['share']:.1f}%", i % 4, i // 4, kind))
        if i:
            edges.append((f"S{i - 1}", f"S{i}", "", "wrap") if i % 4 == 0 else (f"S{i - 1}", f"S{i}", ""))
    title = f"The path of {engine}, stage by stage, D = 8"
    alt = f"{title}: " + ", ".join(f"{st['label']} {st['share']:.1f}%" for st in live)
    return image(title, figures.flow(title, nodes, edges, gap=34), alt)


def search_sim_sections(sim):
    """The search sim: its definition, the game, roots, results, sameness, stages, payment, random, Commander."""
    d = sim["definition"]
    g = sim["game"]
    out = ["From [`bench-search-sim.json`](../hld/spec/bench-search-sim.json) (assembled by "
           "`tools/bench/search_sim.py`). "
           f"Numbers from: gaussian commit `{sim['gaussian_commit'][:10]}`, {sim['gaussian_build']}; dirac at gorge "
           f"commit [`{sim['gorge_commit'][:10]}`]({GORGE}), {sim['go_build']}, from an untracked driver copy: every "
           "dirac number in this section is not reproducible from this repository.", "",
           "## What one search sim is", "",
           "A search explores moves without playing them. One **search sim** is the unit of that work, the same on "
           "every engine:", ""]
    out += [speed_sections.FLOW_IMAGE, ""]
    out += ["| Part | Definition | Why |", "|---|---|---|",
            f"| Roots | the first decision with two or more common actions at or after every {d['every']}th common "
            f"decision of the fixed game below, plus the first declare-attackers decision with two or more actions from "
            f"common decision {d['attack_from']} on when the regular roots hold none: {len(sim['roots'])} roots | a "
            "one-action root is no search; the extra root guarantees a combat root (the regular ones are priorities "
            "and one blockers decision) |",
            "| Child | gaussian: an undo mark on the root itself, rolled back after the leaf, then the root decision "
            "re-posed; and separately a live-bytes fork into a second buffer, discarded. dirac: `Rollout.Fork` "
            "(`State.CopyFrom` into the rollout's working state on its fork pool), reused for the next sim | each "
            "engine's own way to branch |",
            f"| Root action | simulation `j` of a root (j = 0 to {d['per_root'] - 1}) applies action `j mod n` of the "
            "root's common actions sorted by an engine-independent key (kind, source slot, target), so every action "
            "is tried in turn and both engines try the same one | the engines list options in different orders |",
            "| Rollout | D more common decisions answered by the fixed policy, D in {0, 8, 32}, then any non-common "
            "decision up to the next common one | D = 0 measures branch overhead alone |",
            "| Common decision | every posed decision except gaussian's mana-window and mulligan decisions (dirac pays "
            "itself and is started without mulligans) and dirac's lone closing `Done` of a declaration (gaussian "
            "closes a declaration itself) | the only count both engines share decision for decision |",
            "| Leaf | each seat's life and whether the game is over | what an evaluator would read |",
            "| Sequence | simulation `i` of a run uses root `(i / 16) mod R` and `j = i mod 16`; runs of "
            f"{d['n_small']} and {d['n_large']} simulations are differenced, so every root counts equally | setup "
            "(card load, the game that finds the roots) cancels |",
            "| Sameness | an FNV-1a hash over every simulation's (root, action index, leaf lives, game over), per "
            "engine and depth | a mismatch is a finding, not noise |", ""]

    out += ["## How the game is played", "",
            "Everything a driver needs to replay the game the roots come from. The same game runs on gaussian, dirac "
            "and gorge ([comparison](compare.md)).", "", f"FOLD: Full table: the game's settings, {len(SETTINGS)} rows", "| Setting | Value |", "|---|---|"]
    out += [f"| {k} | {v} |" for k, v in SETTINGS]
    out += ["", f"The fixed game: {g['turns']} turns, {g['lands']} lands played, {g['casts']} spells cast, "
            f"{g['attacks']} attackers, {g['combat_damage']} combat damage to players, seat {g['winner']} wins, on all "
            "three engines.", "",
            "Each kind of decision, with how often it is posed in that one game and how each engine poses it:", "",
            f"FOLD: Full table: each kind of decision, how the policy answers, how each engine poses it, {len(DECISIONS)} rows",
            "| Decision | Fixed policy's answer | gaussian poses | dirac poses | Per game (gaussian / dirac) |",
            "|---|---|---|---|---:|"]
    for kind, ans, gx, di, key in DECISIONS:
        cnt = "0 / 0"
        if key:
            c = g["counts"].get(key, [0, 0])
            cnt = f"{c[0]:,} / {c[1]:,}"
        out.append(f"| {kind} | {ans} | {gx} | {di} | {cnt} |")
    out += ["", f"Posed decisions per game: gaussian {g['posed'][0]:,}, dirac {g['posed'][1]:,} with every decision "
            f"posed; common decisions: {g['common']:,} on both, kind for kind and option list for option list except "
            f"{len(sim['sameness']['list_differences'])} blocker decisions (below).", ""]

    out += ["## Roots", "", "| Root | Common decision | Turn | Kind | Common actions |", "|---:|---:|---:|---|---:|"]
    out += [f"| {i} | {r['at']:,} | {r['turn']} | {r['kind']} | {r['n']} |" for i, r in enumerate(sim["roots"])]

    rows = sim["rows"]
    out += ["", "## Search sim results", "",
            "Instructions per simulation and per rollout decision (differenced). Every row names its cell: format, "
            "policy, payment, child method, depth, counter.", "",
            "| Engine | Cell | Instructions per sim | Per rollout decision | Common decisions per sim | Elided per sim | "
            "Allocations per sim | Bytes per sim | Sims per second, one core (estimate) |",
            "|---|---|---:|---:|---:|---:|---:|---:|---:|"]
    for r in rows:
        per = num(r.get("per_decision")) if r.get("per_decision") is not None else "-"
        rate = (f"{3e9 / r['instructions'] / 3:,.0f} to {3e9 / r['instructions']:,.0f}" if r["counter"] == "perf" else "-")
        out.append(f"| {r['engine']} | {cell(r)} | {num(r['instructions'])} | {per} | {r['decisions_per_sim']:.2f} | "
                   f"{r.get('elided_per_sim', 0):.2f} | {r['allocs']} | {r['bytes_note']} | {rate} |")
    out += ["", "Per rollout decision is `(I(D) - I(0)) / (common decisions(D) - common decisions(0))`, every common "
            "decision counted whether posed or elided, so each figure counts the same decisions; the elided count "
            "stands beside it. Sims per second "
            "assume 1 to 3 instructions per cycle at 3 GHz on the hardware counter's count: a rule of thumb, not a "
            "measurement.", ""]
    series = {}
    for r in rows:
        if r["counter"] == "callgrind" and r["policy"] == "fixed":
            series.setdefault(f"{r['engine']} {r['label']}", {})[r["depth"]] = r["instructions"]
    title = "Instructions per search sim by rollout depth, callgrind"
    out += ["", "### By depth", ""]
    out += image(title, charts.trend(title, "instructions per simulation", [f"D = {x}" for x in d["depths"]],
                                     {k: [v.get(x) for x in d["depths"]] for k, v in series.items()}),
                 f"{title}: " + "; ".join(f"{k} at D = 32 {num(v.get(32))}" for k, v in series.items()))
    out += ["", "<details>", "<summary>Charts: every depth under both counters (6 charts)</summary>", ""]
    for counter in ("callgrind", "perf"):
        for depth in d["depths"]:
            sel = [r for r in rows if r["depth"] == depth and r["counter"] == counter and r["policy"] == "fixed"]
            if not sel:
                continue
            labs = [f"{r['engine']} {r['label']}" for r in sel]
            title = f"One search sim at D = {depth}, {counter}"
            out += [""]
            out += image(title, charts.engine_bars(title, "instructions per simulation",
                                                   [(lab, r["instructions"]) for lab, r in zip(labs, sel)]),
                         alt_of(title, labs, [r["instructions"] for r in sel]))
    out += ["", "</details>"]

    sm = sim["sameness"]
    out += ["", "## Same actions, same leaves?", "",
            f"Each depth runs {sm['sims']} simulations ({len(sim['roots'])} roots x {d['per_root']}). gaussian's mark "
            f"and fork children give the same hash at every depth"
            f"{'' if all(r['mark_equals_fork'] for r in sm['per_depth']) else ' (NOT at every depth: see the table)'}, "
            "with explicit and with automatic payment, and after every run all "
            f"{len(sim['roots'])} roots hold the same live bytes as before it.", "",
            "| Depth | gaussian hash, explicit payment | gaussian hash, automatic payment | dirac hash (every decision posed) "
            "| Simulations that differ (explicit / automatic) | Roots they come from |",
            "|---:|---|---|---|---:|---|"]
    for row in sm["per_depth"]:
        out.append(f"| {row['depth']} | `{row['gaussian']}` | `{row['gaussian_autopay']}` | `{row['dirac']}` | "
                   f"{row['differ']} / {row['differ_autopay']} | {', '.join(str(x) for x in row['roots']) or 'none'} |")
    out += ["", "Why they differ: " + sm["why"], "",
            f"With dirac's default elision the hashes differ at every depth by construction: an elided rollout runs on "
            "through single-option decisions after its last counted one, so its leaf is later in the game "
            f"(common decisions per sim at D = 0: {sm['elided_progress'][0]:.2f}, D = 8: {sm['elided_progress'][1]:.2f}, "
            f"D = 32: {sm['elided_progress'][2]:.2f}).", ""]

    st = sim["stages"]
    out += ["## The path each engine takes (D = 8)", "",
            "Where one simulation at D = 8 spends its instructions, from Callgrind self cost per function, differenced "
            "like the totals and grouped into stages by function name. Rollout decisions break into advance, "
            "state-based actions and triggers, view or cache refresh, legal-option generation and the policy read; "
            "the grouping is by name pattern, so a stage's figure is close, not exact. dirac's table comes from the "
            "same untracked driver, so it is not reproducible from this repository.", ""]
    for key, label in (("gaussian mark", "gaussian, child by mark"), ("gaussian fork", "gaussian, child by fork"),
                       ("gaussian mark, automatic payment", "gaussian, child by mark, automatic payment"),
                       ("dirac", "dirac, child by fork, every decision posed")):
        t = st[key]
        out += [f"### {label}", ""]
        out += stage_path(key, t["stages"])
        out += ["", "| Stage | Instructions per sim | Share | Top functions (instructions) |", "|---|---:|---:|---|"]
        for x in t["stages"]:
            tops = "; ".join(f"`{f}` {v:,}" for f, v in x["top"][:3]) or "none"
            out.append(f"| {x['label']} | {x['instructions']:,} | {x['share']:.1f}% | {tops} |")
        out.append("")
    labels = [x["label"] for x in st["gaussian mark"]["stages"]]
    groups_ = []
    for lab in labels:
        vals = {}
        for key, eng in (("gaussian mark", "gaussian mark"), ("gaussian fork", "gaussian fork"), ("dirac", "dirac")):
            hit = [x for x in st[key]["stages"] if x["label"] == lab]
            vals[eng] = hit[0]["instructions"] if hit and hit[0]["instructions"] > 0 else None
        groups_.append((lab, vals))
    out += ["### Side by side", "", "| Stage | gaussian mark | gaussian fork | dirac | Gap, gaussian mark / dirac | On |",
            "|---|---:|---:|---:|---:|---|"]
    for lab, v in groups_:
        gm, gf, dv = v["gaussian mark"], v["gaussian fork"], v["dirac"]
        gap = f"{gm / dv:,.1f}x" if gm and dv else "-"
        on = "both" if (gm or gf) and dv else ("gaussian only" if (gm or gf) else "dirac only")
        out.append(f"| {lab} | {num(gm)} | {num(gf)} | {num(dv)} | {gap} | {on} |")
    title = "Search sim at D = 8, stage by stage, callgrind"
    out += [""] + image(title, charts.grouped_bars(title, "instructions per simulation", groups_,
                                                   ["gaussian mark", "gaussian fork", "dirac"]),
                        f"{title}: " + "; ".join(f"{lab} gaussian mark {num(v['gaussian mark'])}, dirac {num(v['dirac'])}"
                                                 for lab, v in groups_))
    out += ["", "## What this means", ""]
    out += [f"{i + 1}. {m}" for i, m in enumerate(sim["meaning"])]

    pay = sim["payment"]
    out += ["", "## Payment is its own axis", "",
            "dirac always pays automatically. gaussian measures both: explicit payment, where every cast goes through "
            "mana-window decisions the fixed policy answers, and the engine's automatic payment (`Options { autopay }`, "
            "05), where the mana window is never posed. The two give the same game and the same leaves.", "",
            "| Measure | gaussian, explicit payment | gaussian, automatic payment |", "|---|---:|---:|",
            f"| Posed decisions per game (fixed game) | {g['posed'][0]:,} | {pay['autopay_posed']:,} |",
            f"| Mana-window decisions per game | {g['counts']['mana'][0]} | 0 |",
            f"| Share of a D = 8 simulation's posed decisions that are mana windows | {pay['posed_share']:.1f}% | 0.0% |"]
    for k, (ex, au) in pay["rows"].items():
        out.append(f"| Instructions per sim, {k} | {num(ex)} | {num(au)} ({100 * (au - ex) / ex:+.1f}%) |")
    out += ["", "Automatic payment saves little per simulation: the mana window's listing and answer go, but the engine "
            "still plans each payment.", ""]

    rnd = sim["random"]
    out += ["## Random policy", "", rnd["definition"], "",
            "| Engine | Cell | Posed decisions | Elided | Turns | Game over | Instructions per game | "
            "Per decision (posed + elided) |", "|---|---|---:|---:|---:|---|---:|---:|"]
    for r in rnd["rows"]:
        out.append(f"| {r['engine']} | plain, random policy seed {rnd['seed']}, {r['payment']} payment, "
                   f"{r['counter']}{', ' + r['elision'] if r.get('elision') else ''}"
                   f"{'; not reproducible from this repository' if r['engine'] == 'dirac' else ''} | {r['posed']:,} | "
                   f"{r.get('elided', 0):,} | {r['turns']} | "
                   f"{'yes' if r['over'] else 'no (turn cap)'} | {num(r.get('per_game'))} | {num(r.get('per_decision'))} |")
    out += ["", "First decision where the two engines' option lists differ: " + rnd["first_difference"], "",
            rnd["gate"], ""]

    cm = sim["commander"]
    out += ["## Four-seat Commander", "", cm["definition"], "", "| What | Status |", "|---|---|"]
    out += [f"| {k} | {v} |" for k, v in cm["status"]]

    out += ["", "## Cells not run", "", "| Cell | Why |", "|---|---|"]
    out += [f"| {c} | {w} |" for c, w in sim["not_run"]]
    out += ["", "## Findings for the engine API", ""]
    out += [f"- {f}" for f in sim["api_findings"]]
    out += ["", "### Search sim references", "",
            "- [14 speed and allocation](../hld/14-speed-alloc.md): how instructions are counted.",
            "- [results](#bench-results): `search_mark`, `search_fork` and `real_game`, the single-step benches.",
            f"- dirac's search API at gorge [`{sim['gorge_commit'][:10]}`]({GORGE}): `dirac/driver.go` (`Rollout.Fork`, "
            "`Rollout.Play`), `dirac/statecopy.go` (`CopyFrom`, the fork pool), `dirac/README.md` (`Config.NoElide`).",
            "- gaussian: `crates/gx-bench/src/search_sim.rs` (the sim and both child methods), `real_game.rs` (the "
            "game and policy), `tools/bench/run.py` (the differenced counts)."]
    return out

# ---------------------------------------------------------------------------
# The two pages.

# Old page -> new home, for links written against the retired pages (generators, notes, docs).
MOVED = [
    ("README.md#how-to-read-these-numbers", "methods.md#how-to-read-these-numbers"),
    ("compare.md#not-like-for-like", "README.md#not-like-for-like"),
    ("results.md#", "methods.md#"), ("search-sim.md#", "methods.md#"), ("scaling.md#", "methods.md#"),
    ("compare.md#", "methods.md#"), ("audit.md#", "methods.md#"),
    ("results.md)", "methods.md#bench-results)"), ("compare.md)", "methods.md#reference-engines)"),
    ("search-sim.md)", "methods.md#search-sim)"), ("scaling.md)", "methods.md#scaling-with-the-board)"),
    ("audit.md)", "methods.md#number-audit)"), ("README.md)", "methods.md#how-a-number-is-taken)"),
]


def relink(text, prefix=""):
    """Rewrites a link to a retired bench page to its new home; `prefix` is the path to docs/bench/
    from the linking page ("" on the bench pages, "../bench/" elsewhere)."""
    for old, new in MOVED:
        text = text.replace(f"]({prefix}{old}", f"]({prefix}{new}")
    return text


def demote(lines, by=1):
    """Every Markdown heading outside a code fence one level deeper."""
    out, fence = [], False
    for ln in lines:
        if ln.startswith("```"):
            fence = not fence
        elif not fence and re.match(r"#{1,5} ", ln):
            ln = "#" * by + ln
        out.append(ln)
    return out


def fold_tables(lines, keep_open=5, head=""):
    """Puts every table of more than `keep_open` rows in a closed fold (docs/README.md rule 2).
    A `FOLD: summary` line just before a table names the fold and folds it whatever its size; otherwise the summary says
    "Full numbers" (or "Full table" when no column is numeric) and the heading it sits under."""
    out, i, fence, depth, summary = [], 0, False, 0, None
    while i < len(lines):
        ln = lines[i]
        if ln.startswith("```"):
            fence = not fence
        if fence or ln.startswith("```"):
            out.append(ln)
            i += 1
            continue
        if ln.startswith("FOLD: "):
            summary = ln[6:]
            i += 1
            continue
        m = re.match(r"#{2,6} (.*)", ln)
        if m:
            head = m.group(1)
        depth += ln.startswith("<details>") - ln.startswith("</details>")
        if ln.startswith("|"):
            j = i
            while j < len(lines) and lines[j].startswith("|"):
                j += 1
            block, rows = lines[i:j], j - i - 2
            if (rows > keep_open or summary is not None) and depth == 0:
                if summary is None:
                    kind = "Full numbers" if "---:" in block[1] else "Full table"
                    what = re.sub(r"^\d+\.\s*", "", head)
                    what = what[:1].lower() + what[1:] if what and not what.startswith("`") else what
                    summary = f"{kind}: {what}, {rows} rows" if what else f"{kind}: {rows} rows"
                block = ["<details>", f"<summary>{summary}</summary>", ""] + block + ["", "</details>"]
            if out and out[-1] != "":
                out.append("")
            out += block
            summary = None
            i = j
            continue
        out.append(ln)
        i += 1
    return out


# Under this ratio a "1.0x" hides the difference, so ratio_words prints it as a percentage.
NEAR = 1.1


def ratio_words(g, others, better="fewer"):
    """'1.2x fewer than dirac, 10x fewer than gorge' style phrases for gaussian against each engine."""
    parts = []
    for e, v in others:
        if v is None or g is None:
            continue
        if g == v:
            parts.append(f"level with {e}")
        elif g < v:
            parts.append(f"{100 * (v - g) / v:.0f}% {better} than {e}" if v / g < NEAR else
                         f"{fmt_ratio(v / g)} {better} than {e}")
        else:
            parts.append(f"{100 * (g - v) / v:.0f}% more than {e}" if g / v < NEAR else
                         f"{fmt_ratio(g / v)} more than {e}")
    return ", ".join(parts)


def fmt_ratio(r):
    return f"{r:.1f}x" if r < 10 else f"{r:.0f}x"


def short_num(v):
    """A headline figure: 14,756; 804k; 30.5M."""
    if v >= 1e6:
        return f"{v / 1e6:.1f}M"
    if v >= 1e5:
        return f"{v / 1e3:.0f}k"
    return f"{v:,.0f}"


def tiles(items):
    """The stat tiles at the top of the speed page: raw HTML the site styles (.stats); GitHub shows it plainly."""
    out = ['<div class="stats">']
    for q, v, unit, cmp_, href in items:
        out.append(f'<a class="stat" href="#{href}"><span class="stat-q">{q}</span>'
                   f'<span class="stat-v">{v}</span><span class="stat-u">{unit}</span>'
                   f'<span class="stat-c">{cmp_}</span></a>')
    out.append("</div>")
    return ["".join(out)]


def render_speed(doc, ref, sim, scaling):
    """docs/bench/README.md: how fast is gaussian, one chart per question."""
    rows = by_key(doc)
    glance = at_a_glance(doc, ref)
    out = ["# How fast is gaussian", "",
           "What gaussian costs to run, counted so anyone can re-make it: machine instructions per unit of work, heap "
           "allocations, search, and whole games, where fewer is faster. gaussian's counts are the bench baseline the "
           f"pins bot measured at `{doc['commit'][:10]}` on {doc.get('date') or 'an unrecorded date'}, "
           f"{doc.get('build', R.build_profile())}, and re-measures as main moves; wall time and the other engines "
           "are older hand-run measurements, each marked with its commit, its date and stale. How a number is taken: "
           "[methods and data](methods.md).", ""]
    if glance is None:
        return "\n".join(out) + "\n"
    IMAGES.pop("one-search-sim-at-depth-8", None)  # the search section's charts replace it
    v = {q: vals for q, (_, _, vals) in glance["rows"].items()}
    dpg = ref.get("gaussian_real_game", {}).get("decisions_per_game")
    dec, trymove, game = (v["One pass-only decision"], v["Try one move, take it back"],
                          v["One real game, same decks"])

    def vs(vals):
        return ratio_words(vals["gaussian"], [(e, vals[e]) for e in ("dirac", "gorge")])
    out += tiles(speed_sections.tiles_items(rows, v, vs, dpg, ref, ratio_words, short_num, num))
    out += ["", glance["verdict"] + f" Every dirac and gorge figure was taken at gorge `{ref['commit'][:10]}` on "
            f"{notes.REFERENCE_TAKEN}, is stale against today's gaussian and is not reproducible from this repository "
            "([why](methods.md#method-and-sources)).", ""]
    out += speed_sections.measure_table(doc, rows, ref, num, short_num)

    def method(summary, lines):
        return ["<details>", f"<summary>{summary}</summary>", ""] + lines + ["", "</details>", ""]

    out += speed_sections.commander_section(rows, ref, image, chart, ratio_words,
                                            DESC["real_cmdr_game"][1], num)
    out += speed_sections.search_section(rows, sim, image, ratio_words, num)
    # 1. one decision
    turn = v["One pass-only turn"]
    alloc = v["Allocations per decision"]
    out += ["## What does one decision cost?", "",
            f"**gaussian answers a pass in {dec['gaussian']:,.0f} instructions: {vs(dec)}.**", ""]
    out += glance["charts"]["One pass-only decision"] + [""]
    out += method("How it is measured: the pass-only game, per turn, allocations", [
        f"One posed decision of a four-seat game where every seat passes: {glance['why']['One pass-only decision']}. "
        f"A pass-only turn is that times decisions per turn ({glance['why']['One pass-only turn'].split('(')[1].split(')')[0]}). "
        f"Allocations are {glance['why']['Allocations per decision']}.", ""]
        + glance["charts"]["One pass-only turn"] + [""] + glance["charts"]["Allocations per decision"])
    # 2. trying a move
    ds = next(r for r in ref["rows"] if r["id"] == "search" and r["engine"] == "dirac")
    gs = next(r for r in ref["rows"] if r["id"] == "search" and r["engine"] == "gorge")
    sm, sf = rows[("search_mark", 4)]["instructions"], rows[("search_fork", 4)]["instructions"]
    title = "Per action tried, Callgrind Ir"
    out += ["## What does trying a move cost?", "",
            f"**Undo makes a search step cheap: {sm:,.0f} instructions to try one move and take it back, "
            f"{fmt_ratio(ds['callgrind'] / sm)} fewer than dirac's copy-and-drop.** Copying is where gaussian pays: "
            "its state is larger, so a whole search sim still costs more than dirac's.", ""]
    out += chart(title, ["dirac fork", "gaussian mark", "gaussian fork", "gorge fork"],
                 [ds["callgrind"], sm, sf, gs["callgrind"]]) + [""]
    out += method("How it is measured: copy cost, state size, the search sim at depth 8", [
        f"One action tried at a main-phase priority, four seats: {glance['why']['Try one move, take it back']}. "
        f"Copying one state: {glance['why']['Copy one mid-game state']}. Bytes: {glance['why']['Bytes of one game']}. "
        f"Search sim: {glance['why']['One search sim, depth 8']}.", ""]
        + glance["charts"]["Copy one mid-game state"] + [""] + glance["charts"]["Bytes of one game"])
    # 3. whole game
    out += ["## What does a whole game cost?", "",
            f"**On the identical 23-turn game of real cards, gaussian spends {short_num(game['gaussian'])} "
            f"instructions: {vs(game)}.**", ""]
    out += glance["charts"]["One real game, same decks"] + [""]
    out += method("How it is measured: the same game on three engines", [
        glance["why"]["One real game, same decks"][:1].upper() + glance["why"]["One real game, same decks"][1:] + "."])
    # 4. how the number has moved from baseline to baseline
    out += speed_sections.history_section(speed_sections.history(doc, ref, HISTORY, load), image, doc)
    # 5. where the instructions go
    out += speed_sections.symbols_section(doc, image)
    # 6. scaling
    if scaling:
        pf = scaling_page.fit_of(scaling, "gaussian", "perms", "pass")
        dpf = scaling_page.fit_of(scaling, "dirac", "perms", "pass")
        out += ["## How does cost grow with the board?", "",
                f"**A pass on gaussian grows by {num(pf['slope'], 1)} instructions per added permanent, dirac's by "
                f"{num(dpf['slope'], 1)}, measured at `{str(scaling['commits']['gaussian'])[:10]}`: the gap widened "
                "with the board.** Stale: the sweep was last run on " + notes.REFERENCE_TAKEN + ", before most of the "
                "gated rows' fall above. The growth is bookkeeping that runs though nothing changed; the "
                "[scaling sweep](methods.md#scaling-with-the-board) names it and re-runs it (`tools/bench/scale.py`).", ""]
        out += scaling_page.axis_chart(scaling, image, "perms", "pass") + [""]
        out += method("How it is measured: one axis swept from a fixed base", [
            f"Each axis is swept on its own from a base of {scaling['base']['seats']} seats and "
            f"{scaling['base']['perms']} creatures each, on gaussian and on dirac, and fitted to a line; Callgrind `Ir` "
            "per decision. The other five axes, the slopes and the crossings are in "
            "[methods and data](methods.md#scaling-with-the-board)."])
    # the full table
    out += ["## Every engine-to-engine number", "",
            "Eight questions, each number with its ratio to the best of the three. gaussian's column is this "
            f"baseline; dirac's and gorge's were taken at gorge `{ref['commit'][:10]}` on {notes.REFERENCE_TAKEN} and "
            "are stale.", "",
            "<details>", "<summary>Full numbers: eight questions on three engines, and why each is or is not like for like</summary>", ""]
    out += glance["table"]
    out += ["", "</details>", ""] + notes.ENGINES.splitlines() + ["", "## Not like for like", "",
            "The rows above compare the same work, with these differences:", ""] + NOT_LIKE
    out += [""] + speed_sections.remake_section()
    out += ["## More", "",
            "- [Methods and data](methods.md): what each bench measures, every result table, the reference-engine detail, "
            "the search sim, the scaling sweep, the number audit and the history.",
            "- [Profiling tools](profiling.md): which profiler answers which question, exact commands on gaussian, and "
            "the measurement rules.",
            "- [Commander games](commander-games.md): one four-seat table of the committed M1 lists, phase by phase and "
            "symbol by symbol, generated by `tools/bench/cmdr_profile.py`.",
            f"- [Games on real hardware]({notes.WALL['report']}): the {notes.WALL['date']} wall-clock run of four "
            "engines, every row and how it was taken.",
            "- [Policy cost](../policy-cost.md): what each bot policy costs per decision.",
            "- [14 speed and allocation](../hld/14-speed-alloc.md): why speed is counted in instructions."]
    return relink("\n".join(fold_tables(out))) + "\n"


def method_parts():
    """notes.METHOD split into {heading: lines}."""
    parts, cur = {}, None
    for ln in notes.METHOD.splitlines():
        if ln.startswith("## "):
            cur = ln[3:]
            parts[cur] = []
        elif cur:
            parts[cur].append(ln)
    return parts


def render_methods(doc, ref, sim, scaling):
    """docs/bench/methods.md: the reference material behind the speed page."""
    mp = method_parts()
    out = ["# Methods and data", "",
           "What each bench measures, how it is counted, and every number behind [how fast is gaussian](README.md). "
           "Generated by `tools/bench/page.py` from the bench JSON under [`spec`](../hld/spec/bench-baseline.json); "
           "do not edit by hand. Detail sits in folds: open the one you need.", "",
           "## How a number is taken", ""]
    for ln in mp["How a number is taken"]:
        if ln.startswith("| Step |"):
            out.append("FOLD: Commands: run the suite, one bench, a comparison, a new baseline")
        out.append(ln)
    out += ["## How to read these numbers", ""] + mp["How to read these numbers"]
    out += ["## Backends", ""] + mp["Backends"]
    out += ["## The benches", "", "Each group below shows the loop it measures; its fold holds every bench with its "
            "four- and eight-seat count.", ""]
    out += demote(groups(doc))
    out += ["### Every registered bench", ""] + ["FOLD: Full table: every registered bench, its unit and seats"] \
        + mp["The benches"]
    out += ["## Bench results", ""] + demote(results_sections(doc))
    out += ["", "## Reference engines", ""] + demote(compare_sections(doc, ref))
    if sim:
        out += ["", "## Search sim", ""] + demote(search_sim_sections(sim))
    if scaling:
        text = scaling_page.render(scaling, image).splitlines()
        out += ["", "## Scaling with the board", ""] + demote(text[2:])
    out += ["", "## Number audit", "", f"*Number audit at the baseline measured at `{str(doc['commit'])[:10]}`.*", ""]
    out += demote(notes.AUDIT.splitlines())
    out += [""] + trend(doc, ref)
    out += ["## Continuous soak", ""] + mp["Continuous soak"] + [""]
    g = doc.get("gate") or {}
    extra = json.load(open(GATE_ROWS))["rows"] if os.path.exists(GATE_ROWS) else []
    gated = list(g.get("rows", [])) + [k for k in extra if k not in g.get("rows", [])]
    out += ["## Cadence and budgets", ""] + [ln.format(mode=g.get("mode", "report"), tolerance=g.get("tolerance_pct"),
                                                         rows=", ".join(f"`{k}`" for k in gated))
                                             for ln in mp["Cadence and budgets"]]
    return relink("\n".join(fold_tables(out))).rstrip("\n") + "\n"


def provenance(ctx):
    """(counter, commit, build, command) of one number in the bench JSON, from where it sits: gaussian's
    numbers re-make with the refresh command; a reference engine's name its own command only where
    `bench-reference.json` marks the row reproducible from the pinned public source."""
    doc, row, field, path = ctx["doc"], ctx["row"] or {}, ctx["field"], ctx["path"]
    if ctx["file"].endswith("history.json"):
        # docs/bench/history.json: one entry per baseline, its own commit and build, Callgrind Ir per unit
        return "callgrind", row.get("commit"), row.get("build"), manifest.REFRESH
    engine = row.get("engine") or next((x for x in path if x in ("dirac", "gorge", "gaussian")), None) \
        or ("dirac" if path[:1] == ("pod",) else "gaussian")
    if ctx["file"].endswith("bench-reference.json") and path[:1] == ("history",):
        engine = "gaussian"
    counter = row.get("counter") or row.get("backend") or (doc.get("backend") if path[:1] == ("results",) else None)
    if path[:1] == ("fallback",):
        counter = "perf instructions:u"
    counter = f"{counter} {field}" if counter and field not in ("instructions",) else (counter or field)
    commits = doc.get("commits") or {}
    if engine == "gaussian":
        commit = row.get("commit") or doc.get("gaussian_commit") or commits.get("gaussian") or doc.get("commit")
        build = row.get("build") or doc.get("gaussian_build") or doc.get("build")
        return counter, commit, build, manifest.REFRESH
    commit = row.get("commit") or doc.get("gorge_commit") or commits.get("dirac") or doc.get("commit")
    build = row.get("build") or doc.get("go_build") or doc.get("build")
    rep = row.get("reproduce") or {}
    command = rep.get("command") if row.get("reproducible") else manifest.NOT_REPRODUCIBLE
    return counter, commit, build, command


def load(path):
    return manifest.load(path, provenance)


def optional(path):
    return load(path) if os.path.exists(path) else None


PAGES = ((PAGE, lambda doc: render_speed(doc, load(REFERENCE), optional(SEARCH_SIM), optional(SCALING))),
         (METHODS, lambda doc: render_methods(doc, load(REFERENCE), optional(SEARCH_SIM), optional(SCALING))))


def meta(doc, ref):
    """The footer facts of a bench page: the baseline's commit, date, build and tools."""
    fb = doc.get("fallback") or {}
    return {"commit": str(doc.get("commit", "")), "date": doc.get("date"), "build": doc.get("build"),
            "env": doc.get("env"), "fallback_env": fb.get("env"), "command": manifest.REFRESH, "whole_page": True,
            "tree": doc.get("tree"), "binary_sha256": doc.get("binary_sha256"),
            "reference": f"Reference engines: gorge and dirac at gorge `{str(ref['commit'])[:10]}`; their numbers are "
                         f"{manifest.NOT_REPRODUCIBLE} unless a row says so."}


def build(doc, entries=None):
    """{path: text} of every page and chart, generated afresh; each page's manifest entry goes into
    `entries` when given."""
    IMAGES.clear()
    out = {}
    ref = load(REFERENCE)
    for path, make in PAGES:
        manifest.begin()
        text = make(doc)
        if text is None:
            continue
        m = meta(doc, ref)
        text = text.rstrip("\n") + "\n" + "\n".join(manifest.footer(m, "../hld/spec/bench-manifest.json")) + "\n"
        out[path] = text
        if entries is not None:
            entries[manifest.rel(path)] = manifest.entry(path, "tools/bench/page.py", text, m)
    for name, svg in sorted(IMAGES.items()):
        out[os.path.join(IMG, name + ".svg")] = svg + "\n"
    return out


def history_text(doc):
    """docs/bench/history.json's text: the bot's baselines, oldest first, with the baseline being
    rendered appended (speed_sections.history). Sorted keys and one space of indent, so it diffs entry by
    entry and a second run writes the same bytes."""
    hist = speed_sections.history(doc, load(REFERENCE), HISTORY, load)
    return json.dumps({"_about": speed_sections.HISTORY_ABOUT, "baselines": hist},
                      indent=1, sort_keys=True) + "\n"


def check():
    """None when the pages, charts and manifest rows match the JSON and every number on the docs pages is
    a manifest value (manifest.check), else the problem."""
    if not os.path.exists(BASELINE):
        return None
    doc = load(BASELINE)
    if not os.path.exists(HISTORY):
        return "docs/bench/history.json lacks the baseline's commit: run tools/bench/page.py"
    with open(HISTORY, encoding="utf-8") as f:
        have = f.read()
    try:
        last = (json.loads(have).get("baselines") or [{}])[-1].get("commit")
    except ValueError:
        last = None
    if last != doc.get("commit"):
        return "docs/bench/history.json lacks the baseline's commit: run tools/bench/page.py"
    if have != history_text(doc):
        return "docs/bench/history.json disagrees with the bench JSON: run tools/bench/page.py"
    import prose_pins as pins  # noqa: E402 (bench-row pins in prose)
    err = pins.check()
    if err:
        return err
    entries = {}
    want = build(doc, entries)
    for path, text in want.items():
        rel = os.path.relpath(path, ROOT)
        if not os.path.exists(path):
            return f"{rel} is missing: run tools/bench/page.py"
        with open(path, encoding="utf-8") as f:
            if f.read() != text:
                return f"{rel} disagrees with the bench JSON: run tools/bench/page.py"
    if os.path.isdir(IMG):
        for name in os.listdir(IMG):
            # This page's chart is written by tools/bench/cmdr_profile.py, not by page.py.
            if os.path.join(IMG, name) not in want and name not in FOREIGN_IMAGES:
                return f"docs/bench/img/{name} is stale: run tools/bench/page.py"
    st = manifest.stale(entries)
    if st:
        return "\n  ".join(st)
    import article_charts  # noqa: E402 (the articles' generated blocks and figures)
    err = article_charts.check()
    if err:
        return err
    import policy_cost_page  # noqa: E402 (docs/policy-cost.md and its figure)
    err = policy_cost_page.check()
    if err:
        return err
    problems = manifest.check()
    if problems:
        return ("a number on a docs page is not in docs/hld/spec/bench-manifest.json and its line names no commit "
                "(generate it, or say `measured at <commit>` on its line):\n  " + "\n  ".join(problems))
    return None


# Charts in IMG that another tool writes: page.py neither writes nor prunes them.
FOREIGN_IMAGES = ("commander-games.svg",
                  # flows with no moving number, drawn once by a script outside the repo (tools/bench/figures.py)
                  "flow-search-sim.svg", "flow-how-a-number-is-taken.svg", "flow-playing-loop.svg",
                  "flow-searching-loop.svg", "flow-bookkeeping-loop.svg", "flow-import.svg",
                  "flow-profiling-chooser.svg")


def prune_images(want=None):
    """Remove the charts in IMG that the pages no longer draw (a "moved since" chart once no row moved),
    exactly the files check() calls stale. article_charts.py calls it too, so the pins step is clean
    whichever of the two writers ran last."""
    if want is None:
        want = build(load(BASELINE), {})
    if not os.path.isdir(IMG):
        return
    for name in os.listdir(IMG):
        path = os.path.join(IMG, name)
        if path not in want and name not in FOREIGN_IMAGES:
            os.remove(path)


def main():
    if sys.argv[1:] == ["--check"]:
        err = check()
        if err:
            print(f"bench page: {err}")
            return 1
        print("bench page: matches the baseline")
        return 0
    if sys.argv[1:] == ["--numbers"]:
        problems = manifest.check()
        print("\n".join(problems) if problems else "bench page: every number on the docs pages is a manifest value")
        return 1 if problems else 0
    doc = load(BASELINE)
    os.makedirs(IMG, exist_ok=True)
    hist_text = history_text(doc)
    with open(HISTORY, "w", encoding="utf-8") as f:
        f.write(hist_text)
    import prose_pins as pins  # noqa: E402 (`now` pins follow the baseline just appended)
    pins.scan(write=True)
    entries = {}
    want = build(doc, entries)
    prune_images(want)
    for path, text in want.items():
        with open(path, "w", encoding="utf-8") as f:
            f.write(text)
        if path.endswith(".md"):
            print(f"bench page: wrote {os.path.relpath(path, ROOT)}")
    manifest.update(entries)
    print(f"bench page: wrote {os.path.relpath(HISTORY, ROOT)} "
          f"({len(json.loads(hist_text)['baselines'])} baselines)")
    print(f"bench page: wrote {manifest.rel(manifest.PATH)} ({sum(len(e['rows']) for e in entries.values())} rows)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
