#!/usr/bin/env python3
"""Refuse an instruction-count regression against the committed bench baseline (docs/hld/14-speed-alloc.md "Regression gate").

The gate step `bench-regress` (tools/gate.sh) runs the gated rows of
docs/hld/spec/bench-baseline.json on the release profile under Callgrind (the
`Ir` backend tools/bench/run.py uses), compares each with its baseline, and fails
when a row is more than its tolerance over it. The gate is one-sided: a row that
got cheaper passes and needs no baseline edit, so concurrent pull requests never
edit the file. The only way past a regression is an owner-approved new baseline
(`--refresh`); the file is an owner-review path (.github/CODEOWNERS).

The baseline's `gate` object holds the switch and the row list:
  {"mode": "report" | "enforce", "tolerance_pct": 2.0, "rows": ["transition@4", ...]}
and a result row may carry its own `tolerance_pct`. In `report` mode the table
prints and the step passes.

tools/bench/gate-rows.json ({"rows": [...]}) is merged over that list: its rows are gated
too (a name already in the baseline's list counts once). It lets the row list grow without
a pull request touching the owner-review baseline; to move it there, copy its rows into
`gate.rows` in the baseline and delete the file.

The merge queue's gate runs every gated row, dealt over the `bench` shards (`--rows a,b` names a shard's
rows; tools/ci/shard.py bench). The gate compares `Ir` only, so Callgrind runs without cache simulation
(run.py `CACHE_SIM`; the same counts, faster).
`--changed-since REF` passes without measuring when the diff REF..HEAD touches no path the bench builds
(tools/bench/paths.py: the cargo graph of gx-bench plus its few outside inputs).

  python3 tools/bench/regress.py [--baseline FILE] [--gate-rows FILE] [--from RUN.json] [--no-build]
                                 [--rows a@4,b@4] [--changed-since REF] [--report] [--json OUT]
  python3 tools/bench/regress.py --refresh [--fallback PERF.json] [--from RUN.json] [--force]   # owner-approved
  python3 tools/bench/regress.py --refresh --within-tolerance [--held-out held.md] [--from RUN.json]   # the pins bot

A refresh refuses (exit 3, nothing written) when a gated row of the fresh run is over its tolerance against the
old baseline, missing or failed. A refusal is also written to the job summary.

--within-tolerance (the pins workflow, .github/workflows/pins.yml; owner 12-08, A5) writes the rows within tolerance and
keeps the old pin of every row over tolerance, missing or failed; it lists them in --held-out's file (the bot's pull
request body) and exits 4, after writing, so the job goes red while the other rows still re-pin. A held row needs the
owner (a --force refresh, or a recovered row).

Without valgrind it prints a loud skip and exits 0, except under CI=true, where it fails.

Rows run in parallel, at most GX_BENCH_WORKERS at once (default: half the cores, at most 8), each
Callgrind run stops after GX_BENCH_TIMEOUT seconds, and every file it writes lives under the
workspace (tools/bench/run.py: `workers`, `timeout`, `scratch`), never /tmp.
"""

import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import paths  # noqa: E402
import run  # noqa: E402

ROOT = run.ROOT
BASELINE = os.path.join(ROOT, "docs", "hld", "spec", "bench-baseline.json")
GATE_ROWS = os.path.join(ROOT, "tools", "bench", "gate-rows.json")
DEFAULT_TOLERANCE_PCT = 2.0
MODES = ("report", "enforce")
# Keys a refresh carries from the old baseline: not counts, so a run does not write them.
CARRIED = ("decisions_per_turn", "gate", "fallback")

PASSING = ("ok", "better", "equal")


def key(row):
    return f"{row['bench']}@{row['seats']}"


def load_gate_rows(path):
    """The row keys in a gate-rows file; none if the file is absent (the rows moved into the baseline)."""
    if not path or not os.path.exists(path):
        return []
    rows = json.load(open(path)).get("rows", [])
    if not isinstance(rows, list) or not all(isinstance(k, str) and "@" in k for k in rows):
        raise ValueError(f"{path}: rows must be a list of 'bench@seats' names")
    return rows


def select_rows(gated, wanted):
    """`gated` narrowed to `wanted` (in gated order); a wanted row that is not gated is an error."""
    unknown = [k for k in wanted if k not in gated]
    if unknown:
        raise ValueError(f"not gated rows: {', '.join(unknown)}")
    return [k for k in gated if k in wanted]


def gate_config(doc, extra=()):
    """(mode, default tolerance %, gated row keys) from a baseline document, with `extra` rows merged in."""
    g = doc.get("gate") or {}
    mode = g.get("mode", "report")
    if mode not in MODES:
        raise ValueError(f"gate.mode is {mode!r}; want one of {', '.join(MODES)}")
    rows = list(g.get("rows", []))
    rows += [k for k in dict.fromkeys(extra) if k not in rows]
    return mode, float(g.get("tolerance_pct", DEFAULT_TOLERANCE_PCT)), rows


