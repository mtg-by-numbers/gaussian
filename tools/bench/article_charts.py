#!/usr/bin/env python3
"""Figures and arithmetic for docs/blog/09-search-copy-undo-playout.md.

  python3 tools/bench/article_charts.py          # write docs/blog/img/09-*.svg, print the arithmetic

Measured inputs come from the committed bench JSON (docs/hld/spec/bench-baseline.json,
bench-reference.json). The same-decks game (gorge and dirac per game, decisions per game,
decision kinds) is not in a committed JSON yet; those constants are marked NOTE and the
article names their source. Everything derived here (sim cost by depth, the worked budget)
is an estimate from those inputs, and the article says so.
"""
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
from charts import engine_bars, grouped_bars, trend  # noqa: E402

SPEC = os.path.join(ROOT, "docs/hld/spec")
OUT = os.path.join(ROOT, "docs/blog/img")


def load():
    base = json.load(open(os.path.join(SPEC, "bench-baseline.json")))
    ref = json.load(open(os.path.join(SPEC, "bench-reference.json")))
    cg = {(r["bench"], r["seats"]): r["instructions"] for r in base["results"]}
    pf = {(r["bench"], r["seats"]): r["instructions"] for r in base["fallback"]["results"]}
    rows = {}
    for r in ref["rows"]:
        rows.setdefault((r["id"], r["engine"]), r)
    return base, ref, cg, pf, rows


# NOTE: the same four decks on three engines, four seats, Callgrind Ir per game
# (gorge and dirac from the reference-engine measurement notes; gaussian = real_game x decisions).
GAME = {
    "decisions": {"gaussian": 1053, "dirac": 1003, "gorge": 1009},  # every decision posed
    "dirac_posed_elided": 170,                                        # dirac's default: one-option decisions skipped
    "per_game": {"dirac": 12.06e6, "dirac_elided": 11.6e6, "gorge": 137.7e6},
    "per_decision": {"dirac": 12025, "gorge": 136501},
    "gaussian_kinds": {"priority": 917, "mana": 65, "attackers": 48, "blockers": 17, "target": 2, "mulligan": 4},
}
# NOTE: events per pass-only decision (audit at 1b83484) and the undo tax per event
# (emit under a mark 421 against 285 without, rollback 580 per record: 136 + 580).
EVENTS_PER_DECISION = 8.73
UNDO_TAX = 136 + 580

# The worked budget's stated choices.
SIMS_PER_MOVE = 100
DEPTH = 8
SEARCHED_MOVES = GAME["dirac_posed_elided"]  # decisions with two or more options in that game
IPS = (3e9, 9e9)  # 1 to 3 instructions per cycle at 3 GHz (docs/bench "rough time on one core")


def model(cg, rows):
    t_gx = cg[("real_game", 4)]
    fork = cg[("fork", 4)]
    r_undo = cg[("search_mark", 4)] - (cg[("search_fork", 4)] - fork)
    c_d = rows[("fork", "dirac")]["callgrind"]
    c_g = rows[("fork", "gorge")]["callgrind"]
    return {
        "gaussian undo": lambda d: r_undo + (d + 1) * t_gx + d * EVENTS_PER_DECISION * UNDO_TAX,
        "gaussian fork": lambda d: fork + (d + 1) * t_gx,
        "dirac": lambda d: c_d + (d + 1) * GAME["per_decision"]["dirac"],
        "gorge": lambda d: c_g + (d + 1) * GAME["per_decision"]["gorge"],
    }, r_undo


