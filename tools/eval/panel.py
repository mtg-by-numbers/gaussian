#!/usr/bin/env python3
"""The evaluation panel: whether the leaf ladder (docs/blog/25-belief-signals-mixing.md) is converging.

One document per run, schema `eval-panel/1`, holds the measures of one stage:

  {"schema": "eval-panel/1", "commit", "stage", "arm", "champion",
   "screen": {"brier", "logloss", "top1", "regret", "tau", "positions"},
   "pair_hbot": {"mean", "lo", "hi", "blocks", "block_sd"}, "pair_champion": {...},
   "spread_pot_pct", "mid_stack_pct", "learned": {"train_loss", "heldout_loss"} | null}

A screen measure is a number or {"mean", "lo", "hi"}; a measure with an interval can leave its band, one
without never does. `pair_champion` is null for the first stage, which has no champion before it.

  python3 tools/eval/panel.py doc --stage S --arm A --champion C --commit SHA --screen ROWS.jsonl \
      --pair-hbot PAIR.json [--pair-champion PAIR.json] [--cost PAIR.log] --out RUN.json
  python3 tools/eval/panel.py collect --out panel.json [--previous OLD.json] RUN.json ...
  python3 tools/eval/panel.py render [--panel panel.json]     # the page body, to stdout
  python3 tools/eval/panel.py --check                          # render the committed fixture; exit 1 if wrong

`doc` reads what the run tools write: `leaf_screen`'s rows (merged by seed block), `pair`'s
result document and its `pair: tree cost` line (leaves on a stack). `collect` keeps one document per
stage, the newest by its position in the run order, so the report job carries the stages forward from
its previous artifact. `render` draws one stat tile per measure for the newest stage, one small trend per
measure (a point per stage, its interval as a band) and a verdict per stage by the article's rule:

- converging: no screen measure leaves its band the wrong way, at least one leaves it the right way, and
  the head to head against the champion before it has its lower bound above 0.25;
- diverging: calibration leaves its band upwards, or the held-out gap of a learned stage widens while its
  held-out loss stops falling, or the head to head has its upper bound below 0.25;
- flat: anything else. The first stage is the baseline.

No number on the page is typed by hand: the pages build renders the newest report run's panel.json
(EVAL_PANEL_FILE) and, with none, says "no run yet" under each tile. Standard library only.
"""
import html, json, math, os, re, sys

HERE = os.path.dirname(os.path.abspath(__file__))
FIXTURE = os.path.join(HERE, "fixture", "panel.json")
SCHEMA, SET_SCHEMA = "eval-panel/1", "eval-panel-set/1"
NO_RUN = "no run yet"
MARK = "<!-- eval:panel -->"

# (key, tile label, unit line, better direction: -1 lower is better, +1 higher is better)
MEASURES = [
    ("calibration", "Calibration", "log loss against the winner (equal shares: 1.386)", -1),
    ("discrimination", "Discrimination", "sibling regret against playouts", -1),
    ("head_to_head", "Head to head", "win share against the champion before it (even: 0.25)", +1),
    ("spread", "Edge spread", "percent of the pot between sibling edges", +1),
    ("mid_stack", "Mid-stack leaves", "percent of leaves scored with a spell on the stack", -1),
]


# ---------------------------------------------------------------- reading run output

def band(v):
    """A measure as (mean, lo, hi); lo and hi are None when it carries no interval."""
    if v is None:
        return None
    if isinstance(v, (int, float)):
        return (float(v), None, None)
    if v.get("mean") is None:
        return None
    lo, hi = v.get("lo"), v.get("hi")
    return (float(v["mean"]), None if lo is None else float(lo), None if hi is None else float(hi))


def interval(values):
    """Mean and 1.96 standard errors over seed blocks; one block has no interval."""
    vals = [x for x in values if x is not None]
    if not vals:
        return None
    m = sum(vals) / len(vals)
    if len(vals) < 2:
        return {"mean": m}
    sd = math.sqrt(sum((x - m) ** 2 for x in vals) / (len(vals) - 1))
    h = 1.96 * sd / math.sqrt(len(vals))
    return {"mean": m, "lo": m - h, "hi": m + h}


