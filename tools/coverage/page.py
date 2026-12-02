#!/usr/bin/env python3
"""History rows and public page generator for corpus line coverage.

Reads docs/hld/spec/coverage.json (one compact row per measured commit) and
writes docs/coverage.md plus docs/img/coverage-*.svg deterministically with no
wall clock. Imported by tools/coverage/coverage.py for `row`, `page` and
`--check`.
"""

import html
import json
import os
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_DATA = ROOT / "docs" / "hld" / "spec" / "coverage.json"
DEFAULT_PAGE = ROOT / "docs" / "coverage.md"
DEFAULT_IMG_DIR = ROOT / "docs" / "img"

SCHEMA_VERSION = 1
HISTORY_DOC = "docs/hld/25-coverage.md: one row per measured commit"
EMPTY_NOTICE = "No coverage row yet: the pins workflow writes the first one after this lands."
ROW_TOP_UNCOVERED_LIMIT = 10
ROW_MAX_BYTES = 2048
FOLD_THRESHOLD = 5

ENGINE_CRATES = ("gx-state", "gx-view", "gx-core", "gx-prog")
BY_CRATE_SVG = "coverage-by-crate.svg"
TREND_SVG = "coverage-trend.svg"
CHART_FILES = (BY_CRATE_SVG, TREND_SVG)

INPUT_DESCRIPTIONS = {
    "scenarios": "`gx-ledger --run-only` over the scenario corpus (`scenarios/**/*.scn`)",
    "games": "`gx-bench --random-game` over fixed seeded four-seat games (skips when the face release is absent)",
}

sys.path.insert(0, str(ROOT / "tools" / "bench"))
import charts  # noqa: E402  (shared SVG chart renderer; imported only)


# ---------------------------------------------------------------- helpers


def resolve_data_path(data_arg=None, root=ROOT):
    """Resolve the history JSON path from CLI flag, GX_COVERAGE_DATA, or default."""
    if data_arg:
        return Path(data_arg)
    env_path = os.environ.get("GX_COVERAGE_DATA", "").strip()
    if env_path:
        return Path(env_path)
    return Path(root) / "docs" / "hld" / "spec" / "coverage.json"


def empty_history():
    return {"schema": SCHEMA_VERSION, "doc": HISTORY_DOC, "rows": []}


def order_rows(rows):
    """Sort rows deterministically by date then commit; undated rows last by commit."""
    return sorted(
        rows,
        key=lambda r: (0 if r.get("date") else 1, r.get("date") or "", r.get("commit") or ""),
    )


def dump_history(data):
    """Serialize coverage.json with one compact sorted-key row per line."""
    rows = order_rows(data.get("rows") or [])
    rendered = ",\n".join(
        "    " + json.dumps(r, sort_keys=True, separators=(",", ":"))
        for r in rows
    )
    inner = f"\n{rendered}\n  " if rendered else ""
    doc = data.get("doc") or HISTORY_DOC
    return (
        "{\n"
        f'  "schema": {SCHEMA_VERSION},\n'
        f'  "doc": {json.dumps(doc)},\n'
        f'  "rows": [{inner}]\n'
        "}\n"
    )


def load_history(path=DEFAULT_DATA):
    """Load coverage.json; return an empty history object when the file does not exist."""
    path = Path(path)
    if not path.is_file():
        return empty_history()
    raw = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(raw, dict):
        raise ValueError(f"{path}: expected a JSON object")
    rows = raw.get("rows")
    if not isinstance(rows, list):
        raise ValueError(f"{path}: expected 'rows' to be a list")
    return {
        "schema": int(raw.get("schema", SCHEMA_VERSION)),
        "doc": str(raw.get("doc") or HISTORY_DOC),
        "rows": rows,
    }


def _normalize_crate_map(raw):
    out = {}
    for crate, pair in sorted((raw or {}).items()):
        if not isinstance(pair, (list, tuple)) or len(pair) != 2:
            raise ValueError(f"crate {crate!r} must be [covered, total]")
        out[str(crate)] = [int(pair[0]), int(pair[1])]
    return out


