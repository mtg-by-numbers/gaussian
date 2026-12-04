#!/usr/bin/env python3
"""What "proven" means in gaussian, and how strong the proof is: data and page generator.

Reads four optional inputs under the repository root (any missing input renders
"no data yet", never a zero):
  - docs/hld/spec/strength.json                 red-first rows per merged PR
  - target/static-report/mutants-survivors.tsv  latest production mutant sweep
  - crates/gx-scenario/src/run/engine/mutant/   harness mutant catalogue (ALL and SCOPED)
  - scenarios/**/*.scn                          scenario corpus

No wall clock is ever read: "last 7 days" is anchored to the latest merge date in
strength.json.

  python3 -I tools/analytics/proving.py page
        write docs/proving.md and docs/img/proving-trend.svg
  python3 -I tools/analytics/proving.py --check
        exit 1 when docs/proving.md or docs/img/proving-trend.svg is missing or stale
  python3 -I tools/analytics/proving.py append --row FILE [--commit SHA] [--date ISO] [--pr N]
        add one redfirst.py JSON row to docs/hld/spec/strength.json, keyed by merge commit
"""
import argparse
from datetime import datetime, timedelta, timezone
import html
import json
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "tools", "bench"))
import charts  # noqa: E402  (one chart system)

STRENGTH_REL = os.path.join("docs", "hld", "spec", "strength.json")
SURVIVORS_REL = os.path.join("target", "static-report", "mutants-survivors.tsv")
MUTANTS_DIR_REL = os.path.join("crates", "gx-scenario", "src", "run", "engine", "mutant")
SCENARIOS_REL = "scenarios"
PAGE_REL = os.path.join("docs", "proving.md")
TREND_SVG_REL = os.path.join("docs", "img", "proving-trend.svg")

NO_DATA = "no data yet"
WINDOW_DAYS = 7
SURVIVED_WORDS = {"missed", "survived", "survivor"}
TRIED_WORDS = SURVIVED_WORDS | {"caught", "killed", "timeout", "timedout", "timed-out"}

# The kind of a red-first row. A skip row records why the check did not run; a row
# recorded before that reason was kept has no kind and is counted as `unknown`.
MEASURED = "measured"
NO_SCENARIO = "no-scenario"
SCENARIO_ONLY = "scenario-only"
OTHER_SKIP = "other-skip"
UNKNOWN = "unknown"
KINDS = (MEASURED, NO_SCENARIO, SCENARIO_ONLY, OTHER_SKIP, UNKNOWN)
NO_SCENARIO_REASON = "no new or changed scenario"
SCENARIO_ONLY_REASON = "no production change"


# ---------------------------------------------------------------- helpers


def parse_date(value):
    """Parse an ISO-8601 date or timestamp into UTC datetime, or None."""
    if not value or not isinstance(value, str):
        return None
    s = value.strip()
    if not s:
        return None
    if s.endswith("Z"):
        s = s[:-1] + "+00:00"
    try:
        dt = datetime.fromisoformat(s)
    except ValueError:
        return None
    if dt.tzinfo is None:
        dt = dt.replace(tzinfo=timezone.utc)
    return dt.astimezone(timezone.utc)


def pct(value):
    return NO_DATA if value is None else f"{value:.1f}%"


def num(value):
    return NO_DATA if value is None else f"{value:,}"