FLOOR = 1.0 / 65536.0


def screen_rows(paths, arm):
    """`leaf_screen` rows for `arm`: each measure as a mean over seed blocks with its interval.

    Rows: `y` a game's outcome, `c` the arm's share vector at a sampled position, `s` a sibling point (the
    playout truth per edge and each arm's value per edge). Calibration is Brier and log loss of `c`
    against `y`; discrimination is top-1 agreement, regret and Kendall tau of the arm's values against
    the truths; the spread is the gap between a point's best and worst edge, in percent of the pot."""
    ys, cal, sib = {}, [], []
    for p in paths:
        for line in open(p, encoding="utf-8"):
            r = json.loads(line)
            if r.get("t") == "y":
                ys[r["seed"]] = r["y"]
            elif r.get("t") == "c" and r.get("arm") == arm:
                cal.append(r)
            elif r.get("t") == "s" and arm in r:
                sib.append(r)
    per = {}
    positions = 0
    for r in cal:
        y = ys.get(r["seed"])
        if y is None:
            continue
        positions += 1
        m = per.setdefault(r["seed"], {})
        m.setdefault("brier", []).append(sum((a - b) ** 2 for a, b in zip(r["p"], y)))
        m.setdefault("logloss", []).append(-sum(b * math.log(max(a, FLOOR)) for a, b in zip(r["p"], y) if b > 0))
    for r in sib:
        pred, truth = r[arm], r["truth"]
        pb = max(range(len(pred)), key=lambda i: pred[i])
        tb = max(range(len(truth)), key=lambda i: truth[i])
        m = per.setdefault(r["seed"], {})
        m.setdefault("top1", []).append(1.0 if truth[pb] >= truth[tb] else 0.0)
        m.setdefault("regret", []).append(truth[tb] - truth[pb])
        t = tau(pred, truth)
        if t is not None:
            m.setdefault("tau", []).append(t)
        m.setdefault("spread", []).append(100.0 * (max(pred) - min(pred)))

    def blocks(k):
        return interval([sum(v[k]) / len(v[k]) for _, v in sorted(per.items()) if v.get(k)])
    s = {k: blocks(k) for k in ("brier", "logloss", "top1", "regret", "tau")}
    s["positions"] = positions
    return s, blocks("spread")


def tau(pred, truth):
    """Kendall tau-b of two rankings; None when either is all ties."""
    conc = disc = tp = tt = 0
    for i in range(len(pred)):
        for j in range(i + 1, len(pred)):
            dp, dt = pred[i] - pred[j], truth[i] - truth[j]
            if dp == 0 and dt == 0:
                continue
            if dp == 0:
                tp += 1
            elif dt == 0:
                tt += 1
            elif (dp > 0) == (dt > 0):
                conc += 1
            else:
                disc += 1
    if conc + disc + tt == 0 or conc + disc + tp == 0:
        return None
    return (conc - disc) / math.sqrt((conc + disc + tp) * (conc + disc + tt))


def pair_read(path):
    """A `pair` result document's win share as the panel holds it."""
    if not path:
        return None
    d = json.load(open(path, encoding="utf-8"))
    w = d["win_share"]
    return {"mean": w["mean"], "lo": w["lo"], "hi": w["hi"], "blocks": w.get("blocks"),
            "block_sd": w.get("block_sd"), "candidate": d["candidate"], "field": d["field"], "games": d["games"]}


def mid_stack(path):
    """The percent of leaves scored on a stack, from `pair`'s tree cost line."""
    if not path or not os.path.exists(path):
        return None
    for line in open(path, encoding="utf-8"):
        m = re.search(r"leaves: (\d+) scored, ([\d.]+)% on a stack", line)
        if line.startswith("pair: tree cost") and m:
            return float(m.group(2))
    return None