def _normalize_top_uncovered(summary):
    """Extract up to ROW_TOP_UNCOVERED_LIMIT entries as compact [path, covered, total]."""
    raw = summary.get("top_uncovered")
    items = []
    if isinstance(raw, list):
        for entry in raw:
            if isinstance(entry, dict):
                path = str(entry["path"])
                cov = int(entry["covered"])
                tot = int(entry["total"])
            elif isinstance(entry, (list, tuple)) and len(entry) >= 3:
                path = str(entry[0])
                cov = int(entry[1])
                tot = int(entry[2])
            else:
                continue
            unc = tot - cov
            if unc > 0:
                items.append((unc, path, cov, tot))
    elif isinstance(summary.get("files"), dict):
        for path, pair in summary["files"].items():
            cov, tot = int(pair[0]), int(pair[1])
            unc = tot - cov
            if unc > 0:
                items.append((unc, str(path), cov, tot))
    items.sort(key=lambda x: (-x[0], x[1]))
    return [[p, c, t] for _, p, c, t in items[:ROW_TOP_UNCOVERED_LIMIT]]


def row_from_summary(summary):
    """Build one compact coverage.json row from a coverage.py measure summary.json dict."""
    if not isinstance(summary, dict):
        raise ValueError("summary must be a JSON object")
    commit = str(summary.get("commit") or "").strip()
    if not commit:
        raise ValueError("summary is missing 'commit'")
    date = str(summary.get("date") or "").strip()
    if not date:
        raise ValueError("summary is missing 'date'")
    inputs_out = {}
    for name, info in sorted((summary.get("inputs") or {}).items()):
        if not isinstance(info, dict):
            raise ValueError(f"input {name!r} must be an object")
        inputs_out[str(name)] = {
            "status": str(info.get("status") or "skipped"),
            "crates": _normalize_crate_map(info.get("crates")),
        }
    ever = summary.get("ever")
    lost = summary.get("lost")
    row = {
        "commit": commit,
        "date": date,
        "inputs": inputs_out,
        "crates": _normalize_crate_map(summary.get("crates")),
        "ever": int(ever) if ever is not None else None,
        "lost": int(lost) if lost is not None else None,
        "top_uncovered": _normalize_top_uncovered(summary),
    }
    if summary.get("ever_restarted"):
        row["ever_restarted"] = True
    return row


def upsert_row(data, new_row):
    """Insert or replace the row for new_row['commit'], keeping rows sorted by date then commit."""
    rows = list(data.get("rows") or [])
    commit = new_row["commit"]
    replaced = False
    for i, existing in enumerate(rows):
        if existing.get("commit") == commit:
            rows[i] = new_row
            replaced = True
            break
    if not replaced:
        rows.append(new_row)
    data["rows"] = order_rows(rows)
    return replaced


def append_summary(summary_path, data_path=DEFAULT_DATA):
    """Read summary_path, upsert its row into data_path, and return (row, replaced, row_bytes)."""
    summary = json.loads(Path(summary_path).read_text(encoding="utf-8"))
    new_row = row_from_summary(summary)
    row_bytes = len(json.dumps(new_row, sort_keys=True, separators=(",", ":")).encode("utf-8"))
    data_path = Path(data_path)
    data = load_history(data_path)
    replaced = upsert_row(data, new_row)
    data_path.parent.mkdir(parents=True, exist_ok=True)
    data_path.write_text(dump_history(data), encoding="utf-8")
    return new_row, replaced, row_bytes


# ---------------------------------------------------------------- formatting helpers


def num(value):
    return "n/a" if value is None else f"{value:,}"


def pct_value(covered, total):
    if not total:
        return 0.0
    return 100.0 * covered / total


def fmt_pct(covered, total):
    return f"{pct_value(covered, total):.1f}%" if total else "n/a"


