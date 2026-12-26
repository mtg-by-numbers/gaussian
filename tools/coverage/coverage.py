#!/usr/bin/env python3
"""Line coverage of the engine over the scenario corpus and sample games.

  python3 -I tools/coverage/coverage.py measure [--out DIR] [--inputs FILE] [--only NAME]
  python3 -I tools/coverage/coverage.py report [--out DIR] [--crate NAME] [--html]
  python3 -I tools/coverage/coverage.py ever [--out DIR] [--ever IN] [--ever-out OUT]
  python3 -I tools/coverage/coverage.py ratchet --base-ever FILE [--out DIR]
  python3 -I tools/coverage/coverage.py mutants --missed FILE [--lcov FILE]
  python3 -I tools/coverage/coverage.py row --summary FILE [--data FILE]
  python3 -I tools/coverage/coverage.py page [--data FILE] [--page FILE] [--img-dir DIR]
  python3 -I tools/coverage/coverage.py --check [--data FILE] [--page FILE] [--img-dir DIR]

Builds the instrumented engine drivers once under target/coverage/build/, runs each
input from inputs.toml, merges profraw files into one .profdata per input plus an
all-inputs .profdata, deletes raw profiles, exports LCOV, and writes a compact,
deterministic summary.json per commit.
"""

import argparse
import json
import os
import posixpath
import shutil
import subprocess
import sys
import time
import tomllib
import zlib
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools" / "lib"))
from jobs import job_budget  # noqa: E402
DEFAULT_INPUTS = ROOT / "tools" / "coverage" / "inputs.toml"
BUILD_DIR = ROOT / "target" / "coverage" / "build"
SCHEMA_VERSION = 1
TOP_UNCOVERED_LIMIT = 20
REPO_TOP_DIRS = ("crates", "tools", "scenarios")
EXTERNAL_PATH_MARKERS = ("/.rustup/", "/.cargo/registry/", "/.cargo/git/")
IGNORE_FILENAME_REGEX = r"(^/rustc/|/\.rustup/|/\.cargo/registry/|/\.cargo/git/)"
SKIP_LLVM_TOOLS_MSG = (
    "coverage: SKIP llvm-tools missing: "
    "rustup component add llvm-tools-preview (about 26 MB)"
)


def _cargo_env():
    """Environment with ~/.cargo/bin on PATH if cargo/rustc is not already on PATH."""
    env = dict(os.environ)
    if shutil.which("rustc", path=env.get("PATH")) is None:
        cargo_bin = Path.home() / ".cargo" / "bin"
        if (cargo_bin / "rustc").is_file():
            env["PATH"] = f"{cargo_bin}{os.pathsep}{env.get('PATH', '')}"
    return env


def rustc_info():
    """Return (sysroot, host) from rustc, or (None, None) if unavailable."""
    env = _cargo_env()
    try:
        sr = subprocess.run(
            ["rustc", "--print", "sysroot"],
            capture_output=True,
            text=True,
            env=env,
        )
        vv = subprocess.run(
            ["rustc", "-vV"],
            capture_output=True,
            text=True,
            env=env,
        )
    except OSError:
        return (None, None)
    if sr.returncode != 0 or vv.returncode != 0:
        return (None, None)
    sysroot = sr.stdout.strip()
    host = None
    for line in vv.stdout.splitlines():
        if line.startswith("host:"):
            host = line.split(":", 1)[1].strip()
            break
    if not sysroot or not host:
        return (None, None)
    return (sysroot, host)


def find_llvm_tools(sysroot=None, host=None):
    """Locate (llvm-profdata, llvm-cov) under <sysroot>/lib/rustlib/<host>/bin/."""
    if sysroot is None:
        sysroot, detected_host = rustc_info()
        if host is None:
            host = detected_host
    if not sysroot:
        return None
    rustlib = Path(sysroot) / "lib" / "rustlib"
    if not rustlib.is_dir():
        return None
    if host is None:
        _, host = rustc_info()
    if not host:
        return None
    bin_dir = rustlib / host / "bin"
    profdata = bin_dir / "llvm-profdata"
    cov = bin_dir / "llvm-cov"
    if (
        profdata.is_file()
        and os.access(profdata, os.X_OK)
        and cov.is_file()
        and os.access(cov, os.X_OK)
    ):
        return (str(profdata), str(cov))
    return None


def git_commit_info(root=ROOT, rev="HEAD"):
    """Return (commit_sha, commit_date_iso) from git for rev."""
    p = subprocess.run(
        ["git", "-C", str(root), "show", "-s", "--format=%H%n%cI", rev],
        capture_output=True,
        text=True,
    )
    if p.returncode != 0:
        raise RuntimeError(f"git show failed for {rev}: {p.stderr.strip()}")
    lines = p.stdout.strip().splitlines()
    if len(lines) < 2:
        raise RuntimeError(f"unexpected git show output for {rev}: {p.stdout!r}")
    return (lines[0].strip(), lines[1].strip())


