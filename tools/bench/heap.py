#!/usr/bin/env python3
"""Map heap and RSS of a gaussian xengine driver process (PF0-C, pass 0).

Report-only: never fails on a measured number. Standard library only; runnable
under `python3 -I`.

  python3 -I tools/bench/heap.py --decks DIR [--seats 2] [--games 50] [--json OUT]

Measurements:
  1. Builds `cargo build --profile fast -p gx-bench --bin xengine` with
     `CARGO_PROFILE_FAST_DEBUG=line-tables-only` (`nice -n 19`,
     the job budget (`tools/lib/jobs.sh`), foreground) and pins the binary into the scratch
     directory keyed by SHA-256.
  2. `valgrind --tool=dhat` of `--games 0` and `--games 50`: total bytes and
     blocks, bytes and blocks live at the global peak (`t-gmax`) and at exit
     (`t-end`), top 20 peak allocation sites folded by their first gaussian
     frame (crate and function), the 0-to-50-game difference (separating core
     engine crates from driver-side per-game allocations), and a breakdown of
     the parts named in the design (`MEMO_LOWERED`, `Pool.lowered`, verdicts,
     legalities, the two maps, `Names`, linked book) plus lowered card count
     and bytes per card.
  3. `valgrind --tool=massif --pages-as-heap=no` at `--games 0`, parsed via
     `ms_print`, as a cross-check of the peak heap snapshot.
  4. `/usr/bin/time -f %M` peak RSS at `--games 0` (five runs, median, pinned
     with `taskset`, under flock and quiet-box load check `load1 / nproc <= 0.1`)
     beside the heap peak and the RSS-to-heap gap.
  5. Rust-side sizes of `Lowered`, `Card`, and `Decision` via
     `cargo +<nightly> rustc ... -- -Zprint-type-sizes` when a nightly
     toolchain is already installed locally (never installs a toolchain and
     never edits `rust-toolchain.toml`); otherwise reports "not measured".

Missing `valgrind` prints a loud SKIP for DHAT and massif and exits 0.
Scratch files live under the workspace (`target/bench-scratch/heap` or
`GX_BENCH_SCRATCH`), never `/tmp`.
"""

import argparse
import contextlib
import fcntl
import hashlib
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

DEFAULT_SCRATCH = os.path.join(ROOT, "target", "bench-scratch", "heap")
DEFAULT_LOCK = os.path.join(os.path.expanduser("~"), ".cache", "gx-perf-quiet.lock")
DEFAULT_REPEATS = 5
DEFAULT_GAMES = 50
DEFAULT_SEATS = 2
DEFAULT_TOP = 20
DEFAULT_VALGRIND_TIMEOUT = 1200.0
DEFAULT_LOAD_TIMEOUT = 600.0
DEFAULT_MAX_LOAD_PER_CORE = 0.1
DEFAULT_NUM_CALLERS = 64
SCHEMA = 1

# Core engine crates expected to allocate 0 bytes during game play.
CORE_CRATES = frozenset({"gx_state", "gx_prog", "gx_view", "gx_core"})

# Driver and edge crates whose per-game allocations are reported separately.
DRIVER_CRATES = frozenset({
    "xengine",
    "gx_bench",
    "gx_policy",
    "gx_oracle",
    "gx_blob",
    "gx_log",
    "gx_encode",
})

# Standard library / allocator basenames that must never be mistaken for repo files.
_STD_BASENAMES = frozenset({
    "alloc.rs", "arc.rs", "borrow.rs", "boxed.rs", "char.rs", "collections.rs",
    "convert.rs", "env.rs", "fmt.rs", "fs.rs", "io.rs", "iterator.rs",
    "map.rs", "mem.rs", "mod.rs", "node.rs", "num.rs", "ops.rs", "option.rs",
    "os.rs", "panicking.rs", "path.rs", "process.rs", "ptr.rs", "raw_vec.rs",
    "result.rs", "rt.rs", "set.rs", "slice.rs", "spec_extend.rs",
    "spec_from_iter.rs", "spec_from_iter_nested.rs", "str.rs", "string.rs",
    "sync.rs", "sys.rs", "thread.rs", "unix.rs", "vec.rs", "entry.rs",
})

# Known source filenames to crate names for DWARF-inlined frames lacking crate prefix.
_FILE_TO_CRATE = {
    "xengine.rs": "xengine",
    "canon_adapter.rs": "xengine",
    "canon_state.rs": "xengine",
    "native.rs": "xengine",
    "self_check.rs": "xengine",
    "link.rs": "gx_bench",
    "names.rs": "gx_bench",
    "real.rs": "gx_bench",
    "real_cmdr.rs": "gx_bench",
    "playable.rs": "gx_bench",
    "standins.rs": "gx_bench",
    "lower.rs": "gx_front",
    "cache.rs": "gx_front",
    "ogram.rs": "gx_front",
    "inflate.rs": "gx_front",
    "json.rs": "gx_front",
    "census.rs": "gx_front",
    "sha256.rs": "gx_front",
    "ability.rs": "gx_front",
    "effects.rs": "gx_front",
    "statics.rs": "gx_front",
    "tokens.rs": "gx_front",
    "mech.rs": "gx_front",
    "families.rs": "gx_front",
    "class.rs": "gx_front",
    "proto.rs": "gx_front",
    "card.rs": "gx_ir",
    "cost.rs": "gx_ir",
    "effect.rs": "gx_ir",
    "filter.rs": "gx_ir",
    "keyword.rs": "gx_ir",
    "layout.rs": "gx_compile",
}

_ADDR_PREFIX_RE = re.compile(r"^0x[0-9a-fA-F]+:\s*")
_RUST_HASH_RE = re.compile(r"::h[0-9a-f]{16}\b")
_TRAIL_LOC_RE = re.compile(r"\s*\(([^()]+)\)\s*$")
_CRATE_RE = re.compile(r"^(?:<)?(gx_[a-z0-9_]+|xengine)::")
_MS_SNAP_COUNT_RE = re.compile(r"^\s*Number of snapshots:\s*(\d+)")
_MS_DETAILED_RE = re.compile(r"^\s*Detailed snapshots:\s*\[([^\]]*)\]")
_MS_PEAK_MARK_RE = re.compile(r"(\d+)\s*\(peak\)")
_MS_ROW_RE = re.compile(
    r"^\s*(\d+)\s+([\d,]+)\s+([\d,]+)\s+([\d,]+)\s+([\d,]+)\s+([\d,]+)\s*$"
)
_MS_TREE_RE = re.compile(
    r"^([| ]*->)\s*([\d.]+)%\s*\(([\d,]+)B\)\s*(.+?)\s*$"
)
_TYPE_HEADER_RE = re.compile(
    r"^print-type-size\s+type:\s+`([^`]+)`:\s+(\d+)\s+bytes,\s+alignment:\s+(\d+)\s+bytes"
)
_TYPE_FIELD_RE = re.compile(
    r"^print-type-size\s+(field|end padding|padding|discriminant|variant)\s*(.*?):\s+(\d+)\s+bytes"
)

# Ordered parts matching design section 2.2 (mutually exclusive at t-gmax).
PARTS_SPEC = [
    ("memo_lowered", "Memo copy of lowered cards (`MEMO_LOWERED`)"),
    ("pool_lowered", "`Pool.lowered` (lowered cards held by `Pool`)"),
    ("memo_verdicts", "Verdicts memo copy (`MEMO_VERDICTS`)"),
    ("pool_verdicts", "Verdicts in `Pool` (`Pool.verdicts`)"),
    ("source_index_memo", "Legalities `SourceIndex` static memo (`ogram::source_index`)"),
    ("pool_legal", "Legalities in `Pool` (`Pool.legal`)"),
    ("pool_maps", "The two maps in `Pool::load` (`by_id` + `by_name`)"),
    ("names_gunzip", "`Names::load` `faces.jsonl.gz` gunzip buffer"),
    ("names_read", "`Names::load` `faces.jsonl.gz` compressed read buffer"),
    ("names_maps", "`Names` tables (`Names::of` / `Names::insert`, post-gunzip)"),
    ("linked_book", "Linked book (`link::link` + `RealBook::of`, post-`Names`)"),
    ("other", "Other / release metadata & runtime overhead"),
]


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
    """Copy a built binary into scratch keyed by SHA-256."""
    digest = sha256_file(src)
    dst = os.path.join(scratch, f"{prefix}-{digest[:16]}")
    if not os.path.exists(dst) or sha256_file(dst) != digest:
        shutil.copy2(src, dst + ".part")
        os.replace(dst + ".part", dst)
    return dst, digest


def read_commit(root=ROOT):
    """Read HEAD commit from .git, falling back to git rev-parse."""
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


