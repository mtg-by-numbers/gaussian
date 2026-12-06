#!/usr/bin/env python3
"""Whole-game profiler for real-card play (PF0-B, report-only).

Measures where a real-card game spends its instructions and cycles:
  1. Callgrind of `xengine` at two game counts (default 20 and 60) with
     `--collect-atstart=no --toggle-collect=*Table*play*` (falling back to full
     collection + differencing if toggle collects nothing): inclusive Ir of
     `phase_reset`, `phase_start`, `phase_policy`, `phase_engine`, top 25 self
     and inclusive symbols, and the `--kinds` decision histogram with the
     estimated Ir share of single-option decisions.
  2. Callgrind of `gx-bench real_cmdr_game N 4` at two counts (default 100 and
     500, capped at 20 minutes per run): top 25 self and inclusive symbols per
     decision.
  3. `perf stat` of `xengine` at G and 3G games (default G=1000), differenced
     per game (instructions, cycles, IPC, branches, branch misses, L1 misses).
  4. `perf record -F 4999 --call-graph dwarf` of `xengine` at 3G games:
     play-loop flamegraph SVG under the scratch directory and top 25 inclusive
     play-loop frames.

Timed steps (perf stat with cycles, perf record) serialise on
`$HOME/.cache/gx-perf-quiet.lock`, pin to the last core with `taskset`, and
check `load1 / nproc <= 0.1` (waiting up to `--quiet-wait` seconds).

  python3 -I tools/bench/gameprof.py --decks DIR [--json OUT]
"""

import argparse
import contextlib
import fcntl
import html
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import profiles as P  # noqa: E402
import run as R  # noqa: E402

XENGINE_BIN = os.path.join(R.ROOT, "target", "fast", "examples", "xengine")
GX_BENCH_BIN = os.path.join(R.ROOT, "target", "fast", "gx-bench")
QUIET_LOCK = os.path.join(os.path.expanduser("~"), ".cache", "gx-perf-quiet.lock")

PHASES = ("phase_reset", "phase_start", "phase_policy", "phase_engine")
BUCKETS = ("1", "2-4", "5+")
PERF_EVENTS = (
    "instructions:u",
    "cycles:u",
    "branches:u",
    "branch-misses:u",
    "L1-dcache-load-misses",
    "L1-icache-load-misses",
)
CRT_PREFIXES = (
    "__libc_start",
    "(below main)",
    "_start",
    "main",
    "xengine::main",
    "gx_bench::main",
    "std::rt::",
    "std::sys::backtrace::",
    "core::ops::function::",
    "0x",
)

ANNOTATE_RE = re.compile(
    r"^\s*([\d,]+)\s+(?:\([^)]*\)\s+)?(\S.*?)(?:\s+(\[[^\]]*\]))?\s*$"
)
PERF_FRAME_RE = re.compile(r"^\s*[0-9a-fA-F]+\s+(.+?)(?:\+0x[0-9a-fA-F]+)?\s+\(([^)]*)\)\s*$")


def parse_counts(spec):
    parts = [int(x.strip()) for x in spec.split(",")]
    if len(parts) != 2 or parts[0] <= 0 or parts[1] <= parts[0]:
        raise ValueError(f"bad count pair {spec!r}: expected LO,HI with 0 < LO < HI")
    return parts[0], parts[1]


def build_profile_desc(bin_path):
    """Describe the build profile and note line-tables-only debug info if present."""
    base = P.describe("fast")
    env_dbg = os.environ.get("CARGO_PROFILE_FAST_DEBUG", "").strip()
    if env_dbg:
        return f"{base}, debug={env_dbg}"
    if bin_path and os.path.exists(bin_path) and shutil.which("readelf"):
        p = subprocess.run(["readelf", "-S", bin_path], capture_output=True, text=True)
        if p.returncode == 0 and ".debug_line" in p.stdout:
            return f"{base}, debug=line-tables-only"
    return base


def _extract_sym(raw_file_sym):
    if ":" not in raw_file_sym:
        return None
    if raw_file_sym.startswith("<"):
        return raw_file_sym
    return raw_file_sym.split(":", 1)[1]


def parse_callgrind_annotate(text, inclusive=False):
    """Parse `callgrind_annotate --auto=no --threshold=100 --show-percs=no` output.

    In self mode (`inclusive=False`), DWARF inlined-file entries partition a
    function's self Ir across source files, so we sum all entries for the same
    symbol (matching `run.py::symbols`).

    In inclusive mode (`inclusive=True`), `callgrind_annotate` emits the full
    inclusive cost of a function on its primary/caller-attributed entry plus
    smaller `fi=` sub-entries for inlined source files under the same symbol.
    Summing them would double-count; taking the maximum per symbol recovers the
    true inclusive Ir without double-counting.
    """
    out = {}
    for line in text.splitlines():
        m = ANNOTATE_RE.match(line)
        if not m:
            continue
        sym = _extract_sym(m.group(2))
        if not sym:
            continue
        count = int(m.group(1).replace(",", ""))
        if inclusive:
            if sym not in out or count > out[sym]:
                out[sym] = count
        else:
            out[sym] = out.get(sym, 0) + count
    return out


def annotate_file(path, inclusive=False):
    cmd = ["callgrind_annotate", "--auto=no", "--threshold=100", "--show-percs=no"]
    if inclusive:
        cmd.append("--inclusive=yes")
    cmd.append(path)
    p = subprocess.run(cmd, capture_output=True, text=True)
    if p.returncode != 0:
        cmd_fb = ["callgrind_annotate", "--auto=no", "--threshold=100"] + (
            ["--inclusive=yes"] if inclusive else []
        ) + [path]
        p = subprocess.run(cmd_fb, capture_output=True, text=True)
    return parse_callgrind_annotate(p.stdout, inclusive=inclusive)


def read_callgrind_summary(path):
    events = summary = None
    with open(path, encoding="utf-8", errors="replace") as f:
        for line in f:
            if line.startswith("events:"):
                events = line.split()[1:]
            elif line.startswith("summary:") or line.startswith("totals:"):
                summary = [int(x) for x in line.split()[1:]]
    if not events or not summary:
        return None
    return dict(zip(events, summary))