def compare(base_doc, now, rows=None, ci=False, extra=()):
    """Verdicts for the gated rows.

    `now` maps a row key to a measured row ({"instructions": float, ...}), to
    {"skipped": reason} for a row that ran no work, or omits a row the suite no
    longer lists. Returns a list of dicts: row, base, now, delta_pct, tol, verdict,
    fails (bool), message. `ci`: a row not measured fails (on a developer box it warns).
    """
    _, default_tol, gated = gate_config(base_doc, extra)
    rows = gated if rows is None else rows
    base = {key(r): r for r in base_doc.get("results", [])}
    out = []
    for k in rows:
        b = base.get(k) or {}
        tol = float(b.get("tolerance_pct", default_tol))
        v = {"row": k, "base": b.get("instructions"), "now": None, "delta_pct": None, "tol": tol,
             "verdict": "", "fails": False, "message": ""}
        n = now.get(k)
        if v["base"] is None:
            v.update(verdict="no baseline", fails=True,
                     message=f"row {k} has no baseline count; a gated row needs one: ask the owner to approve "
                             f"a new baseline (tools/bench/regress.py --refresh)")
        elif n is None:
            v.update(verdict="missing", fails=True,
                     message=f"row {k} is gated but the suite did not list or measure it; restore the bench, or "
                             f"ask the owner to drop it from gate.rows in the baseline")
        elif n.get("error") is not None:
            v.update(verdict="error", fails=True, message=f"row {k} failed to run: {n['error']}")
        elif n.get("skipped") is not None or n.get("instructions") is None:
            why = n.get("skipped") or "not measured"
            v.update(verdict="not run", fails=ci,
                     message=f"row {k} did not run ({why})" + ("" if ci else "; it fails under CI=true"))
        else:
            v["now"] = n["instructions"]
            pct = 100.0 * (v["now"] - v["base"]) / v["base"] if v["base"] else 0.0
            v["delta_pct"] = pct
            if pct > tol:
                v.update(verdict="REGRESSED", fails=True,
                         message=f"row {k} is {pct:+.2f}% over baseline (tolerance {tol:.1f}%); either recover it "
                                 f"or ask the owner to approve a new baseline")
            elif pct < 0:
                v["verdict"] = "better"
            elif pct == 0:
                v["verdict"] = "equal"
            else:
                v["verdict"] = "ok"
        out.append(v)
    return out


def table(verdicts, title=""):
    lines = []
    if title:
        lines.append(title)
    lines.append(f"{'row':26} {'baseline':>12} {'now':>12} {'delta':>9} {'tol':>6}  verdict")

    def num(x):
        return f"{x:>12,.1f}" if x is not None else f"{'-':>12}"

    for v in verdicts:
        d = f"{v['delta_pct']:>+8.2f}%" if v["delta_pct"] is not None else f"{'-':>9}"
        lines.append(f"{v['row']:26} {num(v['base'])} {num(v['now'])} {d} {v['tol']:>5.1f}%  {v['verdict']}")
    return "\n".join(lines)


def verdict_lines(verdicts, mode):
    """The closing lines and the exit status for `mode`."""
    bad = [v for v in verdicts if v["fails"]]
    warn = [v for v in verdicts if not v["fails"] and v["message"]]
    lines = [f"bench-regress: {v['message']}" for v in bad + warn]
    if not bad:
        lines.append(f"bench-regress: PASS ({len(verdicts)} rows, mode {mode})")
        return lines, 0
    if mode == "report":
        lines.append(f"bench-regress: report mode: would FAIL on {len(bad)} row(s); passing "
                     f"(arm with gate.mode = \"enforce\" in docs/hld/spec/bench-baseline.json)")
        return lines, 0
    lines.append(f"bench-regress: FAIL on {len(bad)} row(s)")
    return lines, 1


def card_data_needed(ci):
    """Loud lines saying what a runner needs for the rows that did not run."""
    head = "bench-regress: ERROR:" if ci else "bench-regress: WARNING:"
    return [
        f"{head} rows did not run: the card data is absent. Rows on real cards need the pinned",
        f"{head} oracle-grammar release in .cards/oracle-grammar/ at the workspace root (gitignored; a clean",
        f"{head} checkout removes it). Run tools/cards/fetch.sh once: it downloads, checks and links the pin.",
    ]


