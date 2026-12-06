#!/usr/bin/env python3
"""The evidence report: how much each milestone is proven, as numbers, one row per day (#2906).

Every number is read from the tool that already reports it; nothing here measures. A number with
no cheap source stays "not yet measured", never a zero. Each number names the milestone it proves:

  number              source (the tool that reports it)                                milestone
  ledger coverage     gx-ledger's report (`--ledger`, default .spike/ledger.tsv): ids    Cross-engine proof and ledger
                      `follows` (a passing scenario and a mutant that breaks it) / all
  mutant kill rate    report.sh mutants' sidecar (`--mutants`, default                   Cross-engine proof and ledger
                      target/static-report/mutants-summary.txt): (tried - survived) / tried
  parity              tools/xengine/parity/parity.py's JSON (`--parity`): games fully   Cross-engine proof and ledger
                      compared, games with a first difference, games excluded (A22)
  census              the census floors, crates/gx-compile/tests/census.counts           Lowering: next families
                      (the pins workflow raises them to the live counts)
  bench drift         each gated row of docs/hld/spec/bench-baseline.json against the    Speed passes
                      previous day's row (the first row: the baseline's previous git
                      version), or a regress.py `--json` run against it (`--bench`)
  four-seat no-stall  the play runner's summary line over runs/evidence-nostall.toml     M1: four-seat Commander games
                      (`--nostall`): games with a capacity stall / games played

  python3 -I tools/analytics/evidence.py row [INPUTS] [--commit SHA] [--date ISO]
        print this run's row as one JSON line
  python3 -I tools/analytics/evidence.py append [INPUTS] [--commit SHA] [--date ISO]
        put the row in docs/hld/spec/evidence.json (a row on the same day as the newest replaces
        it, so the history is one row per day) and write docs/evidence.md
  python3 -I tools/analytics/evidence.py page     write docs/evidence.md from the history
  python3 -I tools/analytics/evidence.py --check  exit 1 when docs/evidence.md is stale

  INPUTS: [--ledger TSV] [--mutants FILE] [--parity JSON] [--bench JSON] [--nostall JSON]

The history is a derived pin (tools/ci/pins.py): only the pins workflow appends to it.
"""
import argparse
import json
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
sys.path.insert(0, os.path.join(ROOT, "tools", "bench"))
import analytics  # noqa: E402  (the ledger reader)
import regress  # noqa: E402  (the gated rows)

DATA_REL = os.path.join("docs", "hld", "spec", "evidence.json")
PAGE_REL = os.path.join("docs", "evidence.md")
LEDGER_REL = os.path.join(".spike", "ledger.tsv")
MUTANTS_REL = os.path.join("target", "static-report", "mutants-summary.txt")
CENSUS_REL = os.path.join("crates", "gx-compile", "tests", "census.counts")
BASELINE_REL = os.path.join("docs", "hld", "spec", "bench-baseline.json")
GATE_ROWS_REL = os.path.join("tools", "bench", "gate-rows.json")
SCHEMA = 1
UNMEASURED = "not yet measured"
MILESTONES = {
    "ledger": "Cross-engine proof and ledger",
    "mutants": "Cross-engine proof and ledger",
    "parity": "Cross-engine proof and ledger",
    "census": "Lowering: next families",
    "bench": "Speed passes",
    "four_seat": "M1: four-seat Commander games",
}
SOURCES = {
    "ledger": "`gx-ledger` (CR ids that follow: a passing scenario and a mutant that breaks it)",
    "mutants": "`tools/static/report.sh mutants` (`mutants-summary.txt`)",
    "parity": "`tools/xengine/parity/parity.py` over a farm run",
    "census": "the census floors (`crates/gx-compile/tests/census.counts`)",
    "bench": "`docs/hld/spec/bench-baseline.json`, gated rows",
    "four_seat": "`runs/evidence-nostall.toml` over the play runner (its summary line)",
}
TITLES = {
    "ledger": "Ledger coverage",
    "mutants": "Mutant kill rate",
    "parity": "Parity",
    "census": "Census",
    "bench": "Bench drift",
    "four_seat": "Four-seat no-stall",
}
ORDER = ("ledger", "mutants", "parity", "census", "bench", "four_seat")


