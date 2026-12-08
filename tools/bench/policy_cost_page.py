#!/usr/bin/env python3
"""The generated numbers and figure of docs/policy-cost.md.

  python3 tools/bench/policy_cost_page.py            # rewrite the page's gen blocks, docs/img/policy-cost.svg, the manifest rows
  python3 tools/bench/policy_cost_page.py --check    # exit 1 if the page, the figure or the manifest rows disagree with the JSON
  python3 tools/bench/policy_cost_page.py --publish target/policy-cost/policy-cost.json
                                                     # adopt a `policy_cost.py` run as the page's source, then rewrite

Every number the page quotes comes from docs/hld/spec/bench-policy-cost.json, the document
`tools/bench/policy_cost.py` writes, into blocks fenced by `<!-- gen:NAME -->` and `<!-- /gen:NAME -->`.
The figure is drawn here from the same file (`charts.grouped_bars`), so a new run moves the table, the
prose around it and the figure together. `page.py --check` runs `check()`. Numbers the run never
measured (the `SeatView::new` share of a call, from a profile) stay typed on the page beside their commit.
"""
import json
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
import manifest  # noqa: E402
from charts import grouped_bars  # noqa: E402

SPEC = os.path.join(ROOT, "docs/hld/spec/bench-policy-cost.json")
PAGE = os.path.join(ROOT, "docs/policy-cost.md")
FIGURE = os.path.join(ROOT, "docs/img/policy-cost.svg")
ME = "tools/bench/policy_cost_page.py"
COMMAND = "python3 tools/bench/policy_cost.py"
# The three policies' colours: the bench charts' three validated slots, in the table's order.
PALETTE = {"fixed": "#338ced", "random": "#e76624", "heuristic": "#009a7c"}
GEN = re.compile(r"(<!-- gen:(\w+) -->\n)(.*?)(<!-- /gen:\2 -->)", re.S)


def n(v, nd=0):
    return f"{v:,.{nd}f}"


def blocks(doc):
    """{name: [lines]} of the page's generated blocks, from the wrapped JSON `doc`."""
    env, sm, raw = doc["env"], doc["summary"], doc["raw"]
    c = env["commit"][:10]
    by = {s["policy"]: s for s in sm}
    seeds = doc["seeds"]
    lo, hi = int(seeds[0]), int(seeds[-1])
    span = f"seeds {lo} to {hi}"
    out = {}
    out["lead"] = [
        f"A decision through `gx_policy::answer_with_names` costs {n(by['random']['ir_per_decision'])} instructions for "
        f"`random`, {n(by['fixed']['ir_per_decision'])} for `fixed` and {n(by['heuristic']['ir_per_decision'])} for "
        f"`heuristic` in four-seat Commander games (medians over {span}, measured at `{c}`)."]
    alt = ", ".join(f"{p} {n(by[p]['ir_per_decision'])} ({n(by[p]['policy_share_pct'], 2)}%)"
                    for p in ("random", "fixed", "heuristic"))
    out["figure"] = [f"![Policy instructions per decision by seed, and the share of a whole game, measured at {c}: {alt}.]"
                     "(img/policy-cost.svg)"]
    head = ["| Policy, commit | Decisions/game | Policy instr/decision | Game instr (with policy) | "
            "Game instr (without policy, `Replay`) | Cycles/decision |", "|---|---:|---:|---:|---:|---:|"]
    rows = [f"| `{s['policy']}`, measured at `{c}` | {n(s['decisions_per_game'])} | {n(s['ir_per_decision'])} | "
            f"{n(s['ir_per_game_with_policy'])} | {n(s['ir_per_game_without_policy'])} | {s['cycles_per_decision']} |"
            for s in sm]
    out["summary"] = [
        f"Callgrind `Ir` per decision and per game: medians over {span} of four-seat real Commander games "
        f"(`turn-cap` {n(doc['turn_cap'])}; every game finished naturally with a winner and identical `gxchain64` "
        f"event-chain hash on `Replay`), {env['build']}, measured at `{c}`.", ""] + head + rows
    f, r, h = by["fixed"], by["random"], by["heuristic"]
    out["shares"] = [
        f"`fixed` and `random` add {n(f['policy_share_pct'], 2)}% and {n(r['policy_share_pct'], 2)}% of whole-game "
        f"instructions respectively (medians, measured at `{c}`); `heuristic` sets `needs_chars`, so every call pulls "
        f"`derived` characteristics and scans `SeatView` objects for combat and targets, raising policy-call share to "
        f"{n(h['policy_share_pct'], 2)}% of the game (measured at `{c}`)."]
    out["cycles"] = [
        f"Hardware cycles were skipped as `{h['cycles_per_decision']}` on the local build machine ({env['cpu']}; "
        f"1-minute load was {n(doc['load1_readings'][-1], 1)} after the {n(doc['quiet_wait_s'] / 60)}-minute quiet "
        f"wait, above the {n(doc['quiet_threshold_per_core'], 1)} per-core threshold)."]
    body = ["| Policy, commit | Seed | Turns | Decisions | Policy instr/dec | Game instr (with policy) | "
            "Game instr (`Replay`) | Delta instr/dec | Cycles/dec |", "|---|---:|---:|---:|---:|---:|---:|---:|---:|"]
    for x in raw:
        body.append(f"| `{x['policy']}`, measured at `{c}` | {n(x['seed'])} | {n(x['turns'])} | {n(x['decisions'])} | "
                    f"{n(x['ir_per_decision'], 1)} | {n(x['ir_per_game_with_policy'])} | "
                    f"{n(x['ir_per_game_without_policy'])} | {n(x['delta_ir_per_decision'], 1)} | "
                    f"{x['cycles_per_decision']} |")
    out["detail"] = [
        "<details>", f"<summary>Full numbers: per-seed runs, {len(raw)} rows</summary>", "",
        f"Every Callgrind `Ir` row below was measured at `{c}` (`turn-cap` {n(doc['turn_cap'])}, automatic payment "
        "enabled, `replay_match = true` on every seed):", ""] + body + ["", "</details>"]
    out["limits"] = [
        f"- **Playing strength.** Different policies play different games: `random` takes {n(r['turns_per_game'])} "
        f"turns and {n(r['decisions_per_game'])} decisions per game while `fixed` finishes in "
        f"{n(f['turns_per_game'])} turns and {n(f['decisions_per_game'])} decisions (medians, measured at `{c}`). "
        "Whole-game totals reflect game length as well as per-decision policy cost.",
        f"- **Gated regression budgets.** These numbers are a local baseline at `{c}`; gated policy-cost rows inside "
        "protected `crates/gx-bench/src/` are separate work."]
    tools = f"`{env['valgrind']}`, `{env['perf']}`"
    out["provenance"] = [
        f"*Provenance.* Measured at `{c}` on {doc['date']} on the local build machine ({env['cpu']}, kernel "
        f"{env['kernel']}), {env['build']}, {tools}. Every number on this page with its source file, row and counter: "
        f"[`bench-manifest.json`](hld/spec/bench-manifest.json). Re-make it: `{COMMAND}`, then "
        "`python3 tools/bench/policy_cost_page.py --publish target/policy-cost/policy-cost.json`."]
    return out


