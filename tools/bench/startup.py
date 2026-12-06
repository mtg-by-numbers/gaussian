#!/usr/bin/env python3
"""Measure gaussian xengine start-up (`--games 0`), split it into its parts, and
reconcile runner sweep results against the start-up floor.

Report-only (PF0-A, pass 0): never fails on a measured number. Standard library
only; runnable under `python3 -I`.

  python3 -I tools/bench/startup.py --decks DIR [--results FILE ...] [--json OUT]

Measurements:
  1. Builds `gx-bench` release binaries (`xengine` and `gx-bench`), plus a
     separate `CARGO_PROFILE_RELEASE_DEBUG=line-tables-only` `xengine` binary
     used only for the profile steps. Every table and JSON section names the
     exact build and binary SHA-256 it came from.
  2. Warm run once: checks whether `xengine --games 0` wrote a new
     `lowered-*.jsonl` or `verdicts-*.tsv` in the release directory. If a cache
     miss occurred (full census), reports both the cold run and a follow-up
     warm run.
  3. Five warm `--games 0` runs under `perf stat -x, -e instructions:u,cycles:u`
     and `/usr/bin/time -f '%e %U %S %M'` (pinned, quiet-checked, under flock):
     median and range for instructions, cycles, wall, user, system, peak RSS.
  4. `perf record -F 4999 --call-graph dwarf` of `--games 0` (profile build),
     folded to inclusive sample shares across the start-up parts, plus a
     flamegraph SVG written under the scratch directory (untracked).
  5. `valgrind --tool=callgrind` of `--games 0` (capped at 20 minutes by
     default) and `callgrind_annotate --inclusive=yes` for inclusive Ir per part.
  6. Callgrind wall time and total Ir of `gx-bench real_cmdr_game 1 4`.
  7. Sweep reconciliation from one or more runner `results.json` files: per
     engine and core count, raw games/s, floor-subtracted games/s and us/game,
     and start-up's share of sweep wall time.

Missing `perf` or `valgrind` prints a loud SKIP for the affected steps and exits 0.
Scratch outputs live under the workspace (`target/bench-scratch/startup` or
`GX_BENCH_SCRATCH`), never `/tmp`.
"""

import argparse
import contextlib
import fcntl
import hashlib
import html
import json
import os
import platform
import re
import shutil
import statistics
import subprocess
import sys
import time

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "tools", "lib"))
from jobs import job_budget  # noqa: E402

DEFAULT_SCRATCH = os.path.join(ROOT, "target", "bench-scratch", "startup")
DEFAULT_LOCK = os.path.join(os.path.expanduser("~"), ".cache", "gx-perf-quiet.lock")
DEFAULT_REPEATS = 5
DEFAULT_CALLGRIND_TIMEOUT = 1200.0
DEFAULT_LOAD_TIMEOUT = 600.0
DEFAULT_MAX_LOAD_PER_CORE = 0.1
SCHEMA = 1

# Ordered start-up parts reported in both the perf-record split and Callgrind split.
PARTS = [
    ("file_read", "file read"),
    ("json_parse", "JSON parse (gx_front::json)"),
    ("judge_lower", "judge and lowering"),
    ("lower_verdicts", "lower::verdicts"),
    ("legalities", "legalities"),
    ("pool_maps", "map building in Pool::load"),
    ("memo_clone", "the memo clone"),
    ("names_load", "Names::load"),
    ("link", "link"),
]

# Symbol-normalization regexes: strips Rust disambiguator hashes and `<Path>::` wrappers.
_RUST_HASH_RE = re.compile(r"::h[0-9a-f]{16}\b")
_OFFSET_RE = re.compile(r"\+0x[0-9a-fA-F]+$")
_ANGLE_PATH_RE = re.compile(r"<([A-Za-z0-9_:]+)>::")
_CG_CYCLE_RE = re.compile(r"'\d+$")
_CG_LINE_RE = re.compile(r"^\s*([\d,]+)\s+(?:\([^)]*\)\s+)?(\S.*?)(?:\s+\[[^\]]*\])?\s*$")


def tool_path(name):
    """Locate an executable on PATH or in ~/.cargo/bin."""
    found = shutil.which(name)
    if found:
        return found
    cargo_bin = os.path.join(os.path.expanduser("~"), ".cargo", "bin", name)
    if os.path.isfile(cargo_bin) and os.access(cargo_bin, os.X_OK):
        return cargo_bin
    return None


def cargo_env(extra=None):
    """Environment for cargo builds with ~/.cargo/bin on PATH and CARGO_BUILD_JOBS."""
    env = dict(os.environ)
    cargo_bin = os.path.join(os.path.expanduser("~"), ".cargo", "bin")
    if os.path.isdir(cargo_bin) and cargo_bin not in env.get("PATH", "").split(os.pathsep):
        env["PATH"] = cargo_bin + os.pathsep + env.get("PATH", "")
    env["CARGO_BUILD_JOBS"] = job_budget(env)
    if extra:
        env.update(extra)
    return env


def scratch_dir(override=None):
    d = override or os.environ.get("GX_BENCH_SCRATCH") or DEFAULT_SCRATCH
    os.makedirs(d, exist_ok=True)
    return os.path.abspath(d)


def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def pin_binary(src, scratch, prefix):
    """Copy a built binary into the scratch directory keyed by SHA-256."""
    digest = sha256_file(src)
    dst = os.path.join(scratch, f"{prefix}-{digest[:16]}")
    if not os.path.exists(dst) or sha256_file(dst) != digest:
        shutil.copy2(src, dst + ".part")
        os.replace(dst + ".part", dst)
    return dst, digest


def read_commit(root=ROOT):
    """Read HEAD commit from .git without spawning git, falling back to git rev-parse."""
    env = os.environ.get("GITHUB_SHA")
    if env:
        return env
    try:
        dot = os.path.join(root, ".git")
        gitdir = dot
        if os.path.isfile(dot):
            with open(dot, encoding="utf-8") as f:
                ref_path = f.read().split(":", 1)[1].strip()
            gitdir = ref_path if os.path.isabs(ref_path) else os.path.join(root, ref_path)
        with open(os.path.join(gitdir, "HEAD"), encoding="utf-8") as f:
            head = f.read().strip()
        if not head.startswith("ref:"):
            return head
        ref = head.split(" ", 1)[1].strip()
        common = gitdir
        commondir = os.path.join(gitdir, "commondir")
        if os.path.exists(commondir):
            with open(commondir, encoding="utf-8") as f:
                c = f.read().strip()
            common = c if os.path.isabs(c) else os.path.normpath(os.path.join(gitdir, c))
        for base in (gitdir, common):
            p = os.path.join(base, ref)
            if os.path.exists(p):
                with open(p, encoding="utf-8") as f:
                    return f.read().strip()
        packed = os.path.join(common, "packed-refs")
        if os.path.exists(packed):
            with open(packed, encoding="utf-8") as f:
                for line in f:
                    if line.strip().endswith(" " + ref):
                        return line.split()[0]
    except (OSError, IndexError):
        pass
    try:
        p = subprocess.run(["git", "rev-parse", "HEAD"], cwd=root, capture_output=True, text=True, timeout=10)
        if p.returncode == 0 and p.stdout.strip():
            return p.stdout.strip()
    except (OSError, subprocess.TimeoutExpired):
        pass
    return "unknown"


def read_release_profile(root=ROOT, debug=None):
    """Describe the release profile from Cargo.toml, plus any debug override."""
    try:
        with open(os.path.join(root, "Cargo.toml"), encoding="utf-8") as f:
            text = f.read()
    except OSError:
        text = ""
    m = re.search(r"^\[profile\.release\]\n(.*?)(?:^\[|\Z)", text, re.S | re.M)
    keys = dict(re.findall(r'^([\w-]+)\s*=\s*"?([^"\n]+)"?', m.group(1), re.M)) if m else {}
    parts = []
    if keys.get("lto"):
        parts.append(f"{keys['lto']} LTO" if keys["lto"] != "true" else "LTO")
    if keys.get("codegen-units"):
        cu = keys["codegen-units"]
        parts.append(f"{cu} codegen unit" + ("" if cu == "1" else "s"))
    if debug:
        parts.append(f"CARGO_PROFILE_RELEASE_DEBUG={debug}")
    return "release" + (f" ({', '.join(parts)})" if parts else "")


def first_line(cmd):
    try:
        p = subprocess.run(cmd, capture_output=True, text=True, timeout=15)
    except (OSError, subprocess.TimeoutExpired):
        return None
    out = (p.stdout or p.stderr or "").strip().splitlines()
    return out[0].strip() if p.returncode == 0 and out else None


def resolve_oracle_dir(explicit=None, root=ROOT):
    """Match gx_front::ogram::default_dir resolution."""
    d = explicit or os.environ.get("GX_ORACLE_DIR") or os.path.join(root, ".cards", "oracle-grammar")
    return os.path.realpath(d) if os.path.exists(d) else os.path.abspath(d)