def diff_symbols(lo_syms, hi_syms, dn):
    """Per-unit differenced symbol map `(hi - lo) / dn`, collapsed via `run.short`."""
    raw = {}
    for s in set(lo_syms) | set(hi_syms):
        delta = (hi_syms.get(s, 0) - lo_syms.get(s, 0)) / dn
        if delta > 0:
            name = R.short(s)
            raw[name] = raw.get(name, 0.0) + delta
    return raw


def is_crt_wrapper(sym):
    if "__rust_begin_short_backtrace" in sym:
        return True
    return any(sym == p or sym.startswith(p) for p in CRT_PREFIXES)


def top_table(diff_map, total, limit=25, exclude_crt=False):
    denom = total if total and total > 0 else (sum(v for v in diff_map.values() if v > 0) or 1.0)
    items = [
        (s, v) for s, v in diff_map.items()
        if v > 0 and (not exclude_crt or not is_crt_wrapper(s))
    ]
    items.sort(key=lambda kv: (-kv[1], kv[0]))
    return [
        {"symbol": s, "ir": round(v, 1), "pct": round(100.0 * v / denom, 2)}
        for s, v in items[:limit]
    ]


def find_symbol_value(diff_map, suffix):
    """Find a symbol ending with `::suffix` (exact match preferred)."""
    needle = f"::{suffix}"
    matches = [(k, v) for k, v in diff_map.items() if k.endswith(needle) or k == suffix]
    if not matches:
        return None
    matches.sort(key=lambda kv: (-kv[1], kv[0]))
    return matches[0][1]


def phase_table(lo_inc, hi_inc, lo_total, hi_total, dn):
    """Build per-game phase table from differenced inclusive Callgrind maps."""
    inc = diff_symbols(lo_inc, hi_inc, dn)
    play_ir = find_symbol_value(inc, "play")
    summary_ir = (hi_total - lo_total) / dn if hi_total is not None and lo_total is not None else None
    total_ir = play_ir if play_ir and play_ir > 0 else (summary_ir or 0.0)
    denom = total_ir if total_ir > 0 else 1.0

    phases = {}
    sum_phases = 0.0
    for name in PHASES:
        val = find_symbol_value(inc, name) or 0.0
        sum_phases += val
        phases[name] = {"ir": round(val, 1), "pct": round(100.0 * val / denom, 2)}

    other = max(0.0, total_ir - sum_phases)
    phases["other_play"] = {"ir": round(other, 1), "pct": round(100.0 * other / denom, 2)}
    return {
        "play_ir": round(total_ir, 1),
        "summary_ir": round(summary_ir, 1) if summary_ir is not None else None,
        "phases": phases,
    }


def parse_xengine_json(stdout):
    for line in reversed(stdout.splitlines()):
        line = line.strip()
        if line.startswith("{") and line.endswith("}"):
            return json.loads(line)
    raise ValueError("no JSON stats line in xengine stdout")


def diff_histogram(lo_stats, hi_stats):
    """Difference two `xengine --kinds` JSON outputs into per-game histogram stats."""
    dn = hi_stats["games"] - lo_stats["games"]
    if dn <= 0:
        raise ValueError(f"invalid game counts: lo={lo_stats['games']}, hi={hi_stats['games']}")
    lo_k = lo_stats.get("kinds") or {}
    hi_k = hi_stats.get("kinds") or {}

    all_kinds = []
    for k in list(hi_k.keys()) + list(lo_k.keys()):
        if k not in all_kinds:
            all_kinds.append(k)

    rows = []
    tot_all = 0
    tot_single = 0
    tot_idx0 = 0
    for kind in all_kinds:
        b_lo = lo_k.get(kind, {})
        b_hi = hi_k.get(kind, {})
        buckets = {}
        k_tot = 0
        k_idx0 = 0
        for b in BUCKETS:
            c0 = b_hi.get(b, {}).get("idx0", 0) - b_lo.get(b, {}).get("idx0", 0)
            c1 = b_hi.get(b, {}).get("other", 0) - b_lo.get(b, {}).get("other", 0)
            buckets[b] = {"idx0": c0, "other": c1, "total": c0 + c1}
            k_tot += c0 + c1
            k_idx0 += c0
        if k_tot == 0:
            continue
        tot_all += k_tot
        tot_single += buckets["1"]["total"]
        tot_idx0 += k_idx0
        rows.append({
            "kind": kind,
            "total": k_tot,
            "per_game": round(k_tot / dn, 2),
            "buckets": buckets,
            "idx0": k_idx0,
            "other": k_tot - k_idx0,
        })

    dec_diff = hi_stats["decisions"] - lo_stats["decisions"]
    turns_diff = hi_stats["turns"] - lo_stats["turns"]
    denom = tot_all or dec_diff or 1
    return {
        "games": dn,
        "turns_per_game": round(turns_diff / dn, 2),
        "decisions_per_game": round(dec_diff / dn, 2),
        "histogram_decisions": tot_all,
        "single_opt_total": tot_single,
        "single_opt_per_game": round(tot_single / dn, 2),
        "single_opt_share_pct": round(100.0 * tot_single / denom, 2),
        "idx0_total": tot_idx0,
        "idx0_per_game": round(tot_idx0 / dn, 2),
        "idx0_share_pct": round(100.0 * tot_idx0 / denom, 2),
        "rows": rows,
    }