def read_release_profile(root=ROOT, debug=None, name="release"):
    """Describe a Cargo profile (default release) from Cargo.toml, plus any debug override.
    `fast` inherits release's keys and overrides lto and codegen-units."""
    try:
        with open(os.path.join(root, "Cargo.toml"), encoding="utf-8") as f:
            text = f.read()
    except OSError:
        text = ""
    keys = {}
    for sect in ("release", name):
        m = re.search(rf"^\[profile\.{sect}\]\n(.*?)(?:^\[|\Z)", text, re.S | re.M)
        keys.update(dict(re.findall(r'^([\w-]+)\s*=\s*"?([^"\n]+)"?', m.group(1), re.M)) if m else {})
    parts = []
    if keys.get("lto"):
        parts.append("no LTO" if keys["lto"] in ("false", "off") else f"{keys['lto']} LTO" if keys["lto"] != "true" else "LTO")
    if keys.get("codegen-units"):
        cu = keys["codegen-units"]
        parts.append(f"{cu} codegen unit" + ("" if cu == "1" else "s"))
    if debug:
        parts.append(f"CARGO_PROFILE_{name.upper()}_DEBUG={debug}")
    return name + (f" ({', '.join(parts)})" if parts else "")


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
            f"heap: waiting for quiet box (load1={l1:.2f}, nproc={nproc}, "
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


# ---------------------------------------------------------------------------
# Frame parsing and folding
# ---------------------------------------------------------------------------

def _strip_generics(sym):
    """Collapse nested `<...>` generic arguments for readable function labels."""
    out = []
    depth = 0
    for ch in sym:
        if ch == "<":
            depth += 1
        elif ch == ">":
            if depth > 0:
                depth -= 1
        elif depth == 0:
            out.append(ch)
    s = "".join(out)
    while s.endswith("::"):
        s = s[:-2]
    return s


def parse_dhat_frame(raw):
    """Parse one DHAT ftbl entry into `(symbol, location)`."""
    s = _ADDR_PREFIX_RE.sub("", raw.strip())
    loc = ""
    m = _TRAIL_LOC_RE.search(s)
    if m:
        loc = m.group(1).strip()
        s = s[: m.start()].strip()
    s = _RUST_HASH_RE.sub("", s)
    return s, loc


def _location_file(loc):
    """Extract source filename (without `:line`) from a frame location."""
    if not loc or loc.startswith("in "):
        return ""
    path = loc.rsplit(":", 1)[0] if ":" in loc else loc
    return os.path.basename(path)


def _is_std_location(loc):
    if not loc:
        return False
    if loc.startswith(("library/", "/rustc/", "/usr/", "in /lib", "in /usr/lib")):
        return True
    if "/cargo/registry/" in loc or "/rustlib/" in loc:
        return True
    return False


def classify_gaussian_frame(raw):
    """Return `(crate, function)` if `raw` is a gaussian frame, else `None`."""
    sym, loc = parse_dhat_frame(raw)
    if not sym or sym in ("[root]", "???", "(below main)"):
        return None
    if _is_std_location(loc):
        return None

    # Check outer symbol prefix (handling `<gx_crate::Type>::method`).
    m = _CRATE_RE.match(sym)
    if m:
        crate = m.group(1)
        clean = sym
        if clean.startswith("<") and ">::" in clean:
            head, tail = clean[1:].split(">::", 1)
            if " as " in head:
                head = head.split(" as ", 1)[0].strip()
            clean = f"{_strip_generics(head)}::{_strip_generics(tail)}"
        else:
            clean = _strip_generics(clean)
        return crate, clean

    # Reject standard library / runtime symbols regardless of location.
    outer = _strip_generics(sym).lstrip("<")
    if outer.startswith((
        "alloc::", "core::", "std::", "__rdl_", "_Unwind", "malloc", "calloc",
        "realloc", "free", "operator ", "__libc_", "_start", "rust_begin_unwind",
    )):
        return None

    # Inlined gaussian frame whose short DWARF name omits the crate prefix.
    fname = _location_file(loc)
    if not fname or not fname.endswith(".rs"):
        return None
    if fname in _STD_BASENAMES:
        return None
    crate = _FILE_TO_CRATE.get(fname)
    if crate is None:
        # Check if location path embeds a crate name like `crates/gx-front/...`.
        cm = re.search(r"crates/(gx-[a-z0-9-]+)", loc)
        if cm:
            crate = cm.group(1).replace("-", "_")
        else:
            return None
    short_fn = _strip_generics(sym)
    stem = fname[:-3]
    func = f"{crate}::{short_fn}" if stem == crate else f"{crate}::{stem}::{short_fn}"
    return crate, func


def first_gaussian_frame(frames):
    """Return `(crate, function)` of the innermost gaussian frame in `frames`.

    DHAT stores stacks innermost-first (`fs[0]` is the allocator leaf). Walking
    from `0` upward skips allocator/std frames and lands on the first gaussian
    crate and function responsible for the allocation.
    """
    for raw in frames:
        hit = classify_gaussian_frame(raw)
        if hit is not None:
            return hit
    # Fallback when no gaussian frame is present (e.g. libc/runtime init).
    for raw in frames:
        sym, _ = parse_dhat_frame(raw)
        if sym and sym != "[root]" and not sym.startswith(("malloc", "calloc", "realloc", "__rdl_")):
            return "(non-gaussian)", _strip_generics(sym)
    return "(non-gaussian)", "[root]"


# ---------------------------------------------------------------------------
# DHAT parsing, top-site folding, part attribution, 0-to-50 diff
# ---------------------------------------------------------------------------

def parse_dhat_doc(doc, top_n=DEFAULT_TOP):
    """Parse a loaded DHAT JSON document into summary metrics and folded sites."""
    ftbl = doc.get("ftbl") or []
    pps = doc.get("pps") or []

    total_bytes = 0
    total_blocks = 0
    peak_bytes = 0
    peak_blocks = 0
    end_bytes = 0
    end_blocks = 0

    by_site = {}
    for pp in pps:
        tb = int(pp.get("tb", 0))
        tbk = int(pp.get("tbk", 0))
        gb = int(pp.get("gb", 0))
        gbk = int(pp.get("gbk", 0))
        eb = int(pp.get("eb", 0))
        ebk = int(pp.get("ebk", 0))

        total_bytes += tb
        total_blocks += tbk
        peak_bytes += gb
        peak_blocks += gbk
        end_bytes += eb
        end_blocks += ebk

        frames = [ftbl[i] for i in pp.get("fs", []) if 0 <= i < len(ftbl)]
        key = first_gaussian_frame(frames)
        agg = by_site.get(key)
        if agg is None:
            agg = {
                "crate": key[0],
                "function": key[1],
                "peak_bytes": 0,
                "peak_blocks": 0,
                "total_bytes": 0,
                "total_blocks": 0,
                "end_bytes": 0,
                "end_blocks": 0,
                "pp_count": 0,
            }
            by_site[key] = agg
        agg["peak_bytes"] += gb
        agg["peak_blocks"] += gbk
        agg["total_bytes"] += tb
        agg["total_blocks"] += tbk
        agg["end_bytes"] += eb
        agg["end_blocks"] += ebk
        agg["pp_count"] += 1

    sites_all = sorted(
        by_site.values(),
        key=lambda r: (-r["peak_bytes"], -r["total_bytes"], r["crate"], r["function"]),
    )
    top_peak = []
    for row in sites_all:
        if row["peak_bytes"] <= 0:
            continue
        item = dict(row)
        item["peak_share"] = (row["peak_bytes"] / peak_bytes) if peak_bytes else 0.0
        top_peak.append(item)
        if len(top_peak) >= top_n:
            break

    return {
        "dhat_version": doc.get("dhatFileVersion"),
        "cmd": doc.get("cmd"),
        "te": doc.get("te"),
        "tg": doc.get("tg"),
        "pp_count": len(pps),
        "total_bytes": total_bytes,
        "total_blocks": total_blocks,
        "peak_bytes": peak_bytes,
        "peak_blocks": peak_blocks,
        "end_bytes": end_bytes,
        "end_blocks": end_blocks,
        "top_peak_sites": top_peak,
        "by_site": {f"{k[0]}::{k[1]}": v for k, v in by_site.items()},
    }


def _has_any(frames, needles):
    return any(n in f for f in frames for n in needles)