def load_inputs(path=DEFAULT_INPUTS):
    """Read inputs.toml via tomllib and return the ordered dict of input configs."""
    with open(path, "rb") as f:
        data = tomllib.load(f)
    inputs = {}
    for name, cfg in data.items():
        if not isinstance(cfg, dict):
            raise ValueError(f"input {name!r} must be a table")
        if "binary" not in cfg or "package" not in cfg:
            raise ValueError(f"input {name!r} must specify 'package' and 'binary'")
        inputs[name] = {
            "package": str(cfg["package"]),
            "binary": str(cfg["binary"]),
            "args": [str(a) for a in cfg.get("args", [])],
            "runs": [[str(x) for x in pair] for pair in cfg["runs"]] if "runs" in cfg else None,
            "files": str(cfg["files"]) if "files" in cfg else None,
            "skip_marker": str(cfg["skip_marker"]) if "skip_marker" in cfg else None,
        }
    return inputs


def normalize_repo_path(raw_path, root=ROOT):
    """Normalize a path to repo-relative POSIX form, or None if outside the repo.

    Paths inside `root` or relative paths are accepted only when their first
    normalized component is a top-level repo directory (`crates/`, `tools/`,
    `scenarios/`), so generated files under `target/` are never misattributed.
    Foreign absolute paths (e.g. from another checkout or worktree) map to the
    longest suffix starting at a top-level repo directory only when that file
    actually exists under `root`.
    """
    raw = raw_path.strip().replace("\\", "/")
    if not raw:
        return None
    norm = posixpath.normpath(raw)
    if norm in ("", ".", "/"):
        return None
    root_path = Path(root)
    root_norm = posixpath.normpath(str(root_path).replace("\\", "/"))
    root_prefix = "/" if root_norm == "/" else root_norm + "/"

    if norm.startswith(root_prefix):
        rel = norm[len(root_prefix) :]
        parts = [p for p in rel.split("/") if p]
        if len(parts) >= 2 and parts[0] in REPO_TOP_DIRS:
            return "/".join(parts)
        return None

    if not norm.startswith("/"):
        parts = [p for p in norm.split("/") if p]
        if len(parts) >= 2 and parts[0] in REPO_TOP_DIRS:
            return "/".join(parts)
        return None

    if norm.startswith("/rustc/") or any(m in norm for m in EXTERNAL_PATH_MARKERS):
        return None

    parts = [p for p in norm.split("/") if p]
    for idx, part in enumerate(parts):
        if part in REPO_TOP_DIRS and idx + 1 < len(parts):
            candidate = "/".join(parts[idx:])
            if (root_path / candidate).is_file():
                return candidate
    return None


def normalize_crate_src_path(raw_path, root=ROOT):
    """Return repo-relative 'crates/<crate>/src/...' path, or None if outside."""
    rel = normalize_repo_path(raw_path, root=root)
    if rel is None:
        return None
    parts = rel.split("/")
    if len(parts) >= 4 and parts[0] == "crates" and parts[1] and parts[2] == "src":
        return rel
    return None


def parse_lcov(text, root=ROOT, stats=None):
    """Parse LCOV text into {rel_path: {line_no: hits}} for crates/*/src/** only.

    Normalizes each `SF:` path to repo-relative via `normalize_repo_path`;
    paths with no top-level repo directory suffix are skipped and counted in
    `stats['skipped']` when `stats` is provided.
    """
    files = {}
    current = None
    skipped = 0
    for raw_line in text.splitlines():
        if raw_line.startswith("SF:"):
            repo_rel = normalize_repo_path(raw_line[3:].strip(), root=root)
            if repo_rel is None:
                skipped += 1
                current = None
            else:
                current = normalize_crate_src_path(repo_rel, root=root)
        elif raw_line == "end_of_record":
            current = None
        elif current is not None and raw_line.startswith("DA:"):
            body = raw_line[3:]
            parts = body.split(",")
            if len(parts) >= 2:
                line_no = int(parts[0])
                hits = int(parts[1])
                rec = files.setdefault(current, {})
                rec[line_no] = rec.get(line_no, 0) + hits
    if stats is not None:
        stats["skipped"] = skipped
    return files


def summarize_lines(parsed):
    """Compute per-crate and per-file [covered, total] maps from parse_lcov output."""
    files = {}
    crates = {}
    for rel_path in sorted(parsed):
        line_map = parsed[rel_path]
        total = len(line_map)
        covered = sum(1 for hits in line_map.values() if hits > 0)
        files[rel_path] = [covered, total]
        crate = rel_path.split("/")[1]
        c, t = crates.get(crate, (0, 0))
        crates[crate] = (c + covered, t + total)
    crates_out = {k: [v[0], v[1]] for k, v in sorted(crates.items())}
    return (crates_out, files)