def single_option_estimate(phases_doc, hist):
    """Estimate Ir cost and share of single-option decisions.

    Exact inputs:
      - `single_opt_share = single_opt / decisions` from `--kinds` over the same
        game range.
      - `phase_policy` and `phase_engine` inclusive Ir/game from Callgrind.
    Estimates:
      - `policy_only`: `single_opt_share * phase_policy` (what a collapse inside
        the engine saves in the driver policy; assumes equal policy cost per
        decision, which holds closely when `choose` runs the same stack buffer
        init and header checks).
      - `policy_plus_engine`: `single_opt_share * (phase_policy + phase_engine)`
        (upper bound on total Ir spent on single-option decisions; overestimates
        because 1-option priority passes are cheaper in `phase_engine` than
        casts, combat declarations, and resolutions).
    """
    play_ir = phases_doc["play_ir"] or 1.0
    p_ir = phases_doc["phases"]["phase_policy"]["ir"]
    e_ir = phases_doc["phases"]["phase_engine"]["ir"]
    decs = hist["decisions_per_game"] or 1.0
    share = hist["single_opt_share_pct"] / 100.0

    pol_per_dec = p_ir / decs
    eng_per_dec = e_ir / decs
    est_policy = share * p_ir
    est_both = share * (p_ir + e_ir)
    return {
        "single_opt_share_pct": hist["single_opt_share_pct"],
        "policy_ir_per_decision": round(pol_per_dec, 1),
        "engine_ir_per_decision": round(eng_per_dec, 1),
        "est_single_policy_ir": round(est_policy, 1),
        "est_single_policy_pct_of_play": round(100.0 * est_policy / play_ir, 2),
        "est_single_total_ir": round(est_both, 1),
        "est_single_total_pct_of_play": round(100.0 * est_both / play_ir, 2),
        "derivation": (
            "Exact: single_opt_share from --kinds and per-game phase_policy / phase_engine Ir "
            "from Callgrind. Estimates: policy_only = single_opt_share * phase_policy (driver "
            "round-trip saving if collapsed in-engine); policy_plus_engine = single_opt_share * "
            "(phase_policy + phase_engine) (upper bound, since 1-option priority passes are "
            "cheaper in phase_engine than casts/resolutions)."
        ),
    }


def parse_perf_stat(stderr):
    """Parse `perf stat -x,` stderr into `{event: int | None}`."""
    out = {}
    for line in stderr.splitlines():
        parts = [p.strip() for p in line.split(",")]
        if len(parts) < 3 or not parts[2]:
            continue
        raw_val, _, ev = parts[0], parts[1], parts[2]
        # A hybrid CPU names an event per core type (`cpu_core/instructions:u/`,
        # `cpu_atom/instructions:u/`): fold them to one name and sum the counts.
        m = re.fullmatch(r"cpu_(?:core|atom)/(.+?)/?", ev)
        if m:
            ev = m.group(1)
        if raw_val.startswith("<") or raw_val == "":
            out.setdefault(ev, None)
        else:
            try:
                out[ev] = (out.get(ev) or 0) + int(float(raw_val))
            except ValueError:
                out.setdefault(ev, None)
    return out


def diff_perf_stat(lo_ev, hi_ev, dn, decisions_per_game=None):
    """Difference two `perf stat` dicts per game and derive IPC / miss rates."""
    per_game = {}
    missing = []
    for ev in PERF_EVENTS:
        a = lo_ev.get(ev)
        b = hi_ev.get(ev)
        if a is None or b is None:
            per_game[ev] = None
            missing.append(ev)
        else:
            per_game[ev] = round((b - a) / dn, 2)

    inst = per_game.get("instructions:u")
    cyc = per_game.get("cycles:u")
    br = per_game.get("branches:u")
    brm = per_game.get("branch-misses:u")
    l1d = per_game.get("L1-dcache-load-misses")
    l1i = per_game.get("L1-icache-load-misses")

    derived = {
        "ipc": round(inst / cyc, 3) if inst and cyc and cyc > 0 else None,
        "branch_miss_pct": round(100.0 * brm / br, 3) if brm is not None and br and br > 0 else None,
        "l1d_mpki": round(1000.0 * l1d / inst, 3) if l1d is not None and inst and inst > 0 else None,
        "l1i_mpki": round(1000.0 * l1i / inst, 3) if l1i is not None and inst and inst > 0 else None,
    }
    if decisions_per_game and decisions_per_game > 0:
        derived["instructions_per_decision"] = round(inst / decisions_per_game, 1) if inst else None
        derived["cycles_per_decision"] = round(cyc / decisions_per_game, 1) if cyc else None
    return {"per_game": per_game, "derived": derived, "missing": missing}


def _clean_perf_frame(sym):
    sym = sym.strip()
    if sym == "[unknown]":
        return sym
    return R.short(sym)


PLAY_FRAME_MARKERS = (
    "Table>::play",
    "Table::play",
    "::phase_reset",
    "::phase_start",
    "::phase_policy",
    "::phase_engine",
    "gx_core::",
    "gx_state::",
    "gx_view::",
    "gx_prog::",
)
PLAY_ROOT_MARKERS = ("Table>::play", "Table::play")
SAMPLE_TS_RE = re.compile(r"\b(\d+\.\d+):")


LEAF_LINE_RE = re.compile(r"^\s*(\d+\.\d+):\s+(.+?)(?:\+0x[0-9a-fA-F]+)?\s+\(([^)]*)\)\s*$")


def parse_perf_leaves(text):
    """Parse `perf script --demangle -G -F time,sym,dso` into `[(ts, frame)]`."""
    out = []
    for line in text.splitlines():
        m = LEAF_LINE_RE.match(line)
        if not m:
            continue
        out.append((float(m.group(1)), _clean_perf_frame(m.group(2))))
    return out


