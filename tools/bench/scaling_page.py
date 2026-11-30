"""Render the scaling sweep (a section of docs/bench/methods.md) from docs/hld/spec/bench-scaling.json (called by tools/bench/page.py).

The sweep's numbers are measured by tools/bench/scale.py; this module only lays them out, so the page
and the JSON cannot drift (page.py --check).
"""

import charts

GORGE_TREE = "https://github.com/adams-shaun/gorge/tree/"
GX_TREE = "https://github.com/mtg-by-numbers/gaussian/tree/"

AXIS = {
    "perms": ("Permanents", "vanilla creatures per seat on the battlefield", "per added permanent"),
    "effects": ("Continuous effects", "anthems in play (creatures you control get +1/+1: one layer 7c effect each)",
                "per added anthem"),
    "triggers": ("Triggered abilities", "death watchers in play (whenever a creature dies), watching the common "
                 "zone-move event; none fires in the measured decisions", "per added watcher"),
    "replacements": ("Replacement effects", "replacement sources in play, none of which applies to the measured "
                     "decisions", "per added source"),
    "yard": ("Graveyard and exile", "cards in graveyards and exile, dealt round the seats, alternating",
             "per added card"),
    "seats": ("Seats", "seats at the table, each with the base board", "per added seat"),
}
OP = {
    "pass": ("Pass at priority", "the seat with priority passes and the engine poses the next decision",
             "the active seat's first priority of a precombat main phase; nothing on the board changes"),
    "turn": ("Pass-only walk", "one posed decision of a game where every seat passes, walked from the position "
             "(untap, upkeep, draw, attack declarations with no attackers, cleanup)",
             "the board stays the same; turns and steps advance"),
    "change": ("One permanent changes", "gaussian: one creature taps, then the decision is posed again; dirac: "
               "the active seat plays a land (no dirac decision taps a permanent by itself: it pays mana itself)",
               "one permanent changes; no characteristic changes"),
    "anthem": ("An anthem enters", "gaussian: an anthem is put onto the battlefield, then the decision is posed "
               "again; dirac: the active seat casts an anthem and every seat passes until it resolves (5 decisions)",
               "every creature its controller controls changes power and toughness"),
    "enter": ("A creature enters", "gaussian: a vanilla creature is put onto the battlefield, the trigger hook runs "
              "(watchers observe the move), the decision is posed again; dirac: the active seat casts a vanilla "
              "creature and every seat passes until it resolves (5 decisions)", "one new permanent; watchers observe it"),
    "legal": ("Legal list", "gaussian: the legal list enumerated at the position; dirac: the decision posed again "
              "at the position (its option list rebuilt)", "nothing changes"),
}
ORDER = ["pass", "turn", "change", "anthem", "enter", "legal"]


def num(v, nd=0):
    return "none" if v is None else f"{v:,.{nd}f}"


def short(c):
    return c[:10]


def tag(doc, engine):
    c = doc["commits"][engine]
    if engine == "gaussian":
        return f"gaussian [`{short(c)}`]({GX_TREE}{c})"
    return (f"dirac at gorge [`{short(c)}`]({GORGE_TREE}{c}) (not reproducible from this repository: "
            "its sweep driver is an untracked copy)")


def fit_of(doc, engine, axis, op):
    return next((f for f in doc["fits"] if f["engine"] == engine and f["axis"] == axis and f["op"] == op), None)


def rows_of(doc, engine, axis):
    return [r for r in doc["sweeps"].get(engine, []) if r["axis"] == axis]


def profile_of(doc, engine, op, axis):
    return next((p for p in doc.get("profiles", []) if p["engine"] == engine and p["op"] == op and p["axis"] == axis),
                None)


def axis_chart(doc, image, axis, op):
    title = f"{OP[op][0]} as {AXIS[axis][0].lower()} grow"
    labels = sorted({r["value"] for e in ("gaussian", "dirac") for r in rows_of(doc, e, axis)})
    series = {}
    for e in ("gaussian", "dirac"):
        by = {r["value"]: r[op] for r in rows_of(doc, e, axis)}
        if by:
            series[e] = [by.get(v) for v in labels]
    note = f"x: {AXIS[axis][1]}"
    if len(note) > 95:
        note = note[:92] + "..."
    svg = charts.trend(title, "instructions per decision", labels, series, note=note)
    alt = f"{title}: " + "; ".join(f"{e} " + ", ".join(num(v) for v in vs) for e, vs in series.items())
    return image(title, svg, alt)


