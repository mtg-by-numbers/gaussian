#!/usr/bin/env python3
"""Figures, tables and arithmetic for docs/blog/09-search-copy-undo-playout.md.

  python3 tools/bench/article_charts.py          # rewrite docs/blog/img/09-*.svg and the article's generated blocks
  python3 tools/bench/article_charts.py --check  # exit 1 if a figure or a generated block disagrees with the JSON

Every number the article quotes is generated here from the committed bench JSON
(docs/hld/spec/bench-baseline.json, bench-reference.json, bench-search-sim.json) into a block of the
article fenced by `<!-- gen:NAME -->` and `<!-- /gen:NAME -->`; the article's own prose carries no
measured number. `page.py --check` runs this check too. Estimates (the worked budget, games per
core-hour) are arithmetic over measured inputs and are labelled estimates where they appear.
"""
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
import manifest  # noqa: E402
import page  # noqa: E402
from charts import engine_bars, grouped_bars, trend  # noqa: E402

SPEC = os.path.join(ROOT, "docs/hld/spec")
OUT = os.path.join(ROOT, "docs/blog/img")
ARTICLE = os.path.join(ROOT, "docs/blog/09-search-copy-undo-playout.md")
ARTICLE11 = os.path.join(ROOT, "docs/blog/11-anatomy-of-a-reference-server.md")
ME = "tools/bench/article_charts.py"

# The worked budget's stated choices (not measurements).
SIMS_PER_MOVE = manifest.stated(100, ME, "SIMS_PER_MOVE", "stated budget choice")
DEPTH = 8
IPC = (manifest.stated(1, ME, "IPC", "stated assumption"), manifest.stated(3, ME, "IPC", "stated assumption"))
CLOCK = manifest.stated(3e9, ME, "CLOCK", "stated assumption")  # 3 GHz (docs/bench "rough time on one core")
IPS = (IPC[0] * CLOCK, IPC[1] * CLOCK)
HIDDEN_CARDS = manifest.stated(360, ME, "HIDDEN_CARDS", "stated estimate")  # four seats' hidden cards
# Design constants the article quotes from the design pages, not measurements: (value, page, the
# words that page states it in). `check()` fails when a page no longer says it, so the article
# cannot keep an old figure after the layout moves (the mark buffer is `store::mark_buffer_bytes`).
DESIGN = {
    "MARK_BUFFER": (45_496, "docs/hld/03-events-journal.md", "so 45,496 B (90,616 B) hold records"),
    "ZONE_MOVE_B": (104, "docs/hld/03-events-journal.md", "a zone move journals 104 B"),
    "DRAW_B": (120, "docs/hld/03-events-journal.md", "a draw 120 B"),
    "SHUFFLE99_B": (3_208, "docs/hld/01-store-identity-zones.md", "99-card shuffle 3,208 B (32 B a card"),
    "CARD_B": (32, "docs/hld/01-store-identity-zones.md", "(32 B a card and 40 B for the generator)"),
    "SHUFFLE60_I": (1_000, "docs/hld/01-store-identity-zones.md", "about 1,000 instructions for 60 cards"),
}
D = {k: manifest.stated(v, page_, k, "design constant") for k, (v, page_, _) in DESIGN.items()}
MARK_BUFFER = D["MARK_BUFFER"]


def design_drift():
    """Design constants whose page no longer states them, as messages."""
    out = []
    for k, (_, path, words) in DESIGN.items():
        text = open(os.path.join(ROOT, path), encoding="utf-8").read()
        if words not in re.sub(r"\s+", " ", text):
            out.append(f"article_charts: {path} no longer says {words!r} ({k}): update DESIGN and the article")
    return out


NR = manifest.NOT_REPRODUCIBLE


def share_words(x):
    """A share of a whole in words: 'a quarter', 'a third', 'half'."""
    for v, w in ((0.125, "an eighth"), (0.25, "a quarter"), (1 / 3, "a third"), (0.5, "half"), (2 / 3, "two thirds"),
                 (0.75, "three quarters"), (1.0, "all")):
        if abs(x - v) <= 0.04:
            return w
    return f"{x * 100:.0f}%"


def n(v, nd=0):
    return "-" if v is None else f"{v:,.{nd}f}"


def m(v):
    return f"{v / 1e6:,.2f}M"


def g_(v):
    return f"{v / 1e9:,.2f}G"


def load():
    base = page.load(os.path.join(SPEC, "bench-baseline.json"))
    ref = page.load(os.path.join(SPEC, "bench-reference.json"))
    sim = page.load(os.path.join(SPEC, "bench-search-sim.json"))
    cg = {(r["bench"], r["seats"]): r["instructions"] for r in base["results"]}
    pf = {(r["bench"], r["seats"]): r["instructions"] for r in base["fallback"]["results"]}
    rows = {}
    for r in ref["rows"]:
        rows.setdefault((r["id"], r["engine"]), r)
    return base, ref, sim, cg, pf, rows