def top_uncovered_files(files, limit=TOP_UNCOVERED_LIMIT):
    """Return up to `limit` files with the most uncovered lines, deterministic tie-break."""
    ranked = []
    for path, counts in files.items():
        covered, total = counts
        uncovered = total - covered
        if uncovered > 0:
            ranked.append((uncovered, path, covered, total))
    ranked.sort(key=lambda item: (-item[0], item[1]))
    return [
        {"covered": c, "path": p, "total": t, "uncovered": u}
        for u, p, c, t in ranked[:limit]
    ]


def build_summary(commit, date, input_results, all_crates, all_files):
    """Assemble the summary.json object."""
    return {
        "schema": SCHEMA_VERSION,
        "commit": commit,
        "date": date,
        "inputs": input_results,
        "crates": all_crates,
        "files": all_files,
        "top_uncovered": top_uncovered_files(all_files),
    }


def dump_summary(summary):
    """Serialize summary deterministically with sorted keys and compact separators."""
    return json.dumps(summary, sort_keys=True, separators=(",", ":")) + "\n"


def format_ranges(line_numbers):
    """Format sorted or unsorted line numbers as compact ranges ('83-85 163 188-189')."""
    nums = sorted(set(line_numbers))
    if not nums:
        return ""
    ranges = []
    start = end = nums[0]
    for n in nums[1:]:
        if n == end + 1:
            end = n
        else:
            ranges.append(f"{start}-{end}" if start != end else str(start))
            start = end = n
    ranges.append(f"{start}-{end}" if start != end else str(start))
    return " ".join(ranges)


def format_uncovered(parsed, crate=None):
    """Render uncovered.txt lines from parsed LCOV data, optionally filtered by crate."""
    out_lines = []
    prefix = f"crates/{crate}/src/" if crate else None
    for path in sorted(parsed):
        if prefix and not path.startswith(prefix):
            continue
        line_map = parsed[path]
        total = len(line_map)
        missed_lines = [ln for ln, hits in line_map.items() if hits == 0]
        missed = len(missed_lines)
        if missed == 0:
            continue
        out_lines.append(f"{path} ({missed} of {total}): {format_ranges(missed_lines)}")
    return ("\n".join(out_lines) + "\n") if out_lines else ""


def _object_args(binaries):
    """Build llvm-cov object arguments for one or more binary paths."""
    if not binaries:
        return []
    args = [str(binaries[0])]
    for b in binaries[1:]:
        args.extend(["-object", str(b)])
    return args


def _print_crate_table(crates):
    for crate, (c, t) in sorted(crates.items()):
        pct = 100.0 * c / t if t else 0.0
        print(f"coverage: {crate:12} {c:6}/{t:<6} lines {pct:5.1f}%")
    tc = sum(c for c, _ in crates.values())
    tt = sum(t for _, t in crates.values())
    tpct = 100.0 * tc / tt if tt else 0.0
    print(f"coverage: {'total':12} {tc:6}/{tt:<6} lines {tpct:5.1f}%")


def build_drivers(selected_inputs, root=ROOT, target_dir=BUILD_DIR):
    """Build all unique driver binaries once with LLVM coverage instrumentation."""
    targets = []
    seen = set()
    for cfg in selected_inputs.values():
        key = (cfg["package"], cfg["binary"])
        if key not in seen:
            seen.add(key)
            targets.append(key)
    cmd = ["cargo", "build", "--profile", "fast"]
    for pkg, binary in targets:
        cmd.extend(["-p", pkg, "--bin", binary])
    env = _cargo_env()
    env["RUSTFLAGS"] = "-C instrument-coverage"
    env["CARGO_TARGET_DIR"] = str(target_dir)
    # Build scripts compile with RUSTFLAGS too; keep their profraw out of crates/*.
    build_prof_dir = target_dir / "build-profraw"
    env["LLVM_PROFILE_FILE"] = str(build_prof_dir / "build-%p-%m.profraw")
    env["CARGO_BUILD_JOBS"] = job_budget()
    t0 = time.monotonic()
    try:
        p = subprocess.run(cmd, cwd=str(root), env=env)
    finally:
        if build_prof_dir.exists():
            shutil.rmtree(build_prof_dir)
    elapsed = time.monotonic() - t0
    print(f"coverage: step build {elapsed:.2f}s")
    if p.returncode != 0:
        raise RuntimeError(f"cargo build failed with exit code {p.returncode}")
    return target_dir / "fast"


def _raw_profraws(raw_dir, name):
    """Sorted profraw files belonging to input `name` (<name>-<pid>-<merge>.profraw)."""
    prefix = f"{name}-"
    return [
        p
        for p in sorted(raw_dir.glob(f"{prefix}*.profraw"))
        if p.name[len(prefix) : len(prefix) + 1].isdigit()
    ]