def classify_part(frames, end_bytes):
    """Classify one DHAT program point into one of the design's named parts.

    Returns a key from `PARTS_SPEC`. Ordering is chosen so every PP lands in
    exactly one bucket (no double-counting across rows).
    """
    # 1. Linked book (`link::link`, `assemble`, `RealBook::of`).
    if _has_any(frames, (
        "gx_bench::real_cmdr::link::link",
        "RealBook>::of",
        "RealBook::of",
        "assemble (link.rs:",
        "deck_facts (real.rs:",
    )):
        return "linked_book"

    # 2. Lowered cards (`lower::cached` -> memo clone vs Pool.lowered).
    if _has_any(frames, (
        "gx_front::lower::cached",
        "read_lowered_cache",
        "gx_front::lower::judge",
        "gx_front::lower::lower_face",
        "gx_front::lower::push_ability",
        "gx_front::census::Schema",
    )):
        is_clone = (
            end_bytes > 0
            or _has_any(frames, (
                "Lowered> as core::clone::Clone>::clone",
                "Lowered as core::clone::Clone>::clone",
                "clone (lower.rs:",
                "memo_put",
            ))
        )
        return "memo_lowered" if is_clone else "pool_lowered"

    # 3. Verdicts (`lower::verdicts` -> memo clone vs Pool.verdicts).
    if _has_any(frames, (
        "gx_front::lower::verdicts",
        "verdicts (lower.rs:",
        "parse_verdicts",
    )):
        is_clone = (
            not _has_any(frames, ("parse_verdicts",))
            and (
                end_bytes > 0
                or _has_any(frames, ("memo_put", "as core::clone::Clone>::clone"))
            )
        )
        return "memo_verdicts" if is_clone else "pool_verdicts"

    # 4. Legalities (`Release::source_index` static memo vs `Pool.legal`).
    if _has_any(frames, ("source_index",)):
        return "source_index_memo"
    if _has_any(frames, ("Release>::legalities", "Release::legalities", "legalities (ogram.rs:")):
        return "source_index_memo" if end_bytes > 0 else "pool_legal"

    # 5. Names (`Names::load` / `Names::of` / `Names::insert`).
    if _has_any(frames, ("Names::load", "Names::of", "Names::insert", "names.rs:")):
        if _has_any(frames, ("gx_front::inflate::gunzip", "inflate.rs:")):
            return "names_gunzip"
        if _has_any(frames, ("gx_front::ogram::read", "ogram.rs:143", "std::fs::read")):
            return "names_read"
        if _has_any(frames, ("Release>::open", "Release::open", "ogram.rs:194", "gx_front::json", "json.rs:")):
            return "other"
        return "names_maps"

    # 6. The two maps in `Pool::load` (`by_id` and `by_name`).
    if _has_any(frames, ("Pool::load", "load (link.rs:85)", "load (link.rs:86)", "link.rs:")):
        if _has_any(frames, ("Release>::open", "Release::open", "ogram.rs:")):
            return "other"
        return "pool_maps"

    return "other"


def attribute_parts(doc, lowered_cards=None):
    """Break a DHAT JSON document down into the parts named in design 2.2."""
    ftbl = doc.get("ftbl") or []
    pps = doc.get("pps") or []

    buckets = {
        key: {
            "key": key,
            "label": label,
            "peak_bytes": 0,
            "peak_blocks": 0,
            "end_bytes": 0,
            "end_blocks": 0,
            "total_bytes": 0,
            "total_blocks": 0,
        }
        for key, label in PARTS_SPEC
    }
    by_id_peak = 0
    by_name_peak = 0
    total_peak = 0

    for pp in pps:
        gb = int(pp.get("gb", 0))
        gbk = int(pp.get("gbk", 0))
        eb = int(pp.get("eb", 0))
        ebk = int(pp.get("ebk", 0))
        tb = int(pp.get("tb", 0))
        tbk = int(pp.get("tbk", 0))
        total_peak += gb

        frames = [ftbl[i] for i in pp.get("fs", []) if 0 <= i < len(ftbl)]
        part = classify_part(frames, eb)
        b = buckets[part]
        b["peak_bytes"] += gb
        b["peak_blocks"] += gbk
        b["end_bytes"] += eb
        b["end_blocks"] += ebk
        b["total_bytes"] += tb
        b["total_blocks"] += tbk

        if part == "pool_maps":
            if _has_any(frames, ("load (link.rs:85)", "by_id")):
                by_id_peak += gb
            elif _has_any(frames, ("load (link.rs:86)", "by_name")):
                by_name_peak += gb

    rows = []
    for key, _ in PARTS_SPEC:
        b = buckets[key]
        b["peak_share"] = (b["peak_bytes"] / total_peak) if total_peak else 0.0
        rows.append(b)

    memo_b = buckets["memo_lowered"]["peak_bytes"]
    pool_b = buckets["pool_lowered"]["peak_bytes"]
    both_b = memo_b + pool_b
    per_card = None
    if lowered_cards and lowered_cards > 0:
        per_card = {
            "lowered_cards": lowered_cards,
            "memo_lowered_bytes_per_card": memo_b / lowered_cards,
            "pool_lowered_bytes_per_card": pool_b / lowered_cards,
            "both_copies_bytes_per_card": both_b / lowered_cards,
            "memo_lowered_bytes": memo_b,
            "pool_lowered_bytes": pool_b,
            "both_copies_bytes": both_b,
        }

    return {
        "total_peak_bytes": total_peak,
        "parts": rows,
        "pool_maps_split": {
            "by_id_peak_bytes": by_id_peak,
            "by_name_peak_bytes": by_name_peak,
        },
        "per_card": per_card,
    }


def diff_dhat_runs(parsed_0, parsed_n, games=DEFAULT_GAMES):
    """Compute the difference between a 0-game and N-game DHAT profile.

    Separates core engine crates (expected 0 bytes) from driver-side per-game
    allocations (e.g. `seat_decks` Vec, `start_buf`, digest `String`).
    """
    summary = {
        "games": games,
        "total_bytes_0": parsed_0["total_bytes"],
        "total_bytes_n": parsed_n["total_bytes"],
        "delta_total_bytes": parsed_n["total_bytes"] - parsed_0["total_bytes"],
        "delta_total_bytes_per_game": (
            (parsed_n["total_bytes"] - parsed_0["total_bytes"]) / games if games else 0.0
        ),
        "total_blocks_0": parsed_0["total_blocks"],
        "total_blocks_n": parsed_n["total_blocks"],
        "delta_total_blocks": parsed_n["total_blocks"] - parsed_0["total_blocks"],
        "peak_bytes_0": parsed_0["peak_bytes"],
        "peak_bytes_n": parsed_n["peak_bytes"],
        "delta_peak_bytes": parsed_n["peak_bytes"] - parsed_0["peak_bytes"],
        "peak_blocks_0": parsed_0["peak_blocks"],
        "peak_blocks_n": parsed_n["peak_blocks"],
        "delta_peak_blocks": parsed_n["peak_blocks"] - parsed_0["peak_blocks"],
        "end_bytes_0": parsed_0["end_bytes"],
        "end_bytes_n": parsed_n["end_bytes"],
        "delta_end_bytes": parsed_n["end_bytes"] - parsed_0["end_bytes"],
    }

    sites_0 = parsed_0.get("by_site") or {}
    sites_n = parsed_n.get("by_site") or {}
    all_keys = sorted(set(sites_0.keys()) | set(sites_n.keys()))

    engine_sites = []
    driver_sites = []
    other_sites = []

    for k in all_keys:
        s0 = sites_0.get(k) or {}
        sn = sites_n.get(k) or {}
        dtb = int(sn.get("total_bytes", 0)) - int(s0.get("total_bytes", 0))
        dtbk = int(sn.get("total_blocks", 0)) - int(s0.get("total_blocks", 0))
        dgb = int(sn.get("peak_bytes", 0)) - int(s0.get("peak_bytes", 0))
        if dtb == 0 and dtbk == 0 and dgb == 0:
            continue
        crate = sn.get("crate") or s0.get("crate") or "(unknown)"
        func = sn.get("function") or s0.get("function") or k
        row = {
            "crate": crate,
            "function": func,
            "delta_total_bytes": dtb,
            "delta_total_bytes_per_game": (dtb / games) if games else 0.0,
            "delta_total_blocks": dtbk,
            "delta_peak_bytes": dgb,
        }
        if crate in CORE_CRATES:
            engine_sites.append(row)
        elif crate in DRIVER_CRATES:
            driver_sites.append(row)
        else:
            other_sites.append(row)

    key_sort = lambda r: (-abs(r["delta_total_bytes"]), -abs(r["delta_peak_bytes"]), r["function"])
    engine_sites.sort(key=key_sort)
    driver_sites.sort(key=key_sort)
    other_sites.sort(key=key_sort)

    return {
        "summary": summary,
        "engine_delta_total_bytes": sum(r["delta_total_bytes"] for r in engine_sites),
        "engine_delta_peak_bytes": sum(r["delta_peak_bytes"] for r in engine_sites),
        "engine_sites": engine_sites,
        "driver_delta_total_bytes": sum(r["delta_total_bytes"] for r in driver_sites),
        "driver_delta_peak_bytes": sum(r["delta_peak_bytes"] for r in driver_sites),
        "driver_sites": driver_sites,
        "other_delta_total_bytes": sum(r["delta_total_bytes"] for r in other_sites),
        "other_sites": other_sites,
    }