def parse_perf_script(text, root_markers=PLAY_FRAME_MARKERS, leaf_text=None):
    """Parse `perf script --demangle` into play-loop inclusive frames and folded stacks.

    Under fat LTO without frame pointers, DWARF unwinding can fail on a sample
    and emit zero callchain frames in `perf script`. Passing `leaf_text` from
    `perf script --demangle -G -F time,sym,dso` supplies the leaf symbol for
    those samples so no play-loop sample is lost. When sample timestamps are
    present, we select every sample in the contiguous play window
    `[first_play_ts, last_play_ts]` bounded by frames matching `root_markers`
    and trim any frames strictly above `Table::play` when present.
    """
    samples = []
    cur = []
    cur_ts = None
    in_sample = False
    for line in text.splitlines():
        if not line.strip():
            if in_sample:
                samples.append((cur_ts, cur))
                cur = []
                cur_ts = None
                in_sample = False
            continue
        if not line[0].isspace():
            if in_sample:
                samples.append((cur_ts, cur))
                cur = []
            m_ts = SAMPLE_TS_RE.search(line)
            cur_ts = float(m_ts.group(1)) if m_ts else None
            in_sample = True
            continue
        m = PERF_FRAME_RE.match(line)
        if m:
            cur.append(_clean_perf_frame(m.group(1)))
    if in_sample:
        samples.append((cur_ts, cur))

    unwound_samples = sum(1 for _, st in samples if st)
    if leaf_text:
        leaves = parse_perf_leaves(leaf_text)
        if len(leaves) == len(samples):
            merged = []
            for (ts, st), (lts, lsym) in zip(samples, leaves):
                merged.append((ts if ts is not None else lts, st if st else [lsym]))
            samples = merged
        elif not samples and leaves:
            samples = [(ts, [sym]) for ts, sym in leaves]

    matched_idx = [
        i for i, (_, stack) in enumerate(samples)
        if any(any(marker in frame for marker in root_markers) for frame in stack)
    ]
    if not matched_idx:
        selected = []
    else:
        t0 = samples[matched_idx[0]][0]
        t1 = samples[matched_idx[-1]][0]
        if t0 is not None and t1 is not None and t1 >= t0:
            selected = [st for ts, st in samples if ts is not None and t0 <= ts <= t1 and st]
        else:
            selected = [samples[i][1] for i in matched_idx if samples[i][1]]

    play_samples = len(selected)
    play_unwound = 0
    inc_counts = {}
    folded = {}
    for stack in selected:
        # stack is leaf -> root; trim above Table::play when unwound that far.
        cut = len(stack)
        for idx, frame in enumerate(stack):
            if any(m in frame for m in PLAY_ROOT_MARKERS):
                cut = idx + 1
        sub = [f for f in stack[:cut] if f != "[unknown]" and not is_crt_wrapper(f)]
        if not sub:
            continue
        if len(sub) > 1:
            play_unwound += 1
        for frame in set(sub):
            inc_counts[frame] = inc_counts.get(frame, 0) + 1
        key = ";".join(reversed(sub))
        folded[key] = folded.get(key, 0) + 1

    denom = play_samples or 1
    top = sorted(inc_counts.items(), key=lambda kv: (-kv[1], kv[0]))[:25]
    top_rows = [
        {"frame": f, "samples": n, "pct": round(100.0 * n / denom, 2)}
        for f, n in top
    ]
    return {
        "total_samples": len(samples),
        "unwound_samples": unwound_samples,
        "play_samples": play_samples,
        "play_unwound": play_unwound,
        "top_inclusive": top_rows,
        "folded": folded,
    }


def write_flamegraph_svg(folded, out_svg, title="xengine play loop"):
    """Write a self-contained SVG flamegraph from folded stacks (`root;...;leaf: count`)."""
    total = sum(folded.values())
    if total <= 0:
        return False

    # Build merged spans per depth level from sorted folded stacks.
    # Each span: [depth, start_x, width, label]
    spans = []
    open_frames = {}  # depth -> [start, width, label]
    cursor = 0

    def close_from(min_depth):
        for d in sorted(list(open_frames), reverse=True):
            if d >= min_depth:
                st, w, lbl = open_frames.pop(d)
                spans.append((d, st, w, lbl))

    for stack_key in sorted(folded):
        count = folded[stack_key]
        parts = stack_key.split(";")
        common = 0
        while common < len(parts) and common in open_frames and open_frames[common][2] == parts[common]:
            open_frames[common][1] += count
            common += 1
        close_from(common)
        for d in range(common, len(parts)):
            open_frames[d] = [cursor, count, parts[d]]
        cursor += count
    close_from(0)

    max_depth = max((s[0] for s in spans), default=0)
    width_px = 1200
    row_h = 16
    top_pad = 36
    bot_pad = 16
    height_px = top_pad + (max_depth + 1) * row_h + bot_pad
    min_w = 0.5

    lines = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{width_px}" height="{height_px}" '
        f'viewBox="0 0 {width_px} {height_px}">',
        '<style>text{font-family:monospace;font-size:11px;fill:#111}'
        '.t{font-size:14px;font-weight:bold}</style>',
        f'<rect width="{width_px}" height="{height_px}" fill="#f8f8f5"/>',
        f'<text x="12" y="22" class="t">{html.escape(title)} ({total} samples)</text>',
    ]
    palette = ("#f4a261", "#e9c46a", "#e76f51", "#f6bd60", "#f28482", "#e07a5f")
    for depth, start, w, lbl in spans:
        x = (start / total) * width_px
        rw = (w / total) * width_px
        if rw < min_w:
            continue
        y = height_px - bot_pad - (depth + 1) * row_h
        col = palette[sum(ord(c) for c in lbl) % len(palette)]
        pct = 100.0 * w / total
        tip = f"{lbl} ({w} samples, {pct:.2f}%)"
        lines.append(
            f'<g><title>{html.escape(tip)}</title>'
            f'<rect x="{x:.1f}" y="{y}" width="{rw:.1f}" height="{row_h - 1}" '
            f'fill="{col}" stroke="#fff" stroke-width="0.4"/>'
        )
        max_chars = int((rw - 4) / 6.6)
        if max_chars >= 4:
            shown = lbl if len(lbl) <= max_chars else lbl[: max_chars - 1] + "~"
            lines.append(f'<text x="{x + 2:.1f}" y="{y + row_h - 4}">{html.escape(shown)}</text>')
        lines.append("</g>")
    lines.append("</svg>\n")
    os.makedirs(os.path.dirname(os.path.abspath(out_svg)), exist_ok=True)
    with open(out_svg, "w", encoding="utf-8") as f:
        f.write("\n".join(lines))
    return True


def read_load1():
    with open("/proc/loadavg", encoding="utf-8") as f:
        return float(f.read().split()[0])


@contextlib.contextmanager
def quiet_slot(lock_path=QUIET_LOCK, max_wait=600, max_ratio=0.1, poll=5):
    """Hold `flock` and wait until `load1 / nproc <= max_ratio` (up to `max_wait` s)."""
    os.makedirs(os.path.dirname(lock_path), exist_ok=True)
    nproc = os.cpu_count() or 1
    with open(lock_path, "a", encoding="utf-8") as fh:
        fcntl.flock(fh.fileno(), fcntl.LOCK_EX)
        deadline = time.monotonic() + max_wait
        while True:
            load1 = read_load1()
            ratio = load1 / nproc
            if ratio <= max_ratio:
                yield {"nproc": nproc, "core": nproc - 1, "load1": load1, "ratio": round(ratio, 4)}
                return
            if time.monotonic() >= deadline:
                raise RuntimeError(
                    f"machine not quiet after {max_wait}s: load1={load1:.2f} / {nproc} = {ratio:.3f} > {max_ratio}"
                )
            time.sleep(min(poll, max(0.1, deadline - time.monotonic())))