def run_shares(name, cfg, bin_path, env, root):
    """Run the binary over the files of `cfg`, dealt out to one process for each job.

    Threads of one process count in the same memory, which made four of them slower than one.
    Every file has to get its own line `<file> TAB pass`.
    """
    files = [p.relative_to(root).as_posix() for p in sorted(root.glob(cfg["files"]))]
    if not files:
        raise RuntimeError(f"input {name!r}: no file matches {cfg['files']!r}")
    shares = min(int(job_budget()), len(files))
    t0 = time.monotonic()

    def run(share):
        cmd = [str(bin_path), *cfg["args"], *files[share::shares]]
        return subprocess.run(cmd, cwd=str(root), env=env, capture_output=True, text=True)

    with ThreadPoolExecutor(shares) as pool:
        done = list(pool.map(run, range(shares)))
    for p in done:
        if p.returncode != 0:
            sys.stderr.write((p.stderr or "")[-2000:])
            raise RuntimeError(f"input {name!r} failed (exit {p.returncode})")
    lines = [line.split("\t") for p in done for line in p.stdout.splitlines()]
    passed = {cols[0] for cols in lines if cols[1:2] == ["pass"]}
    bad = [f for f in files if f not in passed]
    if bad:
        raise RuntimeError(f"input {name!r}: {len(bad)} files did not pass, the first is {bad[0]}")
    print(f"coverage: step run:{name} {time.monotonic() - t0:.2f}s ({len(files)} files, {shares} processes)")


def run_input(name, cfg, release_dir, raw_dir, root=ROOT):
    """Run one corpus input, returning ('ok'|'skipped', binary_path)."""
    bin_path = release_dir / cfg["binary"]
    if not bin_path.is_file():
        raise RuntimeError(f"built binary missing: {bin_path}")
    env = dict(os.environ)
    env["LLVM_PROFILE_FILE"] = str(raw_dir / f"{name}-%p-%m.profraw")
    if cfg.get("files"):
        run_shares(name, cfg, bin_path, env, root)
        return ("ok", bin_path)
    invocations = (
        [[str(bin_path), *cfg["args"], *pair] for pair in cfg["runs"]]
        if cfg["runs"] is not None
        else [[str(bin_path), *cfg["args"]]]
    )
    marker = cfg.get("skip_marker")
    t0 = time.monotonic()
    skipped_line = None
    for cmd in invocations:
        p = subprocess.run(cmd, cwd=str(root), env=env, capture_output=True, text=True)
        if p.returncode != 0:
            if p.stdout:
                sys.stderr.write(p.stdout[-2000:])
            if p.stderr:
                sys.stderr.write(p.stderr[-2000:])
            raise RuntimeError(
                f"input {name!r} failed (exit {p.returncode}): {' '.join(cmd)}"
            )
        combined = (p.stdout or "") + "\n" + (p.stderr or "")
        if marker and marker in combined:
            for line in combined.splitlines():
                if marker in line:
                    skipped_line = line.strip()
                    break
            break
    elapsed = time.monotonic() - t0
    if skipped_line is not None:
        for stale in _raw_profraws(raw_dir, name):
            stale.unlink(missing_ok=True)
        print(f"coverage: SKIP input {name}: {skipped_line}")
        print(f"coverage: step run:{name} {elapsed:.2f}s (skipped)")
        return ("skipped", bin_path)
    print(f"coverage: step run:{name} {elapsed:.2f}s")
    return ("ok", bin_path)


def merge_profdata(llvm_profdata, inputs_files, out_file):
    """Run llvm-profdata merge -sparse on sorted input files."""
    cmd = [llvm_profdata, "merge", "-sparse", *(str(p) for p in inputs_files), "-o", str(out_file)]
    p = subprocess.run(cmd, capture_output=True, text=True)
    if p.returncode != 0:
        raise RuntimeError(f"llvm-profdata merge failed: {p.stderr.strip()}")


def export_lcov(llvm_cov, profdata_path, binaries, out_lcov):
    """Run llvm-cov export -format=lcov and write output to out_lcov."""
    cmd = [
        llvm_cov,
        "export",
        "-format=lcov",
        f"-instr-profile={profdata_path}",
        f"-ignore-filename-regex={IGNORE_FILENAME_REGEX}",
        *_object_args(binaries),
    ]
    p = subprocess.run(cmd, capture_output=True, text=True)
    if p.returncode != 0:
        raise RuntimeError(f"llvm-cov export failed: {p.stderr.strip()}")
    out_lcov.write_text(p.stdout, encoding="utf-8")
    return p.stdout