# ---------------------------------------------------------------------------
# Massif / ms_print parsing
# ---------------------------------------------------------------------------

def parse_ms_print(text, max_tree_lines=12):
    """Parse `ms_print` output and extract the peak snapshot and its top tree."""
    snapshot_count = None
    peak_snap_num = None
    rows = {}
    peak_tree = []

    lines = text.splitlines()
    for line in lines:
        if snapshot_count is None:
            m = _MS_SNAP_COUNT_RE.match(line)
            if m:
                snapshot_count = int(m.group(1))
        if peak_snap_num is None:
            m = _MS_DETAILED_RE.match(line)
            if m:
                pm = _MS_PEAK_MARK_RE.search(m.group(1))
                if pm:
                    peak_snap_num = int(pm.group(1))

    # Walk snapshot rows and capture detailed trees (for peak or fallback max row).
    trees_by_snap = {}
    i = 0
    while i < len(lines):
        m = _MS_ROW_RE.match(lines[i])
        if m:
            n = int(m.group(1))
            row = {
                "snapshot": n,
                "time_i": int(m.group(2).replace(",", "")),
                "total_bytes": int(m.group(3).replace(",", "")),
                "useful_heap_bytes": int(m.group(4).replace(",", "")),
                "extra_heap_bytes": int(m.group(5).replace(",", "")),
                "stacks_bytes": int(m.group(6).replace(",", "")),
            }
            rows[n] = row
            tree = []
            j = i + 1
            while j < len(lines) and not lines[j].startswith("---") and not _MS_ROW_RE.match(lines[j]):
                tm = _MS_TREE_RE.match(lines[j])
                if tm:
                    depth = len(tm.group(1))
                    if depth <= 4 and len(tree) < max_tree_lines:
                        tree.append({
                            "depth": depth,
                            "pct": float(tm.group(2)),
                            "bytes": int(tm.group(3).replace(",", "")),
                            "frame": tm.group(4),
                        })
                j += 1
            if tree:
                trees_by_snap[n] = tree
        i += 1

    if not rows:
        return None

    if peak_snap_num is None or peak_snap_num not in rows:
        peak_row = max(rows.values(), key=lambda r: (r["total_bytes"], r["useful_heap_bytes"]))
        peak_snap_num = peak_row["snapshot"]
    else:
        peak_row = rows[peak_snap_num]
    peak_tree = trees_by_snap.get(peak_snap_num, [])

    max_useful = max(r["useful_heap_bytes"] for r in rows.values())
    max_total = max(r["total_bytes"] for r in rows.values())

    return {
        "snapshot_count": snapshot_count if snapshot_count is not None else len(rows),
        "peak_snapshot": peak_snap_num,
        "time_i": peak_row["time_i"],
        "total_bytes": peak_row["total_bytes"],
        "useful_heap_bytes": peak_row["useful_heap_bytes"],
        "extra_heap_bytes": peak_row["extra_heap_bytes"],
        "stacks_bytes": peak_row["stacks_bytes"],
        "max_useful_heap_bytes": max_useful,
        "max_total_bytes": max_total,
        "top_tree": peak_tree,
    }


# ---------------------------------------------------------------------------
# /usr/bin/time -f %M parsing
# ---------------------------------------------------------------------------

def parse_rss_kb(text):
    """Parse `/usr/bin/time -f %M` output (peak RSS in KiB)."""
    lines = [l.strip() for l in text.splitlines() if l.strip()]
    if not lines:
        return None
    try:
        return int(float(lines[-1].split()[0]))
    except ValueError:
        return None


# ---------------------------------------------------------------------------
# Lowered cache card count
# ---------------------------------------------------------------------------

def count_lowered_cache_file(path):
    """Count lowered cards in a `lowered-*.jsonl` file (header or line count)."""
    if not path or not os.path.isfile(path):
        return None
    size = os.path.getsize(path)
    with open(path, "rb") as f:
        first = f.readline()
        header_lines = None
        if first.startswith(b"gx-cache "):
            parts = first.decode("utf-8", errors="replace").strip().split()
            if len(parts) >= 3 and parts[2].isdigit():
                header_lines = int(parts[2])
        body_lines = 0
        for line in f:
            if line.strip():
                body_lines += 1
    if not first.startswith(b"gx-cache ") and first.strip():
        body_lines += 1
    return {
        "path": path,
        "file_name": os.path.basename(path),
        "file_size_bytes": size,
        "lowered_cards": header_lines if header_lines is not None else body_lines,
        "body_lines": body_lines,
    }


def detect_lowered_cache(xengine_bin, decks, seats, rel_dir, oracle_dir=None, dhat_doc=None):
    """Find which `lowered-*.jsonl` file `xengine` reads and count its cards."""
    strace = tool_path("strace")
    if strace and xengine_bin and decks:
        env = dict(os.environ)
        if oracle_dir:
            env["GX_ORACLE_DIR"] = oracle_dir
        cmd = [
            strace, "-e", "trace=openat",
            xengine_bin, "--seats", str(seats), "--decks", decks, "--games", "0",
        ]
        try:
            p = subprocess.run(cmd, cwd=ROOT, env=env, capture_output=True, text=True, timeout=120)
            for line in p.stderr.splitlines():
                m = re.search(r'"([^"]*lowered-[0-9a-f]+\.jsonl)"', line)
                if m and os.path.isfile(m.group(1)):
                    return count_lowered_cache_file(os.path.realpath(m.group(1)))
        except (OSError, subprocess.TimeoutExpired):
            pass

    if not rel_dir or not os.path.isdir(rel_dir):
        return None
    # The folder is shared: the cache's own eviction (`gx-front` `lower::evict`)
    # or another job may delete a file at any moment, so stat each file once and
    # skip one that vanished, for its size and its time alike.
    candidates = []
    for name in sorted(os.listdir(rel_dir)):
        if not (name.startswith("lowered-") and name.endswith(".jsonl")):
            continue
        path = os.path.join(rel_dir, name)
        try:
            st = os.stat(path)
        except OSError:
            continue
        candidates.append((path, st.st_size, st.st_mtime))
    if not candidates:
        return None
    # Match exact file size against DHAT's `std::fs::read` inside `read_lowered_cache`.
    if dhat_doc:
        ftbl = dhat_doc.get("ftbl") or []
        read_sizes = set()
        for pp in dhat_doc.get("pps") or []:
            fs = [ftbl[i] for i in pp.get("fs", []) if 0 <= i < len(ftbl)]
            if _has_any(fs, ("read_lowered_cache", "gx_front::lower::cached")) and _has_any(fs, ("std::fs::read",)):
                read_sizes.add(int(pp.get("tb", 0)))
        for path, size, _ in candidates:
            if size in read_sizes or (size + 1) in read_sizes:
                info = _count_or_none(path)
                if info:
                    return info
    for path, _, _ in sorted(candidates, key=lambda c: c[2], reverse=True):
        info = _count_or_none(path)
        if info:
            return info
    return None


def _count_or_none(path):
    """`count_lowered_cache_file`, or None when the file vanishes mid-read."""
    try:
        return count_lowered_cache_file(path)
    except OSError:
        return None


# ---------------------------------------------------------------------------
# Nightly -Zprint-type-sizes parsing and runner
# ---------------------------------------------------------------------------

def parse_print_type_sizes(text, wanted):
    """Parse `rustc -Zprint-type-sizes` output for the `wanted` type names."""
    found = {}
    wanted_set = set(wanted)
    cur = None
    for raw in text.splitlines():
        hm = _TYPE_HEADER_RE.match(raw)
        if hm:
            tname, size_b, align_b = hm.group(1), int(hm.group(2)), int(hm.group(3))
            if tname in wanted_set and tname not in found:
                cur = {
                    "type": tname,
                    "size_bytes": size_b,
                    "alignment_bytes": align_b,
                    "end_padding_bytes": 0,
                    "fields": [],
                }
                found[tname] = cur
            else:
                cur = None
            continue
        if cur is not None:
            fm = _TYPE_FIELD_RE.match(raw)
            if fm:
                kind, detail, nbytes = fm.group(1), fm.group(2).strip().strip("`"), int(fm.group(3))
                if kind == "end padding":
                    cur["end_padding_bytes"] = nbytes
                elif kind == "field":
                    cur["fields"].append({"name": detail, "bytes": nbytes})
            elif not raw.startswith("print-type-size"):
                cur = None
    return found