def read(path):
    try:
        with open(path, encoding="utf-8") as f:
            return f.read()
    except OSError:
        return None


def read_json(path):
    text = read(path) if path else None
    try:
        return json.loads(text) if text else None
    except ValueError:
        return None


# ---------------------------------------------------------------- the numbers


def ledger(text):
    """{"proven", "ids"} from gx-ledger's TSV (the analytics reader), or None."""
    got = analytics.ledger_from_tsv(text) if text else None
    if not got or not got.get("ids"):
        return None
    return {"proven": got["follows"], "ids": got["ids"]}


def mutants(text):
    """{"killed", "tried"} from report.sh's mutants-summary.txt, or None when the sweep did not end ok."""
    if not text:
        return None
    kv = dict(line.split("=", 1) for line in text.splitlines() if "=" in line)
    try:
        tried, survived = int(kv.get("tried", "")), int(kv.get("survived", ""))
    except ValueError:
        return None
    if kv.get("status") != "ok" or tried <= 0:
        return None
    return {"killed": tried - survived, "tried": tried}


def parity(doc):
    """{"compared", "first_difference", "excluded"} from parity.py's JSON (its all-engines tally), or None."""
    a = (doc or {}).get("all")
    if not isinstance(a, dict) or "games_compared" not in a:
        return None
    n = a["games_compared"]
    return {"compared": n, "first_difference": n - a.get("identical", 0), "excluded": a.get("games_excluded", 0)}


def nostall(doc):
    """{"games", "stalled", "deccap"} from the play runner's one-line JSON summary, or None."""
    if not isinstance(doc, dict):
        return None
    got = {k: doc.get(k) for k in ("games", "stalled", "deccap")}
    if any(type(v) is not int for v in got.values()) or got["games"] <= 0:
        return None
    return got


def census(text):
    """{"compiled", "cards"} from the census floors file, or None."""
    got = {}
    for line in (text or "").splitlines():
        w = line.split("\t")
        if len(w) >= 2 and w[0] in ("compiled", "cards") and w[1].isdigit():
            got[w[0]] = int(w[1])
    return got if "compiled" in got else None


def bench(baseline, gate_rows, verdicts=None):
    """The gated rows' counts in the committed baseline: {"baseline", "tolerance_pct", "rows"}; with a
    regress.py `--json` run, its per-row `delta_pct` as "drift_pct" (a fresh measure against the baseline)."""
    if not baseline:
        return None
    _, tol, gated = regress.gate_config(baseline, gate_rows)
    counts = {regress.key(r): r.get("instructions") for r in baseline.get("results", [])}
    out = {"baseline": (baseline.get("commit") or "")[:12], "tolerance_pct": tol,
           "rows": {k: counts[k] for k in gated if counts.get(k) is not None}}
    if verdicts and isinstance(verdicts.get("verdicts"), list):
        out["drift_pct"] = {v["row"]: round(v["delta_pct"], 3) for v in verdicts["verdicts"]
                            if v.get("delta_pct") is not None}
        out["against"] = "run"
    return out if out["rows"] else None


def drift_from(prev, now):
    """Each gated row's change, in percent, from the previous row's baseline to this one."""
    old = ((prev or {}).get("bench") or {}).get("rows") or {}
    return {k: round(100.0 * (v - old[k]) / old[k], 3) for k, v in sorted(now.items()) if old.get(k)}


def git(*args, root=ROOT):
    p = subprocess.run(["git", "-C", root, *args], capture_output=True, text=True)
    return p.stdout.strip() if p.returncode == 0 else None