def simrow(sim, engine, child, depth, counter, payment=None, elision="none"):
    for r in sim["rows"]:
        if (r["engine"], r["child"], r["depth"], r["counter"]) == (engine, child, depth, counter) and \
                (payment is None or r["payment"] == payment) and r.get("elision", "none") == elision:
            return r
    raise SystemExit(f"article_charts: no search-sim row {engine} {child} D={depth} {counter} {payment}")


def crossover(a, b, depths, get):
    """First depth where get(b, d) < get(a, d) by linear interpolation between measured depths, else None."""
    prev = None
    for d in depths:
        diff = get(a, d) - get(b, d)
        if diff > 0:
            if prev is None:
                return 0.0
            d0, f0 = prev
            return d0 + (d - d0) * (-f0) / (diff - f0)
        prev = (d, diff)
    return None


def build():
    base, ref, sim, cg, pf, rows = load()
    figs, blocks = {}, {}
    gx_c = base["commit"][:10]
    gorge = ref.get("commit", "28d54c578e2addac839f9cc5b159087290a9160e")[:10]
    depths = sim["definition"]["depths"]
    game = sim["game"]
    moves = game["searched_moves"]
    common = game["common"]
    posed_gx, posed_dx = game["posed"]
    posed_auto = game["posed_autopay"]

    # ---- sources: the one line with commit and build profile
    blocks["sources"] = [
        f"Numbers from: gaussian commit `{gx_c}` ({sim['gaussian_build']}; [`bench-baseline.json`]"
        f"(../hld/spec/bench-baseline.json) and [`bench-search-sim.json`](../hld/spec/bench-search-sim.json)); "
        f"gorge and dirac at gorge commit `{gorge}` ({sim['go_build']}; [`bench-reference.json`]"
        "(../hld/spec/bench-reference.json)). Every number below is generated from those files by "
        "`tools/bench/article_charts.py`; Callgrind `Ir` per unit at four seats unless a column says otherwise. "
        "Every gorge and dirac number is not reproducible from this repository: their drivers are untracked copies."]

    # ---- 1. what a search needs
    rg = game["per_decision"]
    blocks["needs"] = [
        "| The search needs | gaussian's mechanism | Price, measured (Callgrind) |", "|---|---|---|",
        f"| list the legal actions | the legal list at every posed decision ([04](../hld/04-control-stack.md)) | "
        f"`legal` {n(cg[('legal', 4)])} per listing (stub cards) |",
        f"| apply one and reach the next decision | `apply` then `step` | `transition` {n(cg[('transition', 4)])} "
        f"(stub cards); `real_game` {n(cg[('real_game', 4)])} per posed decision (real cards) |",
        f"| come back to the root | an undo mark or a fork | `search_mark` {n(cg[('search_mark', 4)])}; "
        f"`fork` {n(cg[('fork', 4)])} |",
        "| hide what the seat cannot see | known masks and a redeal | to be measured |"]

    # ---- copy
    sz = base["sizes"]["4"]
    gbytes = sz["store"] + sz["derived"]
    df, gf = rows[("fork", "dirac")], rows[("fork", "gorge")]
    blocks["copy"] = [
        f"gaussian's fork copies two buffers: the store ({n(sz['store'])} B at four seats) and `derived`, the views "
        f"({n(sz['derived'])} B); `Scratch` is per thread and never copied ([01](../hld/01-store-identity-zones.md)). "
        "The live-bytes fork skips the mark buffer past its head, the control stack above its used mark and views "
        "not built yet ([14](../hld/14-speed-alloc.md#live-fork)). dirac copies one flat state; gorge walks a pointer "
        "graph and allocates.", "",
        "![Copying a mid-game state: dirac's flat state is cheapest, gorge's pointer graph dearest, gaussian between.](img/09-copy.svg)", "",
        "![A gaussian copy holds more bytes than dirac's flat state and far fewer than gorge allocates.](img/09-bytes.svg)", "",
        "| Engine | What is copied | Callgrind `Ir` | Hardware counter | Allocations |", "|---|---|---:|---:|---:|",
        f"| gaussian | live bytes of store + `derived` ({n(gbytes)} B whole) | {n(cg[('fork', 4)])} | "
        f"{n(pf[('fork', 4)])} | 0 |",
        f"| dirac ({NR}) | `State.CopyFrom`, {n(df['bytes'])} B of a {n(df['state_bytes'])} B state | "
        f"{n(df['callgrind'])} | {n(df['perf'])} | {df['allocs']} |",
        f"| gorge ({NR}) | `CloneInto` a spare, then release | {n(gf['callgrind'])} | {n(gf['perf'])} | {gf['allocs']} |", "",
        f"Copy cost follows state size: gaussian's state is {gbytes / df['state_bytes']:.1f} times dirac's and its "
        f"copy costs {cg[('fork', 4)] / df['callgrind']:.0f} times as many Callgrind instructions, "
        f"{pf[('fork', 4)] / df['perf']:.0f} times on the hardware counter ([comparison](../bench/methods.md#reference-engines))."]
    figs["09-copy.svg"] = grouped_bars(
        "Copy one mid-game state, four seats", "instructions",
        [("Callgrind Ir", {"gaussian": cg[("fork", 4)], "dirac": df["callgrind"], "gorge": gf["callgrind"]}),
         ("hardware counter", {"gaussian": pf[("fork", 4)], "dirac": df["perf"], "gorge": gf["perf"]})],
        ["gaussian", "dirac", "gorge"], log=True,
        note="Callgrind counts every word of a block copy; the hardware counter about once")
    figs["09-bytes.svg"] = engine_bars(
        "Bytes one copy of a game holds, four seats", "bytes",
        [("gaussian", gbytes), ("dirac", df["state_bytes"]),
         ("gorge", rows[("clone", "gorge")]["bytes"], "allocated by one clone")])

    # ---- undo
    sm, sf, fk = cg[("search_mark", 4)], cg[("search_fork", 4)], cg[("fork", 4)]
    apply_ = sf - fk
    r_undo = sm - apply_
    m0, m32 = simrow(sim, "gaussian", "mark", 0, "callgrind", "explicit"), simrow(sim, "gaussian", "mark", 32, "callgrind", "explicit")

    def saved(r):
        return float(r["bytes_note"].split()[0].replace(",", ""))
    per_dec_bytes = (saved(m32) - saved(m0)) / (m32["decisions_per_sim"] - m0["decisions_per_sim"])
    reach = MARK_BUFFER / per_dec_bytes
    blocks["undo"] = [
        "| Undo quantity | Value | Source |", "|---|---:|---|",
        f"| one action tried, mark to rollback and re-pose | {n(sm)} | `search_mark`, measured |",
        f"| the same action on a fork | {n(sf)} | `search_fork`, measured |",
        f"| apply alone (`search_fork` - `fork`) | {n(apply_)} | arithmetic |",
        f"| fixed price of coming back by undo, R (`search_mark` - apply) | {n(r_undo)} | arithmetic: rollback, view "
        "refresh and re-pose |",
        f"| undo per event, whole (emit included) | {n(cg[('undo_16', 4)])} | `undo_16`, measured |",
        f"| mark buffer written per real-card common decision | {n(per_dec_bytes)} B | search sim, D = 0 to 32 by mark: "
        f"{n(saved(m0))} to {n(saved(m32))} B per sim, measured |",
        f"| mark buffer, bytes for records | {n(MARK_BUFFER)} at four seats | [03](../hld/03-events-journal.md), sized "
        "from the mass reshuffle |",
        "| mark stack | four marks | [01](../hld/01-store-identity-zones.md) byte ledger |",
        f"| largest records | zone move {D['ZONE_MOVE_B']} B, draw {D['DRAW_B']} B, 99-card shuffle {n(D['SHUFFLE99_B'])} B | "
        "[03](../hld/03-events-journal.md), [01](../hld/01-store-identity-zones.md#bookkeeping-worst-cases) |"]
    blocks["fits"] = [
        f"| Line under one mark | Fits the {n(MARK_BUFFER)} B buffer? | Basis |", "|---|---|---|",
        "| one action, a few decisions | yes | `search_mark` runs it with no stall |",
        "| a mass reshuffle | yes, just | the sizing case |",
        f"| a rollout of D common decisions | while D is under about {reach:,.0f} | {n(per_dec_bytes)} B per common "
        "decision, measured on the real-card game |",
        f"| a runout to the end of a game ({n(common)} common decisions) | no | it needs about "
        f"{round(common * per_dec_bytes, -3):,.0f} B at the measured rate (estimate) |"]
    figs["09-undo.svg"] = grouped_bars(
        "Undo per event under one mark", "Callgrind Ir per event",
        [(f"k = {k}", {"gaussian": cg[(f"undo_{k}", 4)]}) for k in (1, 16, 256)], ["gaussian"], log=False)

    # ---- replay
    blob, t = cg[("blob", 4)], cg[("real_game", 4)]
    blocks["replay"] = [
        "| Replay quantity | Value | Source |", "|---|---:|---|",
        f"| encode plus decode one blob | {n(blob)} | `blob`, measured |",
        f"| one real-card posed decision | {n(t)} | `real_game`, measured |",
        f"| replay is cheaper than a blob round trip while the line is under | about {blob / t:,.0f} decisions | "
        f"arithmetic: {n(blob)} / {n(t)} |"]

    # ---- which wins: measured search sim by depth
    def inst(r):
        return r["instructions"]
    lines = ["| D | gaussian mark | gaussian fork | Cheaper, Callgrind | gaussian mark | gaussian fork | Cheaper, "
             "hardware counter | dirac fork, Callgrind | dirac fork, hardware counter |",
             "|---:|---:|---:|---|---:|---:|---|---:|---:|"]
    cheaper = {}
    for d in depths:
        mc, fc = simrow(sim, "gaussian", "mark", d, "callgrind", "explicit"), simrow(sim, "gaussian", "fork", d, "callgrind", "explicit")
        mp, fp = simrow(sim, "gaussian", "mark", d, "perf", "explicit"), simrow(sim, "gaussian", "fork", d, "perf", "explicit")
        dc, dp = simrow(sim, "dirac", "fork", d, "callgrind"), simrow(sim, "dirac", "fork", d, "perf")
        wc = "mark" if inst(mc) < inst(fc) else "fork"
        wp = "mark" if inst(mp) < inst(fp) else "fork"
        cheaper[d] = (wc, wp)
        lines.append(f"| {d} | {n(inst(mc))} | {n(inst(fc))} | {wc} ({abs(inst(mc) - inst(fc)) / max(inst(mc), inst(fc)) * 100:.0f}% less) | "
                     f"{n(inst(mp))} | {n(inst(fp))} | {wp} ({abs(inst(mp) - inst(fp)) / max(inst(mp), inst(fp)) * 100:.0f}% less) | "
                     f"{n(inst(dc))} | {n(inst(dp))} |")

    def get(counter):
        return lambda child, d: inst(simrow(sim, "gaussian", child, d, counter, "explicit"))
    x_cg = crossover("mark", "fork", depths, get("callgrind"))
    x_pf = crossover("mark", "fork", depths, get("perf"))

    def xword(x):
        if x is None:
            return "mark is cheaper at every measured depth"
        if x == 0:
            return "fork is cheaper at every measured depth, D = 0 included"
        return f"mark is cheaper up to about D = {x:.0f}, fork beyond"
    pc = {c: (simrow(sim, "gaussian", c, 32, "callgrind", "explicit")["per_decision"],
              simrow(sim, "gaussian", c, 32, "perf", "explicit")["per_decision"]) for c in ("mark", "fork")}
    blocks["crossover"] = [
        f"Measured on the [search sim](../bench/methods.md#search-sim): {len(sim['roots'])} roots of the real-card game, the "
        f"same {sim['sameness']['sims']} simulations at each depth, D counted in common decisions on both engines "
        "(dirac with every decision posed), gaussian with explicit payment. Instructions per simulation:", ""] + lines + [
        "",
        f"By Callgrind, {xword(x_cg)} (linear between the measured depths). By the hardware counter, {xword(x_pf)}. "
        f"Per rollout decision from D = 0 to 32, mark costs {n(pc['mark'][0])} (Callgrind) and {n(pc['mark'][1])} "
        f"(hardware) against fork's {n(pc['fork'][0])} and {n(pc['fork'][1])}: the journal tax under a mark grows "
        "with the line, while the fork's copy is paid once. The counters disagree on the fixed part because a fork "
        "is a block copy that Callgrind counts word by word and the processor about once; neither is wall time."]
    figs["09-depth.svg"] = trend(
        "One search sim by rollout depth D, Callgrind", "Callgrind Ir per sim", [f"D = {d}" for d in depths],
        {"gaussian mark": [inst(simrow(sim, "gaussian", "mark", d, "callgrind", "explicit")) for d in depths],
         "gaussian fork": [inst(simrow(sim, "gaussian", "fork", d, "callgrind", "explicit")) for d in depths],
         "dirac fork": [inst(simrow(sim, "dirac", "fork", d, "callgrind")) for d in depths]}, log=True,
        note="measured: the search-sim bench, the same roots and rollouts on both engines")
    figs["09-depth-perf.svg"] = trend(
        "One search sim by rollout depth D, hardware counter", "instructions:u per sim", [f"D = {d}" for d in depths],
        {"gaussian mark": [inst(simrow(sim, "gaussian", "mark", d, "perf", "explicit")) for d in depths],
         "gaussian fork": [inst(simrow(sim, "gaussian", "fork", d, "perf", "explicit")) for d in depths],
         "dirac fork": [inst(simrow(sim, "dirac", "fork", d, "perf")) for d in depths]}, log=True,
        note="measured: the search-sim bench, perf stat instructions:u")
    d8m = simrow(sim, "gaussian", "mark", 8, "callgrind", "explicit")
    blocks["wins"] = [
        "| Use | Wins | Why |", "|---|---|---|",
        f"| shallow search, many branches (D = 0 to 8) | {'undo' if cheaper[8][0] == 'mark' else 'copy'} by Callgrind, "
        f"{'undo' if cheaper[8][1] == 'mark' else 'copy'} by the hardware counter | the cheaper child at D = 0 and 8: "
        f"{cheaper[0][0]} and {cheaper[8][0]} under Callgrind, {cheaper[0][1]} and {cheaper[8][1]} on the hardware counter |",
        f"| deep rollouts (D = 32) | {'copy' if cheaper[32] == ('fork', 'fork') else 'see the table'} | the cheaper child at D = 32: {cheaper[32][0]} under Callgrind, {cheaper[32][1]} on the hardware counter; the journal tax grows with "
        f"every event and the buffer holds about {reach:,.0f} common decisions |",
        "| runouts to the end of the game | copy once, then play with no mark | no mark open means no journal; one "
        "game overflows the buffer |",
        "| parallel workers | copy, or replay to ship work | one child per worker; blob plus actions crosses a wire "
        "and checks by hash |",
        "| hidden-information resampling | copy per sample, undo inside it | a redeal is a large write; sims under it "
        "are shallow |",
        "| verification, divergence hunting | replay | determinism makes replays identical "
        "([12](../hld/12-state-blob.md)) |"]

    # ---- redeal
    blocks["redeal"] = [
        "| Redeal on | What it costs | Basis |", "|---|---|---|",
        f"| a fork | C, then one write per hidden slot, no journal | `fork` {n(fk)} measured; writes estimated |",
        f"| the root under an undo mark | the writes plus their undo records; a 99-card shuffle journals "
        f"{n(D['SHUFFLE99_B'])} B | [01](../hld/01-store-identity-zones.md#bookkeeping-worst-cases) |",
        f"| four seats' hidden cards (about {HIDDEN_CARDS}) under a mark | about {n(round(HIDDEN_CARDS * D['CARD_B'], -2))} B, "
        f"{share_words(HIDDEN_CARDS * D['CARD_B'] / MARK_BUFFER)} of the buffer, before the line starts | estimate at "
        f"{D['CARD_B']} B a card, the shuffle's rate |",
        f"| the permutation itself | about {n(D['SHUFFLE60_I'])} instructions for 60 cards | 01, a design estimate |",
        f"| `derived` after the redeal | between one slot's refresh and a full rebuild | `derive_dirty1` "
        f"{n(cg[('derive_dirty1', 4)])} to `derive_full` {n(cg[('derive_full', 4)])}, measured |", "",
        "A redeal can dominate. With many samples and few sims per sample, its price is paid per sim: at the "
        f"full-rebuild bound it is {cg[('derive_full', 4)] / inst(d8m):.1f} times a whole search sim at D = 8 by mark "
        f"({n(inst(d8m))}, measured). Redeal once per sample on a fork, then run that sample's sims by undo, and it "
        "is paid once."]

    # ---- runouts: one game, whole-game totals
    rd, rgo = rows[("real_game", "dirac")], rows[("real_game", "gorge")]
    rde = rows.get(("real_game_elided", "dirac"))
    g_game = rg["explicit"]["callgrind"] * posed_gx
    a_game = rg["automatic"]["callgrind"] * posed_auto
    lines = ["| Engine | Posed decisions | Elided | Per game, Callgrind | Per decision (posed + elided) | "
             "Allocations per decision |", "|---|---:|---:|---:|---:|---:|",
             f"| gaussian, explicit payment | {n(posed_gx)} | 0 | {m(g_game)} | {n(rg['explicit']['callgrind'])} | 0 |",
             f"| gaussian, automatic payment | {n(posed_auto)} | 0 | {m(a_game)} | {n(rg['automatic']['callgrind'])} | 0 |",
             f"| dirac, every decision posed ({NR}) | {n(rd['decisions_per_game'])} | 0 | {m(rd['per_game'])} | "
             f"{n(rd['callgrind'])} | {rd['allocs']} |"]
    if rde:
        lines.append(f"| dirac, default elision ({NR}) | {n(rde['decisions_per_game'])} | {n(rde['elided_per_game'])} | "
                     f"{m(rde['per_game'])} | {n(rde['per_game'] / (rde['decisions_per_game'] + rde['elided_per_game']))} | "
                     f"{rde['allocs']} |")
    lines.append(f"| gorge ({NR}) | {n(rgo['decisions_per_game'])} | 0 | {m(rgo['per_game'])} | {n(rgo['callgrind'])} | "
                 f"{rgo['allocs']} |")
    blocks["runout"] = lines
    el_txt = []
    if rde:
        el_txt = [
            f"Decision elision means an engine does not pose a decision with only one option; it answers it and "
            f"steps on. dirac's default elides {n(rde['elided_per_game'])} of "
            f"{n(rde['decisions_per_game'] + rde['elided_per_game'])} decisions: per game it costs "
            f"{m(rde['per_game'])} against {m(rd['per_game'])} with every decision posed "
            f"({(rde['per_game'] - rd['per_game']) / rd['per_game'] * 100:+.1f}%; the driver's run-to-run spread was not "
            "recorded, so the sign is not shown to be real), but it removes "
            f"{rde['elided_per_game'] / (rde['decisions_per_game'] + rde['elided_per_game']) * 100:.0f}% of the points "
            "where a policy or a search must run. Per-decision figures above divide by every decision, posed or "
            "elided, so they count the same decisions."]
    k = game["counts"]
    blocks["elision"] = el_txt + ["", "A \"decision\" also means different things per engine:"]
    blocks["kinds"] = [
        f"gaussian's {n(posed_gx)} by kind: priority {k['priority_pass'][0] + k['land'][0] + k['cast'][0]}, mana "
        f"{k['mana'][0]}, attackers {k['attackers'][0]}, blockers {k['blockers'][0]}, target {k['target'][0]}, "
        f"mulligan {k['mulligan'][0]}; with automatic payment the {k['mana'][0]} mana-window decisions go and "
        f"{n(posed_auto)} remain. Per game gaussian is {g_game / rd['per_game']:.1f} times dirac and "
        f"{g_game / rgo['per_game']:.2f} times gorge (Callgrind, whole games)."]
    games = {"gaussian": g_game, "dirac": rd["per_game"], "gorge": rgo["per_game"]}
    figs["09-game.svg"] = engine_bars("One game of real cards, same four decks, four seats", "Callgrind Ir per game",
                                      list(games.items()))
    figs["09-decisions.svg"] = grouped_bars(
        "Decisions in that one game", "decisions",
        [("posed", {"gaussian": posed_gx, "dirac": rde["decisions_per_game"] if rde else None,
                    "gorge": rgo["decisions_per_game"]}),
         ("posed with no elision", {"gaussian": posed_gx, "dirac": rd["decisions_per_game"],
                                    "gorge": rgo["decisions_per_game"]})],
        ["gaussian", "dirac", "gorge"], log=False)

    # ---- budget
    cases = [("gaussian, child by mark", "gaussian", "mark", "explicit", "explicit"),
             ("gaussian, child by fork", "gaussian", "fork", "explicit", "explicit"),
             ("gaussian, mark, automatic payment", "gaussian", "mark", "automatic", "automatic"),
             ("gaussian, fork, automatic payment", "gaussian", "fork", "automatic", "automatic"),
             ("dirac, child by fork", "dirac", "fork", None, None)]
    blocks["budget_inputs"] = [
        "| Budget choice | Value | Why |", "|---|---:|---|",
        f"| sims per move | {SIMS_PER_MOVE} | a modest search |",
        f"| rollout depth D | {DEPTH} common decisions | a measured depth of the search sim |",
        f"| searched moves per game | {moves} | common decisions with two or more common actions in the measured "
        f"game: {game['searched_moves']} on gaussian, {game['searched_moves_dirac']} on dirac, the same decisions |",
        f"| instructions per second per core | {IPS[0] / 1e9:.0f}G to {IPS[1] / 1e9:.0f}G "
        f"| {IPC[0]} to {IPC[1]} per cycle at {CLOCK / 1e9:.0f} GHz |"]
    lines = ["| Engine (child) | Counter | Cost per sim (measured) | Per move | Per game, search + play | "
             "Games per core-hour |", "|---|---|---:|---:|---:|---:|"]
    budget = {}
    for label, eng, child, pay, gpay in cases:
        for counter in ("callgrind", "perf"):
            s = inst(simrow(sim, eng, child, DEPTH, counter, pay))
            if eng == "gaussian":
                play = rg[gpay][counter] * (posed_gx if gpay == "explicit" else posed_auto)
            else:
                play = rd["per_game"] if counter == "callgrind" else rd["perf"] * rd["decisions_per_game"]
            gm = moves * SIMS_PER_MOVE * s + play
            budget[(label, counter)] = (s, gm, 3600 * IPS[0] / gm, 3600 * IPS[1] / gm)
            lines.append(f"| {label} | {'Callgrind' if counter == 'callgrind' else 'hardware'} | {n(s)} | "
                         f"{m(SIMS_PER_MOVE * s)} | {g_(gm)} | {n(3600 * IPS[0] / gm)} to {n(3600 * IPS[1] / gm)} |")
    blocks["budget"] = lines + [
        "", f"Estimates over measured inputs: cost per sim is the search-sim bench at D = {DEPTH}; the game itself is "
        "`real_game` times posed decisions on gaussian and the measured whole game on dirac; gorge has no search-sim "
        "run and is left out. Every engine is charged the same searched moves, counted in the same common decisions."]
    figs["09-budget.svg"] = engine_bars(
        "Estimated self-play games per core-hour, Callgrind", "games per core-hour, at 1 instruction per cycle",
        [(lab, round(budget[(lab, "callgrind")][2])) for lab, *_ in cases], best="high",
        note=f"{SIMS_PER_MOVE} sims per move, D = {DEPTH}, {moves} searched moves; 3x at 3 per cycle")
    bm, bd = budget[("gaussian, child by mark", "callgrind")], budget[("dirac, child by fork", "callgrind")]
    bfp, bdp = budget[("gaussian, child by fork", "perf")], budget[("dirac, child by fork", "perf")]
    share = moves * SIMS_PER_MOVE * bm[0] / bm[1] * 100
    mk_child = sim["stages"]["gaussian fork"]["stages"][0]["instructions"]
    fk8 = simrow(sim, "gaussian", "fork", 8, "callgrind", "explicit")
    dk_child = sim["stages"]["dirac"]["stages"][0]["instructions"]
    d8d = simrow(sim, "dirac", "fork", 8, "callgrind")
    a8 = simrow(sim, "gaussian", "mark", 8, "callgrind", "automatic")
    blocks["budget_text"] = [
        f"The search is {share:.1f}% of gaussian's game at this budget; the game itself is the rest. Per sim, "
        f"gaussian by mark is {bm[0] / bd[0]:.1f} times dirac under Callgrind; on the hardware counter gaussian's "
        f"cheaper child (fork) is {bfp[0] / bdp[0]:.1f} times dirac. The levers, by how much each moves the budget:"]
    rel0 = next((b for b in ref["history"]["baselines"] if str(b.get("build", "")).startswith("release profile")),
                ref["history"]["baselines"][0])
    blocks["levers"] = [
        "| Design choice | What it moves | Measured | Effect on the budget |", "|---|---|---|---|",
        f"| state size | copy cost, cache footprint | {n(gbytes)} B against {n(df['state_bytes'])} B; `fork` {n(fk)} "
        f"against {n(df['callgrind'])} | making the child is {mk_child / inst(fk8) * 100:.0f}% of a gaussian fork "
        f"sim at D = 8, {dk_child / inst(d8d) * 100:.0f}% of dirac's (Callgrind stage tables) |",
        f"| undo against copy | restore | the search sim by depth, above | {cheaper[8][0]} is cheaper at D = 8 by "
        f"Callgrind, {cheaper[8][1]} by the hardware counter; the gap is under "
        f"{max(abs(inst(simrow(sim, 'gaussian', 'mark', 8, c, 'explicit')) - inst(simrow(sim, 'gaussian', 'fork', 8, c, 'explicit'))) / inst(simrow(sim, 'gaussian', 'mark', 8, c, 'explicit')) for c in ('callgrind', 'perf')) * 100:.0f}% of a sim |",
        f"| cost per real decision | everything | per rollout decision, D = 0 to 32: gaussian mark "
        f"{n(pc['mark'][0])}, dirac {n(simrow(sim, 'dirac', 'fork', 32, 'callgrind')['per_decision'])} | "
        f"gaussian's sim is {bm[0] / bd[0]:.1f} times dirac's; this is the gap (stage tables on the "
        "[search sim](../bench/methods.md#search-sim) page) |",
        f"| automatic payment | decisions per cast | {k['mana'][0]} of {n(posed_gx)} posed decisions are mana "
        f"windows | {k['mana'][0]} fewer posed decisions per game; a D = 8 sim by mark "
        f"{(inst(a8) - inst(d8m)) / inst(d8m) * 100:+.1f}% |",
        f"| decision elision | search points, not rules work | dirac: {n(rde['decisions_per_game']) if rde else '-'} "
        f"posed, {n(rde['elided_per_game']) if rde else '-'} elided per game | the searched-move count; gaussian "
        f"would need its own one-option count (its common decisions with two or more actions: {moves}) |",
        f"| maintained legal lists | the legal list per decision | `legal` {n(cg[('legal', 4)])} with stub cards; "
        f"legal option generation {n(sim['stages']['gaussian mark']['stages'][4]['instructions'])} of a D = 8 sim | "
        "the `cast_cand` and `mana_potential` views are reserved, unbuilt |",
        f"| incremental derived state | apply and rollback | `derive_dirty1` {n(cg[('derive_dirty1', 4)])} against "
        f"`derive_full` {n(cg[('derive_full', 4)])} | `transition` {n(rel0['transition'])} "
        f"to {n(cg[('transition', 4)])}, `search_mark` {n(rel0['search_mark'])} to "
        f"{n(sm)} over the release-profile baselines (#{rel0['pr']} on) |",
        f"| zero allocation | allocator and collector time | 0, {rd['allocs']} and {rgo['allocs']} per real "
        f"decision | gorge: {rows[('search', 'gorge')]['allocs']} allocations per action tried |",
        "| determinism | checkable distributed work | Callgrind repeats agree exactly; blob plus actions replays | a "
        "worker's result is verified by re-running its actions |"]
    hist = [b for b in ref["history"]["baselines"] if str(b.get("build", "")).startswith("release profile")
            and b["commit"] != base["commit"]]
    figs["09-history.svg"] = trend(
        "gaussian per unit over its baselines, four seats", "Callgrind Ir", [f"#{b['pr']}" for b in hist] + ["now"],
        {"transition": [b["transition"] for b in hist] + [cg[("transition", 4)]],
         "search_mark": [b["search_mark"] for b in hist] + [cg[("search_mark", 4)]]}, log=True,
        note="release profile only; the baselines before #283 ran cargo's default release settings")

    # ---- where gaussian stands
    sd, sg = rows[("search", "dirac")], rows[("search", "gorge")]
    blocks["stands"] = [
        "| | Where gaussian stands | Evidence |", "|---|---|---|",
        f"| ahead | trying a move by undo: {n(sm)}, against {n(sd['callgrind'])} (dirac, every decision posed) and "
        f"{n(sg['callgrind'])} (gorge) for fork, apply, drop | `search_mark`; [comparison](../bench/methods.md#reference-engines) |",
        "| ahead | no allocation anywhere in play or search | every bench under the checking allocator |",
        "| ahead | redeal reads per-slot known masks, so revealed cards stay revealed | "
        "[01](../hld/01-store-identity-zones.md), [12](../hld/12-state-blob.md) |",
        f"| behind | state size and copy: {gbytes / df['state_bytes']:.1f} times dirac's bytes, "
        f"{fk / df['callgrind']:.0f} times its copy (Callgrind) | `fork` |",
        f"| behind | cost per real search sim: {bm[0] / bd[0]:.1f} times dirac's at D = 8 (Callgrind), "
        f"{g_game / rd['per_game']:.1f} times per whole game | search sim; `real_game` |",
        "| behind | few cards: the measured decks avoid what the compiler cannot lower yet | the decks |",
        f"| open | which child is cheaper depends on the counter at D = 0 and 8 | search sim by depth, above |"]
    figs["09-try.svg"] = grouped_bars(
        "Try one move and come back, four seats", "Callgrind Ir per action",
        [("undo (mark, roll back)", {"gaussian": sm}),
         ("copy (fork, drop)", {"gaussian": sf, "dirac": sd["callgrind"], "gorge": sg["callgrind"]})],
        ["gaussian", "dirac", "gorge"], log=True, note="dirac with every decision posed")
    foot = manifest.footer(meta(base, ref), "../hld/spec/bench-manifest.json")
    blocks["provenance"] = foot
    # ---- article 11: the per-answer copy against the decision it protects
    rgx, fkx = cg[("real_game", 4)], cg[("fork", 4)]
    figs["11-answer.svg"] = grouped_bars(
        "One answer, four seats", "Callgrind Ir",
        [("engine decision (real_game)", {"gaussian": rgx}), ("store copy (fork)", {"gaussian": fkx})], ["gaussian"],
        log=False)
    blocks11 = {
        "answer_chart": ["![Per answer, the server's copy of the store costs more than the engine's own decision (four seats, Callgrind Ir).]"
                         "(img/11-answer.svg)"],
        "answer": [
            f"An estimate from two measured rows: `real_game` ({n(rgx)} instructions per posed decision of a real game, "
            f"the policy reading the legal list included) and `fork` ({n(fkx)} per copy of the store and `derived`, which "
            f"the per-answer snapshot is), both Callgrind at four seats on the {base['build']}, measured at `{gx_c}` "
            "([results](../bench/methods.md#bench-results)). Callgrind counts every copied word, so the copy is overstated "
            "against wall time; JSON writing is not measured. "
            + ("Even so, the all-or-none copy costs more than the decision it protects; " if fkx > rgx else
               "The all-or-none copy costs less than the decision it protects, but it is paid on every answer; ")
            + f"an undo mark is the engine's own way to take back an attempt (`search_mark`: {n(sm)} per action tried, "
            "apply included) and is the obvious replacement."],
        "provenance": foot}
    return figs, {ARTICLE: blocks, ARTICLE11: blocks11}