def verdict(c, doc):
    hi = {"perms": 40 * 4, "effects": 64, "triggers": 64, "replacements": 16, "yard": 200, "seats": 8}[c["axis"]]
    unit = {"perms": "permanents", "effects": "anthems", "triggers": "watchers", "replacements": "sources",
            "yard": "cards", "seats": "seats"}[c["axis"]]
    other = "dirac" if c["lower_at_base"] == "gaussian" else "gaussian"
    if c["cross_at"] is None:
        return f"{c['lower_at_base']} stays lower"
    if c["cross_at"] <= hi:
        return f"{other} lower from about {c['cross_at']:,} {unit}"
    return f"{other} would be lower from about {c['cross_at']:,} {unit} (beyond the sweep)"


def findings(doc):
    out = []
    for f in doc.get("findings", []):
        p = profile_of(doc, "gaussian", f["op"], f["axis"])
        lo = hi = None
        if p:
            got = {s[0]: (s[1], s[2]) for s in p["symbols"]}
            lo = sum(got.get(s, (0, 0))[0] for s in f["symbols"])
            hi = sum(got.get(s, (0, 0))[1] for s in f["symbols"])
        out.append((f, p, lo, hi))
    # ranked by the instructions the named functions cost at the axis's far end
    out.sort(key=lambda t: -(t[3] or 0))
    return out