def figure(doc):
    c = doc["env"]["commit"][:10]
    pols = [s["policy"] for s in doc["summary"]]
    seeds = sorted({int(x["seed"]) for x in doc["raw"]})
    groups = [(f"seed {s}", {x["policy"]: x["ir_per_decision"] for x in doc["raw"] if int(x["seed"]) == s}) for s in seeds]
    groups.append(("median", {s["policy"]: s["ir_per_decision"] for s in doc["summary"]}))
    return grouped_bars("What a policy decision costs", "Callgrind instructions per decision", groups, pols,
                        log=False, note=f"four-seat Commander, release build, measured at {c}", palette=PALETTE) + "\n"


def meta(doc):
    env = doc["env"]
    return {"commit": env["commit"], "date": doc["date"], "build": env["build"], "whole_page": False,
            "command": COMMAND, "tools": f"{env['valgrind']}, {env['perf']}, {env['cpu']}, kernel {env['kernel']}"}


def render(text, bl):
    missing = set(bl)

    def sub(mt):
        if mt.group(2) not in bl:
            raise SystemExit(f"policy_cost_page: no block named {mt.group(2)}")
        missing.discard(mt.group(2))
        return mt.group(1) + "\n".join(bl[mt.group(2)]) + "\n" + mt.group(4)
    out = GEN.sub(sub, text)
    if missing:
        raise SystemExit(f"policy_cost_page: the page lacks blocks {sorted(missing)}")
    return out


def generate():
    """({path: text}, {page: manifest entry}) generated afresh from the JSON."""
    manifest.begin()
    doc = manifest.load(SPEC)
    with open(PAGE, encoding="utf-8") as fh:
        text = render(fh.read(), blocks(doc))
    entry = manifest.entry(PAGE, ME, text, meta(doc), generated_only=True)
    return {PAGE: text, FIGURE: figure(doc)}, {manifest.rel(PAGE): entry}


def check():
    """None when the page, the figure and the manifest rows match the JSON, else the problem."""
    out, entries = generate()
    for path, want in out.items():
        if path.endswith(".svg"):
            continue  # charts are drawn by the pages workflow and never checked in (owner 12-08, B6)
        if not os.path.exists(path) or open(path, encoding="utf-8").read() != want:
            return f"{os.path.relpath(path, ROOT)} disagrees with docs/hld/spec/bench-policy-cost.json: run {ME}"
    st = manifest.stale(entries)
    return "\n  ".join(st) if st else None


def publish(path):
    """Adopt a policy_cost.py output file as the page's source."""
    with open(path, encoding="utf-8") as fh:
        doc = json.load(fh)
    for k in ("summary", "raw", "env", "date", "seeds", "turn_cap"):
        if k not in doc:
            raise SystemExit(f"policy_cost_page: {path} is not a policy_cost.py output (no {k})")
    if len(doc["env"].get("commit", "")) < 40:
        raise SystemExit("policy_cost_page: the run's commit is not a full sha: pass --commit to policy_cost.py")
    doc.setdefault("quiet_wait_s", 300.0)
    with open(SPEC, "w", encoding="utf-8") as fh:
        json.dump(doc, fh, indent=1)
        fh.write("\n")


def main(argv=None):
    a = sys.argv[1:] if argv is None else argv
    if a == ["--check"]:
        err = check()
        print(f"policy cost: {err}" if err else "policy cost: matches the JSON")
        return 1 if err else 0
    if a[:1] == ["--publish"] and len(a) == 2:
        publish(a[1])
    elif a:
        print(__doc__)
        return 2
    out, entries = generate()
    os.makedirs(os.path.dirname(FIGURE), exist_ok=True)
    for path, text in out.items():
        with open(path, "w", encoding="utf-8") as fh:
            fh.write(text)
    manifest.update(entries)
    print(f"policy cost: wrote {os.path.relpath(PAGE, ROOT)}, its figure and {len(entries[manifest.rel(PAGE)]['rows'])} manifest rows")
    return 0


if __name__ == "__main__":
    sys.exit(main())