def meta(base, ref):
    """The footer facts of the articles' generated blocks: the baseline's commit, date, build and tools."""
    return page.meta(base, ref) | {"whole_page": False, "command": "python3 tools/bench/article_charts.py"}


GEN = re.compile(r"(<!-- gen:(\w+) -->\n)(.*?)(<!-- /gen:\2 -->)", re.S)


def render(text, blocks):
    missing = set(blocks)

    def sub(mt):
        name = mt.group(2)
        if name not in blocks:
            raise SystemExit(f"article_charts: no block named {name}")
        missing.discard(name)
        # a table of more than five rows goes in a closed fold named after the section (docs/README.md rule 2)
        import page  # noqa: E402 (page imports this module lazily)
        heads = re.findall(r"^#{2,4} (.*)$", text[:mt.start()], re.M)
        lines = page.fold_tables(blocks[name], head=heads[-1] if heads else "")
        return mt.group(1) + "\n".join(lines) + "\n" + mt.group(4)
    out = GEN.sub(sub, text)
    if missing:
        raise SystemExit(f"article_charts: the article lacks blocks {sorted(missing)}")
    return out


def generate():
    """({path: text} of the articles and figures, {page: manifest entry}), generated afresh."""
    manifest.begin()
    figs, by_article = build()
    base, ref = load()[:2]
    out, entries = {}, {}
    for path, blocks in by_article.items():
        with open(path, encoding="utf-8") as f:
            text = render(f.read(), blocks)
        out[path] = text
        entries[manifest.rel(path)] = manifest.entry(path, ME, text, meta(base, ref), generated_only=True)
    for name, svg in figs.items():
        out[os.path.join(OUT, name)] = svg + "\n"
    return out, entries