def skipped(name, seats):
    """Why a bench runs no work at this checkout (a missing data release), or None."""
    p = run.run_bin([name, "1", str(seats)])
    for line in (p.stderr or "").splitlines():
        if "SKIP:" in line:
            return line.split("SKIP:", 1)[1].strip()[:80]
    return None


def measure_rows(keys):
    """Measure the gated rows (one Callgrind run per count; rows in parallel)."""
    run.pin_binary()
    listed = {key(b): b for b in run.listing()}
    run.CALLGRIND_REPEATS = 1
    run.CACHE_SIM = False  # the gate compares Ir, which cache simulation does not change

    def one(k):
        b = listed.get(k)
        if b is None:
            return k, None
        if b.get("waiting"):
            return k, {"skipped": b["waiting"]}
        why = skipped(b["bench"], b["seats"])
        if why:
            return k, {"skipped": why}
        return k, run.measure(b, "callgrind")

    with ThreadPoolExecutor(max_workers=run.workers(len(keys))) as ex:
        return {k: r for k, r in ex.map(one, keys) if r is not None}


def build():
    b = subprocess.run(["cargo", "build", "--release", "-q", "-p", "gx-bench", "--bin", "gx-bench"], cwd=ROOT)
    return b.returncode == 0


def load(path):
    with open(path) as f:
        return json.load(f)


def write_baseline(path, doc):
    with open(path, "w") as f:
        f.write(json.dumps(doc) + "\n")


def merge_refresh(old, fresh):
    """The new baseline: `fresh`'s counts, `old`'s carried keys and per-row tolerances."""
    doc = dict(fresh)
    for k in CARRIED:
        if k in old and k not in fresh:
            doc[k] = old[k]
    tol = {key(r): r["tolerance_pct"] for r in old.get("results", []) if "tolerance_pct" in r}
    doc["results"] = [dict(r, tolerance_pct=tol[key(r)]) if key(r) in tol else dict(r)
                      for r in fresh.get("results", [])]
    return doc


def refusals(verdicts):
    """The verdicts that must stop a refresh: a row over its tolerance, missing, failed or (under CI) not run.
    A row with no baseline yet does not: the refresh is what gives it one."""
    return [v for v in verdicts if v["fails"] and v["verdict"] != "no baseline"]


def hold_rows(doc, old, bad):
    """`doc` with the old row of every verdict in `bad` kept (a row the old baseline lacks is dropped)."""
    held = {v["row"] for v in bad}
    olds = {key(r): r for r in old.get("results", [])}
    doc = dict(doc)
    doc["results"] = [olds[key(r)] if key(r) in held and key(r) in olds else r
                      for r in doc.get("results", []) if key(r) not in held or key(r) in olds]
    return doc


def held_text(bad):
    """The held rows as the bot's pull request body lists them."""
    return ("Held at the old pin, over tolerance and needing the owner:\n\n"
            + "".join(f"- {v['message']}\n" for v in bad))


def summary(verdicts, bad, held=False):
    """Write the refused (or, with `held`, partly held) refresh to the job summary (GITHUB_STEP_SUMMARY)."""
    path = os.environ.get("GITHUB_STEP_SUMMARY")
    if not path:
        return
    with open(path, "a") as f:
        head = ("## bench refresh: rows held\n\nThe rows below are over tolerance and keep their old pin; the "
                "others were re-pinned. They need the owner.\n\n```\n" if held else
                "## bench refresh refused\n\nA gated row regressed against the committed baseline, so the "
                "pins workflow did not write a new one. A real regression must never become the baseline "
                "silently.\n\n```\n")
        f.write(head + table(verdicts) + "\n```\n\n")
        f.write("".join(f"- {v['message']}\n" for v in bad))