def snapshot_release_caches(rel_dir):
    """Record lowered-*.jsonl and verdicts-*.tsv files (size and mtime_ns)."""
    snap = {}
    if not rel_dir or not os.path.isdir(rel_dir):
        return snap
    for name in sorted(os.listdir(rel_dir)):
        if (name.startswith("lowered-") and name.endswith(".jsonl")) or (
            name.startswith("verdicts-") and name.endswith(".tsv")
        ):
            path = os.path.join(rel_dir, name)
            try:
                st = os.stat(path)
            except OSError:
                continue
            snap[name] = {"size": st.st_size, "mtime_ns": st.st_mtime_ns}
    return snap


def diff_cache_snapshots(before, after):
    """Return lists of lowered and verdicts cache files created or modified."""
    written_lowered = []
    written_verdicts = []
    for name, info in sorted(after.items()):
        prev = before.get(name)
        if prev is None or prev["mtime_ns"] != info["mtime_ns"] or prev["size"] != info["size"]:
            if name.startswith("lowered-"):
                written_lowered.append(name)
            elif name.startswith("verdicts-"):
                written_verdicts.append(name)
    return written_lowered, written_verdicts


def read_load1():
    with open("/proc/loadavg", encoding="utf-8") as f:
        return float(f.read().split()[0])


def wait_for_quiet(max_load_per_core=DEFAULT_MAX_LOAD_PER_CORE, timeout_s=DEFAULT_LOAD_TIMEOUT, poll_s=15.0):
    """Wait until load1 / nproc <= max_load_per_core, up to timeout_s."""
    nproc = os.cpu_count() or 1
    t0 = time.monotonic()
    while True:
        try:
            l1 = read_load1()
        except OSError:
            return {"ok": True, "load1": None, "nproc": nproc, "ratio": None, "waited_s": 0.0}
        ratio = l1 / nproc
        waited = time.monotonic() - t0
        if ratio <= max_load_per_core:
            return {"ok": True, "load1": l1, "nproc": nproc, "ratio": ratio, "waited_s": round(waited, 2)}
        remaining = timeout_s - waited
        if remaining <= 0:
            return {"ok": False, "load1": l1, "nproc": nproc, "ratio": ratio, "waited_s": round(waited, 2)}
        print(
            f"startup: waiting for quiet box (load1={l1:.2f}, nproc={nproc}, "
            f"ratio={ratio:.3f} > {max_load_per_core:.2f}; {remaining:.0f}s left)",
            file=sys.stderr,
            flush=True,
        )
        time.sleep(min(poll_s, remaining))


@contextlib.contextmanager
def quiet_lock(lock_path):
    """Hold an exclusive flock(2) lock around timed measurements."""
    if not lock_path:
        yield
        return
    parent = os.path.dirname(os.path.abspath(lock_path))
    if parent:
        os.makedirs(parent, exist_ok=True)
    fd = open(lock_path, "a+")
    try:
        fcntl.flock(fd.fileno(), fcntl.LOCK_EX)
        yield
    finally:
        try:
            fcntl.flock(fd.fileno(), fcntl.LOCK_UN)
        finally:
            fd.close()


def parse_perf_stat_csv(text):
    """Parse `perf stat -x, -e instructions:u,cycles:u` output."""
    out = {"instructions": None, "cycles": None, "ipc": None}
    for raw in text.splitlines():
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        fields = line.split(",")
        if len(fields) < 3:
            continue
        val_s, event = fields[0].strip(), fields[2].strip()
        if not val_s or val_s.startswith("<"):
            continue
        try:
            val = int(val_s)
        except ValueError:
            try:
                val = int(float(val_s))
            except ValueError:
                continue
        # A hybrid CPU reports one line per core type (`cpu_core/..`, `cpu_atom/..`); a run that
        # migrates between them counts on both, so the totals are the sum, never the first line.
        if "instructions" in event:
            out["instructions"] = (out["instructions"] or 0) + val
        elif "cycles" in event:
            out["cycles"] = (out["cycles"] or 0) + val
    if out["instructions"] is not None and out["cycles"]:
        out["ipc"] = out["instructions"] / out["cycles"]
    return out


def parse_gnu_time(text):
    """Parse `/usr/bin/time -f '%e %U %S %M'` output."""
    lines = [l.strip() for l in text.splitlines() if l.strip()]
    if not lines:
        return None
    parts = lines[-1].split()
    if len(parts) < 4:
        return None
    try:
        wall_s = float(parts[0])
        user_s = float(parts[1])
        sys_s = float(parts[2])
        maxrss_kb = int(float(parts[3]))
    except ValueError:
        return None
    return {
        "wall_s": wall_s,
        "user_s": user_s,
        "sys_s": sys_s,
        "maxrss_kb": maxrss_kb,
    }


def summarise_metric(values):
    clean = [v for v in values if v is not None]
    if not clean:
        return None
    return {
        "median": statistics.median(clean),
        "min": min(clean),
        "max": max(clean),
        "n": len(clean),
    }


def normalize_frame(frame):
    """Normalize a symbol frame from perf script or callgrind_annotate."""
    s = frame.strip()
    if not s:
        return ""
    s = _OFFSET_RE.sub("", s)
    s = _RUST_HASH_RE.sub("", s)
    s = _ANGLE_PATH_RE.sub(r"\1::", s)
    return s.strip()


def collapse_perf_script(text):
    """Collapse `perf script` output (with or without `--inline`) into folded stacks.

    Returns a dict mapping `root;...;leaf` stack strings to integer sample counts.
    """
    counts = {}
    stack = []
    in_sample = False

    def flush():
        nonlocal stack, in_sample
        if stack:
            key = ";".join(reversed(stack))
            counts[key] = counts.get(key, 0) + 1
        stack = []
        in_sample = False

    for raw in text.splitlines():
        if not raw.strip():
            flush()
            continue
        if not raw[0].isspace():
            # Header line of a new sample.
            flush()
            in_sample = True
            continue
        if not in_sample:
            continue
        line = raw.strip()
        # Standard perf script stack frame:
        #   7f1234abcd symbol_name+0x12 (/path/to/bin)
        # Or with --inline (inlined frame):
        #   symbol_name (inlined)
        #   7f1234abcd symbol_name (inlined)
        tokens = line.split(None, 1)
        if not tokens:
            continue
        if re.fullmatch(r"[0-9a-fA-F]+", tokens[0]) and len(tokens) > 1:
            rest = tokens[1].strip()
        else:
            rest = line
        # Strip trailing "(dso)" or "(inlined)" annotation.
        if rest.endswith(")"):
            idx = rest.rfind(" (")
            if idx != -1:
                rest = rest[:idx]
        sym = normalize_frame(rest)
        if sym:
            stack.append(sym)
    flush()
    return counts


def format_folded(counts):
    """Format a `{stack: count}` map as sorted folded-stack text."""
    lines = [f"{stack} {count}" for stack, count in sorted(counts.items(), key=lambda kv: (-kv[1], kv[0]))]
    return "\n".join(lines) + ("\n" if lines else "")


def parse_folded(text):
    """Parse folded-stack text (`frame0;frame1;... count`) into `(frames, count)` tuples."""
    out = []
    for raw in text.splitlines():
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        idx = line.rfind(" ")
        if idx == -1:
            continue
        stack_s, count_s = line[:idx].strip(), line[idx + 1 :].strip()
        try:
            count = int(count_s)
        except ValueError:
            continue
        frames = [normalize_frame(f) for f in stack_s.split(";") if f.strip()]
        if frames and count > 0:
            out.append((frames, count))
    return out


def _any_match(frames, patterns):
    for f in frames:
        for pat in patterns:
            if pat in f:
                return True
    return False