def _run_xengine_callgrind(bin_path, decks, games, out_file, toggle, timeout_s):
    cmd = ["valgrind", "--tool=callgrind", "--vgdb=no"]
    if toggle:
        cmd += ["--collect-atstart=no", "--toggle-collect=*Table*play*"]
    cmd += [
        f"--callgrind-out-file={out_file}",
        bin_path, "--seats", "2", "--decks", decks, "--games", str(games),
    ]
    p = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout_s)
    if p.returncode != 0:
        raise RuntimeError(f"callgrind xengine --games {games} failed: {p.stderr.splitlines()[-3:]}")
    return parse_xengine_json(p.stdout)


def run_xengine_callgrind_section(bin_path, decks, lo, hi, timeout_s):
    if not shutil.which("valgrind") or not shutil.which("callgrind_annotate"):
        return {"skipped": "valgrind or callgrind_annotate not found"}

    # Exact --kinds histogram natively (does not affect Callgrind runs).
    hist_runs = {}
    for n in (lo, hi):
        p = subprocess.run(
            [bin_path, "--seats", "2", "--decks", decks, "--games", str(n), "--kinds"],
            capture_output=True, text=True, timeout=timeout_s,
        )
        if p.returncode != 0:
            raise RuntimeError(f"xengine --kinds --games {n} failed: {p.stderr.strip()}")
        hist_runs[n] = parse_xengine_json(p.stdout)
    hist = diff_histogram(hist_runs[lo], hist_runs[hi])

    with tempfile.TemporaryDirectory(prefix="gp_xe_", dir=R.scratch()) as tmp:
        toggle = True
        lo_out = os.path.join(tmp, f"xe_{lo}.out")
        hi_out = os.path.join(tmp, f"xe_{hi}.out")
        _run_xengine_callgrind(bin_path, decks, lo, lo_out, toggle=True, timeout_s=timeout_s)
        lo_sum = read_callgrind_summary(lo_out)
        if not lo_sum or lo_sum.get("Ir", 0) == 0:
            toggle = False
            _run_xengine_callgrind(bin_path, decks, lo, lo_out, toggle=False, timeout_s=timeout_s)
            lo_sum = read_callgrind_summary(lo_out)
        _run_xengine_callgrind(bin_path, decks, hi, hi_out, toggle=toggle, timeout_s=timeout_s)
        hi_sum = read_callgrind_summary(hi_out)

        lo_self = annotate_file(lo_out, inclusive=False)
        hi_self = annotate_file(hi_out, inclusive=False)
        lo_inc = annotate_file(lo_out, inclusive=True)
        hi_inc = annotate_file(hi_out, inclusive=True)

    dn = hi - lo
    lo_ir = lo_sum.get("Ir") if lo_sum else None
    hi_ir = hi_sum.get("Ir") if hi_sum else None
    phases = phase_table(lo_inc, hi_inc, lo_ir, hi_ir, dn)
    self_diff = diff_symbols(lo_self, hi_self, dn)
    inc_diff = diff_symbols(lo_inc, hi_inc, dn)
    play_ir = phases["play_ir"]

    return {
        "counts": [lo, hi],
        "toggle_collect": toggle,
        "phases": phases,
        "top_self": top_table(self_diff, play_ir, limit=25, exclude_crt=False),
        "top_inclusive": top_table(inc_diff, play_ir, limit=25, exclude_crt=True),
        "histogram": hist,
        "single_option": single_option_estimate(phases, hist),
    }


def run_cmdr_callgrind_section(bin_path, lo, hi, timeout_s):
    if not shutil.which("valgrind") or not shutil.which("callgrind_annotate"):
        return {"skipped": "valgrind or callgrind_annotate not found"}
    if not os.path.exists(bin_path):
        return {"skipped": f"gx-bench binary not found at {bin_path}"}

    with tempfile.TemporaryDirectory(prefix="gp_cmdr_", dir=R.scratch()) as tmp:
        outs = {}
        sums = {}
        for n in (lo, hi):
            out = os.path.join(tmp, f"cmdr_{n}.out")
            link = os.path.join(tmp, "gx-bench")
            if not os.path.exists(link):
                os.symlink(os.path.abspath(bin_path), link)
            cmd = [
                "valgrind", "--tool=callgrind", "--vgdb=no",
                f"--callgrind-out-file={out}",
                "./gx-bench", "real_cmdr_game", str(n), "4",
            ]
            # Preserve GX_ORACLE_DIR / HOME so card data resolves.
            env = dict(R.MEASURE_ENV)
            for k in ("HOME", "GX_ORACLE_DIR"):
                if k in os.environ:
                    env[k] = os.environ[k]
            p = subprocess.run(cmd, capture_output=True, text=True, cwd=tmp, env=env, timeout=timeout_s)
            if p.returncode != 0:
                raise RuntimeError(f"callgrind real_cmdr_game {n} 4 failed: {p.stderr.splitlines()[-3:]}")
            if "SKIP:" in p.stderr or "work=0" in p.stdout:
                raise RuntimeError(f"real_cmdr_game skipped (card data missing): {p.stderr.strip()}")
            outs[n] = out
            sums[n] = read_callgrind_summary(out)

        lo_self = annotate_file(outs[lo], inclusive=False)
        hi_self = annotate_file(outs[hi], inclusive=False)
        lo_inc = annotate_file(outs[lo], inclusive=True)
        hi_inc = annotate_file(outs[hi], inclusive=True)

    dn = hi - lo
    lo_ir = sums[lo].get("Ir", 0) if sums[lo] else 0
    hi_ir = sums[hi].get("Ir", 0) if sums[hi] else 0
    ir_per_dec = (hi_ir - lo_ir) / dn
    self_diff = diff_symbols(lo_self, hi_self, dn)
    inc_diff = diff_symbols(lo_inc, hi_inc, dn)
    return {
        "counts": [lo, hi],
        "ir_per_decision": round(ir_per_dec, 1),
        "top_self": top_table(self_diff, ir_per_dec, limit=25, exclude_crt=False),
        "top_inclusive": top_table(inc_diff, ir_per_dec, limit=25, exclude_crt=True),
    }