def cmd_measure(args, sysroot=None, host=None, commit_info=None, root=ROOT):
    """Execute the `measure` subcommand."""
    tools = find_llvm_tools(sysroot=sysroot, host=host)
    if tools is None:
        print(SKIP_LLVM_TOOLS_MSG)
        return 3
    llvm_profdata, llvm_cov = tools

    inputs_path = Path(args.inputs) if args.inputs else DEFAULT_INPUTS
    try:
        all_inputs = load_inputs(inputs_path)
    except (OSError, ValueError, tomllib.TOMLDecodeError) as e:
        print(f"coverage: cannot load inputs {inputs_path}: {e}", file=sys.stderr)
        return 2

    if args.only:
        if args.only not in all_inputs:
            names = ", ".join(all_inputs)
            print(f"coverage: unknown --only input {args.only!r} (have: {names})", file=sys.stderr)
            return 2
        selected = {args.only: all_inputs[args.only]}
    else:
        selected = all_inputs

    try:
        commit, date = commit_info if commit_info is not None else git_commit_info(root=root)
    except RuntimeError as e:
        print(f"coverage: {e}", file=sys.stderr)
        return 1

    out_dir = Path(args.out) if args.out else (root / "target" / "coverage" / commit[:10])
    raw_dir = out_dir / "raw"
    if raw_dir.exists():
        shutil.rmtree(raw_dir)
    raw_dir.mkdir(parents=True, exist_ok=True)

    try:
        release_dir = build_drivers(selected, root=root)
    except RuntimeError as e:
        print(f"coverage: {e}", file=sys.stderr)
        return 1

    statuses = {}
    ok_binaries = {}
    for name, cfg in selected.items():
        try:
            status, bin_path = run_input(name, cfg, release_dir, raw_dir, root=root)
        except RuntimeError as e:
            print(f"coverage: {e}", file=sys.stderr)
            return 1
        statuses[name] = status
        if status == "ok":
            ok_binaries[name] = bin_path

    t0 = time.monotonic()
    ok_profdatas = []
    try:
        for name in selected:
            if statuses[name] != "ok":
                continue
            raw_files = _raw_profraws(raw_dir, name)
            if not raw_files:
                raise RuntimeError(f"no profraw files written for input {name!r}")
            prof_path = out_dir / f"{name}.profdata"
            merge_profdata(llvm_profdata, raw_files, prof_path)
            ok_profdatas.append(prof_path)
        if ok_profdatas:
            merge_profdata(llvm_profdata, ok_profdatas, out_dir / "all.profdata")
    except RuntimeError as e:
        print(f"coverage: {e}", file=sys.stderr)
        return 1
    finally:
        if raw_dir.exists():
            shutil.rmtree(raw_dir)
    print(f"coverage: step merge {time.monotonic() - t0:.2f}s")

    t0 = time.monotonic()
    input_results = {}
    try:
        for name in selected:
            if statuses[name] != "ok":
                input_results[name] = {"status": "skipped", "crates": {}}
                continue
            lcov_text = export_lcov(
                llvm_cov,
                out_dir / f"{name}.profdata",
                [ok_binaries[name]],
                out_dir / f"{name}.lcov",
            )
            parsed = parse_lcov(lcov_text, root=root)
            crates_map, _ = summarize_lines(parsed)
            input_results[name] = {"status": "ok", "crates": crates_map}

        if ok_profdatas:
            unique_bins = sorted({str(p) for p in ok_binaries.values()})
            all_lcov_text = export_lcov(
                llvm_cov,
                out_dir / "all.profdata",
                unique_bins,
                out_dir / "all.lcov",
            )
            all_parsed = parse_lcov(all_lcov_text, root=root)
            all_crates, all_files = summarize_lines(all_parsed)
        else:
            (out_dir / "all.lcov").write_text("", encoding="utf-8")
            all_crates, all_files = {}, {}
    except RuntimeError as e:
        print(f"coverage: {e}", file=sys.stderr)
        return 1
    print(f"coverage: step export {time.monotonic() - t0:.2f}s")

    t0 = time.monotonic()
    summary = build_summary(commit, date, input_results, all_crates, all_files)
    summary_text = dump_summary(summary)
    summary_path = out_dir / "summary.json"
    summary_path.write_text(summary_text, encoding="utf-8")
    print(f"coverage: step summary {time.monotonic() - t0:.2f}s")

    _print_crate_table(all_crates)
    print(f"coverage: wrote {summary_path} ({len(summary_text.encode('utf-8'))} bytes)")
    return 0


def _report_objects(out_dir, inputs_path, target_dir=BUILD_DIR):
    """Collect built object binaries for llvm-cov show."""
    all_inputs = load_inputs(inputs_path)
    summary_path = out_dir / "summary.json"
    ok_names = None
    if summary_path.is_file():
        doc = json.loads(summary_path.read_text(encoding="utf-8"))
        ok_names = {
            name
            for name, info in doc.get("inputs", {}).items()
            if info.get("status") == "ok"
        }
    release_dir = target_dir / "release"
    bins = set()
    for name, cfg in all_inputs.items():
        if ok_names is not None and name not in ok_names:
            continue
        candidate = release_dir / cfg["binary"]
        if candidate.is_file():
            bins.add(str(candidate))
    return sorted(bins)