def row(root=ROOT, commit=None, date=None, ledger_tsv=None, mutants_txt=None, parity_json=None, bench_json=None,
        nostall_json=None):
    """This run's row. Inputs that are absent leave their number None ("not yet measured")."""
    j = lambda rel: os.path.join(root, rel)  # noqa: E731
    gate_rows = regress.load_gate_rows(j(GATE_ROWS_REL))
    return {
        "commit": commit or git("rev-parse", "HEAD", root=root),
        "date": date or git("log", "-1", "--format=%cI", root=root),
        "ledger": ledger(read(ledger_tsv or j(LEDGER_REL))),
        "mutants": mutants(read(mutants_txt or j(MUTANTS_REL))),
        "parity": parity(read_json(parity_json)),
        "census": census(read(j(CENSUS_REL))),
        "bench": bench(read_json(j(BASELINE_REL)), gate_rows, read_json(bench_json)),
        "four_seat": nostall(read_json(nostall_json)),
    }


# ---------------------------------------------------------------- the history


def load(path):
    doc = read_json(path)
    if not isinstance(doc, dict) or not isinstance(doc.get("rows"), list):
        return {"schema": SCHEMA, "doc": "docs/evidence.md (tools/analytics/evidence.py)", "rows": []}
    return doc


def earlier_baseline(root=ROOT):
    """The bench rows of the baseline before the committed one, from git, as a stand-in previous row
    (the first row has no earlier day); None when git holds no earlier version (a shallow checkout)."""
    shas = (git("log", "-2", "--format=%H", "--", BASELINE_REL, root=root) or "").split()
    if len(shas) < 2:
        return None
    text = git("show", f"{shas[1]}:{BASELINE_REL}", root=root)
    try:
        doc = json.loads(text) if text else None
    except ValueError:
        return None
    b = bench(doc, regress.load_gate_rows(os.path.join(root, GATE_ROWS_REL)))
    return {"bench": b} if b else None


def put(doc, new, fallback=None):
    """Add `new`; a row of the same day as the newest replaces it (one row per day). Bench drift is
    against the newest row of an earlier day (`fallback()` when there is none), unless the row
    carries a run's own drift."""
    rows = doc["rows"]
    day = (new.get("date") or "")[:10]
    if rows and (rows[-1].get("date") or "")[:10] == day:
        rows.pop()
    b = new.get("bench")
    if b and b.get("against") != "run":
        prev = rows[-1] if rows else (fallback() if fallback else None)
        b["drift_pct"] = drift_from(prev, b["rows"])
        b["against"] = ((prev or {}).get("bench") or {}).get("baseline") or None
    rows.append(new)
    return doc


def dump(doc):
    return json.dumps(doc, indent=1, sort_keys=True) + "\n"


# ---------------------------------------------------------------- the page


def pct(a, b):
    return f"{100.0 * a / b:.1f}%"


def cell(name, r):
    v = (r or {}).get(name)
    if not v:
        return UNMEASURED
    if name == "ledger":
        return f"{v['proven']:,} of {v['ids']:,} ({pct(v['proven'], v['ids'])})"
    if name == "mutants":
        return f"{v['killed']:,} of {v['tried']:,} ({pct(v['killed'], v['tried'])})"
    if name == "parity":
        return f"{v['compared']:,} compared, {v['first_difference']:,} differ; {v['excluded']:,} excluded"
    if name == "census":
        return f"{v['compiled']:,} compiled"
    if name == "four_seat":
        return f"{v['games'] - v['stalled']:,} of {v['games']:,} no stall ({pct(v['games'] - v['stalled'], v['games'])}); {v['deccap']:,} capped"
    if name == "bench":
        d = v.get("drift_pct") or {}
        if not d:
            return f"no earlier row (`{v['baseline'][:7]}`)"
        worst = max(d.values(), key=abs)
        over = sum(1 for x in d.values() if x > v["tolerance_pct"])
        return (f"{worst:+.2f}% worst, {over} of {len(d)} over {v['tolerance_pct']:g}%, "
                f"measured at `{v['baseline'][:7]}`")
    return UNMEASURED


def fold(summary, lines):
    """A table of more than five rows sits in a closed fold (docs/README.md "Folds")."""
    if len(lines) - 2 <= 5:
        return lines
    return ["<details>", f"<summary>{summary}</summary>", ""] + lines + ["", "</details>"]