def thin(labels, keep=8):
    """Keep every label when few, else about `keep` evenly spaced, always the last."""
    if len(labels) <= keep:
        return labels
    step = -(-len(labels) // keep)
    last = len(labels) - 1
    return [lab if i == last or (i % step == 0 and last - i >= step) else ""
            for i, lab in enumerate(labels)]


def breakable(path_text):
    """Inline code that may wrap after `/` and `_` so long paths fit table cells."""
    esc = html.escape(path_text)
    return "<code>" + re.sub(r"([/_])(?=[\w.])", r"\1<wbr>", esc) + "</code>"


def fold(summary, head, rows):
    body = [f"| {' | '.join(head)} |", "|" + "---|" * len(head)]
    body += [f"| {' | '.join(str(c) for c in r)} |" for r in rows]
    return ["<details>", f"<summary>{summary}, {len(rows)} rows</summary>", ""] + body + ["", "</details>", ""]


def small_or_fold(summary, head, rows):
    """Open table for five or fewer rows; closed `Full numbers:` fold above five."""
    if len(rows) > 5:
        return fold(summary, head, rows)
    body = [f"| {' | '.join(head)} |", "|" + "---|" * len(head)]
    body += [f"| {' | '.join(str(c) for c in r)} |" for r in rows]
    return body + [""]


# ---------------------------------------------------------------- strength.json


def row_kind(reason, total):
    """The kind of a red-first row: its skip reason, else its scenario counts.

    A skip row records why the check did not run (`tools/ci/redfirst.py`), so its kind
    is read from that reason. A row recorded before the reason was kept has none: it is
    `unknown` unless it carries scenario counts, and never guessed from a verdict.
    """
    if isinstance(reason, str) and reason.strip():
        text = reason.strip()
        if text.startswith(NO_SCENARIO_REASON):
            return NO_SCENARIO
        if text.startswith(SCENARIO_ONLY_REASON):
            return SCENARIO_ONLY
        return OTHER_SKIP
    return MEASURED if total > 0 else UNKNOWN


def normalize_row(raw, commit=None, date=None, pr=None):
    """Normalize a redfirst.py JSON record or strength.json row into canonical form."""
    if not isinstance(raw, dict):
        raise ValueError("row must be a JSON object")
    sha = (commit if commit is not None else raw.get("commit") or raw.get("head") or "").strip()
    dt = date if date is not None else raw.get("date")
    if isinstance(dt, str):
        dt = dt.strip() or None
    pr_val = pr if pr is not None else raw.get("pr")
    pr_num = int(pr_val) if pr_val is not None and str(pr_val).strip() != "" else None
    counts = raw.get("counts") if isinstance(raw.get("counts"), dict) else raw
    red = int(counts.get("red", 0))
    absent = int(counts.get("absent", 0))
    vacuous = int(counts.get("vacuous", 0))
    unrevertable = int(counts.get("unrevertable", 0))
    total = red + absent + vacuous + unrevertable
    verdict = raw.get("verdict")
    if not verdict:
        if total == 0:
            verdict = "skip"
        elif red > 0:
            verdict = "ok"
        elif unrevertable == total:
            verdict = "unrevertable"
        else:
            verdict = "none-red"
    kind = raw.get("kind")
    if kind not in KINDS:
        kind = row_kind(raw.get("skip"), total)
    row = {
        "commit": sha,
        "date": dt,
        "pr": pr_num,
        "red": red,
        "absent": absent,
        "vacuous": vacuous,
        "unrevertable": unrevertable,
        "verdict": str(verdict),
        "kind": kind,
    }
    # Additive counts a newer redfirst.py may carry; they are reported, never divided by.
    for extra in ("vacuous_partial", "absent_partial"):
        if isinstance(counts.get(extra), (int, str)):
            row[extra] = int(counts.get(extra) or 0)
    return row


def order_rows(rows):
    """Sort rows by merge instant (UTC) then commit; undated or unparseable dates last by commit."""

    def key(r):
        dt = parse_date(r.get("date"))
        if dt is None:
            return (1, 0.0, r.get("commit") or "")
        return (0, dt.timestamp(), r.get("commit") or "")

    return sorted(rows, key=key)


def dump_strength(data):
    rows = ",\n".join("    " + json.dumps(r, sort_keys=True) for r in data["rows"])
    inner = f"\n{rows}\n  " if rows else ""
    return (
        '{\n'
        '  "schema": 1,\n'
        '  "doc": "docs/hld/19-analytics.md: one red-first row per merged pull request, counts only",\n'
        f'  "rows": [{inner}]\n'
        '}\n'
    )


def read_strength(path):
    """Read docs/hld/spec/strength.json; return None when the file does not exist."""
    if not os.path.isfile(path):
        return None
    with open(path, encoding="utf-8") as fh:
        raw = json.load(fh)
    raw_rows = raw if isinstance(raw, list) else raw.get("rows", [])
    rows = order_rows([normalize_row(r) for r in raw_rows])
    return {"schema": 1, "rows": rows}


def append_row(strength_path, row_path, commit=None, date=None, pr=None):
    """Add one redfirst.py JSON row to strength.json, keyed by merge commit.

    An existing commit keeps its row unchanged. Returns True when a new row was added.
    """
    with open(row_path, encoding="utf-8") as fh:
        raw = json.load(fh)
    new_row = normalize_row(raw, commit=commit, date=date, pr=pr)
    if not new_row["commit"]:
        raise SystemExit("proving: row has no commit or head SHA (pass --commit)")
    data = read_strength(strength_path) or {"schema": 1, "rows": []}
    exists = any(r["commit"] == new_row["commit"] for r in data["rows"])
    if not exists:
        data["rows"].append(new_row)
    data["rows"] = order_rows(data["rows"])
    parent = os.path.dirname(os.path.abspath(strength_path))
    if parent:
        os.makedirs(parent, exist_ok=True)
    with open(strength_path, "w", encoding="utf-8") as fh:
        fh.write(dump_strength(data))
    return not exists


def row_total(r):
    return r["red"] + r["absent"] + r["vacuous"] + r["unrevertable"]


def is_behaviour_change(r):
    return r.get("verdict") != "skip" and row_total(r) > 0


def recent_rows(rows, days=WINDOW_DAYS):
    """Rows within `days` of the latest merge date in `rows`; reads no wall clock."""
    dated = []
    for r in rows:
        dt = parse_date(r.get("date"))
        if dt is not None:
            dated.append((r, dt))
    if not dated:
        return list(rows)
    latest = max(dt for _, dt in dated)
    cutoff = latest - timedelta(days=days)
    return [r for r, dt in dated if dt >= cutoff]


def compute_rates(rows):
    """Aggregate red-first, vacuous, happy-path-only and unmeasured rates.

    `measured` is red + absent + vacuous: the scenarios the base engine actually ran.
    Every share but the unmeasured one divides by it, so a scenario the check could not
    run (`unrevertable`) never dilutes a rate. `unrevertable_rate` divides by every
    recorded scenario instead. Partial counts (from a newer `redfirst.py`) sit in their
    own keys and in no rate's numerator.
    """
    bm = [r for r in rows if is_behaviour_change(r)]
    if not bm:
        return None
    merges = len(bm)
    red_merges = sum(1 for r in bm if r["red"] > 0)
    red = sum(r["red"] for r in bm)
    absent = sum(r["absent"] for r in bm)
    vacuous = sum(r["vacuous"] for r in bm)
    unrevertable = sum(r["unrevertable"] for r in bm)
    total = red + absent + vacuous + unrevertable
    measured = red + absent + vacuous
    rates = {
        "merges": merges,
        "red_merges": red_merges,
        "red": red,
        "absent": absent,
        "vacuous": vacuous,
        "unrevertable": unrevertable,
        "measured": measured,
        "total": total,
        "red_first_rate": 100.0 * red_merges / merges,
        "vacuous_rate": 100.0 * vacuous / measured if measured else None,
        "happy_path_rate": 100.0 * absent / measured if measured else None,
        "red_scenario_rate": 100.0 * red / measured if measured else None,
        "unrevertable_rate": 100.0 * unrevertable / total if total else None,
    }
    for extra in ("vacuous_partial", "absent_partial"):
        if any(extra in r for r in bm):
            rates[extra] = sum(r.get(extra, 0) for r in bm)
    return rates


def weekly_series(rows):
    """Group dated behaviour-changing rows by ISO week and compute weekly percentage series."""
    buckets = {}
    for r in rows:
        if not is_behaviour_change(r):
            continue
        dt = parse_date(r.get("date"))
        if dt is None:
            continue
        iso = dt.isocalendar()
        key = (iso[0], iso[1])
        buckets.setdefault(key, []).append(r)
    labels = []
    series = {"red-first": [], "vacuous": [], "happy-path-only": []}
    for y, w in sorted(buckets):
        rates = compute_rates(buckets[(y, w)])
        if not rates:
            continue
        labels.append(f"{y}-W{w:02d}")
        series["red-first"].append(round(rates["red_first_rate"], 1))
        series["vacuous"].append(round(rates["vacuous_rate"], 1))
        series["happy-path-only"].append(round(rates["happy_path_rate"], 1))
    return labels, series


# ---------------------------------------------------------------- other inputs


def _parse_int(value):
    try:
        return int(str(value).strip().replace(",", ""))
    except (ValueError, TypeError):
        return None


def _parse_comment_meta(lines):
    meta = {}
    for line in lines:
        if not line.startswith("#"):
            continue
        body = line[1:].strip()
        for m in re.finditer(r"\b(tried|survived|missed|total)\s*[=:\t]\s*(\d[\d,]*)", body, re.I):
            val = _parse_int(m.group(2))
            if val is not None:
                meta[m.group(1).lower()] = val
    return meta


def parse_survivors(text):
    """Parse target/static-report/mutants-survivors.tsv; return None when empty."""
    if not text or not text.strip():
        return None
    lines = [ln.rstrip("\r\n") for ln in text.splitlines() if ln.strip()]
    meta = _parse_comment_meta(lines)
    data_lines = [ln for ln in lines if not ln.lstrip().startswith("#")]
    if not data_lines:
        tried = meta.get("tried", meta.get("total"))
        survived = meta.get("survived", meta.get("missed"))
        if tried is None and survived is None:
            return None
        return {"tried": tried, "survived": survived or 0, "by_file": []}

    cols = [c.strip().lower() for c in data_lines[0].split("\t")]
    header_words = {"file", "path", "outcome", "status", "tried", "total", "survived", "missed", "survivors", "line", "mutant", "replacement", "function"}
    has_header = any(c in header_words for c in cols)
    rows = [ln.split("\t") for ln in (data_lines[1:] if has_header else data_lines)]
    if not has_header:
        cols = ["file"] + [f"col{i}" for i in range(1, max((len(r) for r in rows), default=1))]

    def col_idx(*names):
        for name in names:
            if name in cols:
                return cols.index(name)
        return None

    f_idx = col_idx("file", "path")
    if f_idx is None:
        f_idx = 0
    tried_idx = col_idx("tried", "total", "mutants")
    surv_idx = col_idx("survived", "missed", "survivors")
    out_idx = col_idx("outcome", "status")

    per_file = {}
    total_tried = 0
    total_survived = 0

    if tried_idx is not None and surv_idx is not None:
        # Per-file summary table: file, tried, survived
        for r in rows:
            if len(r) <= max(f_idx, tried_idx, surv_idx):
                continue
            fname = r[f_idx].strip()
            t = _parse_int(r[tried_idx])
            s = _parse_int(r[surv_idx])
            if not fname or t is None or s is None:
                continue
            prev_s, prev_t = per_file.get(fname, (0, 0))
            per_file[fname] = (prev_s + s, prev_t + t)
            total_tried += t
            total_survived += s
        by_file = sorted(
            [(f, s, t) for f, (s, t) in per_file.items() if s > 0],
            key=lambda x: (-x[1], x[0]),
        )
        return {"tried": total_tried, "survived": total_survived, "by_file": by_file}

    if out_idx is not None:
        # Per-mutant rows with an outcome/status column
        for r in rows:
            if len(r) <= max(f_idx, out_idx):
                continue
            fname = r[f_idx].strip()
            outcome = r[out_idx].strip().lower()
            if not fname or outcome not in TRIED_WORDS:
                continue
            prev_s, prev_t = per_file.get(fname, (0, 0))
            is_surv = outcome in SURVIVED_WORDS
            per_file[fname] = (prev_s + (1 if is_surv else 0), prev_t + 1)
            total_tried += 1
            if is_surv:
                total_survived += 1
        by_file = sorted(
            [(f, s, t) for f, (s, t) in per_file.items() if s > 0],
            key=lambda x: (-x[1], x[0]),
        )
        return {"tried": total_tried, "survived": total_survived, "by_file": by_file}

    # Survivors-only rows (one row per surviving mutant)
    for r in rows:
        if len(r) <= f_idx:
            continue
        fname = r[f_idx].strip()
        if not fname:
            continue
        per_file[fname] = per_file.get(fname, 0) + 1
        total_survived += 1
    by_file = sorted([(f, s, None) for f, s in per_file.items()], key=lambda x: (-x[1], x[0]))
    tried = meta.get("tried", meta.get("total"))
    return {"tried": tried, "survived": total_survived, "by_file": by_file}


SUMMARY_NAME = "mutants-summary.txt"
UNKNOWN_SWEEP = {
    "baseline-failed": "baseline failed, no mutants tested",
    "none-tested": "no mutants tested",
}


def read_summary(path):
    """The sweep's sidecar (`key=value` lines next to the TSV), or None."""
    side = os.path.join(os.path.dirname(path), SUMMARY_NAME)
    if not os.path.isfile(side):
        return None
    out = {}
    with open(side, encoding="utf-8") as fh:
        for line in fh:
            key, _, val = line.strip().partition("=")
            out[key] = val
    return out


def read_survivors(path):
    """The latest sweep: the TSV's survivors plus the sidecar's tried count. A
    sweep whose baseline failed or that tested no mutant has no survivors
    because it has no result, so it reads as `status` unknown, never as clean."""
    summary = read_summary(path)
    if summary is not None and summary.get("status") in UNKNOWN_SWEEP:
        return {"tried": None, "survived": 0, "by_file": [], "status": summary["status"]}
    got = None
    if os.path.isfile(path):
        with open(path, encoding="utf-8") as fh:
            got = parse_survivors(fh.read())
    if summary is not None:
        tried = _parse_int(summary.get("tried"))
        if got is None:
            got = {"tried": None, "survived": 0, "by_file": []}
        if got["tried"] is None:
            got["tried"] = tried
        if not got["survived"]:
            got["survived"] = _parse_int(summary.get("survived")) or 0
    return got


def _const_rows(text, const_name):
    """Count `(M::Variant, ...)` rows inside `pub const <const_name>: ... ];`."""
    marker = f"pub const {const_name}:"
    at = text.find(marker)
    if at < 0:
        return 0
    end = text.find("];", at)
    if end < 0:
        raise SystemExit(f"proving: `{marker}` has no closing `];`")
    return len(re.findall(r"\(\s*M::\w+,", text[at:end]))


def read_mutants(mutant_dir):
    """Count rule-wide ALL and claim-scoped SCOPED rows across mutant/*.rs, or None if absent."""
    if not os.path.isdir(mutant_dir):
        return None
    files = sorted(f for f in os.listdir(mutant_dir) if f.endswith(".rs"))
    if not files:
        return None
    all_n = 0
    scoped_n = 0
    for name in files:
        with open(os.path.join(mutant_dir, name), encoding="utf-8") as fh:
            text = fh.read()
        all_n += _const_rows(text, "ALL")
        scoped_n += _const_rows(text, "SCOPED")
    return {"all": all_n, "scoped": scoped_n, "files": len(files)}


def read_scenarios(scenarios_dir):
    """Count scenarios/**/*.scn files, or None when the directory does not exist."""
    if not os.path.isdir(scenarios_dir):
        return None
    count = 0
    for _, _, files in os.walk(scenarios_dir):
        count += sum(1 for f in files if f.endswith(".scn"))
    return count


def collect_inputs(root=ROOT):
    return {
        "strength": read_strength(os.path.join(root, STRENGTH_REL)),
        "survivors": read_survivors(os.path.join(root, SURVIVORS_REL)),
        "mutants": read_mutants(os.path.join(root, MUTANTS_DIR_REL)),
        "scenarios": read_scenarios(os.path.join(root, SCENARIOS_REL)),
    }


# ---------------------------------------------------------------- chart


def empty_chart(title, unit, note):
    """Themed empty-state SVG matching tools/bench/charts.py when no weekly rows exist."""
    width, height = 684, 268
    label = html.escape(title, quote=True)
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" '
        f'width="{width}" height="{height}" role="img" aria-label="{label}">'
        f"{charts.STYLE}"
        f'<text class="gxt" x="0" y="15">{html.escape(title)}</text>'
        f'<text class="gxm" x="{width}" y="15" text-anchor="end">{html.escape(unit)}</text>'
        f'<rect x="64" y="38" width="470" height="170" fill="none" class="gxg" rx="4"/>'
        f'<text class="gxm" x="299" y="127" text-anchor="middle">{NO_DATA}</text>'
        f'<text class="gxm" x="0" y="246">{html.escape(note)}</text>'
        "</svg>\n"
    )


