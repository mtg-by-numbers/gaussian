#!/usr/bin/env python3
"""Generate docs/bench/results.md and compare.md from docs/hld/spec/bench-baseline.json.

  python3 tools/bench/page.py            # rewrite the page
  python3 tools/bench/page.py --check    # exit 1 if the page and the JSON disagree

The numbers live in the JSON only (D8); the page is generated from it, and the
site build runs the check so the two cannot drift.
"""

import json
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
BASELINE = os.path.join(ROOT, "docs", "hld", "spec", "bench-baseline.json")
PAGE = os.path.join(ROOT, "docs", "bench", "results.md")
COMPARE = os.path.join(ROOT, "docs", "bench", "compare.md")
REFERENCE = os.path.join(ROOT, "docs", "hld", "spec", "bench-reference.json")
GORGE = "https://github.com/adams-shaun/gorge/tree/28d54c578e2addac839f9cc5b159087290a9160e"

ORDER = ["transition", "cast_resolve", "trigger_wipe", "trigger_wipe4", "replace_choice", "fork",
         "search_mark", "search_fork", "undo_1", "undo_16", "undo_256", "derive_dirty1", "derive_full",
         "legal", "blob"]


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
LOOPS = {
    PLAYING: ["flowchart LR",
              '  D{"decision posed"} -->|"apply entry 0"| E["events emitted"]',
              '  E --> S["step: state-based actions"]',
              '  S -->|"next decision"| D'],
    SEARCHING: ["flowchart LR",
                '  R{"priority root"} --> M["open mark"]',
                '  M --> A["apply one action"]',
                '  A --> B["roll back"]',
                '  B -->|"search_mark"| R',
                '  R --> F[("fork: copy")]',
                '  F --> A2["apply one action"]',
                '  A2 -->|"search_fork: drop"| R'],
    BOOKKEEPING: ["flowchart LR",
                  '  M["open mark"] --> E["emit k events"]',
                  '  E --> B["roll back"]',
                  '  B -->|"per event"| M',
                  '  T["tap one"] --> P["pull chars"]',
                  '  P -->|"derive_dirty1"| T'],
    IMPORT: ["flowchart LR",
             '  S[("store")] -->|"encode"| X[("blob bytes")]',
             '  X -->|"decode"| C[("second store")]'],
}


def num(v, nd=0):
    return "waiting" if v is None else f"{v:,.{nd}f}"


def cheaper(mark, fork):
    return "mark and rollback" if mark < fork else "fork and discard"


def by_key(doc):
    return {(r["bench"], r["seats"]): r for r in doc["results"]}


def chart(title, labels, values, axis="instructions"):
    top = max(values) if values else 1
    hi = int(top * 1.15) + 1
    xs = ", ".join(f'"{x}"' for x in labels)
    ys = ", ".join(str(round(v)) if abs(v) >= 100 else f"{v:g}" for v in values)
    return ["```mermaid", "xychart-beta", f'  title "{title}"', f"  x-axis [{xs}]",
            f'  y-axis "{axis}" 0 --> {hi}', f"  bar [{ys}]", "```"]


def groups(doc):
    """The benches under the four headings, each with its plain description."""
    rows = by_key(doc)
    out = []
    for head, blurb in GROUPS:
        names = [n for n in ORDER if DESC.get(n, (None,))[0] == head and (n, 4) in rows]
        if not names:
            continue
        out += [f"## {head}", "", blurb, "",
                "| Bench | What a player would see | One unit | Stands for | 4 seats | 8 seats |",
                "|---|---|---|---|---:|---:|"]
        for n in names:
            _, sees, unit, use = DESC[n]
            b = rows.get((n, 8))
            out.append(f"| `{n}` | {sees} | {unit} | {use} | {num(rows[(n, 4)].get('instructions'))} "
                       f"| {num(b.get('instructions') if b else None)} |")
        if head in LOOPS:
            out += ["", "The measured loop:", "", "```mermaid"] + LOOPS[head] + ["```"]
        out.append("")
    return out