def cmd_report(args, sysroot=None, host=None, commit_info=None, root=ROOT):
    """Execute the `report` subcommand."""
    if args.out:
        out_dir = Path(args.out)
    else:
        try:
            commit, _ = commit_info if commit_info is not None else git_commit_info(root=root)
        except RuntimeError as e:
            print(f"coverage: {e}", file=sys.stderr)
            return 1
        out_dir = root / "target" / "coverage" / commit[:10]

    lcov_path = out_dir / "all.lcov"
    if not lcov_path.is_file():
        print(f"coverage: missing {lcov_path}; run `measure` first", file=sys.stderr)
        return 1

    t0 = time.monotonic()
    parsed = parse_lcov(lcov_path.read_text(encoding="utf-8"), root=root)
    uncovered_text = format_uncovered(parsed, crate=args.crate)
    uncovered_path = out_dir / "uncovered.txt"
    uncovered_path.write_text(uncovered_text, encoding="utf-8")
    n_files = len(uncovered_text.splitlines())
    print(f"coverage: wrote {uncovered_path} ({n_files} files, {time.monotonic() - t0:.2f}s)")

    if args.html:
        tools = find_llvm_tools(sysroot=sysroot, host=host)
        if tools is None:
            print(SKIP_LLVM_TOOLS_MSG)
            return 3
        _, llvm_cov = tools
        profdata_path = out_dir / "all.profdata"
        if not profdata_path.is_file():
            print(f"coverage: missing {profdata_path}; run `measure` first", file=sys.stderr)
            return 1
        inputs_path = Path(args.inputs) if args.inputs else DEFAULT_INPUTS
        binaries = _report_objects(out_dir, inputs_path)
        if not binaries:
            print(
                f"coverage: no built binaries found under {BUILD_DIR / 'fast'}; run `measure` first",
                file=sys.stderr,
            )
            return 1
        source_scope = (
            root / "crates" / args.crate / "src" if args.crate else root / "crates"
        )
        if not source_scope.exists():
            print(f"coverage: source path does not exist: {source_scope}", file=sys.stderr)
            return 1
        html_dir = out_dir / "html"
        if html_dir.exists():
            shutil.rmtree(html_dir)
        t0 = time.monotonic()
        cmd = [
            llvm_cov,
            "show",
            "-format=html",
            f"-output-dir={html_dir}",
            f"-instr-profile={profdata_path}",
            f"-ignore-filename-regex={IGNORE_FILENAME_REGEX}",
            *_object_args(binaries),
            "--",
            str(source_scope),
        ]
        p = subprocess.run(cmd, capture_output=True, text=True)
        if p.returncode != 0:
            print(f"coverage: llvm-cov show failed: {p.stderr.strip()}", file=sys.stderr)
            return 1
        print(f"coverage: wrote {html_dir} ({time.monotonic() - t0:.2f}s)")
    return 0


def _load_page_mod():
    here = str(Path(__file__).resolve().parent)
    if here not in sys.path:
        sys.path.insert(0, here)
    import page as cov_page

    return cov_page


def _load_ever_mod():
    here = str(Path(__file__).resolve().parent)
    if here not in sys.path:
        sys.path.insert(0, here)
    import ever as cov_ever

    return cov_ever


def _load_mutants_mod():
    here = str(Path(__file__).resolve().parent)
    if here not in sys.path:
        sys.path.insert(0, here)
    import mutants as cov_mutants

    return cov_mutants


def _resolve_out_dir(out_arg, commit_info=None, root=ROOT):
    if out_arg:
        return Path(out_arg)
    commit, _ = commit_info if commit_info is not None else git_commit_info(root=root)
    return Path(root) / "target" / "coverage" / commit[:10]