# Frame substring matchers for inclusive stack attribution.
_FILE_READ_PATS = (
    "std::fs::read",
    "std::fs::inner_read",
    "std::fs::File::open",
    "std::io::default_read_to_end",
    "std::io::Read::read_to_end",
    "std::io::read_to_end",
    "gx_front::ogram::read",
    "read_to_end_with_reservation",
    "__GI___libc_read",
    "__libc_read",
)
_JSON_PARSE_PATS = ("gx_front::json::",)
_JUDGE_LOWER_PATS = (
    "gx_front::lower::judge",
    "gx_front::lower::lower_face",
    "gx_front::lower::characteristics",
    "gx_front::lower::Schema::ability",
    "gx_front::lower::Schema::new",
    "gx_front::lower::mech::",
    "gx_front::lower::filter::",
    "gx_front::lower::effect::",
    "gx_front::lower::ability::",
    "gx_front::lower::trigger::",
    "gx_front::lower::cost::",
    "gx_front::lower::cond::",
    "gx_front::lower::target::",
    "gx_front::lower::mana::",
    "gx_front::lower::value::",
    "gx_front::lower::class::",
    "gx_front::lower::proto::",
    "gx_front::lower::static_ab::",
    "gx_front::lower::replace::",
    "gx_front::lower::lowered",
)
_VERDICTS_PATS = (
    "gx_front::lower::verdicts",
    "gx_front::lower::parse_verdicts",
)
_LEGALITIES_PATS = (
    "gx_front::ogram::Release::legalities",
    "gx_front::ogram::Release::source_index",
)
_POOL_LOAD_PATS = ("gx_bench::real_cmdr::link::Pool::load",)
_POOL_LOAD_SUBPHASES = (
    "gx_front::lower::cached",
    "gx_front::lower::read_lowered_cache",
    "gx_front::lower::verdicts",
    "gx_front::lower::parse_verdicts",
    "gx_front::ogram::Release::legalities",
    "gx_front::ogram::Release::source_index",
    "gx_front::ogram::Release::open",
)
_MEMO_CLONE_PATS = (
    "Lowered as core::clone::Clone>::clone",
    "Lowered>::clone",
    "gx_front::lower::memo_put",
)
_MEMO_CALLERS = (
    "gx_front::lower::cached",
    "gx_front::lower::verdicts",
)
_MEMO_EXCLUDE = (
    "gx_front::lower::read_lowered_cache",
    "gx_front::lower::judge",
    "gx_front::lower::parse_verdicts",
    "std::fs::read",
)
_NAMES_LOAD_PATS = (
    "gx_bench::real_cmdr::names::Names::load",
    "gx_bench::real_cmdr::names::Names::of",
    "gx_bench::real_cmdr::names::fold",
)
_LINK_PATS = (
    "gx_bench::real_cmdr::link::link",
    "gx_bench::real_cmdr::link::assemble",
    "gx_bench::real_cmdr::link::Pool::reasons",
    "gx_bench::real::RealBook::of",
)


def classify_stack_inclusive(frames):
    """Return the set of part keys matching `frames` inclusively."""
    matched = set()
    if _any_match(frames, _FILE_READ_PATS):
        matched.add("file_read")
    if _any_match(frames, _JSON_PARSE_PATS):
        matched.add("json_parse")
    if _any_match(frames, _JUDGE_LOWER_PATS):
        matched.add("judge_lower")
    if _any_match(frames, _VERDICTS_PATS):
        matched.add("lower_verdicts")
    if _any_match(frames, _LEGALITIES_PATS):
        matched.add("legalities")
    if _any_match(frames, _POOL_LOAD_PATS) and not _any_match(frames, _POOL_LOAD_SUBPHASES):
        matched.add("pool_maps")
    if _any_match(frames, _MEMO_CLONE_PATS) or (
        _any_match(frames, _MEMO_CALLERS)
        and not _any_match(frames, _MEMO_EXCLUDE)
        and _any_match(frames, ("Clone>::clone", "::clone", "spec_clone", "to_vec"))
    ):
        matched.add("memo_clone")
    if _any_match(frames, _NAMES_LOAD_PATS):
        matched.add("names_load")
    if _any_match(frames, _LINK_PATS):
        matched.add("link")
    return matched


def fold_parts(folded_text):
    """Fold folded-stack text into inclusive sample counts and shares per part.

    Because parts nest (for example, `legalities` and `Names::load` invoke
    `gx_front::json::parse` and `std::fs::read`), inclusive shares can sum to
    more than 100%.
    """
    stacks = parse_folded(folded_text)
    total = sum(c for _, c in stacks)
    counts = {key: 0 for key, _ in PARTS}
    matched_any = 0
    leaf_counts = {}
    for frames, c in stacks:
        parts = classify_stack_inclusive(frames)
        if parts:
            matched_any += c
            for p in parts:
                counts[p] += c
        leaf = frames[-1]
        leaf_counts[leaf] = leaf_counts.get(leaf, 0) + c

    rows = []
    for key, label in PARTS:
        n = counts[key]
        rows.append({
            "key": key,
            "label": label,
            "samples": n,
            "share": (n / total) if total else 0.0,
        })
    top_leaves = sorted(leaf_counts.items(), key=lambda kv: (-kv[1], kv[0]))[:15]
    return {
        "total_samples": total,
        "matched_samples": matched_any,
        "unmatched_samples": total - matched_any,
        "parts": rows,
        "top_leaves": [
            {"symbol": sym, "samples": n, "share": (n / total) if total else 0.0}
            for sym, n in top_leaves
        ],
    }


def parse_callgrind_totals(text):
    """Parse `events:` and `summary:`/`totals:` from a Callgrind output file."""
    events = None
    summary = None
    for line in text.splitlines():
        if line.startswith("events:"):
            events = line.split()[1:]
        elif line.startswith("summary:") or line.startswith("totals:"):
            summary = [int(x) for x in line.split()[1:]]
    if not events or not summary:
        return None
    return dict(zip(events, summary))


def parse_callgrind_annotate(text):
    """Parse `callgrind_annotate --inclusive=yes --threshold=100 --show-percs=no` output.

    Returns `(program_total_ir, {normalized_symbol: ir})`. Skips Callgrind's
    recursive-cycle pseudo-entries (`func'2`, `func'3`) and uses `max` when
    debug line tables split one function across multiple source-file lines so
    inclusive Ir is never double-counted.
    """
    total_ir = None
    symbols = {}
    for line in text.splitlines():
        m = _CG_LINE_RE.match(line)
        if not m:
            continue
        ir = int(m.group(1).replace(",", ""))
        sym_raw = m.group(2).strip()
        if "PROGRAM TOTALS" in sym_raw:
            total_ir = ir
            continue
        if ":" in sym_raw:
            sym_raw = sym_raw.split(":", 1)[1]
        if _CG_CYCLE_RE.search(sym_raw.strip()):
            continue
        sym = normalize_frame(sym_raw)
        if sym:
            prev = symbols.get(sym, 0)
            if ir > prev:
                symbols[sym] = ir
    return total_ir, symbols


def _sum_exact_entries(symbols, patterns, exclude=()):
    """Sum inclusive Ir for symbols matching any pattern (and no exclude)."""
    total = 0
    matched = []
    for sym, ir in symbols.items():
        if any(e in sym for e in exclude):
            continue
        if any(p in sym for p in patterns):
            total += ir
            matched.append((sym, ir))
    return total, sorted(matched, key=lambda kv: -kv[1])