def _taskset_prefix(core):
    return ["taskset", "-c", str(core)] if shutil.which("taskset") else []


def _run_perf_stat_in_slot(bin_path, decks, g_small, decisions_per_game, slot, timeout_s):
    g_large = 3 * g_small
    ev_arg = ",".join(PERF_EVENTS)
    pin = _taskset_prefix(slot["core"])
    raw = {}
    for n in (g_small, g_large):
        cmd = [
            "perf", "stat", "-x,", "-e", ev_arg, "--",
            *pin, bin_path, "--seats", "2", "--decks", decks, "--games", str(n),
        ]
        p = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout_s)
        if p.returncode != 0:
            raise RuntimeError(f"perf stat --games {n} failed: {p.stderr.strip()}")
        raw[n] = parse_perf_stat(p.stderr)
    diff = diff_perf_stat(raw[g_small], raw[g_large], g_large - g_small, decisions_per_game)
    diff["counts"] = [g_small, g_large]
    diff["quiet"] = slot
    return diff


def _run_perf_record_in_slot(bin_path, decks, g_large, slot, timeout_s):
    commit_short = R.commit()[:10]
    svg_path = os.path.join(R.scratch(), f"gameprof-play-{commit_short}.svg")
    pin = _taskset_prefix(slot["core"])
    with tempfile.TemporaryDirectory(prefix="gp_rec_", dir=R.scratch()) as tmp:
        perf_data = os.path.join(tmp, "perf.data")
        cmd = [
            "perf", "record", "-e", "cycles:u", "-F", "4999", "--call-graph", "dwarf",
            "-o", perf_data, "--",
            *pin, bin_path, "--seats", "2", "--decks", decks, "--games", str(g_large),
        ]
        p = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout_s)
        if p.returncode != 0:
            raise RuntimeError(f"perf record failed: {p.stderr.strip()}")
        sc = subprocess.run(
            ["perf", "script", "--demangle", "-i", perf_data],
            capture_output=True, text=True, timeout=timeout_s,
        )
        if sc.returncode != 0:
            raise RuntimeError(f"perf script failed: {sc.stderr.strip()}")
        lf = subprocess.run(
            ["perf", "script", "--demangle", "-G", "-F", "time,sym,dso", "-i", perf_data],
            capture_output=True, text=True, timeout=timeout_s,
        )
        leaf_text = lf.stdout if lf.returncode == 0 else None

    parsed = parse_perf_script(sc.stdout, leaf_text=leaf_text)
    wrote_svg = write_flamegraph_svg(
        parsed["folded"], svg_path, title=f"xengine play loop ({g_large} games, {commit_short})"
    )
    return {
        "games": g_large,
        "freq_hz": 4999,
        "quiet": slot,
        "total_samples": parsed["total_samples"],
        "play_samples": parsed["play_samples"],
        "play_unwound": parsed["play_unwound"],
        "flamegraph_svg": svg_path if wrote_svg else None,
        "top_inclusive": parsed["top_inclusive"],
    }


def run_perf_stat_section(bin_path, decks, g_small, decisions_per_game, quiet_wait, timeout_s):
    if not shutil.which("perf"):
        return {"skipped": "perf not found"}
    try:
        with quiet_slot(max_wait=quiet_wait) as slot:
            return _run_perf_stat_in_slot(bin_path, decks, g_small, decisions_per_game, slot, timeout_s)
    except RuntimeError as e:
        return {"skipped": str(e)}


def run_perf_record_section(bin_path, decks, g_large, quiet_wait, timeout_s):
    if not shutil.which("perf"):
        return {"skipped": "perf not found"}
    try:
        with quiet_slot(max_wait=quiet_wait) as slot:
            return _run_perf_record_in_slot(bin_path, decks, g_large, slot, timeout_s)
    except RuntimeError as e:
        return {"skipped": str(e)}


def _run_perf_instructions_only(bin_path, decks, g_small, decisions_per_game, timeout_s):
    """Run deterministic `instructions:u` without quiet lock when timed steps skip."""
    g_large = 3 * g_small
    raw = {}
    for n in (g_small, g_large):
        cmd = [
            "perf", "stat", "-x,", "-e", "instructions:u", "--",
            bin_path, "--seats", "2", "--decks", decks, "--games", str(n),
        ]
        p = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout_s)
        if p.returncode != 0:
            raise RuntimeError(f"perf stat instructions:u --games {n} failed: {p.stderr.strip()}")
        raw[n] = parse_perf_stat(p.stderr)
    diff = diff_perf_stat(raw[g_small], raw[g_large], g_large - g_small, decisions_per_game)
    diff["counts"] = [g_small, g_large]
    return diff


def run_perf_sections(bin_path, decks, g_small, decisions_per_game, quiet_wait, timeout_s):
    """Run timed perf sections under one quiet lock; fall back to unlocked `instructions:u` if busy."""
    if not shutil.which("perf"):
        skip = {"skipped": "perf not found"}
        return skip, dict(skip)
    try:
        with quiet_slot(max_wait=quiet_wait) as slot:
            ps = _run_perf_stat_in_slot(bin_path, decks, g_small, decisions_per_game, slot, timeout_s)
            pr = _run_perf_record_in_slot(bin_path, decks, 3 * g_small, slot, timeout_s)
            return ps, pr
    except RuntimeError as e:
        reason = str(e)
        pr_skip = {"skipped": reason}
        try:
            ps = _run_perf_instructions_only(bin_path, decks, g_small, decisions_per_game, timeout_s)
            ps["timed_skipped"] = reason
            return ps, pr_skip
        except RuntimeError:
            return {"skipped": reason}, pr_skip