def render(doc, image):
    g, d = tag(doc, "gaussian"), tag(doc, "dirac")
    base = doc["base"]
    pf = fit_of(doc, "gaussian", "perms", "pass")
    dpf = fit_of(doc, "dirac", "perms", "pass")
    gb = next(r for r in rows_of(doc, "gaussian", "perms") if r["value"] == base["perms"])
    db = next(r for r in rows_of(doc, "dirac", "perms") if r["value"] == base["perms"])
    pc = next(c for c in doc["crossover"] if c["axis"] == "perms" and c["op"] == "pass")
    never = " and the lines never cross" if pc["cross_at"] is None else f" until about {pc['cross_at']:,} permanents"
    out = ["# Scaling with the board", "",
           "How the cost of one decision grows as the board gets more complicated: more permanents, continuous "
           "effects, triggered abilities, replacement effects, cards in graveyards and exile, and seats. Each "
           "axis is swept on its own from a fixed base, on gaussian and on dirac, and each sweep is fitted to a "
           "line. gaussian's design claim is that cost follows what changed, not the size of the board; this "
           "page measures where that holds and where it does not.", "",
           f"**Verdict.** At the base ({base['seats']} seats, {base['perms']} creatures each), a pass costs "
           f"{num(gb['pass'])} instructions on gaussian and {num(db['pass'])} on dirac. gaussian's pass grows by "
           f"{num(pf['slope'], 1)} per added permanent and dirac's by {num(dpf['slope'], 1)}, so on today's code "
           f"the gap widens with the board{never}. The growth on gaussian's side is "
           "bookkeeping that runs although nothing changed (named below), so the planned bookkeeping is what "
           "would narrow the gap; dirac's own Commander-pod cost is mostly characteristic recomputation on "
           "demand, which is the work gaussian's maintained views are designed to remove.", "",
           f"Every number on this page is Callgrind `Ir` per decision, {g} and {d}, unless a row says otherwise.",
           "", "## How to read these numbers", "",
           "- **Per decision.** As in the suite ([method](README.md)): each op runs at two counts and the "
           "difference is divided by the difference in units, so setup cancels. Ops that restore their position "
           "every unit have the restore copy, measured at the same point, subtracted.",
           "- **Slope.** The least-squares line through an axis's points: instructions per added permanent, "
           "effect, watcher, source, card or seat. On the permanents axis the slope is per permanent added "
           "anywhere on the table (per-seat counts times seats).",
           "- **Shape.** *flat* when the fitted rise over the axis is under 3% of the first point; *superlinear* "
           "when the last segment's slope is over twice the first's; *sublinear* under half; else *linear*.",
           "- **Cost that grows though nothing changed.** A pass, a tap or a listing changes nothing about the "
           "other permanents, so any growth with their number is upkeep, not rules work.", "",
           "## The board", "",
           f"The base is a pass-only game of {base['seats']} seats walked to the active seat's first priority "
           "of a precombat main phase, with the board then put in place. gaussian builds it directly in the "
           "store with stub cards (a vanilla 2/2, an anthem, and its trigger and replacement stubs, the "
           "non-creature ones given an enchantment face so adding them adds no creature). dirac builds it by a "
           "scripted start from its compiled FDN cards: a vanilla one-mana creature, an anthem enchantment, a "
           "death-watching enchantment and a replacement enchantment (two replacements each), plus one Plains "
           "and one Forest per seat so its casts can be paid.", "",
           "| Axis | What is added | gaussian points | dirac points |", "|---|---|---|---|"]
    for axis, (name, what, _) in AXIS.items():
        gv = ", ".join(str(r["value"]) for r in rows_of(doc, "gaussian", axis))
        dv = ", ".join(str(r["value"]) for r in rows_of(doc, "dirac", axis))
        out.append(f"| {name} | {what} | {gv} | {dv or 'not run'} |")
    out += ["", "gaussian's 2 and 4 seats use the four-seat layout and 6 and 8 the eight-seat one; dirac has one "
            "build of four seat slots.", "", "## The decisions", "", "| Decision | What one unit is | What changes |",
            "|---|---|---|"]
    for op in ORDER:
        out.append(f"| {OP[op][0]} | {OP[op][1]} | {OP[op][2]} |")
    out += ["", "## Slopes", "",
            f"Instructions per added unit of the axis, with the curve's shape; {g} and {d}.", "",
            "| Axis | Decision | gaussian at base | gaussian slope | shape | dirac at base | dirac slope | shape |",
            "|---|---|---:|---:|---|---:|---:|---|"]
    for axis in AXIS:
        for op in ORDER:
            gf, df = fit_of(doc, "gaussian", axis, op), fit_of(doc, "dirac", axis, op)
            if not gf:
                continue
            c = next((c for c in doc["crossover"] if c["axis"] == axis and c["op"] == op), None)
            out.append(f"| {AXIS[axis][0]} | {OP[op][0]} | {num(c and c['gaussian_at_base'])} | "
                       f"{num(gf['slope'], 1)} | {gf['shape']} | {num(c and c['dirac_at_base'])} | "
                       f"{num(df and df['slope'], 1)} | {df['shape'] if df else 'not run'} |")
    out += ["", "## Where the lines cross", "",
            "Which engine is lower at the base, and whether the fitted lines cross further along the axis if the "
            "slopes hold. A crossing beyond the sweep is an extrapolation.", "",
            "| Axis | Decision | Lower at base | If the slopes hold |", "|---|---|---|---|"]
    for c in doc["crossover"]:
        out.append(f"| {AXIS[c['axis']][0]} | {OP[c['op']][0]} | {c['lower_at_base']} | {verdict(c, doc)} |")
    out += ["", "For a pass, gaussian's line starts higher and climbs faster on every axis, so it would not cross "
            "below dirac's at any board size. Removing the growth named below would leave gaussian's pass near "
            f"flat at its empty-board intercept ({num(pf['intercept'])} on the permanents fit, est.); that alone "
            "narrows the gap but does not close it, because dirac's empty-board pass is "
            f"{num(dpf['intercept'])}.", "", "## Charts", ""]
    out += ["A pass as permanents grow, the headline axis:", ""] + axis_chart(doc, image, "perms", "pass") + [""]
    out += ["<details>", f"<summary>Charts: the other {len(AXIS) - 1} axes, a change with anthems, the pass-only walk"
            "</summary>", ""]
    for axis in AXIS:
        if axis != "perms":
            out += axis_chart(doc, image, axis, "pass") + [""]
    out += axis_chart(doc, image, "effects", "change") + [""]
    out += axis_chart(doc, image, "perms", "turn") + ["", "</details>", ""]
    found = findings(doc)
    still = [t for t in found if not t[0].get("fixed_by")]
    gone = sorted((t for t in found if t[0].get("fixed_by")), key=lambda t: t[0]["rank"])
    out += ["## Where gaussian's cost grows though nothing changed", "",
            f"Each row names the functions whose self cost grows along an axis in a decision that does not change "
            f"what they compute, from Callgrind profiles at the axis's two ends ({g}); ranked by their cost at "
            "the far end. Proposals only: the fix column is not yet built.", "",
            "| Rank | Growth | Bench | Functions | Their cost, near end to far end | Structural fix |",
            "|---:|---|---|---|---|---|"]
    for i, (f, p, lo, hi) in enumerate(still, 1):
        bench = f"`scale_{doc['ops']['gaussian'][f['op']]}`, {AXIS[f['axis']][0].lower()} " \
                f"{p['from']} to {p['to']}" if p else f["op"]
        fns = ", ".join(f"`{s}`" for s in f["symbols"])
        out.append(f"| {i} | {f['what']} | {bench} | {fns} | {num(lo)} to {num(hi)} | {f['fix']} |")
    if gone:
        out += ["", "### Fixed since the first sweep", "",
                "Growth the first sweep named that the merged changes removed, each with the fitted number that "
                "shows it, then and now: a slope is instructions per added unit of the axis, an intercept the "
                "cost on an empty axis.", "",
                f"FOLD: Full numbers: the {len(gone)} fixed growths, then and now",
                "| Growth | Shown by | Then | Now | Fixed by |", "|---|---|---:|---:|---|"]
        for f, _, _, _ in gone:
            was = f["was"]
            now = fit_of(doc, "gaussian", was["axis"], was["op"])
            by = ", ".join(f"#{n}" for n in f["fixed_by"])
            out.append(f"| {f['what']} | {OP[was['op']][0]}, {AXIS[was['axis']][0].lower()}, {was['field']} | "
                       f"{num(was['value'], 1)} at `{short(was['commit'])}` | "
                       f"{num(now and now[was['field']], 1)} | {by} |")
    pod = doc.get("pod")
    if pod:
        tot = pod["per_transition"]
        out += ["", "## Where dirac's Commander-pod cost goes", "",
                f"dirac's gate loop for Commander pods ({pod['workload']}) costs {num(tot)} per transition, at "
                f"gorge [`{short(pod['commit'])}`]({GORGE_TREE}{pod['commit']}), Callgrind differenced at "
                f"{pod['counts'][0]} and {pod['counts'][1]} transitions. Self cost grouped by function name "
                "(each function counted once, so the groups sum to the total):", "",
                "| Group | Ir per transition | Share |", "|---|---:|---:|"]
        for name, v in sorted(pod["groups"], key=lambda kv: -kv[1]):
            out.append(f"| {name} | {num(v)} | {100 * v / tot:.1f}% |")
        out += ["", "Inclusive cost of its main entry points (they overlap: state-based checks and the option list "
                "both call the characteristic functions):", "",
                f"FOLD: Full numbers: dirac's main entry points, inclusive, {len(pod['entries'])} rows",
                "| Function | Ir per transition | Share |",
                "|---|---:|---:|"]
        for name, v in pod["entries"]:
            out.append(f"| `{name}` | {num(v)} | {100 * v / tot:.1f}% |")
        svg = charts.grouped_bars("dirac Commander pod, per transition", "instructions",
                                  [(n, {"dirac": v}) for n, v in sorted(pod["groups"], key=lambda kv: -kv[1])],
                                  ["dirac"])
        out += [""] + image("dirac Commander pod by group", svg,
                            "dirac Commander pod by group: " + "; ".join(f"{n} {num(v)}" for n, v in pod["groups"]))
        out += ["", "dirac recomputes characteristics on demand: its state-based board scan and its option list "
                "each walk the battlefield and derive types, keywords and power and toughness through every "
                "static in play. In the sweep this shows as dirac's land play growing with anthems in play and "
                "its re-posed option list growing with every permanent, while its pass stays nearly flat."]
    out += ["", "## What could not be measured", "",
            "- **Seats above four on dirac.** dirac has one build with four seat slots (`MaxSeats`); its seats "
            "axis is 2, 3 and 4.",
            "- **A tap on dirac.** No dirac decision taps a permanent by itself (it pays mana itself), so its "
            "one-permanent change is a land play, the nearest decision.",
            "- **Casts on gaussian.** The suite's stub spell is not a permanent spell, so gaussian's anthem and "
            "creature enter directly (the zone move a resolving permanent spell ends in), while dirac's are "
            "cast and resolved. Their slopes compare; their levels do not.",
            "- **A counter.** No counter decision was built; the tap stands for a change to one permanent.",
            "- **Real cards on gaussian.** The compiled real cards carry no static, triggered or replacement "
            "abilities yet, so gaussian's boards use stub cards.",
            "- **dirac's graveyard axis.** Its decks differ per point (the extra cards are deck cards), so its "
            "position differs slightly; its one-permanent change and option list at 200 cards are lower than at "
            "50 for that reason, not because the cards make them cheaper.", "",
            "## Method and sources", "",
            "Generated by `tools/bench/page.py` from [`bench-scaling.json`](../hld/spec/bench-scaling.json); do "
            "not edit by hand. The sweep runs with `python3 tools/bench/scale.py` (gaussian through "
            "`gx-bench --scale`, the `scale_*` benches of `crates/gx-bench/src/scale.rs`; dirac through an "
            "untracked driver copy built from gorge at the recorded commit, `-mode scale`). The registered "
            "`scale_*` benches are the base points at four and eight seats; they are listed by "
            "`gx-bench --list-scale` and are not in the suite run that writes the committed baseline. "
            f"Commits: {g}; {d}."]
    return "\n".join(out) + "\n"