def render_trend_svg(strength):
    title = "Weekly proof strength rates"
    unit = "percent"
    note = "red-first: merges with a red scenario; vacuous and happy-path-only: share of measured scenarios"
    rows = (strength or {}).get("rows") or []
    labels, series = weekly_series(rows)
    if not labels:
        return empty_chart(title, unit, note)
    return charts.trend(title, unit, thin(labels), series, log=False, note=note) + "\n"


# ---------------------------------------------------------------- page rendering


def tiles(inputs):
    """Eight stat tiles in .stats.cols3 markup; any missing input renders 'no data yet'."""
    strength = inputs["strength"]
    survivors = inputs["survivors"]
    mutants = inputs["mutants"]
    scenarios = inputs["scenarios"]

    all_rows = (strength or {}).get("rows") or []
    win = recent_rows(all_rows)
    win_rates = compute_rates(win)
    all_rates = compute_rates(all_rows)

    if win_rates:
        rf_val = pct(win_rates["red_first_rate"])
        rf_unit = f"{win_rates['red_merges']:,} of {win_rates['merges']:,} merges, last {WINDOW_DAYS} days"
        rf_cap = (
            f"all time: {all_rates['red_merges']:,} of {all_rates['merges']:,} merges"
            if all_rates and all_rates["merges"] != win_rates["merges"]
            else "behaviour-changing merges"
        )
        vac_val = pct(win_rates["vacuous_rate"])
        vac_unit = (
            f"{win_rates['vacuous']:,} of {win_rates['measured']:,} measured scenarios, "
            f"last {WINDOW_DAYS} days"
        )
        vac_cap = (
            f"all time: {pct(all_rates['vacuous_rate'])} "
            f"({all_rates['vacuous']:,} of {all_rates['measured']:,})"
            if all_rates and all_rates["measured"] != win_rates["measured"]
            else "pass without the change"
        )
        hp_val = pct(win_rates["happy_path_rate"])
        hp_unit = (
            f"{win_rates['absent']:,} of {win_rates['measured']:,} measured scenarios, "
            f"last {WINDOW_DAYS} days"
        )
        hp_cap = (
            f"all time: {pct(all_rates['happy_path_rate'])} "
            f"({all_rates['absent']:,} of {all_rates['measured']:,})"
            if all_rates and all_rates["measured"] != win_rates["measured"]
            else "fail only because base cannot run them"
        )
        unrev_val = pct(win_rates["unrevertable_rate"])
        unrev_unit = (
            f"{win_rates['unrevertable']:,} of {win_rates['total']:,} recorded scenarios, "
            f"last {WINDOW_DAYS} days"
        )
        unrev_cap = (
            f"all time: {pct(all_rates['unrevertable_rate'])} "
            f"({all_rates['unrevertable']:,} of {all_rates['total']:,})"
            if all_rates and all_rates["total"] != win_rates["total"]
            else "the base engine did not build"
        )
    else:
        rf_val, rf_unit, rf_cap = NO_DATA, f"last {WINDOW_DAYS} days", "waiting on strength.json"
        vac_val, vac_unit, vac_cap = NO_DATA, "measured scenarios", "pass without the change"
        hp_val, hp_unit, hp_cap = NO_DATA, "measured scenarios", "fail only because base cannot run them"
        unrev_val, unrev_unit = NO_DATA, "recorded scenarios"
        unrev_cap = "the base engine did not build"

    # A merge that changed production with no scenario to check it: a named skip row,
    # never the rows recorded before the reason was kept (those stay unknown).
    no_scn = sum(1 for r in win if r.get("kind") == NO_SCENARIO)
    unknown = sum(1 for r in win if r.get("kind") == UNKNOWN)
    all_no_scn = sum(1 for r in all_rows if r.get("kind") == NO_SCENARIO)
    if win:
        noscn_val = num(no_scn)
        noscn_unit = (
            f"of {len(win):,} recorded merges ({unknown:,} unknown), last {WINDOW_DAYS} days"
        )
        noscn_cap = (
            f"all time: {all_no_scn:,} of {len(all_rows):,} merges"
            if all_no_scn != no_scn or len(all_rows) != len(win)
            else "merges with no scenario to check"
        )
    else:
        noscn_val, noscn_unit, noscn_cap = NO_DATA, "recorded merges", "merges with no scenario to check"

    if survivors is not None and survivors.get("status") in UNKNOWN_SWEEP:
        pm_val, pm_unit = "unknown", "latest sweep"
        pm_cap = UNKNOWN_SWEEP[survivors["status"]]
    elif survivors is not None:
        surv_n = survivors["survived"]
        tried_n = survivors["tried"]
        if tried_n is not None and tried_n > 0:
            pm_val = f"{surv_n:,} / {tried_n:,}"
            pm_unit = "survived of tried, latest sweep"
            pm_cap = f"{100.0 * (tried_n - surv_n) / tried_n:.1f}% caught"
        elif tried_n == 0:
            pm_val = f"{surv_n:,} / 0"
            pm_unit = "survived of tried, latest sweep"
            pm_cap = "no mutants run"
        else:
            pm_val = f"{surv_n:,}"
            pm_unit = "survivors, latest sweep"
            pm_cap = "total tried not recorded"
    else:
        pm_val, pm_unit, pm_cap = NO_DATA, "latest sweep", "waiting on mutants-survivors.tsv"

    if mutants is not None:
        sc_val = f"{mutants['scoped']:,}"
        sc_unit = "claim-scoped rows"
        sc_cap = f"of {mutants['all'] + mutants['scoped']:,} harness mutants ({mutants['all']:,} rule-wide)"
    else:
        sc_val, sc_unit, sc_cap = NO_DATA, "claim-scoped rows", "mutant catalogue absent"

    if scenarios is not None:
        cor_val = f"{scenarios:,}"
        cor_unit = "scenarios in corpus"
        cor_cap = (
            f"{mutants['all']:,} rule-wide, {mutants['scoped']:,} scoped mutants"
            if mutants is not None
            else f"harness mutants: {NO_DATA}"
        )
    else:
        cor_val = NO_DATA
        cor_unit = "scenarios in corpus"
        cor_cap = (
            f"{mutants['all']:,} rule-wide, {mutants['scoped']:,} scoped mutants"
            if mutants is not None
            else f"harness mutants: {NO_DATA}"
        )

    items = [
        ("Red-first rate", rf_val, rf_unit, rf_cap, "the-red-first-proof"),
        ("Vacuous rate", vac_val, vac_unit, vac_cap, "the-red-first-proof"),
        ("Happy-path-only rate", hp_val, hp_unit, hp_cap, "the-red-first-proof"),
        ("Unmeasured (unrevertable)", unrev_val, unrev_unit, unrev_cap, "the-red-first-proof"),
        ("Production changes with no scenario", noscn_val, noscn_unit, noscn_cap, "the-red-first-proof"),
        ("Production mutants", pm_val, pm_unit, pm_cap, "the-production-sweep"),
        ("Scoped mutant rows", sc_val, sc_unit, sc_cap, "claim-scoped-mutants"),
        ("Scenarios in corpus", cor_val, cor_unit, cor_cap, "what-proven-means-today"),
    ]
    out = ['<div class="stats cols3">']
    for q, v, unit, cap, href in items:
        out.append(
            f'<a class="stat" href="#{href}">'
            f'<span class="stat-q">{html.escape(q)}</span>'
            f'<span class="stat-v">{html.escape(v)}</span>'
            f'<span class="stat-u">{html.escape(unit)}</span>'
            f'<span class="stat-c">{html.escape(cap)}</span></a>'
        )
    out.append("</div>")
    return ["".join(out)]