def find_local_nightly():
    """Return an already-installed nightly toolchain name, or None. Never installs."""
    rustup = tool_path("rustup")
    if not rustup:
        return None
    try:
        p = subprocess.run([rustup, "toolchain", "list"], capture_output=True, text=True, timeout=15)
    except (OSError, subprocess.TimeoutExpired):
        return None
    if p.returncode != 0:
        return None
    nightlies = []
    for line in p.stdout.splitlines():
        name = line.strip().split()[0] if line.strip() else ""
        if name == "nightly" or name.startswith("nightly-"):
            nightlies.append(name)
    if not nightlies:
        return None
    if "nightly" in nightlies:
        return "nightly"
    return sorted(nightlies)[-1]


def measure_type_sizes(scratch):
    """Measure Rust-side sizes of Lowered, Card, Decision using a local nightly if present."""
    nightly = find_local_nightly()
    if not nightly:
        return {
            "measured": False,
            "status": "not measured",
            "reason": "no local nightly toolchain installed",
            "types": {},
        }
    cargo = tool_path("cargo")
    if not cargo:
        return {
            "measured": False,
            "status": "not measured",
            "reason": "cargo not found",
            "types": {},
        }
    ts_dir = os.path.join(scratch, "type-sizes")
    if os.path.isdir(ts_dir):
        shutil.rmtree(ts_dir, ignore_errors=True)

    targets = [
        ("gx-ir", "card::Card", "Card"),
        ("gx-front", "lower::Lowered", "Lowered"),
        ("gx-core", "control::Decision", "Decision"),
    ]
    results = {}
    errors = []
    env = cargo_env()
    for pkg, rust_name, short_name in targets:
        cmd = [
            "nice", "-n", "19", cargo, f"+{nightly}", "rustc",
            "--ignore-rust-version",
            "--target-dir", ts_dir,
            "-p", pkg, "--lib", "--", "-Zprint-type-sizes",
        ]
        try:
            p = subprocess.run(cmd, cwd=ROOT, env=env, capture_output=True, text=True, timeout=300)
        except (OSError, subprocess.TimeoutExpired) as exc:
            errors.append(f"{pkg}: {exc}")
            continue
        combined = (p.stdout or "") + "\n" + (p.stderr or "")
        if p.returncode != 0:
            errors.append(f"{pkg}: rustc exited {p.returncode}")
            continue
        parsed = parse_print_type_sizes(combined, [rust_name])
        if rust_name in parsed:
            entry = parsed[rust_name]
            entry["crate"] = pkg
            results[short_name] = entry
        else:
            errors.append(f"{pkg}: {rust_name} not found in -Zprint-type-sizes output")

    if not results:
        return {
            "measured": False,
            "status": "not measured",
            "toolchain": nightly,
            "reason": "; ".join(errors) or "no types parsed",
            "types": {},
        }
    return {
        "measured": True,
        "status": "measured",
        "toolchain": nightly,
        "rustc": first_line([cargo, f"+{nightly}", "rustc", "--version"]),
        "errors": errors,
        "types": results,
    }


# ---------------------------------------------------------------------------
# Subprocess runners: build, DHAT, massif, RSS
# ---------------------------------------------------------------------------

def build_xengine(scratch, skip_build=False):
    """Build xengine in the fast profile with line-tables-only and pin the binary in scratch."""
    src = os.path.join(ROOT, "target", "fast", "xengine")
    if not skip_build:
        cargo = tool_path("cargo")
        if not cargo:
            raise RuntimeError("cargo not found on PATH or in ~/.cargo/bin")
        print(
            "heap: building xengine (fast profile + CARGO_PROFILE_FAST_DEBUG=line-tables-only, nice -n 19)...",
            file=sys.stderr,
            flush=True,
        )
        cmd = ["nice", "-n", "19", cargo, "build", "--profile", "fast", "-p", "gx-bench", "--bin", "xengine"]
        p = subprocess.run(
            cmd,
            cwd=ROOT,
            env=cargo_env({"CARGO_PROFILE_FAST_DEBUG": "line-tables-only"}),
            capture_output=True,
            text=True,
        )
        if p.returncode != 0:
            raise RuntimeError(f"xengine build failed:\n{p.stderr[-2000:]}")
    if not os.path.isfile(src):
        raise RuntimeError(f"xengine binary not found at {src}")
    pinned, digest = pin_binary(src, scratch, "xengine-heap")
    return {
        "name": "fast+line-tables-only",
        "profile": read_release_profile(ROOT, debug="line-tables-only", name="fast"),
        "path": pinned,
        "sha256": digest,
        "size_bytes": os.path.getsize(pinned),
    }


def run_dhat(xengine_bin, decks, seats, games, scratch, valgrind_bin, timeout_s, oracle_dir=None, top_n=DEFAULT_TOP):
    """Run `valgrind --tool=dhat` at `--games G` and parse `dhat.out`."""
    out_file = os.path.join(scratch, f"dhat-g{games}.out")
    if os.path.exists(out_file):
        os.remove(out_file)
    env = dict(os.environ)
    if oracle_dir:
        env["GX_ORACLE_DIR"] = oracle_dir
    cmd = [
        valgrind_bin,
        "--tool=dhat",
        f"--num-callers={DEFAULT_NUM_CALLERS}",
        f"--dhat-out-file={out_file}",
        xengine_bin,
        "--seats", str(seats),
        "--decks", decks,
        "--games", str(games),
    ]
    print(f"heap: running DHAT --games {games} (cap {int(timeout_s)}s)...", file=sys.stderr, flush=True)
    t0 = time.monotonic()
    try:
        p = subprocess.run(cmd, cwd=ROOT, env=env, capture_output=True, text=True, timeout=timeout_s)
    except subprocess.TimeoutExpired:
        return {
            "skipped": False,
            "timed_out": True,
            "timeout_s": timeout_s,
            "wall_s": round(time.monotonic() - t0, 2),
            "games": games,
        }
    wall_s = round(time.monotonic() - t0, 2)
    if p.returncode != 0:
        return {
            "skipped": False,
            "timed_out": False,
            "error": f"valgrind DHAT exited {p.returncode}: {(p.stderr or '')[-500:]}",
            "wall_s": wall_s,
            "games": games,
        }
    if not os.path.isfile(out_file):
        return {
            "skipped": False,
            "timed_out": False,
            "error": f"DHAT output file missing: {out_file}",
            "wall_s": wall_s,
            "games": games,
        }
    with open(out_file, encoding="utf-8") as f:
        doc = json.load(f)
    parsed = parse_dhat_doc(doc, top_n=top_n)
    parsed.update({
        "skipped": False,
        "timed_out": False,
        "error": None,
        "wall_s": wall_s,
        "games": games,
        "out_file": out_file,
    })
    return parsed, doc


def run_massif(xengine_bin, decks, seats, scratch, valgrind_bin, ms_print_bin, timeout_s, oracle_dir=None):
    """Run `valgrind --tool=massif --pages-as-heap=no` at `--games 0` and parse via `ms_print`."""
    out_file = os.path.join(scratch, "massif-g0.out")
    if os.path.exists(out_file):
        os.remove(out_file)
    env = dict(os.environ)
    if oracle_dir:
        env["GX_ORACLE_DIR"] = oracle_dir
    cmd = [
        valgrind_bin,
        "--tool=massif",
        "--pages-as-heap=no",
        "--depth=50",
        f"--massif-out-file={out_file}",
        xengine_bin,
        "--seats", str(seats),
        "--decks", decks,
        "--games", "0",
    ]
    print(f"heap: running massif --games 0 (cap {int(timeout_s)}s)...", file=sys.stderr, flush=True)
    t0 = time.monotonic()
    try:
        p = subprocess.run(cmd, cwd=ROOT, env=env, capture_output=True, text=True, timeout=timeout_s)
    except subprocess.TimeoutExpired:
        return {
            "skipped": False,
            "timed_out": True,
            "timeout_s": timeout_s,
            "wall_s": round(time.monotonic() - t0, 2),
        }
    wall_s = round(time.monotonic() - t0, 2)
    if p.returncode != 0:
        return {
            "skipped": False,
            "timed_out": False,
            "error": f"valgrind massif exited {p.returncode}: {(p.stderr or '')[-500:]}",
            "wall_s": wall_s,
        }
    mp = subprocess.run([ms_print_bin, out_file], cwd=ROOT, capture_output=True, text=True, timeout=120)
    if mp.returncode != 0:
        return {
            "skipped": False,
            "timed_out": False,
            "error": f"ms_print exited {mp.returncode}: {(mp.stderr or '')[-500:]}",
            "wall_s": wall_s,
        }
    parsed = parse_ms_print(mp.stdout)
    if not parsed:
        return {
            "skipped": False,
            "timed_out": False,
            "error": "failed to parse ms_print output",
            "wall_s": wall_s,
        }
    parsed.update({
        "skipped": False,
        "timed_out": False,
        "error": None,
        "wall_s": wall_s,
        "out_file": out_file,
    })
    return parsed