def attribute_callgrind_parts(total_ir, symbols):
    """Attribute `callgrind_annotate --inclusive=yes` symbols to the start-up parts.

    Uses top-level entry symbols per part so parent and child frames within one
    part are not double-counted. When fat LTO inlines a phase (such as
    `Pool::load`, `Names::load`, or `lower::verdicts`) into `xengine::pool`,
    Callgrind has no separate ELF symbol for it and reports `None` with a note.
    """
    entry_rules = {
        "file_read": (
            ("std::fs::read", "gx_front::ogram::read"),
            ("read_lowered_cache", "read_list", "read_seeds", "read_to_string"),
        ),
        "json_parse": (
            ("gx_front::json::P::value",),
            (),
        ),
        "judge_lower": (
            ("gx_front::lower::judge",),
            ("closure",),
        ),
        "lower_verdicts": (
            ("gx_front::lower::verdicts",),
            ("verdicts_cache_path",),
        ),
        "legalities": (
            ("gx_front::ogram::Release::legalities",),
            (),
        ),
        "memo_clone": (
            ("Lowered as core::clone::Clone>::clone", "Vec<gx_front::lower::Lowered> as core::clone::Clone>::clone"),
            (),
        ),
        "names_load": (
            ("gx_bench::real_cmdr::names::Names::load",),
            (),
        ),
        "link": (
            ("gx_bench::real_cmdr::link::link",),
            (),
        ),
    }

    ir_by_key = {}
    matched_syms = {}
    for key, (pats, excl) in entry_rules.items():
        val, syms = _sum_exact_entries(symbols, pats, excl)
        ir_by_key[key] = val if syms else None
        matched_syms[key] = syms[:5]

    # Fall back to `gx_front::json::parse` when `P::value` is absent (e.g. fixtures).
    if ir_by_key["json_parse"] is None:
        val, syms = _sum_exact_entries(symbols, ("gx_front::json::parse",), ("parse_verdicts",))
        if syms:
            ir_by_key["json_parse"] = val
            matched_syms["json_parse"] = syms[:5]

    # If `legalities` was inlined into `xengine::pool`, fall back to `source_index`.
    if ir_by_key["legalities"] is None:
        val, syms = _sum_exact_entries(symbols, ("gx_front::ogram::Release::source_index",))
        if syms:
            ir_by_key["legalities"] = val
            matched_syms["legalities"] = syms[:5]

    # Compute Pool::load map building as Pool::load minus its named sub-phases.
    pool_ir, pool_syms = _sum_exact_entries(symbols, ("gx_bench::real_cmdr::link::Pool::load",), ("closure",))
    if pool_syms:
        cached_ir, _ = _sum_exact_entries(symbols, ("gx_front::lower::cached",))
        open_ir, _ = _sum_exact_entries(symbols, ("gx_front::ogram::Release::open",))
        verdicts_ir = ir_by_key.get("lower_verdicts") or 0
        legal_ir = ir_by_key.get("legalities") or 0
        # Release::open is called twice (Pool::load and Names::load); cap at pool_ir.
        sub = cached_ir + verdicts_ir + legal_ir + (open_ir // 2)
        ir_by_key["pool_maps"] = max(0, pool_ir - sub)
        matched_syms["pool_maps"] = pool_syms[:3]
    else:
        ir_by_key["pool_maps"] = None
        matched_syms["pool_maps"] = []

    rows = []
    for key, label in PARTS:
        ir = ir_by_key.get(key)
        rows.append({
            "key": key,
            "label": label,
            "ir": ir,
            "share": (ir / total_ir) if (ir is not None and total_ir) else None,
            "symbols": [{"symbol": s, "ir": v} for s, v in matched_syms.get(key, [])],
        })

    # Also capture major auxiliary costs visible in Callgrind (gunzip, sha256, lower::cached, FaceRec::of, drops).
    aux_specs = [
        ("lower_cached", "lower::cached (total)", ("gx_front::lower::cached",), ()),
        ("gunzip", "gzip inflate (gx_front::inflate::gunzip)", ("gx_front::inflate::gunzip",), ()),
        ("sha256", "SHA-256 verification (gx_front::sha256::hex)", ("gx_front::sha256::hex",), ()),
        ("facerec_of", "FaceRec::of", ("gx_front::ogram::FaceRec::of",), ()),
        ("release_open", "Release::open", ("gx_front::ogram::Release::open",), ()),
        ("drop_pool_names", "drop_glue (Pool + Names)", ("drop_glue::<gx_bench::real_cmdr::link::Pool>", "drop_glue::<gx_bench::real_cmdr::names::Names>"), ()),
    ]
    auxiliary = []
    for key, label, pats, excl in aux_specs:
        val, syms = _sum_exact_entries(symbols, pats, excl)
        if syms:
            auxiliary.append({
                "key": key,
                "label": label,
                "ir": val,
                "share": (val / total_ir) if total_ir else None,
            })

    return {"total_ir": total_ir, "parts": rows, "auxiliary": auxiliary}


def reconcile_results(doc, source=None):
    """Reconcile a runner `results.json` sweep against its `--games 0` floor.

    For each sweep entry `(engine, cores)`:
      - raw aggregate and per-core games/s
      - floor-subtracted aggregate and per-core games/s
      - floor-subtracted us per game
      - start-up share of sweep wall time (`floor_s / wall_s`)
      - latency table median us per game (from `summary`, if present)
    """
    floor = doc.get("floor") or {}
    sweep = doc.get("sweep") or []
    summary = doc.get("summary") or {}
    rows = []
    for entry in sweep:
        engine = entry["engine"]
        cores = int(entry["cores"])
        g = int(entry["games_per_worker"])
        wall_s = float(entry["wall_s"])
        raw_agg = entry.get("aggregate_games_per_s")
        if raw_agg is None and wall_s > 0:
            raw_agg = cores * g / wall_s
        raw_per_core = entry.get("per_core_games_per_s")
        if raw_per_core is None and wall_s > 0:
            raw_per_core = g / wall_s

        fl = floor.get(engine) or {}
        floor_wall_ns = fl.get("wall_ns")
        floor_s = (floor_wall_ns / 1e9) if floor_wall_ns is not None else None
        floor_rss_kb = fl.get("maxrss_kb")
        floor_rss_mb = (floor_rss_kb / 1024.0) if floor_rss_kb is not None else None

        sub_agg = sub_per_core = sub_us = startup_share = None
        if floor_s is not None and wall_s > 0:
            startup_share = floor_s / wall_s
            play_s = wall_s - floor_s
            if play_s > 0 and g > 0:
                sub_per_core = g / play_s
                sub_agg = cores * sub_per_core
                sub_us = play_s * 1e6 / g

        lat_ns = (summary.get(engine) or {}).get("wall_ns_per_game")
        lat_us = (lat_ns["median"] / 1e3) if isinstance(lat_ns, dict) and lat_ns.get("median") is not None else None

        rows.append({
            "engine": engine,
            "cores": cores,
            "games_per_worker": g,
            "wall_s": wall_s,
            "floor_s": floor_s,
            "floor_rss_mb": floor_rss_mb,
            "raw_agg_games_per_s": raw_agg,
            "raw_per_core_games_per_s": raw_per_core,
            "floor_sub_agg_games_per_s": sub_agg,
            "floor_sub_per_core_games_per_s": sub_per_core,
            "floor_sub_us_per_game": sub_us,
            "latency_us_per_game": lat_us,
            "startup_share": startup_share,
        })
    return {"source": source, "rows": rows}


def render_flamegraph_svg(folded_text, title="gaussian xengine --games 0 start-up", width=1200):
    """Minimal self-contained SVG flamegraph renderer (fallback if `flamegraph` binary is absent)."""
    stacks = parse_folded(folded_text)
    total = sum(c for _, c in stacks)
    if total == 0:
        return (
            f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="80">'
            f'<text x="16" y="40" font-family="monospace" font-size="14">'
            f"{html.escape(title)} (no samples)</text></svg>\n"
        )

    # Aggregate merged rectangles per depth using lexicographically sorted stacks.
    stacks.sort(key=lambda item: item[0])
    max_depth = max(len(frames) for frames, _ in stacks)
    row_h = 18
    pad_top = 40
    pad_bottom = 24
    height = pad_top + (max_depth + 1) * row_h + pad_bottom

    rects = []
    open_boxes = {}  # depth -> [name, x_start, count]
    x_cursor = 0

    def close_from(depth):
        for d in sorted(list(open_boxes.keys()), reverse=True):
            if d >= depth:
                name, x0, cnt = open_boxes.pop(d)
                rects.append((d, name, x0, cnt))

    for frames, cnt in stacks:
        full = ["all"] + frames
        common = 0
        while common < len(full) and common in open_boxes and open_boxes[common][0] == full[common]:
            open_boxes[common][2] += cnt
            common += 1
        close_from(common)
        for d in range(common, len(full)):
            open_boxes[d] = [full[d], x_cursor, cnt]
        x_cursor += cnt
    close_from(0)

    out = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}">',
        '<rect width="100%" height="100%" fill="#fafafa"/>',
        f'<text x="{width // 2}" y="24" text-anchor="middle" font-family="monospace" font-size="15" font-weight="bold">'
        f"{html.escape(title)} ({total:,} samples)</text>",
    ]
    inner_w = width - 20
    for d, name, x0, cnt in rects:
        w = inner_w * (cnt / total)
        if w < 0.5:
            continue
        x = 10 + inner_w * (x0 / total)
        y = height - pad_bottom - (d + 1) * row_h
        h_hash = int(hashlib.sha256(name.encode("utf-8")).hexdigest()[:4], 16)
        r = 205 + (h_hash % 45)
        g = 90 + ((h_hash >> 4) % 110)
        b = 45 + ((h_hash >> 8) % 50)
        pct = 100.0 * cnt / total
        label = html.escape(f"{name} ({cnt:,} samples, {pct:.2f}%)")
        out.append(
            f'<g><title>{label}</title>'
            f'<rect x="{x:.2f}" y="{y:.2f}" width="{w:.2f}" height="{row_h - 1}" '
            f'fill="rgb({r},{g},{b})" rx="1"/>'
        )
        if w >= 36:
            max_chars = max(1, int((w - 6) / 6.5))
            short = name if len(name) <= max_chars else name[: max_chars - 1] + "…"
            out.append(
                f'<text x="{x + 3:.2f}" y="{y + row_h - 5:.2f}" font-family="monospace" font-size="11" fill="#111">'
                f"{html.escape(short)}</text>"
            )
        out.append("</g>")
    out.append("</svg>\n")
    return "\n".join(out)