def cmd_ever(args, commit_info=None, root=ROOT):
    """Execute the `ever` subcommand."""
    cov_ever = _load_ever_mod()
    try:
        out_dir = _resolve_out_dir(args.out, commit_info=commit_info, root=root)
    except RuntimeError as e:
        print(f"coverage: {e}", file=sys.stderr)
        return 1

    lcov_path = out_dir / "all.lcov"
    if not lcov_path.is_file():
        print(f"coverage: missing {lcov_path}; run `measure` first", file=sys.stderr)
        return 1
    summary_path = out_dir / "summary.json"
    if not summary_path.is_file():
        print(f"coverage: missing {summary_path}; run `measure` first", file=sys.stderr)
        return 1

    try:
        summary = json.loads(summary_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as e:
        print(f"coverage: cannot load {summary_path}: {e}", file=sys.stderr)
        return 1

    commit = str(summary.get("commit") or "").strip()
    if not commit:
        try:
            commit, _ = commit_info if commit_info is not None else git_commit_info(root=root)
        except RuntimeError as e:
            print(f"coverage: {e}", file=sys.stderr)
            return 1

    prev_ever = None
    if args.ever and Path(args.ever).is_file():
        try:
            prev_ever = cov_ever.load_ever(args.ever)
        except (OSError, EOFError, zlib.error, ValueError, json.JSONDecodeError) as e:
            print(f"coverage: warning: ignoring unreadable ever file {args.ever}: {e}", file=sys.stderr)
            prev_ever = None

    parsed = parse_lcov(lcov_path.read_text(encoding="utf-8"), root=root)
    result = cov_ever.update_ever(parsed, commit=commit, prev_ever=prev_ever, root=root)

    ever_out = Path(args.ever_out) if args.ever_out else (out_dir / "ever.json.gz")
    n_bytes = cov_ever.write_ever(ever_out, result["doc"])

    lost_text = cov_ever.format_lost(result["lost_by_file"])
    lost_path = out_dir / "lost.txt"
    lost_path.write_text(lost_text, encoding="utf-8")

    summary["ever"] = result["ever"]
    summary["lost"] = result["lost"]
    if result["restarted"]:
        summary["ever_restarted"] = True
    else:
        summary.pop("ever_restarted", None)
    summary_path.write_text(dump_summary(summary), encoding="utf-8")

    n_files = len(result["lost_by_file"])
    suffix = " (restarted)" if result["restarted"] else ""
    print(
        f"coverage: ever={result['ever']} covered={result['covered_now']} "
        f"lost={result['lost']} ({n_files} files, {result['excused']} excused){suffix}"
    )
    print(f"coverage: wrote {ever_out} ({n_bytes} bytes)")
    print(f"coverage: wrote {lost_path} ({n_files} files)")
    return 0


def cmd_ratchet(args, commit_info=None, root=ROOT, env=None):
    """Execute the `ratchet` subcommand."""
    cov_ever = _load_ever_mod()
    try:
        mode = cov_ever.resolve_ratchet_mode(env=env)
    except ValueError as e:
        print(f"coverage-ratchet: {e}", file=sys.stderr)
        return 2

    try:
        out_dir = _resolve_out_dir(args.out, commit_info=commit_info, root=root)
    except RuntimeError as e:
        print(f"coverage-ratchet: {e}", file=sys.stderr)
        return 1

    lcov_path = out_dir / "all.lcov"
    if not lcov_path.is_file():
        print(f"coverage-ratchet: missing {lcov_path}; run `measure` first", file=sys.stderr)
        return 1

    base_path = Path(args.base_ever)
    if not base_path.is_file():
        print(f"coverage-ratchet: missing base ever file {base_path}", file=sys.stderr)
        return 1
    try:
        base_ever = cov_ever.load_ever(base_path)
    except (OSError, EOFError, zlib.error, ValueError, json.JSONDecodeError) as e:
        print(f"coverage-ratchet: warning: cannot load {base_path}: {e}", file=sys.stderr)
        return 1

    parsed = parse_lcov(lcov_path.read_text(encoding="utf-8"), root=root)
    result = cov_ever.evaluate_ratchet(parsed, base_ever=base_ever, root=root)
    sys.stdout.write(cov_ever.format_ratchet_report(result, mode))
    if mode == "fail" and result["files_lost"] > 0:
        return 1
    return 0


def cmd_mutants(args, root=ROOT):
    """Execute the `mutants` subcommand."""
    cov_mutants = _load_mutants_mod()
    try:
        result, out_json = cov_mutants.join_and_write(
            args.missed,
            lcov_path=args.lcov,
            root=root,
        )
    except (OSError, ValueError) as e:
        print(f"mutants-coverage: {e}", file=sys.stderr)
        return 1
    sys.stdout.write(cov_mutants.format_report(result))
    print(f"mutants-coverage: wrote {out_json}")
    return 0


def cmd_row(args, root=ROOT):
    """Execute the `row` subcommand."""
    cov_page = _load_page_mod()
    data_path = cov_page.resolve_data_path(args.data, root=root)
    try:
        row, replaced, row_bytes = cov_page.append_summary(args.summary, data_path=data_path)
    except (OSError, ValueError, KeyError, json.JSONDecodeError) as e:
        print(f"coverage: {e}", file=sys.stderr)
        return 1
    action = "replaced" if replaced else "appended"
    print(f"coverage: {action} row {row['commit'][:10]} in {data_path} ({row_bytes} bytes)")
    return 0


def cmd_page(args, root=ROOT):
    """Execute the `page` subcommand."""
    cov_page = _load_page_mod()
    data_path = cov_page.resolve_data_path(args.data, root=root)
    page_path = Path(args.page) if args.page else (Path(root) / "docs" / "coverage.md")
    img_dir = Path(args.img_dir) if args.img_dir else (Path(root) / "docs" / "img")
    try:
        out = cov_page.write_outputs(data_path=data_path, page_path=page_path, img_dir=img_dir)
    except (OSError, ValueError, json.JSONDecodeError) as e:
        print(f"coverage: {e}", file=sys.stderr)
        return 1
    wrote = ", ".join(str(p) for p in sorted(out))
    print(f"coverage: wrote {wrote}")
    return 0


def cmd_check(args, root=ROOT):
    """Execute `--check`: exit 1 when docs/coverage.md or a chart is stale."""
    cov_page = _load_page_mod()
    data_path = cov_page.resolve_data_path(args.data, root=root)
    page_path = Path(args.page) if args.page else (Path(root) / "docs" / "coverage.md")
    img_dir = Path(args.img_dir) if args.img_dir else (Path(root) / "docs" / "img")
    problems = cov_page.check_outputs(data_path=data_path, page_path=page_path, img_dir=img_dir)
    for msg in problems:
        print(msg)
    return 1 if problems else 0


def build_parser():
    p = argparse.ArgumentParser(
        prog="coverage.py",
        description="Line coverage of the engine over the scenario corpus and sample games.",
    )
    p.add_argument("--check", action="store_true", help="Exit 1 when docs/coverage.md or a chart is stale.")
    p.add_argument("--data", help="Path to coverage.json (default: $GX_COVERAGE_DATA or docs/hld/spec/coverage.json).")
    p.add_argument("--page", help="Path to coverage.md (default: docs/coverage.md).")
    p.add_argument("--img-dir", help="Directory for coverage-*.svg charts (default: docs/img).")
    sub = p.add_subparsers(dest="cmd")

    m = sub.add_parser("measure", help="Build instrumented drivers, run inputs, export lcov and summary.json.")
    m.add_argument("--out", help="Output directory (default: target/coverage/<commit 10 hex>/).")
    m.add_argument("--inputs", help="Path to inputs.toml (default: tools/coverage/inputs.toml).")
    m.add_argument("--only", help="Run only the named input from inputs.toml.")

    r = sub.add_parser("report", help="Write uncovered.txt (and optional HTML) from all.lcov.")
    r.add_argument("--out", help="Measurement directory (default: target/coverage/<commit 10 hex>/).")
    r.add_argument("--crate", help="Limit uncovered.txt and --html to this crate's src/.")
    r.add_argument("--html", action="store_true", help="Render HTML report with llvm-cov show.")
    r.add_argument("--inputs", help="Path to inputs.toml (default: tools/coverage/inputs.toml).")

    ev = sub.add_parser(
        "ever",
        help="Update ever-covered line keys, write lost.txt, and populate ever/lost in summary.json.",
    )
    ev.add_argument("--out", help="Measurement directory (default: target/coverage/<commit 10 hex>/).")
    ev.add_argument("--ever", help="Previous ever gzip JSON file (omit to restart from current coverage).")
    ev.add_argument("--ever-out", help="Output ever gzip JSON path (default: <out>/ever.json.gz).")

    rt = sub.add_parser(
        "ratchet",
        help="Report per-file lost coverage against a base ever file (mode from GX_COVERAGE_RATCHET).",
    )
    rt.add_argument("--base-ever", required=True, help="Path to base ever gzip JSON file.")
    rt.add_argument("--out", help="Measurement directory (default: target/coverage/<commit 10 hex>/).")

    mt = sub.add_parser(
        "mutants",
        help="Classify cargo-mutants survivors (mutants-survivors.tsv or missed.txt) against corpus line coverage (all.lcov).",
    )
    mt.add_argument(
        "--missed",
        required=True,
        help="Path to mutants-survivors.tsv or cargo-mutants missed.txt.",
    )
    mt.add_argument(
        "--lcov",
        help="Path to all-inputs LCOV (default: newest target/coverage/*/all.lcov).",
    )

    rw = sub.add_parser("row", help="Append or replace one history row in docs/hld/spec/coverage.json.")
    rw.add_argument("--summary", required=True, help="Path to summary.json written by `measure`.")
    rw.add_argument("--data", default=argparse.SUPPRESS, help="Path to coverage.json (default: $GX_COVERAGE_DATA or docs/hld/spec/coverage.json).")

    pg = sub.add_parser("page", help="Write docs/coverage.md and docs/img/coverage-*.svg from coverage.json.")
    pg.add_argument("--data", default=argparse.SUPPRESS, help="Path to coverage.json (default: $GX_COVERAGE_DATA or docs/hld/spec/coverage.json).")
    pg.add_argument("--page", default=argparse.SUPPRESS, help="Path to coverage.md (default: docs/coverage.md).")
    pg.add_argument("--img-dir", default=argparse.SUPPRESS, help="Directory for coverage-*.svg charts (default: docs/img).")
    return p


def main(argv=None):
    parser = build_parser()
    args = parser.parse_args(argv)
    if args.check:
        return cmd_check(args)
    if args.cmd == "measure":
        return cmd_measure(args)
    if args.cmd == "report":
        return cmd_report(args)
    if args.cmd == "ever":
        return cmd_ever(args)
    if args.cmd == "ratchet":
        return cmd_ratchet(args)
    if args.cmd == "mutants":
        return cmd_mutants(args)
    if args.cmd == "row":
        return cmd_row(args)
    if args.cmd == "page":
        return cmd_page(args)
    parser.print_usage(sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main())