def merge_table(rows):
    """Per-merge red-first rows, newest first; folded when over five rows."""
    if not rows:
        return [f"Per-merge red-first history: {NO_DATA}.", ""]
    table = []
    for r in reversed(rows):
        day = (r.get("date") or "")[:10] or "-"
        sha = f"`{r['commit'][:7]}`" if r.get("commit") else "-"
        pr = f"#{r['pr']}" if r.get("pr") is not None else "-"
        table.append([
            day,
            sha,
            pr,
            str(r["red"]),
            str(r["absent"]),
            str(r["vacuous"]),
            str(r["unrevertable"]),
            r["verdict"],
            r.get("kind") or UNKNOWN,
        ])
    head = ["Date", "Commit", "PR", "Red", "Absent", "Vacuous", "Unrevertable", "Verdict", "Kind"]
    return small_or_fold("Full numbers: per-merge red-first results", head, table)


def survivors_table(survivors):
    """Production mutant survivors grouped by file; folded when over five rows."""
    if survivors is None:
        return [f"Latest production mutant sweep: {NO_DATA}.", ""]
    if survivors.get("status") in UNKNOWN_SWEEP:
        return [f"The latest production mutant sweep has no result: {UNKNOWN_SWEEP[survivors['status']]}.", ""]
    by_file = survivors["by_file"]
    if not by_file:
        if survivors["tried"] is not None:
            return [f"No production mutant survived the latest sweep ({survivors['tried']:,} tried).", ""]
        return ["No production mutant survived the latest sweep.", ""]
    has_tried = any(t is not None for _, _, t in by_file)
    if has_tried:
        head = ["File", "Survived", "Tried"]
        rows = [[breakable(f), str(s), str(t) if t is not None else "-"] for f, s, t in by_file]
    else:
        head = ["File", "Survived"]
        rows = [[breakable(f), str(s)] for f, s, _ in by_file]
    return small_or_fold("Full numbers: production mutant survivors by file", head, rows)