def build_binaries(scratch, skip_build=False):
    """Build profile `xengine` (`line-tables-only`) first, then clean release `xengine` and `gx-bench`.

    Building release last leaves `target/release/` with clean release binaries.
    Every binary is copied into the scratch directory keyed by its SHA-256.
    """
    xengine_src = os.path.join(ROOT, "target", "release", "xengine")
    bench_src = os.path.join(ROOT, "target", "release", "gx-bench")
    builds = {}

    if not skip_build:
        cargo = tool_path("cargo")
        if not cargo:
            raise RuntimeError("cargo not found on PATH or in ~/.cargo/bin")
        print(
            "startup: building profile xengine with CARGO_PROFILE_RELEASE_DEBUG=line-tables-only (nice -n 19)...",
            file=sys.stderr,
            flush=True,
        )
        cmd_prof = ["nice", "-n", "19", cargo, "build", "--release", "-p", "gx-bench", "--bin", "xengine"]
        p = subprocess.run(
            cmd_prof,
            cwd=ROOT,
            env=cargo_env({"CARGO_PROFILE_RELEASE_DEBUG": "line-tables-only"}),
            capture_output=True,
            text=True,
        )
        if p.returncode != 0:
            raise RuntimeError(f"profile build failed:\n{p.stderr[-2000:]}")
        xp_path, xp_sha = pin_binary(xengine_src, scratch, "xengine-profile")
        builds["xengine_profile"] = {
            "name": "release+line-tables-only",
            "profile": read_release_profile(ROOT, debug="line-tables-only"),
            "path": xp_path,
            "sha256": xp_sha,
        }

        print("startup: building release xengine and gx-bench (nice -n 19)...", file=sys.stderr, flush=True)
        cmd_rel = ["nice", "-n", "19", cargo, "build", "--release", "-p", "gx-bench", "--bin", "xengine", "--bin", "gx-bench"]
        p = subprocess.run(cmd_rel, cwd=ROOT, env=cargo_env(), capture_output=True, text=True)
        if p.returncode != 0:
            raise RuntimeError(f"release build failed:\n{p.stderr[-2000:]}")

    if not os.path.isfile(xengine_src):
        raise RuntimeError(f"missing release xengine binary at {xengine_src}")
    xe_path, xe_sha = pin_binary(xengine_src, scratch, "xengine-release")
    builds["xengine_release"] = {
        "name": "release",
        "profile": read_release_profile(ROOT, debug=None),
        "path": xe_path,
        "sha256": xe_sha,
    }
    if "xengine_profile" not in builds:
        builds["xengine_profile"] = dict(builds["xengine_release"])

    if os.path.isfile(bench_src):
        gb_path, gb_sha = pin_binary(bench_src, scratch, "gx-bench-release")
        builds["gx_bench_release"] = {
            "name": "release",
            "profile": read_release_profile(ROOT, debug=None),
            "path": gb_path,
            "sha256": gb_sha,
        }

    return builds


def probe_perf():
    """Return `(perf_path, reason_if_unavailable)`."""
    perf = tool_path("perf")
    if not perf:
        return None, "perf not found on PATH"
    try:
        p = subprocess.run(
            [perf, "stat", "-x,", "-e", "instructions:u,cycles:u", "--", "true"],
            capture_output=True,
            text=True,
            timeout=15,
        )
    except (OSError, subprocess.TimeoutExpired) as e:
        return None, f"perf probe failed: {e}"
    if p.returncode != 0:
        err = (p.stderr or p.stdout or "").strip().splitlines()
        return None, f"perf stat probe failed: {err[-1] if err else p.returncode}"
    parsed = parse_perf_stat_csv(p.stderr)
    if parsed["instructions"] is None:
        return None, "perf stat did not return instructions:u (check kernel.perf_event_paranoid)"
    return perf, None


def run_xengine_once(
    binary, decks, scratch, tag, core=None, perf=None, use_time=True, oracle_dir=None, instructions_only=False
):
    """Run `xengine --seats 2 --decks DIR --games 0` once with optional perf stat and /usr/bin/time.

    When `instructions_only` is True (e.g., on a loaded box where timed steps
    were skipped), collects only `instructions:u` and `maxrss_kb` and leaves
    timing fields (`wall_s`, `user_s`, `sys_s`, `cycles`, `ipc`) as `None`.
    """
    digest = os.path.join(scratch, f"{tag}.digest.tsv")
    perf_out = os.path.join(scratch, f"{tag}.perf.csv")
    time_out = os.path.join(scratch, f"{tag}.time.txt")
    for f in (digest, perf_out, time_out):
        if os.path.exists(f):
            os.remove(f)

    cmd = []
    if core is not None and not instructions_only and tool_path("taskset"):
        cmd.extend(["taskset", "-c", str(core)])
    if perf:
        events = "instructions:u" if instructions_only else "instructions:u,cycles:u"
        cmd.extend([perf, "stat", "-x,", "-e", events, "-o", perf_out, "--"])
    time_bin = "/usr/bin/time" if (use_time and os.path.isfile("/usr/bin/time")) else None
    if time_bin:
        cmd.extend([time_bin, "-f", "%e %U %S %M", "-o", time_out])
    cmd.extend([binary, "--seats", "2", "--decks", os.path.abspath(decks), "--games", "0", "--digest", digest])

    env = dict(os.environ)
    if oracle_dir:
        env["GX_ORACLE_DIR"] = oracle_dir

    t0 = time.monotonic()
    p = subprocess.run(cmd, cwd=ROOT, env=env, capture_output=True, text=True)
    wall_fallback = time.monotonic() - t0
    if p.returncode != 0:
        msg = (p.stderr or p.stdout or "").strip()
        raise RuntimeError(f"xengine --games 0 failed (rc={p.returncode}): {msg}")

    rec = {
        "wall_s": None if instructions_only else wall_fallback,
        "user_s": None,
        "sys_s": None,
        "maxrss_kb": None,
        "instructions": None,
        "cycles": None,
        "ipc": None,
    }
    if time_bin and os.path.isfile(time_out):
        with open(time_out, encoding="utf-8") as f:
            parsed_t = parse_gnu_time(f.read())
        if parsed_t:
            if instructions_only:
                rec["maxrss_kb"] = parsed_t["maxrss_kb"]
            else:
                rec.update(parsed_t)
    if perf and os.path.isfile(perf_out):
        with open(perf_out, encoding="utf-8") as f:
            parsed_p = parse_perf_stat_csv(f.read())
        if instructions_only:
            rec["instructions"] = parsed_p["instructions"]
        else:
            rec.update(parsed_p)
    return rec


def run_perf_record_split(binary, decks, scratch, core, perf, oracle_dir=None):
    """Run `perf record -F 4999 --call-graph dwarf`, fold stacks, and write flamegraph SVG."""
    perf_data = os.path.join(scratch, "startup.perf.data")
    digest = os.path.join(scratch, "prof.digest.tsv")
    folded_path = os.path.join(scratch, "startup.folded")
    svg_path = os.path.join(scratch, "startup-flamegraph.svg")
    for f in (perf_data, digest):
        if os.path.exists(f):
            os.remove(f)

    cmd = []
    if core is not None and tool_path("taskset"):
        cmd.extend(["taskset", "-c", str(core)])
    cmd.extend([
        perf, "record", "-F", "4999", "--call-graph", "dwarf", "-o", perf_data, "--",
        binary, "--seats", "2", "--decks", os.path.abspath(decks), "--games", "0", "--digest", digest,
    ])
    env = dict(os.environ)
    if oracle_dir:
        env["GX_ORACLE_DIR"] = oracle_dir
    p = subprocess.run(cmd, cwd=ROOT, env=env, capture_output=True, text=True)
    if p.returncode != 0:
        return {"skipped": True, "reason": f"perf record failed: {(p.stderr or '').strip()[-400:]}"}

    # Collapse via `perf script --inline --demangle` (falling back without --inline if needed).
    script_cmd = [perf, "script", "-i", perf_data, "--inline", "--demangle"]
    ps = subprocess.run(script_cmd, cwd=ROOT, capture_output=True, text=True)
    if ps.returncode != 0:
        ps = subprocess.run([perf, "script", "-i", perf_data, "--demangle"], cwd=ROOT, capture_output=True, text=True)
    if ps.returncode != 0:
        return {"skipped": True, "reason": f"perf script failed: {(ps.stderr or '').strip()[-400:]}"}

    counts = collapse_perf_script(ps.stdout)
    folded_text = format_folded(counts)
    with open(folded_path, "w", encoding="utf-8") as f:
        f.write(folded_text)

    # Render flamegraph SVG via installed `flamegraph` binary, else pure-Python SVG fallback.
    svg_tool = "python-fallback"
    fg_bin = tool_path("flamegraph")
    if fg_bin:
        fg = subprocess.run(
            [fg_bin, "--perfdata", perf_data, "-o", svg_path, "--title", "gaussian xengine --games 0 start-up"],
            cwd=ROOT,
            env=cargo_env(),
            capture_output=True,
            text=True,
        )
        if fg.returncode == 0 and os.path.isfile(svg_path) and os.path.getsize(svg_path) > 0:
            svg_tool = "flamegraph"
    if svg_tool != "flamegraph":
        with open(svg_path, "w", encoding="utf-8") as f:
            f.write(render_flamegraph_svg(folded_text))

    split = fold_parts(folded_text)
    split["skipped"] = False
    split["perf_data"] = perf_data
    split["folded_path"] = folded_path
    split["flamegraph_svg"] = svg_path
    split["flamegraph_tool"] = svg_tool
    return split