OPEN_DAYS = 5


def trend(rows):
    head = ["| Date | Commit | " + " | ".join(TITLES[n] for n in ORDER) + " |", "|---" * (len(ORDER) + 2) + "|"]
    return head + [f"| {(r.get('date') or '')[:10]} | `{(r.get('commit') or '')[:7]}` | "
                   + " | ".join(cell(n, r) for n in ORDER) + " |" for r in reversed(rows)]


def render(doc):
    rows = doc["rows"]
    out = [
        "# Evidence report",
        "",
        "How much each milestone is proven, as numbers, one row per day. Each number is read from the tool",
        "that already reports it (`tools/analytics/evidence.py`); a number with no cheap source says",
        f"\"{UNMEASURED}\", never a zero. The pins workflow appends the day's row to",
        "`docs/hld/spec/evidence.json` and writes this page.",
        "",
        "## What each number proves",
        "",
    ]
    out += fold(f"Numbers, milestones and sources: {len(ORDER)} rows",
                ["| Number | Milestone | Source |", "|---|---|---|"]
                + [f"| {TITLES[n]} | {MILESTONES[n]} | {SOURCES[n]} |" for n in ORDER])
    out += ["", "## Trend", ""]
    if not rows:
        out.append(f"No rows yet: {UNMEASURED}.")
        return "\n".join(out) + "\n"
    out += trend(rows[-OPEN_DAYS:])
    if len(rows) > OPEN_DAYS:
        out += [""] + fold(f"Every day: {len(rows)} rows", trend(rows))
    b = rows[-1].get("bench") or {}
    if b.get("drift_pct"):
        against = "a fresh run" if b.get("against") == "run" else f"the baseline at `{(b.get('against') or '')[:7]}`"
        out += ["", "## Bench drift by gated row", "",
                f"The newest row's gated rows, baseline `{b['baseline'][:7]}` against {against}.", ""]
        out += fold(f"Drift per gated row: {len(b['drift_pct'])} rows",
                    ["| Gated row | Drift |", "|---|---|"]
                    + [f"| `{k}` | {v:+.2f}%, measured at `{b['baseline'][:7]}` |"
                       for k, v in sorted(b["drift_pct"].items())])
    return "\n".join(out) + "\n"


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)


# ---------------------------------------------------------------- verbs


def main(argv=None, root=ROOT):
    argv = sys.argv[1:] if argv is None else argv
    data, page = os.path.join(root, DATA_REL), os.path.join(root, PAGE_REL)
    if argv == ["--check"]:
        if read(page) != render(load(data)):
            print(f"evidence: {PAGE_REL} is stale: python3 -I tools/analytics/evidence.py page")
            return 1
        return 0
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("verb", choices=("row", "append", "page"))
    ap.add_argument("--ledger", help="gx-ledger's TSV (default .spike/ledger.tsv)")
    ap.add_argument("--mutants", help="report.sh's mutants-summary.txt (default under target/static-report)")
    ap.add_argument("--parity", help="parity.py's JSON over a farm run")
    ap.add_argument("--bench", help="regress.py --json over a fresh run")
    ap.add_argument("--nostall", help="the play runner's summary line over runs/evidence-nostall.toml")
    ap.add_argument("--commit")
    ap.add_argument("--date")
    a = ap.parse_args(argv)
    if a.verb == "page":
        write(page, render(load(data)))
        return 0
    new = row(root, a.commit, a.date, a.ledger, a.mutants, a.parity, a.bench, a.nostall)
    if a.verb == "row":
        print(json.dumps(new, sort_keys=True))
        return 0
    doc = put(load(data), new, lambda: earlier_baseline(root))
    write(data, dump(doc))
    write(page, render(doc))
    print(f"evidence: {(new['commit'] or '')[:12]} {(new['date'] or '')[:10]}: {len(doc['rows'])} rows")
    return 0


if __name__ == "__main__":
    sys.exit(main())