def make_doc(stage, arm, champion, commit, screen, pair_hbot, pair_champion=None, cost=None, learned=None):
    s, spread = screen_rows(screen, arm)
    return {"schema": SCHEMA, "commit": commit, "stage": stage, "arm": arm, "champion": champion, "screen": s,
            "pair_hbot": pair_read(pair_hbot), "pair_champion": pair_read(pair_champion),
            "spread_pot_pct": spread, "mid_stack_pct": mid_stack(cost), "learned": learned}


# ---------------------------------------------------------------- collecting

def collect(docs, previous=None):
    """One document per stage, in the order stages first appeared; a later document of a stage replaces
    the earlier one."""
    stages = list((previous or {}).get("stages", []))
    for d in docs:
        if d.get("schema") != SCHEMA:
            raise SystemExit(f"panel: a run document of schema {d.get('schema')!r}, want {SCHEMA}")
        at = next((i for i, s in enumerate(stages) if s["stage"] == d["stage"]), None)
        if at is None:
            stages.append(d)
        else:
            stages[at] = d
    return {"schema": SET_SCHEMA, "stages": stages}


# ---------------------------------------------------------------- the verdict

def value(doc, key):
    """The panel measure `key` of one stage document, as (mean, lo, hi) or None."""
    if key == "calibration":
        return band(doc.get("screen", {}).get("logloss"))
    if key == "discrimination":
        return band(doc.get("screen", {}).get("regret"))
    if key == "head_to_head":
        return band(doc.get("pair_champion"))
    if key == "spread":
        return band(doc.get("spread_pot_pct"))
    if key == "mid_stack":
        return band(doc.get("mid_stack_pct"))
    raise KeyError(key)


def moved(prev, cur, better):
    """+1 when `cur` left `prev`'s band the good way, -1 the bad way, 0 when the bands overlap or either
    has none."""
    if prev is None or cur is None or None in (prev[1], prev[2], cur[1], cur[2]):
        return 0
    if cur[1] > prev[2]:
        return better
    if cur[2] < prev[1]:
        return -better
    return 0


SCREEN = [("calibration", -1), ("discrimination", -1), ("spread", +1), ("mid_stack", -1)]


def verdict(prev, cur):
    """The article's rule for one stage against the stage before it."""
    if prev is None:
        return "baseline"
    h2h = value(cur, "head_to_head")
    if moved(value(prev, "calibration"), value(cur, "calibration"), -1) < 0:
        return "diverging"
    lp, lc = prev.get("learned"), cur.get("learned")
    if lp and lc:
        gap_p, gap_c = lp["heldout_loss"] - lp["train_loss"], lc["heldout_loss"] - lc["train_loss"]
        if gap_c > gap_p and lc["heldout_loss"] >= lp["heldout_loss"]:
            return "diverging"
    if h2h and h2h[2] is not None and h2h[2] < 0.25:
        return "diverging"
    moves = [moved(value(prev, k), value(cur, k), b) for k, b in SCREEN]
    if h2h and h2h[1] is not None and h2h[1] > 0.25 and min(moves) >= 0 and max(moves) > 0:
        return "converging"
    return "flat"


def verdicts(panel):
    st = (panel or {}).get("stages", [])
    return [verdict(st[i - 1] if i else None, st[i]) for i in range(len(st))]


# ---------------------------------------------------------------- the page

def fmt(v, key):
    if v is None:
        return None
    digits = 3 if key in ("calibration", "discrimination", "head_to_head") else 1
    return f"{v[0]:.{digits}f}"