def trend(doc, ref):
    """The committed baselines from bench-reference.json's history, with what moved them."""
    hist = list(ref.get("history", {}).get("baselines", []))
    if not hist:
        return []
    keys = [("transition", "`transition` (per decision)"), ("search_mark", "`search_mark` (per action tried)"),
            ("cast_resolve", "`cast_resolve` (per cycle)")]
    rows = by_key(doc)
    if hist[-1]["commit"] != doc["commit"]:
        hist.append({"pr": None, "change": "this baseline (not yet in the history)", "commit": doc["commit"],
                     **{k: rows[(k, 4)]["instructions"] for k, _ in keys if (k, 4) in rows}})
    out = ["## How the numbers moved", "",
           "Each committed baseline, the change that moved it (its pull request subject, from the git history of "
           "`bench-baseline.json`, kept in [`bench-reference.json`](../hld/spec/bench-reference.json)), Callgrind `Ir` "
           "per unit at four seats.", "",
           "| Baseline | Change | " + " | ".join(lab for _, lab in keys) + " |", "|---|---|" + "---:|" * len(keys)]
    for h in hist:
        tag = f"#{h['pr']}" if h.get("pr") else f"`{h['commit'][:10]}`"
        out.append(f"| {tag} | {h['change']} | " + " | ".join(num(h.get(k)) for k, _ in keys) + " |")
    first = hist[0]
    out += ["", f"The same, as a share of the first baseline ({'#' + str(first['pr']) if first.get('pr') else 'first'} = 100); "
            "lines in table order: " + ", ".join(f"`{k}`" for k, _ in keys) + ".", "",
            "```mermaid", "xychart-beta", '  title "Instructions per unit, first baseline = 100"',
            "  x-axis [" + ", ".join(f'"PR {h["pr"]}"' if h.get("pr") else '"now"' for h in hist) + "]",
            '  y-axis "percent of first" 0 --> 110']
    for k, _ in keys:
        out.append("  line [" + ", ".join(f"{100 * h[k] / first[k]:.1f}" for h in hist) + "]")
    out += ["```", ""]
    return out