def thin(labels, keep=8):
    """Keep every label when few, else about `keep` evenly spaced, always the last."""
    if len(labels) <= keep:
        return labels
    step = -(-len(labels) // keep)
    last = len(labels) - 1
    return [
        lab if i == last or (i % step == 0 and last - i >= step) else ""
        for i, lab in enumerate(labels)
    ]


def breakable(path_text):
    """Inline code that may wrap after `/` and `_` so long paths fit table cells."""
    esc = html.escape(path_text)
    return "<code>" + re.sub(r"([/_])(?=[\w.])", r"\1<wbr>", esc) + "</code>"


def engine_totals(row):
    """Sum (covered, total) across the four core engine crates."""
    crates = row.get("crates") or {}
    cov = 0
    tot = 0
    for name in ENGINE_CRATES:
        pair = crates.get(name)
        if pair:
            cov += int(pair[0])
            tot += int(pair[1])
    return cov, tot


def all_totals(row):
    """Sum (covered, total) across every crate in the row."""
    crates = row.get("crates") or {}
    cov = sum(int(pair[0]) for pair in crates.values())
    tot = sum(int(pair[1]) for pair in crates.values())
    return cov, tot


def _against(earlier, getter):
    for r in reversed(earlier):
        v = getter(r)
        if v is not None:
            return v, r["commit"][:7]
    return None


def _delta_text(now_val, before):
    if now_val is None or before is None:
        return "no earlier row"
    diff = now_val - before[0]
    short = f" since <code>{html.escape(before[1])}</code>"
    if diff == 0:
        return "unchanged" + short
    sign = "+" if diff > 0 else "-"
    return f"{sign}{abs(diff):,}" + short


def _ordered_crates(row):
    """Core engine crates first, then any remaining crates sorted alphabetically."""
    present = set((row.get("crates") or {}).keys())
    for info in (row.get("inputs") or {}).values():
        present.update((info.get("crates") or {}).keys())
    core = [c for c in ENGINE_CRATES if c in present]
    rest = sorted(c for c in present if c not in ENGINE_CRATES)
    return core + rest


def _ordered_inputs(row):
    """Preferred input display order: scenarios, games, then any additional inputs sorted."""
    names = list((row.get("inputs") or {}).keys())
    pref = [n for n in ("scenarios", "games") if n in names]
    rest = sorted(n for n in names if n not in pref)
    return pref + rest


def _top_uncovered_rows(row):
    """Return [(path, covered, total, uncovered)] sorted by uncovered desc, path asc."""
    out = []
    for entry in row.get("top_uncovered") or []:
        if isinstance(entry, dict):
            path = str(entry["path"])
            cov = int(entry["covered"])
            tot = int(entry["total"])
        else:
            path = str(entry[0])
            cov = int(entry[1])
            tot = int(entry[2])
        out.append((path, cov, tot, tot - cov))
    return out


# ---------------------------------------------------------------- charts


def render_by_crate_svg(row):
    """Grouped horizontal bar chart of covered percent per crate by input (scenarios, games, all)."""
    crates = _ordered_crates(row)
    inputs = row.get("inputs") or {}
    input_names = _ordered_inputs(row)
    series_order = input_names + ["all"]
    groups = []
    for crate in crates:
        vals = {}
        for name in input_names:
            info = inputs.get(name) or {}
            if info.get("status") != "ok":
                vals[name] = None
            else:
                pair = (info.get("crates") or {}).get(crate)
                vals[name] = round(pct_value(pair[0], pair[1]), 1) if pair and pair[1] else None
        all_pair = (row.get("crates") or {}).get(crate)
        vals["all"] = round(pct_value(all_pair[0], all_pair[1]), 1) if all_pair and all_pair[1] else None
        groups.append((crate, vals))
    skipped = [n for n in input_names if (inputs.get(n) or {}).get("status") != "ok"]
    note = f"commit {row['commit'][:7]}"
    if skipped:
        note += f"; skipped: {', '.join(skipped)}"
    return charts.grouped_bars(
        "Line coverage by crate and input",
        "percent of lines",
        groups,
        series_order,
        log=False,
        note=note,
    ) + "\n"


def render_trend_svg(rows):
    """Trend chart of covered lines per core engine crate over the history rows."""
    labels = thin([r["commit"][:7] for r in rows])
    series = {}
    for crate in ENGINE_CRATES:
        vals = []
        has_any = False
        for r in rows:
            pair = (r.get("crates") or {}).get(crate)
            if pair is not None:
                vals.append(int(pair[0]))
                has_any = True
            else:
                vals.append(None)
        if has_any:
            series[crate] = vals
    if not series:
        # Fallback if a synthetic fixture has no core crates: plot all-crates total.
        series["all crates"] = [all_totals(r)[0] for r in rows]
    return charts.trend(
        "Covered lines per engine crate",
        "lines",
        labels,
        series,
        log=False,
        note="core crates: gx-state, gx-view, gx-core, gx-prog (all inputs combined)",
    ) + "\n"


# ---------------------------------------------------------------- page rendering


def _tiles(now, earlier):
    """Four stat tiles in .stats markup."""
    eng_cov, eng_tot = engine_totals(now)
    eng_before = _against(earlier, lambda r: engine_totals(r)[0] if engine_totals(r)[1] else None)
    eng_change = _delta_text(eng_cov, eng_before) if eng_before else "first measured row"

    ever = now.get("ever")
    ever_restarted = bool(now.get("ever_restarted"))
    if ever is None:
        ever_val = "n/a"
        ever_unit = "lines executed on any commit"
        ever_change = "pending ever-covered tracking"
    else:
        ever_val = num(ever)
        ever_unit = "lines executed on any commit"
        if ever_restarted:
            ever_change = "restarted on this commit"
        else:
            ever_before = _against(earlier, lambda r: r.get("ever"))
            ever_change = _delta_text(ever, ever_before) if ever_before else "first tracked row"

    lost = now.get("lost")
    if lost is None:
        lost_val = "n/a"
        lost_unit = "since the previous row"
        lost_change = "pending lost-coverage tracking"
    else:
        lost_val = num(lost)
        lost_unit = "previously covered lines now missed"
        if ever_restarted:
            lost_change = "restarted on this commit"
        elif earlier:
            lost_change = f"vs <code>{html.escape(earlier[-1]['commit'][:7])}</code>"
        else:
            lost_change = "first tracked row"

    all_cov, all_tot = all_totals(now)
    crate_count = len(now.get("crates") or {})
    inputs = now.get("inputs") or {}
    ok_inputs = sum(1 for info in inputs.values() if info.get("status") == "ok")
    total_inputs = len(inputs)
    crates_change = (
        f"{ok_inputs} of {total_inputs} inputs ran"
        if total_inputs
        else "no inputs recorded"
    )

    items = [
        (
            "Engine lines covered",
            num(eng_cov),
            f"of {num(eng_tot)} ({fmt_pct(eng_cov, eng_tot)}) in 4 core crates",
            eng_change,
            "how-it-is-measured",
        ),
        (
            "Ever covered",
            ever_val,
            ever_unit,
            ever_change,
            "how-it-is-measured",
        ),
        (
            "Lost coverage",
            lost_val,
            lost_unit,
            lost_change,
            "biggest-uncovered-areas",
        ),
        (
            "Crates measured",
            num(crate_count),
            f"{num(all_cov)} of {num(all_tot)} lines ({fmt_pct(all_cov, all_tot)})",
            crates_change,
            "inputs",
        ),
    ]
    out = ['<div class="stats">']
    for q, v, unit, change, href in items:
        out.append(
            f'<a class="stat" href="#{href}">'
            f'<span class="stat-q">{html.escape(q)}</span>'
            f'<span class="stat-v">{html.escape(v)}</span>'
            f'<span class="stat-u">{html.escape(unit)}</span>'
            f'<span class="stat-c">{change}</span></a>'
        )
    out.append("</div>")
    return ["".join(out)]


def _table_lines(head, rows):
    out = [f"| {' | '.join(head)} |", "|" + "---|" * len(head)]
    out += [f"| {' | '.join(str(c) for c in r)} |" for r in rows]
    return out


def _biggest_uncovered_section(now):
    lines = [
        "## Biggest uncovered areas",
        "",
        "Source files with the most uncovered lines in the latest combined measurement, largest first.",
        "",
    ]
    top = _top_uncovered_rows(now)
    if not top:
        lines += ["Every measured source file had full line coverage on this commit.", ""]
        return lines
    head = ["File", "Covered", "Total", "Uncovered", "Covered %"]
    body = [
        [breakable(p), num(c), num(t), num(u), fmt_pct(c, t)]
        for p, c, t, u in top
    ]
    if len(body) > FOLD_THRESHOLD:
        lines += [
            "<details>",
            f"<summary>Full numbers: biggest uncovered files, {len(body)} rows</summary>",
            "",
        ]
        lines += _table_lines(head, body)
        lines += ["", "</details>", ""]
    else:
        lines += _table_lines(head, body) + [""]
    return lines


def _inputs_section(now=None):
    lines = [
        "## Inputs",
        "",
        "Each measurement builds the instrumented binaries once and runs the corpus inputs listed in",
        "`tools/coverage/inputs.toml`.",
        "",
    ]
    if now is None:
        head = ["Input", "What it runs"]
        body = [
            [f"`{name}`", INPUT_DESCRIPTIONS[name]]
            for name in ("scenarios", "games")
        ]
        lines += _table_lines(head, body) + [""]
        return lines

    inputs = now.get("inputs") or {}
    names = _ordered_inputs(now)
    head = ["Input", "Status", "Lines covered", "What it runs"]
    body = []
    skipped = []
    for name in names:
        info = inputs.get(name) or {}
        status = info.get("status") or "skipped"
        if status == "ok":
            crates = info.get("crates") or {}
            cov = sum(int(p[0]) for p in crates.values())
            tot = sum(int(p[1]) for p in crates.values())
            lines_col = f"{num(cov)} of {num(tot)} ({fmt_pct(cov, tot)})"
        else:
            lines_col = "skipped"
            skipped.append(name)
        desc = INPUT_DESCRIPTIONS.get(name, "configured in `tools/coverage/inputs.toml`")
        body.append([f"`{name}`", f"`{status}`", lines_col, desc])
    if body:
        if len(body) > FOLD_THRESHOLD:
            lines += [
                "<details>",
                f"<summary>Full numbers: corpus inputs, {len(body)} rows</summary>",
                "",
            ]
            lines += _table_lines(head, body)
            lines += ["", "</details>", ""]
        else:
            lines += _table_lines(head, body) + [""]
    for name in skipped:
        lines += [
            f"Input `{name}` was skipped on commit `{now['commit'][:7]}`: its data or driver prerequisite was absent, so the combined totals reflect only the inputs that ran.",
            "",
        ]
    return lines


def _pipeline_section():
    return [
        "## How it is measured",
        "",
        "```mermaid",
        "flowchart LR",
        '  B["instrumented build"] --> SC["scenarios<br/>gx-ledger"]',
        '  B --> GM["sample games<br/>gx-bench"]',
        '  SC --> P1[("scenarios.profdata")]',
        '  GM --> P2[("games.profdata")]',
        "  P1 --> PA[(\"all.profdata\")]",
        "  P2 --> PA",
        '  PA --> LC[("lcov and<br/>summary.json")]',
        '  LC --> RW[("coverage.json<br/>history rows")]',
        '  RW --> PG["coverage page<br/>and charts"]:::key',
        "```",
        "",
        "Every input runs against binaries from one instrumented build so `llvm-profdata` can merge them",
        "into `all.profdata`; raw profiles, merged profiles, LCOV files and HTML reports stay untracked.",
        "Only the compact history rows in [`coverage.json`](hld/spec/coverage.json) and this generated page",
        "are committed, written by the pins workflow (see [25-coverage](hld/25-coverage.md)).",
        "",
        "```sh",
        "python3 -I tools/coverage/coverage.py measure              # build, run inputs, write summary.json",
        "python3 -I tools/coverage/coverage.py row --summary FILE   # append or replace one row in coverage.json",
        "python3 -I tools/coverage/coverage.py page                 # write this page and its charts",
        "python3 -I tools/coverage/coverage.py --check              # exit 1 when the page or a chart is stale",
        "```",
        "",
    ]


def render_page(data):
    """Render docs/coverage.md text deterministically from coverage.json data."""
    rows = order_rows(data.get("rows") or [])
    out = [
        "# Line coverage: what the corpus executes",
        "",
        "Line coverage shows which lines of the engine the scenario corpus and sample games execute, by crate and over time.",
        "Lines that neither scenarios nor games ever touch mark untested branches, dead code or missing scenarios.",
        "The history lives in [`coverage.json`](hld/spec/coverage.json), one row per measured commit; the design is [coverage](hld/25-coverage.md).",
        "",
    ]
    if not rows:
        out += [EMPTY_NOTICE, ""]
        out += _inputs_section(None)
        out += _pipeline_section()
        return "\n".join(out)

    now = rows[-1]
    first = rows[0]
    date_part = f", {now['date'][:16].replace('T', ' ')}" if now.get("date") else ""
    if len(rows) == 1:
        hist = "1 row of history"
    else:
        hist = f"{len(rows):,} rows of history since `{first['commit'][:7]}`"
    out += [f"Latest row: commit `{now['commit'][:7]}`{date_part}; {hist}.", ""]
    if now.get("ever_restarted"):
        out += [
            f"The ever-covered set was restarted on commit `{now['commit'][:7]}` (no prior ever file was supplied); ever-covered tracking begins fresh from this commit.",
            "",
        ]
    out += _tiles(now, rows[:-1]) + [""]
    out += [
        f"![Line coverage by crate and input](img/{BY_CRATE_SVG})",
        "",
        f"![Covered lines per engine crate](img/{TREND_SVG})",
        "",
    ]
    out += _biggest_uncovered_section(now)
    out += _inputs_section(now)
    out += _pipeline_section()
    return "\n".join(out)


def generate(data, page_path=DEFAULT_PAGE, img_dir=DEFAULT_IMG_DIR):
    """Return {Path: text} for the page and (when rows exist) its two SVG charts."""
    rows = order_rows(data.get("rows") or [])
    page_path = Path(page_path)
    img_dir = Path(img_dir)
    out = {page_path: render_page(data)}
    if rows:
        out[img_dir / BY_CRATE_SVG] = render_by_crate_svg(rows[-1])
        out[img_dir / TREND_SVG] = render_trend_svg(rows)
    return out


def write_outputs(data_path=DEFAULT_DATA, page_path=DEFAULT_PAGE, img_dir=DEFAULT_IMG_DIR):
    """Write docs/coverage.md and (when rows exist) docs/img/coverage-*.svg."""
    data = load_history(data_path)
    img_dir = Path(img_dir)
    out = generate(data, page_path=page_path, img_dir=img_dir)
    for path, content in out.items():
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content, encoding="utf-8")
    if not (data.get("rows") or []):
        for name in CHART_FILES:
            stale = img_dir / name
            if stale.exists():
                stale.unlink()
    return out