def run_callgrind_startup(binary, decks, scratch, timeout_s, oracle_dir=None):
    """Run Callgrind on `xengine --games 0` and annotate inclusive Ir per part."""
    valgrind = tool_path("valgrind")
    annotate = tool_path("callgrind_annotate")
    if not valgrind or not annotate:
        missing = "valgrind" if not valgrind else "callgrind_annotate"
        print(f"startup: SKIP callgrind --games 0 ({missing} not found)", file=sys.stderr, flush=True)
        return {"skipped": True, "reason": f"{missing} not found"}

    cg_out = os.path.join(scratch, "startup.cg.out")
    digest = os.path.join(scratch, "cg.digest.tsv")
    for f in (cg_out, digest):
        if os.path.exists(f):
            os.remove(f)

    env = dict(os.environ)
    if oracle_dir:
        env["GX_ORACLE_DIR"] = oracle_dir
    cmd = [
        valgrind, "--tool=callgrind", "--vgdb=no", f"--callgrind-out-file={cg_out}",
        binary, "--seats", "2", "--decks", os.path.abspath(decks), "--games", "0", "--digest", digest,
    ]
    print(f"startup: running callgrind on xengine --games 0 (timeout {timeout_s:.0f}s)...", file=sys.stderr, flush=True)
    t0 = time.monotonic()
    try:
        p = subprocess.run(cmd, cwd=ROOT, env=env, capture_output=True, text=True, timeout=timeout_s)
    except subprocess.TimeoutExpired:
        elapsed = time.monotonic() - t0
        print(f"startup: callgrind --games 0 timed out after {elapsed:.1f}s", file=sys.stderr, flush=True)
        return {"skipped": False, "timed_out": True, "wall_s": round(elapsed, 2), "timeout_s": timeout_s}
    elapsed = time.monotonic() - t0
    if p.returncode != 0:
        return {"skipped": False, "error": (p.stderr or p.stdout or "failed").strip()[-400:], "wall_s": round(elapsed, 2)}

    with open(cg_out, encoding="utf-8", errors="replace") as f:
        totals = parse_callgrind_totals(f.read())
    total_ir = totals.get("Ir") if totals else None

    ann = subprocess.run(
        [annotate, "--inclusive=yes", "--threshold=100", "--show-percs=no", cg_out],
        cwd=ROOT,
        capture_output=True,
        text=True,
        timeout=120,
    )
    if ann.returncode != 0:
        return {"skipped": False, "wall_s": round(elapsed, 2), "total_ir": total_ir,
                "error": f"callgrind_annotate failed: {ann.stderr.strip()[-300:]}"}

    ann_total, symbols = parse_callgrind_annotate(ann.stdout)
    attr = attribute_callgrind_parts(total_ir or ann_total, symbols)
    attr["skipped"] = False
    attr["timed_out"] = False
    attr["wall_s"] = round(elapsed, 2)
    attr["cg_out"] = cg_out
    return attr


def run_callgrind_real_cmdr(bench_bin, scratch, timeout_s, oracle_dir=None):
    """Measure Callgrind wall time and total Ir of `gx-bench real_cmdr_game 1 4`."""
    valgrind = tool_path("valgrind")
    if not valgrind:
        print("startup: SKIP callgrind real_cmdr_game (valgrind not found)", file=sys.stderr, flush=True)
        return {"skipped": True, "reason": "valgrind not found"}
    if not bench_bin or not os.path.isfile(bench_bin):
        return {"skipped": True, "reason": "gx-bench binary not found"}

    cg_out = os.path.join(scratch, "real_cmdr_game.cg.out")
    if os.path.exists(cg_out):
        os.remove(cg_out)

    env = dict(os.environ)
    if oracle_dir:
        env["GX_ORACLE_DIR"] = oracle_dir
    cmd = [
        valgrind, "--tool=callgrind", "--vgdb=no", f"--callgrind-out-file={cg_out}",
        bench_bin, "real_cmdr_game", "1", "4",
    ]
    print(f"startup: running callgrind on gx-bench real_cmdr_game 1 4 (timeout {timeout_s:.0f}s)...", file=sys.stderr, flush=True)
    t0 = time.monotonic()
    try:
        p = subprocess.run(cmd, cwd=ROOT, env=env, capture_output=True, text=True, timeout=timeout_s)
    except subprocess.TimeoutExpired:
        elapsed = time.monotonic() - t0
        print(f"startup: callgrind real_cmdr_game timed out after {elapsed:.1f}s", file=sys.stderr, flush=True)
        return {"skipped": False, "timed_out": True, "wall_s": round(elapsed, 2), "timeout_s": timeout_s}
    elapsed = time.monotonic() - t0
    if p.returncode != 0:
        return {"skipped": False, "error": (p.stderr or p.stdout or "failed").strip()[-400:], "wall_s": round(elapsed, 2)}

    with open(cg_out, encoding="utf-8", errors="replace") as f:
        totals = parse_callgrind_totals(f.read())
    total_ir = totals.get("Ir") if totals else None
    m = re.search(r"allocs=(\d+) bytes=(\d+) work=(\d+)", p.stdout or "")
    return {
        "skipped": False,
        "timed_out": False,
        "wall_s": round(elapsed, 2),
        "total_ir": total_ir,
        "allocs": int(m.group(1)) if m else None,
        "bytes": int(m.group(2)) if m else None,
        "work": int(m.group(3)) if m else None,
        "cg_out": cg_out,
    }


def _fmt_int(v):
    return f"{int(round(v)):,}" if v is not None else "-"


def _fmt_num(v, fmt=".3f"):
    return format(v, fmt) if v is not None else "-"


def _fmt_pct(v):
    return f"{100.0 * v:.1f}%" if v is not None else "-"


def _fmt_med_range(stat, scale=1.0, fmt=".3f", unit=""):
    if not stat:
        return "-"
    med = format(stat["median"] / scale, fmt)
    lo = format(stat["min"] / scale, fmt)
    hi = format(stat["max"] / scale, fmt)
    return f"{med}{unit} ({lo}..{hi})"