def check():
    """None when the articles' blocks, figures and manifest rows match the JSON, else the problem."""
    drift = design_drift()
    if drift:
        return "\n  ".join(drift)
    out, entries = generate()
    for path, want in out.items():
        rel = os.path.relpath(path, ROOT)
        if not os.path.exists(path) or open(path, encoding="utf-8").read() != want:
            what = "disagrees with the bench JSON" if path.endswith(".md") else "disagrees with the bench JSON"
            return f"{rel} {what}: run tools/bench/article_charts.py"
    st = manifest.stale(entries)
    return "\n  ".join(st) if st else None


def main():
    if sys.argv[1:] == ["--check"]:
        err = check()
        print(f"article charts: {err}" if err else "article charts: match the bench JSON")
        return 1 if err else 0
    drift = design_drift()
    if drift:
        print("\n".join(drift))
        return 1
    out, entries = generate()
    os.makedirs(OUT, exist_ok=True)
    for path, text in out.items():
        with open(path, "w", encoding="utf-8") as f:
            f.write(text)
    manifest.update(entries)
    page.prune_images()  # the pins step runs this after the baseline refresh: leave no chart page.py would delete
    print(f"article charts: wrote {len([p for p in out if p.endswith('.md')])} articles, "
          f"{len([p for p in out if p.endswith('.svg')])} figures and their manifest rows")
    return 0


if __name__ == "__main__":
    sys.exit(main())