def _md_table(headers, rows, right_cols=()):
    align = ["---:" if i in right_cols else "---" for i in range(len(headers))]
    lines = [
        "| " + " | ".join(headers) + " |",
        "| " + " | ".join(align) + " |",
    ]
    for r in rows:
        lines.append("| " + " | ".join(str(c) for c in r) + " |")
    return "\n".join(lines)


def render_markdown(doc):
    out = [
        f"# Whole-game profile (measured at `{doc['commit'][:10]}`, not committed)",
        "",
        f"- Build: {doc['build_profile']}",
        f"- `xengine` SHA-256: `{doc.get('xengine_sha256') or 'n/a'}`",
        f"- `gx-bench` SHA-256: `{doc.get('gx_bench_sha256') or 'n/a'}`",
        "",
    ]

    xe = doc.get("xengine_callgrind") or {}
    out.append("## Two-seat real-card game (`xengine`, Callgrind Ir per game)")
    if xe.get("skipped"):
        out.append(f"\nSkipped: {xe['skipped']}\n")
    else:
        lo, hi = xe["counts"]
        ph = xe["phases"]
        out.append(
            f"\nCounts: `{lo}` and `{hi}` games (differenced over `{hi - lo}` games; "
            f"`toggle_collect={xe['toggle_collect']}`). Total play Ir/game: **{ph['play_ir']:,.1f}**.\n"
        )
        phase_rows = []
        for k in (*PHASES, "other_play"):
            v = ph["phases"][k]
            phase_rows.append((f"`{k}`", f"{v['ir']:,.1f}", f"{v['pct']:.2f}%"))
        phase_rows.append(("**total (`play`)**", f"**{ph['play_ir']:,.1f}**", "100.00%"))
        out.append(_md_table(["Phase", "Ir / game", "Share"], phase_rows, right_cols=(1, 2)))
        out.append("")

        out.append("### Decision histogram (`--kinds`, differenced over the same game range)")
        h = xe["histogram"]
        out.append(
            f"\n{h['turns_per_game']} turns/game, {h['decisions_per_game']} decisions/game; "
            f"single-option decisions: **{h['single_opt_per_game']}/game ({h['single_opt_share_pct']:.2f}%)**; "
            f"index-0 answers: **{h['idx0_per_game']}/game ({h['idx0_share_pct']:.2f}%)**.\n"
        )
        h_rows = []
        for r in h["rows"]:
            b = r["buckets"]
            h_rows.append((
                f"`{r['kind']}`",
                f"{r['per_game']:.2f}",
                f"{b['1']['total']} ({b['1']['idx0']}/{b['1']['other']})",
                f"{b['2-4']['total']} ({b['2-4']['idx0']}/{b['2-4']['other']})",
                f"{b['5+']['total']} ({b['5+']['idx0']}/{b['5+']['other']})",
                f"{100.0 * r['idx0'] / r['total']:.1f}%",
            ))
        out.append(_md_table(
            ["Kind / Topic", "Per game", "1 opt (idx0/other)", "2-4 opt (idx0/other)", "5+ opt (idx0/other)", "idx0 %"],
            h_rows, right_cols=(1, 2, 3, 4, 5),
        ))
        out.append("")

        so = xe["single_option"]
        out.append("### Single-option decision Ir share (estimate)")
        out.append(f"\n- Policy Ir / decision: {so['policy_ir_per_decision']:,.1f}; engine Ir / decision: {so['engine_ir_per_decision']:,.1f}")
        out.append(
            f"- Policy-only share of single-option decisions (est.): **{so['est_single_policy_ir']:,.1f} Ir/game** "
            f"(**{so['est_single_policy_pct_of_play']:.2f}%** of play)"
        )
        out.append(
            f"- Policy + engine share of single-option decisions (upper-bound est.): **{so['est_single_total_ir']:,.1f} Ir/game** "
            f"(**{so['est_single_total_pct_of_play']:.2f}%** of play)"
        )
        out.append(f"- Derivation: {so['derivation']}\n")

        out.append("### Top 25 symbols — self Ir/game (`xengine`)")
        out.append(_md_table(
            ["#", "Symbol", "Self Ir / game", "Share"],
            [(i + 1, f"`{r['symbol']}`", f"{r['ir']:,.1f}", f"{r['pct']:.2f}%") for i, r in enumerate(xe["top_self"])],
            right_cols=(0, 2, 3),
        ))
        out.append("")

        out.append("### Top 25 symbols — inclusive Ir/game (`xengine`)")
        out.append(_md_table(
            ["#", "Symbol", "Inclusive Ir / game", "Share"],
            [(i + 1, f"`{r['symbol']}`", f"{r['ir']:,.1f}", f"{r['pct']:.2f}%") for i, r in enumerate(xe["top_inclusive"])],
            right_cols=(0, 2, 3),
        ))
        out.append("")

    cm = doc.get("real_cmdr_game") or {}
    out.append("## Four-seat Commander (`real_cmdr_game@4`, Callgrind Ir per decision)")
    if cm.get("skipped"):
        out.append(f"\nSkipped: {cm['skipped']}\n")
    else:
        lo, hi = cm["counts"]
        out.append(f"\nCounts: `{lo}` and `{hi}` decisions. Total: **{cm['ir_per_decision']:,.1f} Ir/decision**.\n")
        out.append("### Top 25 symbols — self Ir/decision (`real_cmdr_game@4`)")
        out.append(_md_table(
            ["#", "Symbol", "Self Ir / dec", "Share"],
            [(i + 1, f"`{r['symbol']}`", f"{r['ir']:,.1f}", f"{r['pct']:.2f}%") for i, r in enumerate(cm["top_self"])],
            right_cols=(0, 2, 3),
        ))
        out.append("")
        out.append("### Top 25 symbols — inclusive Ir/decision (`real_cmdr_game@4`)")
        out.append(_md_table(
            ["#", "Symbol", "Inclusive Ir / dec", "Share"],
            [(i + 1, f"`{r['symbol']}`", f"{r['ir']:,.1f}", f"{r['pct']:.2f}%") for i, r in enumerate(cm["top_inclusive"])],
            right_cols=(0, 2, 3),
        ))
        out.append("")

    ps = doc.get("perf_stat") or {}
    out.append("## Hardware counters (`perf stat`, differenced per game)")
    if ps.get("skipped"):
        out.append(f"\nSkipped: {ps['skipped']}\n")
    else:
        g1, g3 = ps["counts"]
        if ps.get("quiet"):
            qnote = f"core {ps['quiet']['core']}, load1={ps['quiet']['load1']:.2f}"
        else:
            qnote = f"timed counters skipped ({ps.get('timed_skipped', 'busy')}); `instructions:u` needs no lock"
        out.append(f"\nCounts: `{g1}` and `{g3}` games (differenced over `{g3 - g1}` games; {qnote}).\n")
        p_rows = []
        for ev in PERF_EVENTS:
            v = ps["per_game"].get(ev)
            p_rows.append((f"`{ev}`", "missing" if v is None else f"{v:,.1f}"))
        d = ps["derived"]
        if d.get("ipc") is not None:
            p_rows.append(("IPC (`instructions / cycles`)", f"{d['ipc']:.3f}"))
        if d.get("branch_miss_pct") is not None:
            p_rows.append(("Branch miss rate", f"{d['branch_miss_pct']:.3f}%"))
        if d.get("l1d_mpki") is not None:
            p_rows.append(("L1D load misses / 1k inst", f"{d['l1d_mpki']:.3f}"))
        if d.get("l1i_mpki") is not None:
            p_rows.append(("L1I load misses / 1k inst", f"{d['l1i_mpki']:.3f}"))
        if d.get("instructions_per_decision") is not None:
            p_rows.append(("Instructions / decision", f"{d['instructions_per_decision']:,.1f}"))
        if d.get("cycles_per_decision") is not None:
            p_rows.append(("Cycles / decision", f"{d['cycles_per_decision']:,.1f}"))
        out.append(_md_table(["Counter / Metric", "Per game"], p_rows, right_cols=(1,)))
        out.append("")

    pr = doc.get("perf_record") or {}
    out.append("## Sampling profile (`perf record -F 4999 --call-graph dwarf`, play loop)")
    if pr.get("skipped"):
        out.append(f"\nSkipped: {pr['skipped']}\n")
    else:
        out.append(
            f"\nGames: `{pr['games']}`; play-loop samples: **{pr['play_samples']}** "
            f"(of {pr['total_samples']} total including start-up). "
            f"Flamegraph SVG: `{pr.get('flamegraph_svg')}`.\n"
        )
        out.append(_md_table(
            ["#", "Frame (inclusive)", "Samples", "Share of play"],
            [(i + 1, f"`{r['frame']}`", r["samples"], f"{r['pct']:.2f}%") for i, r in enumerate(pr["top_inclusive"])],
            right_cols=(0, 2, 3),
        ))
        out.append("")

    return "\n".join(out)


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--decks", required=True, help="directory containing two *.txt deck lists")
    ap.add_argument("--xengine", default=XENGINE_BIN, help="path to xengine binary")
    ap.add_argument("--gx-bench", default=GX_BENCH_BIN, help="path to gx-bench binary")
    ap.add_argument("--cg-counts", default="20,60", help="LO,HI game counts for xengine Callgrind")
    ap.add_argument("--cmdr-counts", default="100,500", help="LO,HI decision counts for real_cmdr_game@4")
    ap.add_argument("--cmdr-timeout", type=int, default=1200, help="per-run timeout in seconds for real_cmdr_game (default 1200)")
    ap.add_argument("--perf-games", type=int, default=1000, help="G for perf stat (G and 3G) and perf record (3G)")
    ap.add_argument("--quiet-wait", type=int, default=600, help="seconds to wait for load1/nproc <= 0.1")
    ap.add_argument("--timeout", type=int, default=int(R.timeout()), help="per-run timeout for xengine runs")
    ap.add_argument("--json", dest="json_out", help="write full JSON report to this path")
    ap.add_argument("--skip-cmdr", action="store_true", help="skip real_cmdr_game@4 Callgrind")
    ap.add_argument("--skip-perf", action="store_true", help="skip perf stat and perf record")
    ap.add_argument("--skip-callgrind", action="store_true", help="skip xengine Callgrind")
    args = ap.parse_args(argv)

    cg_lo, cg_hi = parse_counts(args.cg_counts)
    cm_lo, cm_hi = parse_counts(args.cmdr_counts)

    doc = {
        "schema": 1,
        "commit": R.commit(),
        "build_profile": build_profile_desc(args.xengine),
        "xengine_sha256": R.sha256(args.xengine) if os.path.exists(args.xengine) else None,
        "gx_bench_sha256": R.sha256(args.gx_bench) if os.path.exists(args.gx_bench) else None,
        "env": R.environment("callgrind" if shutil.which("valgrind") else "perf"),
    }

    if args.skip_callgrind:
        doc["xengine_callgrind"] = {"skipped": "--skip-callgrind"}
        decs_per_game = None
    else:
        doc["xengine_callgrind"] = run_xengine_callgrind_section(
            args.xengine, args.decks, cg_lo, cg_hi, args.timeout
        )
        decs_per_game = (doc["xengine_callgrind"].get("histogram") or {}).get("decisions_per_game")

    if args.skip_cmdr:
        doc["real_cmdr_game"] = {"skipped": "--skip-cmdr"}
    else:
        doc["real_cmdr_game"] = run_cmdr_callgrind_section(
            args.gx_bench, cm_lo, cm_hi, args.cmdr_timeout
        )

    if args.skip_perf:
        doc["perf_stat"] = {"skipped": "--skip-perf"}
        doc["perf_record"] = {"skipped": "--skip-perf"}
    else:
        doc["perf_stat"], doc["perf_record"] = run_perf_sections(
            args.xengine, args.decks, args.perf_games, decs_per_game, args.quiet_wait, args.timeout
        )

    if args.json_out:
        out_dir = os.path.dirname(os.path.abspath(args.json_out))
        if out_dir:
            os.makedirs(out_dir, exist_ok=True)
        with open(args.json_out, "w", encoding="utf-8") as f:
            json.dump(doc, f, indent=2)
            f.write("\n")

    print(render_markdown(doc))
    return 0


if __name__ == "__main__":
    sys.exit(main())