def render_markdown(report):
    """Format the full report dict as Markdown tables."""
    lines = []
    lines.append("# Start-up measurement (`xengine --games 0`)")
    lines.append("")
    lines.append(f"- Commit: `{report['commit']}`")
    builds = report.get("builds") or {}
    for key in ("xengine_release", "xengine_profile", "gx_bench_release"):
        b = builds.get(key)
        if b:
            lines.append(f"- Build `{key}`: {b['profile']}, sha256 `{b['sha256'][:16]}` (`{b['sha256']}`)")
    if report.get("oracle_dir"):
        lines.append(f"- Release directory: `{report['oracle_dir']}`")
    lines.append("")

    warm = report.get("warm")
    if warm:
        b = builds.get("xengine_release") or {}
        lines.append(f"## Warm run and cache check (build: `{b.get('name', 'release')}`, sha256 `{b.get('sha256', '')[:16]}`)")
        lines.append("")
        if warm.get("skipped"):
            lines.append(f"SKIP: {warm.get('reason')}")
        else:
            miss = warm.get("cache_miss")
            lines.append(f"- Wrote new `lowered-*.jsonl`: {', '.join(warm.get('written_lowered') or []) or 'no'}")
            lines.append(f"- Wrote new `verdicts-*.tsv`: {', '.join(warm.get('written_verdicts') or []) or 'no'}")
            lines.append(f"- Path seen: {'cache miss (cold census) + warm follow-up' if miss else 'warm cache hit'}")
            lines.append("")
            lines.append("| Run | Instructions | Wall (s) | User (s) | Sys (s) | Peak RSS (kB) |")
            lines.append("|---|---:|---:|---:|---:|---:|")
            if warm.get("cold_run"):
                c = warm["cold_run"]
                lines.append(
                    f"| cold (cache miss) | {_fmt_int(c.get('instructions'))} | {_fmt_num(c.get('wall_s'))} | "
                    f"{_fmt_num(c.get('user_s'))} | {_fmt_num(c.get('sys_s'))} | {_fmt_int(c.get('maxrss_kb'))} |"
                )
            w = warm.get("warm_run")
            if w:
                lines.append(
                    f"| warm (cache hit) | {_fmt_int(w.get('instructions'))} | {_fmt_num(w.get('wall_s'))} | "
                    f"{_fmt_num(w.get('user_s'))} | {_fmt_num(w.get('sys_s'))} | {_fmt_int(w.get('maxrss_kb'))} |"
                )
        lines.append("")

    floor = report.get("floor")
    if floor:
        b = builds.get("xengine_release") or {}
        lines.append(
            f"## `--games 0` floor ({floor.get('repeats', 0)} runs, build: `{b.get('name', 'release')}`, "
            f"sha256 `{b.get('sha256', '')[:16]}`)"
        )
        lines.append("")
        if floor.get("skipped"):
            lines.append(f"SKIP: {floor.get('reason')}")
        else:
            if floor.get("timed_skipped"):
                lines.append(
                    f"> Note: timed metrics (wall, user, system, cycles, IPC) skipped ({floor['timed_skipped']}); "
                    "instructions and peak RSS need no quiet lock."
                )
                lines.append("")
            if floor.get("perf_skipped"):
                lines.append(f"> Note: perf stat skipped ({floor['perf_skipped']}).")
                lines.append("")
            s = floor.get("summary") or {}
            lines.append("| Metric | Median (min..max) |")
            lines.append("|---|---:|")
            lines.append(f"| Instructions (`instructions:u`) | {_fmt_med_range(s.get('instructions'), 1e9, '.3f', ' G')} |")
            lines.append(f"| Cycles (`cycles:u`) | {_fmt_med_range(s.get('cycles'), 1e9, '.3f', ' G')} |")
            lines.append(f"| IPC | {_fmt_med_range(s.get('ipc'), 1.0, '.2f')} |")
            lines.append(f"| Wall (s) | {_fmt_med_range(s.get('wall_s'), 1.0, '.3f', ' s')} |")
            lines.append(f"| User (s) | {_fmt_med_range(s.get('user_s'), 1.0, '.3f', ' s')} |")
            lines.append(f"| System (s) | {_fmt_med_range(s.get('sys_s'), 1.0, '.3f', ' s')} |")
            lines.append(f"| Peak RSS (kB) | {_fmt_med_range(s.get('maxrss_kb'), 1.0, ',.0f', ' kB')} |")
            lines.append(f"| Peak RSS (MiB) | {_fmt_med_range(s.get('maxrss_kb'), 1024.0, '.1f', ' MiB')} |")
        lines.append("")

    pr = report.get("perf_record")
    cg = report.get("callgrind_startup")
    if pr or cg:
        bp = builds.get("xengine_profile") or {}
        br = builds.get("xengine_release") or {}
        lines.append("## Start-up split by part (inclusive)")
        lines.append("")
        lines.append(
            f"- `perf record` build: `{bp.get('name', 'release+line-tables-only')}`, "
            f"sha256 `{bp.get('sha256', '')[:16]}`"
        )
        lines.append(
            f"- Callgrind build: `{br.get('name', 'release')}`, "
            f"sha256 `{br.get('sha256', '')[:16]}`"
        )
        lines.append("")
        lines.append(
            "Inclusive shares overlap where a phase calls JSON parsing or file reads. "
            "A `-` in Callgrind indicates the function was inlined into its caller under fat LTO."
        )
        lines.append("")
        if pr and pr.get("skipped"):
            lines.append(f"- `perf record`: SKIP ({pr.get('reason')})")
        elif pr:
            lines.append(
                f"- `perf record`: {pr.get('total_samples', 0):,} samples "
                f"(matched {pr.get('matched_samples', 0):,}, flamegraph SVG `{pr.get('flamegraph_svg')}`)"
            )
        if cg and cg.get("skipped"):
            lines.append(f"- Callgrind `--games 0`: SKIP ({cg.get('reason')})")
        elif cg and cg.get("timed_out"):
            lines.append(f"- Callgrind `--games 0`: TIMED OUT after {cg.get('wall_s')} s (cap {cg.get('timeout_s')} s)")
        elif cg and cg.get("error"):
            lines.append(f"- Callgrind `--games 0`: ERROR ({cg.get('error')})")
        elif cg:
            lines.append(f"- Callgrind `--games 0`: {_fmt_int(cg.get('total_ir'))} Ir total in {cg.get('wall_s')} s")
        lines.append("")

        pr_map = {p["key"]: p for p in (pr.get("parts") or [])} if (pr and not pr.get("skipped")) else {}
        cg_map = {p["key"]: p for p in (cg.get("parts") or [])} if (cg and not cg.get("skipped") and not cg.get("timed_out") and not cg.get("error")) else {}
        if pr_map or cg_map:
            lines.append("| Part | `perf record` inclusive samples | `perf record` share | Callgrind inclusive Ir | Callgrind Ir share |")
            lines.append("|---|---:|---:|---:|---:|")
            for key, label in PARTS:
                p_row = pr_map.get(key) or {}
                c_row = cg_map.get(key) or {}
                lines.append(
                    f"| {label} | {_fmt_int(p_row.get('samples'))} | {_fmt_pct(p_row.get('share'))} | "
                    f"{_fmt_int(c_row.get('ir'))} | {_fmt_pct(c_row.get('share'))} |"
                )
            lines.append("")
        aux = (cg.get("auxiliary") or []) if (cg and not cg.get("skipped") and not cg.get("timed_out") and not cg.get("error")) else []
        if aux:
            lines.append("### Auxiliary Callgrind inclusive costs (non-inlined symbols)")
            lines.append("")
            lines.append("| Symbol / phase | Callgrind inclusive Ir | Share of total Ir |")
            lines.append("|---|---:|---:|")
            for row in aux:
                lines.append(f"| {row['label']} | {_fmt_int(row.get('ir'))} | {_fmt_pct(row.get('share'))} |")
            lines.append("")

    rc = report.get("real_cmdr_setup")
    if rc:
        bg = builds.get("gx_bench_release") or {}
        lines.append(
            f"## Real-card bench setup (`gx-bench real_cmdr_game 1 4`, build: `{bg.get('name', 'release')}`, "
            f"sha256 `{bg.get('sha256', '')[:16]}`)"
        )
        lines.append("")
        if rc.get("skipped"):
            lines.append(f"SKIP: {rc.get('reason')}")
        elif rc.get("timed_out"):
            lines.append(f"TIMED OUT after {rc.get('wall_s')} s (cap {rc.get('timeout_s')} s)")
        elif rc.get("error"):
            lines.append(f"ERROR: {rc.get('error')}")
        else:
            lines.append("| Command | Callgrind wall (s) | Total Ir | Work | Allocs |")
            lines.append("|---|---:|---:|---:|---:|")
            lines.append(
                f"| `gx-bench real_cmdr_game 1 4` | {_fmt_num(rc.get('wall_s'), '.2f')} | "
                f"{_fmt_int(rc.get('total_ir'))} | {_fmt_int(rc.get('work'))} | {_fmt_int(rc.get('allocs'))} |"
            )
        lines.append("")

    recs = report.get("reconciliations") or []
    for rec in recs:
        src = rec.get("source") or "results.json"
        lines.append(f"## Sweep reconciliation (`{src}`)")
        lines.append("")
        lines.append(
            "| Engine | Cores | Floor wall (s) | Sweep wall (s) | Raw agg games/s | Raw /core games/s | "
            "Floor-sub agg games/s | Floor-sub /core games/s | Floor-sub us/game | Latency us/game | Start-up share |"
        )
        lines.append("|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|")
        for r in rec.get("rows") or []:
            lines.append(
                f"| {r['engine']} | {r['cores']} | {_fmt_num(r['floor_s'])} | {_fmt_num(r['wall_s'])} | "
                f"{_fmt_num(r['raw_agg_games_per_s'], ',.1f')} | {_fmt_num(r['raw_per_core_games_per_s'], ',.1f')} | "
                f"{_fmt_num(r['floor_sub_agg_games_per_s'], ',.1f')} | {_fmt_num(r['floor_sub_per_core_games_per_s'], ',.1f')} | "
                f"{_fmt_num(r['floor_sub_us_per_game'], ',.1f')} | {_fmt_num(r['latency_us_per_game'], ',.1f')} | "
                f"{_fmt_pct(r['startup_share'])} |"
            )
        lines.append("")

    return "\n".join(lines).rstrip() + "\n"


def parse_args(argv):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--decks", help="directory with two *.txt deck lists for xengine")
    ap.add_argument("--results", action="append", default=[], help="runner results.json for sweep reconciliation (repeatable)")
    ap.add_argument("--json", dest="json_out", help="write full JSON report to this path")
    ap.add_argument("--scratch", help="scratch directory under the workspace (never /tmp)")
    ap.add_argument("--oracle-dir", help="override GX_ORACLE_DIR")
    ap.add_argument("--no-build", action="store_true", help="reuse existing target/release binaries")
    ap.add_argument("--repeats", type=int, default=DEFAULT_REPEATS, help="number of --games 0 floor runs (default 5)")
    ap.add_argument("--core", type=int, default=None, help="CPU core for taskset pinning (default nproc - 1)")
    ap.add_argument("--lock", default=DEFAULT_LOCK, help="flock lockfile for timed measurements")
    ap.add_argument("--quiet-max-load", type=float, default=DEFAULT_MAX_LOAD_PER_CORE,
                    help="max load1/nproc before timed steps (default 0.1)")
    ap.add_argument("--load-timeout", type=float, default=DEFAULT_LOAD_TIMEOUT,
                    help="seconds to wait for quiet box (default 600)")
    ap.add_argument("--callgrind-timeout", type=float, default=DEFAULT_CALLGRIND_TIMEOUT,
                    help="per-run Callgrind timeout in seconds (default 1200)")
    ap.add_argument("--skip-perf", action="store_true", help="skip perf stat and perf record")
    ap.add_argument("--skip-callgrind", action="store_true", help="skip Callgrind runs")
    ap.add_argument("--skip-real-cmdr", action="store_true", help="skip gx-bench real_cmdr_game 1 4 Callgrind run")
    return ap.parse_args(argv)