def main():
    base, ref, cg, pf, rows = load()
    os.makedirs(OUT, exist_ok=True)
    figs = {}

    figs["09-copy.svg"] = grouped_bars(
        "Copy one mid-game state, four seats", "instructions",
        [("Callgrind Ir", {"gaussian": cg[("fork", 4)], "dirac": rows[("fork", "dirac")]["callgrind"],
                           "gorge": rows[("fork", "gorge")]["callgrind"]}),
         ("hardware counter", {"gaussian": pf[("fork", 4)], "dirac": rows[("fork", "dirac")]["perf"],
                               "gorge": rows[("fork", "gorge")]["perf"]})],
        ["gaussian", "dirac", "gorge"], log=True,
        note="Callgrind counts every word of a block copy; the hardware counter about once")

    figs["09-bytes.svg"] = engine_bars(
        "Bytes one copy of a game holds, four seats", "bytes",
        [("gaussian", base["sizes"]["4"]["store"] + base["sizes"]["4"]["derived"]),
         ("dirac", rows[("fork", "dirac")]["state_bytes"]),
         ("gorge", rows[("clone", "gorge")]["bytes"], "allocated by one clone")])

    figs["09-try.svg"] = grouped_bars(
        "Try one move and come back, four seats", "Callgrind Ir per action",
        [("undo (mark, roll back)", {"gaussian": cg[("search_mark", 4)]}),
         ("copy (fork, drop)", {"gaussian": cg[("search_fork", 4)], "dirac": rows[("search", "dirac")]["callgrind"],
                                "gorge": rows[("search", "gorge")]["callgrind"]})],
        ["gaussian", "dirac", "gorge"], log=True,
        note="dirac's row also runs the one-option decisions it skips to the next posed one")

    figs["09-undo.svg"] = grouped_bars(
        "Undo per event under one mark", "Callgrind Ir per event",
        [(f"k = {k}", {"gaussian": cg[(f"undo_{k}", 4)]}) for k in (1, 16, 256)],
        ["gaussian"], log=False)

    sim, r_undo = model(cg, rows)
    depths = [0, 1, 2, 4, 8, 16, 32]
    figs["09-depth.svg"] = trend(
        "Estimated cost of one search sim by rollout depth D", "Callgrind Ir per sim",
        [f"D={d}" for d in depths], {k: [round(f(d)) for d in depths] for k, f in sim.items()}, log=True,
        note="estimate: measured per-step costs (bench JSON, same-decks game), not a search-sim run")

    per_game = {"gaussian": cg[("real_game", 4)] * GAME["decisions"]["gaussian"],
                "dirac": GAME["per_game"]["dirac"], "gorge": GAME["per_game"]["gorge"]}
    figs["09-game.svg"] = engine_bars(
        "One game of real cards, same four decks, four seats", "Callgrind Ir per game",
        [(e, v) for e, v in per_game.items()])

    figs["09-decisions.svg"] = grouped_bars(
        "Decisions in that one game", "decisions",
        [("posed", {"gaussian": GAME["decisions"]["gaussian"], "dirac": GAME["dirac_posed_elided"],
                    "gorge": GAME["decisions"]["gorge"]}),
         ("posed with no elision", dict(GAME["decisions"]))],
        ["gaussian", "dirac", "gorge"], log=False)

    budget = {}
    for eng, key in (("gaussian", "gaussian undo"), ("dirac", "dirac"), ("gorge", "gorge")):
        s = sim[key](DEPTH)
        g = SEARCHED_MOVES * SIMS_PER_MOVE * s + per_game[eng]
        budget[eng] = (s, SIMS_PER_MOVE * s, g, 3600 / (g / IPS[0]), 3600 / (g / IPS[1]))
    figs["09-budget.svg"] = engine_bars(
        "Estimated self-play games per core-hour", "games per core-hour, at 1 instruction per cycle",
        [(e, round(b[3])) for e, b in budget.items()], best="high",
        note=f"{SIMS_PER_MOVE} sims per move, D = {DEPTH}, {SEARCHED_MOVES} searched moves; 3x at 3 per cycle")

    hist = ref["history"]["baselines"]
    labels = [f"#{b['pr']}" for b in hist] + ["now"]
    figs["09-history.svg"] = trend(
        "gaussian per unit over its baselines, four seats", "Callgrind Ir",
        labels, {"transition": [b["transition"] for b in hist] + [cg[("transition", 4)]],
                 "search_mark": [b["search_mark"] for b in hist] + [cg[("search_mark", 4)]]}, log=True)

    for name, svg in figs.items():
        open(os.path.join(OUT, name), "w").write(svg + "\n")

    # the arithmetic the article quotes
    t = cg[("real_game", 4)]
    print(f"commit {base['commit'][:10]}; real_game {t:,.0f}; per game gaussian {per_game['gaussian'] / 1e6:.2f}M")
    print(f"R_undo = search_mark - (search_fork - fork) = {r_undo:,.0f}")
    for u, why in ((UNDO_TAX, "audit split"), (cg[("undo_16", 4)], "undo_16, emit included")):
        ed = EVENTS_PER_DECISION * u
        c = cg[("fork", 4)]
        print(f"u={u:,.0f} ({why}): e*u={ed:,.0f}; D < C/(e*u) = {c / ed:.1f}; "
              f"with R_undo: D < (C-R)/(e*u) = {(c - r_undo) / ed:.1f}")
    r_pf = pf[("search_mark", 4)] - (pf[("search_fork", 4)] - pf[("fork", 4)])
    print(f"hardware counter: C={pf[('fork', 4)]:,.0f}, R_undo={r_pf:,.0f}")
    for d in (0, 8, 32):
        print(f"D={d}: " + ", ".join(f"{k} {f(d):,.0f}" for k, f in sim.items()))
    for e, b in budget.items():
        print(f"{e}: sim {b[0]:,.0f}; move {b[1] / 1e6:.1f}M; game {b[2] / 1e9:.2f}G; "
              f"games/core-hour {b[3]:,.0f} to {b[4]:,.0f}")
    print(f"blob/real decision = {cg[('blob', 4)] / t:.0f} decisions")


if __name__ == "__main__":
    main()