def tiles(panel):
    st = (panel or {}).get("stages", [])
    cur = st[-1] if st else None
    out = []
    for key, label, unit, _ in MEASURES:
        v = fmt(value(cur, key), key) if cur else None
        sub = unit
        if v is not None and value(cur, key)[1] is not None:
            b = value(cur, key)
            sub = f"{unit}; interval {b[1]:.3f} to {b[2]:.3f}" if key in ("calibration", "discrimination", "head_to_head") \
                else f"{unit}; interval {b[1]:.1f} to {b[2]:.1f}"
        if key == "head_to_head" and cur and cur.get("pair_hbot"):
            sub += f"; against hbot {cur['pair_hbot']['mean']:.3f}"
        out.append(f'<div class="stat"><span class="stat-q">{html.escape(label)}</span>'
                   f'<span class="stat-v">{html.escape(v if v is not None else NO_RUN)}</span>'
                   f'<span class="stat-u">{html.escape(sub)}</span></div>')
    asof = (f'<p class="asof">Stage <code>{html.escape(cur["stage"])}</code>, arm <code>{html.escape(cur["arm"])}</code>, '
            f'measured at commit <code>{html.escape(cur["commit"])}</code> by the report job.</p>') if cur else \
        f'<p class="asof">{NO_RUN}: the report job has not uploaded a panel.</p>'
    return f'<div class="stats cols5">{"".join(out)}</div>\n{asof}'


def trend(panel, key, label, better):
    """One small SVG: a point per stage with its interval as a band."""
    st = (panel or {}).get("stages", [])
    pts = [(i, value(s, key)) for i, s in enumerate(st)]
    pts = [(i, v) for i, v in pts if v is not None]
    w, h, l, r, t, b = 300, 120, 44, 10, 18, 22
    arrow = "lower is better" if better < 0 else "higher is better"
    head = (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" role="img" class="evtrend" '
            f'aria-label="{html.escape(label)} by stage ({arrow})"><text x="{l}" y="12" class="lt">{html.escape(label)}, {arrow}</text>')
    if not pts:
        return head + f'<text x="{w / 2}" y="{h / 2 + 8}" text-anchor="middle" class="lt">{NO_RUN}</text></svg>'
    ys = [y for _, v in pts for y in v if y is not None]
    if key == "head_to_head":
        ys.append(0.25)
    lo, hi = min(ys), max(ys)
    if hi - lo < 1e-9:
        lo, hi = lo - 0.5, hi + 0.5
    pad = (hi - lo) * 0.1
    lo, hi = lo - pad, hi + pad
    n = max(len(st) - 1, 1)

    def X(i):
        return l + (w - l - r) * (i / n if len(st) > 1 else 0.5)

    def Y(y):
        return t + (h - t - b) * (1 - (y - lo) / (hi - lo))
    out = [head, f'<text x="{l - 4}" y="{Y(hi - pad) + 4:.1f}" text-anchor="end" class="lt">{hi - pad:.3g}</text>',
           f'<text x="{l - 4}" y="{Y(lo + pad) + 4:.1f}" text-anchor="end" class="lt">{lo + pad:.3g}</text>']
    if key == "head_to_head":
        out.append(f'<line x1="{l}" x2="{w - r}" y1="{Y(0.25):.1f}" y2="{Y(0.25):.1f}" class="even"/>')
    banded = [(i, v) for i, v in pts if v[1] is not None]
    if len(banded) > 1:
        top = " ".join(f"{X(i):.1f},{Y(v[2]):.1f}" for i, v in banded)
        bot = " ".join(f"{X(i):.1f},{Y(v[1]):.1f}" for i, v in reversed(banded))
        out.append(f'<polygon points="{top} {bot}" class="band"/>')
    for i, v in banded:
        out.append(f'<line x1="{X(i):.1f}" x2="{X(i):.1f}" y1="{Y(v[1]):.1f}" y2="{Y(v[2]):.1f}" class="bar"/>')
    if len(pts) > 1:
        out.append('<polyline class="line" points="' + " ".join(f"{X(i):.1f},{Y(v[0]):.1f}" for i, v in pts) + '"/>')
    for i, v in pts:
        out.append(f'<circle cx="{X(i):.1f}" cy="{Y(v[0]):.1f}" r="3.5" class="pt"><title>{html.escape(st[i]["stage"])}: '
                   f'{v[0]:.4g}</title></circle>')
    for i, s in enumerate(st):
        out.append(f'<text x="{X(i):.1f}" y="{h - 6}" text-anchor="middle" class="lt">{html.escape(s["stage"][:10])}</text>')
    return "".join(out) + "</svg>"