def render(doc):
    rows = by_key(doc)
    out = ["# Bench results", "",
           f"Generated by `tools/bench/page.py` from [`bench-baseline.json`](../hld/spec/bench-baseline.json) "
           f"(commit `{doc['commit'][:10]}`, backend `{doc['backend']}`); do not edit by hand. "
           "Every number is Callgrind instructions per unit unless a section says otherwise: "
           "[how to read these numbers](README.md#how-to-read-these-numbers). Against gorge and dirac: "
           "[comparison](compare.md). How the numbers are taken: [14](../hld/14-speed-alloc.md#measured).", ""]
    out += groups(doc)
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
    out += [""] + trend(doc, load(REFERENCE))[:-1]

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
            labels, vals = [], []
            for k in trio:
                labels += [f"{k[0]} Ir", f"{k[0]} perf"]
                vals += [val(*k), fbv[k]]
            out += chart("Four seats: Callgrind Ir and perf instructions:u", labels, vals)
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
        out += chart("Instructions per action tried", [p[0] for p in pairs], [p[1] for p in pairs])
    undo = [(f"k = {k}", val(f"undo_{k}", 4)) for k in (1, 16, 256)]
    if all(v is not None for _, v in undo):
        out += ["", "## Undo per event", "", "Open a mark, emit k events, roll back; per event, four seats.", ""]
        out += chart("Instructions per event under one mark", [u[0] for u in undo], [u[1] for u in undo])
    seats = [(f"{n} {s} seats", val(n, s)) for n in ("transition", "legal") for s in (4, 8)]
    if all(v is not None for _, v in seats):
        out += ["", "## Four seats against eight", ""]
        out += chart("Instructions per unit by seat count", [x[0] for x in seats], [x[1] for x in seats])

    for key, syms in sorted(doc.get("top", {}).items()):
        if not syms:
            continue
        name, s = key.split("@")
        out += ["", f"## Where `{name}` spends its instructions ({s} seats)", "",
                "Self instructions per unit by symbol, differenced like the totals "
                "(`callgrind_annotate` over both runs).", "",
                "| Symbol | Instructions per unit | Share |", "|---|---:|---:|"]
        out += [f"| `{sym}` | {v:,.0f} | {p:.1f}% |" for sym, v, p in syms]
    return "\n".join(out) + "\n"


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
    """The opening engine-to-engine table, its one-sentence verdict and one chart per row."""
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
        return []
    dpt = doc.get("decisions_per_turn", {}).get("4")
    sz = doc.get("sizes", {}).get("4", {})
    fb = {(r["bench"], r["seats"]): r.get("instructions") for r in doc.get("fallback", {}).get("results", [])}
    game_bytes = sz.get("store", 0) + sz.get("derived", 0)
    t = rows[("transition", 4)]
    # (question, chart title, axis, {engine: value}, decimals, comparable?)
    table = [
        ("How much work is one decision in a game where everyone passes? (instructions)", "One pass-only decision",
         "instructions", {"gaussian": val("transition"), "dirac": p["dirac"]["callgrind"], "gorge": p["gorge"]["callgrind"]}, 0,
         "partly: same pass-only workload, but stub cards against compiled cards; Callgrind `Ir`"),
        ("How much work is one full turn? (instructions)", "One pass-only turn", "instructions",
         {"gaussian": val("transition") * dpt, "dirac": p["dirac"]["callgrind"] * p["dirac"]["decisions_per_turn"],
          "gorge": p["gorge"]["callgrind"] * p["gorge"]["decisions_per_turn"]}, 0,
         f"partly: the row above times decisions per turn ({dpt} / {p['dirac']['decisions_per_turn']} / "
         f"{p['gorge']['decisions_per_turn']}); a pass-only turn, not a played one"),
        ("How much does it cost to copy a game for search? (instructions)", "Copy one mid-game state", "instructions",
         {"gaussian": val("fork"), "dirac": f["dirac"]["callgrind"], "gorge": f["gorge"]["callgrind"]}, 0,
         "partly: same operation on states of different sizes; Callgrind counts every copied word (hardware counter: "
         f"{num(fb.get(('fork', 4)))} / {f['dirac']['perf']:,} / {f['gorge']['perf']:,})"),
        ("How much does it cost to try one move and take it back? (instructions)", "Try one move, take it back",
         "instructions", {"gaussian": val("search_mark"), "dirac": s["dirac"]["callgrind"], "gorge": s["gorge"]["callgrind"]}, 0,
         "partly: gaussian undoes, the references copy then drop; dirac's step also runs its skipped one-option decisions"),
        ("How much memory is one game? (bytes)", "Bytes of one game", "bytes",
         {"gaussian": game_bytes, "dirac": f["dirac"]["state_bytes"], "gorge": clone["bytes"]}, 0,
         "partly: gaussian is store + `derived` (`Scratch` is per thread), dirac its fixed state; gorge has no fixed size, "
         "so this is what one full clone allocates, event log included"),
        ("Does the engine allocate while it plays? (allocations per decision)", "Allocations per pass-only decision",
         "allocations", {"gaussian": t.get("allocs", 0), "dirac": p["dirac"]["allocs"], "gorge": p["gorge"]["allocs"]}, 1,
         "yes: allocation calls per posed decision of the same pass-only game"),
        ("How much work is one turn of a real game on the same decks? (instructions)", None, None,
         {e: None for e in ENGINES}, 0, "planned: a like-for-like game once gaussian plays compiled cards"),
    ]
    out = ["| Question | gaussian | dirac | gorge | Comparable? |", "|---|---:|---:|---:|---|"]
    for q, _, _, v, nd, why in table:
        vals = [v[e] for e in ENGINES]
        out.append(f"| {q} | " + " | ".join(ratio_cell(v[e], vals, nd if v[e] != int(v[e] or 0) else 0) for e in ENGINES)
                   + f" | {why} |")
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
    out += ["", f"What can be concluded today: per decision gaussian sits {where}, trying a move is {try_word}, and "
            f"{copy_word}; what cannot: none of this is a full engine-to-engine comparison until gaussian plays real "
            "compiled cards, so a like-for-like game on the same decks is planned (the last row, to be measured).", ""]
    for q, title, axis, v, _, _ in table:
        if title is None:
            continue
        out += [f"### {title}", "", q, ""]
        out += chart(title, list(ENGINES), [v[e] for e in ENGINES], axis)
        out.append("")
    return out