def main(argv=None):
    args = parse_args(sys.argv[1:] if argv is None else argv)
    scratch = scratch_dir(args.scratch)
    rel_dir = resolve_oracle_dir(args.oracle_dir)
    core = args.core if args.core is not None else max(0, (os.cpu_count() or 1) - 1)

    report = {
        "schema": SCHEMA,
        "commit": read_commit(ROOT),
        "oracle_dir": rel_dir,
        "environment": {
            "rustc": first_line([tool_path("rustc") or "rustc", "--version"]),
            "perf": first_line([tool_path("perf") or "perf", "--version"]),
            "valgrind": first_line([tool_path("valgrind") or "valgrind", "--version"]),
            "kernel": platform.release(),
            "machine": platform.machine(),
            "nproc": os.cpu_count(),
            "pinned_core": core,
        },
        "builds": {},
        "reconciliations": [],
    }

    # Reconciliations can run even without --decks or profiling tools.
    for path in args.results:
        with open(path, encoding="utf-8") as f:
            doc = json.load(f)
        report["reconciliations"].append(reconcile_results(doc, source=path))

    if args.decks:
        perf_bin, perf_reason = (None, "skipped by flag") if args.skip_perf else probe_perf()
        if not args.skip_perf and not perf_bin:
            print(f"startup: SKIP perf steps ({perf_reason})", file=sys.stderr, flush=True)

        builds = build_binaries(scratch, skip_build=args.no_build)
        report["builds"] = builds
        xe_rel = builds["xengine_release"]["path"]
        xe_prof = builds["xengine_profile"]["path"]
        gb_rel = (builds.get("gx_bench_release") or {}).get("path")

        # Timed steps run under flock and quiet-box check.
        timed_skip_reason = None
        with quiet_lock(args.lock):
            q = wait_for_quiet(max_load_per_core=args.quiet_max_load, timeout_s=args.load_timeout)
            report["quiet_check"] = q
            if not q["ok"]:
                timed_skip_reason = (
                    f"box remained loaded after {q['waited_s']:.0f}s "
                    f"(load1={q['load1']:.2f}, nproc={q['nproc']}, ratio={q['ratio']:.3f} > {args.quiet_max_load})"
                )
                print(f"startup: SKIP timed steps ({timed_skip_reason})", file=sys.stderr, flush=True)
                report["perf_record"] = {"skipped": True, "reason": timed_skip_reason}
            else:
                # Warm cache check (under quiet lock so wall/user/sys are clean too).
                before = snapshot_release_caches(rel_dir)
                first = run_xengine_once(xe_rel, args.decks, scratch, "warm0", core=core, perf=perf_bin, oracle_dir=args.oracle_dir)
                after = snapshot_release_caches(rel_dir)
                w_low, w_ver = diff_cache_snapshots(before, after)
                cache_miss = bool(w_low or w_ver)
                warm_rec = {
                    "skipped": False,
                    "cache_miss": cache_miss,
                    "written_lowered": w_low,
                    "written_verdicts": w_ver,
                    "build": builds["xengine_release"]["name"],
                    "binary_sha256": builds["xengine_release"]["sha256"],
                }
                if cache_miss:
                    warm_rec["cold_run"] = first
                    warm_rec["warm_run"] = run_xengine_once(
                        xe_rel, args.decks, scratch, "warm1", core=core, perf=perf_bin, oracle_dir=args.oracle_dir
                    )
                else:
                    warm_rec["warm_run"] = first
                report["warm"] = warm_rec

                # Five `--games 0` runs under perf stat + /usr/bin/time.
                runs = []
                for i in range(args.repeats):
                    runs.append(
                        run_xengine_once(
                            xe_rel, args.decks, scratch, f"floor-{i}", core=core, perf=perf_bin, oracle_dir=args.oracle_dir
                        )
                    )
                report["floor"] = {
                    "skipped": False,
                    "timed_skipped": None,
                    "perf_skipped": None if perf_bin else perf_reason,
                    "repeats": args.repeats,
                    "build": builds["xengine_release"]["name"],
                    "binary_sha256": builds["xengine_release"]["sha256"],
                    "runs": runs,
                    "summary": {
                        k: summarise_metric([r[k] for r in runs])
                        for k in ("instructions", "cycles", "ipc", "wall_s", "user_s", "sys_s", "maxrss_kb")
                    },
                }

                # perf record split + flamegraph SVG (profile build only).
                if perf_bin:
                    pr = run_perf_record_split(xe_prof, args.decks, scratch, core, perf_bin, oracle_dir=args.oracle_dir)
                    pr["build"] = builds["xengine_profile"]["name"]
                    pr["binary_sha256"] = builds["xengine_profile"]["sha256"]
                    report["perf_record"] = pr
                else:
                    report["perf_record"] = {"skipped": True, "reason": perf_reason}

        # When timed steps were skipped due to load, still run cache check and
        # instruction-only + peak-RSS floor counts outside the quiet lock.
        if timed_skip_reason:
            before = snapshot_release_caches(rel_dir)
            first = run_xengine_once(
                xe_rel, args.decks, scratch, "warm0", perf=perf_bin, oracle_dir=args.oracle_dir, instructions_only=True
            )
            after = snapshot_release_caches(rel_dir)
            w_low, w_ver = diff_cache_snapshots(before, after)
            cache_miss = bool(w_low or w_ver)
            warm_rec = {
                "skipped": False,
                "cache_miss": cache_miss,
                "written_lowered": w_low,
                "written_verdicts": w_ver,
                "build": builds["xengine_release"]["name"],
                "binary_sha256": builds["xengine_release"]["sha256"],
            }
            if cache_miss:
                warm_rec["cold_run"] = first
                warm_rec["warm_run"] = run_xengine_once(
                    xe_rel, args.decks, scratch, "warm1", perf=perf_bin, oracle_dir=args.oracle_dir, instructions_only=True
                )
            else:
                warm_rec["warm_run"] = first
            report["warm"] = warm_rec

            runs = []
            for i in range(args.repeats):
                runs.append(
                    run_xengine_once(
                        xe_rel, args.decks, scratch, f"floor-{i}", perf=perf_bin, oracle_dir=args.oracle_dir, instructions_only=True
                    )
                )
            report["floor"] = {
                "skipped": False,
                "timed_skipped": timed_skip_reason,
                "perf_skipped": None if perf_bin else perf_reason,
                "repeats": args.repeats,
                "build": builds["xengine_release"]["name"],
                "binary_sha256": builds["xengine_release"]["sha256"],
                "runs": runs,
                "summary": {
                    k: summarise_metric([r[k] for r in runs])
                    for k in ("instructions", "cycles", "ipc", "wall_s", "user_s", "sys_s", "maxrss_kb")
                },
            }

        # Instruction-count steps (Callgrind) use the clean release binaries and need no quiet lock.
        if not args.skip_callgrind:
            cg = run_callgrind_startup(xe_rel, args.decks, scratch, args.callgrind_timeout, oracle_dir=args.oracle_dir)
            cg["build"] = builds["xengine_release"]["name"]
            cg["binary_sha256"] = builds["xengine_release"]["sha256"]
            report["callgrind_startup"] = cg

            if not args.skip_real_cmdr:
                rc = run_callgrind_real_cmdr(gb_rel, scratch, args.callgrind_timeout, oracle_dir=args.oracle_dir)
                if builds.get("gx_bench_release"):
                    rc["build"] = builds["gx_bench_release"]["name"]
                    rc["binary_sha256"] = builds["gx_bench_release"]["sha256"]
                report["real_cmdr_setup"] = rc

    if args.json_out:
        parent = os.path.dirname(os.path.abspath(args.json_out))
        if parent:
            os.makedirs(parent, exist_ok=True)
        with open(args.json_out, "w", encoding="utf-8") as f:
            json.dump(report, f, indent=2)
            f.write("\n")

    print(render_markdown(report), end="")
    return 0


if __name__ == "__main__":
    sys.exit(main())