def render_page(inputs):
    strength = inputs["strength"]
    rows = (strength or {}).get("rows") or []
    out = [
        "# How a rule is proven",
        "",
        "A rule counts as `follows` in the [CR ledger](compliance.md) only when a passing scenario cites it and",
        "a deliberately wrong engine breaks that scenario on an `[expect]` fact. That harness mutant proves the",
        "scenario is wired to the rule, not that it tested the production change. This page sets out the proof",
        "model and tracks how strong new proofs are, from red-first checks, claim-scoped mutants and production sweeps.",
        "",
        "```mermaid",
        "flowchart LR",
        '  CH["engine change"] --> SC[("new scenarios")]',
        '  SC --> RF{"red on base?"}',
        '  RF -->|expect fail| RED["red"]',
        '  RF -->|cannot run| ABS["absent"]',
        '  RF -->|passes| VAC["vacuous"]',
        '  SC --> HM{"harness mutant<br/>kills it?"}',
        '  HM -->|rule-wide or scoped| LED["ledger: follows"]:::key',
        '  HM -->|no| NP["not proven"]',
        '  CH -.-> PM["production mutant sweep"]:::engine',
        '  PM -.-> SV[("survivors report")]',
        "```",
        "",
    ]
    if rows:
        newest = rows[-1]
        stamp = f"`{newest['commit'][:7]}`" + (f", {newest['date'][:16].replace('T', ' ')}" if newest.get("date") else "")
        out += [f"Latest red-first row: commit {stamp}; {len(rows):,} merge{'s' if len(rows) != 1 else ''} recorded.", ""]
    else:
        out += [
            f"Red-first history (`docs/hld/spec/strength.json`): {NO_DATA}. The pins bot appends rows as merges",
            "land, and the Pages publish job regenerates this page and its chart.",
            "",
        ]
    out += tiles(inputs) + [""]
    out += [
        "## Strength over time",
        "",
        "Weekly rates computed from `docs/hld/spec/strength.json` over behaviour-changing merges (merges that",
        "touch both production crates and scenario files). No wall clock is read: the seven-day tiles above are",
        "anchored to the latest recorded merge date.",
        "",
        "![Weekly proof strength rates](img/proving-trend.svg)",
        "",
    ]
    out += merge_table(rows)
    out += [
        "## What proven means today",
        "",
        "The ledger's status rule ([16-scenarios](hld/16-scenarios.md#decisions)) marks a CR id `follows` only",
        "when at least one passing scenario cites it, none fails, multiplayer ids have a four-seat pass, and",
        "`prove_by` in `gx-scenario` sees a harness mutant make the scenario fail on an `[expect]` fact.",
        "",
        "A refusal, a setup error, a spent budget, an open decision or a panic credits nothing; a passing",
        "scenario with no expectation-failing mutant counts as `dry`. For the scenario format, ledger statuses",
        "and static gate, see [Proving the rules](blog/07-proving-the-rules.md).",
        "",
        "## Why that is not enough",
        "",
        "A harness mutant (`CoreEngine::mutant`) edits operands, setup or store state around `exec` and",
        "`control` inside the test runner; it never alters the production line that implements the rule. A",
        "scenario can therefore kill its harness mutant while passing unchanged on the base engine, or while",
        "failing on base only because the old engine cannot parse or set up the case.",
        "",
        "Closing that gap needs two checks that act on the real engine: the red-first proof against the base",
        "engine, and a production mutant sweep over the Rust crates.",
        "",
        "## The red-first proof",
        "",
        "For a merge that edits both production crates and `scenarios/`, `tools/ci/redfirst.py` reverts the",
        "changed production files to base in a scratch worktree, builds `gx-ledger`, and runs the new or",
        "changed scenarios on the base engine.",
        "",
        "| Class | Outcome on base | Meaning |",
        "|---|---|---|",
        "| `red` | fails on an `[expect]` fact | the scenario exercises and guards the production change |",
        "| `absent` | setup, refusal, `not-impl`, `invalid`, `panic` or `dry` | happy-path-only: the old engine could not run the scenario |",
        "| `vacuous` | passes on base | the scenario did not need the production change |",
        "| `unrevertable` | `gx-ledger` failed to build | production and harness changed a shared interface |",
        "",
        "A merge counts as red-first when at least one of its new scenarios is `red`. Vacuous rate is the share",
        "of measured scenarios that pass on base; happy-path-only rate is the share that land in `absent`; the",
        "unmeasured rate is the share of recorded scenarios classed `unrevertable`. A merge's `kind` says why its",
        "scenarios were or were not measured: `measured`, `no-scenario` (production changed with no scenario to",
        "check it), `scenario-only` (a scenario with no production change), `other-skip`, and `unknown` for a row",
        "recorded before the skip reason was kept.",
        "",
        "## Claim-scoped mutants",
        "",
        "A rule-wide mutant row (`ALL`) must kill every passing scenario citing any of its CR ids. When one",
        "rule id covers several independent guards, a one-guard mutant leaves sibling scenarios passing and",
        "cannot be registered rule-wide.",
        "",
        "A claim-scoped row (`SCOPED`) names the scenario stems it targets: it must kill each named scenario on",
        "an `[expect]` fact and credits only those scenarios for the ids they cite. That lets every guard earn",
        "a mutant without breaking unrelated cases under the same rule id.",
        "",
        "## The production sweep",
        "",
        "Production mutants mutate the engine's own Rust source (via `cargo-mutants` in `tools/static/report.sh`)",
        "and run the test suite to find lines whose deletion or inversion no test catches. Each survivor marks a",
        "real engine branch that neither unit tests nor scenarios guard.",
        "",
    ]
    out += survivors_table(inputs["survivors"])
    out += [
        "## Keeping it current",
        "",
        "Derived numbers are never edited by hand ([analytics](hld/19-analytics.md)). The pins bot appends",
        "red-first rows to `docs/hld/spec/strength.json`, and the Pages publish job regenerates this page and",
        "its chart.",
        "",
        "```sh",
        "python3 -I tools/analytics/proving.py page                 # write this page and its chart",
        "python3 -I tools/analytics/proving.py --check              # exit 1 when page or chart is stale",
        "python3 -I tools/analytics/proving.py append --row ROW.json  # add one redfirst.py row to strength.json",
        "```",
        "",
    ]
    return "\n".join(out)