def run_rss_floor(
    xengine_bin, decks, seats, scratch, repeats, core, lock_path, max_load, load_timeout, oracle_dir=None
):
    """Run `/usr/bin/time -f %M` five times at `--games 0` under quiet lock and taskset."""
    time_bin = "/usr/bin/time" if os.path.isfile("/usr/bin/time") else tool_path("time")
    if not time_bin:
        return {"skipped": True, "reason": "/usr/bin/time not found"}
    taskset_bin = tool_path("taskset")
    env = dict(os.environ)
    if oracle_dir:
        env["GX_ORACLE_DIR"] = oracle_dir

    with quiet_lock(lock_path):
        q = wait_for_quiet(max_load_per_core=max_load, timeout_s=load_timeout)
        if not q["ok"]:
            reason = (
                f"box remained loaded after {q['waited_s']:.0f}s "
                f"(load1={q['load1']:.2f}, nproc={q['nproc']}, ratio={q['ratio']:.3f} > {max_load})"
            )
            print(f"heap: SKIP RSS floor ({reason})", file=sys.stderr, flush=True)
            return {"skipped": True, "reason": reason, "quiet_check": q}

        samples_kb = []
        for i in range(repeats):
            rss_file = os.path.join(scratch, f"rss-{i}.txt")
            cmd = [time_bin, "-f", "%M", "-o", rss_file]
            if taskset_bin:
                cmd += [taskset_bin, "-c", str(core)]
            cmd += [xengine_bin, "--seats", str(seats), "--decks", decks, "--games", "0"]
            p = subprocess.run(cmd, cwd=ROOT, env=env, capture_output=True, text=True, timeout=180)
            if p.returncode != 0:
                return {
                    "skipped": False,
                    "error": f"xengine RSS run {i} exited {p.returncode}: {(p.stderr or '')[-500:]}",
                    "quiet_check": q,
                }
            with open(rss_file, encoding="utf-8") as f:
                kb = parse_rss_kb(f.read())
            if kb is None:
                return {"skipped": False, "error": f"could not parse RSS from {rss_file}", "quiet_check": q}
            samples_kb.append(kb)

    med_kb = int(statistics.median(samples_kb))
    return {
        "skipped": False,
        "error": None,
        "quiet_check": q,
        "repeats": repeats,
        "pinned_core": core,
        "samples_kb": samples_kb,
        "median_kb": med_kb,
        "min_kb": min(samples_kb),
        "max_kb": max(samples_kb),
        "median_bytes": med_kb * 1024,
        "min_bytes": min(samples_kb) * 1024,
        "max_bytes": max(samples_kb) * 1024,
    }


# ---------------------------------------------------------------------------
# Markdown rendering
# ---------------------------------------------------------------------------

def _fmt_int(v):
    return "-" if v is None else f"{int(round(v)):,}"


def _fmt_mib(b):
    return "-" if b is None else f"{b / (1024 * 1024):.2f} MiB"


def _fmt_pct(v):
    return "-" if v is None else f"{100.0 * v:.2f}%"


def _fmt_signed_int(v):
    if v is None:
        return "-"
    iv = int(round(v))
    return f"+{iv:,}" if iv > 0 else f"{iv:,}"