def refresh(a):
    old = load(a.baseline)
    if a.from_file:
        fresh = load(a.from_file)
    else:
        with tempfile.TemporaryDirectory(prefix="refresh", dir=run.scratch()) as tmp:
            out = os.path.join(tmp, "bench.json")
            cmd = [sys.executable, os.path.join(ROOT, "tools", "bench", "run.py"), "--out", out]
            if a.no_build:
                cmd.append("--no-build")
            if a.fallback:
                cmd += ["--fallback", a.fallback]
            if subprocess.run(cmd).returncode != 0 or not os.path.exists(out):
                print("bench-regress: refresh: run.py failed")
                return 1
            fresh = load(out)
    if fresh.get("backend") != "callgrind":
        print(f"bench-regress: refresh: the run used {fresh.get('backend')}; the baseline is Callgrind only")
        return 1
    doc = merge_refresh(old, fresh)
    extra = load_gate_rows(a.gate_rows)
    _, _, gated = gate_config(doc, extra)
    now = {key(r): r for r in fresh["results"]}
    verdicts = compare(old, now, gated, ci=os.environ.get("CI") == "true", extra=extra)
    print(table(verdicts, "Before/after (paste into the pull request body):"))
    bad = refusals(verdicts)
    if bad and a.within_tolerance:
        doc = hold_rows(doc, old, bad)
        if a.held_out:
            with open(a.held_out, "w") as f:
                f.write(held_text(bad))
        summary(verdicts, bad, held=True)
        print("bench-regress: refresh: HELD rows keep their old pin; the owner must approve them:")
        print("\n".join(v["message"] for v in bad), flush=True)
    elif bad and not a.force:
        summary(verdicts, bad)
        print("bench-regress: refresh REFUSED: a gated row regressed past its tolerance (or is missing or failed); "
              "the baseline is not written. Recover the row, or have the owner rerun with --force.")
        print("\n".join(v["message"] for v in bad))
        return 3
    write_baseline(a.baseline, doc)
    print(f"bench-regress: wrote {a.baseline} at commit {str(doc.get('commit'))[:10]}", flush=True)
    pg = subprocess.run([sys.executable, os.path.join(ROOT, "tools", "bench", "page.py")])
    if pg.returncode == 0 and bad and a.within_tolerance:
        return 4
    return pg.returncode


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--baseline", default=BASELINE)
    ap.add_argument("--from", dest="from_file", help="compare a run.py output instead of measuring")
    ap.add_argument("--gate-rows", default=GATE_ROWS, help="rows merged over the baseline's gate.rows "
                    "(default tools/bench/gate-rows.json; absent is fine)")
    ap.add_argument("--no-build", action="store_true")
    ap.add_argument("--rows", help="gate only these rows (comma-separated bench@seats, all gated)")
    ap.add_argument("--changed-since", metavar="REF", help="pass without measuring when REF..HEAD changes "
                    "no benchmarked path (an unreadable diff measures)")
    ap.add_argument("--report", action="store_true", help="print the table and exit 0 whatever the verdicts")
    ap.add_argument("--json", metavar="OUT", help="write the verdicts to OUT")
    ap.add_argument("--refresh", action="store_true", help="owner-approved: rewrite the baseline from a fresh run")
    ap.add_argument("--fallback", help="with --refresh: a perf-backend run whose spreads to embed (run.py --fallback)")
    ap.add_argument("--within-tolerance", action="store_true", help="with --refresh: write the rows within "
                    "tolerance, keep the old pin of the others, exit 4 when any was held")
    ap.add_argument("--held-out", metavar="FILE", help="with --within-tolerance: write the held rows here")
    ap.add_argument("--force", action="store_true", help="with --refresh: write the baseline although a gated row "
                    "regressed (a reviewed owner decision; the pins workflow never passes it)")
    a = ap.parse_args(argv)
    if a.refresh:
        return refresh(a)
    ci = os.environ.get("CI") == "true"
    base = load(a.baseline)
    extra = load_gate_rows(a.gate_rows)
    mode, _, gated = gate_config(base, extra)
    try:
        if a.rows:
            gated = select_rows(gated, [k for k in a.rows.split(",") if k])
    except ValueError as e:
        print(f"bench-regress: FAIL: {e}")
        return 1
    if a.changed_since:
        why = paths.skip_reason(paths.changed_files(a.changed_since), paths.prefixes(paths.load_meta()))
        if why:
            print(why)
            return 0
    if a.from_file:
        now = {key(r): r for r in load(a.from_file)["results"]}
    else:
        if not shutil.which("valgrind"):
            if ci:
                print("bench-regress: FAIL: valgrind is missing on a CI runner (CI=true); the gate needs Callgrind")
                return 1
            print("bench-regress: SKIPPED: valgrind is not on PATH, so no row was measured; "
                  "install valgrind to run this step (CI never skips it)")
            return 0
        if not a.no_build and not build():
            print("bench-regress: FAIL: cargo build --release -p gx-bench --bin gx-bench failed")
            return 1
        now = measure_rows(gated)
    verdicts = compare(base, now, gated, ci=ci, extra=extra)
    print(table(verdicts, f"bench-regress: Callgrind Ir per unit vs baseline {str(base.get('commit'))[:10]} "
                          f"(mode {mode})"))
    lines, rc = verdict_lines(verdicts, "report" if a.report else mode)
    print("\n".join(lines))
    if a.json:
        os.makedirs(os.path.dirname(os.path.abspath(a.json)), exist_ok=True)
        with open(a.json, "w") as f:
            json.dump({"commit": base.get("commit"), "verdicts": verdicts}, f, indent=1)
            f.write("\n")
    if any(v["verdict"] == "not run" for v in verdicts):
        print("\n".join(card_data_needed(ci)))
    return rc


if __name__ == "__main__":
    sys.exit(main())