def generate(root=ROOT):
    """Return {absolute_path: text} for docs/proving.md and docs/img/proving-trend.svg."""
    inputs = collect_inputs(root)
    return {
        os.path.join(root, PAGE_REL): render_page(inputs),
        os.path.join(root, TREND_SVG_REL): render_trend_svg(inputs["strength"]),
    }


def write_page(root=ROOT):
    out = generate(root)
    for path, content in out.items():
        parent = os.path.dirname(path)
        if parent:
            os.makedirs(parent, exist_ok=True)
        with open(path, "w", encoding="utf-8") as fh:
            fh.write(content)
    return out


def check_page(root=ROOT):
    out = generate(root)
    problems = []
    for path, want in out.items():
        if not os.path.isfile(path):
            problems.append(f"proving: {os.path.relpath(path, root)} is missing; run tools/analytics/proving.py page")
        else:
            with open(path, encoding="utf-8") as fh:
                have = fh.read()
            if have != want:
                problems.append(f"proving: {os.path.relpath(path, root)} is stale; run tools/analytics/proving.py page")
    for p in problems:
        print(p)
    return 1 if problems else 0


# ---------------------------------------------------------------- CLI


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--check", action="store_true", help="exit 1 if the page or chart is stale")
    ap.add_argument("--root", default=ROOT, help=argparse.SUPPRESS)
    sub = ap.add_subparsers(dest="cmd")
    sub.add_parser("page", help="write docs/proving.md and docs/img/proving-trend.svg")
    ap_app = sub.add_parser("append", help="append one redfirst.py JSON row to strength.json")
    ap_app.add_argument("--row", required=True, help="path to redfirst.py --json output file")
    ap_app.add_argument("--commit", help="override merge commit SHA")
    ap_app.add_argument("--date", help="override merge date (ISO-8601)")
    ap_app.add_argument("--pr", type=int, help="override pull request number")
    a = ap.parse_args(argv)

    root = os.path.abspath(a.root)
    if a.check:
        return check_page(root)
    if a.cmd == "page":
        out = write_page(root)
        print(f"proving: wrote {', '.join(os.path.relpath(p, root) for p in sorted(out))}")
        return 0
    if a.cmd == "append":
        added = append_row(
            os.path.join(root, STRENGTH_REL),
            a.row,
            commit=a.commit,
            date=a.date,
            pr=a.pr,
        )
        state = "added" if added else "kept existing"
        print(f"proving: {state} row in {STRENGTH_REL}")
        return 0
    ap.print_help()
    return 2


if __name__ == "__main__":
    sys.exit(main())