def render_markdown(report):
    lines = []
    commit = report.get("commit", "unknown")
    build = report.get("build") or {}
    env = report.get("environment") or {}
    lc = report.get("lowered_cache") or {}

    lines.append("# Gaussian driver memory map (`xengine`)")
    lines.append("")
    lines.append(f"- Commit: `{commit}`")
    if build:
        lines.append(
            f"- Build: `{build.get('profile', build.get('name', 'unknown'))}`, "
            f"sha256 `{build.get('sha256', '')[:16]}` "
            f"(binary {_fmt_int(build.get('size_bytes'))} B / {_fmt_mib(build.get('size_bytes'))})"
        )
    lines.append(
        f"- Driver args: `--seats {report.get('seats')}`, `--games 0` and `--games {report.get('games')}`"
    )
    if lc.get("lowered_cards") is not None:
        lines.append(
            f"- Lowered cache: `{lc.get('file_name')}` — "
            f"{_fmt_int(lc.get('lowered_cards'))} lowered cards "
            f"({_fmt_int(lc.get('file_size_bytes'))} B on disk)"
        )
    if env.get("valgrind") or env.get("rustc"):
        lines.append(
            f"- Environment: `{env.get('rustc') or 'rustc unknown'}`, "
            f"`{env.get('valgrind') or 'valgrind absent'}`, "
            f"kernel `{env.get('kernel')}`, {env.get('nproc')} cores"
        )
    lines.append("")

    # Section 1: Peak heap vs RSS
    d0 = report.get("dhat_0") or {}
    m0 = report.get("massif_0") or {}
    rss = report.get("rss") or {}

    lines.append("## Peak heap and RSS (`--games 0`)")
    lines.append("")
    lines.append("| Metric | Bytes | MiB | Blocks / Notes |")
    lines.append("|---|---:|---:|---|")

    if rss.get("skipped"):
        lines.append(f"| Peak RSS (`/usr/bin/time -f %M`) | - | - | SKIP: {rss.get('reason')} |")
    elif rss.get("error"):
        lines.append(f"| Peak RSS (`/usr/bin/time -f %M`) | - | - | ERROR: {rss.get('error')} |")
    elif rss.get("median_bytes") is not None:
        lines.append(
            f"| Peak RSS (`/usr/bin/time -f %M`, median of {rss.get('repeats')}) | "
            f"{_fmt_int(rss['median_bytes'])} | {_fmt_mib(rss['median_bytes'])} | "
            f"range {_fmt_int(rss['min_kb'])}..{_fmt_int(rss['max_kb'])} KiB (core {rss.get('pinned_core')}) |"
        )

    if d0.get("skipped"):
        lines.append(f"| DHAT live at global peak (`t-gmax`) | - | - | SKIP: {d0.get('reason')} |")
    elif d0.get("timed_out"):
        lines.append(f"| DHAT live at global peak (`t-gmax`) | - | - | TIMED OUT ({d0.get('wall_s')} s) |")
    elif d0.get("error"):
        lines.append(f"| DHAT live at global peak (`t-gmax`) | - | - | ERROR: {d0.get('error')} |")
    elif d0.get("peak_bytes") is not None:
        lines.append(
            f"| DHAT live at global peak (`t-gmax`) | {_fmt_int(d0['peak_bytes'])} | "
            f"{_fmt_mib(d0['peak_bytes'])} | {_fmt_int(d0['peak_blocks'])} blocks ({d0.get('wall_s')} s) |"
        )
        lines.append(
            f"| DHAT total allocated (`--games 0`) | {_fmt_int(d0['total_bytes'])} | "
            f"{_fmt_mib(d0['total_bytes'])} | {_fmt_int(d0['total_blocks'])} blocks |"
        )
        lines.append(
            f"| DHAT live at process exit (`t-end`, static memos) | {_fmt_int(d0['end_bytes'])} | "
            f"{_fmt_mib(d0['end_bytes'])} | {_fmt_int(d0['end_blocks'])} blocks |"
        )

    if m0.get("skipped"):
        lines.append(f"| Massif peak (`useful-heap` / `total`) | - | - | SKIP: {m0.get('reason')} |")
    elif m0.get("timed_out"):
        lines.append(f"| Massif peak (`useful-heap` / `total`) | - | - | TIMED OUT ({m0.get('wall_s')} s) |")
    elif m0.get("error"):
        lines.append(f"| Massif peak (`useful-heap` / `total`) | - | - | ERROR: {m0.get('error')} |")
    elif m0.get("useful_heap_bytes") is not None:
        lines.append(
            f"| Massif peak `useful-heap` (snapshot #{m0['peak_snapshot']}) | "
            f"{_fmt_int(m0['useful_heap_bytes'])} | {_fmt_mib(m0['useful_heap_bytes'])} | "
            f"extra-heap {_fmt_int(m0['extra_heap_bytes'])} B, total {_fmt_mib(m0['total_bytes'])} ({m0.get('wall_s')} s) |"
        )

    if rss.get("median_bytes") is not None and d0.get("peak_bytes") is not None:
        gap = rss["median_bytes"] - d0["peak_bytes"]
        note = (
            "binary + stack + allocator overhead"
            if gap >= 0
            else "negative: demand-paged untouched `mmap` Vec capacity exceeds binary + stack + allocator overhead"
        )
        lines.append(
            f"| Gap (`RSS - DHAT t-gmax`) | {_fmt_signed_int(gap)} | "
            f"{gap / (1024 * 1024):+.2f} MiB | {note} |"
        )
    lines.append("")

    # Section 2: Named parts (design section 2.2)
    parts = report.get("parts")
    if parts:
        lines.append("## Heap breakdown by design part (`--games 0`)")
        lines.append("")
        lines.append("| Part | Live at `t-gmax` (B) | Share of `t-gmax` | Live at `t-end` (B) | Total allocated (B) |")
        lines.append("|---|---:|---:|---:|---:|")
        for row in parts.get("parts") or []:
            lines.append(
                f"| {row['label']} | {_fmt_int(row['peak_bytes'])} | {_fmt_pct(row['peak_share'])} | "
                f"{_fmt_int(row['end_bytes'])} | {_fmt_int(row['total_bytes'])} |"
            )
        lines.append("")
        msplit = parts.get("pool_maps_split") or {}
        if msplit.get("by_id_peak_bytes") or msplit.get("by_name_peak_bytes"):
            lines.append(
                f"Map split at `t-gmax`: `Pool.by_id` = {_fmt_int(msplit['by_id_peak_bytes'])} B, "
                f"`Pool.by_name` = {_fmt_int(msplit['by_name_peak_bytes'])} B."
            )
            lines.append("")
        pc = parts.get("per_card")
        if pc:
            lines.append(
                f"Lowered cards: **{_fmt_int(pc['lowered_cards'])}** — "
                f"`MEMO_LOWERED` **{pc['memo_lowered_bytes_per_card']:,.1f} B/card**, "
                f"`Pool.lowered` **{pc['pool_lowered_bytes_per_card']:,.1f} B/card**, "
                f"both copies **{pc['both_copies_bytes_per_card']:,.1f} B/card** "
                f"({_fmt_mib(pc['both_copies_bytes'])} total)."
            )
            lines.append("")

    # Section 3: Top 20 allocation sites at t-gmax folded by first gaussian frame
    top_sites = (d0.get("top_peak_sites") or []) if not d0.get("skipped") else []
    if top_sites:
        lines.append(f"## Top {len(top_sites)} allocation sites at `t-gmax` (folded by first gaussian frame)")
        lines.append("")
        lines.append("| # | Crate | Function | Live at `t-gmax` (B) | Share | Live blocks | Total alloc (B) |")
        lines.append("|---:|---|---|---:|---:|---:|---:|")
        for idx, row in enumerate(top_sites, 1):
            lines.append(
                f"| {idx} | `{row['crate']}` | `{row['function']}` | "
                f"{_fmt_int(row['peak_bytes'])} | {_fmt_pct(row['peak_share'])} | "
                f"{_fmt_int(row['peak_blocks'])} | {_fmt_int(row['total_bytes'])} |"
            )
        lines.append("")

    # Section 4: 0-to-50 games difference
    diff = report.get("diff_0_to_50")
    d50 = report.get("dhat_50") or {}
    if diff:
        s = diff["summary"]
        g = s["games"]
        lines.append(f"## 0-to-{g}-game DHAT difference")
        lines.append("")
        lines.append(f"| Metric | `--games 0` | `--games {g}` | Delta ({g} - 0) | Per game |")
        lines.append("|---|---:|---:|---:|---:|")
        lines.append(
            f"| Total allocated (B) | {_fmt_int(s['total_bytes_0'])} | {_fmt_int(s['total_bytes_n'])} | "
            f"{_fmt_signed_int(s['delta_total_bytes'])} | {s['delta_total_bytes_per_game']:+,.1f} |"
        )
        lines.append(
            f"| Total blocks | {_fmt_int(s['total_blocks_0'])} | {_fmt_int(s['total_blocks_n'])} | "
            f"{_fmt_signed_int(s['delta_total_blocks'])} | {s['delta_total_blocks'] / g:+,.2f} |"
            if g else f"| Total blocks | {_fmt_int(s['total_blocks_0'])} | {_fmt_int(s['total_blocks_n'])} | {_fmt_signed_int(s['delta_total_blocks'])} | - |"
        )
        lines.append(
            f"| Live at `t-gmax` (B) | {_fmt_int(s['peak_bytes_0'])} | {_fmt_int(s['peak_bytes_n'])} | "
            f"{_fmt_signed_int(s['delta_peak_bytes'])} | - |"
        )
        lines.append(
            f"| Live at `t-end` (B) | {_fmt_int(s['end_bytes_0'])} | {_fmt_int(s['end_bytes_n'])} | "
            f"{_fmt_signed_int(s['delta_end_bytes'])} | - |"
        )
        lines.append("")
        lines.append(
            f"- Core engine crates (`gx_state`, `gx_prog`, `gx_view`, `gx_core`) delta: "
            f"**{_fmt_signed_int(diff['engine_delta_total_bytes'])} B** total, "
            f"**{_fmt_signed_int(diff['engine_delta_peak_bytes'])} B** at `t-gmax`."
        )
        lines.append(
            f"- Driver-side delta (`xengine`, `gx_bench`, `gx_policy`, `gx_oracle`): "
            f"**{_fmt_signed_int(diff['driver_delta_total_bytes'])} B** total "
            f"({diff['driver_delta_total_bytes'] / g:+,.1f} B/game)."
            if g else f"- Driver-side delta: **{_fmt_signed_int(diff['driver_delta_total_bytes'])} B** total."
        )
        lines.append("")
        dsites = diff.get("driver_sites") or []
        if dsites:
            lines.append("### Driver-side per-game allocation sites (`delta != 0`)")
            lines.append("")
            lines.append("| Crate | Function | Delta total (B) | Per game (B) | Delta blocks | Delta `t-gmax` (B) |")
            lines.append("|---|---|---:|---:|---:|---:|")
            for row in dsites[:20]:
                lines.append(
                    f"| `{row['crate']}` | `{row['function']}` | "
                    f"{_fmt_signed_int(row['delta_total_bytes'])} | {row['delta_total_bytes_per_game']:+,.1f} | "
                    f"{_fmt_signed_int(row['delta_total_blocks'])} | {_fmt_signed_int(row['delta_peak_bytes'])} |"
                )
            lines.append("")
        esites = diff.get("engine_sites") or []
        if esites:
            lines.append("### Core engine non-zero delta sites")
            lines.append("")
            lines.append("| Crate | Function | Delta total (B) | Delta blocks | Delta `t-gmax` (B) |")
            lines.append("|---|---|---:|---:|---:|")
            for row in esites[:10]:
                lines.append(
                    f"| `{row['crate']}` | `{row['function']}` | "
                    f"{_fmt_signed_int(row['delta_total_bytes'])} | {_fmt_signed_int(row['delta_total_blocks'])} | "
                    f"{_fmt_signed_int(row['delta_peak_bytes'])} |"
                )
            lines.append("")
    elif d50.get("skipped") or d50.get("timed_out") or d50.get("error"):
        lines.append(f"## 0-to-{report.get('games')}-game DHAT difference")
        lines.append("")
        if d50.get("skipped"):
            lines.append(f"SKIP: {d50.get('reason')}")
        elif d50.get("timed_out"):
            lines.append(f"TIMED OUT after {d50.get('wall_s')} s")
        else:
            lines.append(f"ERROR: {d50.get('error')}")
        lines.append("")

    # Section 5: Massif peak snapshot tree
    if m0 and not m0.get("skipped") and not m0.get("timed_out") and not m0.get("error"):
        lines.append(f"## Massif peak snapshot cross-check (`--games 0`, snapshot #{m0['peak_snapshot']})")
        lines.append("")
        lines.append("| Snapshot | Time (i) | Useful heap (B) | Extra heap (B) | Total (B) | Stacks (B) |")
        lines.append("|---:|---:|---:|---:|---:|---:|")
        lines.append(
            f"| {m0['peak_snapshot']} / {m0['snapshot_count']} | {_fmt_int(m0['time_i'])} | "
            f"{_fmt_int(m0['useful_heap_bytes'])} | {_fmt_int(m0['extra_heap_bytes'])} | "
            f"{_fmt_int(m0['total_bytes'])} | {_fmt_int(m0['stacks_bytes'])} |"
        )
        lines.append("")
        if m0.get("top_tree"):
            lines.append("| Share | Bytes | Frame |")
            lines.append("|---:|---:|---|")
            for node in m0["top_tree"]:
                lines.append(f"| {node['pct']:.2f}% | {_fmt_int(node['bytes'])} | `{node['frame']}` |")
            lines.append("")

    # Section 6: Rust-side type sizes
    ts = report.get("type_sizes") or {}
    lines.append("## Rust-side struct sizes (`-Zprint-type-sizes`)")
    lines.append("")
    if not ts.get("measured"):
        reason = ts.get("reason")
        lines.append(f"not measured ({reason})" if reason else "not measured")
        lines.append("")
    else:
        lines.append(f"Toolchain: `{ts.get('rustc') or ts.get('toolchain')}`")
        lines.append("")
        lines.append("| Type | Crate | Size (B) | Align (B) | End padding (B) | Fields |")
        lines.append("|---|---|---:|---:|---:|---|")
        for short in ("Lowered", "Card", "Decision"):
            info = (ts.get("types") or {}).get(short)
            if not info:
                lines.append(f"| `{short}` | - | - | - | - | not measured |")
                continue
            fstr = ", ".join(f"`{f['name']}`: {f['bytes']}" for f in info.get("fields") or [])
            lines.append(
                f"| `{info['type']}` | `{info.get('crate', '')}` | "
                f"{_fmt_int(info['size_bytes'])} | {_fmt_int(info['alignment_bytes'])} | "
                f"{_fmt_int(info['end_padding_bytes'])} | {fstr} |"
            )
        lines.append("")

    return "\n".join(lines).rstrip() + "\n"