def check_outputs(data_path=DEFAULT_DATA, page_path=DEFAULT_PAGE, img_dir=DEFAULT_IMG_DIR):
    """Return list of drift/format problems; empty list means clean."""
    data_path = Path(data_path)
    page_path = Path(page_path)
    img_dir = Path(img_dir)
    problems = []
    if not data_path.is_file():
        return [f"coverage: {data_path} is missing"]
    raw_text = data_path.read_text(encoding="utf-8")
    try:
        data = load_history(data_path)
    except (ValueError, json.JSONDecodeError) as e:
        return [f"coverage: invalid {data_path}: {e}"]
    seen = set()
    for r in data["rows"]:
        sha = r.get("commit")
        if sha in seen:
            problems.append(f"coverage: duplicate commit {sha!r} in {data_path}")
        seen.add(sha)
    if raw_text != dump_history(data):
        problems.append(f"coverage: {data_path} is not in canonical form; run coverage.py row/page")
    expected = generate(data, page_path=page_path, img_dir=img_dir)
    for path, want in expected.items():
        if not path.is_file():
            problems.append(f"coverage: {path} is missing; run tools/coverage/coverage.py page")
        elif path.read_text(encoding="utf-8") != want:
            problems.append(f"coverage: {path} is stale; run tools/coverage/coverage.py page")
    if not data["rows"]:
        for name in CHART_FILES:
            extra = img_dir / name
            if extra.is_file():
                problems.append(f"coverage: {extra} should not exist with no rows; run tools/coverage/coverage.py page")
    return problems