def compare(doc, ref):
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
    out = ["# Comparison with gorge and dirac", ""] + at_a_glance(doc, ref) + [
           "## Method and sources", "",
           "Generated by `tools/bench/page.py` from [`bench-baseline.json`](../hld/spec/bench-baseline.json) "
           f"(commit `{doc['commit'][:10]}`) and [`bench-reference.json`](../hld/spec/bench-reference.json); do not edit "
           "by hand. gorge and dirac (gorge's second engine, under `dirac/`) are public reference engines, measured at "
           f"gorge commit [`28d54c578e`]({GORGE}) with driver copies of the engines' own bench loops, differenced the same "
           "way. Every row names its workload; Callgrind is compared only with Callgrind.", "",
           "## Not like for like", "",
           "- gaussian runs stub cards: every card is one test spell with a vanilla 3/3 face, and no compiled card text yet.",
           "- Both reference engines still run legal-option generation over real compiled hands on every decision, even "
           "when every seat passes; gaussian's listing scans stub cards.",
           "- gaussian's `transition` is a pass-only game: every seat keeps, passes and discards entry 0. Nothing is cast and "
           "no combat is fought, so it is not a full game.",
           "- Cast and resolve runs different spells on each engine (real card text on the references), so those rows are "
           "upper references only and stay off the charts.", ""]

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
                f"| dirac | {dd['workload']} | {dd['callgrind']:,} | {dd['decisions_per_turn']} | {dd['callgrind'] * dd['decisions_per_turn']:,.0f} | {dd['allocs']} |",
                f"| gaussian | `transition`: pass-only game, stub cards | {t4:,.0f} | {dpt.get('4')} | {g_turn:,.0f} | {val('transition', 4) and rows[('transition', 4)]['allocs']} |",
                f"| gorge | {gd['workload']} | {gd['callgrind']:,} | {gd['decisions_per_turn']} | {gd['callgrind'] * gd['decisions_per_turn']:,.0f} | {gd['allocs']} |"]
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
                f"| dirac | {df['workload']} | {df['callgrind']:,} | {df['perf']:,} | {df['bytes']:,} copied | {df['allocs']} |",
                f"| gaussian | `fork`: store + `derived` | {val('fork', 4):,.0f} | {num(fb.get(('fork', 4)))} | "
                f"{sz.get('store', 0) + sz.get('derived', 0):,} copied | 0 |"]
        for r in (gf, pick("clone", "gorge")):
            if r:
                out.append(f"| gorge | {r['workload']} | {r['callgrind']:,} | {r['perf']:,} | {r['bytes']:,} allocated | {r['allocs']} |")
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
        out += [f"| {r['engine']} | {r['workload']} | {r['callgrind']:,} | {r['allocs']} |"
                for r in ref["rows"] if r["id"] == "search"]
        out += [f"| gaussian | `search_mark`: mark, apply to the next decision, rollback, re-pose | {sm:,.0f} | 0 |",
                f"| gaussian | `search_fork`: fork, apply to the next decision, discard | {sf:,.0f} | 0 |"]

    out += ["", "## Cast and resolve (upper references only)", "",
            "Different spells on each engine; the references run real card text. Not comparable, so not charted.", "",
            "| Engine | Workload | Ir per cycle | Allocations |", "|---|---|---:|---:|"]
    out += [f"| {r['engine']} | {r['workload']} | {r['callgrind']:,} | {r['allocs']} |" for r in ref["rows"] if r["id"] == "cast"]
    if val("cast_resolve", 4) is not None:
        out.append(f"| gaussian | `cast_resolve`: restore + cast a stub spell + target + resolve | {val('cast_resolve', 4):,.0f} | 0 |")

    e4, f2 = pick("gate_edh4", "dirac"), pick("gate_fdn", "dirac")
    if e4 and f2:
        out += ["", "## Open question M8: dirac's rules-only transition", "",
                f"dirac's gate figure is already rules-only: a random policy with no bot search. Measured today it is "
                f"{e4['perf']:,} instructions per four-seat transition (`perf`, as the gate counts; {e4['callgrind']:,} under "
                "Callgrind), where 14 once quoted 1,014,846 from an older commit. It elides single-option decisions, so one "
                "transition spans several posed decisions; per posed decision (`NoElide`) the yardstick is the pass-only row "
                f"above. The other old figure, 67,848, was a two-seat run of the gate's FDN bench, which measures "
                f"{f2['perf']:,} today.", ""]
        out += ["| Engine | Workload | Seats | instructions:u (perf) | Ir (Callgrind) |", "|---|---|---:|---:|---:|"]
        out += [f"| dirac | {r['workload']} | {r['seats']} | {r['perf']:,} | {r['callgrind']:,} |" for r in (e4, f2, pick("pass_elided", "dirac"))]
    return "\n".join(out) + "\n"


def load(path):
    with open(path) as f:
        return json.load(f)


PAGES = ((PAGE, lambda doc: render(doc)), (COMPARE, lambda doc: compare(doc, load(REFERENCE))))


def check():
    """None when the pages match the JSON, else the problem."""
    if not os.path.exists(BASELINE):
        return None
    with open(BASELINE) as f:
        doc = json.load(f)
    for path, make in PAGES:
        rel = os.path.relpath(path, ROOT)
        if not os.path.exists(path):
            return f"{rel} is missing: run tools/bench/page.py"
        with open(path, encoding="utf-8") as f:
            if f.read() != make(doc):
                return f"{rel} disagrees with docs/hld/spec/bench-baseline.json: run tools/bench/page.py"
    return None


def main():
    if sys.argv[1:] == ["--check"]:
        err = check()
        if err:
            print(f"bench page: {err}")
            return 1
        print("bench page: matches the baseline")
        return 0
    with open(BASELINE) as f:
        doc = json.load(f)
    os.makedirs(os.path.dirname(PAGE), exist_ok=True)
    for path, make in PAGES:
        with open(path, "w", encoding="utf-8") as f:
            f.write(make(doc))
        print(f"bench page: wrote {os.path.relpath(path, ROOT)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