def stage_table(panel):
    st = (panel or {}).get("stages", [])
    if not st:
        return f"<p>{NO_RUN}.</p>"
    rows = []
    for s, v in zip(st, verdicts(panel)):
        h = value(s, "head_to_head")
        hb = s.get("pair_hbot")
        h2h = "" if not h else f"{h[0]:.3f}" + ("" if h[1] is None else f" [{h[1]:.3f}, {h[2]:.3f}]")
        vs_hbot = "" if not hb else f"{hb['mean']:.3f} [{hb['lo']:.3f}, {hb['hi']:.3f}]"
        rows.append(f"<tr><td><code>{html.escape(s['stage'])}</code></td><td><code>{html.escape(s['arm'])}</code></td>"
                    f"<td>{html.escape(s.get('champion') or '')}</td><td>{h2h}</td><td>{vs_hbot}</td>"
                    f"<td><code>{html.escape(s['commit'])}</code></td><td><strong>{v}</strong></td></tr>")
    return ('<div class="tw" tabindex="0" role="region" aria-label="table"><table><thead><tr><th>Stage</th><th>Arm</th>'
            '<th>Champion</th><th>Head to head</th><th>Against hbot</th><th>Commit</th><th>Verdict</th></tr></thead><tbody>'
            + "".join(rows) + "</tbody></table></div>")


def render(panel):
    """The page body that replaces MARK: tiles for the newest stage, a trend per measure, the stages."""
    figs = "".join(f'<figure class="chart">{trend(panel, k, label, better)}</figure>' for k, label, _, better in MEASURES)
    return f'{tiles(panel)}\n<div class="evtrends">{figs}</div>\n{stage_table(panel)}'


def load(path):
    """The panel a build renders: `path` when it names a readable panel, else None (no run yet)."""
    if not path or not os.path.exists(path):
        return None
    d = json.load(open(path, encoding="utf-8"))
    if d.get("schema") != SET_SCHEMA:
        raise SystemExit(f"panel: {path} is schema {d.get('schema')!r}, want {SET_SCHEMA}")
    return d


def check():
    panel = load(FIXTURE)
    body = render(panel)
    errs = []
    n = body.count('class="stat"')
    if n != len(MEASURES):
        errs.append(f"{n} tiles, want {len(MEASURES)}")
    if body.count('class="evtrend"') != len(MEASURES):
        errs.append("a trend per measure is missing")
    want = [s.get("expect") for s in panel["stages"]]
    got = verdicts(panel)
    if want != got:
        errs.append(f"verdicts {got}, the fixture expects {want}")
    empty = render(None)
    if empty.count(NO_RUN) < len(MEASURES):
        errs.append("with no run, a tile does not say so")
    for e in errs:
        print(f"panel: {e}")
    print(f"panel: {'ok' if not errs else 'FAIL'} ({len(panel['stages'])} fixture stages, verdicts {got})")
    return 1 if errs else 0


def arg(argv, name, default=None):
    return argv[argv.index(name) + 1] if name in argv else default


def main(argv):
    if argv[:1] == ["--check"]:
        return check()
    if argv[:1] == ["doc"]:
        doc = make_doc(arg(argv, "--stage"), arg(argv, "--arm"), arg(argv, "--champion"), arg(argv, "--commit"),
                       [p for p in arg(argv, "--screen", "").split(",") if p], arg(argv, "--pair-hbot"),
                       arg(argv, "--pair-champion"), arg(argv, "--cost"))
        json.dump(doc, open(arg(argv, "--out"), "w", encoding="utf-8"), indent=1)
        return 0
    if argv[:1] == ["collect"]:
        prev = load(arg(argv, "--previous"))
        skip = {arg(argv, "--out"), arg(argv, "--previous")}
        docs = [json.load(open(p, encoding="utf-8")) for p in argv[1:] if p.endswith(".json") and p not in skip]
        json.dump(collect(docs, prev), open(arg(argv, "--out"), "w", encoding="utf-8"), indent=1)
        return 0
    if argv[:1] == ["render"]:
        print(render(load(arg(argv, "--panel"))))
        return 0
    print(__doc__)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