# ---------------------------------------------------------------------------
# Main CLI
# ---------------------------------------------------------------------------

def parse_args(argv):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--decks", help="directory with *.txt deck lists for xengine")
    ap.add_argument("--seats", type=int, default=DEFAULT_SEATS, help="seat count for xengine (default 2)")
    ap.add_argument("--games", type=int, default=DEFAULT_GAMES, help="second game count for DHAT diff (default 50)")
    ap.add_argument("--json", dest="json_out", help="write full JSON report to this path")
    ap.add_argument("--scratch", help="scratch directory under the workspace (never /tmp)")
    ap.add_argument("--oracle-dir", help="override GX_ORACLE_DIR")
    ap.add_argument("--no-build", action="store_true", help="reuse existing target/fast/xengine")
    ap.add_argument("--repeats", type=int, default=DEFAULT_REPEATS, help="RSS runs at --games 0 (default 5)")
    ap.add_argument("--core", type=int, default=None, help="CPU core for taskset pinning (default nproc - 1)")
    ap.add_argument("--lock", default=DEFAULT_LOCK, help="flock lockfile for timed RSS runs")
    ap.add_argument("--quiet-max-load", type=float, default=DEFAULT_MAX_LOAD_PER_CORE,
                    help="max load1/nproc before timed RSS runs (default 0.1)")
    ap.add_argument("--load-timeout", type=float, default=DEFAULT_LOAD_TIMEOUT,
                    help="seconds to wait for quiet box (default 600)")
    ap.add_argument("--valgrind-timeout", type=float, default=DEFAULT_VALGRIND_TIMEOUT,
                    help="per-run DHAT/massif timeout in seconds (default 1200)")
    ap.add_argument("--top", type=int, default=DEFAULT_TOP, help="top peak sites to show (default 20)")
    ap.add_argument("--skip-dhat", action="store_true", help="skip valgrind DHAT runs")
    ap.add_argument("--skip-massif", action="store_true", help="skip valgrind massif run")
    ap.add_argument("--skip-rss", action="store_true", help="skip /usr/bin/time RSS runs")
    ap.add_argument("--skip-type-sizes", action="store_true", help="skip nightly -Zprint-type-sizes")
    return ap.parse_args(argv)


def main(argv=None):
    args = parse_args(sys.argv[1:] if argv is None else argv)
    scratch = scratch_dir(args.scratch)
    rel_dir = resolve_oracle_dir(args.oracle_dir)
    core = args.core if args.core is not None else max(0, (os.cpu_count() or 1) - 1)

    valgrind_bin = tool_path("valgrind")
    ms_print_bin = tool_path("ms_print")

    report = {
        "schema": SCHEMA,
        "commit": read_commit(ROOT),
        "decks": os.path.abspath(args.decks) if args.decks else None,
        "seats": args.seats,
        "games": args.games,
        "oracle_dir": rel_dir,
        "environment": {
            "rustc": first_line([tool_path("rustc") or "rustc", "--version"]),
            "valgrind": first_line([valgrind_bin, "--version"]) if valgrind_bin else None,
            "kernel": platform.release(),
            "machine": platform.machine(),
            "nproc": os.cpu_count(),
            "pinned_core": core,
        },
        "build": None,
        "lowered_cache": None,
        "rss": None,
        "dhat_0": None,
        "dhat_50": None,
        "parts": None,
        "diff_0_to_50": None,
        "massif_0": None,
        "type_sizes": None,
    }

    if args.decks:
        build = build_xengine(scratch, skip_build=args.no_build)
        report["build"] = build
        xe_bin = build["path"]

        if not args.skip_rss:
            report["rss"] = run_rss_floor(
                xe_bin, args.decks, args.seats, scratch,
                repeats=args.repeats,
                core=core,
                lock_path=args.lock,
                max_load=args.quiet_max_load,
                load_timeout=args.load_timeout,
                oracle_dir=args.oracle_dir,
            )
        else:
            report["rss"] = {"skipped": True, "reason": "skipped by flag"}

        d0_doc = None
        if args.skip_dhat:
            skip_rec = {"skipped": True, "reason": "skipped by flag"}
            report["dhat_0"] = skip_rec
            report["dhat_50"] = skip_rec
        elif not valgrind_bin:
            reason = "valgrind not found on PATH"
            print(f"heap: SKIP valgrind DHAT ({reason})", file=sys.stderr, flush=True)
            skip_rec = {"skipped": True, "reason": reason}
            report["dhat_0"] = skip_rec
            report["dhat_50"] = skip_rec
        else:
            res0 = run_dhat(
                xe_bin, args.decks, args.seats, 0, scratch,
                valgrind_bin, args.valgrind_timeout, oracle_dir=args.oracle_dir, top_n=args.top,
            )
            if isinstance(res0, tuple):
                d0_parsed, d0_doc = res0
                report["dhat_0"] = d0_parsed
            else:
                report["dhat_0"] = res0

            res_n = run_dhat(
                xe_bin, args.decks, args.seats, args.games, scratch,
                valgrind_bin, args.valgrind_timeout, oracle_dir=args.oracle_dir, top_n=args.top,
            )
            if isinstance(res_n, tuple):
                dn_parsed, _ = res_n
                report["dhat_50"] = dn_parsed
            else:
                report["dhat_50"] = res_n

            if d0_doc is not None:
                lc = detect_lowered_cache(
                    xe_bin, args.decks, args.seats, rel_dir,
                    oracle_dir=args.oracle_dir, dhat_doc=d0_doc,
                )
                report["lowered_cache"] = lc
                n_cards = lc["lowered_cards"] if lc else None
                report["parts"] = attribute_parts(d0_doc, lowered_cards=n_cards)

            if (
                isinstance(report["dhat_0"], dict)
                and not report["dhat_0"].get("skipped")
                and not report["dhat_0"].get("timed_out")
                and not report["dhat_0"].get("error")
                and isinstance(report["dhat_50"], dict)
                and not report["dhat_50"].get("skipped")
                and not report["dhat_50"].get("timed_out")
                and not report["dhat_50"].get("error")
            ):
                report["diff_0_to_50"] = diff_dhat_runs(report["dhat_0"], report["dhat_50"], games=args.games)

        if args.skip_massif:
            report["massif_0"] = {"skipped": True, "reason": "skipped by flag"}
        elif not valgrind_bin or not ms_print_bin:
            missing = "valgrind" if not valgrind_bin else "ms_print"
            reason = f"{missing} not found on PATH"
            print(f"heap: SKIP valgrind massif ({reason})", file=sys.stderr, flush=True)
            report["massif_0"] = {"skipped": True, "reason": reason}
        else:
            report["massif_0"] = run_massif(
                xe_bin, args.decks, args.seats, scratch,
                valgrind_bin, ms_print_bin, args.valgrind_timeout, oracle_dir=args.oracle_dir,
            )

        if report["lowered_cache"] is None:
            report["lowered_cache"] = detect_lowered_cache(
                xe_bin, args.decks, args.seats, rel_dir, oracle_dir=args.oracle_dir,
            )

    if args.skip_type_sizes:
        report["type_sizes"] = {"measured": False, "status": "not measured", "reason": "skipped by flag", "types": {}}
    else:
        report["type_sizes"] = measure_type_sizes(scratch)

    # Strip internal `by_site` maps from JSON output to keep it concise? Keep summary + top sites + diff.
    json_report = dict(report)
    for k in ("dhat_0", "dhat_50"):
        if isinstance(json_report.get(k), dict) and "by_site" in json_report[k]:
            copy_d = dict(json_report[k])
            copy_d.pop("by_site", None)
            json_report[k] = copy_d

    if args.json_out:
        parent = os.path.dirname(os.path.abspath(args.json_out))
        if parent:
            os.makedirs(parent, exist_ok=True)
        with open(args.json_out, "w", encoding="utf-8") as f:
            json.dump(json_report, f, indent=2)
            f.write("\n")

    print(render_markdown(report), end="")
    return 0


if __name__ == "__main__":
    sys.exit(main())
